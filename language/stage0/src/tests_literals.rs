//! Tests of R101's `reading` keyword, R108's named numbers, and R109's
//! constant sizes. Programs run on the VM and natively here
//! (`tests::run_in`, which must agree), and on Linux too in
//! `native/differential.rs`.

use crate::diag::Diagnostic;
use crate::tests::run_in;
use crate::Recipe;

fn diags_with(recipes: &[Recipe], src: &str) -> Vec<Diagnostic> {
    crate::front_end_with(src, recipes).1
}

fn diags(src: &str) -> Vec<Diagnostic> {
    diags_with(&[], src)
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

fn recipe(source: &str) -> Vec<Recipe> {
    vec![Recipe {
        file: "readings.recipe".into(),
        source: source.into(),
    }]
}

pub(crate) const READINGS: &str = "unit kelvin;\nunit rankine equals 5/9 * kelvin;\nunit celsius is reading of kelvin offset 27_315/100;\nunit fahrenheit is reading of rankine offset 45_967/100;\n";

// ----- R101: `reading`, reserved everywhere ---------------------------

/// A reading scale declared with `reading` converts by scale and offset.
pub(crate) const READING_PROGRAM: &str = "procedure main(void) {
    constant BOILING__CELSIUS_I := 100;
    variable hot__fahrenheit_i range ? := BOILING__CELSIUS_I.round_nearest_even();
    variable rise__kelvin_i range ? := BOILING__CELSIUS_I - BOILING__CELSIUS_I;
    write_output(\"{hot__fahrenheit_i}\\n\");
    write_output(\"{rise__kelvin_i}\\n\");
    return;
}
";

#[test]
fn a_reading_scale_is_declared_with_reading() {
    let r = recipe(READINGS);
    let d = diags_with(&r, READING_PROGRAM);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&r, READING_PROGRAM, "main", ".".into()),
        Ok("212\n0\n".to_string())
    );
}

#[test]
fn the_old_point_form_names_reading() {
    let r = recipe(&READINGS.replace("celsius is reading of", "celsius is point of"));
    let d = diags_with(&r, READING_PROGRAM);
    let old = d.iter().find(|d| d.code == "L0850").expect("L0850");
    assert!(old.message.contains("`reading`, not `point`"), "{old:#?}");
    assert!(
        old.help
            .as_deref()
            .is_some_and(|h| h.contains("unit celsius is reading of")),
        "{old:#?}"
    );
    // Only the one error: the declaration is read as the reading scale
    // it meant.
    assert_eq!(d.len(), 1, "{d:#?}");
}

#[test]
fn reading_of_and_offset_are_reserved_in_any_case() {
    for (source, word) in [
        (
            "record reading {\n    x__count_i range 0 .. 9;\n}\n",
            "reading",
        ),
        (
            "record OFFSET {\n    x__count_i range 0 .. 9;\n}\n",
            "offset",
        ),
        ("choice of {\n    A__OF,\n}\n", "of"),
    ] {
        let d = diags_with(&recipe(source), "procedure main(void) {\n    return;\n}\n");
        assert!(
            d.iter()
                .any(|d| d.code == "L0201" && d.message.contains(&format!("keyword `{word}`"))),
            "{source}: {d:#?}"
        );
    }
    // `point` is an ordinary name now.
    let d = diags_with(
        &recipe("record point {\n    x__count_i range 0 .. 9;\n}\n"),
        "procedure main(void) {\n    return;\n}\n",
    );
    assert!(d.is_empty(), "{d:#?}");
}

// ----- R108: numbers in expressions are named --------------------------

/// Every place a number literal may appear, and `0`, `1`, `-1`,
/// characters, and text in expressions.
pub(crate) const NAMED_NUMBERS: &str = "constant LETTERS__COUNT_I := 26;
constant LIMITS__COUNT_I[3] := {
    10,
    20,
    30,
};
constant LOW_BYTE__BITS32 := 0xFF;
constant SHIFT__COUNT_I := 4 * 2;
constant PATTERN__COUNT_I := 4660;

function last_letter__character(word__text[]) {
    return word__text[last];
}

function clamp__count_i(x__count_i range -100 .. 100) range -1 .. 99
-- requires x__count_i >= -1;
{
    return -1 if x__count_i < 0;
    return x__count_i - 1;
}

procedure main(void) {
    variable word__text[LETTERS__COUNT_I] := \"abc\";
    variable total__count_i range 0 .. 1000 := 0;
    variable mask__bits32 := to_bits32(PATTERN__COUNT_I);
    start context_letters if context_letters.restarts() < LETTERS__COUNT_I {
        total__count_i := total__count_i + 1;
        restart context_letters;
    } end context_letters
    write_output(\"{total__count_i}\\n\");
    start context_written_1 {
        constant SHOWN_1__COUNT_I := LIMITS__COUNT_I[last] - LIMITS__COUNT_I[first + 1];
        write_output(\"{SHOWN_1__COUNT_I}\");
        leave context_written_1;
    } end context_written_1
    write_output(\"\\n\");
    write_output(\"{to_count((mask__bits32 >> SHIFT__COUNT_I) and LOW_BYTE__BITS32)}\");
    write_output(\"\\n\");
    write_output(\"{clamp__count_i(-1)}\");
    write_output(\"\\n\");
    write_output(\"{clamp__count_i(LETTERS__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(last_letter__character(word__text[first .. first]));
    write_output(\"\\n\");
    write_output(word__text[first + 1 .. first + (word__text.used() - 1)]);
    write_output(\"\\n\");
    return;
}
";

#[test]
fn numbers_are_written_where_they_are_named_or_sized() {
    let d = diags(NAMED_NUMBERS);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&[], NAMED_NUMBERS, "main", ".".into()),
        Ok("26\n10\n18\n-1\n25\na\nbc\n".to_string())
    );
}

#[test]
fn a_number_anywhere_else_is_l0851() {
    let decls = "    variable x__count_i range -100 .. 100 := 0;\n    variable b__bits32 := to_bits32(0);\n    variable word__text[8] := \"abcdefgh\";\n";
    for (line, shown) in [
        ("    x__count_i := x__count_i + 26;\n", "26"),
        ("    x__count_i := -2;\n", "2"),
        ("    write_output(word__text[first + 2]);\n", "2"),
        ("    write_output(word__text[first + 1 .. first + 3]);\n", "3"),
        ("    start context_x if context_x.restarts() < 10 {\n        restart context_x;\n    } end context_x\n", "10"),
        ("    b__bits32 := b__bits32 and 0xFF;\n", "0xFF"),
        ("    b__bits32 := b__bits32 << 8;\n", "8"),
        ("    b__bits32 := to_bits32(12_345);\n", "12_345"),
    ] {
        let src = crate::tests::main_with(&format!("{decls}{line}"));
        let d = diags(&src);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0851"],
            "{line}: {d:#?}"
        );
        assert_eq!(
            d[0].message,
            format!("`{shown}` is a number in an expression: name it"),
            "{line}"
        );
    }
    // A variable's initializer, a fill, a contract, and a return are
    // expressions too.
    let f = "function f__count_i(x__count_i range 0 .. 100) range 0 .. 100\n-- requires x__count_i < 50;\n{\n    variable y__count_i range ? := 7;\n    variable z__count_i[4] range ? := { all := 3 };\n    return 5 if y__count_i == z__count_i[first];\n    return x__count_i;\n}\n";
    assert_eq!(codes(f), vec!["L0851"; 4]);
    // A constant may hold numbers, even beside variables, and so may a
    // module-level constant's record literal and list.
    let ok = "procedure main(void) {\n    variable x__count_i range 0 .. 9 := 0;\n    constant NEXT__COUNT_I := x__count_i + 2;\n    write_output(\"{NEXT__COUNT_I}\\n\");\n    return;\n}\n";
    assert!(codes(ok).is_empty());
}

#[test]
fn the_fix_suggests_a_constant_in_the_neighbours_unit() {
    let units = recipe("unit metres;\n");
    let src = crate::tests::main_with(
        "    variable d__metres_i range 0 .. 100 := 0;\n    d__metres_i := d__metres_i + 26;\n",
    );
    let d = diags_with(&units, &src);
    assert_eq!(d.len(), 1, "{d:#?}");
    let help = d[0].help.as_deref().unwrap_or_default();
    assert!(
        help.contains("`constant MEANING__METRES_I := 26;`"),
        "{help}"
    );
    assert!(help.contains("R108"), "{help}");
    let bits = crate::tests::main_with(
        "    variable b__bits8 := to_bits8(0);\n    b__bits8 := b__bits8 xor 0x0F;\n",
    );
    let help = diags(&bits)[0].help.clone().unwrap_or_default();
    assert!(help.contains("`constant MEANING__BITS8 := 0xF;`"), "{help}");
}

// ----- R109: a constant takes its size from its value -----------------

/// Constants without written sizes, sized from a text literal, a call,
/// another constant, and a view of constant length. (A list of texts is
/// an array of texts, which names a text type, L0243.)
pub(crate) const SIZED_CONSTANTS: &str = "constant WIDTH__COUNT_I := 8;
constant GREETING__TEXT := \"hello\";
constant PART__COUNT_I := 3;

function padded__text(word__text[]) {
    variable out__text[WIDTH__COUNT_I] := word__text;
    return out__text;
}

function shouted__text(word__text[]) {
    return padded__text(word__text);
}

procedure main(void) {
    constant LOUD__TEXT := shouted__text(\"hi\");
    constant ALSO__TEXT := GREETING__TEXT;
    constant PART__TEXT := GREETING__TEXT[first + 1 .. first + PART__COUNT_I];

    write_output(LOUD__TEXT[first + 1]);
    write_output(\"\\n\");
    write_output(\"{LOUD__TEXT.capacity()}\");
    write_output(\"\\n\");
    write_output(ALSO__TEXT[last]);
    write_output(\"\\n\");
    write_output(\"{PART__TEXT}\\n\");
    write_output(\"{PART__TEXT.capacity()}\");
    write_output(\"\\n\");
    return;
}
";

#[test]
fn a_constant_takes_its_size_from_its_value() {
    let d = diags(SIZED_CONSTANTS);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&[], SIZED_CONSTANTS, "main", ".".into()),
        Ok("i\n8\no\nell\n3\n".to_string())
    );
}

#[test]
fn a_size_known_only_when_running_is_l0852() {
    for (decl, why) in [
        (
            "    constant ECHOED__TEXT := echoed__text(\"hi\");\n",
            "`echoed__text` returns an array whose size isn't known when compiling (`word__text` is a parameter written `[]`, so its length comes from the caller)",
        ),
        (
            "    constant INPUT__TEXT := read_file(\"input.txt\");\n",
            "`read_file` gives text whose length is known only when the program runs",
        ),
    ] {
        let src = format!("constant GREETING__TEXT := \"hello\";\n\nfunction echoed__text(word__text[]) {{\n    return word__text;\n}}\n\nprocedure main(void) {{\n{decl}    return;\n}}\n");
        let d = diags(&src);
        let e = d.iter().find(|d| d.code == "L0852").expect("L0852");
        assert!(e.message.contains(why), "{}", e.message);
        assert!(
            e.help
                .as_deref()
                .is_some_and(|h| h.contains("R109") && h.contains("[N]")),
            "{e:#?}"
        );
    }
}

/// LN-1103: a constant in a block holds a view whose length is known
/// only when the program runs; a module-level one is still L0852, which
/// says where it may go.
#[test]
fn a_view_to_the_end_is_held_in_a_block_and_l0852_at_module_level() {
    let src = "constant GREETING__TEXT := \"hello\";\nconstant TAIL__TEXT := GREETING__TEXT[first + 1 .. last];\n\nprocedure main(void) {\n    return;\n}\n";
    let d = diags(src);
    let e = d.iter().find(|d| d.code == "L0852").expect("L0852");
    assert!(
        e.message
            .contains("a view `.. last` runs to the end of its array")
            && e.message.contains("LN-1103"),
        "{}",
        e.message
    );
    let src = "constant GREETING__TEXT := \"hello\";\n\nprocedure main(void) {\n    constant TAIL__TEXT := GREETING__TEXT[first + 1 .. last];\n    write_output(\"{TAIL__TEXT} {TAIL__TEXT.capacity()}\\n\");\n    return;\n}\n";
    assert_eq!(
        crate::tests::run_in(&[], src, "main", ".".into()),
        Ok("ello 4\n".to_string())
    );
}

/// LN-731: a named literal (LN-317), decided and not built (LN-1144), is
/// one L0106 that says so and what to write today: not also a suffix, a
/// grouping, or a number that needs a name.
#[test]
fn a_named_literal_is_one_l0106() {
    let decls = "    variable x__count_i range -100 .. 100 := 0;\n";
    for (line, help) in [
        (
            "    x__count_i := x__count_i + 1__count_i;\n",
            "write the number alone today: `x__count_i + 1` (R108)",
        ),
        (
            "    x__count_i := x__count_i + 5__count_i;\n",
            "`constant STEP__COUNT_I := 5;`, then `x__count_i + STEP__COUNT_I`",
        ),
    ] {
        let src = crate::tests::main_with(&format!("{decls}{line}"));
        let d = diags(&src);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0106"],
            "{line}: {d:#?}"
        );
        assert!(
            d[0].message
                .contains("decided but not built yet (LN-317, LN-1144)"),
            "{d:#?}"
        );
        assert!(
            d[0].help.as_deref().is_some_and(|h| h.contains(help)),
            "{d:#?}"
        );
    }
    // `1__0` is the number 10 grouped wrongly, not a named literal.
    let src = crate::tests::main_with(&format!("{decls}    x__count_i := 1__0;\n"));
    assert_eq!(codes(&src), vec!["L0106", "L0107", "L0851"]);
}
