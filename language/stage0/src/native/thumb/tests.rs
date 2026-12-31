//! Tests of the Cortex-M target: the encoder's bytes against an
//! independent disassembler (Capstone), and whole programs against the
//! VM, run in the Unicorn emulator by `tools/run_thumb.py`. Each skips,
//! saying so once, when Python or the module it needs is absent
//! (`py -3.14 -m pip install --user unicorn capstone`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::asm::*;
use super::Layout;
use crate::diag::{render_human, Diagnostic};

const FILE: &str = "program.lane";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

/// A Python that can import `module`: its command and first arguments.
fn python_with(module: &'static str) -> Option<Vec<String>> {
    let candidates: [&[&str]; 3] = [&["py", "-3.14"], &["python3"], &["python"]];
    for c in candidates {
        let ok = std::process::Command::new(c[0])
            .args(&c[1..])
            .args(["-c", &format!("import {module}")])
            .output()
            .is_ok_and(|o| o.status.success());
        if ok {
            return Some(c.iter().map(|s| s.to_string()).collect());
        }
    }
    eprintln!("note: no Python with `{module}` here, so the Cortex-M tests that need it are skipped (py -3.14 -m pip install --user {module})");
    None
}

pub(crate) fn unicorn() -> Option<&'static Vec<String>> {
    static P: OnceLock<Option<Vec<String>>> = OnceLock::new();
    P.get_or_init(|| python_with("unicorn")).as_ref()
}

fn capstone() -> Option<&'static Vec<String>> {
    static P: OnceLock<Option<Vec<String>>> = OnceLock::new();
    P.get_or_init(|| python_with("capstone")).as_ref()
}

fn scratch(name: &str) -> PathBuf {
    // One folder per call: two tests running at once that ask for the
    // same name must not remove each other's files (LN-2308).
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("lane-thumb-{}-{name}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn runner() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tools")
        .join("run_thumb.py")
}

/// Run an executable in the emulator, with these runner arguments.
pub fn run_elf(name: &str, elf: &[u8], extra: &[&str]) -> Option<Ran> {
    let py = unicorn()?;
    let dir = scratch(name);
    let path = dir.join(format!("{name}.elf"));
    std::fs::write(&path, elf).unwrap();
    let out = std::process::Command::new(&py[0])
        .args(&py[1..])
        .arg(runner())
        .arg(&path)
        .args(extra)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    Some(Ran {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        exit: out.status.code().unwrap_or(-1),
    })
}

/// One differential test program: its name, source, entry, and the
/// recipes it needs.
#[derive(Clone)]
struct Prog {
    name: String,
    src: String,
    entry: String,
    recipes: Vec<crate::Recipe>,
}

fn prog(name: &str, src: &str, recipes: Vec<crate::Recipe>) -> Prog {
    Prog {
        name: name.to_string(),
        src: src.to_string(),
        entry: "main".to_string(),
        recipes,
    }
}

fn recipe(file: &str, source: &str) -> Vec<crate::Recipe> {
    vec![crate::Recipe {
        file: file.into(),
        source: source.into(),
    }]
}

fn front(src: &str, recipes: &[crate::Recipe]) -> (crate::ast::Program, Vec<Diagnostic>) {
    crate::front_end_formats(src, recipes, &crate::tests::exact_format())
}

/// The program on the VM, as `lane run` runs it.
fn on_vm(p: &Prog) -> Ran {
    let mut out = Vec::new();
    let (program, diags) = front(&p.src, &p.recipes);
    let process = crate::process::Process::real(Vec::new());
    let result = crate::run_process(
        program,
        diags,
        &p.entry,
        std::env::temp_dir(),
        &mut out,
        process,
    );
    let (stderr, exit) = match result {
        Ok((_, status)) => (String::new(), i32::from(status)),
        Err(diags) => (
            diags
                .iter()
                .map(|d| render_human(d, FILE, &p.src))
                .collect(),
            i32::from(crate::diag::exit::of_failure(&diags)),
        ),
    };
    Ran {
        stdout: String::from_utf8(out).unwrap(),
        stderr,
        exit,
    }
}

/// The program built for the Cortex-M4 with the default memory map.
fn build_prog(p: &Prog) -> Result<Vec<u8>, Diagnostic> {
    let (program, diags) = front(&p.src, &p.recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors: {errors:#?}");
    let files = vec![(FILE.to_string(), p.src.to_string())];
    super::build_program(&program, &p.entry, files, &Layout::default_map()).map(|o| o.elf)
}

/// A program with no recipes built for the Cortex-M4.
pub fn build(src: &str, entry: &str) -> Result<Vec<u8>, Diagnostic> {
    let mut p = prog("program", src, Vec::new());
    p.entry = entry.to_string();
    build_prog(&p)
}

/// What became of one program.
enum Verdict {
    Same,
    Unsupported(String),
    Differs(String),
    Skipped,
}

fn compare(p: &Prog) -> Verdict {
    let name = &p.name;
    let (_, diags) = front(&p.src, &p.recipes);
    let errors: Vec<String> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| render_human(d, FILE, &p.src))
        .collect();
    if !errors.is_empty() {
        // A fuzz program the checker rejects is the generator's (LN-1693).
        if name.starts_with("fuzz") {
            return Verdict::Skipped;
        }
        return Verdict::Differs(format!("{name}: check errors:\n{}", errors.join("")));
    }
    let vm = on_vm(p);
    let elf = match build_prog(p) {
        Ok(e) => e,
        Err(d) if matches!(d.code, "L1300" | "L1304") => return Verdict::Unsupported(d.message),
        Err(d) => {
            return Verdict::Differs(format!(
                "{name}: the build stopped: {}",
                render_human(&d, FILE, &p.src)
            ))
        }
    };
    let Some(ran) = run_elf(name, &elf, &[]) else {
        return Verdict::Skipped;
    };
    if ran == vm {
        Verdict::Same
    } else {
        Verdict::Differs(format!("{name}:\n  VM:       {vm:?}\n  Cortex-M: {ran:?}"))
    }
}

/// Compare every program, on a few threads (each run starts Python),
/// and report: (same, unsupported, differing).
fn compare_all(programs: Vec<Prog>) -> (usize, Vec<String>, Vec<String>) {
    let threads = 6;
    let chunks: Vec<Vec<Prog>> = (0..threads)
        .map(|t| programs.iter().skip(t).step_by(threads).cloned().collect())
        .collect();
    let results: Vec<Vec<(String, Verdict)>> = std::thread::scope(|s| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| {
                s.spawn(move || {
                    crate::ranges::allow_unshown_here(true);
                    // The fuzz programs' conditions may be constant (L0728).
                    crate::ranges::allow_constant_conditions_here(true);
                    chunk
                        .into_iter()
                        .map(|p| {
                            let v = compare(&p);
                            (p.name, v)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let (mut same, mut unsupported, mut differs) = (0, Vec::new(), Vec::new());
    for (name, v) in results.into_iter().flatten() {
        match v {
            Verdict::Same => same += 1,
            Verdict::Unsupported(why) => unsupported.push(format!("{name}: {why}")),
            Verdict::Differs(d) => differs.push(d),
            Verdict::Skipped => {}
        }
    }
    (same, unsupported, differs)
}

/// The stage 0 test programs the x86-64 back end's differential tests
/// run (`native/differential.rs`), with their recipes.
fn stage0_programs() -> Vec<Prog> {
    use crate::tests as t;
    let plain: &[(&str, &str)] = &[
        ("contexts", t::CONTEXTS_GUARDS_AND_CALLS),
        ("bounds", t::CHECK_BOUNDS),
        ("divide", t::CHECK_DIVIDE),
        ("zero", t::CHECK_ZERO),
        ("ordered", t::CHECK_ORDERED),
        ("if_while", t::IF_AND_WHILE),
        ("contracts", t::ARMS_FLAGS_AND_CONTRACTS),
        ("increments", t::INCREMENTS),
        ("compound", t::COMPOUND_ASSIGNMENT),
        ("length", t::LENGTH_AND_SIZE),
        ("bits", t::BIT_PATTERNS),
        ("bits_shift", t::BITS_SHIFT),
        ("array_results", t::ARRAY_RESULTS),
        ("array_copy", t::ARRAY_COPY),
        ("array_parameters", t::ARRAY_PARAMETERS),
        ("for_each", t::FOR_EACH_AND_RESTARTS),
        ("constant_sizes", t::CONSTANT_SIZES),
        ("module_init_calls", t::MODULE_INIT_CALLS),
        ("leave_proves_present", t::LEAVE_PROVES_PRESENT),
        ("character_as_text", t::CHARACTER_AS_TEXT),
        ("pure_methods", t::PURE_METHODS),
        ("priority_queue", t::PRIORITY_QUEUE),
        ("view_ends", crate::tests_views::ENDS),
    ];
    let mut out: Vec<Prog> = plain.iter().map(|(n, s)| prog(n, s, Vec::new())).collect();
    for (k, (src, _)) in t::record_programs().into_iter().enumerate() {
        out.push(prog(&format!("records{k}"), &src, t::types()));
    }
    out.push(prog("methods", &t::methods_program().0, t::types()));
    out.push(prog("choices", &t::choices_program().0, t::types()));
    out.push(prog("nullables", &t::nullables_program().0, t::types()));
    out.push(prog("anchors", &t::anchors_program(), Vec::new()));
    for (k, (src, _, _)) in t::row_errors().into_iter().enumerate() {
        out.push(prog(&format!("row_error{k}"), &src, Vec::new()));
    }
    out.push(prog("aoc_2016_fixes", t::AOC_2016_FIXES, t::more()));
    out.push(prog("last_and_guards", t::LAST_AND_GUARDS, t::more()));
    out.push(prog(
        "choice_arrays",
        t::CHOICE_ARRAYS,
        t::choice_array_types(),
    ));
    out.push(prog("keyed_fill", t::KEYED_FILL, t::choice_array_types()));
    out.push(prog(
        "outcomes",
        crate::tests_outcomes::OUTCOMES_PROGRAM,
        crate::tests_outcomes::outcome_types(),
    ));
    out.push(prog(
        "procedure_results",
        crate::tests_procedures::PROCEDURE_RESULTS,
        crate::tests_procedures::procedure_types(),
    ));
    let (recipes, src, _) = crate::tests_floats::random_float32_program();
    out.push(prog("float32", &src, recipes));
    use crate::tests_recursion as r;
    out.push(prog("factorial", &r::factorial("10", 10), Vec::new()));
    out.push(prog(
        "factorial_too_deep",
        &r::factorial("9", 10),
        Vec::new(),
    ));
    out.push(prog("even_odd", r::EVEN_ODD, Vec::new()));
    out.push(prog("hanoi", r::HANOI, Vec::new()));
    out.push(prog("over_an_array", r::OVER_AN_ARRAY, Vec::new()));
    out
}

/// `find`, `find_last`, `starts_with` and `parse_integer` (LN-2000): on
/// text, literals, parameters, views and a character, found and not.
const TEXT_METHODS: &str = r#"procedure show_count(n__count_i_n range -9_223_372_036_854_775_808__count_i .. 9_223_372_036_854_775_807__count_i, if_null__count_i range -1_000__count_i .. 1_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("null {if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000__count_i .. 1_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("none {if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("at {N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;

procedure search(line__text[], word__text[]) {
    show_index(line__text.find(word__text), 1__count_i);
    show_index(line__text.find_last(word__text), 2__count_i);
    start context_starts if line__text.starts_with(word__text) {
        write_output("starts\n");
        leave context_starts;
    } end context_starts;
    show_count(word__text.parse_integer(), 3__count_i);
    return;
} end search;

procedure main(void) {
    variable line__text[24__count_i] := "ab ab abcy 12 -7";
    constant LETTERS__CHARACTER[4__count_i] := {
        "x",
        "y",
        "x",
        "y",
    };
    constant V__COUNT_I_N := line__text[first + 14__count_i .. last].parse_integer();
    show_index(line__text.find("ab"), 0);
    show_index(line__text.find_last("ab"), 0);
    show_index(line__text.find("abcd"), 0);
    show_index(line__text.find(""), 0);
    show_index(line__text.find_last(""), 0);
    show_index(line__text.find(LETTERS__CHARACTER[first + 1__count_i]), 0);
    show_index(line__text.find_last(LETTERS__CHARACTER[first + 1__count_i]), 0);
    search(line__text, "ab");
    search("12", "12");
    search("x", "-9223372036854775808");
    search("x", "9223372036854775807");
    search("x", "9223372036854775808");
    search("x", "-9223372036854775809");
    search("x", "+42z");
    search("x", "-");
    search("x", "");
    search("x", "0007");
    search("", "x");
    show_count("  5".parse_integer(), 4__count_i);
    show_count(line__text[first + 11__count_i .. last].parse_integer(), 5__count_i);
    start context_present if V__COUNT_I_N is not null {
        constant W__COUNT_I := V__COUNT_I_N * 2__count_i;
        write_output("{W__COUNT_I}\n");
        leave context_present;
    } end context_present;
    return;
} end main;
"#;

/// The recipe of the programs written for this target.
fn own_recipe() -> Vec<crate::Recipe> {
    recipe(
        "own.recipe",
        r#"choice run_status {
    FINE__RUN_STATUS,
    BROKEN__RUN_STATUS,
}

encoding run_status exit_code {
    FINE__RUN_STATUS := 0,
    BROKEN__RUN_STATUS := 3,
}

record point {
    x__count_i range -100__count_i .. 100__count_i;
    y__count_i range -100__count_i .. 100__count_i;
    seen__flag;
}
"#,
    )
}

/// Units for the conversion and fixed-point programs.
fn units_recipe() -> Vec<crate::Recipe> {
    recipe(
        "units.recipe",
        "unit metres;
unit seconds;
unit feet equals 0.304_8 * metres;
unit minutes equals 60 * seconds;
",
    )
}

/// Programs written for this target: each feature it builds, with the
/// run-time checks it keeps.
fn own_programs() -> Vec<Prog> {
    let list: Vec<(&str, &str, Vec<crate::Recipe>, &str)> = vec![
        ("text_methods", TEXT_METHODS, Vec::new(), "main"),
        (
            "path_view_index",
            r#"procedure main(void) {
    variable cube__count_i[layer: 2__count_i][row: 3__count_i][col: 4__count_i] range 0 .. 99__count_i := { all := 2__count_i };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    start loop_k if loop_k.restarts() < 5__count_i {
        write_output("{cube__count_i[layer: first + 1__count_i][row: first + k__count_i .. last][col: first + 1__count_i .. last].sum()}\n");
        write_output("{cube__count_i[layer: first + (k__count_i - 2__count_i)][col: first + 1__count_i .. last].sum()}\n");
        k__count_i := k__count_i + 1__count_i;
        restart loop_k;
    } end loop_k;
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "path_view_start",
            r#"procedure main(void) {
    variable cube__count_i[layer: 2__count_i][row: 3__count_i][col: 4__count_i] range 0 .. 99__count_i := { all := 2__count_i };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    start loop_k if loop_k.restarts() < 5__count_i {
        write_output("{cube__count_i[layer: first + 1__count_i][row: first + k__count_i .. last][col: first + 1__count_i .. last].sum()}\n");
        k__count_i := k__count_i + 1__count_i;
        restart loop_k;
    } end loop_k;
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "gapped_views",
            r#"function total__count_i(xs__count_i[row:][col:] range 0 .. 99__count_i) range 0 .. 100_000__count_i {
    return xs__count_i.sum();
} end total__count_i;

procedure show(xs__count_i[row:][col:] range 0 .. 99__count_i) {
    write_output("{xs__count_i.sum()} {xs__count_i[row: first][col: first]} {xs__count_i[row: first][col: last]} {xs__count_i[row: last][col: first]} {xs__count_i[row: last][col: last]}\n");
    return;
} end show;

procedure rows_of(xs__count_i[row:][col:] range 0 .. 99__count_i, k__count_i range 0 .. 9__count_i) {
    show(xs__count_i[row: first + k__count_i .. last]);
    return;
} end rows_of;

procedure main(void) {
    variable grid__count_i[row: 4__count_i][col: 5__count_i] range 0 .. 99__count_i := { all := 1__count_i };
    variable cube__count_i[layer: 2__count_i][row: 3__count_i][col: 4__count_i] range 0 .. 99__count_i := { all := 2__count_i };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    variable n__count_i range 0 .. 9__count_i := 2__count_i;
    grid__count_i[row: first + 1__count_i][col: first + 2__count_i] := 7__count_i;
    grid__count_i[row: first + 2__count_i][col: first + 3__count_i] := 9__count_i;
    cube__count_i[layer: first + 1__count_i][row: first + 2__count_i][col: first + 3__count_i] := 5__count_i;
    show(grid__count_i[row: first + k__count_i .. first + k__count_i + (n__count_i - 1__count_i)][col: first + 1__count_i .. first + 3__count_i]);
    write_output("{total__count_i(grid__count_i[row: first + k__count_i .. last][col: first + 2__count_i .. last])}\n");
    show(cube__count_i[layer: first + 1__count_i][row: first + k__count_i .. last][col: first + n__count_i .. last]);
    write_output("{total__count_i(grid__count_i[row: first + k__count_i .. first + (k__count_i - 1__count_i)][col: first + 1__count_i .. last])}\n");
    show(grid__count_i[row: first + 1__count_i .. last][col: first + k__count_i .. first + (k__count_i + n__count_i + 1__count_i)]);
    rows_of(grid__count_i, 1__count_i);
    rows_of(cube__count_i[layer: first + 1__count_i], 2__count_i);
    rows_of(grid__count_i, 4__count_i);
    show(grid__count_i[row: first + 1__count_i .. last][col: first + n__count_i .. first + (k__count_i + 4__count_i)]);
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "text_view_long",
            r#"procedure show(line__text[], n__count_i range 0 .. 9__count_i) {
    write_output("{line__text[first + 2__count_i .. first + (n__count_i + 2__count_i)].used()}\n");
    return;
} end show;

procedure main(void) {
    variable line__text[12__count_i] := "hello";
    variable none__text[4__count_i] := "";
    show(line__text, 1__count_i);
    show(line__text, 5__count_i);
    show(none__text, 0);
    show(none__text, 1__count_i);
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "text_view_past",
            r#"procedure show(line__text[], n__count_i range 0 .. 9__count_i) {
    write_output("{line__text[first + (n__count_i + 7__count_i) .. last].used()}\n");
    return;
} end show;

procedure main(void) {
    variable line__text[12__count_i] := "hello";
    variable none__text[4__count_i] := "";
    show(line__text, 1__count_i);
    show(line__text, 5__count_i);
    show(none__text, 0);
    show(none__text, 1__count_i);
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "text_view_empty",
            r#"procedure show(line__text[], n__count_i range 0 .. 9__count_i) {
    write_output("{line__text[first + n__count_i .. last].used()}\n");
    return;
} end show;

procedure main(void) {
    variable line__text[12__count_i] := "hello";
    variable none__text[4__count_i] := "";
    show(line__text, 1__count_i);
    show(line__text, 5__count_i);
    show(none__text, 0);
    show(none__text, 1__count_i);
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "arithmetic",
            r#"procedure main(void) {
    variable a__count_i range -9_000_000_000__count_i .. 9_000_000_000__count_i := 9_000_000_000__count_i;
    variable b__count_i range -7__count_i .. 7__count_i := -7__count_i;
    variable sum__count_i range ?;
    variable q__count_i range ?;
    variable r__count_i range ?;
    sum__count_i := a__count_i + b__count_i;
    write_output("{sum__count_i} ");
    sum__count_i := a__count_i - b__count_i;
    write_output("{sum__count_i} ");
    sum__count_i := a__count_i * b__count_i;
    write_output("{sum__count_i}\n");
    q__count_i := (a__count_i / b__count_i).round_toward_zero();
    write_output("{q__count_i} ");
    q__count_i := (a__count_i / b__count_i).round_toward_negative();
    write_output("{q__count_i} ");
    q__count_i := (a__count_i / b__count_i).round_toward_positive();
    write_output("{q__count_i} ");
    q__count_i := (a__count_i / b__count_i).round_away_from_zero();
    write_output("{q__count_i} ");
    q__count_i := (a__count_i / b__count_i).round_nearest_even();
    write_output("{q__count_i}\n");
    r__count_i := a__count_i rem b__count_i;
    write_output("{r__count_i} ");
    r__count_i := a__count_i mod b__count_i;
    write_output("{r__count_i} ");
    r__count_i := -a__count_i;
    write_output("{r__count_i} ");
    r__count_i := absolute_value(b__count_i);
    write_output("{r__count_i} ");
    r__count_i := minimum(a__count_i, b__count_i);
    write_output("{r__count_i} ");
    r__count_i := maximum(a__count_i, b__count_i);
    write_output("{r__count_i}\n");
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "nearest_even_ties",
            r#"procedure main(void) {
    variable k__count_i range -9__count_i .. 10__count_i := -9__count_i;
    variable a__count_i range ?;
    start loop_walk {
        leave loop_walk if k__count_i > 9__count_i;
        a__count_i := (k__count_i / 2__count_i).round_nearest_even();
        write_output("{a__count_i} ");
        a__count_i := (k__count_i / -2__count_i).round_nearest_even();
        write_output("{a__count_i} ");
        a__count_i := (k__count_i / 4__count_i).round_nearest_even();
        write_output("{a__count_i}\n");
        k__count_i := k__count_i + 1__count_i;
        restart loop_walk;
    } end loop_walk;
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "range_check_result",
            r#"function less__count_i(x__count_i range 0__count_i .. 100__count_i) range 0__count_i .. 40__count_i {
    return x__count_i - 50__count_i;
} end less__count_i;

procedure main(void) {
    variable a__count_i range ?;
    a__count_i := less__count_i(70__count_i);
    write_output("{a__count_i}\n");
    a__count_i := less__count_i(95__count_i);
    write_output("{a__count_i}\n");
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "range_check_store",
            r#"procedure main(void) {
    variable a__count_i range 0__count_i .. 1_000__count_i := 990__count_i;
    variable step__count_i range 0__count_i .. 100__count_i := 7__count_i;
    start loop_up {
        leave loop_up if step__count_i == 0;
        write_output("{a__count_i}\n");
        a__count_i := a__count_i + step__count_i;
        restart loop_up;
    } end loop_up;
    return;
} end main;
"#,
            Vec::new(),
            "main",
        ),
        (
            "records",
            r#"function moved__point(p__point, by__count_i range -10__count_i .. 10__count_i) {
    return point {
        x__count_i := p__point.x__count_i + by__count_i,
        y__count_i := p__point.y__count_i - by__count_i,
        seen__flag := not p__point.seen__flag,
    };
} end moved__point;

procedure main(void) {
    variable here__point := point {
        x__count_i := 3__count_i,
        y__count_i := 4__count_i,
        seen__flag := false,
    };
    here__point := moved__point(here__point, 5__count_i);
    write_output("{here__point.x__count_i} {here__point.y__count_i}\n");
    start context_seen if here__point.seen__flag {
        write_output("seen\n");
        leave context_seen;
    } end context_seen;
    here__point.x__count_i := 9__count_i;
    write_output("{here__point.x__count_i}\n");
    return;
} end main;
"#,
            own_recipe(),
            "main",
        ),
        (
            "exit_status",
            r#"procedure main__run_status(void) {
    write_output("stopping\n");
    return BROKEN__RUN_STATUS;
} end main__run_status;
"#,
            own_recipe(),
            "main__run_status",
        ),
        (
            "view_stores",
            r#"constant ORIGIN__POINT := point {
    x__count_i := 1__count_i,
    y__count_i := 2__count_i,
    seen__flag := true,
};

procedure main(void) {
    variable xs__count_i[6__count_i] range 0 .. 99__count_i := { all := 5__count_i };
    variable ys__count_i[2__count_i] range 0 .. 99__count_i := { all := 7__count_i };
    variable ps__point[3__count_i] := { all := ORIGIN__POINT };
    variable from__count_i range 0 .. 9__count_i := 1__count_i;
    variable total__count_i range ? := 0;
    xs__count_i[first + from__count_i .. first + 3__count_i] := { all := 9__count_i };
    write_output("{xs__count_i[first]} {xs__count_i[first + 1__count_i]} {xs__count_i[first + 3__count_i]} {xs__count_i[first + 4__count_i]}\n");
    xs__count_i[first + 4__count_i .. last] := ys__count_i;
    write_output("{xs__count_i[last]}\n");
    ps__point[first + 1__count_i].x__count_i := 50__count_i;
    total__count_i := ps__point[first].x__count_i + ps__point[first + 1__count_i].x__count_i + ps__point[last].y__count_i;
    write_output("{total__count_i}\n");
    xs__count_i[first + from__count_i .. last] := ys__count_i;
    write_output("unreached\n");
    return;
} end main;
"#,
            own_recipe(),
            "main",
        ),
        (
            "equality",
            r#"constant A__CAR := car {
    front__wheel_state := wheel_state {
        speed__count_i := 3__count_i,
        slip__count_i := 0,
        brake__flag := false,
    },
    history__count_i := {
        1__count_i,
        2__count_i,
        3__count_i,
    },
    name__text := "abc",
    best__count_i_n := null,
};

procedure show(f__flag) {
    start context_yes if f__flag {
        write_output("yes ");
        leave context_yes;
    } end context_yes;
    start context_no if not f__flag {
        write_output("no ");
        leave context_no;
    } end context_no;
    return;
} end show;

procedure main(void) {
    variable b__car := A__CAR;
    variable t__text[10__count_i] := "abc";
    show(b__car == A__CAR);
    b__car.name__text := "abd";
    show(b__car == A__CAR);
    b__car.name__text := "abc";
    b__car.best__count_i_n := 4__count_i;
    show(b__car != A__CAR);
    b__car.best__count_i_n := null;
    b__car.front__wheel_state.brake__flag := true;
    show(b__car == A__CAR);
    b__car.front__wheel_state.brake__flag := false;
    show(b__car == A__CAR);
    b__car.history__count_i[last] := 9__count_i;
    show(b__car == A__CAR);
    show(t__text == "abc");
    show(t__text != "ab");
    show(t__text == "abd");
    show(b__car.name__text == t__text);
    write_output("\n");
    return;
} end main;
"#,
            crate::tests::types(),
            "main",
        ),
        (
            "conversions",
            r#"function down__minutes_i(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) range -20__minutes_i .. 20__minutes_i {
    return t__seconds_i.round_toward_negative();
} end down__minutes_i;

function up__minutes_i(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) range -20__minutes_i .. 20__minutes_i {
    return t__seconds_i.round_toward_positive();
} end up__minutes_i;

function zero__minutes_i(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) range -20__minutes_i .. 20__minutes_i {
    return t__seconds_i.round_toward_zero();
} end zero__minutes_i;

function away__minutes_i(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) range -20__minutes_i .. 20__minutes_i {
    return t__seconds_i.round_away_from_zero();
} end away__minutes_i;

function even__minutes_i(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) range -20__minutes_i .. 20__minutes_i {
    return t__seconds_i.round_nearest_even();
} end even__minutes_i;

function grow__feet_i(m__metres_i range 0 .. 9_000_000_000_000_000_000__metres_i) range 0 .. 9_223_372_036_854_775_807__feet_i {
    return m__metres_i.round_nearest_even();
} end grow__feet_i;

procedure show(t__seconds_i range -1_000__seconds_i .. 1_000__seconds_i) {
    write_output("{t__seconds_i}: {down__minutes_i(t__seconds_i)} {up__minutes_i(t__seconds_i)} {zero__minutes_i(t__seconds_i)} {away__minutes_i(t__seconds_i)} {even__minutes_i(t__seconds_i)}\n");
    return;
} end show;

procedure main(void) {
    show(-150__seconds_i);
    show(-90__seconds_i);
    show(-61__seconds_i);
    show(-30__seconds_i);
    show(-29__seconds_i);
    show(0__seconds_i);
    show(29__seconds_i);
    show(30__seconds_i);
    show(31__seconds_i);
    show(90__seconds_i);
    show(150__seconds_i);
    show(1_000__seconds_i);
    write_output("{grow__feet_i(1_000__metres_i)}\n");
    write_output("{grow__feet_i(2_000_000_000_000_000_000__metres_i)}\n");
    write_output("{grow__feet_i(3_000_000_000_000_000_000__metres_i)}\n");
    return;
} end main;
"#,
            units_recipe(),
            "main",
        ),
        (
            "fixed_point",
            r#"procedure main(void) {
    variable x__metres_q range ? delta 0.01 := 1.25__metres_q;
    variable y__metres_q range -2.0__metres_q .. 2.0__metres_q delta 0.05 := 0;
    variable e__count_q range ? delta 1/256 := 0.125__count_q;
    write_output("{x__metres_q} {e__count_q}\n");
    x__metres_q := -x__metres_q - 3__metres_q;
    write_output("{x__metres_q}\n");
    y__metres_q := 1.95__metres_q;
    write_output("{y__metres_q}\n");
    y__metres_q := -y__metres_q;
    write_output("{y__metres_q}\n");
    y__metres_q := y__metres_q - 0.1__metres_q;
    write_output("{y__metres_q}\n");
    return;
} end main;
"#,
            units_recipe(),
            "main",
        ),
    ];
    list.into_iter()
        .map(|(n, s, r, e)| {
            let mut p = prog(n, s, r);
            p.entry = e.to_string();
            p
        })
        .collect()
}

#[test]
fn programs_match_the_vm_on_the_cortex_m4() {
    if unicorn().is_none() {
        return;
    }
    let mut programs = stage0_programs();
    programs.extend(own_programs());
    let total = programs.len();
    let (same, unsupported, differs) = compare_all(programs);
    eprintln!(
        "cortex-m4: {same} of {total} programs match the VM; {} not built yet:\n  {}",
        unsupported.len(),
        unsupported.join("\n  ")
    );
    assert!(differs.is_empty(), "{}", differs.join("\n"));
    assert!(same >= 26, "only {same} programs built and matched");
}

/// The disassembly of `code` by Capstone (Thumb, M-class), one
/// instruction a line: `mnemonic operands`.
fn disassemble(code: &[u8]) -> Option<Vec<String>> {
    let py = capstone()?;
    // A folder of each call's own: tests disassemble in parallel.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = scratch(&format!("capstone-{call}"));
    let bin = dir.join("code.bin");
    std::fs::write(&bin, code).unwrap();
    let script = "import sys, capstone\n\
md = capstone.Cs(capstone.CS_ARCH_ARM, capstone.CS_MODE_THUMB | capstone.CS_MODE_MCLASS)\n\
data = open(sys.argv[1], 'rb').read()\n\
n = 0\n\
for i in md.disasm(data, 0):\n\
    print((i.mnemonic + ' ' + i.op_str).strip())\n\
    n += i.size\n\
print('END', n)\n";
    let out = std::process::Command::new(&py[0])
        .args(&py[1..])
        .args(["-c", script])
        .arg(&bin)
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();
    let end = lines.pop()?;
    assert_eq!(
        end,
        format!("END {}", code.len()),
        "Capstone stopped early: {lines:?}"
    );
    Some(lines)
}

/// Every form the encoder writes, as Capstone reads it.
#[test]
fn the_encoder_agrees_with_capstone() {
    let mut a = Asm::new();
    let mut want: Vec<&str> = Vec::new();
    let mut e = |a: &mut Asm, f: &dyn Fn(&mut Asm), text: &'static str| {
        f(a);
        want.push(text);
    };
    e(&mut a, &|a| a.movw(R0, 0x1234), "movw r0, #0x1234");
    e(&mut a, &|a| a.movt(R9, 0xBEEF), "movt sb, #0xbeef");
    e(&mut a, &|a| a.mov(R11, SP), "mov fp, sp");
    e(
        &mut a,
        &|a| a.alu(Alu::Add, true, R0, R0, R2),
        "adds.w r0, r0, r2",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Adc, true, R1, R1, R3),
        "adcs.w r1, r1, r3",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Sub, true, R0, R0, R2),
        "subs.w r0, r0, r2",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Sbc, true, R12, R1, R3),
        "sbcs.w ip, r1, r3",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Eor, false, R5, R1, R3),
        "eor.w r5, r1, r3",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Orr, true, R12, R0, R1),
        "orrs.w ip, r0, r1",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Sub, false, SP, SP, R12),
        "sub.w sp, sp, ip",
    );
    e(
        &mut a,
        &|a| a.alu(Alu::Add, false, SP, R11, R12),
        "add.w sp, fp, ip",
    );
    e(
        &mut a,
        &|a| a.alu_shifted(Alu::Orr, false, R1, R1, R7, Shift::Lsl, 16),
        "orr.w r1, r1, r7, lsl #16",
    );
    e(
        &mut a,
        &|a| a.alu_shifted(Alu::Orr, false, R5, R5, R4, Shift::Lsr, 31),
        "orr.w r5, r5, r4, lsr #31",
    );
    e(
        &mut a,
        &|a| a.alu_imm(Alu::Rsb, true, R0, R0, 0),
        "rsbs.w r0, r0, #0",
    );
    e(
        &mut a,
        &|a| a.alu_imm(Alu::And, false, R0, R4, 15),
        "and r0, r4, #0xf",
    );
    e(
        &mut a,
        &|a| a.alu_imm(Alu::Sub, true, R4, R4, 1),
        "subs.w r4, r4, #1",
    );
    e(&mut a, &|a| a.cmp(R1, R3), "cmp.w r1, r3");
    e(&mut a, &|a| a.cmp_imm(R0, 0), "cmp.w r0, #0");
    e(&mut a, &|a| a.cmn_imm(R12, 1), "cmn.w ip, #1");
    e(&mut a, &|a| a.mvn(R0, R0), "mvn.w r0, r0");
    e(
        &mut a,
        &|a| a.shift_imm(Shift::Lsr, false, R1, R4, 16),
        "lsr.w r1, r4, #0x10",
    );
    e(
        &mut a,
        &|a| a.shift_imm(Shift::Lsl, false, R5, R5, 1),
        "lsl.w r5, r5, #1",
    );
    e(
        &mut a,
        &|a| a.shift_reg(Shift::Lsl, false, R0, R0, R2),
        "lsl.w r0, r0, r2",
    );
    e(&mut a, &|a| a.addw(R1, R4, 32), "addw r1, r4, #0x20");
    e(&mut a, &|a| a.subw(SP, SP, 24), "subw sp, sp, #0x18");
    e(&mut a, &|a| a.mul(R1, R0, R3), "mul r1, r0, r3");
    e(&mut a, &|a| a.mla(R4, R4, R8, R0), "mla r4, r4, r8, r0");
    e(&mut a, &|a| a.umull(R6, R7, R0, R2), "umull r6, r7, r0, r2");
    e(&mut a, &|a| a.udiv(R0, R5, R3), "udiv r0, r5, r3");
    e(&mut a, &|a| a.ldr(R0, R11, 16), "ldr.w r0, [fp, #0x10]");
    e(&mut a, &|a| a.str(R1, SP, 4092), "str.w r1, [sp, #0xffc]");
    e(&mut a, &|a| a.ldr(R2, R10, -8), "ldr r2, [sl, #-0x8]");
    e(
        &mut a,
        &|a| a.mem(true, Size::B, R3, R5, 0),
        "ldrb.w r3, [r5]",
    );
    e(
        &mut a,
        &|a| a.mem(false, Size::H, R0, R1, 2),
        "strh.w r0, [r1, #2]",
    );
    e(
        &mut a,
        &|a| a.mem(true, Size::H, R0, R1, 6),
        "ldrh.w r0, [r1, #6]",
    );
    e(
        &mut a,
        &|a| a.mem_reg(false, Size::B, R3, R12, R2, 0),
        "strb.w r3, [ip, r2]",
    );
    e(
        &mut a,
        &|a| a.push(&[R3, R4, R5, R6, R7, R8, R9, R10, R11, LR]),
        "push.w {r3, r4, r5, r6, r7, r8, sb, sl, fp, lr}",
    );
    e(&mut a, &|a| a.pop(&[R4, PC]), "pop.w {r4, pc}");
    e(&mut a, &|a| a.it(Cond::Eq), "it eq");
    e(&mut a, &|a| a.cmp(R0, R2), "cmpeq.w r0, r2");
    e(&mut a, &|a| a.vmov_to_s(1, R2), "vmov s1, r2");
    e(&mut a, &|a| a.vmov_from_s(R0, 0), "vmov r0, s0");
    e(&mut a, &|a| a.vop(Vop::Add, 0, 0, 1), "vadd.f32 s0, s0, s1");
    e(&mut a, &|a| a.vop(Vop::Sub, 2, 0, 1), "vsub.f32 s2, s0, s1");
    e(&mut a, &|a| a.vop(Vop::Mul, 0, 3, 1), "vmul.f32 s0, s3, s1");
    e(&mut a, &|a| a.vop(Vop::Div, 0, 0, 1), "vdiv.f32 s0, s0, s1");
    e(&mut a, &|a| a.vcmp(0, 1), "vcmp.f32 s0, s1");
    e(&mut a, &|a| a.vsqrt(0, 1), "vsqrt.f32 s0, s1");
    e(&mut a, &|a| a.vmrs_flags(), "vmrs APSR_nzcv, fpscr");
    e(&mut a, &|a| a.bkpt(0xAB), "bkpt #0xab");
    e(&mut a, &|a| a.bx(LR), "bx lr");
    e(&mut a, &|a| a.cpsid_i(), "cpsid i");
    e(&mut a, &|a| a.wfi(), "wfi");
    e(&mut a, &|a| a.dsb(), "dsb sy");
    let code = a.finish().unwrap().code;
    let Some(got) = disassemble(&code) else {
        return;
    };
    let want: Vec<String> = want.iter().map(|s| s.to_string()).collect();
    assert_eq!(got, want);
}

/// Branches: forward and back, conditional and not, and `bl`, at their
/// offsets.
#[test]
fn branches_reach_their_labels() {
    let mut a = Asm::new();
    let (back, fwd) = (a.new_label(), a.new_label());
    a.bind(back);
    a.nop();
    a.bcond(Cond::Ne, fwd);
    a.b(back);
    a.bl(fwd);
    for _ in 0..1000 {
        a.nop();
    }
    a.bind(fwd);
    a.bcond(Cond::Lt, back);
    let code = a.finish().unwrap().code;
    let Some(got) = disassemble(&code) else {
        return;
    };
    let fwd_at = 2 + 4 + 4 + 4 + 2000;
    assert_eq!(got[1], format!("bne.w #{fwd_at:#x}"));
    assert_eq!(got[2], "b.w #0");
    assert_eq!(got[3], format!("bl #{fwd_at:#x}"));
    assert_eq!(got.last().unwrap(), "blt.w #0");
}

/// AAPCS: words in r0 to r3, a double word in an even pair, and the
/// rest on the stack, each aligned.
#[test]
fn arguments_follow_aapcs() {
    use super::gen::tests_api::{assign_text, Item};
    assert_eq!(assign_text(&[Item::W64, Item::W64]), "r0 r2 | 0");
    assert_eq!(assign_text(&[Item::W32, Item::W64]), "r0 r2 | 0");
    assert_eq!(
        assign_text(&[Item::W32, Item::W32, Item::W32, Item::W64]),
        "r0 r1 r2 s0 | 8"
    );
    assert_eq!(
        assign_text(&[Item::W64, Item::W64, Item::W32]),
        "r0 r2 s0 | 8"
    );
    assert_eq!(
        assign_text(&[Item::W32, Item::W64, Item::W32, Item::W64]),
        "r0 r2 s0 s8 | 16"
    );
}

/// What isn't built is refused with L1300, never miscompiled; a binary64
/// float with L1304.
#[test]
fn what_is_not_built_is_refused() {
    let float = "procedure main(void) {
    variable x__metres_f := 1.5__metres_f;
    write_output(\"{x__metres_f:exact}\\n\");
    return;
} end main;
";
    let recipes = [crate::Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\n".into(),
    }];
    let (program, diags) = front(float, &recipes);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:#?}"
    );
    let files = vec![(FILE.to_string(), float.to_string())];
    let d = super::build_program(&program, "main", files, &Layout::default_map())
        .err()
        .expect("a binary64 float is refused");
    assert_eq!(d.code, "L1304", "{d:?}");
    assert!(crate::diag::explain("L1304").is_some());
    let queue = crate::tests::PRIORITY_QUEUE;
    let d = build(queue, "main").err().expect("collections are refused");
    assert_eq!(d.code, "L1300", "{d:?}");
    assert!(crate::diag::explain("L1300").is_some());
}

/// A register access is one load or store of the register's width at
/// its address (LN-561), and what can't be one access is refused.
#[test]
fn device_registers_are_one_access_of_their_width() {
    use super::device;
    let mut a = Asm::new();
    device::read(&mut a, 0x4001_0010, 4, R0);
    device::read(&mut a, 0x4001_0014, 2, R1);
    device::read(&mut a, 0xE000_E010, 1, R2);
    device::write(&mut a, 0x4001_0010, 4, R3);
    device::write(&mut a, 0x4001_0014, 2, R0);
    device::write(&mut a, 0x0000_0020, 1, R1);
    let code = a.finish().unwrap().code;
    assert!(device::refusal(0x4000_0000, 8).is_some());
    assert!(device::refusal(0x1_0000_0000, 4).is_some());
    assert!(device::refusal(0x4000_0000, 2).is_none());
    let Some(got) = disassemble(&code) else {
        return;
    };
    let want = [
        "movw ip, #0x10",
        "movt ip, #0x4001",
        "ldr.w r0, [ip]",
        "movw ip, #0x14",
        "movt ip, #0x4001",
        "ldrh.w r1, [ip]",
        "movw ip, #0xe010",
        "movt ip, #0xe000",
        "ldrb.w r2, [ip]",
        "movw ip, #0x10",
        "movt ip, #0x4001",
        "str.w r3, [ip]",
        "movw ip, #0x14",
        "movt ip, #0x4001",
        "strh.w r0, [ip]",
        "movw ip, #0x20",
        "strb.w r1, [ip]",
    ];
    assert_eq!(got, want);
}

/// A chip's target file gives the memory, and names the core: one this
/// back end doesn't build for is L1302 (LN-2002).
#[test]
fn the_chip_file_gives_the_memory_and_the_core() {
    let chip = |core: &str| {
        format!(
            "chip demo_mcu {{
    core: \"{core}\",
    widest_access__bits: 32,
}}

region flash {{
    start: 0x0800_0000,
    size__kibibytes: 256,
    writable: false,
}}

region sram {{
    start: 0x2000_0000,
    size__kibibytes: 64,
    writable: true,
}}
"
        )
    };
    let (tf, diags) = crate::devices::target::parse(&chip("cortex-m4"));
    assert!(diags.is_empty(), "{diags:#?}");
    let l = super::layout::from_target_file("demo", &tf, crate::span::Span::default()).unwrap();
    assert_eq!((l.flash_base, l.flash_bytes), (0x0800_0000, 256 * 1024));
    assert_eq!((l.ram_base, l.ram_bytes), (0x2000_0000, 64 * 1024));
    let (tf, _) = crate::devices::target::parse(&chip("cortex-m0plus"));
    let d = super::layout::from_target_file("demo", &tf, crate::span::Span::default()).unwrap_err();
    assert_eq!(d.code, "L1302", "{d:?}");
    assert!(crate::diag::explain("L1302").is_some());
}

/// A program larger than the target's RAM is L1301, never an image that
/// overwrites its own stack.
#[test]
fn a_program_too_large_for_the_memory_is_refused() {
    let src = "procedure main(void) {
    variable big__count_i[4_096__count_i] range ? := { all := 0 };
    big__count_i[first + 1__count_i] := 3__count_i;
    write_output(\"{big__count_i[first + 1__count_i]}\\n\");
    return;
} end main;
";
    let (program, diags) = front(src, &[]);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:#?}"
    );
    let mut small = Layout::default_map();
    small.ram_bytes = 16 * 1024;
    let files = vec![(FILE.to_string(), src.to_string())];
    let d = super::build_program(&program, "main", files.clone(), &small)
        .err()
        .expect("32 KiB of array doesn't fit 16 KiB of RAM");
    assert_eq!(d.code, "L1301", "{d:?}");
    assert!(crate::diag::explain("L1301").is_some());
    assert!(super::build_program(&program, "main", files, &Layout::default_map()).is_ok());
}

/// A recursion cycle takes its stated depth plus one of its frames: the
/// stack grows with the depth, and a depth past the RAM is refused.
#[test]
fn a_recursion_takes_its_depth_of_stack() {
    let stack = |depth: &str| {
        let src = crate::tests_recursion::factorial(depth, 3);
        let (program, _) = front(&src, &[]);
        let files = vec![(FILE.to_string(), src.clone())];
        super::build_program(&program, "main", files, &Layout::default_map())
    };
    let (ten, twenty) = (stack("10").unwrap(), stack("20").unwrap());
    let per_call = (twenty.stack_bytes - ten.stack_bytes) / 10;
    assert!(per_call >= 40, "{per_call} bytes a call");
    assert_eq!(ten.stack_bytes % per_call, twenty.stack_bytes % per_call);
    let d = stack("1_000_000")
        .err()
        .expect("a million frames don't fit");
    assert_eq!(d.code, "L1301", "{d:?}");
}

/// A slice of the fuzzer's seeds (the programs `cargo test fuzz` runs on
/// every engine), on the Cortex-M4: each one built must match the VM.
#[test]
fn fuzz_seeds_match_the_vm_on_the_cortex_m4() {
    if unicorn().is_none() {
        return;
    }
    let seeds = std::env::var("LANE_THUMB_FUZZ_SEEDS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(60);
    // As `cargo test fuzz` does: the conditions may be constant, and a
    // store or view the checker finds always outside is repaired first.
    crate::ranges::allow_constant_conditions_here(true);
    // Without binary64 floats and 128-bit numbers, which this target
    // refuses (LN-2004), so more of them build.
    crate::fuzz::gen::small_target_here(true);
    let programs: Vec<Prog> = (0..seeds)
        .map(|seed| {
            let mut g = crate::fuzz::gen::Gen::program(seed);
            for _ in 0..8 {
                let r = recipe(crate::fuzz::oracle::RECIPE_FILE, &g.recipe);
                let (_, diags) = front(&g.render(), &r);
                let errors: Vec<Diagnostic> = diags
                    .into_iter()
                    .filter(|d| d.severity == crate::diag::Severity::Error)
                    .collect();
                let only_ranges = !errors.is_empty()
                    && errors
                        .iter()
                        .all(|d| matches!(d.code, "L0724" | "L0726" | "L0727"));
                if !only_ranges || crate::fuzz::reduce::repair(&mut g, &errors) == 0 {
                    break;
                }
            }
            prog(
                &format!("fuzz{seed}"),
                &g.render(),
                recipe(crate::fuzz::oracle::RECIPE_FILE, &g.recipe),
            )
        })
        .collect();
    let (same, unsupported, differs) = compare_all(programs);
    let rejected = seeds as usize - same - unsupported.len() - differs.len();
    eprintln!(
        "cortex-m4: {same} of {seeds} fuzz programs match the VM; {rejected} the checker rejects (LN-1693); {} not built yet:\n  {}",
        unsupported.len(),
        unsupported.join("\n  ")
    );
    assert!(differs.is_empty(), "{}", differs.join("\n"));
}

/// The unproven checks of a build, as `--checks none` lists them: each
/// one's code, position and whether it is a stop.
fn unproven_of(trace: &crate::native::listing::Trace) -> Vec<(&'static str, u32, u32, bool)> {
    let (list, _) = crate::native::certify::unproven(trace, &[]);
    let mut out: Vec<_> = list
        .iter()
        .map(|u| (u.code, u.span.line, u.span.col, u.stop))
        .collect();
    out.sort();
    out.dedup();
    out
}

/// LN-2009: a proven build of the Cortex-M4 lists the checks x86-64's
/// lists, for every test program both build: the same codes at the same
/// positions, since both compile the IR's kept checks (R100).
#[test]
fn a_proven_build_lists_the_checks_x86_64_lists() {
    let mut programs = stage0_programs();
    programs.extend(own_programs());
    crate::ranges::allow_unshown_here(true);
    let (mut compared, mut differ) = (0, Vec::new());
    for p in &programs {
        let (program, diags) = front(&p.src, &p.recipes);
        if diags
            .iter()
            .any(|d| d.severity == crate::diag::Severity::Error)
        {
            continue;
        }
        let files = vec![(FILE.to_string(), p.src.to_string())];
        let Ok(m4) =
            super::build_program(&program, &p.entry, files.clone(), &Layout::default_map())
        else {
            continue;
        };
        let Ok(x86) = crate::native::codegen::build_files_for(
            &program,
            &p.entry,
            files,
            crate::native::target::Target::WindowsX64,
        ) else {
            continue;
        };
        compared += 1;
        let (a, b) = (unproven_of(&m4.trace), unproven_of(&x86.listing.trace));
        let key = |v: &[(&'static str, u32, u32, bool)]| -> std::collections::BTreeSet<(&'static str, u32, u32)> {
            v.iter().map(|&(c, l, k, _)| (c, l, k)).collect()
        };
        if key(&a) != key(&b) {
            let only_m4: Vec<_> = key(&a).difference(&key(&b)).copied().collect();
            let only_x86: Vec<_> = key(&b).difference(&key(&a)).copied().collect();
            differ.push(format!(
                "{}: only on the Cortex-M4 {only_m4:?}; only on x86-64 {only_x86:?}\n  Cortex-M4: {a:?}\n  x86-64: {b:?}",
                p.name
            ));
        }
    }
    eprintln!("cortex-m4: {compared} programs' unproven checks compared with x86-64's");
    assert!(compared >= 20, "{compared}");
    assert!(differ.is_empty(), "{}", differ.join("\n"));
}

/// LN-2009: `lane build --target cortex-m4 --checks none` writes the
/// image only when no run-time check is left in its code, and otherwise
/// lists each one (L0853) and writes nothing.
#[test]
fn a_proven_build_is_written_only_when_no_check_is_left() {
    let dir = scratch("proven");
    let _ = std::fs::create_dir_all(&dir);
    let run = |name: &str, src: &str| -> (bool, bool) {
        let file = dir.join(format!("{name}.lane"));
        let out = dir.join(format!("{name}.elf"));
        let _ = std::fs::remove_file(&out);
        std::fs::write(&file, src).unwrap();
        let args: Vec<String> = [
            file.display().to_string(),
            "--target".into(),
            "cortex-m4".into(),
            "--main".into(),
            "main".into(),
            "--checks".into(),
            "none".into(),
            "-o".into(),
            out.display().to_string(),
        ]
        .into();
        let code = super::build_command(&args);
        let ok = format!("{code:?}") == format!("{:?}", std::process::ExitCode::SUCCESS);
        (ok, out.exists())
    };
    let clean = "procedure main(void) {
    variable total__count_i range 0 .. 100__count_i := 0;
    start loop_sum if loop_sum.restarts() < 10__count_i {
        total__count_i := total__count_i + 1__count_i;
        restart loop_sum;
    } end loop_sum;
    write_output(\"{total__count_i}\\n\");
    return;
} end main;
";
    assert_eq!(run("clean", clean), (true, true));
    // `n * n` of up to a billion overflows no 64 bits, but the range of
    // the result isn't shown to fit 0 to 100.
    let unproven = "function square__count_i(n__count_i range 0 .. 1_000_000_000__count_i) range 0 .. 100__count_i {
    return n__count_i * n__count_i;
} end square__count_i;
procedure main(void) {
    write_output(\"{square__count_i(3__count_i)}\\n\");
    return;
} end main;
";
    assert_eq!(run("unproven", unproven), (false, false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Programs of the subset grown in round 2 (LN-2000) are built, not
/// refused, and match the VM.
#[test]
fn round_two_programs_are_built_and_match_the_vm() {
    if unicorn().is_none() {
        return;
    }
    let wanted = [
        "text_methods",
        "text_view_long",
        "text_view_past",
        "text_view_empty",
        "gapped_views",
        "path_view_index",
        "path_view_start",
    ];
    let programs: Vec<Prog> = own_programs()
        .into_iter()
        .filter(|p| wanted.contains(&p.name.as_str()))
        .collect();
    assert_eq!(programs.len(), wanted.len());
    let (same, unsupported, differs) = compare_all(programs);
    assert!(differs.is_empty(), "{}", differs.join("\n"));
    assert!(unsupported.is_empty(), "{}", unsupported.join("\n"));
    assert_eq!(same, wanted.len());
}

/// A 256-bit whole number (LN-1940) is refused with L1300, naming its
/// width, as a 128-bit one is (LN-2453).
#[test]
fn a_256_bit_whole_number_is_refused() {
    let src = r#"procedure main(void) {
    variable big__count_i range 0 .. 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i := 1__count_i;
    big__count_i := big__count_i + 1__count_i;
    write_output("{big__count_i}\n");
    return;
} end main;
"#;
    let d = build(src, "main").err().expect("256 bits are refused");
    assert_eq!(d.code, "L1300", "{d:?}");
    assert!(d.message.contains("256-bit"), "{}", d.message);
}
