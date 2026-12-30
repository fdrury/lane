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
    constant BOILING__CELSIUS_I := 100__celsius_i;
    variable hot__fahrenheit_i range ? := BOILING__CELSIUS_I.round_nearest_even();
    variable rise__kelvin_i range ? := BOILING__CELSIUS_I - BOILING__CELSIUS_I;
    write_output(\"{hot__fahrenheit_i}\\n\");
    write_output(\"{rise__kelvin_i}\\n\");
    return;
} end main;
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
            "record reading {\n    x__count_i range 0 .. 9__count_i;\n}\n",
            "reading",
        ),
        (
            "record OFFSET {\n    x__count_i range 0 .. 9__count_i;\n}\n",
            "offset",
        ),
        ("choice of {\n    A__OF,\n}\n", "of"),
    ] {
        let d = diags_with(
            &recipe(source),
            "procedure main(void) {\n    return;\n} end main;\n",
        );
        assert!(
            d.iter()
                .any(|d| d.code == "L0201" && d.message.contains(&format!("keyword `{word}`"))),
            "{source}: {d:#?}"
        );
    }
    // `point` is an ordinary name now.
    let d = diags_with(
        &recipe("record point {\n    x__count_i range 0 .. 9__count_i;\n}\n"),
        "procedure main(void) {\n    return;\n} end main;\n",
    );
    assert!(d.is_empty(), "{d:#?}");
}

// ----- R108: numbers in expressions are named --------------------------

/// Every place a number literal may appear, and `0`, `1`, `-1`,
/// characters, and text in expressions.
pub(crate) const NAMED_NUMBERS: &str = "constant LETTERS__COUNT_I := 26__count_i;
constant LIMITS__COUNT_I[3__count_i] := {
    10__count_i,
    20__count_i,
    30__count_i,
};
constant LOW_BYTE__BITS32 := 0xFF;
constant SHIFT__COUNT_I := 4__count_i * 2__count_i;
constant PATTERN__COUNT_I := 4_660__count_i;

function last_letter__character(word__text[]) {
    return word__text[last];
} end last_letter__character;

function clamp__count_i(x__count_i range -100__count_i .. 100__count_i) range -1__count_i .. 99__count_i
-- requires x__count_i >= -1__count_i;
{
    return -1__count_i if x__count_i < 0;
    return x__count_i - 1__count_i;
} end clamp__count_i;

procedure main(void) {
    variable word__text[LETTERS__COUNT_I] := \"abc\";
    variable total__count_i range 0 .. 1_000__count_i := 0;
    variable mask__bits32 := to_bits32(PATTERN__COUNT_I);
    start loop_letters if loop_letters.restarts() < LETTERS__COUNT_I {
        total__count_i := total__count_i + 1__count_i;
        restart loop_letters;
    } end loop_letters;
    write_output(\"{total__count_i}\\n\");
    start context_written_1 {
        constant SHOWN_1__COUNT_I := LIMITS__COUNT_I[last] - LIMITS__COUNT_I[first + 1__count_i];
        write_output(\"{SHOWN_1__COUNT_I}\");
        leave context_written_1;
    } end context_written_1;
    write_output(\"\\n\");
    write_output(\"{to_count((mask__bits32 >> SHIFT__COUNT_I) and LOW_BYTE__BITS32)}\");
    write_output(\"\\n\");
    write_output(\"{clamp__count_i(-1__count_i)}\");
    write_output(\"\\n\");
    write_output(\"{clamp__count_i(LETTERS__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(last_letter__character(word__text[first .. first]));
    write_output(\"\\n\");
    write_output(word__text[first + 1__count_i .. first + (word__text.used() - 1__count_i)]);
    write_output(\"\\n\");
    return;
} end main;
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
fn a_bare_number_is_l0311_with_its_named_form() {
    let units = recipe("unit metres;\nunit seconds;\nunit kelvin;\nunit celsius is reading of kelvin offset 27_315/100;\n");
    let decls = "    variable x__count_i range -100__count_i .. 100__count_i := 0;\n    variable d__metres_i range 0 .. 1_000__metres_i := 0;\n    variable t__celsius_i range -40__celsius_i .. 50__celsius_i := 0;\n    variable f__metres_f := 0.0f;\n    variable b__bits32 := to_bits32(0);\n    variable word__text[8__count_i] := \"abcdefgh\";\n";
    for (line, shown, named) in [
        ("    x__count_i := x__count_i + 26;\n", "26", "26__count_i"),
        ("    x__count_i := -2;\n", "2", "2__count_i"),
        ("    d__metres_i := d__metres_i + 5;\n", "5", "5__metres_i"),
        ("    d__metres_i := d__metres_i * 2;\n", "2", "2__count_i"),
        ("    t__celsius_i := t__celsius_i - 5;\n", "5", "5__kelvin_i"),
        ("    f__metres_f := f__metres_f * 0.5f;\n", "0.5f", "0.5__count_f"),
        ("    write_output(word__text[first + 2]);\n", "2", "2__count_i"),
        ("    start loop_x if loop_x.restarts() < 10 {\n        restart loop_x;\n    } end loop_x;\n", "10", "10__count_i"),
        ("    b__bits32 := b__bits32 << 8;\n", "8", "8__count_i"),
        ("    b__bits32 := to_bits32(12_345);\n", "12_345", "12_345__count_i"),
    ] {
        let src = crate::tests::main_with(&format!("{decls}{line}"));
        let d = diags_with(&units, &src);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0311"],
            "{line}: {d:#?}"
        );
        let shown_f = if shown.ends_with('f') { shown.to_string() } else { crate::lexer::show_int(&shown.replace('_', "")) };
        assert_eq!(d[0].message, format!("`{shown_f}` is a number without its name"), "{line}");
        let help = d[0].help.as_deref().unwrap_or_default();
        assert!(help.contains(&format!("write `{named}`")), "{line}: {help}");
    }
    // A declaration's numbers carry their names too: a range's bounds, a
    // size, a constant's value, and a contract's bound.
    let f = "constant LIMIT__COUNT_I := 50;\nfunction f__count_i(x__count_i range 0 .. 100) range 0 .. 100__count_i\n-- requires x__count_i < 50;\n{\n    variable z__count_i[4] range ? := { all := 0 };\n    return x__count_i;\n} end f__count_i;\n";
    assert_eq!(codes(f), vec!["L0311"; 4]);
    // A bit pattern has no unit: it is a constant's value, and only 0 and
    // 1 are written in an expression (L0851).
    let src = crate::tests::main_with(&format!("{decls}    b__bits32 := b__bits32 and 0xFF;\n"));
    let d = diags_with(&units, &src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0851"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap_or_default()
        .contains("`constant MEANING__BITS32 := 0xFF;`"));
}

#[test]
fn a_named_number_is_a_value_of_its_unit() {
    let units = recipe(
        "unit metres;\nunit kilometres equals 1_000 * metres;\nunit seconds;\nunit volts;\n",
    );
    let decls = "    variable d__metres_i range 0 .. 100_000__metres_i := 0;\n    variable v__volts_q range -100__volts_q .. 100__volts_q delta 0.01 := 0;\n";
    let check = |line: &str| {
        let src = crate::tests::main_with(&format!("{decls}{line}"));
        diags_with(&units, &src)
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };
    for fine in [
        "    d__metres_i := d__metres_i + 5__metres_i;\n",
        "    d__metres_i := 2__kilometres_i;\n",
        "    d__metres_i := d__metres_i * 2__count_i;\n",
        "    v__volts_q := v__volts_q + 1.25__volts_q;\n",
        "    v__volts_q := 5__volts_q;\n",
        "    d__metres_i := 0xFF__metres_i;\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    for (bad, code) in [
        ("    d__metres_i := d__metres_i + 5__seconds_i;\n", "L0712"),
        ("    d__metres_i := 5__seconds_i;\n", "L0713"),
        ("    v__volts_q := v__volts_q + 1.25__metres_q;\n", "L0313"),
        (
            "    variable e__metres_i range 0 .. 9__seconds_i := 0;\n",
            "L0313",
        ),
        ("    d__metres_i := 5__lengths_i;\n", "L0710"),
    ] {
        assert_eq!(check(bad), vec![code], "{bad}");
    }
    // The result runs: two kilometres stored in metres are 2000.
    let src = crate::tests::main_with(
        "    variable d__metres_i range 0 .. 100_000__metres_i := 2__kilometres_i;\n    d__metres_i := d__metres_i + 5__metres_i;\n    write_output(\"{d__metres_i}\\n\");\n",
    );
    assert_eq!(
        run_in(&units, &src, "main", ".".into()),
        Ok("2005\n".to_string())
    );
}

/// LN-1144: a named number is one token, `1__count_i`; its letter says
/// its form (L0312), and a delta is written bare.
#[test]
fn a_named_number_is_one_token_whose_letter_is_its_form() {
    let units = recipe("unit volts;\n");
    let decls = "    variable x__count_i range -100__count_i .. 100__count_i := 0;\n    variable v__volts_q range -100__volts_q .. 100__volts_q delta 0.01 := 0;\n";
    for (line, says) in [
        (
            "    x__count_i := 2.5__count_i;\n",
            "is a whole number (`_i`)",
        ),
        (
            "    x__count_i := 1__count_f;\n",
            "shows its fractional part",
        ),
        ("    x__count_i := 1__count_i_n;\n", "never null"),
        ("    x__count_i := 1__count_if;\n", "is not a named number"),
        (
            "    x__count_i := 0x1__count_q;\n",
            "is a whole number: `__count_i`",
        ),
    ] {
        let src = crate::tests::main_with(&format!("{decls}{line}"));
        let d = diags_with(&units, &src);
        assert!(
            d.iter()
                .any(|d| d.code == "L0312" && d.message.contains(says)),
            "{line}: {d:#?}"
        );
    }
    let src = "procedure main(void) {\n    variable v__volts_q range 0 .. 1__volts_q delta 0.01__volts_q := 0;\n    return;\n} end main;\n";
    assert!(diags_with(&units, src)
        .iter()
        .any(|d| d.code == "L0312" && d.message.contains("is a delta")));
    // `1__0__count_i` is not a named number: a number with letters glued on.
    let src = crate::tests::main_with(&format!("{decls}    x__count_i := 1__0__count_i;\n"));
    let d = diags_with(&units, &src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0106"],
        "{d:#?}"
    );
}

// ----- R109: a constant takes its size from its value -----------------

/// Constants without written sizes, sized from a text literal, a call,
/// another constant, and a view of constant length. (A list of texts is
/// an array of texts, which names a text type, L0243.)
pub(crate) const SIZED_CONSTANTS: &str = "constant WIDTH__COUNT_I := 8__count_i;
constant GREETING__TEXT := \"hello\";
constant PART__COUNT_I := 3__count_i;

function padded__text(word__text[]) {
    variable out__text[WIDTH__COUNT_I] := word__text;
    return out__text;
} end padded__text;

function shouted__text(word__text[]) {
    return padded__text(word__text);
} end shouted__text;

procedure main(void) {
    constant LOUD__TEXT := shouted__text(\"hi\");
    constant ALSO__TEXT := GREETING__TEXT;
    constant PART__TEXT := GREETING__TEXT[first + 1__count_i .. first + PART__COUNT_I];

    write_output(LOUD__TEXT[first + 1__count_i]);
    write_output(\"\\n\");
    write_output(\"{LOUD__TEXT.capacity()}\");
    write_output(\"\\n\");
    write_output(ALSO__TEXT[last]);
    write_output(\"\\n\");
    write_output(\"{PART__TEXT}\\n\");
    write_output(\"{PART__TEXT.capacity()}\");
    write_output(\"\\n\");
    return;
} end main;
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
        let src = format!("constant GREETING__TEXT := \"hello\";\n\nfunction echoed__text(word__text[]) {{\n    return word__text;\n}} end echoed__text;\n\nprocedure main(void) {{\n{decl}    return;\n}} end main;\n");
        let d = diags(&src);
        let e = d.iter().find(|d| d.code == "L0852").expect("L0852");
        assert!(e.message.contains(why), "{}", e.message);
        // A file is read into a variable with a capacity (LN-1662).
        let wanted = if decl.contains("read_file") {
            "`variable input__text[20_000__count_i] := read_file(\"input.txt\");`"
        } else {
            "[64__count_i]"
        };
        assert!(
            e.help.as_deref().is_some_and(|h| h.contains(wanted)),
            "{e:#?}"
        );
    }
}

/// LN-1103: a constant in a block holds a view whose length is known
/// only when the program runs; a module-level one is still L0852, which
/// says where it may go.
#[test]
fn a_view_to_the_end_is_held_in_a_block_and_l0852_at_module_level() {
    let src = "constant GREETING__TEXT := \"hello\";\nconstant TAIL__TEXT := GREETING__TEXT[first + 1__count_i .. last];\n\nprocedure main(void) {\n    return;\n} end main;\n";
    let d = diags(src);
    let e = d.iter().find(|d| d.code == "L0852").expect("L0852");
    assert!(
        e.message
            .contains("a view `.. last` runs to the end of its array")
            && e.message.contains("LN-1103"),
        "{}",
        e.message
    );
    let src = "constant GREETING__TEXT := \"hello\";\n\nprocedure main(void) {\n    constant TAIL__TEXT := GREETING__TEXT[first + 1__count_i .. last];\n    write_output(\"{TAIL__TEXT} {TAIL__TEXT.capacity()}\\n\");\n    return;\n} end main;\n";
    assert_eq!(
        crate::tests::run_in(&[], src, "main", ".".into()),
        Ok("ello 4\n".to_string())
    );
}

// ----- R61, LN-1344, LN-1395: a bit pattern is never decimal ------------

#[test]
fn a_bit_pattern_written_in_decimal_is_l0315_with_its_hex_form() {
    let src = "constant LOW__BITS32 := 255;
constant NEG__BITS16 := -1;
constant NAMED__BITS8 := 0xFF__count_i;

procedure take(m__bits8) {
    return;
} end take;

procedure main(void) {
    variable e__bits8 := 0;
    variable x__bits32 := 0x0;
    e__bits8 := 3;
    take(1);
    x__bits32 := x__bits32 or 16;
    start context_a if e__bits8 == 0 {
        leave context_a;
    } end context_a;
    return;
} end main;
";
    let d = diags(src);
    let found: Vec<(&str, u32, String)> = d
        .iter()
        .map(|d| {
            let help = d.help.clone().unwrap_or_default();
            let hex = help
                .split('`')
                .find(|s| s.starts_with("0x") || s.starts_with("constant"))
                .unwrap_or("")
                .to_string();
            (d.code, d.span.line, hex)
        })
        .collect();
    assert_eq!(
        found,
        [
            ("L0315", 1, "0xFF".to_string()),
            ("L0315", 2, "0xFFFF".to_string()),
            ("L0315", 3, "0xFF".to_string()),
            ("L0315", 10, "0x0".to_string()),
            ("L0315", 12, "constant MASK__BITS8 := 0x3;".to_string()),
            ("L0315", 13, "0x1".to_string()),
            ("L0315", 14, "constant MASK__BITS32 := 0x10;".to_string()),
            ("L0315", 15, "0x0".to_string()),
        ],
        "{d:#?}"
    );
    // Written in hex, it checks; a named hex number is a whole number
    // anywhere (LN-1395).
    let fixed = "constant LOW__BITS32 := 0xFF;
constant CODE__COUNT_I := 0xFF__count_i;

procedure main(void) {
    variable e__bits8 := 0x0;
    variable n__count_i range ? := CODE__COUNT_I + 0x10__count_i;
    start context_a if (e__bits8 == 0x0) and (to_count(LOW__BITS32) == CODE__COUNT_I) {
        write_output(\"{n__count_i}\\n\");
        leave context_a;
    } end context_a;
    return;
} end main;
";
    assert!(diags(fixed).is_empty(), "{:#?}", diags(fixed));
    assert_eq!(
        run_in(&[], fixed, "main", ".".into()),
        Ok("271\n".to_string())
    );
}
