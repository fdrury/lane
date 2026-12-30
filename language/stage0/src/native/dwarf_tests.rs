//! `--debug-info` (LN-1586): the executables' DWARF, read back by a
//! decoder written apart from `dwarf.rs` and sharing none of its code (as
//! `disasm.rs` checks the encoder), and the promise that debug
//! information changes no byte the loader maps.
//!
//! The decoder finds the sections from the executable's own headers,
//! runs `.debug_line`'s state machine (every standard, extended and
//! special opcode, though the writer uses few), reads `.debug_info`
//! through `.debug_abbrev` for any form the writer could use, and
//! evaluates `.debug_frame`'s rules at an address.

use std::collections::HashMap;

use super::codegen::{build_files_debug, DebugOptions, DebugPlace, Output};
use super::target::{Target, ALL};
use crate::Recipe;

// ----- programs -------------------------------------------------------------------

const RECIPE: &str = "unit metres;
unit seconds;

choice colour {
    RED__COLOUR,
    GREEN__COLOUR,
    BLUE__COLOUR,
}

record probe {
    level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05;
    at__seconds_i range 0 .. 100__seconds_i;
}
";

/// Every kind of value the debug information describes, routines
/// compiled at a call in the middle of another (and placed before it), a
/// loop, and a parameter of any length. The line numbers matter.
const VALUES: &str = "constant LIMIT__COUNT_I := 3__count_i;

function twice__metres_i(distance__metres_i range 0 .. 1_000__metres_i) range 0 .. 2_000__metres_i {
    variable doubled__metres_i range 0 .. 2_000__metres_i := distance__metres_i * 2__count_i;
    return doubled__metres_i;
} end twice__metres_i;

function total__count_i(counts__count_i[] range 0 .. 9__count_i) range 0 .. 1_000__count_i {
    variable sum__count_i range 0 .. 1_000__count_i := 0__count_i;
    start loop_each for c__count_i in counts__count_i {
        sum__count_i := sum__count_i + c__count_i;
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end total__count_i;

procedure main(void) {
    variable distance__metres_i range 0 .. 1_000__metres_i := 1_500__metres_i / 10__count_i;
    variable level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05 := 2.35__metres_q;
    variable fine__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.01 := 1.25__metres_q;
    variable coarse__metres_q range -10.0__metres_q .. 10.0__metres_q delta 1/4 := 0.75__metres_q;
    variable sample__probe := probe {
        level__metres_q := -1.5__metres_q,
        at__seconds_i := 7__seconds_i,
    };
    variable counts__count_i[LIMIT__COUNT_I] range 0 .. 9__count_i := {
        4__count_i,
        5__count_i,
        6__count_i,
    };
    variable hue__colour := GREEN__COLOUR;
    variable greeting__text[16__count_i] := \"hello\";
    variable maybe__count_i_n range 0 .. 9__count_i := null;
    variable ready__flag := true;
    variable far__metres_i range 0 .. 2_000__metres_i := twice__metres_i(distance__metres_i);
    variable sum__count_i range 0 .. 1_000__count_i := total__count_i(counts__count_i);
    maybe__count_i_n := 3__count_i;
    write_output(\"{far__metres_i} {sum__count_i} {greeting__text}\\n\");
    write_output(\"{level__metres_q} {fine__metres_q} {coarse__metres_q} {counts__count_i[first + 1__count_i]}\\n\");
    return;
} end main;
";

pub(super) const VALUES_OUTPUT: &str = "300 15 hello\n2.35 1.25 0.75 5\n";

/// A check that fails in a function called from a loop.
const FAILS: &str = "function bumped__count_i(start__count_i range 0 .. 9__count_i, step__count_i range 0 .. 100__count_i) range 0 .. 9__count_i {
    variable next__count_i range 0 .. 9__count_i := start__count_i + step__count_i;
    return next__count_i;
} end bumped__count_i;

procedure main(void) {
    variable small__count_i range 0 .. 9__count_i := 5__count_i;
    start loop_up {
        small__count_i := bumped__count_i(small__count_i, 2__count_i);
        write_output(\"{small__count_i}\\n\");
        leave loop_up if small__count_i == 0;
        restart loop_up;
    } end loop_up;
    return;
} end main;
";

/// Parameters that may be passed a view with steps of its own (R84): a
/// block, a column and a row of a grid.
const VIEWS: &str = "constant HEIGHT__COUNT_I := 4__count_i;
constant WIDTH__COUNT_I := 6__count_i;

function total__count_i(block__count_i[x:, y:] range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    variable sum__count_i range 0 .. 10_000__count_i := 0;
    start loop_rows for row__count_i in block__count_i {
        start loop_cells for cell__count_i in row__count_i {
            sum__count_i := sum__count_i + cell__count_i;
            restart loop_cells;
        } end loop_cells;
        restart loop_rows;
    } end loop_rows;
    return sum__count_i;
} end total__count_i;

function line_total__count_i(line__count_i[] range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    variable sum__count_i range 0 .. 10_000__count_i := 0;
    start loop_cells for cell__count_i in line__count_i {
        sum__count_i := sum__count_i + cell__count_i;
        restart loop_cells;
    } end loop_cells;
    return sum__count_i;
} end line_total__count_i;

procedure main(void) {
    variable grid__count_i[x: HEIGHT__COUNT_I, y: WIDTH__COUNT_I] range 0 .. 100__count_i := { all := 0 };
    variable block_sum__count_i range 0 .. 10_000__count_i := 0;
    variable column_sum__count_i range 0 .. 10_000__count_i := 0;
    start loop_y if loop_y.restarts() < HEIGHT__COUNT_I {
        start loop_x if loop_x.restarts() < WIDTH__COUNT_I {
            grid__count_i[x: first + loop_y.restarts(), y: first + loop_x.restarts()] := (loop_y.restarts() * 10__count_i) + loop_x.restarts();
            restart loop_x;
        } end loop_x;
        restart loop_y;
    } end loop_y;
    block_sum__count_i := total__count_i(grid__count_i[x: first + 1__count_i .. first + 2__count_i, y: first + 2__count_i .. first + 4__count_i]);
    column_sum__count_i := line_total__count_i(grid__count_i[x: all, y: first + 2__count_i]);
    write_output(\"{block_sum__count_i} {column_sum__count_i} {line_total__count_i(grid__count_i[x: first + 1__count_i, y: all])}\\n\");
    return;
} end main;
";

const PROBE_RECIPE: &str = "unit metres;

outcome probe_read {
    LEVEL__PROBE_READ gives level__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.05,
    PAIR__PROBE_READ gives (low__count_i range 0 .. 9__count_i, high__count_i range 0 .. 9__count_i),
    MISSING__PROBE_READ,
}
";

/// Outcomes (LN-1703): a parameter and locals of each member's shape.
/// The checks on `result__count_i` have their failure paths at the
/// routine's end, the first's made before its scope and the second's in
/// it, so its scope and those inside it are each two stretches (LN-1713).
/// The line numbers matter.
const OUTCOMES: &str = "function low__count_i(read__probe_read, start__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    variable result__count_i range 0 .. 8__count_i := start__count_i;
    variable span__probe_read := PAIR__PROBE_READ(3__count_i, 4__count_i);
    variable lost__probe_read := MISSING__PROBE_READ;
    start context_read on read__probe_read {
        PAIR__PROBE_READ {
            result__count_i := read__probe_read.low__count_i;
            leave context_read;
        }
        LEVEL__PROBE_READ, MISSING__PROBE_READ {
            leave context_read;
        }
    } end context_read;
    return result__count_i;
} end low__count_i;

procedure main(void) {
    variable depth__probe_read := LEVEL__PROBE_READ(2.35__metres_q);
    variable k__count_i range 0 .. 9__count_i := low__count_i(PAIR__PROBE_READ(5__count_i, 6__count_i), 1__count_i);
    write_output(\"{k__count_i}\\n\");
    return;
} end main;
";

/// A program to build: its name, source, recipe and main procedure.
pub(super) struct Prog {
    pub(super) name: &'static str,
    pub(super) src: &'static str,
    recipe: Option<&'static str>,
}

pub(super) const PROGRAMS: &[Prog] = &[
    Prog {
        name: "values",
        src: VALUES,
        recipe: Some(RECIPE),
    },
    Prog {
        name: "fails",
        src: FAILS,
        recipe: None,
    },
    Prog {
        name: "views",
        src: VIEWS,
        recipe: None,
    },
    Prog {
        name: "outcomes",
        src: OUTCOMES,
        recipe: Some(PROBE_RECIPE),
    },
];

fn options() -> DebugOptions {
    DebugOptions {
        dens: Default::default(),
        comp_dir: "/lane/build".into(),
        place: DebugPlace::Embedded,
    }
}

/// `p` built for `target` without and with debug information (in the
/// executable).
fn build_both(p: &Prog, target: Target) -> (Output, Output) {
    build_placed(p, target, DebugPlace::Embedded)
}

/// `p` built for `target` without debug information, and with it where
/// `place` says.
pub(super) fn build_placed(p: &Prog, target: Target, place: DebugPlace) -> (Output, Output) {
    build_placed_in(p, target, place, &options().comp_dir)
}

/// `build_placed`, as built in the folder `comp_dir`.
pub(super) fn build_placed_in(
    p: &Prog,
    target: Target,
    place: DebugPlace,
    comp_dir: &str,
) -> (Output, Output) {
    let recipes: Vec<Recipe> = p
        .recipe
        .map(|r| Recipe {
            file: "types.recipe".into(),
            source: r.into(),
        })
        .into_iter()
        .collect();
    let (program, diags) = crate::front_end_with(p.src, &recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{}: {errors:#?}", p.name);
    let files = vec![(format!("{}.lane", p.name), p.src.to_string())];
    let plain = build_files_debug(&program, "main", files.clone(), target, None).unwrap();
    let opts = DebugOptions {
        dens: crate::debug::values::Dens::of(&program),
        place,
        comp_dir: comp_dir.into(),
    };
    let debug = build_files_debug(&program, "main", files, target, Some(&opts)).unwrap();
    (plain, debug)
}

/// An Advent of Code day as it is on disk, with its project, without and
/// with debug information where `place` says; `None` when the projects
/// aren't here.
fn build_day_placed(
    year: &str,
    day: &str,
    target: Target,
    place: DebugPlace,
) -> Option<(Output, Output)> {
    let dir = crate::test_projects::project_dir(&format!("advent-of-code/{year}"))?;
    let path = dir.join(format!("day{day}.lane"));
    let source = std::fs::read_to_string(&path).unwrap();
    let loaded = crate::project::load(&path, &source).unwrap();
    let files = loaded.sources.file_table();
    let build = |opts: Option<&DebugOptions>| {
        build_files_debug(&loaded.program, "solve", files.clone(), target, opts)
            .unwrap_or_else(|d| panic!("{year} day {day}: {}", loaded.sources.render(&d)))
    };
    let opts = DebugOptions {
        dens: crate::debug::values::Dens::of(&loaded.program),
        place,
        ..options()
    };
    Some((build(None), build(Some(&opts))))
}

// ----- the executables' own headers -------------------------------------------------

fn u16_at(b: &[u8], at: usize) -> u64 {
    u16::from_le_bytes([b[at], b[at + 1]]) as u64
}

fn u32_at(b: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as u64
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn c_str(b: &[u8], at: usize) -> String {
    let end = b[at..].iter().position(|&c| c == 0).unwrap() + at;
    String::from_utf8(b[at..end].to_vec()).unwrap()
}

/// One section: name, address, size in memory, file offset, size in the
/// file, and its flags (PE characteristics, ELF type << 32 | flags).
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sect {
    name: String,
    address: u64,
    size: u64,
    offset: u64,
    file_size: u64,
    flags: u64,
}

fn pe_sections(exe: &[u8]) -> Vec<Sect> {
    let pe = u32_at(exe, 0x3C) as usize;
    let count = u16_at(exe, pe + 6) as usize;
    let symbols = u32_at(exe, pe + 12) as usize;
    let nsyms = u32_at(exe, pe + 16) as usize;
    let image_base = u64_at(exe, pe + 24 + 24);
    let table = pe + 24 + u16_at(exe, pe + 20) as usize;
    (0..count)
        .map(|k| {
            let h = table + 40 * k;
            let raw = &exe[h..h + 8];
            let short =
                String::from_utf8(raw.iter().take_while(|&&c| c != 0).copied().collect()).unwrap();
            let name = match short.strip_prefix('/') {
                Some(n) => c_str(exe, symbols + 18 * nsyms + n.parse::<usize>().unwrap()),
                None => short,
            };
            Sect {
                name,
                address: image_base + u32_at(exe, h + 12),
                size: u32_at(exe, h + 8),
                offset: u32_at(exe, h + 20),
                file_size: u32_at(exe, h + 16),
                flags: u32_at(exe, h + 36),
            }
        })
        .collect()
}

fn elf_sections(exe: &[u8]) -> Vec<Sect> {
    let shoff = u64_at(exe, 40) as usize;
    let count = u16_at(exe, 60) as usize;
    let names = u16_at(exe, 62) as usize;
    if shoff == 0 {
        return Vec::new();
    }
    let strtab = u64_at(exe, shoff + 64 * names + 24) as usize;
    (0..count)
        .map(|k| {
            let h = shoff + 64 * k;
            Sect {
                name: c_str(exe, strtab + u32_at(exe, h) as usize),
                address: u64_at(exe, h + 16),
                size: u64_at(exe, h + 32),
                offset: u64_at(exe, h + 24),
                file_size: if u32_at(exe, h + 4) == 8 {
                    0
                } else {
                    u64_at(exe, h + 32)
                },
                flags: u32_at(exe, h + 4) << 32 | u64_at(exe, h + 8),
            }
        })
        .collect()
}

fn sections(exe: &[u8], target: Target) -> Vec<Sect> {
    match target {
        Target::WindowsX64 => pe_sections(exe),
        Target::LinuxX64 => elf_sections(exe),
    }
}

/// The DWARF sections' bytes, by name, and the address of the code.
fn dwarf_of(exe: &[u8], target: Target) -> (HashMap<String, Vec<u8>>, u64) {
    let all = sections(exe, target);
    let text = all.iter().find(|s| s.name == ".text").unwrap().address;
    let map = all
        .iter()
        .filter(|s| s.name.starts_with(".debug_"))
        .map(|s| {
            // A PE section's file size is rounded up; its size is exact.
            let len = s.size as usize;
            let at = s.offset as usize;
            (s.name.clone(), exe[at..at + len].to_vec())
        })
        .collect();
    (map, text)
}

// ----- .debug_line -----------------------------------------------------------------

fn read_uleb(b: &[u8], at: &mut usize) -> u64 {
    let (mut v, mut shift) = (0u64, 0);
    loop {
        let byte = b[*at];
        *at += 1;
        v |= ((byte & 0x7f) as u64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            return v;
        }
    }
}

fn read_sleb(b: &[u8], at: &mut usize) -> i64 {
    let (mut v, mut shift) = (0i64, 0);
    loop {
        let byte = b[*at];
        *at += 1;
        v |= ((byte & 0x7f) as i64) << shift;
        shift += 7;
        if byte & 0x80 == 0 {
            if shift < 64 && byte & 0x40 != 0 {
                v |= -1i64 << shift;
            }
            return v;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct LineRow {
    address: u64,
    file: u64,
    line: u64,
    is_stmt: bool,
    prologue_end: bool,
    end: bool,
}

/// The file names and every row of a version 4 (or 2, 3) line program.
fn decode_lines(b: &[u8]) -> (Vec<String>, Vec<LineRow>) {
    let unit_end = 4 + u32_at(b, 0) as usize;
    let version = u16_at(b, 4);
    assert!((2..=4).contains(&version), "line table version {version}");
    let header_len = u32_at(b, 6) as usize;
    let program = 10 + header_len;
    let mut at = 10;
    let min_inst = b[at] as u64;
    at += 1;
    if version >= 4 {
        at += 1; // maximum_operations_per_instruction
    }
    let default_is_stmt = b[at] != 0;
    let line_base = b[at + 1] as i8 as i64;
    let line_range = b[at + 2] as u64;
    let opcode_base = b[at + 3];
    let lengths: Vec<u8> = b[at + 4..at + 4 + opcode_base as usize - 1].to_vec();
    at += 4 + opcode_base as usize - 1;
    while b[at] != 0 {
        at += c_str(b, at).len() + 1; // include directories
    }
    at += 1;
    let mut files = Vec::new();
    while b[at] != 0 {
        let name = c_str(b, at);
        at += name.len() + 1;
        read_uleb(b, &mut at);
        read_uleb(b, &mut at);
        read_uleb(b, &mut at);
        files.push(name);
    }
    assert_eq!(at + 1, program, "the header's length");
    at = program;
    let mut rows = Vec::new();
    let fresh = || LineRow {
        address: 0,
        file: 1,
        line: 1,
        is_stmt: default_is_stmt,
        prologue_end: false,
        end: false,
    };
    let mut r = fresh();
    while at < unit_end {
        let op = b[at];
        at += 1;
        if op >= opcode_base {
            let adj = (op - opcode_base) as u64;
            r.address += (adj / line_range) * min_inst;
            r.line = (r.line as i64 + line_base + (adj % line_range) as i64) as u64;
            rows.push(r);
            r.prologue_end = false;
            continue;
        }
        match op {
            0 => {
                let len = read_uleb(b, &mut at) as usize;
                let sub = b[at];
                match sub {
                    1 => {
                        r.end = true;
                        rows.push(r);
                        r = fresh();
                    }
                    2 => r.address = u64_at(b, at + 1),
                    _ => {}
                }
                at += len;
            }
            1 => {
                rows.push(r);
                r.prologue_end = false;
            }
            2 => r.address += read_uleb(b, &mut at) * min_inst,
            3 => r.line = (r.line as i64 + read_sleb(b, &mut at)) as u64,
            4 => r.file = read_uleb(b, &mut at),
            5 => {
                read_uleb(b, &mut at);
            }
            6 => r.is_stmt = !r.is_stmt,
            7 | 8 => {}
            10 => r.prologue_end = true,
            9 => {
                r.address += u16_at(b, at);
                at += 2;
            }
            _ => {
                for _ in 0..lengths[op as usize - 1] {
                    read_uleb(b, &mut at);
                }
            }
        }
    }
    (files, rows)
}

// ----- .debug_info -----------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Val {
    U(u64),
    S(i64),
    Str(String),
    Block(Vec<u8>),
    /// A reference, as an offset in `.debug_info`.
    Ref(u64),
    Flag,
}

#[derive(Clone, Debug)]
struct Die {
    offset: u64,
    depth: usize,
    tag: u64,
    attrs: Vec<(u64, Val)>,
}

impl Die {
    fn get(&self, at: u64) -> Option<&Val> {
        self.attrs.iter().find(|(a, _)| *a == at).map(|(_, v)| v)
    }

    fn name(&self) -> Option<&str> {
        match self.get(0x03)? {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }

    fn uint(&self, at: u64) -> Option<u64> {
        match self.get(at)? {
            Val::U(v) => Some(*v),
            _ => None,
        }
    }
}

/// Every DIE of the first compile unit, in order, with its depth.
/// A decoded abbreviation: (tag, has children, [(attribute, form)]).
type Abbrev = (u64, bool, Vec<(u64, u64)>);

fn decode_info(info: &[u8], abbrev: &[u8], strs: &[u8]) -> Vec<Die> {
    // The abbreviations: code -> (tag, children, [(attribute, form)]).
    let mut abbrevs: HashMap<u64, Abbrev> = HashMap::new();
    let mut at = 0;
    loop {
        let code = read_uleb(abbrev, &mut at);
        if code == 0 {
            break;
        }
        let tag = read_uleb(abbrev, &mut at);
        let children = abbrev[at] != 0;
        at += 1;
        let mut specs = Vec::new();
        loop {
            let (a, f) = (read_uleb(abbrev, &mut at), read_uleb(abbrev, &mut at));
            if a == 0 && f == 0 {
                break;
            }
            specs.push((a, f));
        }
        abbrevs.insert(code, (tag, children, specs));
    }
    let end = 4 + u32_at(info, 0) as usize;
    assert_eq!(u16_at(info, 4), 4, "compile unit version");
    assert_eq!(info[10], 8, "address size");
    let mut at = 11;
    let mut depth = 0;
    let mut dies = Vec::new();
    while at < end {
        let offset = at as u64;
        let code = read_uleb(info, &mut at);
        if code == 0 {
            depth -= 1;
            continue;
        }
        let (tag, children, specs) = abbrevs[&code].clone();
        let mut attrs = Vec::new();
        for (a, form) in specs {
            let v = match form {
                0x01 => {
                    at += 8;
                    Val::U(u64_at(info, at - 8))
                }
                0x05 => {
                    at += 2;
                    Val::U(u16_at(info, at - 2))
                }
                0x06 | 0x17 => {
                    at += 4;
                    Val::U(u32_at(info, at - 4))
                }
                0x07 => {
                    at += 8;
                    Val::U(u64_at(info, at - 8))
                }
                0x0b => {
                    at += 1;
                    Val::U(info[at - 1] as u64)
                }
                0x0d => Val::S(read_sleb(info, &mut at)),
                0x0e => {
                    at += 4;
                    Val::Str(c_str(strs, u32_at(info, at - 4) as usize))
                }
                0x0f => Val::U(read_uleb(info, &mut at)),
                0x13 => {
                    at += 4;
                    Val::Ref(u32_at(info, at - 4))
                }
                0x18 => {
                    let len = read_uleb(info, &mut at) as usize;
                    at += len;
                    Val::Block(info[at - len..at].to_vec())
                }
                0x19 => Val::Flag,
                other => panic!("form {other:#x} not expected"),
            };
            attrs.push((a, v));
        }
        dies.push(Die {
            offset,
            depth,
            tag,
            attrs,
        });
        if children {
            depth += 1;
        }
    }
    assert_eq!(depth, 0, "every DIE with children ends");
    dies
}

/// Each `.debug_ranges` list, by its offset: (begin, end) offsets.
fn decode_ranges(b: &[u8], at: usize) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut k = at;
    loop {
        let (lo, hi) = (u64_at(b, k), u64_at(b, k + 8));
        k += 16;
        if lo == 0 && hi == 0 {
            return out;
        }
        out.push((lo, hi));
    }
}

/// A `.debug_loc` list, by its offset: (begin, end, expression).
fn decode_loc(b: &[u8], at: usize) -> Vec<(u64, u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut k = at;
    loop {
        let (lo, hi) = (u64_at(b, k), u64_at(b, k + 8));
        k += 16;
        if lo == 0 && hi == 0 {
            return out;
        }
        let len = u16_at(b, k) as usize;
        out.push((lo, hi, b[k + 2..k + 2 + len].to_vec()));
        k += 2 + len;
    }
}

/// The code a DIE covers, as addresses: its `DW_AT_low_pc` and
/// `DW_AT_high_pc` (a length), or its `DW_AT_ranges` (offsets from the
/// compile unit's base, `text`).
fn code_of(d: &Die, s: &HashMap<String, Vec<u8>>, text: u64) -> Vec<(u64, u64)> {
    match (d.uint(0x11), d.uint(0x12), d.get(0x55)) {
        (Some(lo), Some(len), _) => vec![(lo, lo + len)],
        (_, _, Some(Val::U(r))) => decode_ranges(&s[".debug_ranges"], *r as usize)
            .into_iter()
            .map(|(a, b)| (text + a, text + b))
            .collect(),
        _ => Vec::new(),
    }
}

// ----- .debug_frame ----------------------------------------------------------------

/// The rule for the CFA and for rbp and the return address at `pc`:
/// (CFA register, CFA offset, rbp's CFA offset if saved, return
/// address's CFA offset), or `None` when no FDE covers it.
fn frame_at(b: &[u8], pc: u64) -> Option<(u64, i64, Option<i64>, Option<i64>)> {
    let mut at = 0;
    // CIEs by offset: (code factor, data factor, initial instructions).
    let mut cies: HashMap<usize, (u64, i64, Vec<u8>)> = HashMap::new();
    while at < b.len() {
        let len = u32_at(b, at) as usize;
        let id = u32_at(b, at + 4);
        let body = at + 8;
        let end = at + 4 + len;
        if id == 0xffff_ffff {
            let mut k = body + 1; // version
            let aug = c_str(b, k);
            k += aug.len() + 1;
            let caf = read_uleb(b, &mut k);
            let daf = read_sleb(b, &mut k);
            k += 1; // return address register (version 1)
            cies.insert(at, (caf, daf, b[k..end].to_vec()));
        } else {
            let (caf, daf, init) = cies[&(id as usize)].clone();
            let lo = u64_at(b, body);
            let range = u64_at(b, body + 8);
            if (lo..lo + range).contains(&pc) {
                let mut st = State::default();
                st.run(&init, caf, daf, u64::MAX, 0);
                let initial = st.clone();
                st.initial = Some(Box::new(initial));
                st.run(&b[body + 16..end], caf, daf, pc, lo);
                return Some((st.cfa.0, st.cfa.1, st.rbp, st.ra));
            }
        }
        at = end;
    }
    None
}

/// A remembered rule set: (CFA register and offset, rbp rule, return address rule).
type Remembered = ((u64, i64), Option<i64>, Option<i64>);

#[derive(Clone, Default)]
struct State {
    cfa: (u64, i64),
    rbp: Option<i64>,
    ra: Option<i64>,
    stack: Vec<Remembered>,
    initial: Option<Box<State>>,
}

impl State {
    /// Run `ins` from `loc` up to (not past) `pc`.
    fn run(&mut self, ins: &[u8], caf: u64, daf: i64, pc: u64, mut loc: u64) {
        let mut k = 0;
        while k < ins.len() {
            let op = ins[k];
            k += 1;
            let advance = |d: u64, loc: &mut u64| -> bool {
                *loc += d * caf;
                *loc > pc
            };
            let reg_rule = |s: &mut State, reg: u64, v: Option<i64>| match reg {
                6 => s.rbp = v,
                16 => s.ra = v,
                _ => {}
            };
            match op >> 6 {
                1 => {
                    if advance((op & 0x3f) as u64, &mut loc) {
                        return;
                    }
                    continue;
                }
                2 => {
                    let n = read_uleb(ins, &mut k) as i64;
                    reg_rule(self, (op & 0x3f) as u64, Some(n * daf));
                    continue;
                }
                3 => {
                    let reg = (op & 0x3f) as u64;
                    let init = self.initial.as_ref().map(|i| match reg {
                        6 => i.rbp,
                        16 => i.ra,
                        _ => None,
                    });
                    reg_rule(self, reg, init.flatten());
                    continue;
                }
                _ => {}
            }
            match op {
                0x00 => {}
                0x02 => {
                    let d = ins[k] as u64;
                    k += 1;
                    if advance(d, &mut loc) {
                        return;
                    }
                }
                0x03 => {
                    let d = u16_at(ins, k);
                    k += 2;
                    if advance(d, &mut loc) {
                        return;
                    }
                }
                0x04 => {
                    let d = u32_at(ins, k);
                    k += 4;
                    if advance(d, &mut loc) {
                        return;
                    }
                }
                0x07 => {
                    let reg = read_uleb(ins, &mut k);
                    reg_rule(self, reg, None);
                }
                0x0a => self.stack.push((self.cfa, self.rbp, self.ra)),
                0x0b => {
                    let (c, r, a) = self.stack.pop().expect("a remembered state");
                    (self.cfa, self.rbp, self.ra) = (c, r, a);
                }
                0x0c => {
                    let reg = read_uleb(ins, &mut k);
                    let off = read_uleb(ins, &mut k) as i64;
                    self.cfa = (reg, off);
                }
                0x0d => self.cfa.0 = read_uleb(ins, &mut k),
                0x0e => self.cfa.1 = read_uleb(ins, &mut k) as i64,
                other => panic!("call frame instruction {other:#x} not expected"),
            }
        }
    }
}

// ----- the tests -------------------------------------------------------------------

/// Every program the tests build, both ways, for `target`.
fn all_builds(target: Target) -> Vec<(String, Output, Output)> {
    all_builds_placed(target, |_| DebugPlace::Embedded)
}

/// Every program the tests build, both ways, for `target`, with the debug
/// information where `place` says for the program's name.
pub(super) fn all_builds_placed(
    target: Target,
    place: impl Fn(&str) -> DebugPlace,
) -> Vec<(String, Output, Output)> {
    let mut out: Vec<(String, Output, Output)> = PROGRAMS
        .iter()
        .map(|p| {
            let (a, b) = build_placed(p, target, place(p.name));
            (p.name.to_string(), a, b)
        })
        .collect();
    for (year, day) in [("2015", "07"), ("2016", "01")] {
        if let Some((a, b)) = build_day_placed(year, day, target, place(&format!("day{day}"))) {
            out.push((format!("{year} day {day}"), a, b));
        }
    }
    out
}

/// The promise of `--debug-info`: every byte the loader maps from the
/// image's own sections is the same, at the same address, and the debug
/// sections come after them. ELF: the file without debug information is
/// the start of the file with it, but for the ELF header's three
/// section-header fields (outside every loaded page), and the debug bytes
/// start on a page no segment maps. PE: the image's own sections keep
/// their names, addresses, sizes, flags and bytes; the debug sections
/// follow them, read-only and discardable, then `.pdata` and `.xdata`
/// (LN-1633); the headers differ only in the count of sections, the
/// string table's place, the initialized data's size, the image's size,
/// the exception table and (when the section table outgrows them) the
/// headers' size.
#[test]
fn debug_information_changes_no_loaded_byte() {
    for &target in ALL {
        for (name, plain, debug) in all_builds(target) {
            let (p, d) = (&plain.exe, &debug.exe);
            assert!(d.len() > p.len(), "{name}: debug sections were added");
            assert_eq!(plain.listing.marks, debug.listing.marks, "{name}");
            match target {
                Target::LinuxX64 => {
                    assert!(elf_sections(p).is_empty());
                    let mut start = d[..p.len()].to_vec();
                    start[40..48].fill(0);
                    start[60..64].fill(0);
                    assert!(start == *p, "{name}: the loaded bytes moved");
                    let page = p.len().div_ceil(0x1000) * 0x1000;
                    let all = elf_sections(d);
                    for s in all
                        .iter()
                        .filter(|s| s.flags & 2 == 0 && s.flags >> 32 != 0)
                    {
                        assert!(
                            s.offset as usize >= page,
                            "{name}: {} is in a loaded page",
                            s.name
                        );
                    }
                    // The loaded parts are described where they are.
                    let text = all.iter().find(|s| s.name == ".text").unwrap();
                    assert_eq!((text.address, text.offset), (0x1000, 0x1000));
                    assert_eq!(text.size as usize, plain.code_bytes);
                }
                Target::WindowsX64 => {
                    let (ps, ds) = (pe_sections(p), pe_sections(d));
                    for (a, b) in ps.iter().zip(&ds) {
                        assert_eq!(
                            (&a.name, a.address, a.size, a.flags),
                            (&b.name, b.address, b.size, b.flags),
                            "{name}"
                        );
                        let (x, y) = (a.offset as usize, b.offset as usize);
                        let n = a.file_size as usize;
                        assert_eq!(a.file_size, b.file_size);
                        assert!(p[x..x + n] == d[y..y + n], "{name}: {} differs", a.name);
                    }
                    let last = ps.last().unwrap();
                    let image_end = last.address + last.size.div_ceil(0x1000) * 0x1000;
                    // The DWARF sections, then the unwind tables (LN-1633),
                    // read-only and kept.
                    let extra = &ds[ps.len()..];
                    let n = extra.len() - 2;
                    for s in &extra[..n] {
                        assert!(s.name.starts_with(".debug_"), "{name}: {}", s.name);
                        assert_eq!(s.flags, 0x4200_0040, "{name}: {}", s.name);
                        assert!(s.address >= image_end);
                    }
                    let unwind: Vec<_> = extra[n..].iter().map(|s| s.name.as_str()).collect();
                    assert_eq!(unwind, [".pdata", ".xdata"], "{name}");
                    let mut end = extra[n - 1].address;
                    for s in &extra[n..] {
                        assert_eq!(s.flags, 0x4000_0040, "{name}: {}", s.name);
                        assert!(s.address > end, "{name}: {}", s.name);
                        end = s.address;
                    }
                    let opt = u32_at(d, 0x3C) as usize + 24;
                    assert_eq!(
                        (u32_at(d, opt + 112 + 24), u32_at(d, opt + 112 + 28)),
                        (extra[n].address - u64_at(d, opt + 24), extra[n].size),
                        "{name}: the exception table is .pdata"
                    );
                    // The headers: the same, but for the fields that
                    // describe the debug sections.
                    let pe = u32_at(p, 0x3C) as usize;
                    let opt = pe + 24;
                    let mut x = p[..opt + 240].to_vec();
                    let mut y = d[..opt + 240].to_vec();
                    for v in [&mut x, &mut y] {
                        v[pe + 6..pe + 8].fill(0); // NumberOfSections
                        v[pe + 8 + 4..pe + 8 + 8].fill(0); // PointerToSymbolTable
                        v[opt + 8..opt + 12].fill(0); // SizeOfInitializedData
                        v[opt + 56..opt + 64].fill(0); // SizeOfImage, SizeOfHeaders
                        v[opt + 112 + 24..opt + 112 + 32].fill(0); // the exception table
                    }
                    assert!(x == y, "{name}: a header field changed");
                }
            }
            // Deterministic.
            let again = match name.as_str() {
                "values" => Some(build_both(&PROGRAMS[0], target).1.exe),
                _ => None,
            };
            if let Some(again) = again {
                assert!(again == *d, "{name}: not deterministic");
            }
        }
    }
}

/// The line table, decoded apart: each statement's code starts with a
/// statement row of its line, every other row has the line its
/// instruction's tag gives (as the listing attributes it), and the rows
/// cover each Lane routine and nothing else.
#[test]
fn every_statement_starts_a_row_of_its_line() {
    for &target in ALL {
        for (name, _, debug) in all_builds(target) {
            let (sections, text) = dwarf_of(&debug.exe, target);
            let (files, rows) = decode_lines(&sections[".debug_line"]);
            assert!(!files.is_empty(), "{name}");
            let marks = &debug.listing.marks;
            let tags = &debug.listing.trace.tags;
            let stubs: Vec<usize> = debug.listing.trace.stubs.iter().map(|s| s.0).collect();
            let by_address: HashMap<u64, LineRow> = rows
                .iter()
                .filter(|r| !r.end)
                .map(|r| (r.address, *r))
                .collect();
            let mut starts = 0;
            for &(at, span) in &debug.statements {
                if stubs.contains(&at) {
                    continue;
                }
                let Some(r) = by_address.get(&(text + at as u64)) else {
                    continue; // a statement with no code of its own here
                };
                if !r.is_stmt {
                    continue;
                }
                // Some statement starting here has the row's line.
                let lines: Vec<u32> = debug
                    .statements
                    .iter()
                    .filter(|s| s.0 == at)
                    .map(|s| s.1.line)
                    .collect();
                assert!(
                    lines.contains(&(r.line as u32)),
                    "{name}: row at {at:#x} has line {}, statements there {lines:?}",
                    r.line
                );
                assert_eq!(r.file, span.file as u64 + 1);
                starts += 1;
            }
            assert!(starts > 0, "{name}: no statement rows");
            // Every statement with code is a statement row.
            let row_at = |a: u64| rows.iter().rfind(|r| !r.end && r.address <= a);
            for &(at, span) in &debug.statements {
                let a = text + at as u64;
                if stubs.contains(&at) || !by_address.contains_key(&a) {
                    continue;
                }
                let r = row_at(a).unwrap();
                assert!(
                    r.is_stmt,
                    "{name}: statement at line {} isn't one",
                    span.line
                );
            }
            // Each non-statement row has its instruction's tagged line.
            for r in rows.iter().filter(|r| !r.end && !r.is_stmt) {
                let off = (r.address - text) as usize;
                let m = marks
                    .iter()
                    .find(|m| m.at == off)
                    .expect("a row starts an instruction");
                assert_eq!(
                    tags[m.tag as usize].span.line as u64, r.line,
                    "{name}: {off:#x}"
                );
            }
            // No row is in a runtime routine: each sequence starts at a
            // Lane routine, never after the code.
            for r in &rows {
                assert!(r.address >= text && r.address <= text + debug.code_bytes as u64);
            }
        }
    }
}

/// Each Lane routine's prologue ends (`prologue_end`) at its first
/// statement after its entry, where LLDB puts a breakpoint on the
/// routine: `values`' `main` at line 18, not at line 22, whose statement
/// is written over several lines and so has rows of no length at its
/// address (LN-1596), which LLDB would take for the end (LN-1731).
#[test]
fn a_routines_prologue_ends_at_its_first_statement() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[0], target);
        let (sections, text) = dwarf_of(&debug.exe, target);
        let (_, rows) = decode_lines(&sections[".debug_line"]);
        let ends: Vec<&LineRow> = rows.iter().filter(|r| r.prologue_end).collect();
        assert!(ends.iter().all(|r| r.is_stmt && !r.end), "{target:?}");
        let mut lines: Vec<u64> = ends.iter().map(|r| r.line).collect();
        lines.sort();
        // The module values' initialization, `twice__metres_i`,
        // `total__count_i` and `main`.
        assert_eq!(lines, vec![1, 4, 9, 18], "{target:?}");
        // `main`'s at its first statement's first byte.
        let main = debug
            .statements
            .iter()
            .find(|s| s.1.line == 18)
            .map(|s| text + s.0 as u64);
        let end = ends.iter().find(|r| r.line == 18).map(|r| r.address);
        assert_eq!(end, main, "{target:?}");
    }
}

/// `.debug_info`, decoded apart: the routines by their names as written,
/// each with its code; the values' types and places.
#[test]
fn routines_values_and_types_are_described() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[0], target);
        let (s, text) = dwarf_of(&debug.exe, target);
        let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
        let cu = &dies[0];
        assert_eq!(cu.tag, 0x11);
        assert_eq!(cu.uint(0x11), Some(text));
        assert_eq!(cu.uint(0x12), Some(debug.code_bytes as u64));
        let by_offset: HashMap<u64, &Die> = dies.iter().map(|d| (d.offset, d)).collect();
        let named = |tag: u64, name: &str| {
            dies.iter()
                .find(|d| d.tag == tag && d.name() == Some(name))
                .unwrap_or_else(|| panic!("no {name}"))
        };
        let type_of = |d: &Die| match d.get(0x49) {
            Some(Val::Ref(r)) => by_offset[r],
            other => panic!("{:?} has type {other:?}", d.name()),
        };
        // Routines: their code is where the listing names them.
        let names = &debug.listing.names;
        for f in ["twice__metres_i", "total__count_i"] {
            let d = named(0x2e, f);
            let low = d.uint(0x11).unwrap();
            let (at, _) = names
                .iter()
                .find(|(_, n)| n.eq_ignore_ascii_case(f))
                .unwrap();
            assert_eq!(low, text + *at as u64, "{f}");
            // The frame base is the CFA (LN-1615).
            assert_eq!(d.get(0x40), Some(&Val::Block(vec![0x9c])));
        }
        // Each routine's code is one stretch, `main`'s too, though the two
        // routines it calls were compiled at its calls: no range lists.
        let main = named(0x2e, "main");
        let (at, _) = names.iter().find(|(_, n)| n == "main").unwrap();
        assert_eq!(main.uint(0x11), Some(text + *at as u64));
        assert!(dies
            .iter()
            .filter(|d| d.tag == 0x2e)
            .all(|d| d.get(0x55).is_none() && d.get(0x11).is_some()));
        // The runtime routines are named.
        assert!(dies
            .iter()
            .any(|d| d.tag == 0x2e && d.name() == Some("fail")));
        // Whole numbers are named by their unit.
        let distance = named(0x05, "distance__metres_i");
        let t = type_of(distance);
        assert_eq!(
            (t.tag, t.name(), t.uint(0x3e)),
            (0x24, Some("metres_i"), Some(5))
        );
        // Fixed point by its delta: 0.01 is 10^-2, 1/4 is 2^-2, and 0.05
        // is 1/20.
        let fixed = |v: &str| type_of(named(0x34, v));
        let fine = fixed("fine__metres_q");
        assert_eq!(fine.uint(0x3e), Some(0x0d));
        assert_eq!(fine.get(0x5c), Some(&Val::S(-2)));
        assert_eq!(fixed("coarse__metres_q").get(0x5b), Some(&Val::S(-2)));
        let level = fixed("level__metres_q");
        let Some(Val::Ref(small)) = level.get(0x5d) else {
            panic!("0.05 is a DW_AT_small")
        };
        let small = by_offset[small];
        assert_eq!(
            (small.uint(0x2303), small.uint(0x2304)),
            (Some(1), Some(20))
        );
        // A record, its fields at their offsets, a field at its own delta.
        let probe = type_of(named(0x34, "sample__probe"));
        assert_eq!((probe.tag, probe.name()), (0x13, Some("probe")));
        let fields: Vec<&Die> = dies
            .iter()
            .skip_while(|d| d.offset != probe.offset)
            .skip(1)
            .take_while(|d| d.depth > probe.depth)
            .collect();
        let field_names: Vec<_> = fields.iter().map(|d| (d.name(), d.uint(0x38))).collect();
        assert_eq!(
            field_names,
            [
                (Some("level__metres_q"), Some(0)),
                (Some("at__seconds_i"), Some(8))
            ]
        );
        assert_eq!(type_of(fields[0]).uint(0x3e), Some(0x0d));
        // A choice, by its members.
        let hue = type_of(named(0x34, "hue__colour"));
        assert_eq!((hue.tag, hue.name()), (0x04, Some("colour")));
        let members: Vec<_> = dies
            .iter()
            .filter(|d| d.tag == 0x28)
            .map(|d| (d.name().unwrap(), d.uint(0x1c).unwrap()))
            .collect();
        assert_eq!(
            members,
            [
                ("RED__COLOUR", 0),
                ("GREEN__COLOUR", 1),
                ("BLUE__COLOUR", 2)
            ]
        );
        // An array, with its count.
        let counts = type_of(named(0x34, "counts__count_i"));
        assert_eq!(counts.tag, 0x01);
        let sub = dies
            .iter()
            .find(|d| d.offset > counts.offset && d.tag == 0x21)
            .unwrap();
        assert_eq!(sub.uint(0x37), Some(3));
        // A parameter of any length: its count is an artificial variable
        // whose place is its length word, beside it in its routine, as
        // Clang describes a variable-length array (LN-1734).
        let param = named(0x05, "counts__count_i");
        let arr = type_of(param);
        assert_eq!(arr.depth, param.depth, "the array's type is beside it");
        let sub = dies
            .iter()
            .find(|d| d.offset > arr.offset && d.tag == 0x21)
            .unwrap();
        let Some(Val::Ref(count)) = sub.get(0x37) else {
            panic!("a count by reference: {sub:?}")
        };
        let count = by_offset[count];
        assert_eq!(
            (count.tag, count.name(), count.get(0x34)),
            (0x34, Some("counts__count_i__length"), Some(&Val::Flag))
        );
        assert_eq!(count.depth, param.depth);
        assert_eq!(type_of(count).name(), Some("count_i"));
        // The length word follows the address, from the CFA.
        assert_eq!(count.get(0x02), Some(&Val::Block(vec![0x91, 8])));
        // Its place: the address in its argument word.
        let Some(Val::Block(loc)) = param.get(0x02) else {
            panic!("a location")
        };
        assert_eq!((loc[0], *loc.last().unwrap()), (0x91, 0x06)); // fbreg, deref
                                                                  // Text, a nullable value and a flag.
        let greeting = type_of(named(0x34, "greeting__text"));
        assert!(greeting.tag == 0x13 || greeting.tag == 0x01, "{greeting:?}");
        let maybe = type_of(named(0x34, "maybe__count_i_n"));
        assert_eq!((maybe.tag, maybe.name()), (0x13, Some("count_i_n")));
        let ready = type_of(named(0x34, "ready__flag"));
        assert_eq!(ready.uint(0x3e), Some(0x02));
        // The main procedure's locals are static memory (LN-1125).
        let Some(Val::Block(loc)) = named(0x34, "counts__count_i").get(0x02) else {
            panic!("a location")
        };
        assert_eq!(loc[0], 0x03, "DW_OP_addr");
        // A scalar most named is held in a home register (13.1a, rule 1).
        let held = dies
            .iter()
            .filter(|d| d.tag == 0x34 || d.tag == 0x05)
            .any(|d| matches!(d.get(0x02), Some(Val::Block(l)) if (0x5c..=0x5f).contains(&l[0])));
        assert!(held, "no value in r12 to r15");
        // The module-level constant.
        let limit = named(0x34, "LIMIT__COUNT_I");
        assert_eq!(limit.depth, 1);
    }
}

/// `.debug_frame`, evaluated apart: at every statement of a Lane
/// routine the CFA is rbp + 16 with rbp and the return address saved
/// below it; at a routine's first instruction it is rsp + 8; after each
/// `ret`'s `pop rbp` it is rsp + 8 again.
#[test]
fn the_frame_is_described_at_every_statement() {
    for &target in ALL {
        for (name, _, debug) in all_builds(target) {
            let (s, text) = dwarf_of(&debug.exe, target);
            let frame = &s[".debug_frame"];
            let (_, rows) = decode_lines(&s[".debug_line"]);
            let mut checked = 0;
            for &(at, _) in &debug.statements {
                let a = text + at as u64;
                if !rows.iter().any(|r| r.address == a && r.is_stmt && !r.end) {
                    continue;
                }
                let Some(rule) = frame_at(frame, text + at as u64) else {
                    continue;
                };
                assert_eq!(rule, (6, 16, Some(-16), Some(-8)), "{name}: at {at:#x}");
                checked += 1;
            }
            assert!(checked > 0, "{name}");
            let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
            for d in dies
                .iter()
                .filter(|d| d.tag == 0x2e && d.get(0x40).is_some())
            {
                if let Some(low) = d.uint(0x11) {
                    assert_eq!(frame_at(frame, low), Some((7, 8, None, Some(-8))), "{name}");
                }
            }
            // The entry point ends a backtrace.
            let start = dies.iter().find(|d| d.name() == Some("start")).unwrap();
            let (_, _, _, ra) = frame_at(frame, start.uint(0x11).unwrap()).unwrap();
            assert_eq!(ra, None, "{name}");
        }
    }
}

/// Each routine that gives a whole number, a flag, a character or a
/// choice has its result's type (LN-1623), so `finish` shows the value
/// it gives; a procedure that gives nothing has none.
#[test]
fn a_routine_has_the_type_of_its_result() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[0], target);
        let (s, _) = dwarf_of(&debug.exe, target);
        let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
        let by_offset: HashMap<u64, &Die> = dies.iter().map(|d| (d.offset, d)).collect();
        let result = |f: &str| {
            let d = dies
                .iter()
                .find(|d| d.tag == 0x2e && d.name() == Some(f))
                .unwrap();
            match d.get(0x49) {
                Some(Val::Ref(r)) => by_offset[r].name().map(str::to_string),
                None => None,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(result("twice__metres_i").as_deref(), Some("metres_i"));
        assert_eq!(result("total__count_i").as_deref(), Some("count_i"));
        assert_eq!(result("main"), None);
    }
}

/// A local is described only where its name means something and it has
/// its value (LN-1615): in a lexical block from the end of its
/// declaration's code to the end of its block's, inside the block of the
/// locals declared before it; so a breakpoint on its declaration doesn't
/// show it. A parameter the prologue loads into a register is in its
/// argument word until the load, then in the register.
#[test]
fn a_local_is_in_scope_from_its_declaration_to_its_blocks_end() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[0], target);
        let (s, text) = dwarf_of(&debug.exe, target);
        let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
        let at_line = |line: u32| {
            debug
                .statements
                .iter()
                .filter(|(_, sp)| sp.line == line)
                .map(|(at, _)| text + *at as u64)
                .min()
                .unwrap()
        };
        let inside = |code: &[(u64, u64)], a: u64| code.iter().any(|&(lo, hi)| lo <= a && a < hi);
        // The DIE that holds the DIE at `k`: the last before it one level up.
        let parent = |k: usize| {
            dies[..k]
                .iter()
                .rev()
                .find(|d| d.depth + 1 == dies[k].depth)
                .unwrap()
        };
        let find = |tag: u64, name: &str, after: &str| {
            let from = dies
                .iter()
                .position(|d| d.tag == 0x2e && d.name() == Some(after))
                .unwrap();
            from + dies[from..]
                .iter()
                .position(|d| d.tag == tag && d.name() == Some(name))
                .unwrap()
        };
        // `doubled__metres_i`, declared on line 4: not at line 4's start,
        // in scope at line 5's.
        let k = find(0x34, "doubled__metres_i", "twice__metres_i");
        let block = parent(k);
        assert_eq!(block.tag, 0x0b, "a lexical block");
        let code = code_of(block, &s, text);
        assert!(!inside(&code, at_line(4)), "{code:x?}");
        assert!(inside(&code, at_line(5)), "{code:x?}");
        // `total__count_i`: the loop's item in a block inside its sum's.
        let sum = parent(find(0x34, "sum__count_i", "total__count_i"));
        let item_k = find(0x34, "c__count_i", "total__count_i");
        let item = parent(item_k);
        assert_eq!((sum.tag, item.tag), (0x0b, 0x0b));
        assert!(item.depth > sum.depth);
        assert!(inside(&code_of(item, &s, text), at_line(11)));
        assert!(!inside(&code_of(item, &s, text), at_line(9)));
        assert!(
            !inside(&code_of(item, &s, text), at_line(14)),
            "after its loop"
        );
        assert!(inside(&code_of(sum, &s, text), at_line(14)));
        // The main procedure's locals too, though they are static memory.
        let far = parent(find(0x34, "far__metres_i", "main"));
        assert!(!inside(&code_of(far, &s, text), at_line(35)));
        assert!(inside(&code_of(far, &s, text), at_line(36)));
        // `distance__metres_i` is held in a register: a location list, its
        // argument word (from the CFA) from the routine's start, then the
        // register once the prologue has loaded it.
        let twice = dies
            .iter()
            .find(|d| d.tag == 0x2e && d.name() == Some("twice__metres_i"))
            .unwrap();
        let low = twice.uint(0x11).unwrap();
        let param = &dies[find(0x05, "distance__metres_i", "twice__metres_i")];
        let Some(Val::U(list)) = param.get(0x02) else {
            panic!("a location list: {param:?}")
        };
        let entries = decode_loc(&s[".debug_loc"], *list as usize);
        assert_eq!(entries.len(), 2, "{entries:x?}");
        assert_eq!(text + entries[0].0, low);
        assert_eq!(entries[0].2, vec![0x91, 0x00], "fbreg 0: the CFA");
        assert_eq!(entries[0].1, entries[1].0);
        assert!((0x5c..=0x5f).contains(&entries[1].2[0]), "r12 to r15");
        // The breakpoint on its first line finds it in one place or the
        // other: the load is in the first statement's code.
        assert!(at_line(4) < text + entries[1].1);
    }
}

/// A parameter that may be passed a block or a column takes a step in
/// bytes per dimension (R84), and its type says so (LN-1616): each
/// dimension's `DW_AT_byte_stride`, read from its step's argument word
/// as its count is from its length's; an array laid out row after row
/// has none.
#[test]
fn a_parameter_that_may_be_a_view_has_its_steps() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[2], target);
        let (s, _) = dwarf_of(&debug.exe, target);
        let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
        let by_offset: HashMap<u64, &Die> = dies.iter().map(|d| (d.offset, d)).collect();
        let subranges = |v: &str, tag: u64| -> Vec<&Die> {
            let d = dies
                .iter()
                .find(|d| d.tag == tag && d.name() == Some(v))
                .unwrap();
            let Some(Val::Ref(t)) = d.get(0x49) else {
                panic!("{v}: a type")
            };
            let t = by_offset[t];
            assert_eq!(t.tag, 0x01, "{v}: an array");
            dies.iter()
                .skip_while(|d| d.offset != t.offset)
                .skip(1)
                .take_while(|d| d.depth > t.depth)
                .collect()
        };
        let block = subranges("block__count_i", 0x05);
        assert_eq!(block.len(), 2);
        // The block's argument words: its address, its two lengths, then
        // its two steps, from rbp + 16: each count an artificial variable
        // there (LN-1734), each step an expression reading it.
        for (k, d) in block.iter().enumerate() {
            let o = 16 + 8 * (1 + k as u8);
            let Some(Val::Ref(count)) = d.get(0x37) else {
                panic!("{d:?}")
            };
            let count = by_offset[count];
            let name = format!("block__count_i__length_{k}");
            assert_eq!(count.name(), Some(name.as_str()));
            // From the CFA, rbp + 16.
            assert_eq!(count.get(0x02), Some(&Val::Block(vec![0x91, o - 16])));
            let Some(Val::Block(e)) = d.get(0x51) else {
                panic!("{d:?}")
            };
            assert_eq!((e[0], e[1], e[2]), (0x76, o + 16, 0x06), "stride");
        }
        assert!(subranges("line__count_i", 0x05)[0].get(0x51).is_some());
        // The grid itself is laid out row after row.
        let grid = subranges("grid__count_i", 0x34);
        assert!(grid.iter().all(|d| d.get(0x51).is_none()));
    }
}

/// An outcome (LN-1703) is a structure of its member, then a variant part
/// naming it, with a variant per member, by its value, holding a
/// structure of that member's payloads only, where they are in the
/// record it is lowered to; as Rust describes an enum, and gdb shows the
/// variant in use alone (`{member = PAIR__PROBE_READ, PAIR__PROBE_READ =
/// {low__count_i = 3, high__count_i = 4}}`).
#[test]
fn an_outcome_is_a_variant_part() {
    for &target in ALL {
        let (_, debug) = build_both(&PROGRAMS[3], target);
        let (s, _) = dwarf_of(&debug.exe, target);
        let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
        let by_offset: HashMap<u64, &Die> = dies.iter().map(|d| (d.offset, d)).collect();
        let type_of = |d: &Die| match d.get(0x49) {
            Some(Val::Ref(r)) => by_offset[r],
            other => panic!("{:?} has type {other:?}", d.name()),
        };
        let children = |p: &Die| -> Vec<&Die> {
            dies.iter()
                .skip_while(|d| d.offset != p.offset)
                .skip(1)
                .take_while(|d| d.depth > p.depth)
                .filter(|d| d.depth == p.depth + 1)
                .collect()
        };
        for v in ["span__probe_read", "lost__probe_read", "read__probe_read"] {
            let d = dies.iter().find(|d| d.name() == Some(v)).unwrap();
            let mut t = type_of(d);
            if t.tag == 0x0f {
                t = type_of(t); // passed by address
            }
            assert_eq!(
                (t.tag, t.name(), t.uint(0x0b)),
                (0x13, Some("probe_read"), Some(32))
            );
            let parts = children(t);
            let tags: Vec<u64> = parts.iter().map(|d| d.tag).collect();
            assert_eq!(tags, [0x0d, 0x33], "{v}: the member, then the variant part");
            let member = parts[0];
            assert_eq!(
                (member.name(), member.uint(0x38)),
                (Some("member"), Some(0))
            );
            assert_eq!(type_of(member).tag, 0x04);
            assert_eq!(parts[1].get(0x15), Some(&Val::Ref(member.offset)));
            let mut shapes = Vec::new();
            for variant in children(parts[1]) {
                assert_eq!(variant.tag, 0x19);
                let inner = children(variant);
                assert_eq!(inner.len(), 1);
                let shape = type_of(inner[0]);
                assert_eq!((inner[0].uint(0x38), shape.uint(0x0b)), (Some(0), Some(32)));
                let fields: Vec<String> = children(shape)
                    .iter()
                    .map(|f| format!("{}@{}", f.name().unwrap(), f.uint(0x38).unwrap()))
                    .collect();
                shapes.push(format!(
                    "{}={}:{}",
                    variant.uint(0x16).unwrap(),
                    inner[0].name().unwrap(),
                    fields.join(",")
                ));
            }
            assert_eq!(
                shapes,
                [
                    "0=LEVEL__PROBE_READ:level__metres_q@8",
                    "1=PAIR__PROBE_READ:low__count_i@16,high__count_i@24",
                    "2=MISSING__PROBE_READ:"
                ],
                "{v}"
            );
        }
    }
}

/// Every routine's frame is described (LN-1617), the runtime's too, from
/// the machine code: at each runtime routine's first instruction the
/// CFA is rsp + 8, and in `fail`'s body, after `push rbx; push rsi; sub
/// rsp, 0x88`, it is rsp + 0xa0; a backtrace from any of them walks out.
#[test]
fn every_routines_frame_is_described() {
    for &target in ALL {
        for (name, _, debug) in all_builds(target) {
            let (s, _) = dwarf_of(&debug.exe, target);
            let frame = &s[".debug_frame"];
            let dies = decode_info(&s[".debug_info"], &s[".debug_abbrev"], &s[".debug_str"]);
            let mut described = 0;
            for d in dies
                .iter()
                .filter(|d| d.tag == 0x2e && d.get(0x34).is_some())
            {
                let (Some(low), Some(n)) = (d.uint(0x11), d.name()) else {
                    continue;
                };
                if n == "start" || n == "initialization" {
                    continue;
                }
                let rule = frame_at(frame, low);
                assert_eq!(rule, Some((7, 8, None, Some(-8))), "{name}: {n}");
                described += 1;
                if n == "fail" {
                    let body = frame_at(frame, low + 1 + 1 + 7);
                    assert_eq!(body, Some((7, 0xa0, None, Some(-8))), "{name}: fail");
                }
            }
            assert!(described >= 10, "{name}: {described}");
        }
    }
}

/// The loader accepts the image with its debug sections, and it runs as
/// it does without them: on Windows, and on Linux through WSL.
#[cfg(windows)]
#[test]
fn a_program_with_debug_information_runs_the_same() {
    let dir = std::env::temp_dir().join(format!("lane-dwarf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (_, debug) = build_both(&PROGRAMS[0], Target::WindowsX64);
    let exe = dir.join("values.exe");
    std::fs::write(&exe, &debug.exe).unwrap();
    let out = std::process::Command::new(&exe).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&out.stdout), VALUES_OUTPUT);
    assert_eq!(out.status.code(), Some(0));
    let (_, linux) = build_both(&PROGRAMS[0], Target::LinuxX64);
    std::fs::write(dir.join("values_linux"), &linux.exe).unwrap();
    let wsl = std::process::Command::new("wsl.exe")
        .arg("--cd")
        .arg(&dir)
        .args(["-e", "./values_linux"])
        .output();
    match wsl {
        Ok(o) if o.status.code() != Some(-1) && !o.stdout.is_empty() => {
            assert_eq!(String::from_utf8_lossy(&o.stdout), VALUES_OUTPUT);
            assert_eq!(o.status.code(), Some(0));
        }
        _ => eprintln!("note: wsl.exe is not available, so the Linux executable is not run"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}

// ----- the separate debug file on Linux (LN-1610) -------------------------------------

/// The CRC-32 `.gnu_debuglink` carries, computed bit by bit (the writer
/// uses a table).
fn crc32_bitwise(data: &[u8]) -> u64 {
    let mut crc = 0xffff_ffffu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let low = crc & 1;
            crc >>= 1;
            if low != 0 {
                crc ^= 0xedb8_8320;
            }
        }
    }
    (!crc) as u64
}

/// The program headers: (type, flags, offset, address, file size, memory
/// size, alignment).
fn elf_segments(b: &[u8]) -> Vec<[u64; 7]> {
    let (phoff, phnum) = (u64_at(b, 32) as usize, u16_at(b, 56) as usize);
    (0..phnum)
        .map(|k| {
            let p = phoff + 56 * k;
            [
                u32_at(b, p),
                u32_at(b, p + 4),
                u64_at(b, p + 8),
                u64_at(b, p + 16),
                u64_at(b, p + 32),
                u64_at(b, p + 40),
                u64_at(b, p + 48),
            ]
        })
        .collect()
}

/// `--debug-info` on Linux: the executable is the one without debug
/// information but for the ELF header's three section-header fields, and
/// after its last loaded page, `.gnu_debuglink` and the section headers;
/// the `.debug` file holds the same DWARF as `--debug-info=embedded`
/// writes, with the loaded sections as headers only at the same
/// addresses, and the CRC `.gnu_debuglink` gives is the file's. Both are
/// the same bytes when built again.
#[test]
fn the_debug_file_holds_the_dwarf_and_the_executable_names_it() {
    let place = DebugPlace::Separate {
        name: "values.debug".into(),
    };
    for p in PROGRAMS {
        let (plain, split) = build_placed(p, Target::LinuxX64, place.clone());
        let (_, embedded) = build_both(p, Target::LinuxX64);
        let (exe, file) = (&split.exe, split.debug_file.as_ref().unwrap());
        assert!(plain.debug_file.is_none() && embedded.debug_file.is_none());
        // The executable: the loaded bytes and the headers as without.
        let mut start = exe[..plain.exe.len()].to_vec();
        start[40..48].fill(0);
        start[60..64].fill(0);
        assert!(start == plain.exe, "{}: a loaded byte changed", p.name);
        let page = plain.exe.len().div_ceil(0x1000) * 0x1000;
        assert!(exe[plain.exe.len()..page].iter().all(|&b| b == 0));
        let all = elf_sections(exe);
        let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
        assert!(names.iter().all(|n| !n.starts_with(".debug_")), "{names:?}");
        let link = all.iter().find(|s| s.name == ".gnu_debuglink").unwrap();
        assert!(link.offset as usize >= page && link.flags & 2 == 0);
        let l = &exe[link.offset as usize..(link.offset + link.size) as usize];
        assert_eq!(c_str(l, 0), "values.debug");
        assert_eq!(l.len(), 16 + 4, "the name padded to 4, then the CRC");
        assert_eq!(u32_at(l, 16), crc32_bitwise(file), "{}: the CRC", p.name);
        // The debug file: the embedded build's DWARF, section by section.
        let (ours, _) = dwarf_of(file, Target::LinuxX64);
        let (theirs, _) = dwarf_of(&embedded.exe, Target::LinuxX64);
        assert!(!ours.is_empty());
        assert!(ours == theirs, "{}: the DWARF differs", p.name);
        // Its loaded sections: headers only, at the executable's addresses.
        let fs = elf_sections(file);
        for s in all.iter().filter(|s| s.flags & 2 != 0) {
            let f = fs.iter().find(|f| f.name == s.name).unwrap();
            assert_eq!((f.address, f.size), (s.address, s.size), "{}", s.name);
            assert_eq!(f.flags, (8 << 32) | (s.flags & 0xffff_ffff), "{}", s.name);
        }
        // Its ELF header and program headers: the executable's, each
        // segment with no file bytes.
        assert_eq!(file[..40], exe[..40]);
        let (a, b) = (elf_segments(exe), elf_segments(file));
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            let mut x = *x;
            x[4] = 0;
            assert_eq!(x, *y);
        }
        // Deterministic, both files.
        let (_, again) = build_placed(p, Target::LinuxX64, place.clone());
        assert!(again.exe == split.exe && again.debug_file == split.debug_file);
    }
}

/// The executable with `.gnu_debuglink` runs under WSL with the same
/// output; and `readelf`, when WSL has it, reads the `.debug` file's
/// sections and DWARF without a warning.
#[cfg(windows)]
#[test]
fn the_linux_executable_with_a_debug_file_runs_the_same() {
    let dir = std::env::temp_dir().join(format!("lane-debuglink-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (_, split) = build_placed(
        &PROGRAMS[0],
        Target::LinuxX64,
        DebugPlace::Separate {
            name: "values.debug".into(),
        },
    );
    std::fs::write(dir.join("values"), &split.exe).unwrap();
    std::fs::write(dir.join("values.debug"), split.debug_file.unwrap()).unwrap();
    let wsl = |args: &[&str]| {
        std::process::Command::new("wsl.exe")
            .arg("--cd")
            .arg(&dir)
            .arg("-e")
            .args(args)
            .output()
    };
    match wsl(&["./values"]) {
        Ok(o) if o.status.code() != Some(-1) && !o.stdout.is_empty() => {
            assert_eq!(String::from_utf8_lossy(&o.stdout), VALUES_OUTPUT);
            assert_eq!(o.status.code(), Some(0));
            if let Ok(r) = wsl(&["readelf", "-S", "--debug-dump=line,info", "values.debug"]) {
                if r.status.code() == Some(0) {
                    let err = String::from_utf8_lossy(&r.stderr);
                    assert!(err.trim().is_empty(), "readelf: {err}");
                    let out = String::from_utf8_lossy(&r.stdout);
                    assert!(out.contains("twice__metres_i"), "{out}");
                }
            }
        }
        _ => eprintln!("note: wsl.exe is not available, so the Linux executable is not run"),
    }
    let _ = std::fs::remove_dir_all(&dir);
}
