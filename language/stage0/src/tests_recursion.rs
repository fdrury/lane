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
        "constant MAX_DEPTH__COUNT_I := {depth}__count_i;
constant START__COUNT_I := {n}__count_i;

function factorial__count_i(n__count_i range 0 .. 20__count_i) range 1__count_i .. 2_432_902_008_176_640_000__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{{
    return 1__count_i if n__count_i == 0;
    return n__count_i * factorial__count_i(n__count_i - 1__count_i);
}} end factorial__count_i;

procedure main(void) {{
    constant F__COUNT_I := factorial__count_i(START__COUNT_I);
    write_output(\"{{F__COUNT_I}}\\n\");
    return;
}} end main;
"
    )
}

/// Two functions that call each other: even and odd, by counting down.
pub(crate) const EVEN_ODD: &str = "constant MAX_DEPTH__COUNT_I := 40__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant TEN__COUNT_I := 10__count_i;

function even__count_i(n__count_i range 0 .. 40__count_i) range 0 .. 1__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 1__count_i if n__count_i == 0;
    return odd__count_i(n__count_i - 1__count_i);
} end even__count_i;

function odd__count_i(n__count_i range 0 .. 40__count_i) range 0 .. 1__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 0 if n__count_i == 0;
    return even__count_i(n__count_i - 1__count_i);
} end odd__count_i;

procedure main(void) {
    constant A__COUNT_I := even__count_i(SEVEN__COUNT_I);
    constant B__COUNT_I := even__count_i(TEN__COUNT_I);
    constant C__COUNT_I := odd__count_i(SEVEN__COUNT_I);
    write_output(\"{A__COUNT_I} {B__COUNT_I} {C__COUNT_I}\\n\");
    return;
} end main;
";

/// A recursive procedure that writes: the Towers of Hanoi for 3 disks.
pub(crate) const HANOI: &str = "constant DISKS__COUNT_I := 3__count_i;

procedure move_tower(n__count_i range 1__count_i .. 3__count_i, from__character, to__character, via__character)
-- recursion <= DISKS__COUNT_I;
-- decreases n__count_i;
{
    start context_move if n__count_i == 1__count_i {
        write_output(\"{from__character}{to__character} \");
        leave context_move;
    } else {
        move_tower(n__count_i - 1__count_i, from__character, via__character, to__character);
        write_output(\"{from__character}{to__character} \");
        move_tower(n__count_i - 1__count_i, via__character, to__character, from__character);
        leave context_move;
    } end context_move;
    return;
} end move_tower;

procedure main(void) {
    move_tower(DISKS__COUNT_I, \"A\", \"C\", \"B\");
    write_output(\"\\n\");
    return;
} end main;
";

/// Recursion over an array passed down whole, with contracts, and a flag
/// result: a recursive call's result is typed before its routine's body
/// is (natively, from the name and the static type).
pub(crate) const OVER_AN_ARRAY: &str = "constant MAX_DEPTH__COUNT_I := 8__count_i;
constant VALUES__COUNT_I[4__count_i] := {
    5__count_i,
    3__count_i,
    8__count_i,
    1__count_i,
};
constant EIGHT__COUNT_I := 8__count_i;
constant NINE__COUNT_I := 9__count_i;

function largest__count_i(xs__count_i[] range 0 .. 100__count_i, at__count_i range 0 .. 8__count_i) range 0 .. 100__count_i
-- requires at__count_i <= xs__count_i.capacity();
-- ensures largest__count_i >= 0;
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases xs__count_i.capacity() - at__count_i;
{
    return 0 if at__count_i >= xs__count_i.capacity();
    return maximum(xs__count_i[first + at__count_i], largest__count_i(xs__count_i, at__count_i + 1__count_i));
} end largest__count_i;

function holds__flag(xs__count_i[] range 0 .. 100__count_i, at__count_i range 0 .. 8__count_i, wanted__count_i range 0 .. 100__count_i)
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases xs__count_i.capacity() - at__count_i;
{
    return false if at__count_i >= xs__count_i.capacity();
    return true if xs__count_i[first + at__count_i] == wanted__count_i;
    return holds__flag(xs__count_i, at__count_i + 1__count_i, wanted__count_i);
} end holds__flag;

procedure main(void) {
    constant L__COUNT_I := largest__count_i(VALUES__COUNT_I, 0);
    write_output(\"{L__COUNT_I}\\n\");
    start context_eight if holds__flag(VALUES__COUNT_I, 0, EIGHT__COUNT_I) {
        write_output(\"8 is there\\n\");
        leave context_eight;
    } else {
        write_output(\"8 isn't there\\n\");
        leave context_eight;
    } end context_eight;
    start context_nine if holds__flag(VALUES__COUNT_I, 0, NINE__COUNT_I) {
        write_output(\"9 is there\\n\");
        leave context_nine;
    } else {
        write_output(\"9 isn't there\\n\");
        leave context_nine;
    } end context_nine;
    return;
} end main;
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
    let src = "constant MAX_DEPTH__COUNT_I := 5__count_i;
constant START__COUNT_I := 3__count_i;

function steps__count_i(n__count_i range 0 .. 9__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return 0 if k__count_i == 0;
    return steps__count_i(n__count_i, k__count_i - 1__count_i);
} end steps__count_i;

procedure main(void) {
    constant S__COUNT_I := steps__count_i(START__COUNT_I, START__COUNT_I);
    write_output(\"{S__COUNT_I}\\n\");
    return;
} end main;
";
    assert_eq!(run(src), Err(vec!["L1040"]));
    // A measure below 0 as the routine is called.
    let src = "constant MAX_DEPTH__COUNT_I := 5__count_i;
constant START__COUNT_I := 3__count_i;
constant TWO__COUNT_I := 2__count_i;

function down__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i - TWO__COUNT_I;
{
    return 0 if n__count_i == 0;
    return down__count_i(n__count_i - 1__count_i);
} end down__count_i;

procedure main(void) {
    constant D__COUNT_I := down__count_i(START__COUNT_I);
    write_output(\"{D__COUNT_I}\\n\");
    return;
} end main;
";
    assert_eq!(run(src), Err(vec!["L1040"]));
}

#[test]
fn recursion_needs_a_depth_and_a_measure() {
    // Neither line.
    let src = "function f__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1__count_i);\n} end f__count_i;\n";
    assert_eq!(codes(src), vec!["L0619"]);
    // A measure only, then a depth only.
    let src = "function f__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1__count_i);\n} end f__count_i;\n";
    assert_eq!(codes(src), vec!["L0940"]);
    let src = "function f__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- recursion <= 9__count_i;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1__count_i);\n} end f__count_i;\n";
    assert_eq!(codes(src), vec!["L0940"]);
    // Every routine of a cycle states them: here one doesn't.
    let src = "function f__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- recursion <= 9__count_i;\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return g__count_i(n__count_i - 1__count_i);\n} end f__count_i;\n\nfunction g__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {\n    return f__count_i(n__count_i);\n} end g__count_i;\n";
    assert_eq!(codes(src), vec!["L0619"]);
}

#[test]
fn a_cycle_shares_one_depth() {
    let src = EVEN_ODD.replacen(
        "-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases n__count_i;\n{\n    return 0",
        "-- recursion <= 39__count_i;\n-- decreases n__count_i;\n{\n    return 0",
        1,
    );
    assert_eq!(codes(&src), vec!["L0941"]);
}

#[test]
fn the_depth_is_a_constant() {
    let src = "function f__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n-- recursion <= n__count_i;\n-- decreases n__count_i;\n{\n    return 0 if n__count_i == 0;\n    return f__count_i(n__count_i - 1__count_i);\n} end f__count_i;\n";
    assert_eq!(codes(src), vec!["L0908"]);
}

#[test]
fn recursion_lines_on_a_routine_that_doesnt_recurse() {
    let src = "constant MAX_DEPTH__COUNT_I := 8__count_i;\n\nfunction depth__count_i(d__count_i range 0 .. 8__count_i) range 0 .. 8__count_i\n-- recursion <= MAX_DEPTH__COUNT_I;\n-- decreases d__count_i;\n{\n    return d__count_i;\n} end depth__count_i;\n";
    assert_eq!(codes(src), vec!["L0912"]);
}

#[test]
fn nothing_calls_the_main_procedure() {
    // LN-1330: the main procedure in a declared cycle checked clean and
    // stopped only when it ran (L1040). A call to it is L0640, before it
    // runs, on the VM and natively.
    let cycle = "constant MAX_DEPTH__COUNT_I := 5__count_i;
constant START__COUNT_I := 3__count_i;

procedure helper(n__count_i range 0 .. 9__count_i)
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    main();
    return;
} end helper;

procedure main(void)
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases START__COUNT_I;
{
    helper(START__COUNT_I);
    return;
} end main;
";
    assert_eq!(run(cycle), Err(vec!["L0640"]));
    // Another procedure may be called; started at that procedure, the
    // same program is refused, since `main` calls it: whichever procedure
    // a run starts at is the one nothing may call.
    let direct = "procedure again(void) {
    write_output(\"again\\n\");
    return;
} end again;

procedure main(void) {
    again();
    return;
} end main;
";
    assert_eq!(run(direct).unwrap(), "again\n");
    assert_eq!(
        run_in(&[], direct, "again", std::env::temp_dir()),
        Err(vec!["L0640"])
    );
    let (program, _) = crate::front_end(direct);
    let calls = crate::start::calls_to(&program, "again");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].code, "L0640");
    assert!(
        calls[0].message.contains("`main` calls `again`"),
        "{}",
        calls[0].message
    );
}

#[test]
fn the_main_procedures_locals_are_static_memory() {
    // LN-1125: nothing calls the main procedure, so native code keeps its
    // locals in static memory: a 16 MiB array in it costs no stack, and
    // the same array in a procedure it calls does.
    let src = |body_in_main: bool| {
        let table =
            "    variable cells__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := 7__count_i };
    constant LAST__COUNT_I := cells__count_i[last];
    write_output(\"{LAST__COUNT_I}\\n\");
";
        let (main, fill) = if body_in_main {
            (table.to_string(), "    return;\n".to_string())
        } else {
            ("    fill();\n".to_string(), format!("{table}    return;\n"))
        };
        format!(
            "constant SIZE__COUNT_I := 2_097_152__count_i;

procedure fill(void) {{
{fill}}} end fill;

procedure main(void) {{
{main}    return;
}} end main;
"
        )
    };
    let static_stack = stack_of(&src(true));
    let frame_stack = stack_of(&src(false));
    assert!(static_stack < 1 << 20, "{static_stack}");
    assert!(frame_stack > 16 << 20, "{frame_stack}");
    assert_eq!(run(&src(true)).unwrap(), "7\n");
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
        "constant MAX_DEPTH__COUNT_I := {depth}__count_i;
constant START__COUNT_I := 9__count_i;

function down__count_i(n__count_i range 0 .. 9__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases {measure};
{{
    return 0 if n__count_i < 1__count_i;
    return down__count_i(n__count_i - 1__count_i, k__count_i);
}} end down__count_i;

procedure main(void) {{
    constant D__COUNT_I := down__count_i(START__COUNT_I, START__COUNT_I);
    write_output(\"{{D__COUNT_I}}\\n\");
    return;
}} end main;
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

/// Ackermann's function, whose calls make `(m, n)` smaller in order
/// (LN-773): `m` falls, or `m` stays and `n` falls.
fn ackermann(depth: &str, measure: &str) -> String {
    format!(
        "constant M_LIMIT__COUNT_I := 3__count_i;
constant VALUE_LIMIT__COUNT_I := 1_000__count_i;
constant MAX_DEPTH__COUNT_I := {depth}__count_i;

function ackermann__count_i(m__count_i range 0 .. M_LIMIT__COUNT_I,
        n__count_i range 0 .. VALUE_LIMIT__COUNT_I) range 0 .. VALUE_LIMIT__COUNT_I
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases {measure};
{{
    return n__count_i + 1__count_i if m__count_i < 1__count_i;
    return ackermann__count_i(m__count_i - 1__count_i, 1__count_i) if n__count_i < 1__count_i;
    return ackermann__count_i(m__count_i - 1__count_i, ackermann__count_i(m__count_i, n__count_i - 1__count_i));
}} end ackermann__count_i;

procedure main(void) {{
    constant A__COUNT_I := ackermann__count_i(2__count_i, 3__count_i);
    constant B__COUNT_I := ackermann__count_i(3__count_i, 3__count_i);
    write_output(\"{{A__COUNT_I}} {{B__COUNT_I}}\\n\");
    return;
}} end main;
"
    )
}

/// LN-773: a list of measures, compared in order, on every engine: each
/// call checked as it enters, and one that isn't smaller in order stops.
#[test]
fn a_list_of_measures_is_compared_in_order() {
    let src = ackermann("4_003", "m__count_i, n__count_i");
    assert_eq!(codes(&src), Vec::<&str>::new());
    assert_eq!(run(&src).unwrap(), "9 61\n");
    // In the other order, `(n, m)` grows at `A(m - 1, 1)`, called when
    // `n` is 0.
    assert_eq!(
        run(&ackermann("4_003", "n__count_i, m__count_i")).unwrap_err(),
        vec!["L1040"]
    );
    // A list whose items stay equal isn't smaller.
    let same = "constant MAX_DEPTH__COUNT_I := 5__count_i;

function spin__count_i(n__count_i range 0 .. 5__count_i, k__count_i range 0 .. 5__count_i) range 0 .. 5__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i, k__count_i;
{
    return 0 if n__count_i < 1__count_i;
    return spin__count_i(n__count_i, k__count_i);
} end spin__count_i;

procedure main(void) {
    constant S__COUNT_I := spin__count_i(1__count_i, 1__count_i);
    write_output(\"{S__COUNT_I}\\n\");
    return;
} end main;
";
    assert_eq!(run(same).unwrap_err(), vec!["L1040"]);
    // Each item is at least 0.
    let below = same
        .replace(
            "k__count_i range 0 .. 5__count_i",
            "k__count_i range -1__count_i .. 5__count_i",
        )
        .replace(
            "spin__count_i(1__count_i, 1__count_i);",
            "spin__count_i(1__count_i, -1__count_i);",
        );
    assert_eq!(run(&below).unwrap_err(), vec!["L1040"]);
}

/// Routines that call each other state as many measures (L0999), and a
/// second `-- decreases` line is still one too many (L0218).
#[test]
fn a_cycle_states_measures_of_one_length() {
    let src = "constant MAX_DEPTH__COUNT_I := 9__count_i;

function ping__count_i(n__count_i range 0 .. 9__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i, k__count_i;
{
    return 0 if n__count_i < 1__count_i;
    return pong__count_i(n__count_i - 1__count_i);
} end ping__count_i;

function pong__count_i(n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i;
{
    return ping__count_i(n__count_i, 0);
} end pong__count_i;

procedure main(void) {
    constant P__COUNT_I := ping__count_i(3__count_i, 3__count_i);
    write_output(\"{P__COUNT_I}\\n\");
    return;
} end main;
";
    assert_eq!(codes(src), vec!["L0999"]);
    let twice = ackermann("4_003", "m__count_i;\n-- decreases n__count_i");
    assert_eq!(codes(&twice), vec!["L0218"]);
    // A loop's measure is one whole number.
    let looped = "procedure main(void) {
    variable n__count_i range 0 .. 9__count_i := 9__count_i;
    start loop_down if n__count_i > 0 {
        -- decreases n__count_i, n__count_i;
        n__count_i := n__count_i - 1__count_i;
        restart loop_down;
    } end loop_down;
    return;
} end main;
";
    assert!(!codes(looped).is_empty());
}

/// A proven build proves each item at least 0 and the list smaller in
/// order at every call, and the depth from the lists below the largest
/// start (LN-989): `(3 + 1) * (1000 + 1) - 1` = 4,003 for Ackermann's
/// `(m, n)`, so a depth of 4,003 is proved and 4,002 is not.
#[test]
fn a_proven_build_proves_a_list_smaller_in_order() {
    use crate::ranges::ContractKind::{Depth, Measure};
    let src = ackermann("4_003", "m__count_i, n__count_i");
    let (program, _) = crate::front_end(&src);
    let shown: Vec<(crate::ranges::ContractKind, bool, String)> = program
        .ranges
        .contracts
        .iter()
        .map(|c| {
            (
                c.kind,
                c.proof.is_some(),
                c.proof.clone().unwrap_or(c.why.clone()),
            )
        })
        .collect();
    // Two items at least 0, three calls smaller in order.
    assert_eq!(
        shown
            .iter()
            .filter(|c| (c.0, c.1) == (Measure, true))
            .count(),
        5,
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|c| c.2.contains("this routine's `m__count_i` less the callee's `m__count_i`, with the arguments put in, is 0; this routine's `n__count_i` less the callee's `n__count_i`, with the arguments put in, is 1")),
        "{shown:?}"
    );
    assert!(
        shown.iter().any(|c| c.0 == Depth
            && c.1
            && c.2 == "the measures are at most (3, 1000) at any call, so at most 4 * 1001 - 1 lists lie below the largest start: at most 4003 calls run below the first, within 4003"),
        "{shown:?}"
    );
    // Ackermann's arguments stay in range only by checks a proven build
    // can't show (L0853), but its depth is shown.
    assert!(!proven_codes(&src).contains(&"L0917"));
    // One fewer is not shown, and a proven build refuses it.
    let short = ackermann("4_002", "m__count_i, n__count_i");
    let (program, _) = crate::front_end(&short);
    assert!(
        program.ranges.contracts.iter().any(|c| c.kind == Depth
            && c.proof.is_none()
            && c.why
                .contains("a chain of 4003 calls below the first fits them, more than 4002")),
        "{:?}",
        program.ranges.contracts
    );
    assert!(proven_codes(&short).contains(&"L0917"));
    // An item with no upper bound leaves the depth unshown.
    let open = ackermann("4_003", "m__count_i, n__count_i").replace(
        "n__count_i range 0 .. VALUE_LIMIT__COUNT_I) range 0 .. VALUE_LIMIT__COUNT_I",
        "n__count_i range ?) range 0 .. VALUE_LIMIT__COUNT_I",
    );
    let (program, _) = crate::front_end(&open);
    assert!(
        !program
            .ranges
            .contracts
            .iter()
            .any(|c| c.kind == Depth && c.proof.is_some()),
        "{:?}",
        program.ranges.contracts
    );
}

/// LN-989 across a cycle of two routines: each item's bound is the
/// largest at the entry of either routine.
#[test]
fn a_cycle_of_lists_takes_each_items_largest_anywhere() {
    use crate::ranges::ContractKind::Depth;
    let src = "constant MAX_DEPTH__COUNT_I := 59__count_i;
constant RESTART__COUNT_I := 5__count_i;

function ping__count_i(n__count_i range 0 .. 4__count_i, k__count_i range 0 .. 9__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i, k__count_i;
{
    return 0 if n__count_i < 1__count_i;
    return pong__count_i(n__count_i - 1__count_i, RESTART__COUNT_I);
} end ping__count_i;

function pong__count_i(n__count_i range 0 .. 4__count_i, k__count_i range 0 .. 11__count_i) range 0 .. 9__count_i
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases n__count_i, k__count_i;
{
    return 0 if n__count_i < 1__count_i;
    return ping__count_i(n__count_i - 1__count_i, k__count_i) if k__count_i < 1__count_i;
    return pong__count_i(n__count_i, k__count_i - 1__count_i);
} end pong__count_i;

procedure main(void) {
    constant P__COUNT_I := ping__count_i(3__count_i, 3__count_i);
    write_output(\"{P__COUNT_I}\\n\");
    return;
} end main;
";
    let (program, _) = crate::front_end(src);
    let depth: Vec<&crate::ranges::ContractEntry> = program
        .ranges
        .contracts
        .iter()
        .filter(|c| c.kind == Depth)
        .collect();
    // (4 + 1) * (11 + 1) - 1 = 59.
    assert!(
        depth.iter().any(|c| c.proof.as_deref() == Some("the measures are at most (4, 11) at any call, so at most 5 * 12 - 1 lists lie below the largest start: at most 59 calls run below the first, within 59")),
        "{depth:?}"
    );
    assert_eq!(run(src).unwrap(), "0\n");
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
