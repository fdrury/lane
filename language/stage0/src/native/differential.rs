//! Differential tests: each program runs on the Lane VM (the reference,
//! as `lane run` does) and as a native executable built by `lane build`.
//! Standard output, the error report on standard error (code, message,
//! and source line, rendered exactly as `lane run` renders it), and the
//! exit code must all match.

use std::path::{Path, PathBuf};

use crate::diag::render_human;
use crate::tests as shared;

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
    let mut out = Vec::new();
    let result = crate::run_source(src, entry, dir.to_path_buf(), &mut out);
    let (stderr, exit) = match result {
        Ok(_) => (String::new(), 0),
        Err(diags) => (
            diags.iter().map(|d| render_human(d, FILE, src)).collect(),
            1,
        ),
    };
    Outcome {
        stdout: String::from_utf8(out).unwrap(),
        stderr,
        exit,
    }
}

fn build(src: &str, entry: &str) -> Result<Vec<u8>, String> {
    let (program, diags) = crate::front_end(src);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors: {errors:#?}");
    super::codegen::build(&program, entry, FILE, src)
        .map(|o| o.exe)
        .map_err(|d| render_human(&d, FILE, src))
}

fn native(name: &str, src: &str, entry: &str, dir: &Path) -> Outcome {
    let exe = build(src, entry).unwrap_or_else(|e| panic!("{name}: build failed:\n{e}"));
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
    let dir = Dir::new(name, files);
    let vm = on_vm(src, entry, &dir.0);
    let native = native(name, src, entry, &dir.0);
    assert_eq!(native, vm, "{name}: native and VM disagree");
    native
}

fn ok(name: &str, src: &str, entry: &str, files: &[(&str, &[u8])], stdout: &str) {
    let o = same(name, src, entry, files);
    assert_eq!((o.stdout.as_str(), o.exit), (stdout, 0), "{name}");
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

fn fails(name: &str, src: &str, files: &[(&str, &[u8])], code: &str, line: u32) -> Outcome {
    let o = same(name, src, "main", files);
    assert_eq!(o.exit, 1, "{name}");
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
    assert!(o.stderr.contains("called from line 32"), "{}", o.stderr);
    ok("increments", shared::INCREMENTS, "main", &[], "2\n");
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
    fails("bits_plus", shared::BITS_PLUS, &[], "L1010", 3);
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

const KITCHEN_SINK: &str = r#"
constant LIMIT__COUNT_I := 4;
variable totals__count_i[LIMIT__COUNT_I] := { all 0 };
variable log__text[16] := "start";
constant PRIMES__COUNT_I[4] := {
    2,
    3,
    5,
    7,
};

procedure add_to_totals(slot__count_i, amount__count_i) {
    totals__count_i[slot__count_i] += amount__count_i;
    return;
}

function sum_all__count_i(values__count_i[]) {
    variable sum__count_i := 0;
    start context_each for value__count_i in values__count_i {
        sum__count_i += value__count_i;
        restart context_each;
    } end context_each
    return sum__count_i;
}

function reversed__count_i(values__count_i[]) {
    variable out__count_i[4] := { all 0 };
    start context_each for value__count_i in values__count_i {
        out__count_i[3 - context_each.restarts()] := value__count_i;
        restart context_each;
    } end context_each
    return out__count_i;
}

function shout__text(word__text[]) {
    variable out__text[8] := { all " " };
    out__text := word__text;
    out__text[0] := "!";
    return out__text;
}

procedure main(void) {
    // The for-each walks a copy, so the procedure's changes don't show.
    start context_walk for total__count_i in totals__count_i {
        add_to_totals((LIMIT__COUNT_I - 1) - context_walk.restarts(), PRIMES__COUNT_I[context_walk.restarts()]);
        add_to_totals(0, total__count_i);
        restart context_walk;
    } end context_walk
    print(totals__count_i);
    print(sum_all__count_i(PRIMES__COUNT_I));
    variable order__count_i[4] := PRIMES__COUNT_I;
    order__count_i := reversed__count_i(order__count_i);
    print(order__count_i);
    print(reversed__count_i(reversed__count_i(order__count_i)));
    print(log__text);
    print(log__text.size());
    log__text := "go";
    print(log__text);
    print(shout__text("hey"));
    variable flags__flag[3] := { all true };
    flags__flag[1] := false;
    print(flags__flag);
    variable grid__character[2][3] := { all "x" };
    grid__character[1][0] := "y";
    print(grid__character);
    variable empty__text[4] := "";
    print(empty__text);
    print("");
    print("ab" == "ab");
    print("ab" != "ba");
    print(minimum("q", "c"));
    print(maximum(-3, 9));
    print(absolute_value(-12));
    print(character_code("A"));
    print(-17 rem 5);
    print(-17 mod 5);
    print(17 mod -5);
    print(17 rem -5);
    variable small__bits8 := 0xf0;
    print(small__bits8 <<% 4);
    print(small__bits8 >>% 9);
    print(small__bits8 *% 0x03);
    print(small__bits8 -% 0xf1);
    variable half__bits16 := to_bits16(4660);
    print(half__bits16);
    print(not half__bits16);
    print(half__bits16 >> 4);
    print(half__bits16 << 16);
    variable wide__bits64 := 0xffffffffffffffff;
    print(wide__bits64 +% 0x2);
    print(wide__bits64 <<% 0);
    print(wide__bits64 >> 63);
    print(to_count(to_bits32(305419896)));
    print(0xff);
    variable masks__bits32[2] := {
        0x0000ffff,
        0xffff0000,
    };
    print(masks__bits32);
    print(masks__bits32[0] xor masks__bits32[1]);
    print((masks__bits32[0] and 0x00ff00ff) == 0x000000ff);
    print(true and (1 < 2));
    print(false or (2 <= 1));
    print(not (3 >= 4));
    return;
}
"#;

#[test]
fn kitchen_sink_matches_the_vm() {
    let expected = "{7, 5, 3, 2}\n17\n{7, 5, 3, 2}\n{7, 5, 3, 2}\nstart\n5\ngo\n!ey\n\
                    {true, false, true}\n{xxx, yxx}\n\n{}\ntrue\ntrue\nc\n9\n12\n65\n\
                    -2\n3\n-3\n2\n0x0f\n0x78\n0xd0\n0xff\n0x1234\n0xedcb\n0x0123\n0x0000\n\
                    0x0000000000000001\n0xffffffffffffffff\n0x0000000000000001\n305419896\n\
                    0xff\n{0x0000ffff, 0xffff0000}\n0xffffffff\ntrue\ntrue\nfalse\ntrue\n";
    ok("kitchen_sink", KITCHEN_SINK, "main", &[], expected);
}

#[test]
fn run_time_errors_match_the_vm() {
    let ensures = "function clamp__count_i(value__count_i)
ensures clamp__count_i <= 10;
{
    return value__count_i;
}

procedure main(void) {
    print(clamp__count_i(5));
    print(clamp__count_i(50));
    return;
}
";
    let o = fails("ensures", ensures, &[], "L1014", 2);
    assert!(o.stderr.contains("called from line 9"), "{}", o.stderr);
    let to_bits = "procedure main(void) {\n    variable n__count_i := 256;\n    print(to_bits8(n__count_i));\n    return;\n}\n";
    fails("to_bits", to_bits, &[], "L1017", 3);
    let shift = "procedure main(void) {\n    variable a__bits32 := 0x1;\n    variable n__count_i := -3;\n    print(a__bits32 << n__count_i);\n    return;\n}\n";
    fails("negative_shift", shift, &[], "L1015", 4);
    let negative_index = "procedure main(void) {\n    variable grid__count_i[2][3] := { all 0 };\n    variable i__count_i := -1;\n    print(grid__count_i[1][i__count_i]);\n    return;\n}\n";
    fails("negative_index", negative_index, &[], "L1001", 4);
    let compare = "procedure main(void) {\n    print(\"ab\" == \"ab\");\n    print(\"ab\" == \"abc\");\n    return;\n}\n";
    fails("text_compare", compare, &[], "L1011", 3);
    let short = "function first_three__count_i(values__count_i[]) {\n    variable out__count_i[3] := values__count_i;\n    return out__count_i;\n}\nprocedure main(void) {\n    variable two__count_i[2] := { all 1 };\n    print(first_three__count_i(two__count_i));\n    return;\n}\n";
    fails("declare_length", short, &[], "L1011", 2);
    let char_plus =
        "procedure main(void) {\n    print(1);\n    print(\"a\" + 1);\n    return;\n}\n";
    fails("char_plus", char_plus, &[], "L1010", 3);
    let condition = "procedure main(void) {\n    start context_x if 5 {\n        leave context_x;\n    } end context_x\n    return;\n}\n";
    fails("condition", condition, &[], "L1010", 2);
    let init = "constant ZERO__COUNT_I := 0;\nconstant BAD__COUNT_I := 1 / ZERO__COUNT_I;\nprocedure main(void) {\n    print(BAD__COUNT_I);\n    return;\n}\n";
    fails("init", init, &[], "L1002", 2);
}

const READ: &str = "procedure main(void) {
    variable data__text[32] := { all \" \" };
    data__text := read_file(\"data.txt\");
    print(data__text);
    print(data__text.size());
    print(file_length(\"data.txt\"));
    variable exact__text[5] := read_file(\"data.txt\");
    print(exact__text);
    variable tiny__text[4] := { all \" \" };
    tiny__text := read_file(\"data.txt\");
    return;
}
";

#[test]
fn files_match_the_vm() {
    let o = fails("read", READ, &[("data.txt", b"hello")], "L1011", 10);
    assert_eq!(o.stdout, "hello\n5\n5\nhello\n");
    assert!(o.stderr.contains("cannot store 5 items into an array of 4"));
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
}

/// Where the native back end deliberately differs from the VM: whole
/// numbers are 64-bit, so results beyond that stop with L1009 (the VM
/// uses 128 bits).
#[test]
fn whole_numbers_are_64_bit() {
    let src = "procedure main(void) {\n    variable big__count_i := 9223372036854775807;\n    print(big__count_i);\n    print(big__count_i + 1);\n    return;\n}\n";
    let dir = Dir::new("overflow", &[]);
    let o = native("overflow", src, "main", &dir.0);
    assert_eq!(o.stdout, "9223372036854775807\n");
    assert_eq!(o.exit, 1);
    assert_eq!(error_at(&o), ("L1009".to_string(), 4));
    assert_eq!(
        on_vm(src, "main", &dir.0).stdout,
        "9223372036854775807\n9223372036854775808\n"
    );
}

#[test]
fn unsupported_programs_fail_to_build() {
    let src = "procedure main(void) {\n    variable speed__knots_q := 3;\n    print(speed__knots_q);\n    return;\n}\n";
    let e = build(src, "main").unwrap_err();
    assert!(e.starts_with("error[L0701]"), "{e}");
    let e = build("procedure main(void) {\n    return;\n}\n", "solve").unwrap_err();
    assert!(e.starts_with("error[L0623]"), "{e}");
}

/// Records, choices, nullable values, `on`, and methods run on the VM but
/// are rejected natively (L0701), as are the AoC days that use them.
#[test]
fn records_choices_and_nullables_are_rejected_natively() {
    let recipe = [crate::Recipe {
        file: "aoc2015.recipe".into(),
        source: include_str!("../../../../projects/advent-of-code/2015/aoc2015.recipe").into(),
    }];
    for (day, entry, first) in [
        (
            include_str!("../../../../projects/advent-of-code/2015/day07.lane"),
            "solve",
            "`NO_WORD__WORD` holds a record or choice",
        ),
        (
            include_str!("../../../../projects/advent-of-code/2015/day09.lane"),
            "solve",
            "`NO_WORD__WORD` holds a record or choice",
        ),
    ] {
        let (program, diags) = crate::front_end_with(day, &recipe);
        assert!(diags.is_empty(), "{diags:#?}");
        let e = super::codegen::build(&program, entry, FILE, day)
            .err()
            .unwrap();
        assert_eq!(e.code, "L0701");
        assert!(e.message.contains(first), "{}", e.message);
    }
    for (src, what) in [
        (
            "procedure main(void) {\n    variable best__count_ni := null;\n    return;\n}\n",
            "nullable",
        ),
        (
            "procedure main(void) {\n    variable k__gate := AND__GATE;\n    return;\n}\n",
            "record or choice",
        ),
        (
            "procedure main(void) {\n    print(AND__GATE);\n    return;\n}\n",
            "choices",
        ),
    ] {
        let recipe = [crate::Recipe {
            file: "t.recipe".into(),
            source: "choice Gate {\n    AND__GATE,\n}\n".into(),
        }];
        let (program, diags) = crate::front_end_with(src, &recipe);
        assert!(diags.is_empty(), "{diags:#?}");
        let e = super::codegen::build(&program, "main", FILE, src)
            .err()
            .unwrap();
        assert_eq!(e.code, "L0701");
        assert!(e.message.contains(what), "{}", e.message);
    }
}

#[test]
fn builds_are_deterministic() {
    let a = build(KITCHEN_SINK, "main").unwrap();
    assert_eq!(a, build(KITCHEN_SINK, "main").unwrap());
}

// ----- Advent of Code 2015, with the public examples from the puzzle pages.

macro_rules! day {
    ($n:literal) => {
        include_str!(concat!(
            "../../../../projects/advent-of-code/2015/day",
            $n,
            ".lane"
        ))
    };
}

fn aoc(day: &str, src: &str, entry: &str, input: &str, stdout: &str) {
    let file = format!("input_day{day}.txt");
    ok(
        &format!("day{day}_{entry}"),
        src,
        entry,
        &[(file.as_str(), input.as_bytes())],
        stdout,
    );
}

#[test]
fn aoc_days_1_to_5() {
    aoc("01", day!("01"), "solve", "[AoC example removed]", "2\n5\n");
    aoc("02", day!("02"), "solve", "[AoC example removed]\n[AoC example removed]\n", "[AoC example removed]");
    aoc("03", day!("03"), "solve", "[AoC example removed]", "[AoC example removed]");
    aoc("04", day!("04"), "check_md5", "", "[AoC example removed]\n");
    let strings = "[AoC example removed]\naaa\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n\
                   [AoC example removed]\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n";
    aoc("05", day!("05"), "solve", strings, "2\n2\n");
}

#[test]
fn aoc_day_6() {
    let input =
        "[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n";
    aoc("06", day!("06"), "solve", input, "[AoC example removed]\n[AoC example removed]\n");
}

#[test]
fn aoc_days_7_to_10() {
    let circuit = "[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n\
                   [AoC example removed]\n[AoC example removed]\n[AoC example removed]\n";
    // Days 7 and 9 now use records, choices, and nullable values, which
    // the native back end rejects (below); their earlier versions keep
    // the native coverage.
    let day07 = include_str!("testdata/aoc2015_day07_flat.lane");
    aoc(
        "07",
        day07,
        "example",
        circuit,
        "[AoC example removed]\n",
    );
    aoc("07", day07, "solve", circuit, "0\n0\n");
    let strings = "[AoC example removed]";
    aoc("08", day!("08"), "solve", strings, "[AoC example removed]");
    let routes = "[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n";
    let day09 = include_str!("testdata/aoc2015_day09_flat.lane");
    aoc("09", day09, "solve", routes, "[AoC example removed]\n");
    aoc(
        "10",
        day!("10"),
        "example",
        "1",
        "[AoC example removed]\n6\n6\n",
    );
}
