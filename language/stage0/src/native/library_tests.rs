//! Libraries C calls (R54, LN-023): `library.rs`, `codegen/export.rs` and
//! `object.rs`. The example package `projects/examples/c-interop` is built
//! for both systems; its objects are read back here by readers that share
//! no code with the writers, and its C program, `main.c`, is compiled and
//! run against them: with gcc in WSL for Linux, and with the Microsoft C
//! compiler for Windows, each when it is installed (otherwise a note says
//! the run is skipped). Packages the boundary refuses are built from
//! temporary folders.

use std::path::{Path, PathBuf};
use std::process::Command;

use super::codegen::export::LibraryOutput;
use super::library;

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../projects/examples/c-interop")
}

fn built(target: &str) -> LibraryOutput {
    let o = library::build(&example().join("thermostat.lane"), Some(target));
    match o.built {
        Some((b, _)) => b,
        None => panic!("the example didn't build for {target}:\n{}", o.messages),
    }
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn c_string(b: &[u8], at: usize) -> String {
    let end = b[at..].iter().position(|&c| c == 0).unwrap() + at;
    String::from_utf8(b[at..end].to_vec()).unwrap()
}

/// A folder of its own under the system's temporary folder.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lane_c_library_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_header_declares_every_entry_point_with_its_lane_signature() {
    let b = built("linux-x86-64");
    let h = &b.header;
    for line in [
        "typedef int32_t thermostat__status;",
        "#define THERMOSTAT__OK 0",
        "#define THERMOSTAT__BAD_ARGUMENT 2",
        "#define THERMOSTAT__STOPPED 3",
        "#define THERMOSTAT__HALTED 5",
        "thermostat__status thermostat__init(void);",
        "int64_t thermostat__detail(void);",
        "typedef int32_t thermostat_heater_mode;",
        "#define THERMOSTAT_HIGH__HEATER_MODE 2",
        "    int64_t room__tenths_celsius_i; /* -400 .. 600 */",
        "    uint8_t window_open__flag; /* 0 false, 1 true */",
        "typedef char thermostat_room_state_is_lane_layout[(sizeof(thermostat_room_state) == 24",
        "    && offsetof(thermostat_room_state, window_open__flag) == 16) ? 1 : -1];",
        "thermostat__status thermostat_gap__tenths_celsius_i(const thermostat_room_state *now__room_state, int64_t *result);",
        "thermostat__status thermostat_warmest__tenths_celsius_i(const int64_t *samples__tenths_celsius_i, int64_t samples__tenths_celsius_i_length, int64_t *result);",
        "thermostat__status thermostat_halved__metres_f(double length__metres_f, double *result);",
        "thermostat__status thermostat_living__flag(const char *name__text, int64_t name__text_length, uint8_t *result);",
        "thermostat__status thermostat_report(const thermostat_room_state *now__room_state);",
        "   position__count_i: 0 .. 1_000",
        "   function sample_at__tenths_celsius_i(samples__tenths_celsius_i[] range -400__tenths_celsius_i .. 600__tenths_celsius_i,",
    ] {
        assert!(h.contains(line), "the header lacks `{line}`:\n{h}");
    }
    // The symbols are the entry points, in the `.liner`'s order.
    assert_eq!(b.symbols[0], "thermostat__init");
    assert_eq!(b.symbols[1], "thermostat__detail");
    assert_eq!(b.symbols[2], "thermostat_gap__tenths_celsius_i");
    assert_eq!(b.symbols.len(), 12);
}

#[test]
fn the_elf_object_is_relocatable_with_pc_relative_relocations_only() {
    let b = built("linux-x86-64");
    let o = &b.object;
    assert_eq!(&o[..4], b"\x7fELF");
    assert_eq!(o[4], 2, "ELFCLASS64");
    assert_eq!(u16_at(o, 16), 1, "ET_REL");
    assert_eq!(u16_at(o, 18), 62, "EM_X86_64");
    let shoff = u64_at(o, 40) as usize;
    let shnum = u16_at(o, 60) as usize;
    let shstrndx = u16_at(o, 62) as usize;
    let header = |k: usize| shoff + 64 * k;
    let names_at = u64_at(o, header(shstrndx) + 24) as usize;
    let mut sections = std::collections::HashMap::new();
    for k in 0..shnum {
        let h = header(k);
        let name = c_string(o, names_at + u32_at(o, h) as usize);
        sections.insert(
            name,
            (
                u32_at(o, h + 4),
                u64_at(o, h + 24) as usize,
                u64_at(o, h + 32) as usize,
                k,
            ),
        );
    }
    for s in [
        ".text",
        ".rodata",
        ".data",
        ".bss",
        ".rela.text",
        ".symtab",
        ".strtab",
        ".note.GNU-stack",
    ] {
        assert!(sections.contains_key(s), "no {s} section");
    }
    let (_, _, text_size, _) = sections[".text"];
    let (_, sym_at, sym_size, _) = sections[".symtab"];
    let (_, str_at, _, _) = sections[".strtab"];
    let mut globals = Vec::new();
    for k in 0..sym_size / 24 {
        let s = sym_at + 24 * k;
        let info = o[s + 4];
        if info >> 4 == 1 {
            assert_eq!(info & 0xF, 2, "a global symbol is a function");
            assert_eq!(u16_at(o, s + 6), 1, "in .text");
            let value = u64_at(o, s + 8) as usize;
            let size = u64_at(o, s + 16) as usize;
            assert!(value + size <= text_size);
            globals.push(c_string(o, str_at + u32_at(o, s) as usize));
        }
    }
    assert_eq!(globals, b.symbols, "the globals are the entry points");
    let (_, rela_at, rela_size, _) = sections[".rela.text"];
    assert!(rela_size > 0);
    for k in 0..rela_size / 24 {
        let info = u64_at(o, rela_at + 24 * k + 8);
        assert_eq!(info & 0xFFFF_FFFF, 2, "R_X86_64_PC32");
        let symbol = info >> 32;
        assert!((1..=4).contains(&symbol), "against a section's symbol");
        assert!((u64_at(o, rela_at + 24 * k) as usize) + 4 <= text_size);
    }
}

#[test]
fn the_coff_object_names_its_imports_and_never_ends_the_process() {
    let b = built("windows-x86-64");
    let o = &b.object;
    assert_eq!(u16_at(o, 0), 0x8664, "AMD64");
    let sections = u16_at(o, 2) as usize;
    assert_eq!(sections, 4);
    let symbols_at = u32_at(o, 8) as usize;
    let count = u32_at(o, 12) as usize;
    let strings_at = symbols_at + 18 * count;
    let name = |at: usize| -> String {
        if u32_at(o, at) == 0 {
            c_string(o, strings_at + u32_at(o, at + 4) as usize)
        } else {
            let raw = &o[at..at + 8];
            let end = raw.iter().position(|&c| c == 0).unwrap_or(8);
            String::from_utf8(raw[..end].to_vec()).unwrap()
        }
    };
    let text_size = u32_at(o, 20 + 16) as usize;
    let (mut exports, mut imports) = (Vec::new(), Vec::new());
    let mut k = 0;
    while k < count {
        let s = symbols_at + 18 * k;
        let section = u16_at(o, s + 12);
        let class = o[s + 16];
        if class == 2 && section == 1 {
            assert_eq!(u16_at(o, s + 14), 0x20, "a function");
            assert!((u32_at(o, s + 8) as usize) < text_size);
            exports.push(name(s));
        } else if class == 2 && section == 0 {
            imports.push(name(s));
        }
        k += 1 + o[s + 17] as usize;
    }
    assert_eq!(exports, b.symbols);
    assert!(
        imports.contains(&"__imp_WriteFile".to_string()),
        "{imports:?}"
    );
    assert!(
        imports.contains(&"__imp_GetStdHandle".to_string()),
        "{imports:?}"
    );
    assert!(
        !imports.contains(&"__imp_ExitProcess".to_string()),
        "a library never ends the process: {imports:?}"
    );
    // The relocations of .text: each a REL32 to a known symbol.
    let relocs_at = u32_at(o, 20 + 24) as usize;
    let relocs = u16_at(o, 20 + 32) as usize;
    assert!(relocs > 0);
    for r in 0..relocs {
        let at = relocs_at + 10 * r;
        assert!((u32_at(o, at) as usize) + 4 <= text_size);
        assert!((u32_at(o, at + 4) as usize) < count);
        assert_eq!(u16_at(o, at + 8), 4, "IMAGE_REL_AMD64_REL32");
    }
}

/// The example's C program's output against `main.expected`, and the
/// stop's message on standard error.
fn check_run(stdout: &[u8], stderr: &[u8], status: Option<i32>) {
    let expected = std::fs::read_to_string(example().join("main.expected")).unwrap();
    let stdout = String::from_utf8_lossy(stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(stderr);
    assert_eq!(stdout, expected.replace("\r\n", "\n"), "stderr:\n{stderr}");
    assert!(
        stderr.contains("error[L1001]: first + 5 is past last (first + 2)"),
        "{stderr}"
    );
    assert_eq!(status, Some(0));
}

/// Build `main.c` against `object` in `dir` with gcc in WSL, and run it;
/// `None`, with a note, when WSL or gcc isn't there.
fn run_with_gcc(dir: &Path, object: &str) -> Option<std::process::Output> {
    let gcc = Command::new("wsl.exe")
        .arg("--cd")
        .arg(dir)
        .args(["-e", "sh", "-c", "command -v gcc"])
        .output();
    if !gcc.as_ref().is_ok_and(|o| o.status.success()) {
        eprintln!("note: WSL with gcc is not available, so the C program is not built for Linux");
        return None;
    }
    let build = format!("gcc -std=c11 -Wall -Wextra -Werror -o main main.c {object} -lm && ./main");
    Some(
        Command::new("wsl.exe")
            .arg("--cd")
            .arg(dir)
            .args(["-e", "sh", "-c", &build])
            .output()
            .unwrap(),
    )
}

/// The Microsoft C compiler's environment script, if Visual Studio's C
/// tools are installed.
fn vcvars() -> Option<PathBuf> {
    let vswhere =
        Path::new(r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe");
    let out = Command::new(vswhere)
        .args([
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationPath",
        ])
        .output()
        .ok()?;
    let root = String::from_utf8(out.stdout).ok()?;
    let bat = Path::new(root.trim()).join(r"VC\Auxiliary\Build\vcvars64.bat");
    bat.is_file().then_some(bat)
}

/// Build `main.c` against `object` in `dir` with the Microsoft C compiler,
/// warnings as errors, and run it; `None`, with a note, when it isn't
/// installed.
fn run_with_cl(dir: &Path, object: &str) -> Option<std::process::Output> {
    let Some(vcvars) = vcvars() else {
        eprintln!("note: the Microsoft C compiler is not installed, so the C program is not built for Windows");
        return None;
    };
    let script = format!(
        "@cd /d \"{}\"\r\n@call \"{}\" >nul 2>nul\r\n@cl /nologo /W4 /WX main.c {object} /Femain.exe >build.log 2>&1\r\n",
        dir.display(),
        vcvars.display()
    );
    std::fs::write(dir.join("build.bat"), script).unwrap();
    let status = Command::new("cmd")
        .arg("/c")
        .arg(dir.join("build.bat"))
        .status()
        .unwrap();
    let log = std::fs::read_to_string(dir.join("build.log")).unwrap_or_default();
    assert!(status.success(), "cl failed:\n{log}");
    Some(Command::new(dir.join("main.exe")).output().unwrap())
}

#[test]
fn a_c_program_calls_the_library_on_linux() {
    let b = built("linux-x86-64");
    let dir = scratch("linux");
    std::fs::write(dir.join("thermostat.o"), &b.object).unwrap();
    std::fs::write(dir.join("thermostat.h"), &b.header).unwrap();
    std::fs::copy(example().join("main.c"), dir.join("main.c")).unwrap();
    if let Some(out) = run_with_gcc(&dir, "thermostat.o") {
        check_run(&out.stdout, &out.stderr, out.status.code());
    }
}

#[test]
fn a_c_program_calls_the_library_on_windows() {
    if !cfg!(windows) {
        return;
    }
    let b = built("windows-x86-64");
    let dir = scratch("windows");
    std::fs::write(dir.join("thermostat.obj"), &b.object).unwrap();
    std::fs::write(dir.join("thermostat.h"), &b.header).unwrap();
    std::fs::copy(example().join("main.c"), dir.join("main.c")).unwrap();
    if let Some(out) = run_with_cl(&dir, "thermostat.obj") {
        check_run(&out.stdout, &out.stderr, out.status.code());
    }
}

/// A package whose boundary has every kind of leaf the example lacks: a
/// record inside a record, a text field, a float 32, bits, a choice field,
/// an array field, a two-dimensional array parameter, array and text
/// results, of fixed lengths and of lengths known only when running, and
/// nullable values and records (LN-2328), and fixed-point values as their
/// steps (LN-2327).
const PROBES_LINER: &str = r#"unit volts float 32;
unit metres;
type tag_name is text[8__count_i];

choice light {
    RED__LIGHT,
    GREEN__LIGHT,
}

record point {
    x__metres_i range -1_000__metres_i .. 1_000__metres_i;
    y__metres_i range -1_000__metres_i .. 1_000__metres_i;
}

record probe {
    at__point;
    name__tag_name;
    level__volts_f;
    colour__light;
    mask__bits16;
    counts__count_i[3__count_i] range 0 .. 9__count_i;
    on__flag;
}

function moved__probe(old__probe, by__metres_i range -10__metres_i .. 10__metres_i);
function total__count_i(grid__count_i[row:][column:] range 0 .. 9__count_i) range 0 .. 9_000_000__count_i;
function boosted__volts_f(level__volts_f);
function flipped__bits16(mask__bits16);
function tagged__flag(old__probe, tag__text[]);
function spread__count_i(base__count_i range 0 .. 100__count_i) range 0 .. 200__count_i;
function halves__volts_f(level__volts_f);
function label__text(hot__flag);
function firsts__count_i(many__flag) range 0 .. 9__count_i;
function or_default__count_i(limit__count_i_n range 0 .. 10__count_i) range 0 .. 10__count_i;
function halved__volts_f_n(level__volts_f_n);
function nudged__point_n(old__point_n);
function doubled__metres_q(length__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.01) range -20.0__metres_q .. 20.0__metres_q delta 0.01;

record gauge {
    level__metres_q range 0.0 .. 5.0__metres_q delta 0.5;
    ok__flag;
}

function kept__gauge(old__gauge);
"#;

const PROBES_LANE: &str = r#"function moved__probe(old__probe, by__metres_i range -10__metres_i .. 10__metres_i) {
    constant X__METRES_I := minimum(maximum(old__probe.at__point.x__metres_i + by__metres_i,
            -1_000__metres_i), 1_000__metres_i);
    return probe {
        at__point := point {
            x__metres_i := X__METRES_I,
            y__metres_i := old__probe.at__point.y__metres_i,
        },
        name__tag_name := old__probe.name__tag_name,
        level__volts_f := old__probe.level__volts_f,
        colour__light := GREEN__LIGHT,
        mask__bits16 := old__probe.mask__bits16,
        counts__count_i := old__probe.counts__count_i,
        on__flag := not old__probe.on__flag,
    };
} end moved__probe;

function total__count_i(grid__count_i[row:][column:] range 0 .. 9__count_i) range 0 .. 9_000_000__count_i {
    return grid__count_i.sum();
} end total__count_i;

function boosted__volts_f(level__volts_f) {
    return level__volts_f * 2.0__count_f;
} end boosted__volts_f;

function flipped__bits16(mask__bits16) {
    return not mask__bits16;
} end flipped__bits16;

function tagged__flag(old__probe, tag__text[]) {
    return old__probe.name__tag_name == tag__text;
} end tagged__flag;

function spread__count_i(base__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    variable grid__count_i[row: 2__count_i][column: 3__count_i] range 0 .. 200__count_i := { all := base__count_i };
    grid__count_i[row: first][column: first + 1__count_i] := base__count_i + 1__count_i;
    grid__count_i[row: first + 1__count_i][column: first + 2__count_i] := base__count_i * 2__count_i;
    return grid__count_i;
} end spread__count_i;

function halves__volts_f(level__volts_f) {
    variable parts__volts_f[3__count_i] := { all := level__volts_f };
    parts__volts_f[first + 1__count_i] := level__volts_f / 2.0__count_f;
    parts__volts_f[first + 2__count_i] := level__volts_f / 4.0__count_f;
    return parts__volts_f;
} end halves__volts_f;

function label__text(hot__flag) {
    variable word__text[8__count_i] := "mild";
    start context_hot if hot__flag {
        word__text := "hot!!";
        leave context_hot;
    } end context_hot;
    return word__text;
} end label__text;

function firsts__count_i(many__flag) range 0 .. 9__count_i {
    variable few__count_i[2__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    variable lots__count_i[4__count_i] range 0 .. 9__count_i := { all := 2__count_i };
    start context_many if many__flag {
        return lots__count_i;
    } end context_many;
    return few__count_i;
} end firsts__count_i;

function or_default__count_i(limit__count_i_n range 0 .. 10__count_i) range 0 .. 10__count_i {
    start context_some if limit__count_i_n is not null {
        return limit__count_i_n;
    } end context_some;
    return 7__count_i;
} end or_default__count_i;

function halved__volts_f_n(level__volts_f_n) {
    start context_some if level__volts_f_n is not null {
        return level__volts_f_n / 2.0__count_f;
    } end context_some;
    return null;
} end halved__volts_f_n;

function nudged__point_n(old__point_n) {
    start context_some if old__point_n is not null {
        return point {
            x__metres_i := minimum(old__point_n.x__metres_i + 1__metres_i, 1_000__metres_i),
            y__metres_i := old__point_n.y__metres_i,
        };
    } end context_some;
    return null;
} end nudged__point_n;

function doubled__metres_q(length__metres_q range -10.0__metres_q .. 10.0__metres_q delta 0.01) range -20.0__metres_q .. 20.0__metres_q delta 0.01 {
    return length__metres_q + length__metres_q;
} end doubled__metres_q;

function kept__gauge(old__gauge) {
    return gauge {
        level__metres_q := old__gauge.level__metres_q,
        ok__flag := not old__gauge.ok__flag,
    };
} end kept__gauge;
"#;

const PROBES_MAIN: &str = r#"#include <stdio.h>
#include <string.h>
#include "probes.h"

static void show(const char *what, probes__status status) {
    printf("%s: status %d, detail %lld\n", what, (int)status, (long long)probes__detail());
}

int main(void) {
    probes_probe p;
    probes_probe out;
    int64_t grid[2][3] = {{1, 2, 3}, {4, 5, 6}};
    int64_t total = 0;
    float boosted = 0;
    uint16_t flipped = 0;
    uint8_t tagged = 9;
    int64_t spread[PROBES_SPREAD__COUNT_I_RESULT_LENGTH_1][PROBES_SPREAD__COUNT_I_RESULT_LENGTH_2];
    float parts[PROBES_HALVES__VOLTS_F_RESULT_LENGTH];
    char word[PROBES_LABEL__TEXT_RESULT_CAPACITY];
    int64_t firsts[PROBES_FIRSTS__COUNT_I_RESULT_CAPACITY];
    int64_t length = -1;
    int64_t limit = 3;
    int64_t chosen = -1;
    float half = -1.0f;
    uint8_t present = 9;
    probes_point at = {41, -2};
    probes_point nudged = {0, 0};
    probes_gauge gauge = {10, 0};
    probes_gauge kept = {0, 0};
    setvbuf(stdout, NULL, _IONBF, 0);
    memset(&p, 0x55, sizeof p); /* padding full of junk */
    p.at__point.x__metres_i = 995;
    p.at__point.y__metres_i = -3;
    p.name__tag_name.length = 3;
    memcpy(p.name__tag_name.characters, "abcXXXXX", 8);
    p.level__volts_f = 1.25f;
    p.colour__light = PROBES_RED__LIGHT;
    p.mask__bits16 = 0x00F0;
    p.counts__count_i[0] = 1;
    p.counts__count_i[1] = 2;
    p.counts__count_i[2] = 9;
    p.on__flag = 1;
    show("init", probes__init());
    show("moved", probes_moved__probe(&p, 10, &out));
    printf("x %lld y %lld name %.*s level %.2f colour %d mask %x counts %lld %lld %lld on %d\n",
           (long long)out.at__point.x__metres_i, (long long)out.at__point.y__metres_i,
           (int)out.name__tag_name.length, out.name__tag_name.characters, out.level__volts_f,
           (int)out.colour__light, out.mask__bits16, (long long)out.counts__count_i[0],
           (long long)out.counts__count_i[1], (long long)out.counts__count_i[2], out.on__flag);
    show("tagged abc", probes_tagged__flag(&p, "abc", 3, &tagged));
    printf("tagged %d\n", tagged);
    show("tagged abd", probes_tagged__flag(&p, "abd", 3, &tagged));
    printf("tagged %d\n", tagged);
    show("total", probes_total__count_i(&grid[0][0], 2, 3, &total));
    printf("total %lld\n", (long long)total);
    show("negative length", probes_total__count_i(&grid[0][0], 2, -1, &total));
    grid[1][2] = 10;
    show("cell too big", probes_total__count_i(&grid[0][0], 2, 3, &total));
    show("boosted", probes_boosted__volts_f(1.5f, &boosted));
    printf("boosted %.2f\n", boosted);
    show("flipped", probes_flipped__bits16(0x00F0, &flipped));
    printf("flipped %x\n", flipped);
    show("spread", probes_spread__count_i(7, &spread[0][0]));
    printf("spread %lld %lld %lld / %lld %lld %lld\n", (long long)spread[0][0],
           (long long)spread[0][1], (long long)spread[0][2], (long long)spread[1][0],
           (long long)spread[1][1], (long long)spread[1][2]);
    show("spread too big", probes_spread__count_i(101, &spread[0][0]));
    show("halves", probes_halves__volts_f(3.0f, parts));
    printf("halves %.2f %.2f %.2f\n", parts[0], parts[1], parts[2]);
    show("null result", probes_halves__volts_f(3.0f, NULL));
    show("label hot", probes_label__text(1, word, &length));
    printf("label %.*s (%lld)\n", (int)length, word, (long long)length);
    show("label mild", probes_label__text(0, word, &length));
    printf("label %.*s (%lld)\n", (int)length, word, (long long)length);
    show("firsts many", probes_firsts__count_i(1, firsts, &length));
    printf("firsts %lld %lld %lld %lld (%lld)\n", (long long)firsts[0], (long long)firsts[1],
           (long long)firsts[2], (long long)firsts[3], (long long)length);
    show("firsts few", probes_firsts__count_i(0, firsts, &length));
    printf("firsts %lld %lld (%lld)\n", (long long)firsts[0], (long long)firsts[1], (long long)length);
    show("null length", probes_firsts__count_i(0, firsts, NULL));
    show("or default given", probes_or_default__count_i(&limit, &chosen));
    printf("or default %lld\n", (long long)chosen);
    show("or default null", probes_or_default__count_i(NULL, &chosen));
    printf("or default %lld\n", (long long)chosen);
    limit = 11;
    show("limit too big", probes_or_default__count_i(&limit, &chosen));
    show("halved", probes_halved__volts_f_n(&parts[0], &half, &present));
    printf("halved %.2f present %d\n", half, present);
    show("halved null", probes_halved__volts_f_n(NULL, &half, &present));
    printf("halved %.2f present %d\n", half, present);
    show("nudged", probes_nudged__point_n(&at, &nudged, &present));
    printf("nudged %lld %lld present %d\n", (long long)nudged.x__metres_i,
           (long long)nudged.y__metres_i, present);
    show("nudged null", probes_nudged__point_n(NULL, &nudged, &present));
    printf("nudged %lld %lld present %d\n", (long long)nudged.x__metres_i,
           (long long)nudged.y__metres_i, present);
    show("null present", probes_nudged__point_n(NULL, &nudged, NULL));
    show("doubled", probes_doubled__metres_q(-125, &total));
    printf("doubled %lld\n", (long long)total);
    show("doubled too long", probes_doubled__metres_q(1001, &total));
    show("kept", probes_kept__gauge(&gauge, &kept));
    printf("kept %lld %d\n", (long long)kept.level__metres_q, kept.ok__flag);
    gauge.level__metres_q = 11;
    show("gauge too high", probes_kept__gauge(&gauge, &kept));
    p.counts__count_i[1] = 10;
    show("count too big", probes_moved__probe(&p, 1, &out));
    p.counts__count_i[1] = 2;
    p.name__tag_name.length = 9;
    show("name too long", probes_moved__probe(&p, 1, &out));
    p.name__tag_name.length = 3;
    p.colour__light = 2;
    show("bad colour", probes_moved__probe(&p, 1, &out));
    p.colour__light = 1;
    p.at__point.y__metres_i = 1001;
    show("y too big", probes_moved__probe(&p, 1, &out));
    p.at__point.y__metres_i = 0;
    show("by too big", probes_moved__probe(&p, 11, &out));
    show("null record", probes_moved__probe(NULL, 1, &out));
    return 0;
}
"#;

const PROBES_EXPECTED: &str = "init: status 0, detail 0
moved: status 0, detail 0
x 1000 y -3 name abc level 1.25 colour 1 mask f0 counts 1 2 9 on 0
tagged abc: status 0, detail 0
tagged 1
tagged abd: status 0, detail 0
tagged 0
total: status 0, detail 0
total 21
negative length: status 2, detail 1
cell too big: status 2, detail 1
boosted: status 0, detail 0
boosted 3.00
flipped: status 0, detail 0
flipped ff0f
spread: status 0, detail 0
spread 7 8 7 / 7 7 14
spread too big: status 2, detail 1
halves: status 0, detail 0
halves 3.00 1.50 0.75
null result: status 2, detail 2
label hot: status 0, detail 0
label hot!! (5)
label mild: status 0, detail 0
label mild (4)
firsts many: status 0, detail 0
firsts 2 2 2 2 (4)
firsts few: status 0, detail 0
firsts 1 1 (2)
null length: status 2, detail 3
or default given: status 0, detail 0
or default 3
or default null: status 0, detail 0
or default 7
limit too big: status 2, detail 1
halved: status 0, detail 0
halved 1.50 present 1
halved null: status 0, detail 0
halved 0.00 present 0
nudged: status 0, detail 0
nudged 42 -2 present 1
nudged null: status 0, detail 0
nudged 0 0 present 0
null present: status 2, detail 3
doubled: status 0, detail 0
doubled -250
doubled too long: status 2, detail 1
kept: status 0, detail 0
kept 10 1
gauge too high: status 2, detail 1
count too big: status 2, detail 1
name too long: status 2, detail 1
bad colour: status 2, detail 1
y too big: status 2, detail 1
by too big: status 2, detail 2
null record: status 2, detail 1
";

/// The probes package built for `target` in a scratch folder named
/// `name`, with its object, header and C program beside it.
fn probes(name: &str, target: &str, object: &str) -> PathBuf {
    let dir = scratch(name);
    std::fs::write(
        dir.join("lane.bakery"),
        "project p {\n    lane: \"0.0.1\",\n}\n",
    )
    .unwrap();
    std::fs::write(dir.join("probes.liner"), PROBES_LINER).unwrap();
    std::fs::write(dir.join("probes.lane"), PROBES_LANE).unwrap();
    std::fs::write(dir.join("main.c"), PROBES_MAIN).unwrap();
    let o = library::build(&dir.join("probes.lane"), Some(target));
    let Some((b, _)) = o.built else {
        panic!(
            "the probes package didn't build for {target}:\n{}",
            o.messages
        );
    };
    std::fs::write(dir.join(object), &b.object).unwrap();
    std::fs::write(dir.join("probes.h"), &b.header).unwrap();
    for line in [
        "probes_doubled__metres_q(int64_t length__metres_q, int64_t *result);",
        "   length__metres_q: steps of 0.01 (-1_000 .. 1_000 steps: -10.00 .. 10.00)",
        "    int64_t level__metres_q; /* steps of 0.5 (0 .. 10 steps: 0.0 .. 5.0) */",
    ] {
        assert!(
            b.header.contains(line),
            "the header lacks `{line}`:\n{}",
            b.header
        );
    }
    dir
}

fn check_probes(out: std::process::Output) {
    let stdout = String::from_utf8_lossy(&out.stdout).replace("\r\n", "\n");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert_eq!(stdout, PROBES_EXPECTED, "stderr:\n{stderr}");
    assert_eq!(out.status.code(), Some(0), "stderr:\n{stderr}");
}

#[test]
fn every_kind_of_boundary_value_crosses_and_is_checked_on_linux() {
    let dir = probes("probes_linux", "linux-x86-64", "probes.o");
    if let Some(out) = run_with_gcc(&dir, "probes.o") {
        check_probes(out);
    }
}

#[test]
fn every_kind_of_boundary_value_crosses_and_is_checked_on_windows() {
    if !cfg!(windows) {
        return;
    }
    let dir = probes("probes_windows", "windows-x86-64", "probes.obj");
    if let Some(out) = run_with_cl(&dir, "probes.obj") {
        check_probes(out);
    }
}

/// Build a package `p` in a project of its own, from its `.liner` and
/// body (no `.liner` when `spec` is `None`): the messages.
fn refusal(name: &str, spec: Option<&str>, body: &str, target: Option<&str>) -> String {
    let dir = scratch(name);
    std::fs::write(
        dir.join("lane.bakery"),
        "project p {\n    lane: \"0.0.1\",\n}\n",
    )
    .unwrap();
    if let Some(s) = spec {
        std::fs::write(dir.join("p.liner"), s).unwrap();
    }
    std::fs::write(dir.join("p.lane"), body).unwrap();
    let o = library::build(&dir.join("p.lane"), target);
    assert!(o.built.is_none(), "{name} built");
    o.messages
}

#[test]
fn the_boundary_refuses_what_it_cannot_check() {
    let body = "function twice__count_i(n__count_i range 0 .. 10__count_i) range 0 .. 20__count_i {\n    return n__count_i * 2__count_i;\n} end twice__count_i;\n";
    let spec =
        "function twice__count_i(n__count_i range 0 .. 10__count_i) range 0 .. 20__count_i;\n";
    let m = refusal("no_spec", None, body, None);
    assert!(
        m.contains("error[L1420]") && m.contains("is not a package"),
        "{m}"
    );
    let m = refusal(
        "nothing_listed",
        Some("constant LIMIT__COUNT_I := 4__count_i;\n"),
        body,
        None,
    );
    assert!(
        m.contains("error[L1420]") && m.contains("lists no function"),
        "{m}"
    );
    let m = refusal("cortex", Some(spec), body, Some("cortex-m4"));
    assert!(m.contains("error[L1423]"), "{m}");
    let m = refusal(
        "fixed",
        Some("unit metres;\nconstant LIMIT__METRES_Q delta 0.5 := 10.0__metres_q;\nfunction half__metres_q(x__metres_q range 0.0 .. LIMIT__METRES_Q delta 0.5) range 0.0 .. 10.0__metres_q delta 0.5;\n"),
        "function half__metres_q(x__metres_q range 0.0 .. LIMIT__METRES_Q delta 0.5) range 0.0 .. 10.0__metres_q delta 0.5 {\n    return x__metres_q;\n} end half__metres_q;\n",
        Some("linux-x86-64"),
    );
    assert!(
        m.contains("error[L1421]") && m.contains("fixed-point"),
        "{m}"
    );
    let m = refusal(
        "process",
        Some("procedure arguments__count_i(void) range 0 .. 1_000__count_i;\n"),
        "procedure arguments__count_i(void) range 0 .. 1_000__count_i {\n    return minimum(argument_count(), 1_000__count_i);\n} end arguments__count_i;\n",
        Some("linux-x86-64"),
    );
    assert!(
        m.contains("error[L1422]") && m.contains("argument_count"),
        "{m}"
    );
}

/// `--checks none` (LN-2335): the example keeps a check that fails (a
/// sample past the end), so its proven build is refused; a package whose
/// every check is proven builds.
#[test]
fn a_proven_library_builds_only_when_every_check_is_proven() {
    use crate::checks_option::Checks;
    let o = library::build_checked(
        &example().join("thermostat.lane"),
        Some("linux-x86-64"),
        Checks::None,
    );
    assert!(o.built.is_none(), "the example's proven build was built");
    assert!(o.messages.contains("L0853"), "{}", o.messages);
    assert!(
        o.messages.contains("proven build refused"),
        "{}",
        o.messages
    );
    let dir = scratch("proven");
    std::fs::write(
        dir.join("lane.bakery"),
        "project p {\n    lane: \"0.0.1\",\n}\n",
    )
    .unwrap();
    let signature =
        "function doubled__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 200__count_i";
    std::fs::write(dir.join("p.liner"), format!("{signature};\n")).unwrap();
    std::fs::write(
        dir.join("p.lane"),
        format!("{signature} {{\n    return x__count_i * 2__count_i;\n}} end doubled__count_i;\n"),
    )
    .unwrap();
    let o = library::build_checked(&dir.join("p.lane"), Some("windows-x86-64"), Checks::None);
    assert!(o.built.is_some(), "{}", o.messages);
    // A precondition is proved at each call in a proven build, and C's
    // calls are proved nowhere (LN-2337).
    let dir = scratch("proven_requires");
    std::fs::write(
        dir.join("lane.bakery"),
        "project p {\n    lane: \"0.0.1\",\n}\n",
    )
    .unwrap();
    let requires = "-- requires x__count_i > 0;";
    std::fs::write(dir.join("p.liner"), format!("{signature}\n{requires}\n")).unwrap();
    std::fs::write(
        dir.join("p.lane"),
        format!("{signature}\n{requires}\n{{\n    return x__count_i * 2__count_i;\n}} end doubled__count_i;\n"),
    )
    .unwrap();
    let o = library::build_checked(&dir.join("p.lane"), Some("windows-x86-64"), Checks::None);
    assert!(
        o.built.is_none(),
        "a proven library trusted C with a precondition"
    );
    assert!(o.messages.contains("error[L1424]"), "{}", o.messages);
    let o = library::build_checked(&dir.join("p.lane"), Some("windows-x86-64"), Checks::Needed);
    assert!(o.built.is_some(), "{}", o.messages);
}

/// LLVM's linker, as rustup installs it beside the compiler, if it is
/// there: `rustc --print sysroot`, then `lib/rustlib/<host>/bin`.
fn rust_lld() -> Option<PathBuf> {
    let out = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()
        .ok()?;
    let sysroot = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
    let exe = if cfg!(windows) {
        "rust-lld.exe"
    } else {
        "rust-lld"
    };
    std::fs::read_dir(sysroot.join("lib").join("rustlib"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path().join("bin").join(exe))
        .find(|p| p.is_file())
}

/// A linker that shares no code with ours takes the ELF object, into an
/// executable and into a shared library (whose code must be independent
/// of where it is loaded), with no symbol left undefined: this runs
/// where WSL doesn't (LN-2336).
#[test]
fn a_linker_takes_the_elf_object() {
    let Some(lld) = rust_lld() else {
        eprintln!("note: rust-lld is not installed, so the ELF object is not linked");
        return;
    };
    let b = built("linux-x86-64");
    let dir = scratch("lld");
    std::fs::write(dir.join("thermostat.o"), &b.object).unwrap();
    for (out, how) in [
        ("thermostat.elf", ["-static", "-e", "thermostat__init"]),
        ("thermostat.so", ["-shared", "--no-undefined", "-soname=t"]),
    ] {
        let o = Command::new(&lld)
            .args(["-flavor", "gnu"])
            .arg(dir.join("thermostat.o"))
            .args(how)
            .arg("-o")
            .arg(dir.join(out))
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "rust-lld refused the object ({out}):\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
}
