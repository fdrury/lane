//! Tests of views on every array (R84, LN-250): blocks, columns, and rows
//! of more dimensions, read and written in place, with the same output
//! and errors on the VM and natively (`tests::run_in`; on Windows and
//! Linux in `native/differential.rs`), and what the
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

/// Run on the VM, and natively where native code supports the program
/// (`tests::run_shown`), and give the errors with their messages and
/// lines.
fn errors(src: &str) -> Vec<(&'static str, String, u32)> {
    let (_, r) = crate::tests::run_shown(&[], src, "main", ".".into());
    r.err()
        .unwrap_or_default()
        .iter()
        .map(|d| (d.code, d.message.clone(), d.span.line))
        .collect()
}

/// Blocks, columns, and rows of two and three dimensions: printed, passed
/// to parameters of as many dimensions, looped over row by row, copied,
/// compared, and assigned to (a fill, an array, a list, and a view of the
/// same array that overlaps it).
pub(crate) const BLOCK_VIEWS: &str = r#"constant HEIGHT__COUNT_I := 4__count_i;
constant WIDTH__COUNT_I := 6__count_i;
constant TOP__COUNT_I := 1__count_i;
constant LEFT__COUNT_I := 2__count_i;
constant ROWS__COUNT_I := 2__count_i;
constant COLUMNS__COUNT_I := 3__count_i;
constant TENS__COUNT_I := 10__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant FIVE__COUNT_I := 5__count_i;
constant NINE__COUNT_I := 9__count_i;
constant LINES__COUNT_I := 3__count_i;
constant LINE_LENGTH__COUNT_I := 4__count_i;
constant DEPTH__COUNT_I := 2__count_i;

function total__count_i(block__count_i[x:, y:] range -1_000__count_i .. 1_000__count_i) range -1_000_000__count_i .. 1_000_000__count_i {
    variable sum__count_i range -1_000_000__count_i .. 1_000_000__count_i := 0;
    start loop_rows for row__count_i in block__count_i {
        start loop_cells for cell__count_i in row__count_i {
            sum__count_i := sum__count_i + cell__count_i;
            restart loop_cells;
        } end loop_cells;
        restart loop_rows;
    } end loop_rows;
    return sum__count_i;
} end total__count_i;

// A view of a parameter that may itself be a view, passed on.
function inner_total__count_i(block__count_i[x:, y:] range -1_000__count_i .. 1_000__count_i) range -1_000_000__count_i .. 1_000_000__count_i {
    return total__count_i(block__count_i[x: first + 1__count_i .. first + 1__count_i, y: first + 1__count_i .. last]) + block__count_i[x: last, y: last];
} end inner_total__count_i;

function line_total__count_i(line__count_i[] range -1_000__count_i .. 1_000__count_i) range -1_000_000__count_i .. 1_000_000__count_i {
    variable sum__count_i range -1_000_000__count_i .. 1_000_000__count_i := 0;
    start loop_cells for cell__count_i in line__count_i {
        sum__count_i := sum__count_i + cell__count_i;
        restart loop_cells;
    } end loop_cells;
    return sum__count_i + line__count_i[last];
} end line_total__count_i;

procedure main(void) {
    variable grid__count_i[x: HEIGHT__COUNT_I, y: WIDTH__COUNT_I] range 0 .. 100__count_i := { all := 0 };
    variable block__count_i[x: ROWS__COUNT_I, y: COLUMNS__COUNT_I] range 0 .. 100__count_i;
    variable column__count_i[HEIGHT__COUNT_I] range 0 .. 100__count_i;
    variable lines__character[x: LINES__COUNT_I, y: LINE_LENGTH__COUNT_I] := {
        "abc ",
        "def ",
        "ghi ",
    };
    variable cube__count_i[x: DEPTH__COUNT_I, w: LINES__COUNT_I, y: LINE_LENGTH__COUNT_I] range 0 .. 100__count_i := { all := 1__count_i };
    start loop_y if loop_y.restarts() < HEIGHT__COUNT_I {
        start loop_x if loop_x.restarts() < WIDTH__COUNT_I {
            grid__count_i[x: first + loop_y.restarts(), y: first + loop_x.restarts()] := (loop_y.restarts() * TENS__COUNT_I) + loop_x.restarts();
            restart loop_x;
        } end loop_x;
        restart loop_y;
    } end loop_y;
    write_output("{{");
    start loop_shown_83 for shown_83__count_i in grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)] {
        start context_shown_86 if loop_shown_83.restarts() > 0 {
            write_output(", ");
            leave context_shown_86;
        } end context_shown_86;
        write_output("{{");
        start loop_shown_84 for shown_84__count_i in shown_83__count_i {
            start context_shown_85 if loop_shown_84.restarts() > 0 {
                write_output(", ");
                leave context_shown_85;
            } end context_shown_85;
            write_output("{shown_84__count_i}");
            restart loop_shown_84;
        } end loop_shown_84;
        write_output("}}");
        restart loop_shown_83;
    } end loop_shown_83;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_88 for shown_88__count_i in grid__count_i[x: all, y: first + LEFT__COUNT_I] {
        start context_shown_89 if loop_shown_88.restarts() > 0 {
            write_output(", ");
            leave context_shown_89;
        } end context_shown_89;
        write_output("{shown_88__count_i}");
        restart loop_shown_88;
    } end loop_shown_88;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_91 for shown_91__count_i in grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: all] {
        start context_shown_94 if loop_shown_91.restarts() > 0 {
            write_output(", ");
            leave context_shown_94;
        } end context_shown_94;
        write_output("{{");
        start loop_shown_92 for shown_92__count_i in shown_91__count_i {
            start context_shown_93 if loop_shown_92.restarts() > 0 {
                write_output(", ");
                leave context_shown_93;
            } end context_shown_93;
            write_output("{shown_92__count_i}");
            restart loop_shown_92;
        } end loop_shown_92;
        write_output("}}");
        restart loop_shown_91;
    } end loop_shown_91;
    write_output("}}");
    write_output("\n");
    write_output("{total__count_i(grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)])}");
    write_output("\n");
    write_output("{total__count_i(grid__count_i)}");
    write_output("\n");
    write_output("{inner_total__count_i(grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)])}");
    write_output("\n");
    write_output("{inner_total__count_i(grid__count_i)}");
    write_output("\n");
    write_output("{line_total__count_i(grid__count_i[x: all, y: first + LEFT__COUNT_I])}");
    write_output("\n");
    write_output("{line_total__count_i(grid__count_i[x: first + 1__count_i, y: first + 1__count_i .. first + ROWS__COUNT_I])}");
    write_output("\n");
    block__count_i := grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)];
    write_output("{{");
    start loop_shown_102 for shown_102__count_i in block__count_i {
        start context_shown_106 if loop_shown_102.restarts() > 0 {
            write_output(", ");
            leave context_shown_106;
        } end context_shown_106;
        write_output("{{");
        start loop_shown_103 for shown_103__count_i in shown_102__count_i {
            start context_shown_105 if loop_shown_103.restarts() > 0 {
                write_output(", ");
                leave context_shown_105;
            } end context_shown_105;
            write_output("{shown_103__count_i}");
            restart loop_shown_103;
        } end loop_shown_103;
        write_output("}}");
        restart loop_shown_102;
    } end loop_shown_102;
    write_output("}}");
    write_output("\n");
    start context_shown_108 if block__count_i == grid__count_i[x: first + TOP__COUNT_I .. first + TOP__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)] {
        write_output("true\n");
        leave context_shown_108;
    } else {
        write_output("false\n");
        leave context_shown_108;
    } end context_shown_108;
    start context_shown_109 if block__count_i == grid__count_i[x: first .. first + (ROWS__COUNT_I - 1__count_i), y: first .. first + (COLUMNS__COUNT_I - 1__count_i)] {
        write_output("true\n");
        leave context_shown_109;
    } else {
        write_output("false\n");
        leave context_shown_109;
    } end context_shown_109;
    grid__count_i[x: first .. first + (ROWS__COUNT_I - 1__count_i), y: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (COLUMNS__COUNT_I - 1__count_i)] := { all := SEVEN__COUNT_I };
    write_output("{{");
    start loop_shown_39 for shown_39__count_i in grid__count_i {
        start context_shown_43 if loop_shown_39.restarts() > 0 {
            write_output(", ");
            leave context_shown_43;
        } end context_shown_43;
        write_output("{{");
        start loop_shown_40 for shown_40__count_i in shown_39__count_i {
            start context_shown_42 if loop_shown_40.restarts() > 0 {
                write_output(", ");
                leave context_shown_42;
            } end context_shown_42;
            write_output("{shown_40__count_i}");
            restart loop_shown_40;
        } end loop_shown_40;
        write_output("}}");
        restart loop_shown_39;
    } end loop_shown_39;
    write_output("}}");
    write_output("\n");
    grid__count_i[x: first + ROWS__COUNT_I .. first + ROWS__COUNT_I + (ROWS__COUNT_I - 1__count_i), y: first .. first + (COLUMNS__COUNT_I - 1__count_i)] := block__count_i;
    write_output("{{");
    start loop_shown_39_2 for shown_39__count_i in grid__count_i {
        start context_shown_43_2 if loop_shown_39_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_43_2;
        } end context_shown_43_2;
        write_output("{{");
        start loop_shown_40_2 for shown_40__count_i in shown_39__count_i {
            start context_shown_42_2 if loop_shown_40_2.restarts() > 0 {
                write_output(", ");
                leave context_shown_42_2;
            } end context_shown_42_2;
            write_output("{shown_40__count_i}");
            restart loop_shown_40_2;
        } end loop_shown_40_2;
        write_output("}}");
        restart loop_shown_39_2;
    } end loop_shown_39_2;
    write_output("}}");
    write_output("\n");
    grid__count_i[x: all, y: last] := { all := FIVE__COUNT_I };
    write_output("{{");
    start loop_shown_39_3 for shown_39__count_i in grid__count_i {
        start context_shown_43_3 if loop_shown_39_3.restarts() > 0 {
            write_output(", ");
            leave context_shown_43_3;
        } end context_shown_43_3;
        write_output("{{");
        start loop_shown_40_3 for shown_40__count_i in shown_39__count_i {
            start context_shown_42_3 if loop_shown_40_3.restarts() > 0 {
                write_output(", ");
                leave context_shown_42_3;
            } end context_shown_42_3;
            write_output("{shown_40__count_i}");
            restart loop_shown_40_3;
        } end loop_shown_40_3;
        write_output("}}");
        restart loop_shown_39_3;
    } end loop_shown_39_3;
    write_output("}}");
    write_output("\n");
    grid__count_i[x: first + 1__count_i .. first + ROWS__COUNT_I, y: first + 1__count_i .. first + COLUMNS__COUNT_I] := grid__count_i[x: first .. first + (ROWS__COUNT_I - 1__count_i), y: first .. first + (COLUMNS__COUNT_I - 1__count_i)];
    write_output("{{");
    start loop_shown_39_4 for shown_39__count_i in grid__count_i {
        start context_shown_43_4 if loop_shown_39_4.restarts() > 0 {
            write_output(", ");
            leave context_shown_43_4;
        } end context_shown_43_4;
        write_output("{{");
        start loop_shown_40_4 for shown_40__count_i in shown_39__count_i {
            start context_shown_42_4 if loop_shown_40_4.restarts() > 0 {
                write_output(", ");
                leave context_shown_42_4;
            } end context_shown_42_4;
            write_output("{shown_40__count_i}");
            restart loop_shown_40_4;
        } end loop_shown_40_4;
        write_output("}}");
        restart loop_shown_39_4;
    } end loop_shown_39_4;
    write_output("}}");
    write_output("\n");
    start loop_rows for row__count_i in grid__count_i[x: first + 1__count_i .. first + ROWS__COUNT_I, y: first + LINES__COUNT_I .. first + LINES__COUNT_I + (ROWS__COUNT_I - 1__count_i)] {
        write_output("{{");
        start loop_shown_134 for shown_134__count_i in row__count_i {
            start context_shown_136 if loop_shown_134.restarts() > 0 {
                write_output(", ");
                leave context_shown_136;
            } end context_shown_136;
            write_output("{shown_134__count_i}");
            restart loop_shown_134;
        } end loop_shown_134;
        write_output("}}");
        write_output("\n");
        restart loop_rows;
    } end loop_rows;
    column__count_i := grid__count_i[x: all, y: first + 1__count_i];
    write_output("{{");
    start loop_shown_138 for shown_138__count_i in column__count_i {
        start context_shown_140 if loop_shown_138.restarts() > 0 {
            write_output(", ");
            leave context_shown_140;
        } end context_shown_140;
        write_output("{shown_138__count_i}");
        restart loop_shown_138;
    } end loop_shown_138;
    write_output("}}");
    write_output("\n");
    grid__count_i[x: all, y: first] := {
        1__count_i,
        TENS__COUNT_I,
        SEVEN__COUNT_I,
        FIVE__COUNT_I,
    };
    write_output("{{");
    start loop_shown_142 for shown_142__count_i in grid__count_i[x: all, y: first] {
        start context_shown_143 if loop_shown_142.restarts() > 0 {
            write_output(", ");
            leave context_shown_143;
        } end context_shown_143;
        write_output("{shown_142__count_i}");
        restart loop_shown_142;
    } end loop_shown_142;
    write_output("}}");
    write_output("\n");
    start loop_column for column_letter__character in lines__character[x: all, y: first + 1__count_i] {
        write_output(column_letter__character);
        restart loop_column;
    } end loop_column;
    write_output("\n");
    start context_shown_146 if lines__character[x: all, y: first + 1__count_i] == "beh" {
        write_output("true\n");
        leave context_shown_146;
    } else {
        write_output("false\n");
        leave context_shown_146;
    } end context_shown_146;
    write_output("{{");
    start loop_shown_147 for shown_147__character in lines__character[x: first + 1__count_i .. first + ROWS__COUNT_I, y: first + 1__count_i .. first + ROWS__COUNT_I] {
        start context_shown_148 if loop_shown_147.restarts() > 0 {
            write_output(", ");
            leave context_shown_148;
        } end context_shown_148;
        write_output("{shown_147__character}");
        restart loop_shown_147;
    } end loop_shown_147;
    write_output("}}");
    write_output("\n");
    start loop_last_column for symbol__character in lines__character[x: all, y: last] {
        start context_letter if symbol__character != " " {
            write_output(symbol__character);
            leave context_letter;
        } end context_letter;
        restart loop_last_column;
    } end loop_last_column;
    write_output("\n");
    start loop_letters for letter__character in lines__character[x: all, y: last - 1__count_i] {
        write_output("{letter__character}\n");
        restart loop_letters;
    } end loop_letters;
    cube__count_i[x: first + 1__count_i, w: all, y: first + ROWS__COUNT_I] := { all := NINE__COUNT_I };
    write_output("{{");
    start loop_shown_152 for shown_152__count_i in cube__count_i {
        start context_shown_158 if loop_shown_152.restarts() > 0 {
            write_output(", ");
            leave context_shown_158;
        } end context_shown_158;
        write_output("{{");
        start loop_shown_153 for shown_153__count_i in shown_152__count_i {
            start context_shown_157 if loop_shown_153.restarts() > 0 {
                write_output(", ");
                leave context_shown_157;
            } end context_shown_157;
            write_output("{{");
            start loop_shown_154 for shown_154__count_i in shown_153__count_i {
                start context_shown_156 if loop_shown_154.restarts() > 0 {
                    write_output(", ");
                    leave context_shown_156;
                } end context_shown_156;
                write_output("{shown_154__count_i}");
                restart loop_shown_154;
            } end loop_shown_154;
            write_output("}}");
            restart loop_shown_153;
        } end loop_shown_153;
        write_output("}}");
        restart loop_shown_152;
    } end loop_shown_152;
    write_output("}}");
    write_output("\n");
    write_output("{total__count_i(cube__count_i[x: all, w: first + 1__count_i, y: first + 1__count_i .. first + LINES__COUNT_I])}");
    write_output("\n");
    write_output("{{");
    start loop_shown_161 for shown_161__count_i in cube__count_i[x: all, w: first + ROWS__COUNT_I, y: first + ROWS__COUNT_I] {
        start context_shown_162 if loop_shown_161.restarts() > 0 {
            write_output(", ");
            leave context_shown_162;
        } end context_shown_162;
        write_output("{shown_161__count_i}");
        restart loop_shown_161;
    } end loop_shown_161;
    write_output("}}");
    write_output("\n");
    start context_shown_164 if cube__count_i[x: first + 1__count_i, w: first .. first + (ROWS__COUNT_I - 1__count_i), y: first + ROWS__COUNT_I .. first + ROWS__COUNT_I + (ROWS__COUNT_I - 1__count_i)] == cube__count_i[x: first, w: first .. first + (ROWS__COUNT_I - 1__count_i), y: first + ROWS__COUNT_I .. first + ROWS__COUNT_I + (ROWS__COUNT_I - 1__count_i)] {
        write_output("true\n");
        leave context_shown_164;
    } else {
        write_output("false\n");
        leave context_shown_164;
    } end context_shown_164;
    return;
} end main;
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
            "[x: first + LATE__COUNT_I .. first + LATE__COUNT_I + (PAIR__COUNT_I - 1__count_i), y: first .. first + (PAIR__COUNT_I - 1__count_i)]",
            "constant LATE__COUNT_I := 3__count_i;\nconstant PAIR__COUNT_I := 2__count_i;\n",
            "the view from first + 3, 2 long, goes past the end of an array of 4 in dimension 1",
        ),
        (
            "[x: first .. first + (PAIR__COUNT_I - 1__count_i), y: first + LATE__COUNT_I .. last]",
            "constant LATE__COUNT_I := 7__count_i;\nconstant PAIR__COUNT_I := 2__count_i;\n",
            "a view starts at first + 7, past last (first + 5) in dimension 2",
        ),
        (
            "[x: all, y: first + LATE__COUNT_I]",
            "constant LATE__COUNT_I := 6__count_i;\n",
            "first + 6 is past last (first + 5) in dimension 2",
        ),
        (
            "[x: first + 1__count_i .. first + PAIR__COUNT_I, y: first + 1__count_i .. first + LATE__COUNT_I]",
            "constant LATE__COUNT_I := 6__count_i;\nconstant PAIR__COUNT_I := 2__count_i;\n",
            "the view from first + 1, 6 long, goes past the end of an array of 6 in dimension 2",
        ),
    ]
    .iter()
    .map(|(view, names, message)| {
        // A start or length held in a variable: a constant one past the
        // array is a check error (L0726).
        let view = view.replace("LATE__COUNT_I", "at__count_i");
        let body = format!(
            "    variable grid__count_i[x: 4__count_i, y: 6__count_i] range ? := {{ all := 1__count_i }};\n    variable at__count_i range 0 .. 9__count_i := LATE__COUNT_I;\n    start loop_parts for part__count_i in grid__count_i{view} {{\n        restart loop_parts;\n    }} end loop_parts;\n"
        );
        (format!("{}{names}", main_with(&body)), *message)
    })
    .collect()
}

/// A view assigned to with another length (L1011, line 4).
pub(crate) const BLOCK_VIEW_WRONG_SHAPE: &str = "procedure main(void) {
    variable grid__count_i[x: 4__count_i, y: 6__count_i] range ? := { all := 1__count_i };
    variable row__count_i[3__count_i] range ? := { all := 0 };
    grid__count_i[x: all, y: first + 1__count_i] := row__count_i;
    return;
} end main;
";

/// A program storing into a view of a `range 0 .. 100` grid with `body`
/// (on lines 8 and after), then printing the grid.
pub(crate) fn view_store(body: &str) -> String {
    main_with(&format!(
        "    constant PAIR__COUNT_I := 2__count_i;\n    constant HUGE__COUNT_I := 500__count_i;\n    constant SEVEN__COUNT_I := 7__count_i;\n    variable grid__count_i[x: 2__count_i, y: 3__count_i] range 0 .. 100__count_i := {{ all := 1__count_i }};\n    variable wide__count_i[x: 2__count_i, y: 2__count_i] range 0 .. 1_000__count_i := {{ all := 1__count_i }};\n    variable n__count_i range 0 .. 1_000__count_i := SEVEN__COUNT_I;\n{body}    write_output(\"{{{{\");\n    start loop_rows for row__count_i in grid__count_i {{\n        start context_row_comma if loop_rows.restarts() > 0 {{\n            write_output(\", \");\n            leave context_row_comma;\n        }} end context_row_comma;\n        write_output(\"{{{{\");\n        start loop_values for value__count_i in row__count_i {{\n            start context_value_comma if loop_values.restarts() > 0 {{\n                write_output(\", \");\n                leave context_value_comma;\n            }} end context_value_comma;\n            write_output(\"{{value__count_i}}\");\n            restart loop_values;\n        }} end loop_values;\n        write_output(\"}}}}\");\n        restart loop_rows;\n    }} end loop_rows;\n    write_output(\"}}}}\\n\");\n"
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
            vec![("L1001", message.to_string(), 4)],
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
            "    variable grid__count_i[x: 4__count_i, y: 6__count_i] range ? := {{ all := 1__count_i }};\n    variable cube__count_i[x: 2__count_i, w: 3__count_i, y: 4__count_i] range ? := {{ all := 1__count_i }};\n{body}"
        )))
    };
    // One part per dimension, each a dimension the array has (R56).
    assert_eq!(
        check(
            "    write_output(\"{grid__count_i[x: first .. first, y: first, z: first].sum()}\");\n"
        ),
        vec!["L0634"]
    );
    // A row names its whole dimension `all`, as every dimension is named.
    assert_eq!(
        check("    write_output(\"{grid__count_i[x: first + 1__count_i, y: all].sum()}\");\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        check("    write_output(\"{cube__count_i[x: first .. first, w: all, y: all].sum()}\");\n"),
        Vec::<&str>::new()
    );
    // Every dimension whole is the array itself.
    assert_eq!(
        check("    write_output(grid__count_i[x: all, y: all].sum());\n"),
        vec!["L0823"]
    );
    // `[all]` before another bracket is a whole dimension (LN-254).
    assert_eq!(
        check("    write_output(\"{cube__count_i[x: all, w: first + 1__count_i, y: first].sum()}\");\n"),
        Vec::<&str>::new()
    );
    assert_eq!(
        check("    write_output(\"{cube__count_i[x: first + 1__count_i, w: all, y: first + 1__count_i].sum()}\");\n"),
        Vec::<&str>::new()
    );
    // `[first .. last]` is written `[all]`, and the message says so;
    // `[first + 1 .. last]`, to the end, stays.
    assert_eq!(
        check("    write_output(cube__count_i[x: first .. last, w: first + 1__count_i, y: first].sum());\n"),
        vec!["L0823"]
    );
    let (_, diags) = crate::front_end(&main_with(
        "    variable cube__count_i[x: 2__count_i, w: 2__count_i, y: 2__count_i] range ? := { all := 1__count_i };\n    write_output(cube__count_i[x: first .. last, w: first + 1__count_i, y: first].sum());\n",
    ));
    assert_eq!(
        diags[0].message,
        "a whole dimension is written `x: all`, not `x: first .. last`"
    );
    assert_eq!(
        check("    write_output(\"{cube__count_i[x: first + 1__count_i .. last, w: first + 1__count_i, y: first].sum()}\");\n"),
        Vec::<&str>::new()
    );
    // `all` alone is a bracket of its own, not part of an index.
    assert_eq!(
        check("    write_output(grid__count_i[x: all + 1, y: first].sum());\n").len(),
        1
    );
    // Each bracket is anchored (R99) and counts positions.
    assert_eq!(
        check("    variable at__count_i range 0 .. 3__count_i := 1__count_i;\n    write_output(grid__count_i[x: first .. first, y: at__count_i].sum());\n"),
        vec!["L0827"]
    );
    // A block has as many dimensions as its ranges: a column is one.
    assert_eq!(
        check("    constant PAIR__COUNT_I := 2__count_i;\n    variable block__count_i[x: 2__count_i, y: 2__count_i] range ? := grid__count_i[x: first .. first + (PAIR__COUNT_I - 1__count_i), y: first + 1__count_i];\n"),
        vec!["L0823"]
    );
    // An argument has its parameter's dimensions (L0411).
    assert_eq!(
        codes("function f__count_i(x__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {\n    return 0;\n} end f__count_i;\nprocedure main(void) {\n    variable grid__count_i[x: 4__count_i, y: 6__count_i] range ? := { all := 1__count_i };\n    write_output(f__count_i(grid__count_i[x: first .. first, y: first .. first]));\n    write_output(\"\\n\");\n    return;\n} end main;\n"),
        vec!["L0411"]
    );
    // Only a view of a variable's array is a place.
    assert_eq!(
        codes("function g__count_i(void) range 0 .. 9__count_i {\n    variable cells__count_i[x: 2__count_i, y: 2__count_i] range ? := { all := 0 };\n    return cells__count_i;\n} end g__count_i;\nprocedure main(void) {\n    g__count_i()[x: first .. first, y: first] := { all := 1__count_i };\n    return;\n} end main;\n"),
        vec!["L0823"]
    );
    // A constant's view is read-only.
    assert_eq!(
        codes("constant GRID__COUNT_I[x: 2__count_i, y: 2__count_i] := {\n    {\n        1__count_i,\n        2__count_i,\n    },\n    {\n        3__count_i,\n        4__count_i,\n    },\n};\nprocedure main(void) {\n    GRID__COUNT_I[x: all, y: first] := { all := 0 };\n    return;\n} end main;\n"),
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
            "function first_of__{param}(x__{param}[] range 0 .. 100__{param}) range 0 .. 100__{param} {{\n    return x__{param}[first];\n}} end first_of__{param};\nprocedure main(void) {{\n    variable grid__metres_i[x: 2__count_i, y: 3__count_i] range 0 .. 100__metres_i := {{ all := 1__metres_i }};\n    write_output(\"{{first_of__{param}(grid__metres_i[x: all, y: first + 1__count_i])}}\");\n    return;\n}} end main;\n"
        )
    };
    // A column of metres is metres.
    assert_eq!(codes_with(&src("metres_i"), &units), Vec::<&str>::new());
    assert_eq!(codes_with(&src("seconds_i"), &units), vec!["L0713"]);
    // A block holds its array's range: copied whole into a narrower one,
    // it is L0725.
    let narrow = main_with(
        "    constant PAIR__COUNT_I := 2__count_i;\n    variable grid__count_i[x: 2__count_i, y: 3__count_i] range 0 .. 100__count_i := { all := 1__count_i };\n    variable small__count_i[x: 2__count_i, y: 2__count_i] range 0 .. 5__count_i := grid__count_i[x: all, y: first .. first + (PAIR__COUNT_I - 1__count_i)];\n    write_output(\"{small__count_i.sum()}\");\n",
    );
    assert_eq!(codes(&narrow), vec!["L0725"]);
    // Stored into a view, a value meets the array's range: a fill value
    // outside it is L0724, an array whose range is wider L0725, and a
    // fill value that may be outside is checked when it is stored.
    let store = view_store;
    assert_eq!(
        codes(&store(
            "    grid__count_i[x: all, y: first .. first + (PAIR__COUNT_I - 1__count_i)] := { all := HUGE__COUNT_I };\n"
        )),
        vec!["L0724"]
    );
    assert_eq!(
        codes(&store(
            "    grid__count_i[x: all, y: first .. first + (PAIR__COUNT_I - 1__count_i)] := wide__count_i;\n"
        )),
        vec!["L0725"]
    );
    assert_eq!(
        run_in(
            &[],
            &store("    grid__count_i[x: all, y: first + 1__count_i] := { all := n__count_i };\n"),
            "main",
            ".".into()
        ),
        Ok("{{1, 7, 1}, {1, 7, 1}}\n".to_string())
    );
    assert_eq!(
        run_in(
            &[],
            &store("    n__count_i := HUGE__COUNT_I;\n    grid__count_i[x: all, y: first + 1__count_i] := { all := n__count_i };\n"),
            "main",
            ".".into()
        ),
        Err(vec!["L1020"])
    );
}

/// Views with no rows (LN-410, LN-433): a grid passed with no rows keeps
/// its column count, and its columns are empty; a fill stored into an
/// empty view stores nothing. The same on every engine.
pub(crate) const EMPTY_VIEWS: &str = r#"constant THREE__COUNT_I := 3__count_i;
function count__count_i(column__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return column__count_i.capacity();
} end count__count_i;
function columns__count_i(grid__count_i[row:, col:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return grid__count_i.col.capacity();
} end columns__count_i;
function first_column__count_i(grid__count_i[row:, col:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return count__count_i(grid__count_i[row: all, col: first]);
} end first_column__count_i;
function last_column__count_i(grid__count_i[row:, col:] range 0 .. 9__count_i) range 0 .. 9__count_i {
    return count__count_i(grid__count_i[row: all, col: last]);
} end last_column__count_i;
procedure main(void) {
    variable g__count_i[row: 3__count_i, col: 2__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    write_output("{columns__count_i(g__count_i[row: first + THREE__COUNT_I .. last, col: all])}");
    write_output("{first_column__count_i(g__count_i[row: first + THREE__COUNT_I .. last, col: all])}");
    write_output("{last_column__count_i(g__count_i[row: first + THREE__COUNT_I .. last, col: all])}");
    write_output("{count__count_i(g__count_i[row: first + THREE__COUNT_I .. last, col: last])}");
    write_output("\n");
    g__count_i[row: first .. first + (THREE__COUNT_I - 1__count_i), col: first .. first - 1__count_i] := { all := 0 };
    g__count_i[row: first + THREE__COUNT_I .. last, col: all] := { all := 0 };
    write_output("{g__count_i[row: first, col: first]}");
    write_output("{g__count_i[row: last, col: last]}");
    write_output("\n");
    return;
} end main;
"#;

pub(crate) const EMPTY_VIEWS_OUTPUT: &str = "2000\n11\n";

/// `last` in a later dimension (LN-430) is that dimension's length less
/// one, whatever the earlier positions are: the stored value is computed
/// first and the bounds are checked at the whole bracket, as with
/// `first`. `body` is the statement using the position.
pub(crate) fn last_in_a_later_dimension(body: &str) -> String {
    format!(
        "constant FIVE__COUNT_I := 5__count_i;\nprocedure main(void) {{\n    variable g__count_i[row: 3__count_i, col: 2__count_i] range 0 .. 9__count_i := {{ all := 0 }};\n    variable at__count_i range 0 .. 9__count_i := FIVE__COUNT_I;\n    variable zero__count_i range 0 .. 9__count_i := 0;\n{body}    return;\n}} end main;\n"
    )
}

#[test]
fn empty_views_keep_their_later_dimensions() {
    assert_eq!(
        run_in(&[], EMPTY_VIEWS, "main", ".".into()),
        Ok(EMPTY_VIEWS_OUTPUT.to_string())
    );
}

#[test]
fn last_in_a_later_dimension_reads_no_row() {
    let store = last_in_a_later_dimension(
        "    g__count_i[row: first + at__count_i, col: last] := 1__count_i rem zero__count_i;\n",
    );
    assert_eq!(
        errors(&store),
        vec![("L1002", "division by zero".to_string(), 6)]
    );
    let read = last_in_a_later_dimension(
        "    write_output(\"{g__count_i[row: first + at__count_i, col: last]}\");\n",
    );
    assert_eq!(
        errors(&read),
        vec![(
            "L1001",
            "first + 5 is past last (first + 2) in dimension 1".to_string(),
            6
        )]
    );
    let fine = last_in_a_later_dimension(
        "    start context_written_2 {\n        constant SHOWN_2__COUNT_I := g__count_i[row: last, col: last] + g__count_i.col.capacity();\n        write_output(\"{SHOWN_2__COUNT_I}\");\n        leave context_written_2;\n    } end context_written_2;\n",
    );
    assert_eq!(run_in(&[], &fine, "main", ".".into()), Ok("2".to_string()));
}

/// A view certain to go past an array of known size is L0726 (LN-431),
/// as a store certain to be outside its range is L0724.
#[test]
fn a_view_always_past_its_array_is_a_check_error() {
    let src = "constant LONG__COUNT_I := 2_147_483_647__count_i;\nprocedure main(void) {\n    variable xs__count_i[2__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n    start loop_each for item__count_i in xs__count_i[first .. first + (LONG__COUNT_I - 1__count_i)] {\n        xs__count_i[first] := item__count_i;\n        restart loop_each;\n    } end loop_each;\n    return;\n} end main;\n";
    let d = crate::front_end(src).1;
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0726");
    assert_eq!(
        d[0].message,
        "the view `xs__count_i[first .. first + LONG__COUNT_I - 1__count_i]` always goes past `xs__count_i`: it starts at 0 and its length is 2147483647, but that dimension of `xs__count_i` has 2 element(s)"
    );
    let grid = |part: &str| {
        format!(
            "constant THREE__COUNT_I := 3__count_i;\n{}",
            main_with(&format!(
                "    variable g__count_i[row: 3__count_i, col: 2__count_i] range 0 .. 9__count_i := {{ all := 0 }};\n    write_output(\"{{g__count_i[{part}].sum()}}\");\n"
            ))
        )
    };
    assert_eq!(
        codes(&grid("row: all, col: first + THREE__COUNT_I")),
        vec!["L0726"]
    );
    assert_eq!(
        codes(&grid(
            "row: first + THREE__COUNT_I .. first + THREE__COUNT_I, col: all"
        )),
        vec!["L0726"]
    );
    // At the end, a view of no elements fits.
    assert!(codes(&grid(
        "row: first + THREE__COUNT_I .. first + (THREE__COUNT_I - 1__count_i), col: all"
    ))
    .is_empty());
}

/// Views written from end to end (LN-010): the end is in the view, `last`
/// runs to the end, an end from the other anchor, an empty view, a view
/// of one element, and a range of bits; the same on the VM and natively.
pub(crate) const ENDS: &str = r#"constant AT__COUNT_I := 2__count_i;
constant WIDTH__COUNT_I := 3__count_i;
constant START__COUNT_I[8__count_i] := {
    10__count_i,
    11__count_i,
    12__count_i,
    13__count_i,
    14__count_i,
    15__count_i,
    16__count_i,
    17__count_i,
};
procedure main(void) {
    variable xs__count_i[8__count_i] range 0 .. 99__count_i := START__COUNT_I;
    variable none__count_i range 0 .. 9__count_i := 0;
    write_output("{xs__count_i[first + AT__COUNT_I .. first + AT__COUNT_I + (WIDTH__COUNT_I - 1__count_i)].sum()}");
    write_output("\n");
    write_output("{xs__count_i[first + AT__COUNT_I .. last].sum()}");
    write_output("\n");
    write_output("{xs__count_i[first + 1__count_i .. last - 1__count_i].sum()}");
    write_output("\n");
    write_output("{xs__count_i[last - 1__count_i .. last].sum()}");
    write_output("\n");
    write_output("{xs__count_i[first + AT__COUNT_I .. first + AT__COUNT_I].sum()}");
    write_output("\n");
    write_output("{xs__count_i[first + AT__COUNT_I .. first + (AT__COUNT_I - 1__count_i)].sum()}");
    write_output("\n");
    write_output("{xs__count_i[first .. first + (none__count_i - 1__count_i)].sum()}");
    write_output("\n");
    xs__count_i[first .. first + 1__count_i] := { all := 0 };
    write_output("{xs__count_i[first .. first + (WIDTH__COUNT_I - 1__count_i)].sum()}");
    write_output("\n");
    return;
} end main;
"#;

pub(crate) const ENDS_OUTPUT: &str = "39\n87\n81\n33\n12\n0\n0\n12\n";

#[test]
fn a_view_is_written_from_its_first_position_to_its_last() {
    assert_eq!(
        run_in(&[], ENDS, "main", ".".into()),
        Ok(ENDS_OUTPUT.to_string())
    );
    let found = |body: &str| -> Vec<(&'static str, String, Option<String>)> {
        crate::front_end(&main_with(body))
            .1
            .into_iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .map(|d| (d.code, d.message, d.help))
            .collect()
    };
    let xs =
        "    variable xs__count_i[8__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n";
    // The forms before LN-010 name the new one.
    assert_eq!(
        found("    variable n__count_i range 0 to 9__count_i := 0;\n"),
        vec![(
            "L0230",
            "a range is written `LOW .. HIGH`".to_string(),
            Some(
                "write `range 0 .. 9__count_i` (LN-010); `to` is the word of `narrow(raw to dest)` only"
                    .to_string()
            ),
        )]
    );
    assert_eq!(
        found(&format!("{xs}    write_output(\"{{xs__count_i[first + 1__count_i for 2__count_i].sum()}}\");\n")),
        vec![(
            "L0231",
            "a view is written `[start .. end]`".to_string(),
            Some("write `[first + 1__count_i .. first + 2__count_i]` (LN-010): both ends are positions, and the end is in the view".to_string()),
        )]
    );
    assert_eq!(
        found(&format!("{xs}    write_output(xs__count_i[first + 1__count_i for all].sum());\n"))[0].2,
        Some("write `[first + 1__count_i .. last]` (LN-010): both ends are positions, and the end is in the view".to_string())
    );
    // An end before one before the start, an end with no anchor, and one
    // with two.
    let d = found(&format!(
        "{xs}    write_output(xs__count_i[first + 1__count_i .. first - 1__count_i].sum());\n"
    ));
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].0, "L0232");
    let d = found(&format!(
        "{xs}    write_output(xs__count_i[first .. 1__count_i].sum());\n"
    ));
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].0, "L0827");
    let d = found(&format!(
        "{xs}    write_output(xs__count_i[first .. first + last].sum());\n"
    ));
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].0, "L0826");
    // `1..5` is three tokens (LN-1127): a range needs no spaces.
    assert!(
        found("    variable n__count_i range 1__count_i..5__count_i := 1__count_i;\n").is_empty()
    );
}

// ----- LN-1103: a constant holds a view -------------------------------------

/// Constants holding views of every kind: a text view whose length is
/// known only when the program runs, one to the end, one of constant
/// length, a column and a block, a view of a module-level array a
/// procedure writes, a view of a call's result, and a view of a held
/// view. The arrays are written after the views are taken, so each
/// constant shows the view as it was: a snapshot (LN-1103).
pub(crate) const HELD_VIEWS: &str = r#"constant FIVE__COUNT_I := 5__count_i;
constant TWO__COUNT_I := 2__count_i;
constant THREE__COUNT_I := 3__count_i;
constant FIFTY__COUNT_I := 50__count_i;
constant SEVEN__COUNT_I := 7__count_i;
variable shared__count_i[6__count_i] range 0 .. 100__count_i := { all := 1__count_i };

procedure bump(void) {
    shared__count_i[first + 1__count_i] := FIFTY__COUNT_I;
    return;
} end bump;

function total__count_i(xs__count_i[] range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    return xs__count_i.sum();
} end total__count_i;

function greeting__text(void) {
    return "hey there";
} end greeting__text;

procedure main(void) {
    variable input__text[20__count_i] := "hello world";
    variable grid__count_i[x: 3__count_i, y: 4__count_i] range 0 .. 100__count_i := { all := 1__count_i };
    variable at__count_i range 0 .. 19__count_i := FIVE__COUNT_I + 1__count_i;
    variable n__count_i range 1__count_i .. 14__count_i := FIVE__COUNT_I;
    constant WORD__TEXT := input__text[first + at__count_i .. first + at__count_i + (n__count_i - 1__count_i)];
    constant REST__TEXT := input__text[first + at__count_i .. last];
    constant HEAD__TEXT := input__text[first .. first + (FIVE__COUNT_I - 1__count_i)];
    constant COLUMN__COUNT_I := grid__count_i[x: all, y: first + (at__count_i - (TWO__COUNT_I + TWO__COUNT_I))];
    constant BLOCK__COUNT_I := grid__count_i[x: first + 1__count_i .. last, y: first + 1__count_i .. first + TWO__COUNT_I];
    constant SOME__COUNT_I := shared__count_i[first + 1__count_i .. first + (at__count_i - THREE__COUNT_I)];
    constant GREET__TEXT := greeting__text()[first + (TWO__COUNT_I + TWO__COUNT_I) .. last];
    constant PART__TEXT := REST__TEXT[first + 1__count_i .. last];
    input__text[first + at__count_i] := "W";
    input__text[first] := "J";
    at__count_i := 0;
    n__count_i := 1__count_i;
    grid__count_i[x: first + 1__count_i, y: all] := { all := SEVEN__COUNT_I };
    bump();
    write_output("{WORD__TEXT} {WORD__TEXT.capacity()} {WORD__TEXT[first + 1__count_i]} {WORD__TEXT[last]}\n");
    write_output("{REST__TEXT} {REST__TEXT.capacity()} {REST__TEXT.used()} {HEAD__TEXT} {PART__TEXT}\n");
    write_output("{input__text}\n");
    write_output("{total__count_i(COLUMN__COUNT_I)} {COLUMN__COUNT_I.capacity()}\n");
    write_output("{total__count_i(BLOCK__COUNT_I[x: first, y: all])} {BLOCK__COUNT_I.x.capacity()} {BLOCK__COUNT_I.y.capacity()}\n");
    write_output("{total__count_i(SOME__COUNT_I)} {total__count_i(shared__count_i)}\n");
    write_output("{GREET__TEXT}\n");
    start context_same if WORD__TEXT == "world" {
        write_output("same\n");
        leave context_same;
    } end context_same;
    start loop_each for c__character in WORD__TEXT[first .. first + 1__count_i] {
        write_output("{c__character}");
        restart loop_each;
    } end loop_each;
    write_output("\n");
    return;
} end main;
"#;

pub(crate) const HELD_VIEWS_OUTPUT: &str =
    "world 5 o d\nworld 5 5 hello orld\nJello World\n3 3\n2 2 2\n3 55\nthere\nsame\nwo\n";

#[test]
fn a_constant_holds_a_snapshot_of_a_view() {
    assert_eq!(
        run_in(&[], HELD_VIEWS, "main", ".".into()),
        Ok(HELD_VIEWS_OUTPUT.to_string())
    );
}

/// The declarations of constants holding views in `src`'s IR, in order:
/// `None` where the view is read in place, the copy's elements where it
/// is copied (LN-1103).
fn held_views(src: &str) -> Vec<Option<u64>> {
    let (program, diags) = crate::front_end(src);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != crate::diag::Severity::Error),
        "{diags:#?}"
    );
    let ir = crate::ir::lower(&program);
    ir.code
        .iter()
        .filter_map(|op| match op {
            crate::ir::Op::DeclareView(_, copy) => Some(*copy),
            _ => None,
        })
        .collect()
}

/// `lane ir`'s text of `src`.
fn ir_text(src: &str) -> String {
    let (program, _) = crate::front_end(src);
    crate::ir::print(&crate::ir::lower(&program), "held.lane", "main")
}

/// A view of an array nothing writes while the constant is in scope is
/// read in place: no copy, and `lane ir` says so; one the block writes
/// later is copied, into storage of the viewed array's capacity.
#[test]
fn a_held_view_is_copied_only_when_its_array_is_written() {
    assert_eq!(
        held_views(HELD_VIEWS),
        vec![
            Some(20),
            Some(20),
            Some(20),
            Some(12),
            Some(12),
            Some(6),
            None,
            None
        ]
    );
    let read_only = "procedure main(void) {
    variable input__text[20__count_i] := \"hello world\";
    constant WORD__TEXT := input__text[first + 1__count_i .. last];
    write_output(\"{WORD__TEXT}\\n\");
    return;
} end main;
";
    assert_eq!(held_views(read_only), vec![None]);
    let shown = ir_text(read_only);
    assert!(shown.contains("declare_view L1 in place"), "{shown}");
    assert_eq!(
        run_in(&[], read_only, "main", ".".into()),
        Ok("ello world\n".to_string())
    );
    // Written in a nested block, later: copied.
    let written = read_only.replace(
        "    write_output(\"{WORD__TEXT}\\n\");\n",
        "    start context_x if WORD__TEXT.used() > 1__count_i {\n        input__text[first + 1__count_i] := \"J\";\n        leave context_x;\n    } end context_x;\n    write_output(\"{WORD__TEXT}\\n\");\n",
    );
    assert_eq!(held_views(&written), vec![Some(20)]);
    let shown = ir_text(&written);
    assert!(
        shown.contains("declare_view L1 copied (20 elements)"),
        "{shown}"
    );
    assert_eq!(
        run_in(&[], &written, "main", ".".into()),
        Ok("ello world\n".to_string())
    );
}

/// A held view's brackets are checked once, where it is declared: one
/// out of bounds stops there, on the VM and natively.
#[test]
fn a_held_view_is_checked_where_it_is_declared() {
    let src = "constant LONG__COUNT_I := 30__count_i;
procedure main(void) {
    variable input__text[20__count_i] := \"hello world\";
    variable n__count_i range 0 .. 40__count_i := LONG__COUNT_I;
    constant WORD__TEXT := input__text[first + 1__count_i .. first + n__count_i];
    write_output(\"{WORD__TEXT}\\n\");
    return;
} end main;
";
    let e = errors(src);
    assert_eq!(e.len(), 1, "{e:?}");
    assert_eq!((e[0].0, e[0].2), ("L1001", 5));
}

/// The copy is in the frame, so the stack the native build reports
/// grows by the viewed array's capacity (the report rounds up to 64 KiB),
/// and `lane timing` costs the declaration once per element of it; read
/// in place, neither does.
#[test]
fn a_held_views_copy_counts_in_stack_and_timing() {
    let src = |write: &str| {
        format!(
            "procedure held(void) {{
    variable input__text[200_000__count_i] := \"hello world\";
    constant WORD__TEXT := input__text[first + 1__count_i .. last];
{write}    write_output(\"{{WORD__TEXT}}\\n\");
    return;
}} end held;

procedure main(void) {{
    held();
    return;
}} end main;
"
        )
    };
    let in_place = src("");
    let copied = src("    input__text[first] := \"J\";\n");
    let stack = |s: &str| {
        let (program, diags) = crate::front_end(s);
        assert!(
            diags
                .iter()
                .all(|d| d.severity != crate::diag::Severity::Error),
            "{diags:#?}"
        );
        crate::native::codegen::build(&program, "main", "held.lane", s)
            .unwrap()
            .stack_bytes
    };
    assert!(
        stack(&copied) + 0x1_0000 >= stack(&in_place) + 200_000,
        "{} {}",
        stack(&copied),
        stack(&in_place)
    );
    let wcet = |s: &str| {
        let (program, _) = crate::front_end(s);
        let ir = crate::ir::lower(&program);
        let costs = crate::timing::Costs::defaults();
        let mut w = crate::timing::Wcet::new(&ir, &costs, &program.ranges);
        let k = ir.funcs.iter().position(|f| f.name == "held").unwrap();
        w.of(k as u32).unwrap()
    };
    assert!(
        wcet(&copied) >= wcet(&in_place) + 200_000,
        "{} {}",
        wcet(&copied),
        wcet(&in_place)
    );
}

/// A held view is a constant: it can't be assigned to, and reads as any
/// array does.
#[test]
fn a_held_view_is_read_only() {
    let prog = |line: &str| {
        format!("procedure main(void) {{\n    variable input__text[20__count_i] := \"hello world\";\n    constant WORD__TEXT := input__text[first + 1__count_i .. last];\n{line}    return;\n}} end main;\n")
    };
    assert_eq!(
        codes(&prog("    WORD__TEXT[first] := \"x\";\n")),
        vec!["L0606"]
    );
    assert!(codes(&prog("    write_output(\"{WORD__TEXT}\");\n")).is_empty());
}

/// An empty view held by a constant, its length a constant 0 (found by
/// the fuzz generator): a dimension of no elements, not a size of 0.
#[test]
fn a_held_view_may_be_empty() {
    let src = "procedure main(void) {
    variable xs__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    constant NONE__COUNT_I := xs__count_i[first .. first + (0 - 1__count_i)];
    write_output(\"{NONE__COUNT_I.capacity()} {xs__count_i.sum()}\\n\");
    xs__count_i[first] := 0;
    write_output(\"{NONE__COUNT_I.sum()}\\n\");
    return;
} end main;
";
    assert_eq!(
        run_in(&[], src, "main", ".".into()),
        Ok("0 3\n0\n".to_string())
    );
}

// ----- LN-058: a local takes a parameter's shape ----------------------------

/// Locals of their parameters' shapes, `[same as xs]`: a one-dimensional
/// array, a text, and a grid with named dimensions, each sized from the
/// routine's `-- requires` and written without changing the caller's
/// array (LN-058).
pub(crate) const SAME_AS: &str = r#"constant MAX__COUNT_I := 8__count_i;
constant SIDE__COUNT_I := 4__count_i;

function ends__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 18__count_i
-- requires xs__count_i.capacity() <= MAX__COUNT_I;
{
    variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;
    copy__count_i[first] := 9__count_i;
    return copy__count_i[first] + copy__count_i[last];
} end ends__count_i;

function shouted__count_i(line__text[]) range 0 .. 9_999__count_i
-- requires line__text.capacity() < 20__count_i;
{
    variable copy__text[same as line__text] := line__text;
    copy__text[first] := "J";
    return (character_code(copy__text[first]) * 10__count_i) + copy__text.used();
} end shouted__count_i;

function corner__count_i(grid__count_i[x:, y:] range 0 .. 9__count_i) range 0 .. 99__count_i
-- requires (grid__count_i.x.capacity() <= SIDE__COUNT_I) and (grid__count_i.y.capacity() == 3__count_i);
{
    variable copy__count_i[same as grid__count_i] range 0 .. 9__count_i := grid__count_i;
    copy__count_i[x: last, y: last] := 7__count_i;
    return (copy__count_i[x: last, y: last] * 10__count_i) + copy__count_i.y.capacity();
} end corner__count_i;

procedure main(void) {
    variable values__count_i[3__count_i] range 0 .. 9__count_i := { all := 2__count_i };
    variable line__text[12__count_i] := "hello";
    variable grid__count_i[x: 2__count_i, y: 3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    constant S__COUNT_I := ends__count_i(values__count_i);
    constant HEAD__COUNT_I := values__count_i[first];
    constant C__COUNT_I := corner__count_i(grid__count_i);
    constant LAST__COUNT_I := grid__count_i[x: last, y: last];
    write_output("{S__COUNT_I} {HEAD__COUNT_I}\n");
    write_output("{shouted__count_i(line__text)} {line__text}\n");
    write_output("{C__COUNT_I} {LAST__COUNT_I}\n");
    return;
} end main;
"#;

pub(crate) const SAME_AS_OUTPUT: &str = "11 2\n745 hello\n73 1\n";

/// The copies run on the VM and natively, each in storage of the most
/// its parameter's `-- requires` allows: 8 elements, 19 characters, and
/// 4 by 3 (LN-058).
#[test]
fn a_local_takes_a_parameters_shape() {
    assert_eq!(
        run_in(&[], SAME_AS, "main", ".".into()),
        Ok(SAME_AS_OUTPUT.to_string())
    );
    assert_eq!(held_views(SAME_AS), vec![Some(8), Some(19), Some(12)]);
}

/// `[same as ...]` naming no array parameter, or starting from another
/// value, is L0868 and only that; a parameter whose most isn't stated is
/// L0869; a fixed-size copy of a parameter whose length isn't stated
/// equal is L0877, and stated, it checks (LN-058, LN-1652).
#[test]
fn a_shape_names_an_array_parameter_whose_most_is_stated() {
    let routine = |requires: &str, decl: &str| {
        format!(
            "function f__count_i(xs__count_i[] range 0 .. 9__count_i, n__count_i range 0 .. 9__count_i) range 0 .. 9__count_i\n{requires}{{\n    {decl}\n    return n__count_i;\n}} end f__count_i;\n"
        )
    };
    let stated = "-- requires xs__count_i.capacity() <= 4__count_i;\n";
    for decl in [
        "variable copy__count_i[same as ys__count_i] range 0 .. 9__count_i := xs__count_i;",
        "variable copy__count_i[same as n__count_i] range 0 .. 9__count_i := xs__count_i;",
        "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := { all := 0 };",
    ] {
        assert_eq!(codes(&routine(stated, decl)), vec!["L0868"], "{decl}");
    }
    assert_eq!(
        codes(
            "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := { all := 0 };\n"
        ),
        vec!["L0868"]
    );
    let copy = "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;";
    assert_eq!(codes(&routine("", copy)), vec!["L0869"]);
    assert!(codes(&routine(stated, copy)).is_empty());
    let fixed = "variable copy__count_i[4__count_i] range 0 .. 9__count_i := xs__count_i;";
    assert_eq!(codes(&routine(stated, fixed)), vec!["L0877"]);
    let equal = "-- requires xs__count_i.capacity() == 4__count_i;\n";
    assert!(codes(&routine(equal, fixed)).is_empty());
    // Text is copied by what it holds.
    let text = "function g__count_i(line__text[]) range 0 .. 99__count_i {\n    variable copy__text[80__count_i] := line__text;\n    return copy__text.used();\n} end g__count_i;\n";
    assert!(codes(text).is_empty());
}

// ----- LN-1482: a position isn't printed -------------------------------------

/// A position in a hole, nullable or not, is L0867, whose help prints
/// how far it is from `first`; that count prints (LN-1482).
#[test]
fn a_position_is_printed_as_its_distance_from_first() {
    let src = main_with(
        "    variable line__text[20__count_i] := \"ab,cd\";\n    constant COMMA__INDEX_I_N := line__text.find(\",\");\n    variable at__index_i range ? := first + 1__count_i;\n    write_output(\"{COMMA__INDEX_I_N} {at__index_i}\\n\");\n",
    );
    let (_, diags) = crate::front_end(&src);
    let found: Vec<(&str, String)> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| (d.code, d.help.clone().unwrap_or_default()))
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found.iter().all(|(c, _)| *c == "L0867"), "{found:?}");
    assert!(found[0]
        .1
        .contains("constant COMMA__COUNT_I := COMMA__INDEX_I_N - first;"));
    assert!(found[0].1.contains("is not null"));
    assert!(found[1]
        .1
        .contains("constant AT__COUNT_I := at__index_i - first;"));
    let fixed = main_with(
        "    variable line__text[20__count_i] := \"ab,cd\";\n    constant COMMA__INDEX_I_N := line__text.find(\",\");\n    start context_found if COMMA__INDEX_I_N is not null {\n        constant COMMA__COUNT_I := COMMA__INDEX_I_N - first;\n        write_output(\"{COMMA__COUNT_I}\\n\");\n        leave context_found;\n    } end context_found;\n",
    );
    assert_eq!(
        run_in(&[], &fixed, "main", ".".into()),
        Ok("2\n".to_string())
    );
}
