//! Tests of views on every array (R84, LN-250): blocks, columns, and rows
//! of more dimensions, read and written in place, with the same output
//! and errors on both engines (the native back end runs these programs
//! too, on Windows and Linux, in `native/differential.rs`), and what the
//! checker, the units, and the ranges say about them.

use crate::tests::{main_with, run_in};
use crate::Recipe;

fn codes_with(src: &str, recipes: &[Recipe]) -> Vec<&'static str> {
    crate::front_end_with(src, recipes)
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

fn codes(src: &str) -> Vec<&'static str> {
    codes_with(src, &[])
}

/// Run on both engines and give the errors with their messages and lines.
fn errors(src: &str) -> Vec<(&'static str, String, u32)> {
    let go = |engine| {
        let mut out = Vec::new();
        let r = crate::run_program(engine, src, &[], "main", ".".into(), &mut out);
        r.err()
            .unwrap_or_default()
            .iter()
            .map(|d| (d.code, d.message.clone(), d.span.line))
            .collect::<Vec<_>>()
    };
    let vm = go(crate::Engine::Vm);
    assert_eq!(vm, go(crate::Engine::Tree), "VM and tree-walker disagree");
    vm
}

/// Blocks, columns, and rows of two and three dimensions: printed, passed
/// to parameters of as many dimensions, looped over row by row, copied,
/// compared, and assigned to (a fill, an array, a list, and a view of the
/// same array that overlaps it).
pub(crate) const BLOCK_VIEWS: &str = r#"constant HEIGHT__COUNT_I := 4;
constant WIDTH__COUNT_I := 6;
constant TOP__COUNT_I := 1;
constant LEFT__COUNT_I := 2;
constant ROWS__COUNT_I := 2;
constant COLUMNS__COUNT_I := 3;
constant TENS__COUNT_I := 10;
constant SEVEN__COUNT_I := 7;
constant FIVE__COUNT_I := 5;
constant NINE__COUNT_I := 9;
constant LINES__COUNT_I := 3;
constant LINE_LENGTH__COUNT_I := 4;
constant DEPTH__COUNT_I := 2;

function total__count_i(block__count_i[][] range -1000 to 1000) range -1_000_000 to 1_000_000 {
    variable sum__count_i range -1_000_000 to 1_000_000 := 0;
    start context_rows for row__count_i in block__count_i {
        start context_cells for cell__count_i in row__count_i {
            sum__count_i += cell__count_i;
            restart context_cells;
        } end context_cells
        restart context_rows;
    } end context_rows
    return sum__count_i;
}

// A view of a parameter that may itself be a view, passed on.
function inner_total__count_i(block__count_i[][] range -1000 to 1000) range -1_000_000 to 1_000_000 {
    return total__count_i(block__count_i[first + 1 for 1][first + 1 for all]) + block__count_i[last][last];
}

function line_total__count_i(line__count_i[] range -1000 to 1000) range -1_000_000 to 1_000_000 {
    variable sum__count_i range -1_000_000 to 1_000_000 := 0;
    start context_cells for cell__count_i in line__count_i {
        sum__count_i += cell__count_i;
        restart context_cells;
    } end context_cells
    return sum__count_i + line__count_i[last];
}

procedure main(void) {
    variable grid__count_i[HEIGHT__COUNT_I][WIDTH__COUNT_I] range 0 to 100 := { all 0 };
    variable block__count_i[ROWS__COUNT_I][COLUMNS__COUNT_I] range 0 to 100;
    variable column__count_i[HEIGHT__COUNT_I] range 0 to 100;
    variable lines__text[LINES__COUNT_I][LINE_LENGTH__COUNT_I] := {
        "abc",
        "def",
        "ghi",
    };
    variable cube__count_i[DEPTH__COUNT_I][LINES__COUNT_I][LINE_LENGTH__COUNT_I] range 0 to 100 := { all 1 };
    start context_y if context_y.restarts() < HEIGHT__COUNT_I {
        start context_x if context_x.restarts() < WIDTH__COUNT_I {
            grid__count_i[first + context_y.restarts()][first + context_x.restarts()] := (context_y.restarts() * TENS__COUNT_I) + context_x.restarts();
            restart context_x;
        } end context_x
        restart context_y;
    } end context_y
    print(grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I]);
    print(grid__count_i[all][first + LEFT__COUNT_I]);
    print(grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I]);
    print(total__count_i(grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I]));
    print(total__count_i(grid__count_i));
    print(inner_total__count_i(grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I]));
    print(inner_total__count_i(grid__count_i));
    print(line_total__count_i(grid__count_i[all][first + LEFT__COUNT_I]));
    print(line_total__count_i(grid__count_i[first + 1][first + 1 for ROWS__COUNT_I]));
    block__count_i := grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I];
    print(block__count_i);
    print(block__count_i == grid__count_i[first + TOP__COUNT_I for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I]);
    print(block__count_i == grid__count_i[first for ROWS__COUNT_I][first for COLUMNS__COUNT_I]);
    grid__count_i[first for ROWS__COUNT_I][first + LEFT__COUNT_I for COLUMNS__COUNT_I] := { all SEVEN__COUNT_I };
    print(grid__count_i);
    grid__count_i[first + ROWS__COUNT_I for ROWS__COUNT_I][first for COLUMNS__COUNT_I] := block__count_i;
    print(grid__count_i);
    grid__count_i[all][last] := { all FIVE__COUNT_I };
    print(grid__count_i);
    grid__count_i[first + 1 for ROWS__COUNT_I][first + 1 for COLUMNS__COUNT_I] := grid__count_i[first for ROWS__COUNT_I][first for COLUMNS__COUNT_I];
    print(grid__count_i);
    start context_rows for row__count_i in grid__count_i[first + 1 for ROWS__COUNT_I][first + LINES__COUNT_I for ROWS__COUNT_I] {
        print(row__count_i);
        restart context_rows;
    } end context_rows
    column__count_i := grid__count_i[all][first + 1];
    print(column__count_i);
    grid__count_i[all][first] := {
        1,
        TENS__COUNT_I,
        SEVEN__COUNT_I,
        FIVE__COUNT_I,
    };
    print(grid__count_i[all][first]);
    print(lines__text[all][first + 1]);
    print(lines__text[all][first + 1] == "beh");
    print(lines__text[first + 1 for ROWS__COUNT_I][first + 1 for ROWS__COUNT_I]);
    print(lines__text[all][last]);
    start context_letters for letter__character in lines__text[all][last - 1] {
        print(letter__character);
        restart context_letters;
    } end context_letters
    cube__count_i[first + 1][all][first + ROWS__COUNT_I] := { all NINE__COUNT_I };
    print(cube__count_i);
    print(total__count_i(cube__count_i[all][first + 1][first + 1 for LINES__COUNT_I]));
    print(cube__count_i[all][first + ROWS__COUNT_I][first + ROWS__COUNT_I]);
    print(cube__count_i[first + 1][first for ROWS__COUNT_I][first + ROWS__COUNT_I for ROWS__COUNT_I] == cube__count_i[first][first for ROWS__COUNT_I][first + ROWS__COUNT_I for ROWS__COUNT_I]);
    return;
}
"#;

pub(crate) const BLOCK_VIEWS_OUTPUT: &str = "{{12, 13, 14}, {22, 23, 24}}
{2, 12, 22, 32}
{{10, 11, 12, 13, 14, 15}, {20, 21, 22, 23, 24, 25}}
108
420
71
100
100
35
{{12, 13, 14}, {22, 23, 24}}
true
false
{{0, 1, 7, 7, 7, 5}, {10, 11, 7, 7, 7, 15}, {20, 21, 22, 23, 24, 25}, {30, 31, 32, 33, 34, 35}}
{{0, 1, 7, 7, 7, 5}, {10, 11, 7, 7, 7, 15}, {12, 13, 14, 23, 24, 25}, {22, 23, 24, 33, 34, 35}}
{{0, 1, 7, 7, 7, 5}, {10, 11, 7, 7, 7, 5}, {12, 13, 14, 23, 24, 5}, {22, 23, 24, 33, 34, 5}}
{{0, 1, 7, 7, 7, 5}, {10, 0, 1, 7, 7, 5}, {12, 10, 11, 7, 24, 5}, {22, 23, 24, 33, 34, 5}}
{7, 7}
{7, 24}
{1, 0, 10, 23}
{1, 10, 7, 5}
beh
true
{ef, hi}

c
f
i
{{{1, 1, 1, 1}, {1, 1, 1, 1}, {1, 1, 1, 1}}, {{1, 1, 9, 1}, {1, 1, 9, 1}, {1, 1, 9, 1}}}
14
{1, 9}
false
";

/// Views whose brackets leave their dimensions (L1001, line 3), with the
/// message each engine gives.
pub(crate) fn block_views_out_of_bounds() -> Vec<(String, &'static str)> {
    [
        (
            "[first + LATE__COUNT_I for PAIR__COUNT_I][first for PAIR__COUNT_I]",
            "constant LATE__COUNT_I := 3;\nconstant PAIR__COUNT_I := 2;\n",
            "the view [3 for 2] goes past the end of an array of 4",
        ),
        (
            "[first for PAIR__COUNT_I][first + LATE__COUNT_I for all]",
            "constant LATE__COUNT_I := 7;\nconstant PAIR__COUNT_I := 2;\n",
            "a view starts at 7, outside 0..6",
        ),
        (
            "[all][first + LATE__COUNT_I]",
            "constant LATE__COUNT_I := 6;\n",
            "index 6 is outside 0..5",
        ),
        (
            "[first + 1 for PAIR__COUNT_I][first + 1 for LATE__COUNT_I]",
            "constant LATE__COUNT_I := 6;\nconstant PAIR__COUNT_I := 2;\n",
            "the view [1 for 6] goes past the end of an array of 6",
        ),
    ]
    .iter()
    .map(|(view, names, message)| {
        let body = format!(
            "    variable grid__count_i[4][6] range ? := {{ all 1 }};\n    print(grid__count_i{view});\n"
        );
        (format!("{}{names}", main_with(&body)), *message)
    })
    .collect()
}

/// A view assigned to with another length (L1011, line 4).
pub(crate) const BLOCK_VIEW_WRONG_SHAPE: &str = "procedure main(void) {
    variable grid__count_i[4][6] range ? := { all 1 };
    variable row__count_i[3] range ? := { all 0 };
    grid__count_i[all][first + 1] := row__count_i;
    return;
}
";

/// A program storing into a view of a `range 0 to 100` grid with `body`
/// (on lines 8 and after), then printing the grid.
pub(crate) fn view_store(body: &str) -> String {
    main_with(&format!(
        "    constant PAIR__COUNT_I := 2;\n    constant HUGE__COUNT_I := 500;\n    constant SEVEN__COUNT_I := 7;\n    variable grid__count_i[2][3] range 0 to 100 := {{ all 1 }};\n    variable wide__count_i[2][2] range 0 to 1000 := {{ all 1 }};\n    variable n__count_i range 0 to 1000 := SEVEN__COUNT_I;\n{body}    print(grid__count_i);\n"
    ))
}

#[test]
fn block_views_run_on_both_engines() {
    assert_eq!(
        run_in(&[], BLOCK_VIEWS, "main", ".".into()),
        Ok(BLOCK_VIEWS_OUTPUT.to_string())
    );
}

#[test]
fn block_view_bounds_are_checked_when_made() {
    for (src, message) in block_views_out_of_bounds() {
        assert_eq!(
            errors(&src),
            vec![("L1001", message.to_string(), 3)],
            "{src}"
        );
    }
    assert_eq!(
        errors(BLOCK_VIEW_WRONG_SHAPE),
        vec![(
            "L1011",
            "cannot store 3 items into an array of 4".to_string(),
            4
        )]
    );
}

#[test]
fn block_views_are_checked() {
    let check = |body: &str| {
        codes(&main_with(&format!(
            "    variable grid__count_i[4][6] range ? := {{ all 1 }};\n    variable cube__count_i[2][3][4] range ? := {{ all 1 }};\n{body}"
        )))
    };
    // One bracket per dimension, at most.
    assert_eq!(
        check("    print(grid__count_i[first for 1][first][first]);\n"),
        vec!["L0609"]
    );
    // A row is an index; `[all]` last says nothing more.
    assert_eq!(
        check("    print(grid__count_i[first + 1][all]);\n"),
        vec!["L0823"]
    );
    assert_eq!(
        check("    print(cube__count_i[first for 1][all]);\n"),
        vec!["L0823"]
    );
    // `[all]` before another bracket is a whole dimension (LN-254).
    assert_eq!(
        check("    print(cube__count_i[all][first + 1][first]);\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        check("    print(cube__count_i[first + 1][all][first + 1]);\n"),
        Vec::<&str>::new()
    );
    // `[first for all]` is written `[all]`, and the message says so;
    // `[first + 1 for all]`, to the end, stays.
    assert_eq!(
        check("    print(cube__count_i[first for all][first + 1][first]);\n"),
        vec!["L0823"]
    );
    let (_, diags) = crate::front_end(&main_with(
        "    variable cube__count_i[2][2][2] range ? := { all 1 };\n    print(cube__count_i[first for all][first + 1][first]);\n",
    ));
    assert_eq!(
        diags[0].message,
        "a whole dimension of a view is written `[all]`, not `[first for all]`"
    );
    assert_eq!(
        check("    print(cube__count_i[first + 1 for all][first + 1][first]);\n"),
        Vec::<&str>::new()
    );
    // `all` alone is a bracket of its own, not part of an index.
    assert_eq!(
        check("    print(grid__count_i[all + 1][first]);\n").len(),
        1
    );
    // Each bracket is anchored (R99) and counts positions.
    assert_eq!(
        check("    variable at__count_i range 0 to 3 := 1;\n    print(grid__count_i[first for 1][at__count_i]);\n"),
        vec!["L0827"]
    );
    // A block has as many dimensions as its ranges: a column is one.
    assert_eq!(
        check("    constant PAIR__COUNT_I := 2;\n    variable block__count_i[2][2] range ? := grid__count_i[first for PAIR__COUNT_I][first + 1];\n"),
        vec!["L0823"]
    );
    // An argument has its parameter's dimensions (L0411).
    assert_eq!(
        codes("function f__count_i(x__count_i[] range 0 to 9) range 0 to 9 {\n    return 0;\n}\nprocedure main(void) {\n    variable grid__count_i[4][6] range ? := { all 1 };\n    print(f__count_i(grid__count_i[first for 1][first for 1]));\n    return;\n}\n"),
        vec!["L0411"]
    );
    // Only a view of a variable's array is a place.
    assert_eq!(
        codes("function g__count_i(void) range 0 to 9 {\n    variable cells__count_i[2][2] range ? := { all 0 };\n    return cells__count_i;\n}\nprocedure main(void) {\n    g__count_i()[first for 1][first] := { all 1 };\n    return;\n}\n"),
        vec!["L0823"]
    );
    // A constant's view is read-only.
    assert_eq!(
        codes("constant GRID__COUNT_I[2][2] := {\n    {\n        1,\n        2,\n    },\n    {\n        3,\n        4,\n    },\n};\nprocedure main(void) {\n    GRID__COUNT_I[all][first] := { all 0 };\n    return;\n}\n"),
        vec!["L0606"]
    );
}

#[test]
fn views_carry_their_arrays_units_and_ranges() {
    let units = vec![Recipe {
        file: "views.recipe".into(),
        source: "unit metres;\nunit seconds;\n".into(),
    }];
    let src = |param: &str| {
        format!(
            "function first_of__{param}(x__{param}[] range 0 to 100) range 0 to 100 {{\n    return x__{param}[first];\n}}\nprocedure main(void) {{\n    variable grid__metres_i[2][3] range 0 to 100 := {{ all 1 }};\n    print(first_of__{param}(grid__metres_i[all][first + 1]));\n    return;\n}}\n"
        )
    };
    // A column of metres is metres.
    assert_eq!(codes_with(&src("metres_i"), &units), Vec::<&str>::new());
    assert_eq!(codes_with(&src("seconds_i"), &units), vec!["L0713"]);
    // A block holds its array's range: copied whole into a narrower one,
    // it is L0725.
    let narrow = main_with(
        "    constant PAIR__COUNT_I := 2;\n    variable grid__count_i[2][3] range 0 to 100 := { all 1 };\n    variable small__count_i[2][2] range 0 to 5 := grid__count_i[all][first for PAIR__COUNT_I];\n    print(small__count_i);\n",
    );
    assert_eq!(codes(&narrow), vec!["L0725"]);
    // Stored into a view, a value meets the array's range: a fill value
    // outside it is L0724, an array whose range is wider L0725, and a
    // fill value that may be outside is checked when it is stored.
    let store = view_store;
    assert_eq!(
        codes(&store(
            "    grid__count_i[all][first for PAIR__COUNT_I] := { all HUGE__COUNT_I };\n"
        )),
        vec!["L0724"]
    );
    assert_eq!(
        codes(&store(
            "    grid__count_i[all][first for PAIR__COUNT_I] := wide__count_i;\n"
        )),
        vec!["L0725"]
    );
    assert_eq!(
        run_in(
            &[],
            &store("    grid__count_i[all][first + 1] := { all n__count_i };\n"),
            "main",
            ".".into()
        ),
        Ok("{{1, 7, 1}, {1, 7, 1}}\n".to_string())
    );
    assert_eq!(
        run_in(
            &[],
            &store("    n__count_i := HUGE__COUNT_I;\n    grid__count_i[all][first + 1] := { all n__count_i };\n"),
            "main",
            ".".into()
        ),
        Err(vec!["L1020"])
    );
}
