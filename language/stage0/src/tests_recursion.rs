//! Tests of bounded recursion (R5, LN-065, LN-550): what the checker
//! refuses, what a development build checks when it runs (the same on
//! the VM and natively, `tests::run_in`), the stack native code sizes for
//! it, and what a proven build must prove.

use crate::tests::run_in;

fn codes(src: &str) -> Vec<&'static str> {
    let mut c: Vec<&'static str> = crate::check_source(src).iter().map(|d| d.code).collect();
    c.sort_unstable();
    c
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", std::env::temp_dir())
}

/// The stack a native build of `src` (from `main`) reserves.
fn stack_of(src: &str) -> u64 {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let files = vec![("main.lane".to_string(), src.to_string())];
    crate::native::codegen::build_files_for(
        &program,
        "main",
        files,
        crate::native::target::Target::WindowsX64,
    )
    .unwrap()
    .stack_bytes
}

/// A factorial with a depth of `depth`, called with `n`.
pub(crate) fn factorial(depth: &str, n: u32) -> String {
    format!(
        "constant MAX_DEPTH__COUNT_I := {depth};
constant START__COUNT_I := {n};

function factorial__count_i(n__count_i range 0 to 20) range 1 to 2_432_902_008_176_640_000
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{{
    return 1 if n__count_i == 0;
    return n__count_i * factorial__count_i(n__count_i - 1);
}}

procedure main(void) {{
    constant F__COUNT_I := factorial__count_i(START__COUNT_I);
    write_output(\"{{F__COUNT_I}}\\n\");
    return;
}}
"
    )
}

/// Two functions that call each other: even and odd, by counting down.
pub(crate) const EVEN_ODD: &str = "constant MAX_DEPTH__COUNT_I := 40;
constant SEVEN__COUNT_I := 7;
constant TEN__COUNT_I := 10;

function even__count_i(n__count_i range 0 to 40) range 0 to 1
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 1 if n__count_i == 0;
    return odd__count_i(n__count_i - 1);
}

function odd__count_i(n__count_i range 0 to 40) range 0 to 1
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 0 if n__count_i == 0;
    return even__count_i(n__count_i - 1);
}

procedure main(void) {
    constant A__COUNT_I := even__count_i(SEVEN__COUNT_I);
    constant B__COUNT_I := even__count_i(TEN__COUNT_I);
    constant C__COUNT_I := odd__count_i(SEVEN__COUNT_I);
    write_output(\"{A__COUNT_I} {B__COUNT_I} {C__COUNT_I}\\n\");
    return;
}
";

/// A recursive procedure that writes: the Towers of Hanoi for 3 disks.
pub(crate) const HANOI: &str = "constant DISKS__COUNT_I := 3;

procedure move_tower(n__count_i range 1 to 3, from__character, to__character, via__character)
-- recursion <= DISKS__COUNT_I;
-- decreases n__count_i;
{
    start context_move if n__count_i == 1 {
        write_output(\"{from__character}{to__character} \");
        leave context_move;
    } else {
        move_tower(n__count_i - 1, from__character, via__character, to__character);
        write_output(\"{from__character}{to__character} \");
        move_tower(n__count_i - 1, via__character, to__character, from__character);
        leave context_move;
    } end context_move
    return;
}

procedure main(void) {
    move_tower(DISKS__COUNT_I, \"A\", \"C\", \"B\");
    write_output(\"\\n\");
    return;
}
";

/// Recursion over an array passed down whole, with contracts, and a flag
/// result: a recursive call's result is typed before its routine's body
/// is (natively, from the name and the static type).
pub(crate) const OVER_AN_ARRAY: &str = "constant MAX_DEPTH__COUNT_I := 8;
constant VALUES__COUNT_I[4] := {
    5,
    3,
    8,
    1,
};
constant EIGHT__COUNT_I := 8;
constant NINE__COUNT_I := 9;

function largest__count_i(xs__count_i[] range 0 to 100, at__count_i range 0 to 8) range 0 to 100
-- requires at__count_i <= xs__count_i.length;
-- ensures largest__count_i >= 0;
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases xs__count_i.length - at__count_i;
{
    return 0 if at__count_i >= xs__count_i.length;
    return maximum(xs__count_i[first + at__count_i], largest__count_i(xs__count_i, at__count_i + 1));
}

function holds__flag(xs__count_i[] range 0 to 100, at__count_i range 0 to 8, wanted__count_i range 0 to 100)
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases xs__count_i.length - at__count_i;
{
    return false if at__count_i >= xs__count_i.length;
    return true if xs__count_i[first + at__count_i] == wanted__count_i;
    return holds__flag(xs__count_i, at__count_i + 1, wanted__count_i);
}

procedure main(void) {
    constant L__COUNT_I := largest__count_i(VALUES__COUNT_I, 0);
    write_output(\"{L__COUNT_I}\\n\");
    start context_eight if holds__flag(VALUES__COUNT_I, 0, EIGHT__COUNT_I) {
        write_output(\"8 is there\\n\");
        leave context_eight;
    } else {
        write_output(\"8 isn't there\\n\");
        leave context_eight;
    } end context_eight
    start context_nine if holds__flag(VALUES__COUNT_I, 0, NINE__COUNT_I) {
        write_output(\"9 is there\\n\");
        leave context_nine;
    } else {
        write_output(\"9 isn't there\\n\");
        leave context_nine;
    } end context_nine
    return;
}
";

#[test]
fn recursion_over_an_array_with_contracts_runs() {
    assert_eq!(
        run(OVER_AN_ARRAY).unwrap(),
        "8\n8 is there\n9 isn't there\n"
    );
}

#[test]
fn direct_recursion_runs() {
    assert_eq!(run(&factorial("20", 10)).unwrap(), "3628800\n");
    assert_eq!(run(&factorial("20", 0)).unwrap(), "1\n");
}

#[test]
fn mutual_recursion_runs() {
    assert_eq!(run(EVEN_ODD).unwrap(), "0 1 1\n");
}

#[test]
fn a_recursive_procedure_writes_in_order() {
    assert_eq!(run(HANOI).unwrap(), "AC AB CB AC BA BC AC \n");
}

#[test]
fn a_recursion_deeper_than_its_depth_stops() {
    // 10 calls below the first, with a depth of 9.
    assert_eq!(run(&factorial("9", 10)), Err(vec!["L1041"]));
    // Exactly the depth runs.
    assert_eq!(run(&factorial("10", 10)).unwrap(), "3628800\n");
}

#[test]
fn a_measure_that_doesnt_shrink_stops() {
    // The measure stays the same at the recursive call.
    let src = "constant MAX_DEPTH__COUNT_I := 5;
constant START__COUNT_I := 3;

function steps__count_i(n__count_i range 0 to 9, k__count_i range 0 to 9) range 0 to 9
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 0 if k__count_i == 0;
    return steps__count_i(n__count_i, k__count_i - 1);
}

procedure main(void) {
    constant S__COUNT_I := steps__count_i(START__COUNT_I, START__COUNT_I);
    write_output(\"{S__COUNT_I}\\n\");
    return;
}
";
    assert_eq!(run(src), Err(vec!["L1040"]));
    // A measure below 0 as the routine is called.
    let src = "constant MAX_DEPTH__COUNT_I := 5;
constant START__COUNT_I := 3;
constant TWO__COUNT_I := 2;

function down__count_i(n__count_i range 0 to 9) range 0 to 9
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i - TWO__COUNT_I;
{
    return 0 if n__count_i == 0;
    return down__count_i(n__count_i - 1);
}

procedure main(void) {
    constant D__COUNT_I := down__count_i(START__COUNT_I);
    write_output(\"{D__COUNT_I}\\n\");
    return;
}
";
    assert_eq!(run(src), Err(vec!["L1040"]));
}

#[test]
fn recursion_needs_a_depth_and_a_measure() {
    // Neither line.
    let src = "function f__count_i(n__count_i range 0 to 9) range 0 to 9 {\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1);\n}\n";
    assert_eq!(codes(src), vec!["L0619"]);
    // A measure only, then a depth only.
    let src = "function f__count_i(n__count_i range 0 to 9) range 0 to 9\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1);\n}\n";
    assert_eq!(codes(src), vec!["L0940"]);
    let src = "function f__count_i(n__count_i range 0 to 9) range 0 to 9\n-- recursion <= 9;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1);\n}\n";
    assert_eq!(codes(src), vec!["L0940"]);
    // Every routine of a cycle states them: here one doesn't.
    let src = "function f__count_i(n__count_i range 0 to 9) range 0 to 9\n-- recursion <= 9;\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return g__count_i(n__count_i - 1);\n}\n\nfunction g__count_i(n__count_i range 0 to 9) range 0 to 9 {\n    return f__count_i(n__count_i);\n}\n";
    assert_eq!(codes(src), vec!["L0619"]);
}

#[test]
fn a_cycle_shares_one_depth() {
    let src = EVEN_ODD.replacen(
        "-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases n__count_i;\n{\n    return 0",
        "-- recursion <= 39;\n-- decreases n__count_i;\n{\n    return 0",
        1,
    );
    assert_eq!(codes(&src), vec!["L0941"]);
}

#[test]
fn the_depth_is_a_constant() {
    let src = "function f__count_i(n__count_i range 0 to 9) range 0 to 9\n-- recursion <= n__count_i;\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1);\n}\n";
    assert_eq!(codes(src), vec!["L0908"]);
}

#[test]
fn recursion_lines_on_a_routine_that_doesnt_recurse() {
    let src = "constant MAX_DEPTH__COUNT_I := 8;\n\nfunction depth__count_i(d__count_i range 0 to 8) range 0 to 8\n-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases d__count_i;\n{\n    return d__count_i;\n}\n";
    assert_eq!(codes(src), vec!["L0912"]);
}

#[test]
fn the_stack_holds_the_cycle_at_its_depth() {
    // Native code reserves the stack the deepest recursion needs: a
    // hundred times the depth takes more, by about a frame per call.
    let shallow = stack_of(&factorial("20", 10));
    let deep = stack_of(&factorial("20_000", 10));
    assert!(deep > shallow + 20_000 * 32, "{shallow} {deep}");
}

/// The errors a proven build of `src` (from `main`) reports, by code.
fn proven_codes(src: &str) -> Vec<&'static str> {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:?}"
    );
    let files = vec![("main.lane".to_string(), src.to_string())];
    let lowered = crate::native::proven_program(&program);
    let built = crate::native::codegen::build_files_for(
        &lowered,
        "main",
        files,
        crate::native::target::Target::WindowsX64,
    )
    .unwrap();
    let mut codes: Vec<&'static str> = crate::native::certify_output(&built, &program, "main")
        .map(|(d, _)| d.iter().map(|d| d.code).collect())
        .unwrap_or_default();
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// A countdown a proven build can prove: its measure is at least 0 from
/// its parameter's range, one smaller at the call, and starts at most at
/// the depth.
fn countdown(depth: &str, measure: &str) -> String {
    format!(
        "constant MAX_DEPTH__COUNT_I := {depth};
constant START__COUNT_I := 9;

function down__count_i(n__count_i range 0 to 9, k__count_i range 0 to 9) range 0 to 9
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases {measure};
{{
    return 0 if n__count_i < 1;
    return down__count_i(n__count_i - 1, k__count_i);
}}

procedure main(void) {{
    constant D__COUNT_I := down__count_i(START__COUNT_I, START__COUNT_I);
    write_output(\"{{D__COUNT_I}}\\n\");
    return;
}}
"
    )
}

#[test]
fn a_proven_build_proves_the_measure_and_the_depth() {
    assert_eq!(run(&countdown("9", "n__count_i")).unwrap(), "0\n");
    assert_eq!(
        proven_codes(&countdown("9", "n__count_i")),
        Vec::<&str>::new()
    );
    // A depth below the measure's largest start isn't proved.
    assert_eq!(proven_codes(&countdown("8", "n__count_i")), vec!["L0917"]);
    // Nor a measure that doesn't shrink at the call.
    assert_eq!(proven_codes(&countdown("9", "k__count_i")), vec!["L0917"]);
    // A sum: the parameter that falls counts nine times the other.
    let src = countdown("90", "(n__count_i * START__COUNT_I) + k__count_i");
    assert_eq!(proven_codes(&src), Vec::<&str>::new());
}

#[test]
fn the_ranges_show_each_recursion_line() {
    use crate::ranges::ContractKind::{Depth, Measure};
    let (program, _) = crate::front_end(&countdown("9", "n__count_i"));
    let shown: Vec<(crate::ranges::ContractKind, bool)> = program
        .ranges
        .contracts
        .iter()
        .map(|c| (c.kind, c.proof.is_some()))
        .collect();
    assert!(shown.contains(&(Depth, true)), "{shown:?}");
    assert_eq!(
        shown.iter().filter(|c| **c == (Measure, true)).count(),
        2,
        "{shown:?}"
    );
}
