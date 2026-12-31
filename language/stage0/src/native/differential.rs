//! Differential tests: each program runs on the Lane VM (the reference,
//! as `lane run` does) and as a native executable built by `lane build`.
//! Standard output, the error report on standard error (code, message,
//! and source line, rendered exactly as `lane run` renders it), and the
//! exit code must all match.
//!
//! Every program is built for Windows and for Linux. The Linux executable
//! runs in WSL (`wsl.exe`) when it is installed; otherwise those runs are
//! skipped, with a message saying so.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::target::Target;
use crate::diag::render_human;
use crate::tests as shared;
use crate::Recipe;

/// The file name used in error reports by both engines.
const FILE: &str = "program.lane";

#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    stdout: String,
    stderr: String,
    exit: i32,
}

/// A fresh directory holding `files`, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str, files: &[(&str, &[u8])]) -> Dir {
        let dir = std::env::temp_dir().join(format!("lane-diff-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (file, bytes) in files {
            std::fs::write(dir.join(file), bytes).unwrap();
        }
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn on_vm(src: &str, entry: &str, dir: &Path) -> Outcome {
    on_vm_with(src, &[], entry, dir)
}

/// The front end every program here goes through: with a bakery whose
/// one format, `exact` (no keys), shows a float's every digit, since a
/// float in a hole names a format (LN-960). A format no hole names emits
/// nothing, so other programs build as they would without it.
fn front(src: &str, recipes: &[Recipe]) -> (crate::ast::Program, Vec<crate::diag::Diagnostic>) {
    crate::front_end_formats(src, recipes, &crate::tests::exact_format())
}

fn on_vm_with(src: &str, recipes: &[Recipe], entry: &str, dir: &Path) -> Outcome {
    let mut out = Vec::new();
    let (program, diags) = front(src, recipes);
    let result = crate::run_checked(program, diags, entry, dir.to_path_buf(), &mut out);
    let (stderr, exit) = match result {
        Ok(_) => (String::new(), 0),
        Err(diags) => (
            diags.iter().map(|d| render_human(d, FILE, src)).collect(),
            i32::from(crate::diag::exit::of_failure(&diags)),
        ),
    };
    Outcome {
        stdout: String::from_utf8(out).unwrap(),
        stderr,
        exit,
    }
}

fn build(src: &str, entry: &str) -> Result<Vec<u8>, String> {
    build_with(src, &[], entry)
}

fn build_with(src: &str, recipes: &[Recipe], entry: &str) -> Result<Vec<u8>, String> {
    build_for(src, recipes, entry, Target::WindowsX64)
}

fn build_for(
    src: &str,
    recipes: &[Recipe],
    entry: &str,
    target: Target,
) -> Result<Vec<u8>, String> {
    let (program, diags) = front(src, recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors: {errors:#?}");
    let files = vec![(FILE.to_string(), src.to_string())];
    super::codegen::build_files_for(&program, entry, files, target)
        .map(|o| o.exe)
        .map_err(|d| render_human(&d, FILE, src))
}

/// Whether Linux executables can run here: `wsl.exe` starts and runs a
/// command. Asked once; when it can't, say so once.
fn wsl() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let ok = std::process::Command::new("wsl.exe")
            .args(["-e", "true"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!(
                "note: wsl.exe is not available, so the Linux executables are built but not run"
            );
        }
        ok
    })
}

/// Run the Linux executable `exe` in WSL from `dir` (where the files it
/// reads are), or `None` when WSL isn't available.
fn run_linux(name: &str, exe: &[u8], dir: &Path) -> Option<Outcome> {
    let path = dir.join(name);
    std::fs::write(&path, exe).unwrap();
    if !wsl() {
        return None;
    }
    let out = std::process::Command::new("wsl.exe")
        .arg("--cd")
        .arg(dir)
        .args(["-e", &format!("./{name}")])
        .output()
        .unwrap();
    Some(Outcome {
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
        exit: out.status.code().unwrap_or(-1),
    })
}

/// `native_with`, as a Linux executable: `None` when WSL isn't available.
fn linux_with(
    name: &str,
    src: &str,
    recipes: &[Recipe],
    entry: &str,
    dir: &Path,
) -> Option<Outcome> {
    let exe = build_for(src, recipes, entry, Target::LinuxX64)
        .unwrap_or_else(|e| panic!("{name}: Linux build failed:\n{e}"));
    run_linux(&format!("{name}_linux"), &exe, dir)
}

fn native(name: &str, src: &str, entry: &str, dir: &Path) -> Outcome {
    native_with(name, src, &[], entry, dir)
}

fn native_with(name: &str, src: &str, recipes: &[Recipe], entry: &str, dir: &Path) -> Outcome {
    let exe =
        build_with(src, recipes, entry).unwrap_or_else(|e| panic!("{name}: build failed:\n{e}"));
    let path = dir.join(format!("{name}.exe"));
    std::fs::write(&path, exe).unwrap();
    let out = std::process::Command::new(&path).output().unwrap();
    Outcome {
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
        exit: out.status.code().unwrap_or(-1),
    }
}

/// Run `src` on both engines, require identical outcomes, and return it.
fn same(name: &str, src: &str, entry: &str, files: &[(&str, &[u8])]) -> Outcome {
    same_with(name, src, &[], entry, files)
}

/// `same`, with these recipes.
fn same_with(
    name: &str,
    src: &str,
    recipes: &[Recipe],
    entry: &str,
    files: &[(&str, &[u8])],
) -> Outcome {
    let dir = Dir::new(name, files);
    let vm = on_vm_with(src, recipes, entry, &dir.0);
    let native = native_with(name, src, recipes, entry, &dir.0);
    assert_eq!(native, vm, "{name}: native and VM disagree");
    if let Some(linux) = linux_with(name, src, recipes, entry, &dir.0) {
        assert_eq!(linux, vm, "{name}: Linux and VM disagree");
    }
    // With `LANE_WASM_DIFF=1`, as WebAssembly too (`../wasm/tests.rs`).
    if crate::wasm::tests::everywhere() {
        let (program, _) = front(src, recipes);
        let sources = vec![(FILE.to_string(), src.to_string())];
        let vm = (vm.stdout.as_str(), vm.stderr.as_str(), vm.exit);
        let render = |d: &crate::diag::Diagnostic| crate::render(d, FILE, src, recipes);
        crate::wasm::tests::also(name, &program, entry, sources, files, vm, &render);
    }
    native
}

fn ok(name: &str, src: &str, entry: &str, files: &[(&str, &[u8])], stdout: &str) {
    let o = same(name, src, entry, files);
    assert_eq!((o.stdout.as_str(), o.exit), (stdout, 0), "{name}");
}

/// `ok` for a program using the test recipe `shared::TYPES`.
fn typed_ok(name: &str, src: &str, stdout: &str) {
    let o = same_with(name, src, &shared::types(), "main", &[]);
    assert_eq!(
        (o.stdout.as_str(), o.exit),
        (stdout, 0),
        "{name}:\n{}",
        o.stderr
    );
}

/// A program using `shared::TYPES` that stops with `code` at `line`.
fn typed_fails(name: &str, src: &str, code: &str, line: u32) -> Outcome {
    let o = same_with(name, src, &shared::types(), "main", &[]);
    assert_eq!(o.exit, 70, "{name}");
    assert_eq!(
        error_at(&o),
        (code.to_string(), line),
        "{name}:\n{}",
        o.stderr
    );
    o
}

/// The error code and line of a failed run.
fn error_at(o: &Outcome) -> (String, u32) {
    let code = o
        .stderr
        .split(['[', ']'])
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let line = o
        .stderr
        .lines()
        .nth(1)
        .and_then(|l| l.rsplit(':').nth(1))
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    (code, line)
}

/// A program with a type error certain from its text: the checker reports
/// it (L0834), so neither engine runs it and no stop is compiled (R100).
fn check_fails(src: &str, line: u32) {
    let (_, diags) = front(src, &[]);
    let errors: Vec<(&str, u32)> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| (d.code, d.span.line))
        .collect();
    assert_eq!(errors, vec![("L0834", line)], "{src}");
}

fn fails(name: &str, src: &str, files: &[(&str, &[u8])], code: &str, line: u32) -> Outcome {
    let o = same(name, src, "main", files);
    assert_eq!(o.exit, 70, "{name}");
    assert_eq!(
        error_at(&o),
        (code.to_string(), line),
        "{name}:\n{}",
        o.stderr
    );
    o
}

#[test]
fn stage0_test_programs_match_the_vm() {
    // Some programs call with a precondition that fails when they run, to
    // test that check: L0909 off for them (LN-601).
    crate::ranges::allow_unshown_here(true);
    ok(
        "contexts",
        shared::CONTEXTS_GUARDS_AND_CALLS,
        "main",
        &[],
        "110\n16\n2\n-3\nlane\n",
    );
    fails("bounds", shared::CHECK_BOUNDS, &[], "L1001", 3);
    ok(
        "divide",
        shared::CHECK_DIVIDE,
        "main",
        &[],
        "3\n1\n-1\n1\n2\n",
    );
    fails("zero", shared::CHECK_ZERO, &[], "L1002", 3);
    ok("ordered", shared::CHECK_ORDERED, "main", &[], "1\n4\n");
    ok("if_while", shared::IF_AND_WHILE, "main", &[], "10\n6\n");
    let o = fails(
        "contracts",
        shared::ARMS_FLAGS_AND_CONTRACTS,
        &[],
        "L1013",
        15,
    );
    assert_eq!(o.stdout, "-1\ntrue\n4\n");
    assert!(o.stderr.contains("called from line 40"), "{}", o.stderr);
    ok("increments", shared::INCREMENTS, "main", &[], "2\n");
    ok(
        "constant_sizes",
        shared::CONSTANT_SIZES,
        "main",
        &[],
        "26\n26\n5\n50\n5\n3\n",
    );
    ok("compound", shared::COMPOUND_ASSIGNMENT, "main", &[], "12\n");
    ok(
        "length",
        shared::LENGTH_AND_SIZE,
        "main",
        &[],
        "8\n4\n3\n5\n",
    );
    ok(
        "bits",
        shared::BIT_PATTERNS,
        "main",
        &[],
        "0x00000000\n0x000000f0\n0xc0000003\n0xc0000003\n0x00ff00f0\n0xfffffff0\n31\n0x90\n2\n",
    );
    check_fails(shared::BITS_PLUS, 3);
    ok(
        "bits_shift",
        shared::BITS_SHIFT,
        "main",
        &[],
        "0x00000000\n0x00000000\n0x00000003\n",
    );
    ok(
        "array_results",
        shared::ARRAY_RESULTS,
        "main",
        &[],
        "{4, 8, 12}\n",
    );
    ok("array_copy", shared::ARRAY_COPY, "main", &[], "{7, 7, 7}\n");
    let o = fails(
        "array_parameters",
        shared::ARRAY_PARAMETERS,
        &[],
        "L1013",
        12,
    );
    assert_eq!(o.stdout, "10\n4\n");
    ok(
        "for_each",
        shared::FOR_EACH_AND_RESTARTS,
        "main",
        &[],
        "0\nl\n1\na\n2\nn\n3\ne\n0\n10\n20\n0\n1\n2\n10\n11\n12\n",
    );
}

const KITCHEN_SINK: &str = concat!(
    r#"
constant LIMIT__COUNT_I := 4__count_i;
variable totals__count_i[LIMIT__COUNT_I] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };
variable log__text[16__count_i] := "start";
constant PRIMES__COUNT_I[4__count_i] := {
    2__count_i,
    3__count_i,
    5__count_i,
    7__count_i,
};
// The values the operators below are tried on.
constant SMALLER__COUNT_I := -3__count_i;
// Flags the operators below are tried on, named so the conditions are
// configuration rather than dead tests (L0728).
constant YES__FLAG := true;
constant NO__FLAG := false;
constant LARGER__COUNT_I := 9__count_i;
constant BELOW_ZERO__COUNT_I := -12__count_i;
constant DIVIDEND__COUNT_I := 17__count_i;
constant DIVISOR__COUNT_I := 5__count_i;
constant HIGH_NIBBLE__BITS8 := 0xf0;
constant ALL_ONES__BITS8 := 0xff;
constant ALL_ONES__BITS64 := 0xffff_ffff_ffff_ffff;
constant HALVES__BITS32[2__count_i] := {
    0x0000_ffff,
    0xffff_0000,
};
constant ALTERNATE_BYTES__BITS32 := 0x00ff_00ff;
constant LOW_BYTE__BITS32 := 0x0000_00ff;
constant HALF_VALUE__COUNT_I := 4_660__count_i;
constant ROUND_TRIP__COUNT_I := 305_419_896__count_i;
constant TRIPLE__BITS8 := 0x03;
constant BORROW__BITS8 := 0xf1;
constant WRAP_STEP__BITS64 := 0x2;
constant NIBBLE__COUNT_I := 4__count_i;
constant ROTATE_PAST_WIDTH__COUNT_I := 9__count_i;
constant BITS16_WIDTH__COUNT_I := 16__count_i;
constant TOP_BIT__COUNT_I := 63__count_i;

procedure add_to_totals(slot__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i, amount__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    totals__count_i[first + slot__count_i] := totals__count_i[first + slot__count_i] + amount__count_i;
    return;
} end add_to_totals;

function sum_all__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for value__count_i in values__count_i {
        sum__count_i := sum__count_i + value__count_i;
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end sum_all__count_i;

function reversed__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable out__count_i[4__count_i] range ? := { all := 0 };
    start loop_each for value__count_i in values__count_i {
        out__count_i[first + ((LIMIT__COUNT_I - 1__count_i) - loop_each.restarts())] := value__count_i;
        restart loop_each;
    } end loop_each;
    return out__count_i;
} end reversed__count_i;

function shout__text(word__text[]) {
    variable out__text[8__count_i] := "";
    out__text := word__text;
    out__text[first] := "!";
    return out__text;
} end shout__text;

procedure main(void) {
    variable order__count_i[4__count_i] range ? := PRIMES__COUNT_I;
    variable flags__flag[3__count_i] := { all := true };
    variable grid__character[x: 2__count_i][y: 3__count_i] := { all := "x" };
    variable empty__text[4__count_i] := "";
    variable small__bits8 := HIGH_NIBBLE__BITS8;
    variable wide__bits64 := ALL_ONES__BITS64;
    variable masks__bits32[2__count_i] := HALVES__BITS32;
    variable half__bits16 := to_bits16(HALF_VALUE__COUNT_I);
    // The for-each walks a copy, so the procedure's changes don't show.
    start loop_walk for total__count_i in totals__count_i {
        add_to_totals((LIMIT__COUNT_I - 1__count_i) - loop_walk.restarts(), PRIMES__COUNT_I[first + loop_walk.restarts()]);
        add_to_totals(0, total__count_i);
        restart loop_walk;
    } end loop_walk;
    write_output("{{");
    start loop_shown_111 for shown_111__count_i in totals__count_i {
        start context_shown_113 if loop_shown_111.restarts() > 0 {
            write_output(", ");
            leave context_shown_113;
        } end context_shown_113;
        write_output("{shown_111__count_i}");
        restart loop_shown_111;
    } end loop_shown_111;
    write_output("}}");
    write_output("\n");
    write_output("{sum_all__count_i(PRIMES__COUNT_I)}");
    write_output("\n");
    order__count_i := reversed__count_i(order__count_i);
    write_output("{{");
    start loop_shown_116 for shown_116__count_i in order__count_i {
        start context_shown_118 if loop_shown_116.restarts() > 0 {
            write_output(", ");
            leave context_shown_118;
        } end context_shown_118;
        write_output("{shown_116__count_i}");
        restart loop_shown_116;
    } end loop_shown_116;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_twice for twice__count_i in reversed__count_i(reversed__count_i(order__count_i)) {
        start context_twice_comma if loop_twice.restarts() > 0 {
            write_output(", ");
            leave context_twice_comma;
        } end context_twice_comma;
        write_output("{twice__count_i}");
        restart loop_twice;
    } end loop_twice;
    write_output("}}\n");
    write_output("{log__text}\n");
    write_output("{log__text.used()}");
    write_output("\n");
    log__text := "go";
    write_output("{log__text}\n");
    show_line(shout__text("hey"));
    flags__flag[first + 1__count_i] := false;
    write_output("{{");
    start loop_shown_125 for shown_125__flag in flags__flag {
        start context_shown_128 if loop_shown_125.restarts() > 0 {
            write_output(", ");
            leave context_shown_128;
        } end context_shown_128;
        start context_shown_126 if shown_125__flag {
            write_output("true");
            leave context_shown_126;
        } else {
            write_output("false");
            leave context_shown_126;
        } end context_shown_126;
        restart loop_shown_125;
    } end loop_shown_125;
    write_output("}}");
    write_output("\n");
    grid__character[x: first + 1__count_i][y: first] := "y";
    write_output("{{");
    start loop_shown_130 for shown_130__character in grid__character {
        start context_shown_132 if loop_shown_130.restarts() > 0 {
            write_output(", ");
            leave context_shown_132;
        } end context_shown_132;
        write_output("{shown_130__character}");
        restart loop_shown_130;
    } end loop_shown_130;
    write_output("}}");
    write_output("\n");
    write_output("{empty__text}\n");
    write_output("{{}}\n");
    start context_shown_20 if "ab" == "ab" {
        write_output("true\n");
        leave context_shown_20;
    } else {
        write_output("false\n");
        leave context_shown_20;
    } end context_shown_20;
    start context_shown_137 if "ab" != "ba" {
        write_output("true\n");
        leave context_shown_137;
    } else {
        write_output("false\n");
        leave context_shown_137;
    } end context_shown_137;
    write_output(minimum("q", "c"));
    write_output("\n");
    write_output("{maximum(SMALLER__COUNT_I, LARGER__COUNT_I)}");
    write_output("\n");
    write_output("{absolute_value(BELOW_ZERO__COUNT_I)}");
    write_output("\n");
    start context_written_7 {
        constant SHOWN_7__COUNT_I := character_code("A");
        write_output("{SHOWN_7__COUNT_I}");
        leave context_written_7;
    } end context_written_7;
    write_output("\n");
    start context_written_1 {
        constant SHOWN_1__COUNT_I := -DIVIDEND__COUNT_I rem DIVISOR__COUNT_I;
        write_output("{SHOWN_1__COUNT_I}");
        leave context_written_1;
    } end context_written_1;
    write_output("\n");
    start context_written_2 {
        constant SHOWN_2__COUNT_I := -DIVIDEND__COUNT_I mod DIVISOR__COUNT_I;
        write_output("{SHOWN_2__COUNT_I}");
        leave context_written_2;
    } end context_written_2;
    write_output("\n");
    start context_written_8 {
        constant SHOWN_8__COUNT_I := DIVIDEND__COUNT_I mod -DIVISOR__COUNT_I;
        write_output("{SHOWN_8__COUNT_I}");
        leave context_written_8;
    } end context_written_8;
    write_output("\n");
    start context_written_9 {
        constant SHOWN_9__COUNT_I := DIVIDEND__COUNT_I rem -DIVISOR__COUNT_I;
        write_output("{SHOWN_9__COUNT_I}");
        leave context_written_9;
    } end context_written_9;
    write_output("\n");
    write_hex(to_bits64(to_count(small__bits8 <<% NIBBLE__COUNT_I)), DIGITS8__COUNT_I);
    write_hex(to_bits64(to_count(small__bits8 >>% ROTATE_PAST_WIDTH__COUNT_I)), DIGITS8__COUNT_I);
    write_hex(to_bits64(to_count(small__bits8 *% TRIPLE__BITS8)), DIGITS8__COUNT_I);
    write_hex(to_bits64(to_count(small__bits8 -% BORROW__BITS8)), DIGITS8__COUNT_I);
    write_hex(to_bits64(to_count(half__bits16)), DIGITS16__COUNT_I);
    write_hex(to_bits64(to_count(not half__bits16)), DIGITS16__COUNT_I);
    write_hex(to_bits64(to_count(half__bits16 >> NIBBLE__COUNT_I)), DIGITS16__COUNT_I);
    write_hex(to_bits64(to_count(half__bits16 << BITS16_WIDTH__COUNT_I)), DIGITS16__COUNT_I);
    write_hex(wide__bits64 +% WRAP_STEP__BITS64, DIGITS64__COUNT_I);
    write_hex(wide__bits64 <<% 0, DIGITS64__COUNT_I);
    write_hex(wide__bits64 >> TOP_BIT__COUNT_I, DIGITS64__COUNT_I);
    write_output("{to_count(to_bits32(ROUND_TRIP__COUNT_I))}");
    write_output("\n");
    write_hex(to_bits64(to_count(ALL_ONES__BITS8)), DIGITS8__COUNT_I);
    write_output("{{");
    start loop_masks for mask__bits32 in masks__bits32 {
        start context_mask_comma if loop_masks.restarts() > 0 {
            write_output(", ");
            leave context_mask_comma;
        } end context_mask_comma;
        write_hex_digits(to_bits64(to_count(mask__bits32)), DIGITS32__COUNT_I);
        restart loop_masks;
    } end loop_masks;
    write_output("}}\n");
    write_hex(to_bits64(to_count(masks__bits32[first] xor masks__bits32[first + 1__count_i])), DIGITS32__COUNT_I);
    start context_shown_162 if (masks__bits32[first] and ALTERNATE_BYTES__BITS32) == LOW_BYTE__BITS32 {
        write_output("true\n");
        leave context_shown_162;
    } else {
        write_output("false\n");
        leave context_shown_162;
    } end context_shown_162;
    start context_shown_163 if YES__FLAG and (SMALLER__COUNT_I < LARGER__COUNT_I) {
        write_output("true\n");
        leave context_shown_163;
    } else {
        write_output("false\n");
        leave context_shown_163;
    } end context_shown_163;
    start context_shown_164 if NO__FLAG or (LARGER__COUNT_I <= SMALLER__COUNT_I) {
        write_output("true\n");
        leave context_shown_164;
    } else {
        write_output("false\n");
        leave context_shown_164;
    } end context_shown_164;
    start context_shown_165 if not (SMALLER__COUNT_I >= LARGER__COUNT_I) {
        write_output("true\n");
        leave context_shown_165;
    } else {
        write_output("false\n");
        leave context_shown_165;
    } end context_shown_165;
    return;
} end main;
procedure show_line(line__text[]) {
    write_output("{line__text}\n");
    return;
} end show_line;
"#,
    shared::hex_helper!()
);

#[test]
fn kitchen_sink_matches_the_vm() {
    let expected = "{7, 5, 3, 2}\n17\n{7, 5, 3, 2}\n{7, 5, 3, 2}\nstart\n5\ngo\n!ey\n\
                    {true, false, true}\n{xxx, yxx}\n\n{}\ntrue\ntrue\nc\n9\n12\n65\n\
                    -2\n3\n-3\n2\n0x0f\n0x78\n0xd0\n0xff\n0x1234\n0xedcb\n0x0123\n0x0000\n\
                    0x0000000000000001\n0xffffffffffffffff\n0x0000000000000001\n305419896\n\
                    0xff\n{0x0000ffff, 0xffff0000}\n0xffffffff\ntrue\ntrue\nfalse\ntrue\n";
    ok("kitchen_sink", KITCHEN_SINK, "main", &[], expected);
}

/// L1001's messages name positions from `first`, and the dimension in an
/// array of more than one, alike on every engine (LN-1482): an index
/// past `last`, before `first`, into an empty view, and a view that
/// starts past `last` or runs past the end.
#[test]
fn bounds_messages_count_from_first_on_every_engine() {
    let program = |at: &str, read: &str| {
        format!(
            "constant AT__COUNT_I := {at};\nprocedure main(void) {{\n    variable xs__count_i[3__count_i] range 0 .. 9__count_i := {{ all := 1__count_i }};\n    variable grid__count_i[x: 2__count_i][y: 3__count_i] range 0 .. 9__count_i := {{ all := 1__count_i }};\n    variable i__count_i range -9__count_i .. 9__count_i := AT__COUNT_I;\n    constant NONE__COUNT_I := xs__count_i[first .. first + (i__count_i - 4__count_i)];\n    write_output(\"{{{read}}}\\n\");\n    return;\n}} end main;\n"
        )
    };
    for (k, (at, read, message)) in [
        (
            "3__count_i",
            "xs__count_i[first + i__count_i]",
            "first + 3 is past last (first + 2)",
        ),
        (
            "3__count_i",
            "xs__count_i[first + (i__count_i - 4__count_i)]",
            "first - 1 is before first",
        ),
        (
            "3__count_i",
            "grid__count_i[x: first + 1__count_i][y: first + i__count_i]",
            "first + 3 is past last (first + 2) in dimension 2",
        ),
        (
            "3__count_i",
            "NONE__COUNT_I[first]",
            "first is outside an empty array",
        ),
        (
            "5__count_i",
            "xs__count_i[first + (i__count_i - 1__count_i) .. last].sum()",
            "a view starts at first + 4, past last (first + 2)",
        ),
        (
            "3__count_i",
            "xs__count_i[first + 1__count_i .. first + i__count_i].sum()",
            "the view from first + 1, 3 long, goes past the end of an array of 3",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let o = fails(&format!("bounds_{k}"), &program(at, read), &[], "L1001", 7);
        assert!(o.stderr.contains(message), "{read}: {}", o.stderr);
    }
}

/// Locals of their parameters' shapes (LN-058), on Windows and Linux too.
#[test]
fn locals_of_a_parameters_shape_match_the_vm() {
    use crate::tests_views::{SAME_AS, SAME_AS_OUTPUT};
    ok("same_as", SAME_AS, "main", &[], SAME_AS_OUTPUT);
}

#[test]
fn run_time_errors_match_the_vm() {
    let ensures = "constant LIMIT__COUNT_I := 10__count_i;
constant INSIDE__COUNT_I := 5__count_i;
constant OUTSIDE__COUNT_I := 50__count_i;

function clamp__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- ensures clamp__count_i <= LIMIT__COUNT_I;
{
    return value__count_i;
} end clamp__count_i;

procedure main(void) {
    write_output(\"{clamp__count_i(INSIDE__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(\"{clamp__count_i(OUTSIDE__COUNT_I)}\");
    write_output(\"\\n\");
    return;
} end main;
";
    let o = fails("ensures", ensures, &[], "L1014", 6);
    assert!(o.stderr.contains("called from line 14"), "{}", o.stderr);
    let to_bits = "procedure main(void) {\n    constant PAST_A_BYTE__COUNT_I := 256__count_i;\n    variable n__count_i range ? := PAST_A_BYTE__COUNT_I;\n    write_output(to_bits8(n__count_i));\n    return;\n} end main;\n";
    fails("to_bits", to_bits, &[], "L1017", 4);
    let shift = "procedure main(void) {\n    constant BACKWARDS__COUNT_I := -3__count_i;\n    variable a__bits32 := 0x1;\n    variable n__count_i range ? := BACKWARDS__COUNT_I;\n    write_output(\"{to_count(a__bits32 << n__count_i)}\");\n    return;\n} end main;\n";
    fails("negative_shift", shift, &[], "L1015", 5);
    let negative_index = "procedure main(void) {\n    variable grid__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 0 };\n    variable i__count_i range -9__count_i .. 9__count_i := -1__count_i;\n    write_output(\"{grid__count_i[x: first + 1__count_i][y: first + i__count_i]}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
    fails("negative_index", negative_index, &[], "L1001", 4);
    // Text compares by its characters in use (`"ab" == "abc"` is false);
    // character arrays compare only at equal lengths (LN-233).
    let compare = "procedure main(void) {\n    variable a__character[2__count_i] := \"ab\";\n    variable b__character[3__count_i] := \"abc\";\n    start context_shown_20 if \"ab\" == \"abc\" {\n        write_output(\"true\");\n        leave context_shown_20;\n    } else {\n        write_output(\"false\");\n        leave context_shown_20;\n    } end context_shown_20;\n    write_output(\"\\n\");\n    start context_y if a__character == b__character {\n        leave context_y;\n    } end context_y;\n    return;\n} end main;\n";
    let o = fails("text_compare", compare, &[], "L1011", 12);
    assert_eq!(o.stdout, "false\n");
    let short = "function first_three__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    variable out__count_i[3__count_i] range ? := values__count_i[first + 1__count_i .. last];\n    return out__count_i;\n} end first_three__count_i;\nprocedure main(void) {\n    variable two__count_i[2__count_i] range ? := { all := 1__count_i };\n    write_output(\"{first_three__count_i(two__count_i)[first]}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
    fails("declare_length", short, &[], "L1011", 2);
    let char_plus =
        "procedure main(void) {\n    write_output(\"1\\n\");\n    write_output(\"a\" + 1__count_i);\n    return;\n} end main;\n";
    check_fails(char_plus, 3);
    let condition = "procedure main(void) {\n    start context_x if 1__count_i {\n        leave context_x;\n    } end context_x;\n    return;\n} end main;\n";
    check_fails(condition, 2);
    // A variable, so the checker doesn't fold `1 / 0` (L0625).
    let init = "variable zero__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nconstant BAD__COUNT_I := (1__count_i / zero__count_i).round_toward_zero();\nprocedure main(void) {\n    write_output(\"{BAD__COUNT_I}\\n\");\n    return;\n} end main;\n";
    fails("init", init, &[], "L1002", 2);
}

const READ: &str = "procedure main(void) {
    variable data__text[32__count_i] := \"\";
    variable exact__text[5__count_i] := read_file(\"data.txt\");
    variable tiny__text[4__count_i] := \"\";
    data__text := read_file(\"data.txt\");
    write_output(\"{data__text}\\n\");
    write_output(\"{data__text.used()}\");
    write_output(\"\\n\");
    start context_length {
        constant LENGTH__COUNT_I := file_length(\"data.txt\");
        write_output(\"{LENGTH__COUNT_I}\\n\");
        leave context_length;
    } end context_length;
    write_output(\"{exact__text}\\n\");
    tiny__text := read_file(\"data.txt\");
    return;
} end main;
";

#[test]
fn files_match_the_vm() {
    let o = fails("read", READ, &[("data.txt", b"hello")], "L1011", 15);
    assert_eq!(o.stdout, "hello\n5\n5\nhello\n");
    assert!(o
        .stderr
        .contains("text of 5 characters doesn't fit in a text of 4"));
    let bad = fails(
        "not_ascii",
        READ,
        &[("data.txt", b"he\xC3\xA9llo")],
        "L1008",
        3,
    );
    assert!(
        bad.stderr.contains("`data.txt` is not ASCII (byte 2)"),
        "{}",
        bad.stderr
    );
    // A missing file: `lane run` names it with the program's folder in
    // front, the executable as written; otherwise the reports agree.
    let dir = Dir::new("missing", &[]);
    let vm = on_vm(READ, "main", &dir.0);
    let native = native("missing", READ, "main", &dir.0);
    assert_eq!((native.exit, error_at(&native)), (vm.exit, error_at(&vm)));
    assert_eq!(error_at(&native), ("L1008".to_string(), 3));
    let reason = ": The system cannot find the file specified. (os error 2)";
    assert!(vm.stderr.contains(reason), "{}", vm.stderr);
    let want = format!("cannot read `data.txt`{reason}");
    assert!(native.stderr.contains(&want), "{}", native.stderr);
    // On Linux, the reason is the one `lane run` gives there.
    if let Some(linux) = linux_with("missing", READ, &[], "main", &dir.0) {
        assert_eq!((linux.exit, error_at(&linux)), (vm.exit, error_at(&vm)));
        let want = "cannot read `data.txt`: No such file or directory (os error 2)";
        assert!(linux.stderr.contains(want), "{}", linux.stderr);
    }
}

/// One integer semantics on every engine (LN-350, `semantics.rs`): every
/// whole number and every intermediate result is 64-bit, and a result
/// that doesn't fit stops with L1009 on the VM, natively, and on Linux,
/// at the same place with the same message.
#[test]
fn whole_numbers_are_64_bit_on_every_engine() {
    // Each value is written, then a line break: the extremes in holes,
    // and each computed value named first (LN-292), in a context of its
    // own, its line the constant's.
    let out = |e: &str| format!("write_output(\"{{{e}}}\\n\");");
    let head = format!(
        "constant LARGEST__COUNT_I := 9_223_372_036_854_775_807__count_i;
constant SMALLEST__COUNT_I := -9_223_372_036_854_775_808__count_i;
constant MINUS_ONE__COUNT_I := -1__count_i;
constant NEAR_ROOT__COUNT_I := -3_037_000_500__count_i;
constant DIVISOR__COUNT_I := 7__count_i;
procedure main(void) {{
    variable big__count_i range ? := LARGEST__COUNT_I;
    variable small__count_i range ? := SMALLEST__COUNT_I;
    variable m__count_i range ? := MINUS_ONE__COUNT_I;
    variable a__count_i range ? := NEAR_ROOT__COUNT_I;
    variable c__count_i range ? := DIVISOR__COUNT_I;
    {}
    {}
",
        out("big__count_i"),
        out("small__count_i")
    );
    let program = |lines: &[&str]| {
        let body: Vec<String> = lines
            .iter()
            .enumerate()
            .map(|(k, e)| {
                format!("start context_value_{k} {{\n        constant VALUE_{k}__COUNT_I := {e};\n        write_output(\"{{VALUE_{k}__COUNT_I}}\\n\");\n        leave context_value_{k};\n    }} end context_value_{k};")
            })
            .collect();
        format!(
            "{head}    {}\n    return;\n}} end main;\n",
            body.join("\n    ")
        )
    };
    // What fits: the extremes, and a remainder of the most negative
    // number by -1 (0; `idiv` would fault, and Rust's `%` panics).
    let fits = program(&[
        "small__count_i rem m__count_i",
        "small__count_i mod m__count_i",
        "(small__count_i / 1__count_i).round_toward_zero()",
        "a__count_i * m__count_i",
    ]);
    let o = same("fits_64", &fits, "main", &[]);
    assert_eq!(
        (o.stdout.as_str(), o.exit),
        (
            "9223372036854775807\n-9223372036854775808\n0\n0\n-9223372036854775808\n3037000500\n",
            0
        )
    );
    // What doesn't: each stops at line 15 with L1009 after writing the
    // two extremes. The first is the review's case: `(a * a * b) rem c`
    // passed `lane check` and panicked the VM ("remainder with overflow").
    for (k, e) in [
        "(a__count_i * a__count_i * m__count_i) rem c__count_i",
        "big__count_i + 1__count_i",
        "small__count_i - 1__count_i",
        "(small__count_i / m__count_i).round_toward_zero()",
        "small__count_i * m__count_i",
        "-small__count_i",
        "absolute_value(small__count_i)",
    ]
    .iter()
    .enumerate()
    {
        let o = same(&format!("overflow_64_{k}"), &program(&[e]), "main", &[]);
        assert_eq!(
            o.stdout, "9223372036854775807\n-9223372036854775808\n",
            "{e}"
        );
        assert_eq!(error_at(&o), ("L1009".to_string(), 15), "{e}: {}", o.stderr);
    }
}

/// Floats (R116): random values through every operation, and the
/// checks that stop a float at infinity or a zero divisor, as the VM, on
/// Windows and on Linux, to the bit (each result's exact decimal shown).
#[test]
fn floats_match_the_vm() {
    let (src, out) = crate::tests_floats::random_float_program();
    ok("floats", &src, "main", &[], &out);
    let (recipes, src, out) = crate::tests_floats::float_conversions();
    recipes_ok("float_conversions", &src, &recipes, &out);
    let (recipes, src, out) = crate::tests_floats::square_roots();
    recipes_ok("square_roots", &src, &recipes, &out);
    // 10^308: doubled, multiplied by itself, or divided by zero, it would
    // be an infinity.
    let big = format!(
        "constant BIG__COUNT_F := 100{}.0__count_f;\n\n",
        "_000".repeat(102)
    );
    for (k, (body, code)) in [
        ("    variable x__count_f := BIG__COUNT_F * BIG__COUNT_F;\n", "L1009"),
        ("    variable x__count_f := BIG__COUNT_F / 0.0f;\n", "L1002"),
        ("    variable n__count_i range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i := BIG__COUNT_F.round_nearest_even();\n", "L1009"),
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!("{big}procedure main(void) {{\n{body}    return;\n}} end main;\n");
        fails(&format!("float_fail_{k}"), &src, &[], code, 4);
    }
}

/// binary32 floats (LN-620): random values through every operation with
/// the SSE single-precision instructions, conversions between binary32
/// and binary64 units, and the checks at binary32's own limits, as the VM
/// computes them with Rust's `f32`, on Windows and on Linux, to the bit.
#[test]
fn binary32_floats_match_the_vm() {
    let (recipes, src, out) = crate::tests_floats::random_float32_program();
    recipes_ok("floats32", &src, &recipes, &out);
    let large = "constant LARGE__VOLTS_F := 3.0e+38__volts_f;
constant TWO__VOLTS_F := 2.0__volts_f;
constant HUGE__METRES_F := 1.0e+39__metres_f;
constant MINUS__SQUARE_VOLTS_F := -2.0__square_volts_f;

";
    for (k, (body, code)) in [
        (
            "    variable p__square_volts_f := LARGE__VOLTS_F * TWO__VOLTS_F;
",
            "L1009",
        ),
        (
            "    variable v__volts_f := TWO__VOLTS_F / -0.0f;
",
            "L1002",
        ),
        (
            "    variable f__feet_f := HUGE__METRES_F.round_nearest_even();
",
            "L1009",
        ),
        (
            "    variable m__millivolts_f := LARGE__VOLTS_F;
",
            "L1009",
        ),
        (
            "    variable v__volts_f := square_root(MINUS__SQUARE_VOLTS_F);
",
            "L1110",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let src = format!(
            "{large}procedure main(void) {{
{body}    return;
}} end main;
"
        );
        let recipes = vec![Recipe {
            file: "units.recipe".into(),
            source: crate::tests_floats::SINGLE_UNITS.into(),
        }];
        let name = format!("float32_fail_{k}");
        let o = same_with(&name, &src, &recipes, "main", &[]);
        assert_eq!(o.exit, 70, "{name}");
        assert_eq!(
            error_at(&o),
            (code.to_string(), 7),
            "{name}:
{}",
            o.stderr
        );
    }
}

/// binary32 floats in memory (LN-988): 4 bytes each, as a C `float`, in
/// arrays (filled, listed, stored by index, walked, copied), record
/// fields, nullable fields and queues, agreeing with the VM to the bit.
/// Arrays of floats are never compared with `==` (LN-1182): the VM stops
/// with L1010, so the build does.
#[test]
fn binary32_floats_in_memory_match_the_vm() {
    let recipes = vec![
        Recipe {
            file: "units.recipe".into(),
            source: "unit volts float 32;\n".into(),
        },
        Recipe {
            file: "sample.recipe".into(),
            source: "record sample {\n    level__volts_f;\n    spare__volts_f_n;\n    tick__count_i range 0 .. 9__count_i;\n}\n"
                .into(),
        },
    ];
    let src = r#"constant HALF__VOLTS_F := 0.5__volts_f;
constant THIRD__VOLTS_F := 0.333_333_34__volts_f;
constant TENTH__VOLTS_F := 0.1__volts_f;

procedure main(void) {
    variable xs__volts_f[4__count_i] := { all := HALF__VOLTS_F };
    variable ys__volts_f[3__count_i] := {
        HALF__VOLTS_F,
        THIRD__VOLTS_F,
        TENTH__VOLTS_F,
    };
    variable zs__volts_f[3__count_i] := { all := TENTH__VOLTS_F };
    variable total__volts_f := 0.0f;
    variable r__sample := sample {
        level__volts_f := THIRD__VOLTS_F,
        spare__volts_f_n := null,
        tick__count_i := 1__count_i,
    };
    variable q__volts_f_queue[4__count_i] := {};
    xs__volts_f[first + 1__count_i] := THIRD__VOLTS_F + TENTH__VOLTS_F;
    start loop_each for x__volts_f in xs__volts_f {
        total__volts_f := total__volts_f + x__volts_f;
        restart loop_each;
    } end loop_each;
    write_output("{total__volts_f:exact}\n");
    zs__volts_f := ys__volts_f;
    zs__volts_f := { all := THIRD__VOLTS_F };
    total__volts_f := zs__volts_f[last] + ys__volts_f[first + 1__count_i];
    write_output("{total__volts_f:exact}\n");
    r__sample.spare__volts_f_n := r__sample.level__volts_f + THIRD__VOLTS_F;
    start context_spare on r__sample.spare__volts_f_n {
        null {
            leave context_spare;
        }
        not null {
            total__volts_f := r__sample.spare__volts_f_n;
            write_output("{total__volts_f:exact} {r__sample.tick__count_i}\n");
            leave context_spare;
        }
    } end context_spare;
    q__volts_f_queue := q__volts_f_queue.add(TENTH__VOLTS_F);
    q__volts_f_queue := q__volts_f_queue.add(THIRD__VOLTS_F);
    start loop_items for v__volts_f in q__volts_f_queue {
        total__volts_f := v__volts_f;
        write_output("{total__volts_f:exact}\n");
        restart loop_items;
    } end loop_items;
    return;
} end main;
"#;
    recipes_ok(
        "floats32_memory",
        src,
        &recipes,
        "1.93333339691162109375\n0.666666686534881591796875\n0.666666686534881591796875 1\n0.100000001490116119384765625\n0.3333333432674407958984375\n",
    );
    let compared = r#"constant HALF__VOLTS_F := 0.5__volts_f;

procedure main(void) {
    variable xs__volts_f[2__count_i] := { all := HALF__VOLTS_F };
    variable ys__volts_f[2__count_i] := { all := HALF__VOLTS_F };
    start context_same if xs__volts_f == ys__volts_f {
        write_output("same\n");
        leave context_same;
    } end context_same;
    return;
} end main;
"#;
    let e = build_with(compared, &recipes, "main").unwrap_err();
    assert!(e.starts_with("error[L1010]"), "{e}");
    assert_eq!(
        error_at(&on_vm_with(compared, &recipes, "main", Path::new("."))),
        ("L1010".to_string(), 6)
    );
}

/// `ensures` on a function whose result is an array (text of different
/// lengths too), a record or a collection (LN-382): the result is named
/// in the caller's storage while they are checked, and a failed one is
/// L1014 with the call's line, as on the VM.
#[test]
fn ensures_on_arrays_records_and_collections_match_the_vm() {
    let recipes = vec![Recipe {
        file: "spot.recipe".into(),
        source: "record spot {\n    x__count_i range 0 .. 9__count_i;\n}\n".into(),
    }];
    let src = r#"constant A__TEXT := "ab";
constant B__TEXT := "abcd";
constant TWO__COUNT_I := 2__count_i;
constant NINE__COUNT_I := 9__count_i;

function word__text(long__flag)
-- ensures word__text.capacity() >= TWO__COUNT_I;
{
    return B__TEXT if long__flag;
    return A__TEXT;
} end word__text;

function spot__spot(x__count_i range 0 .. 9__count_i)
-- ensures spot__spot.x__count_i < NINE__COUNT_I;
{
    return spot {
        x__count_i := x__count_i,
    };
} end spot__spot;

function kept__count_i_queue(n__count_i range 0 .. 3__count_i) range 0 .. 9__count_i
-- ensures kept__count_i_queue.used() == n__count_i;
{
    variable q__count_i_queue[4__count_i] range 0 .. 9__count_i := {};
    start loop_add if q__count_i_queue.used() < n__count_i {
        q__count_i_queue := q__count_i_queue.add(1__count_i);
        restart loop_add;
    } end loop_add;
    return q__count_i_queue;
} end kept__count_i_queue;

procedure main(void) {
    constant S__SPOT := spot__spot(TWO__COUNT_I);
    constant Q__COUNT_I_QUEUE[4__count_i] := kept__count_i_queue(TWO__COUNT_I);
    write_output("{word__text(true).used()}");
    write_output("{word__text(false).used()}");
    write_output("{S__SPOT.x__count_i}");
    write_output("{Q__COUNT_I_QUEUE.used()}");
    write_output("\n");
    write_output("{spot__spot(NINE__COUNT_I).x__count_i}");
    return;
} end main;
"#;
    let o = same_with("ensures_results", src, &recipes, "main", &[]);
    assert_eq!(o.stdout, "4222\n");
    assert_eq!(error_at(&o), ("L1014".to_string(), 14), "{}", o.stderr);
    assert!(o.stderr.contains("called from line 40"), "{}", o.stderr);
}

/// `read_file` into a view laid out as one row (LN-382): a view of the
/// file's length, written in place; another length is L1011, as into an
/// array (a view's length never changes, LN-195).
#[test]
fn read_file_into_a_view_matches_the_vm() {
    let src = "constant TWO__COUNT_I := 2__count_i;
constant FIVE__COUNT_I := 5__count_i;

procedure main(void) {
    variable buf__text[10__count_i] := \"xxxxxxxxxx\";
    variable n__count_i range 0 .. 8__count_i := FIVE__COUNT_I;
    buf__text[first + TWO__COUNT_I .. first + (TWO__COUNT_I + 1__count_i)] := read_file(\"short.txt\");
    write_output(\"{buf__text}|\\n\");
    buf__text[first .. first + 1__count_i] := read_file(\"short.txt\");
    write_output(\"{buf__text}|\\n\");
    buf__text[first .. first + (n__count_i - 1__count_i)] := read_file(\"long.txt\");
    return;
} end main;
";
    let files: &[(&str, &[u8])] = &[("short.txt", b"hi"), ("long.txt", b"too long")];
    let o = same("read_view", src, "main", files);
    assert_eq!(o.stdout, "xxhixxxxxx|\nhihixxxxxx|\n");
    assert_eq!(error_at(&o), ("L1011".to_string(), 11), "{}", o.stderr);
}

/// Bounded fractions (`_r`, LN-066) agree natively: exact arithmetic,
/// a rounding to the bound, and a fraction parameter and result.
#[test]
fn fractions_match_the_vm() {
    let src = "function half__count_r(x__count_r range 0 .. 10__count_r denominator 10)
        range 0 .. 5__count_r denominator 20 {
    return x__count_r / 2__count_i;
} end half__count_r;

procedure main(void) {
    variable speed__count_r range 0 .. 10__count_r denominator 10 := 3__count_r;
    variable h__count_r range 0 .. 5__count_r denominator 20 := 0;
    speed__count_r := (speed__count_r / 4__count_i).round_nearest_even();
    write_output(\"{speed__count_r} \");
    speed__count_r := (speed__count_r * 3__count_i) + 1__count_r;
    write_output(\"{speed__count_r} \");
    h__count_r := half__count_r(speed__count_r);
    write_output(\"{h__count_r}\\n\");
    return;
} end main;
";
    ok("fractions", src, "main", &[], "3/4 13/4 13/8\n");
}

#[test]
fn unsupported_programs_fail_to_build() {
    // A nullable text parameter is not compiled natively yet (LN-1205).
    let src = "procedure show(t__text_n[]) {\n    return;\n} end show;\nprocedure main(void) {\n    show(\"ab\");\n    return;\n} end main;\n";
    let e = build(src, "main").unwrap_err();
    assert!(e.starts_with("error[L0701]"), "{e}");
    let e = build(
        "procedure main(void) {\n    return;\n} end main;\n",
        "solve",
    )
    .unwrap_err();
    assert!(e.starts_with("error[L0623]"), "{e}");
}

// ----- Records, choices, nullable values, `on`, and methods (R79-R94).

/// The dual-engine test programs of `main.rs`, natively.
#[test]
fn record_choice_and_nullable_programs_match_the_vm() {
    for (k, (src, out)) in shared::record_programs().into_iter().enumerate() {
        typed_ok(&format!("records{k}"), &src, out);
    }
    let (src, out) = shared::methods_program();
    typed_ok("methods", &src, out);
    let (src, out) = shared::choices_program();
    typed_ok("choices", &src, out);
    let (src, out) = shared::nullables_program();
    typed_ok("nullables", &src, out);
}

/// Every kind of field, printed, compared, assigned through paths, passed,
/// returned, and kept at module level.
const SHAPES: &str = "record point {
    x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    y__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}

record cell {
    kind__gate;
    mark__character;
    seen__flag;
    mask__bits16;
    at__point;
    best__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    near__point_n;
    label__text[6__count_i];
    grid__count_i[x: 2__count_i][y: 3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    path__point[2__count_i];
    marks__count_i_n[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}

choice gate {
    AND__GATE,
    OR__GATE,
    NOT__GATE,
}
";

const SHAPES_PROGRAM: &str = concat!(
    r#"constant ORIGIN__POINT := point {
    x__count_i := 0,
    y__count_i := 0,
};
// Where points are put, and what is written into a cell.
constant HOME_X__COUNT_I := 5__count_i;
constant HOME_Y__COUNT_I := 6__count_i;
constant DRIFT__COUNT_I := 10__count_i;
constant CORNER_Y__COUNT_I := 2__count_i;
constant CELL_X__COUNT_I := 2__count_i;
constant CELL_Y__COUNT_I := 3__count_i;
constant JUMP__COUNT_I := 7__count_i;
constant CELL_MASK__BITS16 := 0x00ff;
constant MASK_SHIFT__COUNT_I := 4__count_i;
constant BEST__COUNT_I := 7__count_i;
constant GRID_COLUMN__COUNT_I := 2__count_i;
constant GRID_MARK__COUNT_I := 9__count_i;
constant MARK__COUNT_I := 4__count_i;
constant PATH_Y__COUNT_I := -4__count_i;
constant SHOWN__COUNT_I := 5__count_i;
constant UNSET_GATE__COUNT_I := 2__count_i;
variable visits__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
variable last__point_n := null;

function moved__point(from__point, dx__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i, dy__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    variable to__point := from__point;
    to__point.x__count_i := to__point.x__count_i + dx__count_i;
    to__point.y__count_i := to__point.y__count_i + dy__count_i;
    return to__point;
} end moved__point;

// The point farther from the origin, or null if they are the same.
function farther__point_n(a__point, b__point) {
    start context_pick if a__point == b__point {
        return null;
    } else if (a__point.x__count_i + a__point.y__count_i) > (b__point.x__count_i + b__point.y__count_i) {
        return a__point;
    } else {
        // b is at least as far
        return b__point;
    } end context_pick;
} end farther__point_n;

procedure visit(at__point) {
    visits__count_i := visits__count_i + 1__count_i;
    last__point_n := at__point;
    return;
} end visit;

// These print a nullable value, or the second argument when it is null.
procedure show_point(p__point_n, if_null__point) {
    start context_show on p__point_n {
        null {
            write_output("point {{ ");
            write_output("x__count_i := ");
            write_output("{if_null__point.x__count_i}");
            write_output(", y__count_i := ");
            write_output("{if_null__point.y__count_i}");
            write_output(" }}");
            write_output("\n");
            leave context_show;
        }
        not null {
            write_output("point {{ ");
            write_output("x__count_i := ");
            write_output("{p__point_n.x__count_i}");
            write_output(", y__count_i := ");
            write_output("{p__point_n.y__count_i}");
            write_output(" }}");
            write_output("\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_point;

procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;

procedure show_gate(g__gate_n, if_null__gate) {
    start context_show on g__gate_n {
        null {
            write_gate(if_null__gate);
            leave context_show;
        }
        not null {
            write_gate(g__gate_n);
            leave context_show;
        }
    } end context_show;
    return;
} end show_gate;

procedure write_gate(g__gate) {
    start context_gate on g__gate {
        AND__GATE {
            write_output("AND__GATE\n");
            leave context_gate;
        }
        OR__GATE {
            write_output("OR__GATE\n");
            leave context_gate;
        }
        NOT__GATE {
            write_output("NOT__GATE\n");
            leave context_gate;
        }
    } end context_gate;
    return;
} end write_gate;

procedure show_flag(f__flag_n, if_null__flag) {
    start context_show on f__flag_n {
        null {
            start context_shown_94 if if_null__flag {
                write_output("true\n");
                leave context_shown_94;
            } else {
                write_output("false\n");
                leave context_shown_94;
            } end context_shown_94;
            leave context_show;
        }
        not null {
            start context_shown_96 if f__flag_n {
                write_output("true\n");
                leave context_shown_96;
            } else {
                write_output("false\n");
                leave context_shown_96;
            } end context_shown_96;
            leave context_show;
        }
    } end context_show;
    return;
} end show_flag;

variable home__point := ORIGIN__POINT.moved__point(HOME_X__COUNT_I, HOME_Y__COUNT_I);

// The argument is a copy: changing `home__point` doesn't change it.
procedure drift(from__point) {
    home__point.x__count_i := home__point.x__count_i + DRIFT__COUNT_I;
    write_output("{from__point.x__count_i}\n");
    write_output("{home__point.x__count_i}\n");
    return;
} end drift;

function same_place__point(at__point) {
    return at__point.moved__point(0, 0);
} end same_place__point;

function next_gate__gate(kind__gate) {
    start context_next on kind__gate {
        AND__GATE {
            return OR__GATE;
        }
        OR__GATE {
            return NOT__GATE;
        }
        NOT__GATE {
            return AND__GATE;
        }
    } end context_next;
} end next_gate__gate;

function cell_at__cell(where__point) {
    return cell {
        kind__gate := AND__GATE,
        mark__character := "m",
        seen__flag := false,
        mask__bits16 := CELL_MASK__BITS16,
        at__point := where__point.same_place__point(),
        best__count_i_n := null,
        near__point_n := null,
        label__text := "cell",
        grid__count_i := { all := 1__count_i },
        path__point := { all := where__point },
        marks__count_i_n := { all := null },
    };
} end cell_at__cell;

procedure main(void) {
    variable zero__count_i range ? := 0;
    variable q__count_i_n range ? := SHOWN__COUNT_I;
    variable gates__gate_n[3__count_i] := { all := null };
    variable flags__flag_n[2__count_i] := { all := true };
    drift(home__point);
    write_output("point {{ ");
    write_output("x__count_i := ");
    write_output("{home__point.x__count_i}");
    write_output(", y__count_i := ");
    write_output("{home__point.y__count_i}");
    write_output(" }}");
    write_output("\n");
    // Declarations come first (R97): the values made from the drifted
    // point and the changed cell are declared in nested contexts.
    start context_rest {
        variable corners__point[3__count_i] := {
            ORIGIN__POINT,
            home__point,
            ORIGIN__POINT.moved__point(1__count_i, CORNER_Y__COUNT_I),
        };
        variable c__cell := cell_at__cell(ORIGIN__POINT.moved__point(CELL_X__COUNT_I, CELL_Y__COUNT_I));
        variable far__point_n := farther__point_n(c__cell.at__point, ORIGIN__POINT);
        constant SAME__POINT_N := farther__point_n(ORIGIN__POINT, ORIGIN__POINT);
        variable p__point := ORIGIN__POINT.moved__point(1__count_i, 1__count_i);
        write_output("{{");
        start loop_shown_100 for shown_100__point in corners__point {
            start context_shown_102 if loop_shown_100.restarts() > 0 {
                write_output(", ");
                leave context_shown_102;
            } end context_shown_102;
            write_output("point {{ ");
            write_output("x__count_i := ");
            write_output("{shown_100__point.x__count_i}");
            write_output(", y__count_i := ");
            write_output("{shown_100__point.y__count_i}");
            write_output(" }}");
            restart loop_shown_100;
        } end loop_shown_100;
        write_output("}}");
        write_output("\n");
        corners__point[first] := corners__point[first].same_place__point().moved__point(JUMP__COUNT_I, JUMP__COUNT_I);
        write_output("point {{ ");
        write_output("x__count_i := ");
        write_output("{corners__point[first].x__count_i}, y__count_i := {corners__point[first].y__count_i}");
        write_output(" }}");
        write_output("\n");
        show_cell(c__cell);
        c__cell.kind__gate := c__cell.kind__gate.next_gate__gate();
        start context_shown_108 on c__cell.kind__gate {
            AND__GATE {
                write_output("AND__GATE");
                leave context_shown_108;
            }
            OR__GATE {
                write_output("OR__GATE");
                leave context_shown_108;
            }
            NOT__GATE {
                write_output("NOT__GATE");
                leave context_shown_108;
            }
        } end context_shown_108;
        write_output("\n");
        c__cell.best__count_i_n := BEST__COUNT_I;
        c__cell.near__point_n := c__cell.at__point;
        c__cell.grid__count_i[x: first + 1__count_i][y: first + GRID_COLUMN__COUNT_I] := GRID_MARK__COUNT_I;
        c__cell.marks__count_i_n[first + 1__count_i] := MARK__COUNT_I;
        c__cell.path__point[first + 1__count_i].y__count_i := PATH_Y__COUNT_I;
        c__cell.label__text := "ab";
        c__cell.mask__bits16 := c__cell.mask__bits16 <<% MASK_SHIFT__COUNT_I;
        c__cell.seen__flag := not c__cell.seen__flag;
        show_cell(c__cell);
        write_output("{{");
        start loop_shown_113 for shown_113__count_i in c__cell.grid__count_i[x: first + 1__count_i] {
            start context_shown_114 if loop_shown_113.restarts() > 0 {
                write_output(", ");
                leave context_shown_114;
            } end context_shown_114;
            write_output("{shown_113__count_i}");
            restart loop_shown_113;
        } end loop_shown_113;
        write_output("}}");
        write_output("\n");
        write_output("{c__cell.label__text.used()}");
        write_output("\n");
        write_output("{{");
        start loop_shown_117 for shown_117__point in c__cell.path__point {
            start context_shown_118 if loop_shown_117.restarts() > 0 {
                write_output(", ");
                leave context_shown_118;
            } end context_shown_118;
            write_output("point {{ ");
            write_output("x__count_i := ");
            write_output("{shown_117__point.x__count_i}");
            write_output(", y__count_i := ");
            write_output("{shown_117__point.y__count_i}");
            write_output(" }}");
            restart loop_shown_117;
        } end loop_shown_117;
        write_output("}}");
        write_output("\n");
        show_point(c__cell.near__point_n, ORIGIN__POINT);
        show_point(far__point_n, ORIGIN__POINT);
        show_point(farther__point_n(ORIGIN__POINT, ORIGIN__POINT), c__cell.at__point);
        start context_shown_120 if farther__point_n(ORIGIN__POINT, ORIGIN__POINT) is null {
            write_output("true\n");
            leave context_shown_120;
        } else {
            write_output("false\n");
            leave context_shown_120;
        } end context_shown_120;
        start context_same if SAME__POINT_N is not null {
            p__point := SAME__POINT_N;
            leave context_same;
        } end context_same;
        start context_far on far__point_n {
            null {
                write_output("0\n");
                leave context_far;
            }
            not null {
                write_output("{far__point_n.x__count_i}\n");
                leave context_far;
            }
        } end context_far;
        write_output("point {{ ");
        write_output("x__count_i := ");
        write_output("{p__point.x__count_i}");
        write_output(", y__count_i := ");
        write_output("{p__point.y__count_i}");
        write_output(" }}");
        write_output("\n");
        show_count(q__count_i_n, zero__count_i);
        show_point(last__point_n, ORIGIN__POINT);
        visit(p__point);
        visit(c__cell.path__point[first + 1__count_i]);
        write_output("{visits__count_i}\n");
        show_point(last__point_n, ORIGIN__POINT);
        start context_cells {
            variable cells__cell[2__count_i] := { all := c__cell };
            cells__cell[first].at__point := ORIGIN__POINT;
            start context_shown_126 if cells__cell[first] == cells__cell[first + 1__count_i] {
                write_output("true\n");
                leave context_shown_126;
            } else {
                write_output("false\n");
                leave context_shown_126;
            } end context_shown_126;
            cells__cell[first] := cells__cell[first + 1__count_i];
            start context_shown_126_2 if cells__cell[first] == cells__cell[first + 1__count_i] {
                write_output("true\n");
                leave context_shown_126_2;
            } else {
                write_output("false\n");
                leave context_shown_126_2;
            } end context_shown_126_2;
            start loop_each for each__cell in cells__cell {
                cells__cell[first + 1__count_i].best__count_i_n := null;
                show_count(each__cell.best__count_i_n, -1__count_i);
                restart loop_each;
            } end loop_each;
            show_count(cells__cell[first + 1__count_i].best__count_i_n, -1__count_i);
            gates__gate_n[first + 1__count_i] := OR__GATE;
            show_gate(gates__gate_n[first + 1__count_i], AND__GATE);
            show_gate(gates__gate_n[first + UNSET_GATE__COUNT_I], NOT__GATE);
            null := cell_at__cell(ORIGIN__POINT);
            flags__flag_n[first] := null;
            show_flag(flags__flag_n[first], false);
            show_flag(flags__flag_n[first + 1__count_i], false);
            leave context_cells;
        } end context_cells;
        leave context_rest;
    } end context_rest;
    return;
} end main;
procedure show_place(at__point) {
    write_output("point {{ x__count_i := {at__point.x__count_i}, y__count_i := {at__point.y__count_i} }}");
    return;
} end show_place;
procedure show_cell(cell__cell) {
    write_output("cell {{ kind__gate := ");
    start context_kind on cell__cell.kind__gate {
        AND__GATE {
            write_output("AND__GATE");
            leave context_kind;
        }
        OR__GATE {
            write_output("OR__GATE");
            leave context_kind;
        }
        NOT__GATE {
            write_output("NOT__GATE");
            leave context_kind;
        }
    } end context_kind;
    write_output(", mark__character := {cell__cell.mark__character}, seen__flag := ");
    start context_seen if cell__cell.seen__flag {
        write_output("true");
        leave context_seen;
    } else {
        write_output("false");
        leave context_seen;
    } end context_seen;
    write_output(", mask__bits16 := ");
    write_hex_digits(to_bits64(to_count(cell__cell.mask__bits16)), DIGITS16__COUNT_I);
    write_output(", at__point := ");
    show_place(cell__cell.at__point);
    write_output(", best__count_i_n := ");
    start context_best on cell__cell.best__count_i_n {
        null {
            write_output("null");
            leave context_best;
        }
        not null {
            write_output("{cell__cell.best__count_i_n}");
            leave context_best;
        }
    } end context_best;
    write_output(", near__point_n := ");
    start context_near on cell__cell.near__point_n {
        null {
            write_output("null");
            leave context_near;
        }
        not null {
            show_place(cell__cell.near__point_n);
            leave context_near;
        }
    } end context_near;
    write_output(", label__text := {cell__cell.label__text}, grid__count_i := {{");
    start loop_rows for row__count_i in cell__cell.grid__count_i {
        start context_rows_comma if loop_rows.restarts() > 0 {
            write_output(", ");
            leave context_rows_comma;
        } end context_rows_comma;
        write_output("{{");
        start loop_columns for value__count_i in row__count_i {
            start context_columns_comma if loop_columns.restarts() > 0 {
                write_output(", ");
                leave context_columns_comma;
            } end context_columns_comma;
            write_output("{value__count_i}");
            restart loop_columns;
        } end loop_columns;
        write_output("}}");
        restart loop_rows;
    } end loop_rows;
    write_output("}}, path__point := {{");
    start loop_path for step__point in cell__cell.path__point {
        start context_path_comma if loop_path.restarts() > 0 {
            write_output(", ");
            leave context_path_comma;
        } end context_path_comma;
        show_place(step__point);
        restart loop_path;
    } end loop_path;
    write_output("}}, marks__count_i_n := {{");
    start loop_marks for mark__count_i_n in cell__cell.marks__count_i_n {
        start context_marks_comma if loop_marks.restarts() > 0 {
            write_output(", ");
            leave context_marks_comma;
        } end context_marks_comma;
        start context_mark on mark__count_i_n {
            null {
                write_output("null");
                leave context_mark;
            }
            not null {
                write_output("{mark__count_i_n}");
                leave context_mark;
            }
        } end context_mark;
        restart loop_marks;
    } end loop_marks;
    write_output("}} }}\n");
    return;
} end show_cell;
"#,
    shared::hex_helper!()
);

#[test]
fn records_of_every_shape_match_the_vm() {
    let recipes = [Recipe {
        file: "shapes.recipe".into(),
        source: SHAPES.into(),
    }];
    let o = same_with("shapes", SHAPES_PROGRAM, &recipes, "main", &[]);
    assert_eq!(o.exit, 0, "{}", o.stderr);
    assert!(
        o.stdout
            .starts_with("5\n15\npoint { x__count_i := 15, y__count_i := 6 }\n")
            && o.stdout.contains("\ncell { kind__gate := AND__GATE"),
        "{}",
        o.stdout
    );
}

/// Run-time errors inside records and nullable values.
#[test]
fn record_errors_match_the_vm() {
    // The contract below fails when it runs, to test that check (L0909
    // off, LN-601).
    crate::ranges::allow_unshown_here(true);
    let wheel = shared::main_with(
        "    constant PAST_HISTORY__COUNT_I := 3__count_i;
    variable my__car := Car {
        front__wheel_state := wheel_state {
            speed__count_i := 1__count_i,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := { all := 0 },
        name__text := \"car\",
        best__count_i_n := null,
    };
    variable i__count_i range 0 .. 99__count_i := PAST_HISTORY__COUNT_I;
    my__car.history__count_i[first + i__count_i] := 1__count_i;
",
    );
    typed_fails("field_bounds", &wheel, "L1001", 14);
    let text = wheel.replace(
        "my__car.history__count_i[first + i__count_i] := 1__count_i;",
        "my__car.name__text := \"a long name\";",
    );
    let o = typed_fails("field_text", &text, "L1011", 14);
    assert!(o
        .stderr
        .contains("text of 11 characters doesn't fit in a text of 8"));
    let read = wheel.replace(
        "my__car.history__count_i[first + i__count_i] := 1__count_i;",
        "write_output(\"{my__car.history__count_i[first + i__count_i]}\");",
    );
    typed_fails("read_bounds", &read, "L1001", 14);
    let contract = format!(
        "constant LOW_SPEED__COUNT_I := 5__count_i;
function speed__count_i(wheel__wheel_state) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires wheel__wheel_state.speed__count_i > LOW_SPEED__COUNT_I;
{{
    return wheel__wheel_state.speed__count_i;
}} end speed__count_i;
{}",
        shared::main_with(
            "    variable w__wheel_state := wheel_state {
        speed__count_i := 1__count_i,
        slip__count_i := 0,
        brake__flag := false,
    };
    write_output(\"{w__wheel_state.speed__count_i()}\");
    write_output(\"\\n\");
"
        )
    );
    let o = typed_fails("record_contract", &contract, "L1013", 3);
    assert!(o.stderr.contains("called from line 13"), "{}", o.stderr);
}

// ----- named text types, collections, views, text helpers (R84, R92, R95)

/// `ok` for a program using `recipes` and starting at `main`.
fn recipes_ok(name: &str, src: &str, recipes: &[Recipe], stdout: &str) {
    let o = same_with(name, src, recipes, "main", &[]);
    assert_eq!(
        (o.stdout.as_str(), o.exit),
        (stdout, 0),
        "{name}:\n{}",
        o.stderr
    );
}

/// A program using `recipes` that stops with `code` at `line`.
fn recipes_fail(name: &str, src: &str, recipes: &[Recipe], code: &str, line: u32) {
    let o = same_with(name, src, recipes, "main", &[]);
    assert_eq!(o.exit, 70, "{name}");
    assert_eq!(
        error_at(&o),
        (code.to_string(), line),
        "{name}:\n{}",
        o.stderr
    );
}

/// Units are checked when compiling only (R96): a recipe's `unit` lines
/// change nothing natively, and `to_count` of a whole number is the same
/// number.
#[test]
fn units_are_compile_time_only() {
    let src = "procedure main(void) {
    constant DISTANCE__METRES_I := 7__metres_i;
    constant DURATION__SECONDS_I := 2__seconds_i;
    constant FIFTH_BIT__BITS8 := 0x10;
    variable d__metres_i range ? := DISTANCE__METRES_I;
    variable t__seconds_i range ? := DURATION__SECONDS_I;
    variable v__metres_per_second_i range ? := (d__metres_i / t__seconds_i).round_toward_zero();
    constant SIZE__METRES_I := 7__metres_i;
    variable a__count_i[to_count(SIZE__METRES_I)] range ? := { all := 1__count_i };
    write_output(\"{v__metres_per_second_i}\\n\");
    start context_written_3 {
        constant SHOWN_3__COUNT_I := to_count(d__metres_i) + 1__count_i;
        write_output(\"{SHOWN_3__COUNT_I}\");
        leave context_written_3;
    } end context_written_3;
    write_output(\"\\n\");
    write_output(\"{to_count(-d__metres_i)}\");
    write_output(\"\\n\");
    write_output(\"{to_count(FIFTH_BIT__BITS8)}\");
    write_output(\"\\n\");
    write_output(\"{a__count_i.capacity()}\");
    write_output(\"\\n\");
    return;
} end main;
";
    recipes_ok(
        "units",
        src,
        &crate::units::tests::units(),
        "3\n8\n-7\n16\n7\n",
    );
}

/// Unit conversions (R25): the same exact factors and the same rounding
/// (down, up, and to nearest with ties to even) as the VM, through a
/// 128-bit product.
#[test]
fn unit_conversions_match_the_vm() {
    let recipes = crate::units::tests::conversions();
    let (src, out) = crate::units::tests::conversion_program();
    recipes_ok("conversions", &src, &recipes, out);
    // The product needs more than 64 bits, the result doesn't; the
    // smallest and largest whole numbers, in each direction.
    let wide = "procedure main(void) {
    constant LONGEST__FEET_I := 9_223_372_036_854_775_807__feet_i;
    constant FAR_BACK__KILOMETRES_I := -9_223_372_036_854_775__kilometres_i;
    variable f__feet_i range ? := LONGEST__FEET_I;
    variable m__metres_i range ? := f__feet_i.round_nearest_even();
    variable k__kilometres_i range ? := FAR_BACK__KILOMETRES_I;
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := f__feet_i.round_toward_negative();
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := f__feet_i.round_toward_positive();
    write_output(\"{m__metres_i}\\n\");
    f__feet_i := -LONGEST__FEET_I - 1__feet_i;
    m__metres_i := f__feet_i.round_nearest_even();
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := f__feet_i.round_toward_negative();
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := f__feet_i.round_toward_positive();
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := k__kilometres_i;
    write_output(\"{m__metres_i}\\n\");
    return;
} end main;
";
    recipes_ok(
        "conversions_wide",
        wide,
        &recipes,
        "2811283796833335666\n2811283796833335665\n2811283796833335666\n\
         -2811283796833335666\n-2811283796833335667\n-2811283796833335666\n\
         -9223372036854775000\n",
    );
}

/// Readings and differences (R101): a reading converts by its scale and
/// offset (a 128-bit product plus the offset), a difference by its scale,
/// rounded as written, as on the VM.
#[test]
fn readings_match_the_vm() {
    let recipes = crate::units::tests::readings();
    let (src, out) = crate::units::tests::reading_program();
    recipes_ok("readings", &src, &recipes, out);
    // The product needs more than 64 bits; the offset is added to all 128.
    let wide = "procedure main(void) {
    constant HOT__CELSIUS_I := 5_000_000_000_000_000_001__celsius_i;
    constant COLD__CELSIUS_I := -5_000_000_000_000_000_001__celsius_i;
    constant COLDEST__FAHRENHEIT_I := -9_223_372_036_854_775_807__fahrenheit_i - 1__rankine_i;
    constant HOTTEST__FAHRENHEIT_I := 9_223_372_036_854_775_807__fahrenheit_i;
    variable c__celsius_i range -9_223_372_036_854_775_808__celsius_i .. 9_223_372_036_854_775_807__celsius_i := HOT__CELSIUS_I;
    variable f__fahrenheit_i range -9_223_372_036_854_775_808__fahrenheit_i .. 9_223_372_036_854_775_807__fahrenheit_i := c__celsius_i.round_toward_negative();
    write_output(\"{f__fahrenheit_i}\\n\");
    f__fahrenheit_i := c__celsius_i.round_toward_positive();
    write_output(\"{f__fahrenheit_i}\\n\");
    c__celsius_i := COLD__CELSIUS_I;
    f__fahrenheit_i := c__celsius_i.round_toward_negative();
    write_output(\"{f__fahrenheit_i}\\n\");
    f__fahrenheit_i := c__celsius_i.round_toward_positive();
    write_output(\"{f__fahrenheit_i}\\n\");
    f__fahrenheit_i := COLDEST__FAHRENHEIT_I;
    c__celsius_i := f__fahrenheit_i.round_toward_negative();
    write_output(\"{c__celsius_i}\\n\");
    c__celsius_i := f__fahrenheit_i.round_nearest_even();
    write_output(\"{c__celsius_i}\\n\");
    f__fahrenheit_i := HOTTEST__FAHRENHEIT_I;
    c__celsius_i := f__fahrenheit_i.round_toward_positive();
    write_output(\"{c__celsius_i}\\n\");
    c__celsius_i := f__fahrenheit_i.round_nearest_even();
    write_output(\"{c__celsius_i}\\n\");
    return;
} end main;
";
    recipes_ok(
        "readings_wide",
        wide,
        &recipes,
        "9000000000000000033\n9000000000000000034\n\
         -8999999999999999970\n-8999999999999999969\n\
         -5124095576030431023\n-5124095576030431022\n\
         5124095576030430987\n5124095576030430986\n",
    );
    // A converted reading beyond 64 bits stops with L1009, as on the VM
    // beyond 128.
    let src = "procedure main(void) {
    constant HOTTEST__CELSIUS_I := 9_000_000_000_000_000_000__celsius_i;
    variable c__celsius_i range -9_000_000_000_000_000_000__celsius_i .. 9_000_000_000_000_000_000__celsius_i := HOTTEST__CELSIUS_I;
    variable f__fahrenheit_i range -9_223_372_036_854_775_808__fahrenheit_i .. 9_223_372_036_854_775_807__fahrenheit_i := 0;
    write_output(\"1\\n\");
    f__fahrenheit_i := c__celsius_i.round_toward_negative();
    write_output(\"{f__fahrenheit_i}\\n\");
    return;
} end main;
";
    let dir = Dir::new("reading_overflow", &[]);
    let o = native_with("reading_overflow", src, &recipes, "main", &dir.0);
    assert_eq!(o.stdout, "1\n");
    assert_eq!(error_at(&o), ("L1009".to_string(), 6), "{}", o.stderr);
    assert!(
        o.stderr
            .contains("arithmetic overflow converting celsius to fahrenheit"),
        "{}",
        o.stderr
    );
}

/// A converted value beyond 64 bits stops natively with L1009 (the VM's
/// whole numbers are 128-bit), above and below zero.
#[test]
fn conversions_beyond_64_bits_stop() {
    let recipes = crate::units::tests::conversions();
    for (k, value) in ["9_223_372_036_854_776", "-9_223_372_036_854_776"]
        .iter()
        .enumerate()
    {
        let src = format!(
            "procedure main(void) {{
    constant DISTANCE__KILOMETRES_I := {value}__kilometres_i;
    variable k__kilometres_i range -9_223_372_036_854_776__kilometres_i .. 9_223_372_036_854_776__kilometres_i := DISTANCE__KILOMETRES_I;
    variable m__metres_i range -9_223_372_036_854_775_808__metres_i .. 9_223_372_036_854_775_807__metres_i := 0;
    write_output(\"1\\n\");
    m__metres_i := k__kilometres_i;
    write_output(\"{{m__metres_i}}\\n\");
    return;
}} end main;
"
        );
        let dir = Dir::new(&format!("conversion_overflow{k}"), &[]);
        let o = native_with(
            &format!("conversion_overflow{k}"),
            &src,
            &recipes,
            "main",
            &dir.0,
        );
        assert_eq!(o.stdout, "1\n");
        assert_eq!(error_at(&o), ("L1009".to_string(), 6), "{}", o.stderr);
        assert!(
            o.stderr
                .contains("arithmetic overflow converting kilometres to metres"),
            "{}",
            o.stderr
        );
    }
    // A product beyond 64 bits whose result fits, as on the VM.
    let src = "procedure main(void) {
    constant LONGEST__INCHES_I := 9_223_372_036_854_775_807__inches_i;
    variable i__inches_i range ? := LONGEST__INCHES_I;
    variable h__half_metres_i range ? := 0;
    h__half_metres_i := i__inches_i.round_nearest_even();
    write_output(\"{h__half_metres_i}\\n\");
    h__half_metres_i := i__inches_i.round_toward_negative();
    write_output(\"{h__half_metres_i}\\n\");
    return;
} end main;
";
    recipes_ok(
        "conversion_fits",
        src,
        &recipes,
        "468547299472222611\n468547299472222610\n",
    );
}

/// Text holes (LN-253) natively: every kind a hole shows, written part by
/// part and built as a value of its longest length, standard error too.
#[test]
fn holes_match_the_vm() {
    use crate::tests_holes as h;
    let o = same_with("holes", h::HOLES_PROGRAM, &h::holes_types(), "main", &[]);
    assert_eq!(
        (o.stdout.as_str(), o.exit),
        (h::HOLES_OUTPUT, 0),
        "{}",
        o.stderr
    );
    let dir = Dir::new("holes_to_error", &[]);
    let o = process_same(
        "holes_to_error",
        "constant WIDTH__COUNT_I := -42__count_i;\nprocedure main(void) {\n    variable letter__character := \"x\";\n    variable name__text[6__count_i] := \"ab\";\n    write_error(\"width {WIDTH__COUNT_I}, {letter__character}, [{name__text}]\\n\");\n    write_output(\"out [{name__text}] {{}}\\n\");\n    return;\n} end main;\n",
        &[],
        b"",
        &dir.0,
    );
    assert_eq!(o.stdout, b"out [ab] {}\n");
    assert_eq!((o.err().as_str(), o.exit), ("width -42, x, [ab]\n", 0));
}

/// The dual-engine tests of `main.rs` for these features, natively.
#[test]
fn named_text_types_match_the_vm() {
    let more = shared::more();
    let (src, out) = shared::named_text_program();
    recipes_ok("named_text", &src, &more, out);
    let src = shared::named_text_parameter_program();
    recipes_ok("named_text_parameter", &src, &more, "true\nr\n");
    let [parameter, assigned] = shared::named_text_too_long();
    recipes_fail("named_text_parameter_long", &parameter, &more, "L1011", 5);
    recipes_fail("named_text_assigned_long", &assigned, &more, "L1011", 3);
    // An array of named text past its end names the same dimension on
    // both engines (LN-1482).
    let past = shared::main_with(
        "    variable names__wire_name[2__count_i] := { all := \"b\" };\n    variable i__count_i range 0 .. 9__count_i := 2__count_i;\n    write_output(\"{names__wire_name[first + i__count_i]}\\n\");\n",
    );
    recipes_fail("named_text_past_end", &past, &more, "L1001", 4);
}

#[test]
fn queues_sets_and_maps_match_the_vm() {
    let (src, out) = shared::collections_program();
    recipes_ok("collections", &src, &shared::more(), out);
}

#[test]
fn pure_methods_match_the_vm() {
    ok(
        "pure_methods",
        shared::PURE_METHODS,
        "main",
        &[],
        shared::PURE_METHODS_OUTPUT,
    );
}

#[test]
fn full_collections_stop_with_l1018() {
    for (k, (src, line)) in shared::full_collections().into_iter().enumerate() {
        recipes_fail(&format!("full{k}"), &src, &shared::more(), "L1018", line);
    }
}

#[test]
fn views_match_the_vm() {
    let (src, out) = shared::views_program();
    recipes_ok("views", &src, &shared::more(), out);
    for (k, src) in shared::views_out_of_bounds().into_iter().enumerate() {
        recipes_fail(
            &format!("view_bounds{k}"),
            &src,
            &shared::more(),
            "L1001",
            4,
        );
    }
}

/// Views with no rows keep their later dimensions (LN-433), a fill of an
/// empty view stores nothing (LN-410), and `last` in a later dimension
/// reads no row (LN-430): the same output, error, and place on the VM,
/// on Windows, and on Linux.
#[test]
fn empty_views_and_later_lasts_match_the_vm() {
    use crate::tests_views as v;
    ok(
        "empty_views",
        v::EMPTY_VIEWS,
        "main",
        &[],
        v::EMPTY_VIEWS_OUTPUT,
    );
    let store = v::last_in_a_later_dimension(
        "    g__count_i[row: first + at__count_i][col: last] := 1__count_i rem zero__count_i;\n",
    );
    let o = fails("later_last_store", &store, &[], "L1002", 6);
    assert!(o.stderr.contains("6:56"), "{}", o.stderr);
    let read = v::last_in_a_later_dimension(
        "    write_output(\"{g__count_i[row: first + at__count_i][col: last]}\");\n",
    );
    let o = fails("later_last_read", &read, &[], "L1001", 6);
    assert!(o.stderr.contains("6:20"), "{}", o.stderr);
}

/// Blocks, columns, and rows of more dimensions (R84, LN-250), read and
/// written in place with steps of their own, passed to parameters that
/// take steps, and their bounds checked when they are made.
#[test]
fn block_views_match_the_vm() {
    use crate::tests_views as v;
    ok(
        "block_views",
        v::BLOCK_VIEWS,
        "main",
        &[],
        v::BLOCK_VIEWS_OUTPUT,
    );
    for (k, (src, _)) in v::block_views_out_of_bounds().into_iter().enumerate() {
        fails(&format!("block_view_bounds{k}"), &src, &[], "L1001", 4);
    }
    fails(
        "block_view_shape",
        v::BLOCK_VIEW_WRONG_SHAPE,
        &[],
        "L1011",
        4,
    );
    // A fill value stored into a view meets the array's range (L1020).
    ok(
        "block_view_fill",
        &v::view_store(
            "    grid__count_i[x: all][y: first + 1__count_i] := { all := n__count_i };\n",
        ),
        "main",
        &[],
        "{{1, 7, 1}, {1, 7, 1}}\n",
    );
    fails(
        "block_view_fill_range",
        &v::view_store("    n__count_i := HUGE__COUNT_I;\n    grid__count_i[x: all][y: first + 1__count_i] := { all := n__count_i };\n"),
        &[],
        "L1020",
        9,
    );
    // A text helper is a method of text (LN-195): a column of characters
    // is a character array, which the checker refuses as a receiver.
}

#[test]
fn text_helpers_match_the_vm() {
    let (src, out) = shared::text_helpers_program();
    recipes_ok("text_helpers", &src, &shared::more(), out);
    let src = shared::main_with(
        "    constant PAST_ASCII__COUNT_I := 200__count_i;\n    write_output(character_from_code(PAST_ASCII__COUNT_I));\n",
    );
    recipes_fail("from_code_200", &src, &shared::more(), "L1019", 3);
}

/// Types for the programs below: a named text type in a record, beside a
/// nullable field and an array field, and a choice.
const EXTRA_TYPES: &str = r#"type tag is text[3__count_i];

record entry {
    name__tag;
    rank__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    marks__count_i[2__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}

choice gate {
    AND__GATE,
    OR__GATE,
    NOT__GATE,
}
"#;

fn extra() -> Vec<Recipe> {
    vec![Recipe {
        file: "extra.recipe".into(),
        source: EXTRA_TYPES.into(),
    }]
}

/// A queue whose ring wraps; sets and maps of records, choices, flags,
/// characters, bit patterns, and named text (R88's order, a null field
/// first); copies, results, parameters, and a module-level queue.
const MORE_COLLECTIONS: &str = concat!(
    r#"// What the queues start with and take in.
constant STARTING__COUNT_I_QUEUE[3__count_i] := {
    1__count_i,
    2__count_i,
    3__count_i,
};
constant WRAP_FIRST__COUNT_I := 4__count_i;
constant WRAP_SECOND__COUNT_I := 5__count_i;
constant COPY_EXTRA__COUNT_I := 6__count_i;
constant REFILL__COUNT_I := 9__count_i;
constant SCALE__COUNT_I := 10__count_i;
constant FIRST_NOTE__COUNT_I := 7__count_i;
constant SECOND_NOTE__COUNT_I := 8__count_i;
// The entries' ranks and marks; a gate's entry has its number as both.
constant BOB_RANK__COUNT_I := 2__count_i;
constant AL_RANK__COUNT_I := -5__count_i;
constant AL_MARK__COUNT_I := 3__count_i;
constant UNKNOWN_RANK__COUNT_I := 3__count_i;
constant AND_NUMBER__COUNT_I := 2__count_i;
constant NOT_NUMBER__COUNT_I := 3__count_i;
// The keys and values of the maps, and the masks in the set.
constant FALSE_COUNT__COUNT_I := 2__count_i;
constant MIDDLE_KEY__COUNT_I := -3__count_i;
constant LARGEST_KEY__COUNT_I := 10__count_i;
constant SMALLEST_KEY__COUNT_I := -30__count_i;
constant HIGH_NIBBLE__BITS8 := 0xF0;
constant LOW_NIBBLE__BITS8 := 0x0F;
constant ALL_BITS__BITS8 := 0xFF;

variable log__count_i_queue[4__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {};

procedure note(n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    log__count_i_queue := log__count_i_queue.add(n__count_i);
    return;
} end note;

// Prints a nullable number, or the second argument when it is null.
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;

function total__count_i(items__count_i_queue range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for n__count_i in items__count_i_queue {
        sum__count_i := sum__count_i + n__count_i;
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end total__count_i;

function entry__entry(name__tag, rank__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, mark__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    return entry {
        name__tag := name__tag,
        rank__count_i_n := rank__count_i_n,
        marks__count_i := { all := mark__count_i },
    };
} end entry__entry;

function starting__entry_set(void) {
    variable result__entry_set[8__count_i] := {
        entry__entry("bob", BOB_RANK__COUNT_I, 1__count_i),
        entry__entry("al", null, 1__count_i),
        entry__entry("bob", null, 1__count_i),
        entry__entry("bob", BOB_RANK__COUNT_I, 0),
        entry__entry("al", AL_RANK__COUNT_I, AL_MARK__COUNT_I),
        entry__entry("al", AL_RANK__COUNT_I, AL_MARK__COUNT_I),
    };
    return result__entry_set;
} end starting__entry_set;

procedure main(void) {
    variable ring__count_i_queue[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := STARTING__COUNT_I_QUEUE;
    variable copy__count_i_queue[5__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {};
    variable entries__entry_set[8__count_i] := starting__entry_set();
    variable last__entry_n := null;
    variable gates__gate_to_entry_map[4__count_i] := {};
    variable smallest__entry_n := null;
    variable flags__flag_to_count_i_map[2__count_i] range ? := {};
    variable numbers__count_i_to_tag_map[4__count_i] range ? := {};
    variable largest__tag_n := null;
    variable letters__character_set[4__count_i] := {
        "c",
        "a",
        "b",
    };
    variable masks__bits8_set[4__count_i] := {
        HIGH_NIBBLE__BITS8,
        LOW_NIBBLE__BITS8,
        ALL_BITS__BITS8,
    };
    variable empty__tag_to_count_i_map[2__count_i] range ? := {};
    ring__count_i_queue := ring__count_i_queue.without_first();
    ring__count_i_queue := ring__count_i_queue.without_first();
    ring__count_i_queue := ring__count_i_queue.add(WRAP_FIRST__COUNT_I);
    ring__count_i_queue := ring__count_i_queue.add(WRAP_SECOND__COUNT_I);
    write_output("{{");
    start loop_shown_198 for shown_198__count_i in ring__count_i_queue {
        start context_shown_199 if loop_shown_198.restarts() > 0 {
            write_output(", ");
            leave context_shown_199;
        } end context_shown_199;
        write_output("{shown_198__count_i}");
        restart loop_shown_198;
    } end loop_shown_198;
    write_output("}}");
    write_output("\n");
    write_output("{total__count_i(ring__count_i_queue)}");
    write_output("\n");
    copy__count_i_queue := ring__count_i_queue;
    copy__count_i_queue := copy__count_i_queue.add(COPY_EXTRA__COUNT_I);
    write_output("{{");
    start loop_shown_195 for shown_195__count_i in copy__count_i_queue {
        start context_shown_196 if loop_shown_195.restarts() > 0 {
            write_output(", ");
            leave context_shown_196;
        } end context_shown_196;
        write_output("{shown_195__count_i}");
        restart loop_shown_195;
    } end loop_shown_195;
    write_output("}}");
    write_output("\n");
    show_count(ring__count_i_queue.last(), 0);
    ring__count_i_queue := ring__count_i_queue.without_last();
    show_count(ring__count_i_queue.first(), 0);
    show_count(ring__count_i_queue.last(), 0);
    ring__count_i_queue := ring__count_i_queue.add(REFILL__COUNT_I);
    start loop_drain for n__count_i in ring__count_i_queue {
        ring__count_i_queue := ring__count_i_queue.without_first();
        ring__count_i_queue := ring__count_i_queue.add(n__count_i * SCALE__COUNT_I);
        restart loop_drain;
    } end loop_drain;
    write_output("{{");
    start loop_shown_198_2 for shown_198__count_i in ring__count_i_queue {
        start context_shown_199_2 if loop_shown_198_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_199_2;
        } end context_shown_199_2;
        write_output("{shown_198__count_i}");
        restart loop_shown_198_2;
    } end loop_shown_198_2;
    write_output("}}");
    write_output("\n");
    start loop_entries for e__entry in entries__entry_set {
        write_output("entry {{ ");
        write_output("name__tag := ");
        write_output("{e__entry.name__tag}");
        write_output(", rank__count_i_n := ");
        start context_shown_24 on e__entry.rank__count_i_n {
            null {
                write_output("null");
                leave context_shown_24;
            }
            not null {
                write_output("{e__entry.rank__count_i_n}");
                leave context_shown_24;
            }
        } end context_shown_24;
        write_output(", marks__count_i := ");
        write_output("{{");
        start loop_shown_25 for shown_25__count_i in e__entry.marks__count_i {
            start context_shown_26 if loop_shown_25.restarts() > 0 {
                write_output(", ");
                leave context_shown_26;
            } end context_shown_26;
            write_output("{shown_25__count_i}");
            restart loop_shown_25;
        } end loop_shown_25;
        write_output("}}");
        write_output(" }}");
        write_output("\n");
        restart loop_entries;
    } end loop_entries;
    write_output("{entries__entry_set.used()}");
    write_output("\n");
    show_index(entries__entry_set.index_of(entry__entry("bob", null, 1__count_i)), -1__count_i);
    start context_shown_208 if entries__entry_set.index_of(entry__entry("bob", UNKNOWN_RANK__COUNT_I, 1__count_i)) is null {
        write_output("true\n");
        leave context_shown_208;
    } else {
        write_output("false\n");
        leave context_shown_208;
    } end context_shown_208;
    start context_shown_209 if entries__entry_set.first() is null {
        write_output("true\n");
        leave context_shown_209;
    } else {
        write_output("false\n");
        leave context_shown_209;
    } end context_shown_209;
    entries__entry_set := entries__entry_set.without_first();
    last__entry_n := entries__entry_set.last();
    entries__entry_set := entries__entry_set.without_last();
    start context_last on last__entry_n {
        null {
            leave context_last;
        }
        not null {
            write_output("entry {{ ");
            write_output("name__tag := ");
            write_output("{last__entry_n.name__tag}");
            write_output(", rank__count_i_n := ");
            start context_shown_212 on last__entry_n.rank__count_i_n {
                null {
                    write_output("null");
                    leave context_shown_212;
                }
                not null {
                    write_output("{last__entry_n.rank__count_i_n}");
                    leave context_shown_212;
                }
            } end context_shown_212;
            write_output(", marks__count_i := ");
            write_output("{{");
            start loop_shown_213 for shown_213__count_i in last__entry_n.marks__count_i {
                start context_shown_214 if loop_shown_213.restarts() > 0 {
                    write_output(", ");
                    leave context_shown_214;
                } end context_shown_214;
                write_output("{shown_213__count_i}");
                restart loop_shown_213;
            } end loop_shown_213;
            write_output("}}");
            write_output(" }}");
            write_output("\n");
            write_output("{last__entry_n.name__tag}\n");
            leave context_last;
        }
    } end context_last;
    write_output("{{");
    start loop_shown_219 for shown_219__entry in entries__entry_set {
        start context_shown_220 if loop_shown_219.restarts() > 0 {
            write_output(", ");
            leave context_shown_220;
        } end context_shown_220;
        write_output("entry {{ ");
        write_output("name__tag := ");
        write_output("{shown_219__entry.name__tag}");
        write_output(", rank__count_i_n := ");
        start context_shown_223 on shown_219__entry.rank__count_i_n {
            null {
                write_output("null");
                leave context_shown_223;
            }
            not null {
                write_output("{shown_219__entry.rank__count_i_n}");
                leave context_shown_223;
            }
        } end context_shown_223;
        write_output(", marks__count_i := ");
        write_output("{{");
        start loop_shown_224 for shown_224__count_i in shown_219__entry.marks__count_i {
            start context_shown_225 if loop_shown_224.restarts() > 0 {
                write_output(", ");
                leave context_shown_225;
            } end context_shown_225;
            write_output("{shown_224__count_i}");
            restart loop_shown_224;
        } end loop_shown_224;
        write_output("}}");
        write_output(" }}");
        restart loop_shown_219;
    } end loop_shown_219;
    write_output("}}");
    write_output("\n");
    gates__gate_to_entry_map := gates__gate_to_entry_map.add(NOT__GATE, entry__entry("n", 1__count_i, 1__count_i));
    gates__gate_to_entry_map := gates__gate_to_entry_map.add(AND__GATE, entry__entry("a", AND_NUMBER__COUNT_I, AND_NUMBER__COUNT_I));
    gates__gate_to_entry_map[NOT__GATE] := entry__entry("not", NOT_NUMBER__COUNT_I, NOT_NUMBER__COUNT_I);
    write_output("{{");
    start loop_shown_242 for shown_242__gate in gates__gate_to_entry_map {
        constant SHOWN_VALUE_242__ENTRY_N := gates__gate_to_entry_map[shown_242__gate];
        start context_shown_243 if loop_shown_242.restarts() > 0 {
            write_output(", ");
            leave context_shown_243;
        } end context_shown_243;
        start context_shown_244 on shown_242__gate {
            AND__GATE {
                write_output("AND__GATE");
                leave context_shown_244;
            }
            OR__GATE {
                write_output("OR__GATE");
                leave context_shown_244;
            }
            NOT__GATE {
                write_output("NOT__GATE");
                leave context_shown_244;
            }
        } end context_shown_244;
        write_output(" := ");
        start context_shown_250 on SHOWN_VALUE_242__ENTRY_N {
            null {
                write_output("null");
                leave context_shown_250;
            }
            not null {
                write_output("entry {{ ");
                write_output("name__tag := ");
                write_output("{SHOWN_VALUE_242__ENTRY_N.name__tag}");
                write_output(", rank__count_i_n := ");
                start context_shown_247 on SHOWN_VALUE_242__ENTRY_N.rank__count_i_n {
                    null {
                        write_output("null");
                        leave context_shown_247;
                    }
                    not null {
                        write_output("{SHOWN_VALUE_242__ENTRY_N.rank__count_i_n}");
                        leave context_shown_247;
                    }
                } end context_shown_247;
                write_output(", marks__count_i := ");
                write_output("{{");
                start loop_shown_248 for shown_248__count_i in SHOWN_VALUE_242__ENTRY_N.marks__count_i {
                    start context_shown_249 if loop_shown_248.restarts() > 0 {
                        write_output(", ");
                        leave context_shown_249;
                    } end context_shown_249;
                    write_output("{shown_248__count_i}");
                    restart loop_shown_248;
                } end loop_shown_248;
                write_output("}}");
                write_output(" }}");
                leave context_shown_250;
            }
        } end context_shown_250;
        restart loop_shown_242;
    } end loop_shown_242;
    write_output("}}");
    write_output("\n");
    smallest__entry_n := gates__gate_to_entry_map.first();
    gates__gate_to_entry_map := gates__gate_to_entry_map.without_first();
    start context_smallest on smallest__entry_n {
        null {
            write_output("z\n");
            leave context_smallest;
        }
        not null {
            write_output("{smallest__entry_n.name__tag}\n");
            leave context_smallest;
        }
    } end context_smallest;
    start context_shown_241 if gates__gate_to_entry_map[OR__GATE] is null {
        write_output("true\n");
        leave context_shown_241;
    } else {
        write_output("false\n");
        leave context_shown_241;
    } end context_shown_241;
    write_output("{{");
    start loop_shown_242_2 for shown_242__gate in gates__gate_to_entry_map {
        constant SHOWN_VALUE_242__ENTRY_N := gates__gate_to_entry_map[shown_242__gate];
        start context_shown_243_2 if loop_shown_242_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_243_2;
        } end context_shown_243_2;
        start context_shown_244_2 on shown_242__gate {
            AND__GATE {
                write_output("AND__GATE");
                leave context_shown_244_2;
            }
            OR__GATE {
                write_output("OR__GATE");
                leave context_shown_244_2;
            }
            NOT__GATE {
                write_output("NOT__GATE");
                leave context_shown_244_2;
            }
        } end context_shown_244_2;
        write_output(" := ");
        start context_shown_250_2 on SHOWN_VALUE_242__ENTRY_N {
            null {
                write_output("null");
                leave context_shown_250_2;
            }
            not null {
                write_output("entry {{ ");
                write_output("name__tag := ");
                write_output("{SHOWN_VALUE_242__ENTRY_N.name__tag}");
                write_output(", rank__count_i_n := ");
                start context_shown_247_2 on SHOWN_VALUE_242__ENTRY_N.rank__count_i_n {
                    null {
                        write_output("null");
                        leave context_shown_247_2;
                    }
                    not null {
                        write_output("{SHOWN_VALUE_242__ENTRY_N.rank__count_i_n}");
                        leave context_shown_247_2;
                    }
                } end context_shown_247_2;
                write_output(", marks__count_i := ");
                write_output("{{");
                start loop_shown_248_2 for shown_248__count_i in SHOWN_VALUE_242__ENTRY_N.marks__count_i {
                    start context_shown_249_2 if loop_shown_248_2.restarts() > 0 {
                        write_output(", ");
                        leave context_shown_249_2;
                    } end context_shown_249_2;
                    write_output("{shown_248__count_i}");
                    restart loop_shown_248_2;
                } end loop_shown_248_2;
                write_output("}}");
                write_output(" }}");
                leave context_shown_250_2;
            }
        } end context_shown_250_2;
        restart loop_shown_242_2;
    } end loop_shown_242_2;
    write_output("}}");
    write_output("\n");
    flags__flag_to_count_i_map := flags__flag_to_count_i_map.add(true, 1__count_i);
    flags__flag_to_count_i_map := flags__flag_to_count_i_map.add(false, FALSE_COUNT__COUNT_I);
    write_output("{{");
    start loop_shown_252 for shown_252__flag in flags__flag_to_count_i_map {
        constant SHOWN_VALUE_252__COUNT_I_N := flags__flag_to_count_i_map[shown_252__flag];
        start context_shown_253 if loop_shown_252.restarts() > 0 {
            write_output(", ");
            leave context_shown_253;
        } end context_shown_253;
        start context_shown_254 if shown_252__flag {
            write_output("true");
            leave context_shown_254;
        } else {
            write_output("false");
            leave context_shown_254;
        } end context_shown_254;
        write_output(" := ");
        start context_shown_255 on SHOWN_VALUE_252__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_255;
            }
            not null {
                write_output("{SHOWN_VALUE_252__COUNT_I_N}");
                leave context_shown_255;
            }
        } end context_shown_255;
        restart loop_shown_252;
    } end loop_shown_252;
    write_output("}}");
    write_output("\n");
    numbers__count_i_to_tag_map := numbers__count_i_to_tag_map.add(MIDDLE_KEY__COUNT_I, "x");
    numbers__count_i_to_tag_map := numbers__count_i_to_tag_map.add(LARGEST_KEY__COUNT_I, "ten");
    numbers__count_i_to_tag_map := numbers__count_i_to_tag_map.add(SMALLEST_KEY__COUNT_I, "y");
    write_output("{{");
    start loop_shown_257 for shown_257__count_i in numbers__count_i_to_tag_map {
        constant SHOWN_VALUE_257__TAG_N := numbers__count_i_to_tag_map[shown_257__count_i];
        start context_shown_258 if loop_shown_257.restarts() > 0 {
            write_output(", ");
            leave context_shown_258;
        } end context_shown_258;
        write_output("{shown_257__count_i}");
        write_output(" := ");
        start context_shown_259 on SHOWN_VALUE_257__TAG_N {
            null {
                write_output("null");
                leave context_shown_259;
            }
            not null {
                write_output("{SHOWN_VALUE_257__TAG_N}");
                leave context_shown_259;
            }
        } end context_shown_259;
        restart loop_shown_257;
    } end loop_shown_257;
    write_output("}}");
    write_output("\n");
    largest__tag_n := numbers__count_i_to_tag_map.last();
    start context_shown_261 if largest__tag_n is null {
        write_output("true\n");
        leave context_shown_261;
    } else {
        write_output("false\n");
        leave context_shown_261;
    } end context_shown_261;
    start context_largest on largest__tag_n {
        null {
            leave context_largest;
        }
        not null {
            start context_shown_262 if largest__tag_n == "ten" {
                write_output("true\n");
                leave context_shown_262;
            } else {
                write_output("false\n");
                leave context_shown_262;
            } end context_shown_262;
            write_output("{largest__tag_n}\n");
            leave context_largest;
        }
    } end context_largest;
    write_output("{{");
    start loop_shown_266 for shown_266__character in letters__character_set {
        start context_shown_267 if loop_shown_266.restarts() > 0 {
            write_output(", ");
            leave context_shown_267;
        } end context_shown_267;
        write_output("{shown_266__character}");
        restart loop_shown_266;
    } end loop_shown_266;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_masks for mask__bits8 in masks__bits8_set {
        start context_mask_comma if loop_masks.restarts() > 0 {
            write_output(", ");
            leave context_mask_comma;
        } end context_mask_comma;
        write_hex_digits(to_bits64(to_count(mask__bits8)), DIGITS8__COUNT_I);
        restart loop_masks;
    } end loop_masks;
    write_output("}}\n");
    show_index(masks__bits8_set.index_of(ALL_BITS__BITS8), -1__count_i);
    write_output("{{");
    start loop_shown_272 for shown_272__tag in empty__tag_to_count_i_map {
        constant SHOWN_VALUE_272__COUNT_I_N := empty__tag_to_count_i_map[shown_272__tag];
        start context_shown_273 if loop_shown_272.restarts() > 0 {
            write_output(", ");
            leave context_shown_273;
        } end context_shown_273;
        write_output("{shown_272__tag}");
        write_output(" := ");
        start context_shown_274 on SHOWN_VALUE_272__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_274;
            }
            not null {
                write_output("{SHOWN_VALUE_272__COUNT_I_N}");
                leave context_shown_274;
            }
        } end context_shown_274;
        restart loop_shown_272;
    } end loop_shown_272;
    write_output("}}");
    write_output("\n");
    start context_shown_276 if empty__tag_to_count_i_map.first() is null {
        write_output("true\n");
        leave context_shown_276;
    } else {
        write_output("false\n");
        leave context_shown_276;
    } end context_shown_276;
    empty__tag_to_count_i_map := empty__tag_to_count_i_map.without_last();
    start context_shown_277 if empty__tag_to_count_i_map.last() is null {
        write_output("true\n");
        leave context_shown_277;
    } else {
        write_output("false\n");
        leave context_shown_277;
    } end context_shown_277;
    note(FIRST_NOTE__COUNT_I);
    note(SECOND_NOTE__COUNT_I);
    write_output("{{");
    start loop_shown_278 for shown_278__count_i in log__count_i_queue {
        start context_shown_279 if loop_shown_278.restarts() > 0 {
            write_output(", ");
            leave context_shown_279;
        } end context_shown_279;
        write_output("{shown_278__count_i}");
        restart loop_shown_278;
    } end loop_shown_278;
    write_output("}}");
    write_output("\n");
    write_output("{log__count_i_queue.capacity()}");
    write_output("\n");
    write_output("{log__count_i_queue.used()}");
    write_output("\n");
    return;
} end main;
"#,
    shared::hex_helper!()
);

/// Views of rows and of text, the text helpers at their edges, arrays of
/// named text, nullable named text, and named text keys.
const MORE_TEXT: &str = r#"// Where the words of `line__text` start, and their lengths.
constant POSITIVE_AT__COUNT_I := 2__count_i;
constant NEGATIVE_AT__COUNT_I := 5__count_i;
constant WORD_AT__COUNT_I := 8__count_i;
constant PADDED_AT__COUNT_I := 12__count_i;
constant END_AT__COUNT_I := 16__count_i;
constant NUMBER_LENGTH__COUNT_I := 2__count_i;
constant WORD_LENGTH__COUNT_I := 3__count_i;
// The cells of the grid that are marked, and what with.
constant MARKED_COLUMN__COUNT_I := 2__count_i;
constant MARK__COUNT_I := 5__count_i;
constant LAST_ROW__COUNT_I := 2__count_i;
constant CORNER_MARK__COUNT_I := 7__count_i;
constant ROW_TAIL__COUNT_I := 3__count_i;
constant LOWER_ROWS__COUNT_I := 2__count_i;
constant A_COUNT__COUNT_I := 2__count_i;
constant GREETING_CODE__COUNT_I := 72__count_i;

function row_total__count_i(row__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable total__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for n__count_i in row__count_i {
        total__count_i := total__count_i + n__count_i;
        restart loop_each;
    } end loop_each;
    return total__count_i;
} end row_total__count_i;

function first_or_default__tag(name__tag_n) {
    start context_name on name__tag_n {
        null {
            return "def";
        }
        not null {
            return name__tag_n;
        }
    } end context_name;
} end first_or_default__tag;

// Prints a nullable number, or the second argument when it is null.
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;

function shout__tag(name__tag) {
    return name__tag;
} end shout__tag;

procedure main(void) {
    variable grid__count_i[x: 3__count_i][y: 4__count_i] range ? := { all := 1__count_i };
    variable line__text[20__count_i] := "  12 -7 abc 0042";
    variable names__tag[3__count_i] := {
        "a",
        "bb",
        "ccc",
    };
    variable more__tag[2__count_i] := { all := "z" };
    variable maybe__tag_n := null;
    variable tags__tag_set[4__count_i] := {
        "b",
        "ab",
        " a",
        "b",
    };
    variable counts__tag_to_count_i_map[3__count_i] range ? := {};
    variable word__text[8__count_i] := line__text[first + POSITIVE_AT__COUNT_I .. first + POSITIVE_AT__COUNT_I + (NUMBER_LENGTH__COUNT_I - 1__count_i)];
    grid__count_i[x: first + 1__count_i][y: first + MARKED_COLUMN__COUNT_I] := MARK__COUNT_I;
    grid__count_i[x: first + LAST_ROW__COUNT_I][y: first] := CORNER_MARK__COUNT_I;
    write_output("{row_total__count_i(grid__count_i[x: first + 1__count_i][y: first + 1__count_i .. first + ROW_TAIL__COUNT_I])}");
    write_output("\n");
    write_output("{{");
    start loop_shown_106 for shown_106__count_i in grid__count_i[x: first + 1__count_i .. first + LOWER_ROWS__COUNT_I] {
        start context_shown_109 if loop_shown_106.restarts() > 0 {
            write_output(", ");
            leave context_shown_109;
        } end context_shown_109;
        write_output("{{");
        start loop_shown_107 for shown_107__count_i in shown_106__count_i {
            start context_shown_108 if loop_shown_107.restarts() > 0 {
                write_output(", ");
                leave context_shown_108;
            } end context_shown_108;
            write_output("{shown_107__count_i}");
            restart loop_shown_107;
        } end loop_shown_107;
        write_output("}}");
        restart loop_shown_106;
    } end loop_shown_106;
    write_output("}}");
    write_output("\n");
    start loop_rows for row__count_i in grid__count_i[x: first + 1__count_i .. last] {
        write_output("{row_total__count_i(row__count_i)}");
        write_output("\n");
        restart loop_rows;
    } end loop_rows;
    write_output("{word__text}\n");
    write_output("{word__text.used()}");
    write_output("\n");
    word__text := line__text[first + NEGATIVE_AT__COUNT_I .. first + NEGATIVE_AT__COUNT_I + (NUMBER_LENGTH__COUNT_I - 1__count_i)];
    write_output("{word__text}\n");
    start context_shown_115 if line__text[first + POSITIVE_AT__COUNT_I .. first + POSITIVE_AT__COUNT_I + (NUMBER_LENGTH__COUNT_I - 1__count_i)] == word__text[first .. first + (NUMBER_LENGTH__COUNT_I - 1__count_i)] {
        write_output("true\n");
        leave context_shown_115;
    } else {
        write_output("false\n");
        leave context_shown_115;
    } end context_shown_115;
    start context_shown_116 if line__text[first + POSITIVE_AT__COUNT_I .. first + POSITIVE_AT__COUNT_I + (NUMBER_LENGTH__COUNT_I - 1__count_i)] != "13" {
        write_output("true\n");
        leave context_shown_116;
    } else {
        write_output("false\n");
        leave context_shown_116;
    } end context_shown_116;
    show_count(line__text[first + POSITIVE_AT__COUNT_I .. last].parse_integer(), 0);
    show_count(line__text[first + NEGATIVE_AT__COUNT_I .. last].parse_integer(), 0);
    show_count(line__text[first + PADDED_AT__COUNT_I .. last].parse_integer(), 0);
    start context_shown_117 if line__text[first + WORD_AT__COUNT_I .. last].parse_integer() is null {
        write_output("true\n");
        leave context_shown_117;
    } else {
        write_output("false\n");
        leave context_shown_117;
    } end context_shown_117;
    start context_shown_21 if line__text.parse_integer() is null {
        write_output("true\n");
        leave context_shown_21;
    } else {
        write_output("false\n");
        leave context_shown_21;
    } end context_shown_21;
    start context_shown_119 if line__text[first + NEGATIVE_AT__COUNT_I .. first + NEGATIVE_AT__COUNT_I].parse_integer() is null {
        write_output("true\n");
        leave context_shown_119;
    } else {
        write_output("false\n");
        leave context_shown_119;
    } end context_shown_119;
    show_index(line__text.find("  "), -1__count_i);
    show_index(line__text.find(" "), -1__count_i);
    show_index(line__text.find("abc"), -1__count_i);
    start context_shown_120 if line__text.find("abcd") is null {
        write_output("true\n");
        leave context_shown_120;
    } else {
        write_output("false\n");
        leave context_shown_120;
    } end context_shown_120;
    start context_shown_121 if line__text[first + END_AT__COUNT_I .. last].find(" ") is null {
        write_output("true\n");
        leave context_shown_121;
    } else {
        write_output("false\n");
        leave context_shown_121;
    } end context_shown_121;
    start context_shown_123 if line__text.starts_with(" ") {
        write_output("true\n");
        leave context_shown_123;
    } else {
        write_output("false\n");
        leave context_shown_123;
    } end context_shown_123;
    start context_shown_125 if line__text[first + POSITIVE_AT__COUNT_I .. last].starts_with("12 -") {
        write_output("true\n");
        leave context_shown_125;
    } else {
        write_output("false\n");
        leave context_shown_125;
    } end context_shown_125;
    start context_shown_127 if line__text[first + POSITIVE_AT__COUNT_I .. first + POSITIVE_AT__COUNT_I].starts_with("12") {
        write_output("true\n");
        leave context_shown_127;
    } else {
        write_output("false\n");
        leave context_shown_127;
    } end context_shown_127;
    write_output("{{");
    start loop_shown_names for shown_name__tag in names__tag {
        start context_shown_names_comma if loop_shown_names.restarts() > 0 {
            write_output(", ");
            leave context_shown_names_comma;
        } end context_shown_names_comma;
        write_output("{shown_name__tag}");
        restart loop_shown_names;
    } end loop_shown_names;
    write_output("}}");
    write_output("\n");
    start context_shown_134 if more__tag[first + 1__count_i] == "z" {
        write_output("true\n");
        leave context_shown_134;
    } else {
        write_output("false\n");
        leave context_shown_134;
    } end context_shown_134;
    names__tag[first] := line__text[first + WORD_AT__COUNT_I .. first + WORD_AT__COUNT_I + (WORD_LENGTH__COUNT_I - 1__count_i)];
    write_output(names__tag[first]);
    write_output("\n");
    show_line(first_or_default__tag(maybe__tag_n));
    maybe__tag_n := "xy";
    show_line(first_or_default__tag(maybe__tag_n));
    start context_maybe if maybe__tag_n is not null {
        write_output("{maybe__tag_n}\n");
        leave context_maybe;
    } end context_maybe;
    start context_shown_143 if shout__tag("q") == "q" {
        write_output("true\n");
        leave context_shown_143;
    } else {
        write_output("false\n");
        leave context_shown_143;
    } end context_shown_143;
    write_output("{{");
    start loop_shown_tags for shown_tag__tag in tags__tag_set {
        start context_shown_tags_comma if loop_shown_tags.restarts() > 0 {
            write_output(", ");
            leave context_shown_tags_comma;
        } end context_shown_tags_comma;
        write_output("{shown_tag__tag}");
        restart loop_shown_tags;
    } end loop_shown_tags;
    write_output("}}");
    write_output("\n");
    show_index(tags__tag_set.index_of("ab"), -1__count_i);
    counts__tag_to_count_i_map := counts__tag_to_count_i_map.add(line__text[first + WORD_AT__COUNT_I .. first + WORD_AT__COUNT_I], A_COUNT__COUNT_I);
    show_count(counts__tag_to_count_i_map["a"], 0);
    write_output("{{");
    start loop_shown_147 for shown_147__tag in counts__tag_to_count_i_map {
        constant SHOWN_VALUE_147__COUNT_I_N := counts__tag_to_count_i_map[shown_147__tag];
        start context_shown_148 if loop_shown_147.restarts() > 0 {
            write_output(", ");
            leave context_shown_148;
        } end context_shown_148;
        write_output("{shown_147__tag}");
        write_output(" := ");
        start context_shown_149 on SHOWN_VALUE_147__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_149;
            }
            not null {
                write_output("{SHOWN_VALUE_147__COUNT_I_N}");
                leave context_shown_149;
            }
        } end context_shown_149;
        restart loop_shown_147;
    } end loop_shown_147;
    write_output("}}");
    write_output("\n");
    start loop_keys for key__tag in counts__tag_to_count_i_map {
        write_output("{key__tag.used()}");
        write_output("\n");
        restart loop_keys;
    } end loop_keys;
    write_output(character_from_code(GREETING_CODE__COUNT_I));
    write_output("\n");
    start context_shown_153 if character_from_code(0) == character_from_code(0) {
        write_output("true\n");
        leave context_shown_153;
    } else {
        write_output("false\n");
        leave context_shown_153;
    } end context_shown_153;
    return;
} end main;
procedure show_line(line__text[]) {
    write_output("{line__text}\n");
    return;
} end show_line;
"#;

#[test]
fn more_collections_match_the_vm() {
    recipes_ok(
        "more_collections",
        MORE_COLLECTIONS,
        &extra(),
        r#"{3, 4, 5}
12
{3, 4, 5, 6}
5
3
4
{30, 40, 90}
entry { name__tag := al, rank__count_i_n := null, marks__count_i := {1, 1} }
entry { name__tag := al, rank__count_i_n := -5, marks__count_i := {3, 3} }
entry { name__tag := bob, rank__count_i_n := null, marks__count_i := {1, 1} }
entry { name__tag := bob, rank__count_i_n := 2, marks__count_i := {0, 0} }
entry { name__tag := bob, rank__count_i_n := 2, marks__count_i := {1, 1} }
5
2
true
false
entry { name__tag := bob, rank__count_i_n := 2, marks__count_i := {1, 1} }
bob
{entry { name__tag := al, rank__count_i_n := -5, marks__count_i := {3, 3} }, entry { name__tag := bob, rank__count_i_n := null, marks__count_i := {1, 1} }, entry { name__tag := bob, rank__count_i_n := 2, marks__count_i := {0, 0} }}
{AND__GATE := entry { name__tag := a, rank__count_i_n := 2, marks__count_i := {2, 2} }, NOT__GATE := entry { name__tag := not, rank__count_i_n := 3, marks__count_i := {3, 3} }}
a
true
{NOT__GATE := entry { name__tag := not, rank__count_i_n := 3, marks__count_i := {3, 3} }}
{false := 2, true := 1}
{-30 := y, -3 := x, 10 := ten}
false
true
ten
{a, b, c}
{0x0f, 0xf0, 0xff}
2
{}
true
true
{7, 8}
4
2
"#,
    );
}

#[test]
fn more_views_and_text_match_the_vm() {
    recipes_ok(
        "more_text",
        MORE_TEXT,
        &extra(),
        r#"7
{{1, 1, 5, 1}, {7, 1, 1, 1}}
8
10
12
2
-7
false
true
12
-7
42
true
true
true
0
0
8
true
true
true
true
false
{a, bb, ccc}
true
abc
def
xy
xy
true
{ a, ab, b}
1
2
{a := 2}
1
H
true
"#,
    );
}

/// Run-time errors of these features: text that doesn't fit (L1011, also
/// in a field and a key), a view declared into a shorter array (L0620),
/// views of different lengths compared (L1011), a negative code (L1019),
/// and full collections (L1018).
#[test]
fn text_and_collection_errors_match_the_vm() {
    let line = "    variable line__text[16__count_i] := \"turn on\";\n";
    for (name, body, code, at) in [
        (
            "fit_view",
            format!(
                "    constant VIEW_LENGTH__COUNT_I := 5__count_i;\n{line}    \
                 variable t__tag := line__text[first .. first + (VIEW_LENGTH__COUNT_I - 1__count_i)];\n    write_output(t__tag);\n"
            ),
            "L1011",
            4,
        ),
        (
            "fit_field",
            format!(
                "    constant TURN_LENGTH__COUNT_I := 4__count_i;\n{line}    variable e__entry := entry {{\n        \
                 name__tag := line__text[first .. first + (TURN_LENGTH__COUNT_I - 1__count_i)],\n        \
                 rank__count_i_n := null,\n        marks__count_i := {{ all := 0 }},\n    }};\n    write_output(\"{{e__entry.name__tag}}\\n\");\n"
            ),
            "L1011",
            5,
        ),
        (
            "fit_key",
            format!(
                "    constant TURN_LENGTH__COUNT_I := 4__count_i;\n    variable m__tag_to_count_i_map[2__count_i] range ? := {{}};\n{line}    \
                 m__tag_to_count_i_map := m__tag_to_count_i_map.add(line__text[first .. first + (TURN_LENGTH__COUNT_I - 1__count_i)], 1__count_i);\n"
            ),
            "L1011",
            5,
        ),
        (
            "view_declared",
            format!(
                "    constant VIEW_LENGTH__COUNT_I := 5__count_i;\n{line}    \
                 variable w__text[2__count_i] := line__text[first .. first + (VIEW_LENGTH__COUNT_I - 1__count_i)];\n    write_output(\"{{w__text}}\\n\");\n"
            ),
            "L1011",
            4,
        ),
        (
            "view_compared",
            format!(
                "    constant SHORTER__COUNT_I := 2__count_i;\n    constant LONGER__COUNT_I := 3__count_i;\n{line}    \
                 variable row__character[4__count_i] := \"abcd\";\n    \
                 write_output(row__character[first .. first + (SHORTER__COUNT_I - 1__count_i)] == row__character[first .. first + (LONGER__COUNT_I - 1__count_i)]);\n"
            ),
            "L1011",
            6,
        ),
        (
            "from_code_negative",
            "    variable n__count_i range ? := -1__count_i;\n    write_output(character_from_code(n__count_i));\n"
                .to_string(),
            "L1019",
            3,
        ),
        (
            "set_full",
            "    variable s__tag_set[2__count_i] := {};\n    s__tag_set := s__tag_set.add(\"a\");\n    s__tag_set := s__tag_set.add(\"b\");\n    \
             s__tag_set := s__tag_set.add(\"a\");\n    s__tag_set := s__tag_set.add(\"c\");\n"
                .to_string(),
            "L1018",
            6,
        ),
        (
            "assigned_full",
            "    constant FULL__COUNT_I_QUEUE[3__count_i] := {\n        1__count_i,\n        2__count_i,\n        3__count_i,\n    };\n    \
             variable a__count_i_queue[3__count_i] range ? := FULL__COUNT_I_QUEUE;\n    \
             variable b__count_i_queue[2__count_i] range ? := {};\n    b__count_i_queue := a__count_i_queue;\n"
                .to_string(),
            "L1018",
            9,
        ),
    ] {
        let src = shared::main_with(&body);
        recipes_fail(name, &src, &extra(), code, at);
    }
}

/// Fixes found while writing AoC 2015 days 19-25: module initializers
/// that call functions, `leave ... if x is null;` proofs, a character
/// passed as text, `parse_integer` with `+`, and sets and maps taken from
/// the front between inserts.
#[test]
fn aoc_days_19_to_25_fixes_match_the_vm() {
    ok(
        "module_init_calls",
        shared::MODULE_INIT_CALLS,
        "main",
        &[],
        "6\n12\n26\n13\n",
    );
    ok(
        "leave_proves",
        shared::LEAVE_PROVES_PRESENT,
        "main",
        &[],
        "3\n12\n",
    );
    ok(
        "character_as_text",
        shared::CHARACTER_AS_TEXT,
        "main",
        &[],
        "103\n203\n103\n103\nq\n101\nz\n1\n42\n-7\ntrue\n",
    );
    let o = same("priority_queue", shared::PRIORITY_QUEUE, "main", &[]);
    assert_eq!(o.exit, 0, "{}", o.stderr);
    assert!(o.stdout.starts_with("3\n{1, 5, 9}\n"), "{}", o.stdout);
}

/// Fixes found while writing AoC 2016 days 1-5: `contains`, `find_last`,
/// whole rows read and assigned (with their run-time checks), a 2-D
/// character array listed as texts, and text methods on a call's result.
#[test]
fn aoc_2016_fixes_match_the_vm() {
    recipes_ok(
        "aoc_2016_fixes",
        shared::AOC_2016_FIXES,
        &shared::more(),
        shared::AOC_2016_FIXES_OUT,
    );
    for (k, (src, code, line)) in shared::row_errors().into_iter().enumerate() {
        fails(&format!("row_error{k}"), &src, &[], code, line);
    }
}

/// Outcomes (R38) natively: every member built and handled with `on`,
/// through functions, records, arrays, and `restart`, laid out as the
/// record and choice they are lowered to.
#[test]
fn outcomes_match_the_vm() {
    recipes_ok(
        "outcomes",
        crate::tests_outcomes::OUTCOMES_PROGRAM,
        &crate::tests_outcomes::outcome_types(),
        crate::tests_outcomes::OUTCOMES_OUTPUT,
    );
}

/// Procedures that give a result (R37) natively: a number with a unit and
/// a range, a record, an outcome with two payloads (one an array), an
/// array, and a nullable number, read whole, in method form, and
/// discarded, with their effects in the VM's order.
#[test]
fn procedure_results_match_the_vm() {
    recipes_ok(
        "procedure_results",
        crate::tests_procedures::PROCEDURE_RESULTS,
        &crate::tests_procedures::procedure_types(),
        crate::tests_procedures::PROCEDURE_RESULTS_OUTPUT,
    );
}

/// Arrays indexed by a choice (R102) natively, and a choice index out of
/// a member's range never arises: the size is the number of members.
#[test]
fn choice_indexed_arrays_match_the_vm() {
    recipes_ok(
        "choice_arrays",
        shared::CHOICE_ARRAYS,
        &shared::choice_array_types(),
        shared::CHOICE_ARRAYS_OUTPUT,
    );
}

/// Views written from end to end (LN-010) natively.
#[test]
fn view_ends_match_the_vm() {
    recipes_ok(
        "view_ends",
        crate::tests_views::ENDS,
        &[],
        crate::tests_views::ENDS_OUTPUT,
    );
}

/// A fill with keys (LN-482) natively: `all := value,` and the members
/// it doesn't cover.
#[test]
fn a_keyed_fill_matches_the_vm() {
    recipes_ok(
        "keyed_fill",
        shared::KEYED_FILL,
        &shared::choice_array_types(),
        shared::KEYED_FILL_OUTPUT,
    );
}

/// Every anchor of R99 natively (`first`, `last`, `x.used()`, and
/// `restarts()`, with and without a count), and a position before `first`.
#[test]
fn anchored_positions_match_the_vm() {
    recipes_ok(
        "anchors",
        &shared::anchors_program(),
        &[],
        shared::ANCHORS_OUTPUT,
    );
    let src = shared::main_with(
        "    variable xs__count_i[2__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    write_output(\"{xs__count_i[first - xs__count_i[first]]}\");
    write_output(\"\\n\");
",
    );
    fails("before_first", &src, &[], "L1001", 3);
}

/// `last` (R99) and `return ... if` guards (R91) natively: indices, rows,
/// views, parameters, fields, call results, and out-of-range positions.
#[test]
fn last_and_return_guards_match_the_vm() {
    recipes_ok(
        "last_and_guards",
        shared::LAST_AND_GUARDS,
        &shared::more(),
        shared::LAST_AND_GUARDS_OUTPUT,
    );
    // A position read from the array, so that it is known only when the
    // program runs (one known when compiling is L0726).
    for (k, index) in [
        "last + xs__count_i[first]",
        "last - (XS_LENGTH__COUNT_I * xs__count_i[first])",
    ]
    .into_iter()
    .enumerate()
    {
        let src = shared::main_with(&format!(
            "    constant XS_LENGTH__COUNT_I := 2__count_i;
    variable xs__count_i[2__count_i] range 0 .. 9__count_i := {{ all := 1__count_i }};
    write_output(\"{{xs__count_i[{index}]}}\");
"
        ));
        fails(&format!("last_bounds{k}"), &src, &[], "L1001", 4);
    }
    // The length is a variable: a constant one past the text is a check
    // error (L0726).
    let view = format!(
        "{}constant VIEW_LENGTH__COUNT_I := 3__count_i;\n",
        shared::main_with(
            "    variable length__count_i range 0 .. 9__count_i := VIEW_LENGTH__COUNT_I;
    variable line__text[4__count_i] := \"abcd\";
    write_output(line__text[last - 1__count_i .. last + ((length__count_i - 1__count_i) - 1__count_i)]);
",
        )
    );
    fails("last_view_bounds", &view, &[], "L1001", 4);
}

/// The fixes from AoC 2016 days 6-10 natively: views to the end of a long
/// text (read in place, with `find` and `starts_with` stopping at the
/// padding), the `\r` and `\t` escapes, and a context that acts as a
/// guard.
#[test]
fn views_escapes_and_guards_match_the_vm() {
    use crate::tests_days_6_10 as fixes;
    recipes_ok(
        "views_escapes_guards",
        fixes::VIEWS_ESCAPES_AND_GUARDS,
        &fixes::fixes_types(),
        fixes::VIEWS_ESCAPES_AND_GUARDS_OUTPUT,
    );
}

/// Sets in their own order (R103) natively: a set of records and sets of
/// single values, through every method, iteration, a parameter, and a
/// result.
#[test]
fn set_orders_match_the_vm() {
    use crate::tests_days_6_10 as fixes;
    recipes_ok(
        "set_orders",
        fixes::SET_ORDERS,
        &fixes::fixes_types(),
        fixes::SET_ORDERS_OUTPUT,
    );
}

#[test]
fn builds_are_deterministic() {
    let a = build(KITCHEN_SINK, "main").unwrap();
    assert_eq!(a, build(KITCHEN_SINK, "main").unwrap());
}

// ----- Advent of Code 2015, with the puzzles' worked examples, which live in
// the private Advent of Code project (`projects/advent-of-code/testdata`).

/// Run day `day` of 2015 as it is on disk, loaded with its project (its
/// folder's recipes, the shared `common::parsing` module), on the VM and natively, with `input`
/// as its input file; both must print `stdout` and exit with 0.
fn aoc_day(day: &str, entry: &str, example: &str, answer: &str) {
    let Some(year) = crate::test_projects::project_dir("advent-of-code/2015") else {
        return;
    };
    let (Some(input), Some(stdout)) = (
        crate::test_projects::aoc_example(example),
        crate::test_projects::aoc_answer(answer),
    ) else {
        return;
    };
    let path = year.join(format!("day{day}.lane"));
    let name = format!("day{day}_{entry}_disk");
    let file = format!("input_day{day}.txt");
    on_disk(
        &path,
        &name,
        &[(file.as_str(), input.as_bytes())],
        entry,
        &stdout,
    );
}

/// Run the program at `path` as it is on disk, loaded with its project
/// (its folders' recipes and the modules it imports), on the VM,
/// natively, and on Linux where WSL is present, in a folder holding
/// `files`; every engine must print `stdout` and exit with 0.
fn on_disk(path: &Path, name: &str, files: &[(&str, &[u8])], entry: &str, stdout: &str) {
    let shown = path.display();
    let source = std::fs::read_to_string(path).unwrap();
    let loaded = crate::project::load(path, &source).unwrap();
    let errors: Vec<String> = loaded
        .diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| loaded.sources.render(d))
        .collect();
    assert!(errors.is_empty(), "{shown}: {}", errors.concat());
    let dir = Dir::new(name, files);
    let mut out = Vec::new();
    let result = crate::run_checked(
        loaded.program.clone(),
        Vec::new(),
        entry,
        dir.0.clone(),
        &mut out,
    );
    let (stderr, exit) = match result {
        Ok(_) => (String::new(), 0),
        Err(diags) => (
            diags.iter().map(|d| loaded.sources.render(d)).collect(),
            i32::from(crate::diag::exit::of_failure(&diags)),
        ),
    };
    let vm = Outcome {
        stdout: String::from_utf8(out).unwrap(),
        stderr,
        exit,
    };
    let exe = super::codegen::build_files(&loaded.program, entry, loaded.sources.file_table())
        .unwrap_or_else(|d| {
            panic!(
                "{name}: build failed:
{}",
                loaded.sources.render(&d)
            )
        });
    let exe_path = dir.0.join(format!("{name}.exe"));
    std::fs::write(&exe_path, exe.exe).unwrap();
    let o = std::process::Command::new(&exe_path).output().unwrap();
    let native = Outcome {
        stdout: String::from_utf8(o.stdout).unwrap(),
        stderr: String::from_utf8(o.stderr).unwrap(),
        exit: o.status.code().unwrap_or(-1),
    };
    assert_eq!(native, vm, "{name}: native and VM disagree");
    let linux = super::codegen::build_files_for(
        &loaded.program,
        entry,
        loaded.sources.file_table(),
        Target::LinuxX64,
    )
    .unwrap_or_else(|d| panic!("{name}: Linux build failed:\n{}", loaded.sources.render(&d)));
    if let Some(linux) = run_linux(&format!("{name}_linux"), &linux.exe, &dir.0) {
        assert_eq!(linux, vm, "{name}: Linux and VM disagree");
    }
    assert_eq!(
        (vm.stdout.as_str(), vm.exit),
        (stdout, 0),
        "{name}:\n{}",
        vm.stderr
    );
}

/// An older version of a day, `testdata/<version>/day<day>.lane` of the
/// Advent of Code project, on the engines that compile it, with the worked
/// example `example` as its input; it must print `answer`.
fn aoc(day: &str, version: &str, entry: &str, example: &str, answer: &str) {
    let Some(src) = crate::test_projects::aoc_testdata(&format!("{version}/day{day}.lane")) else {
        return;
    };
    let (Some(input), Some(stdout)) = (
        crate::test_projects::aoc_example(example),
        crate::test_projects::aoc_answer(answer),
    ) else {
        return;
    };
    let file = format!("input_day{day}.txt");
    ok(
        &format!("day{day}_{entry}"),
        &src,
        entry,
        &[(file.as_str(), input.as_bytes())],
        &stdout,
    );
}

#[test]
fn aoc_days_1_to_5() {
    aoc_day("01", "solve", "day01", "day01");
    aoc_day("02", "solve", "day02", "day02");
    aoc_day("03", "solve", "day03", "day03");
    aoc_day("04", "check_md5", "day04", "day04");
    aoc_day("05", "solve", "day05", "day05");
}

#[test]
fn aoc_day_6() {
    aoc_day("06", "solve", "day06", "day06");
    // Its version from before records and views, as extra coverage.
    aoc("06", "flat", "solve", "day06", "day06");
}

/// A day that uses the records and choices in
/// `testdata/records/aoc2015.recipe`.
fn aoc_typed(day: &str, entry: &str, example: &str, answer: &str) {
    let Some(recipe) = crate::test_projects::aoc_testdata("records/aoc2015.recipe") else {
        return;
    };
    let Some(src) = crate::test_projects::aoc_testdata(&format!("records/day{day}.lane")) else {
        return;
    };
    let (Some(input), Some(stdout)) = (
        crate::test_projects::aoc_example(example),
        crate::test_projects::aoc_answer(answer),
    ) else {
        return;
    };
    let recipes = [Recipe {
        file: "aoc2015.recipe".into(),
        source: recipe,
    }];
    let file = format!("input_day{day}.txt");
    let name = format!("day{day}_{entry}_typed");
    let o = same_with(
        &name,
        &src,
        &recipes,
        entry,
        &[(file.as_str(), input.as_bytes())],
    );
    assert_eq!((o.stdout.as_str(), o.exit), (stdout.as_str(), 0), "{name}");
}

#[test]
fn aoc_days_7_to_10() {
    // Days 7 and 9 as they are (collections, views, named text types),
    // then their versions with records but no collections, and from
    // before records, as extra coverage.
    aoc_day("07", "example", "day07", "day07_wires");
    // The example has no wire a, so there is no answer (R91: no default).
    aoc_day("07", "solve", "day07", "day07_no_a");
    // With a wire a that depends on b: part 2 sets b to part 1's a.
    aoc_day("07", "solve", "day07_with_a", "day07_with_a");
    // A malformed line is reported through an outcome (R38), not skipped.
    aoc_day("07", "solve", "day07_malformed", "day07_malformed");
    aoc_typed("07", "example", "day07", "day07_wires");
    // This version reads a wire that no gate drives as 0.
    aoc_typed("07", "solve", "day07", "day07_unset_is_zero");
    aoc_typed("07", "solve", "day07_with_a", "day07_with_a");
    aoc("07", "flat", "example", "day07", "day07_wires");
    aoc("07", "flat", "solve", "day07", "day07_unset_is_zero");
    aoc_day("08", "solve", "day08", "day08");
    aoc_day("09", "solve", "day09", "day09");
    aoc_typed("09", "solve", "day09", "day09");
    aoc("09", "flat", "solve", "day09", "day09");
    aoc_day("10", "example", "day10", "day10");
}

// ----- The showcase programs of `projects/examples` (LN-472).

/// Run `<folder>/<program>.lane` of `projects/examples` from `entry` on
/// every engine; each must print what `<program>.expected` beside it
/// holds, and exit with 0 (every program checks its own answers against
/// published values and fails otherwise).
fn showcase(folder: &str, program: &str, entry: &str) {
    let Some(dir) = crate::test_projects::project_dir(&format!("examples/{folder}")) else {
        return;
    };
    let expected = std::fs::read_to_string(dir.join(format!("{program}.expected")))
        .unwrap()
        .replace("\r\n", "\n");
    on_disk(
        &dir.join(format!("{program}.lane")),
        &format!("showcase_{program}"),
        &[],
        entry,
        &expected,
    );
}

#[test]
fn showcase_programs_print_their_expected_output() {
    showcase(
        "ring-buffer-crc",
        "ring_buffer_crc",
        "ring_buffer_crc__ring_buffer_crc_status",
    );
    showcase(
        "state-machine",
        "state_machine",
        "state_machine__state_machine_status",
    );
    showcase(
        "project-euler",
        "project_euler",
        "project_euler__project_euler_status",
    );
    showcase(
        "rosetta-code",
        "rosetta_code",
        "rosetta_code__rosetta_code_status",
    );
    showcase(
        "benchmarks-game",
        "benchmarks_game",
        "benchmarks_game__benchmarks_game_status",
    );
    showcase(
        "pid-controller",
        "pid_controller",
        "pid_controller__pid_controller_status",
    );
    // The same controller in fixed point (LN-108).
    showcase(
        "pid-controller-fixed",
        "pid_controller_fixed",
        "pid_controller_fixed__pid_controller_fixed_status",
    );
    showcase(
        "can-decoding",
        "can_decoding",
        "can_decoding__can_decoding_status",
    );
    showcase(
        "kalman-filter",
        "kalman_filter",
        "kalman_filter__kalman_filter_status",
    );
    showcase(
        "number-formats",
        "number_formats",
        "number_formats__number_formats_status",
    );
}

/// Range checks (R22) natively: a compare and a branch to the shared
/// failure routine, with the VM's exact message, for a variable, an array
/// element, a field, a parameter, a result (also a nullable one, where
/// `null` passes), and a converted value.
#[test]
fn range_checks_match_the_vm() {
    use crate::tests_ranges::{failing_store, types, FAILURES};
    recipes_ok(
        "ranges_pass",
        &failing_store(2),
        &types(),
        "1\n2\n2\ntrue\n200\n",
    );
    for (k, (input, says)) in FAILURES.iter().enumerate() {
        let name = format!("ranges_fail{k}");
        let o = same_with(&name, &failing_store(*input), &types(), "main", &[]);
        assert_eq!(o.exit, 70, "{input}");
        assert!(o.stderr.contains(says), "{input}: {}", o.stderr);
        assert!(o.stderr.contains("[L1020]"), "{}", o.stderr);
    }
}

// ----- The process built-ins (provisional, design notes 13.10).

/// What a run printed, byte for byte (`cat` passes any byte through).
#[derive(Debug, PartialEq, Eq)]
struct Bytes {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    exit: i32,
}

impl Bytes {
    /// Shown shortly, for a failed comparison: the exit status, standard
    /// error, and the end of standard output.
    fn shown(&self) -> String {
        let tail = &self.stdout[self.stdout.len().saturating_sub(300)..];
        format!(
            "exit {}, stderr {:?}, {} bytes out, ending {:?}",
            self.exit,
            self.err(),
            self.stdout.len(),
            String::from_utf8_lossy(tail)
        )
    }

    fn err(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }

    /// The error code and line of a failed run.
    fn error_at(&self) -> (String, u32) {
        error_at(&Outcome {
            stdout: String::new(),
            stderr: self.err(),
            exit: self.exit,
        })
    }
}

/// Run `src` (entry `main`) with `args` and `stdin` in `dir`: on the VM,
/// natively, and (with WSL) as a Linux executable. All must agree; the
/// outcome is returned. Standard error is what the program wrote there,
/// then the error report.
fn process_same(name: &str, src: &str, args: &[&str], stdin: &[u8], dir: &Path) -> Bytes {
    process_same_with(name, src, &[], args, stdin, dir)
}

/// `process_same`, with these recipes. A main procedure that gives a status is
/// `main__main_status` (R122); one that gives nothing is `main`.
fn process_same_with(
    name: &str,
    src: &str,
    recipes: &[Recipe],
    args: &[&str],
    stdin: &[u8],
    dir: &Path,
) -> Bytes {
    let entry = if src.contains("procedure main__main_status(") {
        "main__main_status"
    } else {
        "main"
    };
    let vm = {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut process = crate::process::Process::new(
            args.iter().map(|a| a.as_bytes().to_vec()).collect(),
            Box::new(stdin),
            Box::new(&mut err),
        );
        process.directory = Some(dir.to_path_buf());
        let (program, diags) = front(src, recipes);
        let result =
            crate::run_process(program, diags, entry, dir.to_path_buf(), &mut out, process);
        let (report, exit) = match result {
            Ok((_, status)) => (String::new(), status as i32),
            Err(diags) => (
                diags.iter().map(|d| render_human(d, FILE, src)).collect(),
                i32::from(crate::diag::exit::of_failure(&diags)),
            ),
        };
        err.extend_from_slice(report.as_bytes());
        Bytes {
            stdout: out,
            stderr: err,
            exit,
        }
    };
    let run = |mut cmd: std::process::Command| {
        use std::io::Write;
        let mut child = cmd
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let o = child.wait_with_output().unwrap();
        Bytes {
            stdout: o.stdout,
            stderr: o.stderr,
            exit: o.status.code().unwrap_or(-1),
        }
    };
    let exe =
        build_with(src, recipes, entry).unwrap_or_else(|e| panic!("{name}: build failed:\n{e}"));
    let path = dir.join(format!("{name}.exe"));
    std::fs::write(&path, exe).unwrap();
    let native = run(std::process::Command::new(&path));
    assert!(
        native == vm,
        "{name}: native and VM disagree:\n{}\n{}",
        native.shown(),
        vm.shown()
    );
    let linux = build_for(src, recipes, entry, Target::LinuxX64)
        .unwrap_or_else(|e| panic!("{name}: Linux build failed:\n{e}"));
    let linux_name = format!("{name}_linux");
    std::fs::write(dir.join(&linux_name), linux).unwrap();
    if wsl() {
        let mut cmd = std::process::Command::new("wsl.exe");
        cmd.arg("--cd")
            .arg(dir)
            .args(["-e", &format!("./{linux_name}")]);
        let linux = run(cmd);
        assert!(
            linux == vm,
            "{name}: Linux and VM disagree:\n{}\n{}",
            linux.shown(),
            vm.shown()
        );
    }
    vm
}

/// The status `ECHO_ARGUMENTS` and the other status programs give (R122):
/// the members' order differs from their codes', and two share a code.
const STATUS_RECIPE: &str = "choice main_status {
    SUCCESS__MAIN_STATUS,
    DONE__MAIN_STATUS,
    EMPTY__MAIN_STATUS,
    DONE_EMPTY__MAIN_STATUS,
    HIGHEST__MAIN_STATUS,
    ALSO_DONE__MAIN_STATUS,
}

encoding main_status exit_code {
    SUCCESS__MAIN_STATUS := 0,
    EMPTY__MAIN_STATUS := 1,
    DONE_EMPTY__MAIN_STATUS := 2,
    DONE__MAIN_STATUS := 3,
    HIGHEST__MAIN_STATUS := 255,
    ALSO_DONE__MAIN_STATUS := 3,
}
";

fn status_recipe() -> Vec<Recipe> {
    vec![Recipe {
        file: "status.recipe".into(),
        source: STATUS_RECIPE.into(),
    }]
}

const ECHO_ARGUMENTS: &str =
    "// The main procedure gives the program's status (R37, R122); an argument is a
// view of its bytes.

// Writes a word and its length; an empty one gives EMPTY.
procedure echoed__main_status(word__byte[]) {
    write_output(word__byte);
    write_output(\"|\");
    write_output(\"{word__byte.capacity()}\");
    write_output(\"\\n\");
    return EMPTY__MAIN_STATUS if word__byte.capacity() == 0;
    return SUCCESS__MAIN_STATUS;
} end echoed__main_status;

procedure main__main_status(void) {
    variable k__count_i range ? := 0;
    variable empty__flag := false;
    write_output(argument_count());
    write_output(\"\\n\");
    start loop_args if k__count_i < argument_count() {
        variable word__main_status := echoed__main_status(argument(k__count_i));
        start context_empty if word__main_status == EMPTY__MAIN_STATUS {
            empty__flag := true;
            leave context_empty;
        } end context_empty;
        k__count_i := k__count_i + 1__count_i;
        restart loop_args;
    } end loop_args;
    write_error(\"done \");
    write_error(\"{k__count_i}\");
    write_error(\"\\n\");
    return SUCCESS__MAIN_STATUS if argument_count() == 0;
    return DONE_EMPTY__MAIN_STATUS if empty__flag;
    return DONE__MAIN_STATUS;
} end main__main_status;
";

const COPY_FILES: &str = "// A file number that was never opened, and a letter's byte.
constant UNOPENED_FILE__COUNT_I := 12_345__count_i;
constant LETTER_A__BYTE := 0x41;

procedure main(void) {
    copy(standard_input());
    open_and_copy(\"data.bin\");
    open_and_copy(\"missing.txt\");
    copy(UNOPENED_FILE__COUNT_I);
    write_output(LETTER_A__BYTE);
    write_output(\"b\");
    write_error(\"c\");
    write_output(\"end\\n\");
    return;
} end main;

procedure open_and_copy(path__text[]) {
    variable attempt__open_result := open_file(path__text);
    start context_open on attempt__open_result {
        OPENED__OPEN_RESULT {
            copy(attempt__open_result.file__count_i);
            close_file(attempt__open_result.file__count_i);
            leave context_open;
        }
        FAILED__OPEN_RESULT {
            start context_shown_14 on attempt__open_result.open_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_shown_14;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_shown_14;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_14;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_14;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_shown_14;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_shown_14;
                }
            } end context_shown_14;
            write_output(\"\\n\");
            leave context_open;
        }
    } end context_open;
    return;
} end open_and_copy;

procedure copy(file__count_i range 0 .. 9_223_372_036_854_775_807__count_i) {
    variable got__read_result := read_chunk(file__count_i);
    variable total__count_i range 0 .. 1_000_000__count_i := 0;
    start loop_read on got__read_result {
        DATA__READ_RESULT {
            write_output(got__read_result.data__byte[first .. first + (got__read_result.size__count_i - 1__count_i)]);
            total__count_i := total__count_i + got__read_result.size__count_i;
            got__read_result := read_chunk(file__count_i);
            restart loop_read;
        }
        ENDED__READ_RESULT {
            write_output(\"{total__count_i}\\n\");
            leave loop_read;
        }
        FAILED__READ_RESULT {
            start context_shown_17 on got__read_result.read_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_shown_17;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_shown_17;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_17;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_17;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_shown_17;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_shown_17;
                }
            } end context_shown_17;
            write_output(\"\\n\");
            leave loop_read;
        }
    } end loop_read;
    return;
} end copy;
";

#[test]
fn arguments_and_the_exit_status_match_the_vm() {
    let dir = Dir::new("arguments", &[]);
    let recipes = status_recipe();
    let o = process_same_with(
        "arguments",
        ECHO_ARGUMENTS,
        &recipes,
        &["one", "two words ", "", "caf\u{e9}"],
        b"",
        &dir.0,
    );
    let want = "4\none|3\ntwo words |10\n|0\ncaf\u{e9}|5\n";
    assert_eq!(o.stdout, want.as_bytes());
    assert_eq!((o.err().as_str(), o.exit), ("done 4\n", 2));
    let full = process_same_with(
        "full_arguments",
        ECHO_ARGUMENTS,
        &recipes,
        &["a"],
        b"",
        &dir.0,
    );
    assert_eq!(full.exit, 3);
    let none = process_same_with("no_arguments", ECHO_ARGUMENTS, &recipes, &[], b"", &dir.0);
    assert_eq!((none.stdout.as_slice(), none.exit), (&b"0\n"[..], 0));
}

/// The main procedure's status leaves the process as its encoding's exit code
/// (R122): every member, natively on Windows and Linux as on the VM,
/// through a member chosen when the program runs.
#[test]
fn every_status_leaves_as_its_exit_code() {
    let dir = Dir::new("statuses", &[]);
    let recipes = status_recipe();
    let src = "procedure main__main_status(void) {
    variable statuses__main_status[6__count_i] := {
        SUCCESS__MAIN_STATUS,
        DONE__MAIN_STATUS,
        EMPTY__MAIN_STATUS,
        DONE_EMPTY__MAIN_STATUS,
        HIGHEST__MAIN_STATUS,
        ALSO_DONE__MAIN_STATUS,
    };
    return statuses__main_status[first + argument_count()];
} end main__main_status;
";
    let want = [0, 3, 1, 2, 255, 3];
    for (k, code) in want.iter().enumerate() {
        let args = vec!["x"; k];
        let o = process_same_with(&format!("status_{k}"), src, &recipes, &args, b"", &dir.0);
        assert_eq!((o.err().as_str(), o.exit), ("", *code), "member {k}");
    }
    // A run-time error exits with 70 (`diag::exit::CHECK_FAILED`), whatever the status would be.
    let args = vec!["x"; 6];
    let o = process_same_with("status_stop", src, &recipes, &args, b"", &dir.0);
    assert_eq!((o.error_at().0.as_str(), o.exit), ("L1001", 70));
    // A main procedure that gives nothing exits with 0.
    let quiet =
        "procedure main(void) {\n    write_output(argument_count());\n    return;\n} end main;\n";
    let o = process_same_with("status_none", quiet, &recipes, &["x"], b"", &dir.0);
    assert_eq!((o.stdout.as_slice(), o.exit), (&b"1"[..], 0));
}

/// `q := {};` empties a queue, a set, and a map (R121), which keep their
/// capacities, on every engine and natively.
#[test]
fn emptying_collections_matches_the_vm() {
    let src = "constant THREE__COUNT_I := 3__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant ROUNDS__COUNT_I := 2__count_i;

procedure main(void) {
    variable q__count_i_queue[2__count_i] range 0 .. 9__count_i := {};
    variable s__count_i_set[2__count_i] range 0 .. 9__count_i := {};
    variable m__count_i_to_count_i_map[2__count_i] range 0 .. 9__count_i := {};
    variable round__count_i range 0 .. 2__count_i := 0;
    start loop_round if round__count_i < ROUNDS__COUNT_I {
        q__count_i_queue := q__count_i_queue.add(THREE__COUNT_I);
        q__count_i_queue := q__count_i_queue.add(SEVEN__COUNT_I);
        s__count_i_set := s__count_i_set.add(SEVEN__COUNT_I);
        s__count_i_set := s__count_i_set.add(THREE__COUNT_I);
        m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(SEVEN__COUNT_I, THREE__COUNT_I);
        m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(THREE__COUNT_I, SEVEN__COUNT_I);
        start loop_items for x__count_i in s__count_i_set {
            write_output(\"{x__count_i}\");
            restart loop_items;
        } end loop_items;
        start context_written_4 {
            constant SHOWN_4__COUNT_I := q__count_i_queue.used() + s__count_i_set.used() + m__count_i_to_count_i_map.used();
            write_output(\"{SHOWN_4__COUNT_I}\");
            leave context_written_4;
        } end context_written_4;
        q__count_i_queue := {};
        s__count_i_set := {};
        m__count_i_to_count_i_map := {};
        start context_written_5 {
            constant SHOWN_5__COUNT_I := q__count_i_queue.used() + s__count_i_set.used() + m__count_i_to_count_i_map.used();
            write_output(\"{SHOWN_5__COUNT_I}\");
            leave context_written_5;
        } end context_written_5;
        write_output(\"\\n\");
        round__count_i := round__count_i + 1__count_i;
        restart loop_round;
    } end loop_round;
    return;
} end main;
";
    ok("emptied", src, "main", &[], "3760\n3760\n");
}

#[test]
fn standard_input_and_files_match_the_vm() {
    // Bytes that are not ASCII pass through unchanged.
    let data: &[u8] = b"\x00\xff\xc3\xa9 data\n";
    let dir = Dir::new("files", &[("data.bin", data)]);
    let big = "x".repeat(70_000) + "\n";
    let o = process_same("files", COPY_FILES, &[], big.as_bytes(), &dir.0);
    let mut want = format!("{big}70001\n").into_bytes();
    want.extend_from_slice(data);
    want.extend_from_slice(b"10\nNOT_FOUND__FILE_ERROR\nOTHER__FILE_ERROR\nAbend\n");
    assert_eq!(o.stdout, want);
    assert_eq!((o.err().as_str(), o.exit), ("c", 0));
}

const WRITE_FILES: &str = "// A file number that was never opened, a letter's code, and the bytes
// that separate the parts of a folder's path.
constant UNOPENED_FILE__COUNT_I := 12_345__count_i;
constant LETTER_A__COUNT_I := 65__count_i;
constant SLASH__BYTE := 0x2f;
constant BACKSLASH__BYTE := 0x5c;

procedure main(void) {
    variable made__open_result := create_file(\"made.txt\");
    start context_made on made__open_result {
        OPENED__OPEN_RESULT {
            put(made__open_result.file__count_i, \"first\\n\");
            close_file(made__open_result.file__count_i);
            leave context_made;
        }
        FAILED__OPEN_RESULT {
            start context_error_1 on made__open_result.open_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_error_1;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_error_1;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_1;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_1;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_error_1;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_error_1;
                }
            } end context_error_1;
            leave context_made;
        }
    } end context_made;
    extend(\"made.txt\");
    extend(\"made.txt\");
    extend(\"missing/x.txt\");
    put(UNOPENED_FILE__COUNT_I, \"x\");
    show(\"made.txt\");
    folder();
    return;
} end main;

procedure extend(path__text[]) {
    variable more__open_result := append_file(path__text);
    start context_more on more__open_result {
        OPENED__OPEN_RESULT {
            put(more__open_result.file__count_i, \"more \");
            put_byte(more__open_result.file__count_i, to_byte(LETTER_A__COUNT_I));
            close_file(more__open_result.file__count_i);
            leave context_more;
        }
        FAILED__OPEN_RESULT {
            start context_shown_31 on more__open_result.open_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_shown_31;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_shown_31;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_31;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_31;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_shown_31;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_shown_31;
                }
            } end context_shown_31;
            write_output(\"\\n\");
            leave context_more;
        }
    } end context_more;
    return;
} end extend;

procedure put(file__count_i range 0 .. 9_223_372_036_854_775_807__count_i, bytes__text[]) {
    variable done__write_result := write_file(file__count_i, bytes__text);
    start context_done on done__write_result {
        WRITTEN__WRITE_RESULT {
            write_output(\"written\\n\");
            leave context_done;
        }
        FAILED__WRITE_RESULT {
            start context_shown_36 on done__write_result.write_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_shown_36;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_shown_36;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_36;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_36;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_shown_36;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_shown_36;
                }
            } end context_shown_36;
            write_output(\"\\n\");
            leave context_done;
        }
    } end context_done;
    return;
} end put;

procedure put_byte(file__count_i range 0 .. 9_223_372_036_854_775_807__count_i, byte__byte) {
    variable done__write_result := write_file(file__count_i, byte__byte);
    start context_done on done__write_result {
        WRITTEN__WRITE_RESULT {
            leave context_done;
        }
        FAILED__WRITE_RESULT {
            start context_shown_36 on done__write_result.write_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_shown_36;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_shown_36;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_36;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_shown_36;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_shown_36;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_shown_36;
                }
            } end context_shown_36;
            write_output(\"\\n\");
            leave context_done;
        }
    } end context_done;
    return;
} end put_byte;

procedure show(path__text[]) {
    variable back__open_result := open_file(path__text);
    start context_back on back__open_result {
        OPENED__OPEN_RESULT {
            variable got__read_result := read_chunk(back__open_result.file__count_i);
            start context_got on got__read_result {
                DATA__READ_RESULT {
                    write_output(got__read_result.data__byte[first .. first + (got__read_result.size__count_i - 1__count_i)]);
                    write_output(\"|\\n\");
                    leave context_got;
                }
                ENDED__READ_RESULT, FAILED__READ_RESULT {
                    write_output(\"unread\\n\");
                    leave context_got;
                }
            } end context_got;
            close_file(back__open_result.file__count_i);
            leave context_back;
        }
        FAILED__OPEN_RESULT {
            start context_error_2 on back__open_result.open_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_error_2;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_error_2;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_2;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_2;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_error_2;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_error_2;
                }
            } end context_error_2;
            leave context_back;
        }
    } end context_back;
    return;
} end show;

// The current folder's last part: the same on every engine and system.
procedure folder(void) {
    variable here__folder_result := current_folder();
    start context_here on here__folder_result {
        FOUND__FOLDER_RESULT {
            variable start__count_i range 0 .. 4_096__count_i := 0;
            start loop_scan for byte__byte in here__folder_result.folder__byte[first .. first + (here__folder_result.folder_size__count_i - 1__count_i)] {
                start context_separator if (byte__byte == SLASH__BYTE) or (byte__byte == BACKSLASH__BYTE) {
                    start__count_i := loop_scan.restarts() + 1__count_i;
                    leave context_separator;
                } end context_separator;
                restart loop_scan;
            } end loop_scan;
            write_output(here__folder_result.folder__byte[first + start__count_i .. first + (here__folder_result.folder_size__count_i - 1__count_i)]);
            write_output(\"\\n\");
            leave context_here;
        }
        FAILED__FOLDER_RESULT {
            start context_error_3 on here__folder_result.folder_error__file_error {
                NOT_FOUND__FILE_ERROR {
                    write_output(\"NOT_FOUND__FILE_ERROR\");
                    leave context_error_3;
                }
                PERMISSION_DENIED__FILE_ERROR {
                    write_output(\"PERMISSION_DENIED__FILE_ERROR\");
                    leave context_error_3;
                }
                IS_A_DIRECTORY__FILE_ERROR {
                    write_output(\"IS_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_3;
                }
                NOT_A_DIRECTORY__FILE_ERROR {
                    write_output(\"NOT_A_DIRECTORY__FILE_ERROR\");
                    leave context_error_3;
                }
                OTHER__FILE_ERROR {
                    write_output(\"OTHER__FILE_ERROR\");
                    leave context_error_3;
                }
                NO_SPACE__FILE_ERROR {
                    write_output(\"NO_SPACE__FILE_ERROR\");
                    leave context_error_3;
                }
            } end context_error_3;
            leave context_here;
        }
    } end context_here;
    return;
} end folder;
";

#[test]
fn writing_files_and_the_current_folder_match_the_vm() {
    let dir = Dir::new("write_files", &[]);
    let o = process_same("write_files", WRITE_FILES, &[], b"", &dir.0);
    let want = "written\nwritten\nwritten\nNOT_FOUND__FILE_ERROR\n\
                OTHER__FILE_ERROR\nfirst\nmore Amore A|\n";
    let name = format!("lane-diff-{}-write_files\n", std::process::id());
    assert_eq!(String::from_utf8_lossy(&o.stdout), want.to_string() + &name);
    assert_eq!((o.err().as_str(), o.exit), ("", 0));
}

#[test]
fn process_errors_match_the_vm() {
    let dir = Dir::new("process_errors", &[]);
    let missing = "procedure main(void) {
    constant MISSING_ARGUMENT__COUNT_I := 2__count_i;
    write_output(\"{argument(MISSING_ARGUMENT__COUNT_I).capacity()}\");
    return;
} end main;
";
    let o = process_same("missing_argument", missing, &["a"], b"", &dir.0);
    assert_eq!((o.error_at(), o.exit), (("L1001".to_string(), 3), 70));
    assert!(o
        .err()
        .contains("argument 2 doesn't exist: the program has 1 argument(s)"));
    // A procedure's result keeps its declared range, as every result does.
    let status = "procedure scaled__count_i(void) range 0 .. 3__count_i {
    constant HIGHEST__COUNT_I := 3__count_i;
    variable s__count_i range ? := HIGHEST__COUNT_I * (argument_count() + 1__count_i);
    return s__count_i;
} end scaled__count_i;

procedure main__main_status(void) {
    constant HIGHEST__COUNT_I := 3__count_i;
    variable s__count_i range 0 .. 3__count_i := scaled__count_i();
    return DONE__MAIN_STATUS if s__count_i == HIGHEST__COUNT_I;
    return SUCCESS__MAIN_STATUS;
} end main__main_status;
";
    let recipes = status_recipe();
    let o = process_same_with("bad_status", status, &recipes, &["a"], b"", &dir.0);
    assert_eq!((o.error_at().0.as_str(), o.exit), ("L1020", 70));
    let ok = process_same_with("good_status", status, &recipes, &[], b"", &dir.0);
    assert_eq!((ok.err().as_str(), ok.exit), ("", 3));
    // A byte from a number beyond 255 stops, as `to_bits8` does.
    let byte = "procedure main(void) {
    constant LETTER__COUNT_I := 200__count_i;
    write_output(\"{to_count(to_byte(LETTER__COUNT_I + argument_count()))}\");
    write_output(\"\\n\");
    return;
} end main;
";
    let o = process_same("byte_range", byte, &[], b"", &dir.0);
    assert_eq!((o.stdout.as_slice(), o.exit), (&b"200\n"[..], 0));
    let args = ["a"; 56];
    let o = process_same("byte_too_big", byte, &args, b"", &dir.0);
    assert_eq!((o.error_at(), o.exit), (("L1017".to_string(), 3), 70));
}

/// R25's five rounding methods on conversions and R104's on division: the
/// same results as the VM, at ties and on both sides of zero, with values
/// passed as parameters so nothing is folded; digit separators (R105) are
/// only in the source.
#[test]
fn five_roundings_match_the_vm() {
    let (src, out) = crate::tests_numbers::division_program();
    ok("divisions", &src, "main", &[], &out);
    let (src, out) = crate::tests_numbers::conversion_program();
    recipes_ok(
        "conversions_five",
        &src,
        &crate::units::tests::conversions(),
        &out,
    );
    ok(
        "separators",
        concat!(
            "procedure main(void) {\n    constant ALL_ONES__BITS32 := 0xFFFF_FFFF;\n    constant LARGEST_WORD__COUNT_I := 4_294_967_295__count_i;\n    \
             variable w__bits32 := ALL_ONES__BITS32;\n    write_output(\"{LARGEST_WORD__COUNT_I}\\n\");\n    write_hex(to_bits64(to_count(w__bits32)), DIGITS32__COUNT_I);\n    return;\n} end main;\n",
            shared::hex_helper!()
        ),
        "main",
        &[],
        "4294967295\n0xffffffff\n",
    );
}

/// Advent of Code 2016's findings 38 and 47, and the empty-array message:
/// a number past 64 bits parses to null (not a stop), a view of an array of
/// nullable values is read as the array is, and an index into an empty
/// array says it is empty, natively as on the VM.
#[test]
fn findings_2016_fixes_match_the_vm() {
    use crate::tests_findings_2016 as f;
    ok(
        "parse_past_64_bits",
        f::PARSE_PAST_64_BITS,
        "main",
        &[],
        f::PARSE_PAST_64_BITS_OUT,
    );
    ok(
        "nullable_views",
        f::NULLABLE_VIEWS,
        "main",
        &[],
        f::NULLABLE_VIEWS_OUT,
    );
    let o = fails("empty_index", f::EMPTY_INDEX, &[], "L1001", 4);
    assert!(
        o.stderr.contains("first is outside an empty array"),
        "{}",
        o.stderr
    );
}

/// R101's `reading`, R108's named numbers, and R109's constant sizes run
/// natively as they do on the VM (`tests_literals.rs`).
#[test]
fn readings_named_numbers_and_constant_sizes_match_the_vm() {
    use crate::tests_literals as lit;
    let readings = vec![Recipe {
        file: "readings.recipe".into(),
        source: lit::READINGS.into(),
    }];
    let o = same_with(
        "reading_keyword",
        lit::READING_PROGRAM,
        &readings,
        "main",
        &[],
    );
    assert_eq!((o.stdout.as_str(), o.exit), ("212\n0\n", 0));
    ok(
        "named_numbers",
        lit::NAMED_NUMBERS,
        "main",
        &[],
        "26\n10\n18\n-1\n25\na\nbc\n",
    );
    ok(
        "sized_constants",
        lit::SIZED_CONSTANTS,
        "main",
        &[],
        "i\n8\no\nell\n3\n",
    );
}

/// Variables declared with no value (R112), whole arrays refilled in a
/// declaration's forms (R113), and the control escapes (LN-211) natively.
#[test]
fn no_value_refill_and_escapes_match_the_vm() {
    use crate::tests_assignment as a;
    recipes_ok(
        "no_value_refill",
        a::NO_VALUE_AND_REFILL,
        &a::assignment_types(),
        a::NO_VALUE_AND_REFILL_OUTPUT,
    );
    // A refilled row checks its index first, as the VM does.
    let row = "constant SIZE__COUNT_I := 2__count_i;
procedure main(void) {
    variable grid__count_i[x: SIZE__COUNT_I][y: SIZE__COUNT_I] range 0 .. 9__count_i;
    variable at__count_i range 0 .. 9__count_i := SIZE__COUNT_I;
    grid__count_i := { all := 0 };
    grid__count_i[x: first + at__count_i] := { all := 1__count_i };
    return;
} end main;
";
    fails("refill_row_bounds", row, &[], "L1001", 6);
}

/// The bytes of code a program compiles to.
fn code_bytes(src: &str) -> usize {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:#?}"
    );
    let files = vec![(FILE.to_string(), src.to_string())];
    super::codegen::build_files_for(&program, "main", files, Target::WindowsX64)
        .unwrap()
        .code_bytes
}

/// R112 natively: a variable declared with no value has its storage and
/// no store where it is declared (R100: no value nobody reads), whatever
/// its kind.
#[test]
fn a_variable_with_no_value_is_not_written_where_declared() {
    let with = |decl: &str| {
        format!(
            "constant SIZE__COUNT_I := 100__count_i;\nprocedure main(void) {{\n    {decl}\n    x__count_i := {{ all := 1__count_i }};\n    write_output(\"{{x__count_i[last]}}\");\n    write_output(\"\\n\");\n    return;\n}} end main;\n"
        )
    };
    let none = code_bytes(&with(
        "variable x__count_i[SIZE__COUNT_I] range 0 .. 9__count_i;",
    ));
    let zero = code_bytes(&with(
        "variable x__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := 0 };",
    ));
    assert!(
        none < zero,
        "{none} bytes with no value, {zero} with a zero fill"
    );
    let scalar = |decl: &str| {
        code_bytes(&format!(
            "procedure main(void) {{\n    {decl}\n    y__count_i := 1__count_i;\n    write_output(\"{{y__count_i}}\\n\");\n    return;\n}} end main;\n"
        ))
    };
    assert!(
        scalar("variable y__count_i range 0 .. 9__count_i;")
            < scalar("variable y__count_i range 0 .. 9__count_i := 0;")
    );
}

/// LN-906: a square root's check (L1110) is left out where the operand's
/// form shows it never below zero (a square, a constant at least zero),
/// and kept, so a proven build refuses it, where it may be.
#[test]
fn a_square_root_of_a_square_needs_no_check() {
    use super::certify;
    let recipes = vec![Recipe {
        file: "units.recipe".into(),
        source: crate::tests_floats::ROOT_UNITS.into(),
    }];
    let roots = |body: &str| -> Vec<u32> {
        let src = format!(
            "constant D__METRES_F := 2.0__metres_f;\nconstant A__SQUARE_METRES_F := 2.0__square_metres_f;\nprocedure main(void) {{\n{body}    write_output(\"{{x__metres_f:exact}}\\n\");\n    return;\n}} end main;\n"
        );
        let (program, diags) = front(&src, &recipes);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != crate::diag::Severity::Error),
            "{diags:#?}"
        );
        let files = vec![(FILE.to_string(), src.clone())];
        let built =
            super::codegen::build_files_for(&program, "main", files, Target::WindowsX64).unwrap();
        let (list, _) = certify::unproven(&built.listing.trace, &certify::stopping_calls(&program));
        list.iter()
            .filter(|u| u.code == "L1110")
            .map(|u| u.span.line)
            .collect()
    };
    assert_eq!(
        roots("    variable x__metres_f := square_root((D__METRES_F * D__METRES_F) + A__SQUARE_METRES_F);\n"),
        Vec::<u32>::new()
    );
    assert_eq!(
        roots("    variable x__metres_f := square_root(A__SQUARE_METRES_F);\n    x__metres_f := square_root(x__metres_f * D__METRES_F);\n"),
        vec![5]
    );
}

/// R115: the checks a proven build can't accept are the listing's kept
/// ones, with their kinds; a program with none builds the same executable
/// as a development build.
#[test]
fn a_proven_build_lists_every_unproven_check() {
    use super::certify;
    let src = "constant SIZE__COUNT_I := 4__count_i;
function at__count_i(xs__count_i[] range 0 .. 9__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    return xs__count_i[first + k__count_i];
} end at__count_i;
procedure main(void) {
    constant XS__COUNT_I[SIZE__COUNT_I] := { all := 1__count_i };
    variable total__count_i range 0 .. 5__count_i;
    total__count_i := at__count_i(XS__COUNT_I, SIZE__COUNT_I) * BIG__COUNT_I;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
constant BIG__COUNT_I := 4_611_686_018_427_387_904__count_i;
";
    let (program, diags) = crate::front_end(src);
    assert!(diags
        .iter()
        .all(|d| d.severity != crate::diag::Severity::Error));
    let files = vec![(FILE.to_string(), src.to_string())];
    let built =
        super::codegen::build_files_for(&program, "main", files, Target::WindowsX64).unwrap();
    let (list, refused) =
        certify::unproven(&built.listing.trace, &certify::stopping_calls(&program));
    assert!(refused.is_empty());
    let kinds: Vec<(&str, u32)> = list.iter().map(|u| (u.kind(), u.span.line)).collect();
    // `k` may be 9, past the 4 elements every call passes.
    assert!(kinds.contains(&("bounds", 3)), "{kinds:?}");
    // `first + k` is 0 to 9: proved (R86); `9 * 2^62` doesn't fit.
    assert!(!kinds.contains(&("overflow", 3)), "{kinds:?}");
    assert!(kinds.contains(&("overflow", 8)), "{kinds:?}");
    assert!(kinds.contains(&("range", 8)), "{kinds:?}");
    let ds = certify::diagnostics(&list, &program.ranges);
    assert!(ds.iter().all(|d| d.code == "L0853"));
    let range = ds
        .iter()
        .find(|d| d.message.starts_with("unproven range check (L1020)"))
        .expect("the range check");
    assert!(
        range.message.contains("`total__count_i` holds 0 to 5"),
        "{}",
        range.message
    );
    assert!(certify::summary(&list, &refused).contains("run-time check(s) remain unproven"));
    // No check at all: proven, and the same bytes.
    let clean =
        "procedure main(void) {\n    write_output(\"proven\\n\");\n    return;\n} end main;\n";
    let (program, _) = crate::front_end(clean);
    let files = vec![(FILE.to_string(), clean.to_string())];
    let built =
        super::codegen::build_files_for(&program, "main", files, Target::WindowsX64).unwrap();
    assert!(certify::unproven(&built.listing.trace, &[]).0.is_empty());
    assert_eq!(built.exe, build(clean, "main").unwrap());
}

/// LN-223: a failure from outside the program handled through an outcome
/// (`open_file`, `read_chunk`) is not an unproven check; a built-in that
/// stops the program on one (`read_file`) is not allowed in a proven
/// build (L0872), once per call however many ways it can stop, and the
/// error names what to use instead.
#[test]
fn a_proven_build_refuses_built_ins_that_stop_on_outside_failures() {
    let src = "procedure main(void) {
    variable text__text[64__count_i] := read_file(\"data.txt\");
    write_output(text__text);
    open_and_count(\"data.txt\");
    return;
} end main;

procedure open_and_count(path__text[]) {
    variable attempt__open_result := open_file(path__text);
    start context_open on attempt__open_result {
        OPENED__OPEN_RESULT {
            count(attempt__open_result.file__count_i);
            close_file(attempt__open_result.file__count_i);
            leave context_open;
        }
        FAILED__OPEN_RESULT {
            write_output(\"cannot open\\n\");
            leave context_open;
        }
    } end context_open;
    return;
} end open_and_count;

procedure count(file__count_i range 0 .. 9_223_372_036_854_775_807__count_i) {
    variable got__read_result := read_chunk(file__count_i);
    start context_read on got__read_result {
        DATA__READ_RESULT {
            write_output(\"{got__read_result.size__count_i}\");
            leave context_read;
        }
        ENDED__READ_RESULT {
            leave context_read;
        }
        FAILED__READ_RESULT {
            write_output(\"cannot read\\n\");
            leave context_read;
        }
    } end context_read;
    return;
} end count;
";
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let files = vec![(FILE.to_string(), src.to_string())];
    let built =
        super::codegen::build_files_for(&program, "main", files, Target::WindowsX64).unwrap();
    // Without the outcome analysis, `read_file` keeps several stops.
    let (all, _) = super::certify::unproven(&built.listing.trace, &[]);
    assert!(
        all.iter().filter(|u| u.code == "L1008").count() > 1,
        "{all:?}"
    );
    let (diags, summary) = super::certify_output(&built, &program, "main").expect("refused");
    let refused: Vec<_> = diags.iter().filter(|d| d.code == "L0872").collect();
    assert_eq!(refused.len(), 1, "{diags:#?}");
    assert_eq!(refused[0].span.line, 2);
    assert!(refused[0]
        .message
        .starts_with("`read_file` stops the program (L1008)"));
    let help = refused[0].help.as_deref().unwrap_or("");
    assert!(help.contains("`open_file` and `read_chunk`"), "{help}");
    // The file read through outcomes adds nothing.
    assert!(
        !diags
            .iter()
            .any(|d| d.message.contains("(L1008)") && d.code == "L0853"),
        "{diags:#?}"
    );
    assert!(
        summary.contains("1 call(s) of built-ins that stop on an outside failure (`read_file` 1)"),
        "{summary}"
    );
}

// ----- range proofs: soundness (R86, R100) -----------------------------------

/// The kinds and lines of the checks a proven build of `src` keeps.
fn kept_checks(src: &str) -> Vec<(&'static str, u32)> {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let files = vec![(FILE.to_string(), src.to_string())];
    let built =
        super::codegen::build_files_for(&program, "main", files, Target::WindowsX64).unwrap();
    super::certify::unproven(&built.listing.trace, &[])
        .0
        .iter()
        .map(|u| (u.kind(), u.span.line))
        .collect()
}

/// Checks the ranges come close to proving but can't: each must stay in
/// the code, and fire when the program runs, with the same error and
/// output on the VM and natively (Windows and, with WSL, Linux). A proof
/// that left one out would be unsound.
#[test]
fn checks_the_ranges_cant_prove_stay_and_fire() {
    let cases: &[(&str, &str, &str, u32)] = &[
        // An array parameter sized from its callers: 3 or 10 elements, so
        // an index of 5 isn't proved, and fails for the 3.
        (
            "callers_sizes",
            "constant SMALL__COUNT_I := 3__count_i;
constant LARGE__COUNT_I := 10__count_i;
constant POSITION__COUNT_I := 5__count_i;
function at__count_i(xs__count_i[] range 0 .. 9__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {
    return xs__count_i[first + k__count_i];
} end at__count_i;
procedure main(void) {
    constant LARGE_ONES__COUNT_I[LARGE__COUNT_I] := { all := 1__count_i };
    constant SMALL_TWOS__COUNT_I[SMALL__COUNT_I] := { all := 2__count_i };
    write_output(\"{at__count_i(LARGE_ONES__COUNT_I, POSITION__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(\"{at__count_i(SMALL_TWOS__COUNT_I, POSITION__COUNT_I)}\");
    write_output(\"\\n\");
    return;
} end main;
",
            "bounds",
            5,
        ),
        // `i <= xs.capacity()` is one too many: the index reaches the length.
        (
            "off_by_one",
            "constant SIZE__COUNT_I := 3__count_i;
procedure walk(xs__count_i[] range 0 .. 9__count_i) {
    variable i__count_i range 0 .. 100__count_i := 0;
    start loop_walk if i__count_i <= xs__count_i.capacity() {
        write_output(\"{xs__count_i[first + i__count_i]}\");
        write_output(\"\\n\");
        i__count_i := i__count_i + 1__count_i;
        restart loop_walk;
    } end loop_walk;
    return;
} end walk;
procedure main(void) {
    constant XS__COUNT_I[SIZE__COUNT_I] := { all := 7__count_i };
    walk(XS__COUNT_I);
    return;
} end main;
",
            "bounds",
            5,
        ),
        // A divisor whose range includes zero.
        (
            "divisor_zero",
            "constant TEN__COUNT_I := 10__count_i;
procedure main(void) {
    variable d__count_i range -1__count_i .. 1__count_i := 1__count_i;
    start loop_down if d__count_i >= 0 {
        constant SHOWN_6__COUNT_I := TEN__COUNT_I rem d__count_i;
        write_output(\"{SHOWN_6__COUNT_I}\\n\");
        d__count_i := d__count_i - 1__count_i;
        restart loop_down;
    } end loop_down;
    return;
} end main;
",
            "division",
            5,
        ),
        // A store in an inner arm that doesn't leave the outer context
        // ends what its condition said (`i < SIZE`).
        (
            "fact_killed",
            "constant SIZE__COUNT_I := 4__count_i;
constant FAR__COUNT_I := 10__count_i;
procedure main(void) {
    variable xs__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := 1__count_i };
    variable i__count_i range 0 .. 20__count_i := 0;
    start context_a if i__count_i < SIZE__COUNT_I {
        start context_b if i__count_i == 0 {
            i__count_i := FAR__COUNT_I;
            leave context_b;
        } end context_b;
        write_output(\"{xs__count_i[first + i__count_i]}\");
        write_output(\"\\n\");
        leave context_a;
    } end context_a;
    return;
} end main;
",
            "bounds",
            11,
        ),
        // `x + 4 <= xs.capacity()` proves `xs[first + x + 3]`, not `+ 4`.
        (
            "shifted_bound",
            "constant SIZE__COUNT_I := 6__count_i;
constant SPAN__COUNT_I := 4__count_i;
constant START__COUNT_I := 2__count_i;
function peek__count_i(xs__count_i[] range 0 .. 9__count_i, x__count_i range 0 .. 100__count_i) range 0 .. 9__count_i {
    start context_fits if (x__count_i + SPAN__COUNT_I) <= xs__count_i.capacity() {
        return xs__count_i[first + x__count_i + SPAN__COUNT_I];
    } end context_fits;
    return 0;
} end peek__count_i;
procedure main(void) {
    constant XS__COUNT_I[SIZE__COUNT_I] := { all := 3__count_i };
    write_output(\"{peek__count_i(XS__COUNT_I, START__COUNT_I)}\");
    write_output(\"\\n\");
    return;
} end main;
",
            "bounds",
            6,
        ),
    ];
    for &(name, src, kind, line) in cases {
        let kept = kept_checks(src);
        assert!(kept.contains(&(kind, line)), "{name}: {kept:?}");
        let code = match kind {
            "bounds" => "L1001",
            _ => "L1002",
        };
        fails(name, src, &[], code, line);
    }
}

/// The proofs the same programs do get: `x + 4 <= xs.capacity()` proves the
/// index `x + 3`, and the overflow of `x + 3` and `first + i` are proved
/// from the ranges; `lane ranges` lists each with why.
#[test]
fn proved_checks_are_left_out_and_listed() {
    let src = "constant SIZE__COUNT_I := 6__count_i;
constant SPAN__COUNT_I := 4__count_i;
constant START__COUNT_I := 2__count_i;
function peek__count_i(xs__count_i[] range 0 .. 9__count_i, x__count_i range 0 .. 100__count_i) range 0 .. 9__count_i {
    start context_fits if (x__count_i + SPAN__COUNT_I) <= xs__count_i.capacity() {
        return xs__count_i[first + x__count_i + (SPAN__COUNT_I - 1__count_i)];
    } end context_fits;
    return 0;
} end peek__count_i;
procedure main(void) {
    constant XS__COUNT_I[SIZE__COUNT_I] := { all := 3__count_i };
    constant FOUR__COUNT_I[FEW__COUNT_I] := { all := 5__count_i };
    start loop_each if loop_each.restarts() < XS__COUNT_I.capacity() {
        write_output(\"{XS__COUNT_I[first + loop_each.restarts()]}\");
        write_output(\"\\n\");
        restart loop_each;
    } end loop_each;
    write_output(\"{peek__count_i(XS__COUNT_I, START__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(\"{peek__count_i(FOUR__COUNT_I, START__COUNT_I)}\");
    write_output(\"\\n\");
    return;
} end main;
constant FEW__COUNT_I := 4__count_i;
";
    let kept = kept_checks(src);
    assert!(
        !kept.iter().any(|(k, _)| *k == "bounds" || *k == "overflow"),
        "{kept:?}"
    );
    let (program, _) = crate::front_end(src);
    let listing = crate::ranges::listing(&program.ranges, &|_| FILE.to_string());
    assert!(
        listing.contains("below the length of `xs__count_i`"),
        "{listing}"
    );
    assert!(listing.contains("inside 64 bits"), "{listing}");
    ok(
        "proved_checks",
        src,
        "main",
        &[],
        "3\n3\n3\n3\n3\n3\n3\n0\n",
    );
}

/// `argument(k)` with `k <= argument_count()` may name a missing
/// argument: the check stays and fires alike on every engine; with `<` it
/// is proved.
#[test]
fn argument_positions_need_a_bound() {
    let loose = "procedure main(void) {
    variable k__count_i range 0 .. 10__count_i := 0;
    start loop_args if k__count_i <= argument_count() {
        write_output(\"{argument(k__count_i).capacity()}\");
        write_output(\"\\n\");
        k__count_i := k__count_i + 1__count_i;
        restart loop_args;
    } end loop_args;
    return;
} end main;
";
    assert!(kept_checks(loose).contains(&("bounds", 4)));
    let dir = Dir::new("argument_loose", &[]);
    let o = process_same("argument_loose", loose, &["ab"], b"", &dir.0);
    assert_eq!(o.error_at(), ("L1001".to_string(), 4), "{}", o.shown());
    let tight = loose.replace("<= argument_count()", "< argument_count()");
    assert!(!kept_checks(&tight).contains(&("bounds", 4)));
}

/// `--audit-checks`: a check the ranges left out is evaluated anyway on
/// the VM, and one that would fail is a soundness failure (L1090). A
/// wrong proof is planted here to show it is caught; on real programs
/// there is none (the whole suite runs clean with `LANE_AUDIT_CHECKS`).
#[test]
fn the_audit_catches_a_wrong_proof() {
    let src = "constant SIZE__COUNT_I := 3__count_i;
constant LARGEST__COUNT_I := 9_223_372_036_854_775_807__count_i;
procedure main(void) {
    constant XS__COUNT_I[SIZE__COUNT_I] := { all := 1__count_i };
    variable k__count_i range 0 .. 5__count_i := SIZE__COUNT_I;
    variable big__count_i range ? := LARGEST__COUNT_I;
    constant MORE__COUNT_I := big__count_i + 1__count_i;
    constant ITEM__COUNT_I := XS__COUNT_I[first + k__count_i];
    write_output(\"{MORE__COUNT_I} {ITEM__COUNT_I}\");
    return;
} end main;
";
    let run_on = |src: &str, plant: &dyn Fn(&mut crate::ranges::Report)| {
        crate::ranges::set_audit_here(true);
        let (mut program, diags) = crate::front_end(src);
        plant(&mut program.ranges);
        let mut out = Vec::new();
        let r = crate::run_checked(program, diags, "main", PathBuf::from("."), &mut out);
        crate::ranges::set_audit_here(false);
        r.unwrap_err().remove(0)
    };
    let run = |plant: &dyn Fn(&mut crate::ranges::Report)| run_on(src, plant);
    // Unplanted, the program fails as it always does: the overflow check
    // was kept, and every engine computes in 64 bits (LN-350).
    let honest = run(&|_| {});
    assert_eq!((honest.code, honest.span.line), ("L1009", 7));
    // Without the overflow, the bounds check was kept.
    let no_overflow = src.replace(
        "constant MORE__COUNT_I := big__count_i + 1__count_i;",
        "constant MORE__COUNT_I := big__count_i;",
    );
    let honest = run_on(&no_overflow, &|_| {});
    assert_eq!((honest.code, honest.span.line), ("L1001", 8));
    let plant = |r: &mut crate::ranges::Report, line: u32, what: crate::ranges::Obligation| {
        for p in r.proofs.iter_mut() {
            if p.span.line == line && p.what == what {
                p.proof = Some("a planted, wrong proof".into());
            }
        }
    };
    use crate::ranges::Obligation;
    let overflow = run(&|r| plant(r, 7, Obligation::Fits));
    assert_eq!((overflow.code, overflow.span.line), ("L1090", 7));
    assert!(
        overflow.message.contains("overflow check"),
        "{}",
        overflow.message
    );
    assert!(overflow.message.contains("a planted, wrong proof"));
    let bounds = run_on(&no_overflow, &|r| plant(r, 8, Obligation::Index));
    assert_eq!((bounds.code, bounds.span.line), ("L1090", 8));
    assert!(
        bounds.message.contains("bounds check"),
        "{}",
        bounds.message
    );
}

/// Dimensions mapped in a call (LN-475), passed as they are and turned
/// (a view with its steps swapped natively): the same on the VM, on
/// Windows, and on Linux.
#[test]
fn mapped_dimensions_match_the_vm() {
    ok(
        "mapped_dimensions",
        crate::tests_dims::MAPPED_DIMENSIONS,
        "main",
        &[],
        crate::tests_dims::MAPPED_DIMENSIONS_OUTPUT,
    );
    ok(
        "turned_empty_view",
        crate::tests_dims::TURNED_EMPTY_VIEW,
        "main",
        &[],
        "3\n",
    );
}

/// Array operations, reductions, `.each`, and renaming views (LN-590 to
/// LN-599), on the VM, on Windows, and on Linux; and their run-time stops:
/// lengths that differ (L1011) and an element out of its range (L1020),
/// at the operation's line.
#[test]
fn array_operations_match_the_vm() {
    use crate::tests_arrays as t;
    for (name, src, out) in [
        (
            "element_by_element",
            t::ELEMENT_BY_ELEMENT,
            t::ELEMENT_BY_ELEMENT_OUTPUT,
        ),
        ("each_element", t::EACH_ELEMENT, t::EACH_ELEMENT_OUTPUT),
        ("renamed_views", t::RENAMED_VIEWS, t::RENAMED_VIEWS_OUTPUT),
    ] {
        ok(name, src, "main", &[], out);
    }
    let shape = "constant FOUR__COUNT_I := 4__count_i;\nconstant THREE__COUNT_I := 3__count_i;\nprocedure main(void) {\n    variable a__count_i[FOUR__COUNT_I] range 0 .. 9__count_i := { all := 1__count_i };\n    variable b__count_i[FOUR__COUNT_I] range 0 .. 8__count_i := { all := 1__count_i };\n    variable n__count_i range 0 .. 4__count_i := THREE__COUNT_I;\n    a__count_i := b__count_i[first .. first + (n__count_i - 1__count_i)] + 1__count_i;\n    return;\n} end main;\n";
    fails("array_shape", shape, &[], "L1011", 7);
    let range = "constant FOUR__COUNT_I := 4__count_i;\nconstant NINE__COUNT_I := 9__count_i;\nprocedure main(void) {\n    variable a__count_i[FOUR__COUNT_I] range 0 .. 9__count_i := { all := 1__count_i };\n    a__count_i[last] := NINE__COUNT_I;\n    a__count_i := a__count_i + 1__count_i;\n    return;\n} end main;\n";
    fails("array_range", range, &[], "L1020", 6);
}

/// Named dimensions (R56) and text over several lines (LN-343): every
/// form, on the VM, natively on Windows, and on Linux; and a named
/// position past its dimension stops the same way everywhere.
#[test]
fn named_dimensions_match_the_vm() {
    let o = same_with(
        "named_dimensions",
        crate::tests_dims::NAMED_DIMENSIONS,
        &crate::tests_dims::dims_recipes(),
        "main",
        &[],
    );
    assert_eq!(
        (o.stdout.as_str(), o.exit),
        (crate::tests_dims::NAMED_DIMENSIONS_OUTPUT, 0),
        "{}",
        o.stderr
    );
    let past = "constant FOUR__COUNT_I := 4__count_i;\nprocedure main(void) {\n    variable grid__count_i[x: 4__count_i][y: 3__count_i] range 0 .. 9__count_i := { all := 0 };\n    variable at__count_i range 0 .. 9__count_i := FOUR__COUNT_I;\n    write_output(\"{grid__count_i[x: first + 1__count_i][y: first + at__count_i]}\");\n    return;\n} end main;\n";
    let o = fails("named_past_end", past, &[], "L1001", 5);
    assert!(
        o.stderr
            .contains("first + 4 is past last (first + 2) in dimension 2"),
        "{}",
        o.stderr
    );
}

/// Patterns (LN-476): matches and groups, on the VM, natively on Windows,
/// and on Linux, as the matcher gives them.
#[test]
fn patterns_match_the_vm() {
    let (src, expected) = crate::tests_patterns::cases_program();
    ok("patterns", &src, "main", &[], &expected);
}

/// A row and a column of a constant holding a view of a grid, read in
/// place, passed to an array parameter (LN-1580): the row's steps are the
/// view's, natively as on the VM.
#[test]
fn rows_of_a_held_view_pass_with_their_steps() {
    let src = "constant FOUR__COUNT_I := 4__count_i;
constant FIVE__COUNT_I := 5__count_i;
constant EIGHT__COUNT_I := 8__count_i;
constant TEN__COUNT_I := 10__count_i;

function ends__count_i(xs__count_i[] range 0 .. 99__count_i) range 0 .. 9_999__count_i {
    return (xs__count_i[first] * TEN__COUNT_I) + xs__count_i[last];
} end ends__count_i;

function corners__count_i(g__count_i[row:][col:] range 0 .. 99__count_i) range 0 .. 9_999_999__count_i {
    constant H__COUNT_I := g__count_i[row: first + 1__count_i .. last][col: first + 1__count_i .. last];
    return (ends__count_i(H__COUNT_I[row: first]) * TEN__COUNT_I * TEN__COUNT_I) + ends__count_i(H__COUNT_I[row: all][col: last]);
} end corners__count_i;

procedure main(void) {
    variable grid__count_i[row: 3__count_i][col: 3__count_i] range 0 .. 99__count_i := { all := 0 };
    grid__count_i[row: first + 1__count_i][col: first + 1__count_i] := FOUR__COUNT_I;
    grid__count_i[row: first + 1__count_i][col: last] := FIVE__COUNT_I;
    grid__count_i[row: last][col: last] := EIGHT__COUNT_I;
    write_output(\"{corners__count_i(grid__count_i)}\\n\");
    return;
} end main;
";
    ok("held_view_rows", src, "main", &[], "4558\n");
}
