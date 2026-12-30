//! Tests of named formats in holes (LN-484, LN-660): a bakery's formats,
//! named as `{x:money}`, checked against each value's kind, and shown the
//! same by the VM and natively (`tests::run_in`'s engines, which must
//! agree): bases, zero fill, groups, signs, widths, conversions to a unit,
//! and floats rounded exactly by each of the five methods.

use crate::diag::Diagnostic;
use crate::Recipe;

const BAKERY: &str = "format money {
    unit: dollars,
    places: 2,
    grouped: true,
}

format dimes {
    unit: dollars,
    places: 1,
    rounding: toward_zero,
}

format feet {
    unit: feet,
    places: 1,
    rounding: nearest_even,
}

format whole_feet {
    unit: feet,
    rounding: away_from_zero,
}

format fahrenheit {
    unit: fahrenheit,
    places: 1,
}

format hex8 {
    base: 16,
    digits: 8,
    grouped: true,
}

format bits {
    base: 2,
}

format octal {
    base: 8,
}

format grouped {
    grouped: true,
}

format signed {
    sign: always,
    digits: 3,
}

format column {
    width: 8,
}

format left {
    width: 6,
    align: left,
}

format right_text {
    width: 6,
    align: right,
}

format even {
    places: 2,
    rounding: nearest_even,
}

format up {
    places: 2,
    rounding: toward_positive,
}

format down {
    places: 2,
    rounding: toward_negative,
}

format zero {
    places: 2,
    rounding: toward_zero,
}

format away {
    places: 2,
    rounding: away_from_zero,
}

format whole {
    places: 0,
    rounding: nearest_even,
}

format many {
    places: 18,
    rounding: nearest_even,
    grouped: true,
}

format table {
    places: 3,
    rounding: nearest_even,
    width: 12,
    sign: always,
}

format report {
    grouped: true,
    separator: \",\",
}

format report_money {
    unit: dollars,
    places: 2,
    grouped: true,
    separator: \",\",
}

format swiss {
    places: 6,
    rounding: nearest_even,
    grouped: true,
    separator: \"'\",
    width: 16,
}

format spaced {
    grouped: true,
    separator: \" \",
    digits: 7,
}

format underscored {
    places: 6,
    rounding: nearest_even,
    grouped: true,
    separator: \"_\",
}
";

const RECIPE: &str = "unit cents;
unit dollars equals 100 * cents;
unit metres;
unit feet equals 381/1_250 * metres;
unit kelvin;
unit rankine equals 5/9 * kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit fahrenheit is reading of rankine offset 45_967/100;
unit kilograms;
";

fn formats() -> Vec<crate::bakery::Format> {
    let (b, d) = crate::bakery::parse(BAKERY);
    assert!(d.is_empty(), "{d:#?}");
    b.formats
}

fn recipes() -> Vec<Recipe> {
    vec![Recipe {
        file: "formats.recipe".into(),
        source: RECIPE.into(),
    }]
}

fn diags(src: &str) -> Vec<Diagnostic> {
    crate::front_end_formats(src, &recipes(), &formats()).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// Run on the VM and natively (which must agree).
fn run(src: &str) -> String {
    let (program, d) = crate::front_end_formats(src, &recipes(), &formats());
    assert!(d.is_empty(), "{d:#?}");
    let files = vec![("main.lane".to_string(), src.to_string())];
    let r = recipes();
    let render = |d: &Diagnostic| crate::render(d, "main.lane", src, &r);
    let (out, result) = crate::native::agree::vm_and_native(
        program,
        d,
        files,
        "main",
        std::path::Path::new("."),
        &render,
    );
    assert!(result.is_ok(), "{out}");
    out
}

const WHOLE: &str = r#"constant TOTAL__CENTS_I := 123_456_789__cents_i;
constant SMALL__CENTS_I := -5__cents_i;
constant EVEN__CENTS_I := -1_234__cents_i;
constant RUN__METRES_I := 255__metres_i;
constant HALF__METRES_I := 381__metres_i;
constant MASK__COUNT_I := 255__count_i;
constant NEGATIVE__COUNT_I := -255__count_i;
constant LOWEST__COUNT_I := -9_223_372_036_854_775_807__count_i;
constant BIG__COUNT_I := 1_234_567__count_i;
constant FOUR__COUNT_I := 1_234__count_i;
constant SEVEN__COUNT_I := 7__count_i;
constant FREEZING__CELSIUS_I := 0;
constant BOILING__CELSIUS_I := 100__celsius_i;
constant COLD__CELSIUS_I := -40__celsius_i;

procedure main(void) {
    write_output("{TOTAL__CENTS_I:money} {SMALL__CENTS_I:money} {EVEN__CENTS_I:money} {SMALL__CENTS_I:dimes} {EVEN__CENTS_I:dimes}\n");
    write_output("{RUN__METRES_I:feet} {RUN__METRES_I:whole_feet} {HALF__METRES_I:feet}\n");
    write_output("{MASK__COUNT_I:hex8} {NEGATIVE__COUNT_I:hex8} {MASK__COUNT_I:bits} {MASK__COUNT_I:octal} {LOWEST__COUNT_I:bits}\n");
    write_output("{BIG__COUNT_I:grouped} {FOUR__COUNT_I:grouped} {LOWEST__COUNT_I:grouped}\n");
    write_output("{SEVEN__COUNT_I:signed} {NEGATIVE__COUNT_I:signed} [{SEVEN__COUNT_I:column}] [{SEVEN__COUNT_I:left}]\n");
    write_output("{FREEZING__CELSIUS_I:fahrenheit} {BOILING__CELSIUS_I:fahrenheit} {COLD__CELSIUS_I:fahrenheit}\n");
    return;
} end main;
"#;

#[test]
fn whole_numbers_in_every_layout() {
    assert_eq!(
        run(WHOLE),
        "1_234_567.89 -0.05 -12.34 0.0 -12.3\n\
         836.6 837 1250.0\n\
         0000_00ff -0000_00ff 11111111 377 -111111111111111111111111111111111111111111111111111111111111111\n\
         1_234_567 1234 -9_223_372_036_854_775_807\n\
         +007 -255 [       7] [7     ]\n\
         32.0 212.0 -40.0\n"
    );
}

const FLOATS: &str = r#"constant HALF__COUNT_F := 0.125__count_f;
constant ODD_HALF__COUNT_F := 0.375__count_f;
constant NEAR__COUNT_F := 2.675__count_f;
constant TENTH__COUNT_F := 0.1__count_f;
constant NINES__COUNT_F := 9.999__count_f;
constant TINY__COUNT_F := -0.001__count_f;
constant NEGATIVE_HALF__COUNT_F := -2.5__count_f;
constant BIG__COUNT_F := BIG_LITERAL;
constant SMALLEST__COUNT_F := SMALLEST_LITERAL;
constant EXACT__COUNT_F := 2_251_799_813_685_248.5__count_f;
constant MINUS_ZERO__COUNT_F := -0.0f;

procedure main(void) {
    write_output("{HALF__COUNT_F:even} {HALF__COUNT_F:up} {HALF__COUNT_F:down} {HALF__COUNT_F:zero} {HALF__COUNT_F:away}\n");
    write_output("{ODD_HALF__COUNT_F:even} {NEAR__COUNT_F:even} {NEAR__COUNT_F:away} {TENTH__COUNT_F:up} {TENTH__COUNT_F:many}\n");
    write_output("{NINES__COUNT_F:even} {NINES__COUNT_F:zero} {TINY__COUNT_F:even} {TINY__COUNT_F:down} {MINUS_ZERO__COUNT_F:even}\n");
    write_output("{NEGATIVE_HALF__COUNT_F:whole} {NEGATIVE_HALF__COUNT_F:even} {EXACT__COUNT_F:whole}\n");
    write_output("{SMALLEST__COUNT_F:many} [{NINES__COUNT_F:table}] [{TINY__COUNT_F:table}]\n");
    write_output("{BIG__COUNT_F:even}\n");
    return;
} end main;
"#;

#[test]
fn floats_round_exactly_by_the_named_method() {
    let big = format!("{:.2}", 1.0e300_f64);
    // 10^300 and 4.9 * 10^-324 written out, grouped (R105): Lane's float
    // literals have no exponent.
    let big_literal = format!("1{}.0__count_f", "_000".repeat(100));
    let digits = format!("{}49", "0".repeat(323));
    let groups: Vec<&str> = digits
        .as_bytes()
        .chunks(3)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    let smallest_literal = format!("0.{}__count_f", groups.join("_"));
    let src = FLOATS
        .replace("BIG_LITERAL", &big_literal)
        .replace("SMALLEST_LITERAL", &smallest_literal);
    assert_eq!(
        run(&src),
        format!(
            "0.12 0.13 0.12 0.12 0.13\n\
             0.38 2.67 2.68 0.11 0.100_000_000_000_000_006\n\
             10.00 9.99 0.00 -0.01 0.00\n\
             -2 -2.50 2251799813685248\n\
             0.000_000_000_000_000_000 [      +9.999] [      -0.001]\n\
             {big}\n"
        )
    );
}

const SEPARATED: &str = r#"constant TOTAL__CENTS_I := 123_456_789__cents_i;
constant BIG__COUNT_I := 1_234_567__count_i;
constant FOUR__COUNT_I := 1_234__count_i;
constant LOWEST__COUNT_I := -9_223_372_036_854_775_807__count_i;
constant SMALL__COUNT_I := 42__count_i;
constant PI__COUNT_F := 31_415.926_535__count_f;

procedure main(void) {
    write_output("{BIG__COUNT_I:report} {FOUR__COUNT_I:report} {LOWEST__COUNT_I:report} {TOTAL__CENTS_I:report_money}\n");
    write_output("[{PI__COUNT_F:swiss}] {PI__COUNT_F:underscored} {SMALL__COUNT_I:spaced} {BIG__COUNT_I:spaced}\n");
    return;
} end main;
"#;

/// LN-961: a format's `separator` goes between the groups, and only the
/// whole digits are grouped unless it is `_`.
#[test]
fn a_separator_goes_between_the_groups() {
    assert_eq!(
        run(SEPARATED),
        "1,234,567 1234 -9,223,372,036,854,775,807 1,234,567.89\n\
         [   31'415.926535] 31_415.926_535 0 000 042 1 234 567\n"
    );
}

const TEXT: &str = r#"constant NAME__TEXT := "Lane";
constant BRACE__CHARACTER := "{{";

procedure main(void) {
    variable letter__character := "q";
    variable padded__text[10__count_i] := "ab";
    write_output("[{NAME__TEXT:column}] [{NAME__TEXT:left}] [{NAME__TEXT:right_text}] [{letter__character:column}] [{padded__text:right_text}] [{BRACE__CHARACTER:left}]\n");
    return;
} end main;
"#;

#[test]
fn characters_and_text_take_a_width() {
    assert_eq!(
        run(TEXT),
        "[Lane    ] [Lane  ] [  Lane] [q       ] [    ab] [{     ]\n"
    );
}

const VALUES: &str = r#"constant TOTAL__CENTS_I := 123_456_789__cents_i;
constant SMALL__CENTS_I := -5__cents_i;
constant MOST__CENTS_I := 99_999__cents_i;
constant NEAR__COUNT_F := 2.675__count_f;
constant NAME__TEXT := "Lane";

procedure tell(line__text[]) {
    write_output("({line__text})\n");
    return;
} end tell;

procedure main(void) {
    variable amount__cents_i range -100_000__cents_i .. 100_000__cents_i := SMALL__CENTS_I;
    variable letter__character := "q";
    constant LINE__TEXT := "<{TOTAL__CENTS_I:money}|{NEAR__COUNT_F:even}|{NAME__TEXT:column}|{letter__character:left}>";
    variable short__text[12__count_i] := "{amount__cents_i:money}";
    write_output("{LINE__TEXT}\n");
    write_output("[{short__text}]\n");
    amount__cents_i := MOST__CENTS_I;
    short__text := "{amount__cents_i:money}";
    write_output("[{short__text}]\n");
    tell("{amount__cents_i:signed}{letter__character:column}");
    return;
} end main;
"#;

#[test]
fn formatted_holes_used_as_values() {
    assert_eq!(
        run(VALUES),
        "<1_234_567.89|2.67|Lane    |q     >\n[-0.05]\n[999.99]\n(+99999q       )\n"
    );
}

#[test]
fn a_formatted_literal_is_as_long_as_its_longest_text() {
    // A converted number counts its range converted: 1_000_000.00 is 12.
    // Longer than where it is stored, it is checked when it runs (LN-232).
    let src = "procedure main(void) {\n    variable n__cents_i range 0 .. 100_000_000__cents_i := 1__cents_i;\n    variable t__text[11__count_i] := \"{n__cents_i:money}\";\n    write_output(\"{t__text}\");\n    return;\n} end main;\n";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    let fits = src.replace("t__text[11__count_i]", "t__text[13__count_i]");
    assert!(codes(&fits).is_empty(), "{:#?}", diags(&fits));
    // With no range, 39 digits (LN-964).
    let src = "procedure main(void) {\n    variable n__cents_i range ? := 1__cents_i;\n    variable t__text[40__count_i] := \"{n__cents_i:money}\";\n    write_output(\"{t__text}\");\n    return;\n} end main;\n";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    // Text keeps its capacity, or the width if wider.
    let src = "procedure main(void) {\n    variable n__text[3__count_i] := \"ab\";\n    variable t__text[8__count_i] := \"{n__text:column}\";\n    write_output(\"{t__text}\");\n    return;\n} end main;\n";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    let src = "procedure main(void) {\n    variable n__text[3__count_i] := \"ab\";\n    variable t__text[7__count_i] := \"{n__text:column}\";\n    write_output(\"{t__text}\");\n    return;\n} end main;\n";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
}

/// The one diagnostic of a hole in a small program.
fn one(decl: &str, hole: &str) -> Diagnostic {
    let src = format!(
        "procedure main(void) {{\n{decl}    write_output(\"{hole}\\n\");\n    return;\n}} end main;\n"
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{hole}: {d:#?}");
    d.into_iter().next().unwrap()
}

#[test]
fn a_hole_names_a_format_the_bakery_declares() {
    let d = one(
        "    variable n__count_i range 0 .. 9__count_i := 1__count_i;\n",
        "{n__count_i:monye}",
    );
    assert_eq!(d.code, "L0340");
    assert!(d.message.contains("no format `monye`"), "{}", d.message);
    assert_eq!(d.help.as_deref(), Some("did you mean `money`?"));
    let d = one(
        "    variable n__count_i range 0 .. 9__count_i := 1__count_i;\n",
        "{n__count_i:zzz}",
    );
    assert!(d.help.unwrap().contains("declares `money`"));
    // No bakery at all.
    let src = "procedure main(void) {\n    variable n__count_i range 0 .. 9__count_i := 1__count_i;\n    write_output(\"{n__count_i:money}\");\n    return;\n} end main;\n";
    let d = crate::front_end_with(src, &[]).1;
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(d[0].help.as_deref().unwrap().contains("lane.bakery"));
    // The form of a hole.
    for bad in [
        "{n__count_i:}",
        "{n__count_i:1x}",
        "{n__count_i: money}",
        "{:money}",
    ] {
        let d = one(
            "    variable n__count_i range 0 .. 9__count_i := 1__count_i;\n",
            bad,
        );
        assert_eq!(d.code, "L0115", "{bad}");
    }
}

#[test]
fn a_format_suits_the_kind_of_its_value() {
    let int = "    variable n__count_i range 0 .. 9__count_i := 1__count_i;\n";
    let float = "    variable x__count_f := 1.0__count_f;\n";
    let text = "    variable t__text[4__count_i] := \"ab\";\n";
    for (decl, hole, code, why) in [
        (int, "{n__count_i:even}", "L0341", "`places`"),
        (float, "{x__count_f:hex8}", "L0341", "`base: 16`"),
        (text, "{t__text:money}", "L0341", "`places`"),
        (text, "{t__text:signed}", "L0341", "`sign`"),
        (text, "{t__text:grouped}", "L0341", "`grouped`"),
        (
            "    variable f__flag := true;\n",
            "{f__flag:column}",
            "L0341",
            "a flag",
        ),
        (
            "    variable b__bits8 := 0x01;\n",
            "{b__bits8:hex8}",
            "L0341",
            "bit pattern",
        ),
        (float, "{x__count_f:money}", "L0343", "float"),
        (
            "    variable m__kilograms_i range 0 .. 9__kilograms_i := 1__kilograms_i;\n",
            "{m__kilograms_i:feet}",
            "L0343",
            "of another dimension",
        ),
        (
            "    variable t__kelvin_i range 0 .. 9__kelvin_i := 1__kelvin_i;\n",
            "{t__kelvin_i:fahrenheit}",
            "L0343",
            "readings",
        ),
        (
            "    variable c__metres_i range 0 .. 9__metres_i := 1__metres_i;\n",
            "{c__metres_i:money}",
            "L0343",
            "",
        ),
    ] {
        let d = one(decl, hole);
        assert_eq!(d.code, code, "{hole}: {}", d.message);
        assert!(d.message.contains(why), "{hole}: {}", d.message);
    }
}

#[test]
fn digits_are_never_cut_without_a_rounding() {
    let (b, d) = crate::bakery::parse(
        "format two {\n    places: 2,\n}\n\nformat feet {\n    unit: feet,\n    places: 1,\n}\n\nformat dimes {\n    unit: dollars,\n    places: 1,\n}\n\nformat cents {\n    unit: dollars,\n    places: 2,\n}\n",
    );
    assert!(d.is_empty());
    let check = |decl: &str, hole: &str| {
        let src = format!(
            "procedure main(void) {{\n{decl}    write_output(\"{hole}\");\n    return;\n}} end main;\n"
        );
        crate::front_end_formats(&src, &recipes(), &b.formats)
            .1
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        check(
            "    variable x__count_f := 1.0__count_f;\n",
            "{x__count_f:two}"
        ),
        vec!["L0342"]
    );
    let metres = "    variable d__metres_i range 0 .. 9__metres_i := 1__metres_i;\n";
    assert_eq!(check(metres, "{d__metres_i:feet}"), vec!["L0342"]);
    let cents = "    variable c__cents_i range 0 .. 9__cents_i := 1__cents_i;\n";
    assert_eq!(check(cents, "{c__cents_i:dimes}"), vec!["L0342"]);
    // Exact at its places: no rounding needed.
    assert!(check(cents, "{c__cents_i:cents}").is_empty());
}

#[test]
fn lane_ir_names_the_format() {
    let src = "procedure main(void) {\n    variable n__cents_i range 0 .. 9__cents_i := 1__cents_i;\n    write_output(\"{n__cents_i:money}\");\n    return;\n} end main;\n";
    let (program, d) = crate::front_end_formats(src, &recipes(), &formats());
    assert!(d.is_empty(), "{d:#?}");
    let ir = crate::ir::lower(&program);
    assert!(crate::ir::print(&ir, "main.lane", "main").contains("{:money}"));
}
