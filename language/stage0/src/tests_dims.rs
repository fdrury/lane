//! Named dimensions (R56), no increment or compound assignment (LN-316),
//! the restart index written from `first` (LN-316), and text over several
//! lines (LN-343): programs that run the same on every engine (natively
//! too, in `native::differential`), and each rule's targeted error.

use crate::tests::{main_with, run_in};
use crate::Recipe;

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &[])
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

/// The output on every engine (they must agree), or the error codes.
fn run(recipes: &[Recipe], src: &str) -> Result<String, Vec<&'static str>> {
    run_in(recipes, src, "main", ".".into())
}

/// A record with an array field whose dimensions are named.
pub(crate) fn dims_recipes() -> Vec<Recipe> {
    vec![Recipe {
        file: "dims.recipe".into(),
        source: "record board {
    cells__count_i[row: 3__count_i][column: 4__count_i] range 0 .. 99__count_i;
    moves__count_i range 0 .. 99__count_i;
}
"
        .into(),
    }]
}

/// Every form of R56 and LN-343, with its output.
pub(crate) const NAMED_DIMENSIONS: &str = "constant ROWS__COUNT_I := 3__count_i;
constant COLUMNS__COUNT_I := 4__count_i;
constant LAYERS__COUNT_I := 2__count_i;
constant TWO__COUNT_I := 2__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant NINE__COUNT_I := 9__count_i;
constant SQUARE__COUNT_I[row: 2__count_i][column: 2__count_i] := {
    {
        1__count_i,
        2__count_i,
    },
    {
        3__count_i,
        4__count_i,
    },
};

// The sum of a block, whatever its lengths.
function total__count_i(block__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 10_000__count_i {
    variable sum__count_i range 0 .. 10_000__count_i := 0;
    start loop_rows for line__count_i in block__count_i {
        start loop_columns for cell__count_i in line__count_i {
            sum__count_i := sum__count_i + cell__count_i;
            restart loop_columns;
        } end loop_columns;
        restart loop_rows;
    } end loop_rows;
    return sum__count_i;
} end total__count_i;

// The sum of a row or a column: one dimension, so no names.
function line_total__count_i(line__count_i[] range 0 .. 99__count_i) range 0 .. 10_000__count_i {
    variable sum__count_i range 0 .. 10_000__count_i := 0;
    start loop_cells for cell__count_i in line__count_i {
        sum__count_i := sum__count_i + cell__count_i;
        restart loop_cells;
    } end loop_cells;
    return sum__count_i;
} end line_total__count_i;

// A grid whose cell is its row times 10 plus its column; its result's
// dimensions are named after the array it returns.
function made_grid__count_i(void) range 0 .. 99__count_i {
    constant TEN__COUNT_I := 10__count_i;
    variable made__count_i[row: ROWS__COUNT_I][column: COLUMNS__COUNT_I] range 0 .. 99__count_i := { all := 0 };
    start loop_rows if loop_rows.restarts() < made__count_i.row.capacity() {
        start loop_columns if loop_columns.restarts() < made__count_i.column.capacity() {
            made__count_i[row: first + loop_rows.restarts()][column: first + loop_columns.restarts()] := (loop_rows.restarts() * TEN__COUNT_I) + loop_columns.restarts();
            restart loop_columns;
        } end loop_columns;
        restart loop_rows;
    } end loop_rows;
    return made__count_i;
} end made_grid__count_i;

procedure main(void) {
    constant GRID__COUNT_I := made_grid__count_i();
    constant REPORT__TEXT :=
            \"rows {ROWS__COUNT_I}, \"
            \"columns {COLUMNS__COUNT_I}\\n\";
    variable copy__count_i[row: ROWS__COUNT_I][column: COLUMNS__COUNT_I] range 0 .. 99__count_i := GRID__COUNT_I;
    variable cube__count_i[layer: LAYERS__COUNT_I][row: ROWS__COUNT_I][column: COLUMNS__COUNT_I] range 0 .. 99__count_i := { all := 1__count_i };
    variable names__character[name: ROWS__COUNT_I][letter: COLUMNS__COUNT_I] := { all := \" \" };
    variable board__board := board {
        cells__count_i := GRID__COUNT_I,
        moves__count_i := 0,
    };
    variable at__count_i range ? := 0;
    write_output(REPORT__TEXT);
    write_output(\"{GRID__COUNT_I.row.capacity()}\");
    write_output(\" by \");
    write_output(\"{GRID__COUNT_I.column.capacity()}\");
    write_output(\"\\n\");
    at__count_i := GRID__COUNT_I[row: first + 1__count_i][column: last];
    write_output(\"{at__count_i}\\n\");
    at__count_i := made_grid__count_i()[row: last][column: last - 1__count_i];
    write_output(\"{at__count_i}\\n\");
    at__count_i := line_total__count_i(GRID__COUNT_I[row: first + TWO__COUNT_I]);
    write_output(\"row {at__count_i}\\n\");
    at__count_i := line_total__count_i(GRID__COUNT_I[column: first + 1__count_i]);
    write_output(\"column {at__count_i}\\n\");
    at__count_i := total__count_i(GRID__COUNT_I[row: first + 1__count_i .. first + TWO__COUNT_I][column: first + 1__count_i .. first + TWO__COUNT_I]);
    write_output(\"block {at__count_i}\\n\");
    at__count_i := total__count_i(SQUARE__COUNT_I);
    write_output(\"square {at__count_i}\\n\");
    copy__count_i[column: last] := { all := NINE__COUNT_I };
    copy__count_i[row: first] := { all := SEVEN__COUNT_I };
    at__count_i := total__count_i(copy__count_i);
    write_output(\"copy {at__count_i}\\n\");
    cube__count_i[layer: last][column: first + 1__count_i] := { all := NINE__COUNT_I };
    at__count_i := total__count_i(cube__count_i[layer: last]);
    write_output(\"layer {at__count_i}\\n\");
    names__character[name: first + 1__count_i] := \"abc \";
    names__character[name: last][letter: first] := \"z\";
    write_output(names__character[name: first + 1__count_i]);
    write_output(\".\\n\");
    board__board.cells__count_i[row: first][column: first + 1__count_i] := NINE__COUNT_I;
    at__count_i := total__count_i(board__board.cells__count_i);
    write_output(\"board {at__count_i} \");
    at__count_i := board__board.cells__count_i[row: first][column: first + 1__count_i];
    write_output(\"{at__count_i}\\n\");
    start loop_walk if loop_walk.restarts() < GRID__COUNT_I.row.capacity() {
        at__count_i := GRID__COUNT_I[row: first + loop_walk.restarts()][column: first];
        write_output(\"{at__count_i} \");
        restart loop_walk;
    } end loop_walk;
    write_output(\"\\n\");
    return;
} end main;
";

pub(crate) const NAMED_DIMENSIONS_OUTPUT: &str = "rows 3, columns 4
3 by 4
13
22
row 86
column 33
block 66
square 10
copy 142
layer 36
abc .
board 146 9
0 10 20 \n";

#[test]
fn named_dimensions_run_the_same_on_every_engine() {
    assert_eq!(
        run(&dims_recipes(), NAMED_DIMENSIONS),
        Ok(NAMED_DIMENSIONS_OUTPUT.to_string())
    );
}

/// The errors of `body` inside `main`, with their messages and help.
fn errors(body: &str) -> Vec<(&'static str, String, Option<String>)> {
    let (_, diags) = crate::front_end(&main_with(body));
    diags
        .into_iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| (d.code, d.message, d.help))
        .collect()
}

const GRID: &str = "    variable grid__count_i[x: 4__count_i][y: 3__count_i] range 0 .. 9__count_i := { all := 0 };\n";

#[test]
fn dimensions_are_named_in_any_order() {
    let one = |body: &str| {
        let e = errors(&format!("{GRID}{body}"));
        assert_eq!(e.len(), 1, "{body}: {e:#?}");
        e.into_iter().next().unwrap()
    };
    // A dimension not named is whole, wherever it stands, and the names
    // are written in any order (LN-2600).
    for body in [
        "    grid__count_i[y: first] := { all := 1__count_i };\n",
        "    grid__count_i[x: first] := { all := 1__count_i };\n",
        "    grid__count_i[y: first + 1__count_i][x: last] := 1__count_i;\n",
        "    grid__count_i[y: first .. first + 1__count_i][x: last] := { all := 1__count_i };\n",
        "    grid__count_i[y: first + 1__count_i .. last] := { all := 1__count_i };\n",
    ] {
        assert!(errors(&format!("{GRID}{body}")).is_empty(), "{body}");
    }
    // Commas between the dimensions, the form before LN-1656: one
    // error, whose help writes a bracket each, and nothing else.
    let (code, message, help) = one("    grid__count_i[x: first, y: last] := 1__count_i;\n");
    assert_eq!(code, "L0221");
    assert_eq!(
        message,
        "each dimension is written in its own bracket (R56, LN-1656)"
    );
    assert!(
        help.as_deref()
            .unwrap()
            .starts_with("write `grid__count_i[x: first][y: last]`"),
        "{help:?}"
    );
    let (code, _, help) = one(
        "    variable other__count_i[x: 2__count_i, y: 2__count_i] range 0 .. 9__count_i := { all := 0 };\n",
    );
    assert_eq!(code, "L0221");
    assert!(help
        .unwrap()
        .starts_with("write `other__count_i[x: 2__count_i][y: 2__count_i]`"));
    // `all` is not written, at the end or before another: the help drops
    // the bracket, and the index is read without it.
    let (code, message, help) =
        one("    grid__count_i[x: first + 1__count_i][y: all] := { all := 1__count_i };\n");
    assert_eq!(code, "L0823");
    assert_eq!(
        message,
        "`all` is not written in an index: `[y: all]` says nothing, since a dimension the index doesn't name is whole (R84)"
    );
    assert_eq!(
        help.unwrap(),
        "write `grid__count_i[x: first + 1__count_i]`"
    );
    let (code, _, help) =
        one("    grid__count_i[x: all][y: first + 1__count_i] := { all := 1__count_i };\n");
    assert_eq!(code, "L0823");
    assert_eq!(
        help.unwrap(),
        "write `grid__count_i[y: first + 1__count_i]`"
    );
    // The help writes the rest in the declared order.
    let (code, _, help) = one(
        "    variable cube__count_i[x: 2__count_i][y: 2__count_i][z: 2__count_i] range 0 .. 9__count_i := { all := 0 };\n    cube__count_i[z: first][y: all][x: last] := 1__count_i;\n",
    );
    assert_eq!(code, "L0823");
    assert_eq!(help.unwrap(), "write `cube__count_i[x: last][z: first]`");
    // `[y: first .. last]` is the whole dimension too, said once.
    let (code, message, _) =
        one("    grid__count_i[y: first .. last][x: first] := { all := 1__count_i };\n");
    assert_eq!(code, "L0823");
    assert_eq!(
        message,
        "a whole dimension is left out, not written `[y: first .. last]`"
    );
    // Unknown, with the names it has.
    let (code, message, help) = one("    grid__count_i[x: first][z: first] := 1__count_i;\n");
    assert_eq!(code, "L0634");
    assert_eq!(message, "`grid__count_i` has no dimension `z` (R56)");
    assert_eq!(help.unwrap(), "its dimensions are `x` and `y`");
    // Repeated.
    let (code, message, _) = one("    grid__count_i[x: first][x: last] := 1__count_i;\n");
    assert_eq!(code, "L0635");
    assert_eq!(message, "the dimension `x` is named twice (R56)");
    // Repeated in another order, and named twice with another between.
    let (code, _, _) = one("    grid__count_i[y: first][x: first][y: last] := 1__count_i;\n");
    assert_eq!(code, "L0635");
    // Positions in brackets of their own, and a row: as C writes them,
    // `grid[y][x]`, the last bracket runs along `x` (LN-1464).
    let (code, _, help) = one("    grid__count_i[first + 1__count_i][first] := 1__count_i;\n");
    assert_eq!(code, "L0633");
    assert!(help
        .unwrap()
        .starts_with("write `grid__count_i[x: first][y: first + 1__count_i]`"));
    let (code, _, help) =
        one("    grid__count_i[all][first + 1__count_i] := { all := 1__count_i };\n");
    assert_eq!(code, "L0633");
    assert!(help
        .unwrap()
        .starts_with("write `grid__count_i[x: first + 1__count_i]`"));
    // A length says whose.
    let (code, _, help) = one("    write_output(\"{grid__count_i.capacity()}\");\n");
    assert_eq!(code, "L0633");
    assert_eq!(
        help.unwrap(),
        "write `grid__count_i.x.capacity()` or `grid__count_i.y.capacity()`"
    );
    let (code, message, _) = one("    write_output(\"{grid__count_i.z.capacity()}\");\n");
    assert_eq!(
        (code, message.as_str()),
        ("L0634", "`grid__count_i` has no dimension `z` (R56)")
    );
    let (code, _, _) = one("    write_output(grid__count_i.x);\n");
    assert_eq!(code, "L0634");
    // A one-dimensional array names nothing.
    let (code, message, help) =
        one("    variable row__count_i[x: 4__count_i] range 0 .. 9__count_i := { all := 0 };\n");
    assert_eq!(code, "L0638");
    assert_eq!(
        message,
        "`row__count_i` has one dimension, which has no name (R56)"
    );
    assert!(help
        .unwrap()
        .starts_with("write `row__count_i[4__count_i]`"));
    let (code, _, help) = one(
        "    variable row__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };\n    row__count_i[x: first] := 1__count_i;\n",
    );
    assert_eq!(code, "L0638");
    assert!(help.unwrap().starts_with("write `row__count_i[first]`"));
    // A declaration names every dimension, each once, never a keyword;
    // `[H][W]` is rows, then columns, so `x` runs along `W` (LN-1464).
    let (code, _, help) = one("    variable old__count_i[4__count_i][3__count_i] range 0 .. 9__count_i := { all := 0 };\n");
    assert_eq!(code, "L0633");
    assert!(help
        .unwrap()
        .starts_with("write `old__count_i[x: 3__count_i][y: 4__count_i]`"));
    let (code, _, _) = one("    variable dup__count_i[x: 4__count_i][x: 3__count_i] range 0 .. 9__count_i := { all := 0 };\n");
    assert_eq!(code, "L0635");
    let (code, message, _) =
        one("    variable kw__count_i[set: 4__count_i][y: 3__count_i] range 0 .. 9__count_i := { all := 0 };\n");
    assert_eq!(
        (code, message.as_str()),
        (
            "L0634",
            "`set` is a keyword, so it can't name a dimension (R56)"
        )
    );
    let (code, _, _) = one("    variable half__count_i[x: 4__count_i][3__count_i] range 0 .. 9__count_i := { all := 0 };\n");
    assert_eq!(code, "L0633");
    // Every dimension whole is the array itself.
    let (code, _, help) =
        one("    write_output(grid__count_i[x: all][y: all] == grid__count_i);\n");
    assert_eq!(
        (code, help.unwrap().as_str()),
        ("L0823", "write `grid__count_i`")
    );
}

#[test]
fn arguments_name_their_parameters_dimensions() {
    let program = |param: &str, body: &str| {
        format!(
            "function first__count_i(grid__count_i{param} range 0 .. 9__count_i) range 0 .. 9__count_i {{\n    return 0;\n}} end first__count_i;\nprocedure main(void) {{\n{GRID}    variable turned__count_i[y: 3__count_i][x: 4__count_i] range 0 .. 9__count_i := {{ all := 0 }};\n    variable n__count_i range 0 .. 9__count_i := 0;\n{body}    return;\n}} end main;\n"
        )
    };
    assert!(codes(&program(
        "[x:][y:]",
        "    n__count_i := first__count_i(grid__count_i);\n"
    ))
    .is_empty());
    // Other names, or the same in another order.
    let (_, diags) = crate::front_end(&program(
        "[x:][y:]",
        "    n__count_i := first__count_i(turned__count_i);\n",
    ));
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].code, "L0637");
    assert_eq!(
        diags[0].message,
        "the parameter `grid__count_i` of `first__count_i` names its dimensions `x` and `y` in that order, and this array names them `y` and `x` (R56)"
    );
    assert_eq!(
        codes(&program(
            "[a:][b:]",
            "    n__count_i := first__count_i(grid__count_i);\n"
        )),
        vec!["L0637"]
    );
    // A method passes its receiver as the first argument.
    assert_eq!(
        codes(&program(
            "[a:][b:]",
            "    n__count_i := grid__count_i.first__count_i();\n"
        )),
        vec!["L0637"]
    );
    // A whole array assigned to one with other names.
    assert_eq!(
        codes(&program(
            "[x:][y:]",
            "    turned__count_i := grid__count_i;\n"
        )),
        vec!["L0637"]
    );
    // A parameter names its dimensions, without sizes.
    assert_eq!(
        codes(&program(
            "[][]",
            "    n__count_i := first__count_i(grid__count_i);\n"
        )),
        vec!["L0633"]
    );
    assert_eq!(
        codes(&program(
            "[x: 4][y:]",
            "    n__count_i := first__count_i(grid__count_i);\n"
        )),
        vec!["L0413"]
    );
    assert_eq!(
        codes(&program("[x:][x:]", "    n__count_i := 0;\n")),
        vec!["L0635"]
    );
}

#[test]
fn named_dimensions_have_explanations() {
    for code in ["L0633", "L0634", "L0635", "L0637", "L0638", "L0117"] {
        let text = crate::diag::explain(code).unwrap();
        assert!(text.contains("R56") || text.contains("LN-343"), "{code}");
    }
    // The order of an index was L0636's, retired: any order is written
    // (LN-2600).
    assert!(crate::diag::explain("L0636").unwrap().contains("LN-2600"));
}

/// LN-343: adjacent literals are one text; holes work in every part.
#[test]
fn text_goes_over_several_lines() {
    let src = main_with(
        "    constant N__COUNT_I := 7__count_i;\n    constant JOINED__TEXT :=\n            \"one {N__COUNT_I}\\n\"\n            \"two\"\n            \" {N__COUNT_I}\\n\";\n    constant PLAIN__TEXT :=\n            \"ab\"\n            \"c\";\n    write_output(JOINED__TEXT);\n    write_output(\"{PLAIN__TEXT} \");\n    write_output(\"{PLAIN__TEXT.capacity()}\");\n    write_output(\"\\n\");\n    write_output(\n            \"x\"\n            \"y\\n\");\n",
    );
    assert_eq!(run(&[], &src), Ok("one 7\ntwo 7\nabc 3\nxy\n".to_string()));
    // Two literals on one line are one literal.
    let e = errors("    write_output(\"a\" \"b\");\n");
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "L0117");
    assert_eq!(e[0].1, "two text literals on one line: write them as one");
}

/// Dimensions mapped in a call (LN-475): `grid[x is row][y is column]`
/// passes the array under the parameter's names; another order passes it
/// turned (a view with its steps swapped, natively). The same output on
/// every engine.
pub(crate) const MAPPED_DIMENSIONS: &str = "constant TWO__COUNT_I := 2__count_i;
constant SIX__COUNT_I := 6__count_i;
function total__count_i(grid__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 9_999__count_i {
    variable sum__count_i range 0 .. 9_999__count_i := 0;
    start loop_rows for line__count_i in grid__count_i {
        start loop_cells for cell__count_i in line__count_i {
            sum__count_i := sum__count_i + cell__count_i;
            restart loop_cells;
        } end loop_cells;
        restart loop_rows;
    } end loop_rows;
    return sum__count_i;
} end total__count_i;
function corner__count_i(grid__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 99__count_i {
    return grid__count_i[row: first][column: last];
} end corner__count_i;
function rows__count_i(grid__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 99__count_i {
    return grid__count_i.row.capacity();
} end rows__count_i;
function second_row__count_i(grid__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 9_999__count_i {
    return total__count_i(grid__count_i[row: first + 1__count_i .. first + 1__count_i]);
} end second_row__count_i;
procedure main(void) {
    variable g__count_i[x: 2__count_i][y: 3__count_i] range 0 .. 99__count_i := { all := 1__count_i };
    g__count_i[x: first][y: last] := TWO__COUNT_I;
    g__count_i[x: last][y: first] := SIX__COUNT_I;
    write_output(\"{total__count_i(g__count_i[x is row][y is column])}\");
    write_output(\" \");
    write_output(\"{total__count_i(g__count_i[y is row][x is column])}\");
    write_output(\" \");
    write_output(\"{corner__count_i(g__count_i[x is row][y is column])}\");
    write_output(\" \");
    write_output(\"{corner__count_i(g__count_i[y is row][x is column])}\");
    write_output(\" \");
    write_output(\"{rows__count_i(g__count_i[y is row][x is column])}\");
    write_output(\" \");
    write_output(\"{second_row__count_i(g__count_i[y is row][x is column])}\");
    write_output(\"\\n\");
    return;
} end main;
";

pub(crate) const MAPPED_DIMENSIONS_OUTPUT: &str = "12 12 2 6 3 2\n";

/// A view with no columns passed turned: its empty dimension comes
/// first, and the other keeps its length (3) on every engine (LN-433,
/// LN-475).
pub(crate) const TURNED_EMPTY_VIEW: &str = "constant TWO__COUNT_I := 2__count_i;
function second__count_i(g__count_i[a:][b:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return g__count_i.b.capacity();
} end second__count_i;
function turned__count_i(grid__count_i[row:][column:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return second__count_i(grid__count_i[row is b][column is a]);
} end turned__count_i;
procedure main(void) {
    variable g__count_i[row: 3__count_i][column: 2__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    write_output(\"{turned__count_i(g__count_i[column: first + TWO__COUNT_I .. last])}\");
    write_output(\"\\n\");
    return;
} end main;
";

#[test]
fn mapped_dimensions_run_the_same_on_every_engine() {
    assert_eq!(
        run(&[], MAPPED_DIMENSIONS),
        Ok(MAPPED_DIMENSIONS_OUTPUT.to_string())
    );
    assert_eq!(run(&[], TURNED_EMPTY_VIEW), Ok("3\n".to_string()));
}

/// L0639 and its neighbours: a mapping that turns the array stands only as
/// an argument, mapping every dimension once, to names used once; beside a
/// position or a range, or stored, a mapping renames a view's dimensions
/// in their order (LN-596).
#[test]
fn a_mapping_maps_every_dimension_as_an_argument() {
    let program = |arg: &str| {
        format!(
            "function first__count_i(grid__count_i[row:][column:] range 0 .. 9__count_i) range 0 .. 9__count_i {{\n    return 0;\n}} end first__count_i;\nprocedure main(void) {{\n{GRID}    variable n__count_i range 0 .. 9__count_i := 0;\n    n__count_i := first__count_i({arg});\n    return;\n}} end main;\n"
        )
    };
    assert!(codes(&program("grid__count_i[x is row][y is column]")).is_empty());
    assert!(codes(&program("grid__count_i[y is row][x is column]")).is_empty());
    // Mappings are written in any order: each says which is which.
    assert!(codes(&program("grid__count_i[x is column][y is row]")).is_empty());
    assert_eq!(codes(&program("grid__count_i[x is row]")), vec!["L0633"]);
    assert_eq!(
        codes(&program("grid__count_i[x is row][x is column]")),
        vec!["L0635"]
    );
    assert_eq!(
        codes(&program("grid__count_i[x is row][y is row]")),
        vec!["L0635"]
    );
    assert_eq!(
        codes(&program("grid__count_i[x is row][z is column]")),
        vec!["L0634"]
    );
    // A row of `x`, renamed `row`, has one dimension, not two.
    assert_eq!(
        codes(&program("grid__count_i[x is row][y: first]")),
        vec!["L0411"]
    );
    // A renaming view's brackets match by name in any order (LN-2600),
    // and the view keeps the array's order, `x` then `column`.
    assert_eq!(
        codes(&program("grid__count_i[y is column][x: first .. first]")),
        vec!["L0637"]
    );
    // The names must still be the parameter's.
    assert_eq!(
        codes(&program("grid__count_i[x is a][y is b]")),
        vec!["L0637"]
    );
    // Stored, a mapping renames the view (LN-596); only an argument turns
    // the array.
    let stored = main_with(&format!(
        "{GRID}    variable copy__count_i[row: 4__count_i][column: 3__count_i] range 0 .. 9__count_i := grid__count_i[x is row][y is column];\n"
    ));
    assert!(codes(&stored).is_empty(), "{:?}", codes(&stored));
    let turned = main_with(&format!(
        "{GRID}    variable copy__count_i[row: 3__count_i][column: 4__count_i] range 0 .. 9__count_i := grid__count_i[y is row][x is column];\n"
    ));
    // Its brackets match by name in any order (LN-2600), and the view
    // keeps the array's order, `column` by `row`, so storing it where
    // `row` comes first would turn it (LN-2603).
    let d = crate::front_end(&turned).1;
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), ["L0637"]);
    assert!(d[0].help.as_deref().unwrap().contains("LN-2603"), "{d:#?}");
}
