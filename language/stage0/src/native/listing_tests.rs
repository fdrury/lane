//! Tests of `lane build --listing` (`listing.rs`): the listing matches the
//! executable byte for byte on both targets, is deterministic, attributes
//! every instruction, and no longer shows the code that can never run
//! (R100, certification.md 4.6).

use std::path::PathBuf;

use super::codegen::{build_files_for, Output};
use super::listing;
use super::target::{Target, ALL};
use crate::tests as shared;
use crate::Recipe;

/// A program: (name, source, recipes, entry).
type Program = (&'static str, String, Vec<Recipe>, &'static str);

fn build(
    src: &str,
    recipes: &[Recipe],
    entry: &str,
    target: Target,
) -> (Output, crate::ranges::Report) {
    let (program, diags) = crate::front_end_with(src, recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors: {errors:#?}");
    let files = vec![("program.lane".to_string(), src.to_string())];
    let out = build_files_for(&program, entry, files, target)
        .unwrap_or_else(|d| panic!("build failed: {d:?}"));
    (out, program.ranges)
}

/// Build an Advent of Code day as it is on disk, with its project.
fn build_day(
    year: &str,
    day: &str,
    entry: &str,
    target: Target,
) -> (Output, crate::ranges::Report) {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../projects/advent-of-code")
        .join(year)
        .join(format!("day{day}.lane"));
    let source = std::fs::read_to_string(&path).unwrap();
    let loaded = crate::project::load(&path, &source).unwrap();
    let out = build_files_for(&loaded.program, entry, loaded.sources.file_table(), target)
        .unwrap_or_else(|d| panic!("{year} day {day}: {}", loaded.sources.render(&d)));
    (out, loaded.program.ranges)
}

/// The code section, read from the executable's own headers: the PE
/// section `.text` (its virtual size), or the ELF segment that executes
/// (its file size). Written apart from `listing.rs` on purpose.
fn code_section(exe: &[u8], target: Target) -> Vec<u8> {
    let u16_at = |at: usize| u16::from_le_bytes([exe[at], exe[at + 1]]) as usize;
    let u32_at = |at: usize| u32::from_le_bytes(exe[at..at + 4].try_into().unwrap()) as usize;
    let u64_at = |at: usize| u64::from_le_bytes(exe[at..at + 8].try_into().unwrap()) as usize;
    match target {
        Target::WindowsX64 => {
            let pe = u32_at(0x3C);
            let table = pe + 24 + u16_at(pe + 20);
            for k in 0..u16_at(pe + 6) {
                let s = table + 40 * k;
                if &exe[s..s + 5] == b".text" {
                    let (size, raw) = (u32_at(s + 8), u32_at(s + 20));
                    return exe[raw..raw + size].to_vec();
                }
            }
            panic!("no .text")
        }
        Target::LinuxX64 => {
            let (phoff, phnum) = (u64_at(32), u16_at(56));
            for k in 0..phnum {
                let p = phoff + 56 * k;
                if u32_at(p) == 1 && u32_at(p + 4) & 1 != 0 {
                    let (off, size) = (u64_at(p + 8), u64_at(p + 32));
                    return exe[off..off + size].to_vec();
                }
            }
            panic!("no executable segment")
        }
    }
}

fn programs() -> Vec<Program> {
    vec![
        (
            "contexts",
            shared::CONTEXTS_GUARDS_AND_CALLS.to_string(),
            vec![],
            "main",
        ),
        ("bits", shared::BIT_PATTERNS.to_string(), vec![], "main"),
        (
            "for_each",
            shared::FOR_EACH_AND_RESTARTS.to_string(),
            vec![],
            "main",
        ),
        (
            "contracts",
            shared::ARMS_FLAGS_AND_CONTRACTS.to_string(),
            vec![],
            "main",
        ),
        (
            "choice_arrays",
            shared::CHOICE_ARRAYS.to_string(),
            shared::choice_array_types(),
            "main",
        ),
        (
            "last_and_guards",
            shared::LAST_AND_GUARDS.to_string(),
            shared::more(),
            "main",
        ),
        (
            "dead_code",
            DEAD_CODE.to_string(),
            shared::choice_array_types(),
            "main",
        ),
    ]
}

/// One instruction of a JSON listing, as the tests read it.
#[derive(Debug)]
struct Row {
    text: String,
    class: String,
    item: String,
    line: u32,
    section: usize,
    offset: usize,
    len: usize,
}

fn field<'a>(line: &'a str, name: &str) -> &'a str {
    let key = format!("\"{name}\": ");
    let at = line
        .find(&key)
        .unwrap_or_else(|| panic!("no {name} in {line}"))
        + key.len();
    let rest = &line[at..];
    if let Some(r) = rest.strip_prefix('"') {
        &r[..r.find('"').unwrap()]
    } else {
        &rest[..rest.find([',', '}']).unwrap()]
    }
}

fn rows(json: &str) -> Vec<Row> {
    json.lines()
        .filter(|l| l.trim_start().starts_with("{\"address\""))
        .map(|l| Row {
            text: field(l, "text").to_string(),
            class: field(l, "class").to_string(),
            item: field(l, "item").to_string(),
            line: field(l, "line").parse().unwrap(),
            section: field(l, "section").parse().unwrap(),
            offset: field(l, "offset").parse().unwrap(),
            len: field(l, "bytes").split_whitespace().count(),
        })
        .collect()
}

fn render(out: &Output, ranges: &crate::ranges::Report, json: bool) -> String {
    listing::render(&out.listing, &out.exe, "program", ranges, json).unwrap()
}

#[test]
fn listings_match_the_code_section_on_both_targets() {
    // The programs include calls whose precondition fails when they run,
    // to test that check (L0909 off, LN-601).
    crate::ranges::allow_unshown_here(true);
    let (mut checked, mut days) = (0, 0);
    for (name, src, recipes, entry) in programs() {
        for &target in ALL {
            let (out, ranges) = build(&src, &recipes, entry, target);
            let json = render(&out, &ranges, true);
            let code = code_section(&out.exe, target);
            assert_eq!(code.len(), out.code_bytes, "{name} {target:?}");
            assert_eq!(
                listing::listed_bytes(&json),
                code,
                "{name} {target:?}: listing bytes"
            );
            let text = render(&out, &ranges, false);
            assert!(
                text.contains("listing errors (undecodable or untagged instructions): 0"),
                "{name} {target:?}: {}",
                text.lines()
                    .filter(|l| l.contains("ERROR"))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            assert!(rows(&json).iter().all(|r| !r.class.is_empty()));
            checked += 1;
        }
    }
    for (year, day, entry) in [
        ("2015", "07", "solve"),
        ("2015", "23", "solve"),
        ("2016", "01", "solve"),
    ] {
        if crate::test_projects::project_dir(&format!("advent-of-code/{year}")).is_none() {
            continue;
        }
        days += 1;
        for &target in ALL {
            let (out, ranges) = build_day(year, day, entry, target);
            let json = render(&out, &ranges, true);
            assert_eq!(
                listing::listed_bytes(&json),
                code_section(&out.exe, target),
                "{year} day {day} {target:?}"
            );
            assert!(
                json.contains("\"errors\": 0"),
                "{year} day {day} {target:?}"
            );
            checked += 1;
        }
    }
    assert_eq!(checked, 2 * (programs().len() + days));
}

#[test]
fn listings_are_deterministic() {
    crate::ranges::allow_unshown_here(true);
    for (name, src, recipes, entry) in programs() {
        for &target in ALL {
            let (a, ra) = build(&src, &recipes, entry, target);
            let (b, rb) = build(&src, &recipes, entry, target);
            assert_eq!(a.exe, b.exe, "{name}");
            for json in [false, true] {
                assert_eq!(
                    render(&a, &ra, json),
                    render(&b, &rb, json),
                    "{name} {target:?}"
                );
            }
        }
    }
}

/// Code that can never run, in one program: a bounds check on a choice
/// index and on constant positions, an `on` whose last branch is tested
/// and followed by a stop, a restart counter nobody reads, and `last` of
/// a call's result calling the function again.
const DEAD_CODE: &str =
    "function squares__count_i(n__count_i range 0 .. 10__count_i) range 0 .. 1_000__count_i {
    variable out__count_i[4__count_i] range ? := { all := 0 };
    out__count_i[first] := n__count_i * n__count_i;
    out__count_i[last] := n__count_i;
    return out__count_i;
} end squares__count_i;

function turned__heading(facing__heading) {
    start context_turn on facing__heading {
        NORTH__HEADING {
            return EAST__HEADING;
        }
        EAST__HEADING {
            return SOUTH__HEADING;
        }
        SOUTH__HEADING, WEST__HEADING {
            return NORTH__HEADING;
        }
    } end context_turn;
} end turned__heading;

procedure main(void) {
    constant WALK_STEPS__COUNT_I := 5__count_i;
    constant COUNTED__COUNT_I := 3__count_i;
    constant LARGER_SIDE__COUNT_I := 3__count_i;
    constant SMALLER_SIDE__COUNT_I := 2__count_i;
    variable steps__count_i[heading] range ? := { all := 0 };
    variable facing__heading := NORTH__HEADING;
    variable total__count_i range 0 .. 10__count_i := 0;
    start loop_walk if total__count_i < WALK_STEPS__COUNT_I {
        facing__heading := turned__heading(facing__heading);
        steps__count_i[facing__heading] := steps__count_i[facing__heading] + 1__count_i;
        total__count_i := total__count_i + 1__count_i;
        restart loop_walk;
    } end loop_walk;
    start loop_count if loop_count.restarts() < COUNTED__COUNT_I {
        write_output(\"{loop_count.restarts()}\");
        write_output(\"\\n\");
        restart loop_count;
    } end loop_count;
    write_output(\"{{\");
    start loop_steps for step__count_i in steps__count_i {
        start context_comma if loop_steps.restarts() > 0 {
            write_output(\", {step__count_i}\");
            restart loop_steps;
        } end context_comma;
        write_output(\"{step__count_i}\");
        restart loop_steps;
    } end loop_steps;
    write_output(\"}}\\n\");
    write_output(\"{squares__count_i(LARGER_SIDE__COUNT_I)[last]}\");
    write_output(\"\\n\");
    write_output(\"{squares__count_i(SMALLER_SIDE__COUNT_I)[first]}\");
    write_output(\"\\n\");
    return;
} end main;
";

/// Line numbers in `DEAD_CODE`.
const LINE_FIRST: u32 = 3;
const LINE_LAST: u32 = 4;
const LINE_ON: u32 = 9;
const LINE_WALK: u32 = 30;
const LINE_STEP: u32 = 32;
const LINE_COUNT: u32 = 36;
const LINE_CALL_LAST: u32 = 51;

/// Scan the listing of `DEAD_CODE` for each pattern R100 removes, so it
/// doesn't come back.
#[test]
fn listing_shows_no_code_that_can_never_run() {
    for &target in ALL {
        let (out, ranges) = build(DEAD_CODE, &shared::choice_array_types(), "main", target);
        let json = render(&out, &ranges, true);
        let text = render(&out, &ranges, false);
        let rows = rows(&json);
        let on_line = |line: u32| rows.iter().filter(move |r| r.line == line && r.section > 0);
        let bounds = |line: u32| on_line(line).filter(|r| r.item == "CHK-BOUNDS").count();
        // Bounds checks on a choice index and on constant positions.
        for line in [LINE_FIRST, LINE_LAST, LINE_STEP] {
            assert_eq!(
                bounds(line),
                0,
                "line {line}: a bounds check that can't fail\n{text}"
            );
        }
        assert!(
            text.contains("a choice index: always one of its 4 members"),
            "{text}"
        );
        assert!(
            text.contains("a constant position 3, inside 0..3"),
            "{text}"
        );
        // The `on`: three branches, so two compares; no stop after them.
        let compares: Vec<&Row> = on_line(LINE_ON)
            .filter(|r| r.text.starts_with("cmp rax, "))
            .collect();
        assert_eq!(compares.len(), 2, "{compares:?}");
        assert!(
            compares
                .iter()
                .all(|r| r.text == "cmp rax, 0x0" || r.text == "cmp rax, 0x1"),
            "{compares:?}"
        );
        for code in ["L1005", "L0504"] {
            assert!(
                !out.listing.trace.stubs.iter().any(|s| s.1 == code),
                "a failure path for {code}"
            );
            assert!(!text.contains(&format!("<fail {code}>")), "{code}\n{text}");
        }
        // No `int3` or call to `fail` outside a failure path or the runtime.
        let traps = rows
            .iter()
            .filter(|r| r.class == "S" && (r.text == "int3" || r.text.contains("<fail>")))
            .count();
        assert_eq!(traps, 0, "a compiled stop in source code\n{text}");
        // A restart counter only where `.restarts()` is read.
        let counters = |line: u32| {
            on_line(line)
                .filter(|r| r.item == "CONTEXT-COUNTER")
                .count()
        };
        assert_eq!(counters(LINE_WALK), 0, "{text}");
        assert_eq!(counters(LINE_ON), 0, "{text}");
        assert!(counters(LINE_COUNT) > 0, "{text}");
        // `last` of a call's result calls the function once.
        let calls = on_line(LINE_CALL_LAST)
            .filter(|r| r.text.starts_with("call ") && r.text.contains("<squares__count_i>"))
            .count();
        assert_eq!(calls, 1, "{text}");
        // No jump to the very next instruction in compiled code.
        let next_jumps: Vec<&Row> = rows
            .iter()
            .filter(|r| {
                matches!(r.class.as_str(), "S" | "F")
                    && r.text.starts_with("jmp 0x")
                    && u64::from_str_radix(r.text[6..].split_whitespace().next().unwrap(), 16)
                        .unwrap()
                        == out_address(&json) + (r.offset + r.len) as u64
            })
            .collect();
        assert!(next_jumps.is_empty(), "{next_jumps:?}");
    }
}

/// The code's address, from the JSON listing.
fn out_address(json: &str) -> u64 {
    let line = json.lines().find(|l| l.contains("\"code\": {")).unwrap();
    field(line, "address").parse().unwrap()
}

/// The program still runs as before (Windows; the differential tests run
/// everything else on both targets).
#[cfg(windows)]
#[test]
fn dead_code_program_matches_the_vm() {
    let dir = std::env::temp_dir().join(format!("lane-listing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut vm_out = Vec::new();
    crate::run_program(
        DEAD_CODE,
        &shared::choice_array_types(),
        "main",
        dir.clone(),
        &mut vm_out,
    )
    .unwrap();
    let (out, _) = build(
        DEAD_CODE,
        &shared::choice_array_types(),
        "main",
        Target::WindowsX64,
    );
    let exe = dir.join("dead_code.exe");
    std::fs::write(&exe, &out.exe).unwrap();
    let o = std::process::Command::new(&exe).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        String::from_utf8(vm_out).unwrap()
    );
    assert_eq!(o.status.code(), Some(0));
}

/// Views whose brackets constants or ranges prove inside their arrays,
/// and one they don't (R84, R100).
const VIEW_CHECKS: &str = "constant SIZE__COUNT_I := 10__count_i;
constant NEAR__COUNT_I := 3__count_i;
constant STARTS__COUNT_I := 8__count_i;
constant COLUMN__COUNT_I := 2__count_i;
function lit_in__count_i(block__flag[x:, y:]) range 0 .. 100__count_i {
    variable lit__count_i range 0 .. 100__count_i := 0;
    start loop_rows for row__flag in block__flag {
        start loop_lights for light__flag in row__flag {
            start context_lit if light__flag {
                lit__count_i := lit__count_i + 1__count_i;
                leave context_lit;
            } end context_lit;
            restart loop_lights;
        } end loop_lights;
        restart loop_rows;
    } end loop_rows;
    return lit__count_i;
} end lit_in__count_i;
function corner__count_i(block__flag[x:, y:]) range 0 .. 100__count_i {
    return lit_in__count_i(block__flag[x: first + 1__count_i .. first + NEAR__COUNT_I, y: first .. first + (NEAR__COUNT_I - 1__count_i)]);
} end corner__count_i;
procedure main(void) {
    variable grid__flag[x: SIZE__COUNT_I, y: SIZE__COUNT_I] := { all := true };
    start loop_rows if loop_rows.restarts() < STARTS__COUNT_I {
        write_output(\"{lit_in__count_i(grid__flag[x: first + loop_rows.restarts() .. first + loop_rows.restarts() + (NEAR__COUNT_I - 1__count_i), y: first + 1__count_i .. first + NEAR__COUNT_I])}\");
        write_output(\"\\n\");
        restart loop_rows;
    } end loop_rows;
    write_output(\"{lit_on__count_i(grid__flag[x: all, y: first + COLUMN__COUNT_I])}\");
    write_output(\"{corner__count_i(grid__flag)}\");
    write_output(\"\\n\");
    return;
} end main;
function lit_on__count_i(line__flag[]) range 0 .. 100__count_i {
    variable lit__count_i range 0 .. 100__count_i := 0;
    start loop_lights for light__flag in line__flag {
        start context_lit if light__flag {
            lit__count_i := lit__count_i + 1__count_i;
            leave context_lit;
        } end context_lit;
        restart loop_lights;
    } end loop_lights;
    return lit__count_i;
} end lit_on__count_i;
";

#[test]
fn listing_catalogues_view_checks() {
    for &target in ALL {
        let (out, ranges) = build(VIEW_CHECKS, &[], "main", target);
        let json = render(&out, &ranges, true);
        assert_eq!(
            listing::listed_bytes(&json),
            code_section(&out.exe, target),
            "{target:?}"
        );
        let text = render(&out, &ranges, false);
        // The ranges prove the block's start and length.
        assert!(
            text.contains("the start is 0 to 7, inside 0 to 10 (`lane ranges`)"),
            "{text}"
        );
        assert!(
            text.contains("which end inside an array of 10 (`lane ranges`)"),
            "{text}"
        );
        // A constant column of a declared array, and a constant block.
        assert!(
            text.contains("a constant position 2, inside 0..9 of a declared array"),
            "{text}"
        );
        assert!(
            text.contains("a constant view from position 1, 3 long, inside a declared array of 10"),
            "{text}"
        );
        // A view of a parameter: its one call passes the 10 by 10 grid
        // (sizes from callers), so its brackets are proved too.
        let kept = text
            .lines()
            .filter(|l| l.contains("kept     L1001") && l.contains(":20:"))
            .count();
        assert_eq!(kept, 0, "{text}");
        assert!(
            text.contains("the start is 1 and the length 3, which end inside an array of 10"),
            "{text}"
        );
    }
}
