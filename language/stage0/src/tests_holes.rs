//! Tests of text holes (LN-253) and of `print`'s removal (R120): what a
//! hole may hold, what it shows, how long a literal with holes is, and the
//! errors. Programs run on the VM and natively here (`tests::run_in`,
//! which must agree), and on Linux too in `native/differential.rs`.

use crate::diag::Diagnostic;
use crate::tests::{main_with, run_in};
use crate::Recipe;

pub(crate) fn holes_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "holes.recipe".into(),
        source: HOLES_TYPES.into(),
    }]
}

const HOLES_TYPES: &str = "type car_name is text[8__count_i];
record car {
    speed__count_i range 0 .. 300__count_i;
    name__car_name;
}
choice heading {
    NORTH__HEADING,
    SOUTH__HEADING,
}
";

fn diags(src: &str) -> Vec<Diagnostic> {
    crate::front_end_with(src, &holes_types()).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// Every kind a hole shows, written and used as a value.
pub(crate) const HOLES_PROGRAM: &str = r#"constant LIMIT__COUNT_I := 40_000__count_i;
constant FAR__COUNT_I := 1_234__count_i;
constant LOW__COUNT_I := -7__count_i;
constant DEEP__COUNT_I := -9_223_372_036_854_775_807__count_i;
constant CRUISE__COUNT_I := 120__count_i;
constant FOUND__COUNT_I := 5__count_i;
constant PAIR__COUNT_I := 2__count_i;
constant GREETING__TEXT := "hi there";

function shown__count_i(line__text[]) range 0 .. 100__count_i {
    return line__text.used();
} end shown__count_i;

procedure tell(line__text[]) {
    write_output("[{line__text}]\n");
    return;
} end tell;

procedure main(void) {
    variable distance__count_i range 0 .. 40_000__count_i := FAR__COUNT_I;
    variable below__count_i range -50__count_i .. 50__count_i := LOW__COUNT_I;
    variable letter__character := "q";
    variable name__text[10__count_i] := "Lane";
    variable maybe__count_i_n range 0 .. 9__count_i := null;
    variable car__car := car {
        speed__count_i := CRUISE__COUNT_I,
        name__car_name := "zip",
    };
    variable grid__character[x: 3__count_i][y: 3__count_i] := {
        "abx",
        "cdy",
        "efz",
    };
    constant LINE__TEXT := "Flew {distance__count_i} km";
    variable status__text[20__count_i] := "{name__text}!";
    write_output("Flew {distance__count_i} km\n");
    write_output("{below__count_i}|{letter__character}|{name__text}|{GREETING__TEXT}|{{braces}}\n");
    write_output("{DEEP__COUNT_I} {LIMIT__COUNT_I}\n");
    write_output("{car__car.speed__count_i} {car__car.name__car_name}.\n");
    write_output("{LINE__TEXT.capacity()}");
    write_output("\n");
    write_output("[{LINE__TEXT}]\n");
    write_output("[{status__text}]\n");
    status__text := "<{below__count_i}>";
    write_output("[{status__text}]\n");
    tell("a{letter__character}b");
    start context_written_2 {
        constant SHOWN_2__COUNT_I := shown__count_i("a{letter__character}b");
        write_output("{SHOWN_2__COUNT_I}");
        leave context_written_2;
    } end context_written_2;
    write_output("\n");
    start context_maybe on maybe__count_i_n {
        null {
            write_output("none\n");
            leave context_maybe;
        }
        not null {
            write_output("{maybe__count_i_n}\n");
            leave context_maybe;
        }
    } end context_maybe;
    maybe__count_i_n := FOUND__COUNT_I;
    start context_found if maybe__count_i_n is not null {
        write_output("found {maybe__count_i_n}\n");
        leave context_found;
    } end context_found;
    start loop_rows for row__character in grid__character[x: first + 1__count_i .. first + PAIR__COUNT_I][y: first .. first + (PAIR__COUNT_I - 1__count_i)] {
        write_output("({row__character})");
        restart loop_rows;
    } end loop_rows;
    write_output("\n");
    return;
} end main;
"#;

pub(crate) const HOLES_OUTPUT: &str = "Flew 1234 km
-7|q|Lane|hi there|{braces}
-9223372036854775807 40000
120 zip.
13
[Flew 1234 km]
[Lane!]
[<-7>]
[aqb]
3
none
found 5
(cd)(ef)
";

#[test]
fn holes_run_the_same_on_both_engines() {
    assert!(
        diags(HOLES_PROGRAM).is_empty(),
        "{:#?}",
        diags(HOLES_PROGRAM)
    );
    assert_eq!(
        run_in(&holes_types(), HOLES_PROGRAM, "main", ".".into()),
        Ok(HOLES_OUTPUT.to_string())
    );
}

#[test]
fn a_hole_holds_one_name() {
    for bad in [
        "    write_output(\"{1}\");\n",
        "    write_output(\"{a__count_i + 1__count_i}\");\n",
        "    write_output(\"{}\");\n",
        "    write_output(\"{a__count_i\");\n",
        "    write_output(\"}\");\n",
        "    write_output(\"{f__count_i() + 1__count_i}\");\n",
        "    write_output(\"{f__count_i(\"a\")}\");\n",
        "    write_output(\"{-a__count_i}\");\n",
        "    write_output(\"{ a__count_i }\");\n",
    ] {
        assert!(codes(&main_with(bad)).contains(&"L0115"), "{bad}");
    }
    // A call, an element, or a field of one goes in a hole as it is
    // (LN-1240), with any expression inside its brackets.
    let calls = "function f__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 9__count_i {\n    return x__count_i;\n} end f__count_i;\nprocedure main(void) {\n    variable a__count_i[2__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n    write_output(\"{f__count_i(a__count_i[first])} {a__count_i[last - 1__count_i]} {f__count_i(a__count_i[first] + 1__count_i)}\\n\");\n    return;\n} end main;\n";
    assert!(codes(calls).is_empty(), "{:?}", codes(calls));
    // A brace is written twice, and `{{` alone is a character.
    assert!(codes(&main_with("    write_output(\"{{}}\\n\");\n")).is_empty());
    assert!(codes(&main_with("    variable c__character := \"{{\";\n")).is_empty());
}

#[test]
fn only_whole_numbers_characters_and_text_have_a_default() {
    let cases = [
        (
            "    variable b__byte := to_byte(1__count_i);\n",
            "b__byte",
            "a byte has no plain form",
        ),
        (
            "    variable f__flag := true;\n",
            "f__flag",
            "a flag has no plain form",
        ),
        (
            "    variable h__heading := NORTH__HEADING;\n",
            "h__heading",
            "a choice has no plain form",
        ),
        (
            "    variable m__bits8 := 0x01;\n",
            "m__bits8",
            "a bit pattern has no plain form",
        ),
        (
            "    variable xs__count_i[2__count_i] range ? := { all := 0 };\n",
            "xs__count_i",
            "an array has no plain form",
        ),
        (
            "    variable q__count_i_queue[2__count_i] range ? := {};\n",
            "q__count_i_queue",
            "a collection has no plain form",
        ),
    ];
    for (decl, name, why) in cases {
        let d = diags(&main_with(&format!(
            "{decl}    write_output(\"{{{name}}}\\n\");\n"
        )));
        assert_eq!(d.len(), 1, "{name}: {d:#?}");
        assert_eq!(d[0].code, "L0860", "{name}");
        assert!(d[0].message.contains(why), "{name}: {}", d[0].message);
    }
    let record = diags(&main_with(
        "    variable c__car := car {\n        speed__count_i := 1__count_i,\n        name__car_name := \"a\",\n    };\n    write_output(\"{c__car}\");\n",
    ));
    assert_eq!(record[0].code, "L0860");
    assert!(
        record[0].message.contains("no format shows one"),
        "{record:#?}"
    );
    // A bounded fraction shows as `numerator/denominator` (LN-066).
    let fraction = diags("procedure show(speed__count_r range 0 .. 9__count_r denominator 10) {\n    write_output(\"{speed__count_r}\");\n    return;\n} end show;\n");
    assert!(fraction.is_empty(), "{fraction:#?}");
    // A fixed-point value shows its exact decimal (LN-108).
    let fixed = diags("procedure show(speed__count_q range 0.0 .. 9.0__count_q delta 0.01) {\n    write_output(\"{speed__count_q}\");\n    return;\n} end show;\n");
    assert!(fixed.is_empty(), "{fixed:#?}");
}

/// LN-960: a float names a format, in a hole or written whole, and the
/// help shows one that rounds to two places.
#[test]
fn a_float_names_a_format() {
    const X: &str = "constant TENTH__COUNT_F := 0.1__count_f;\nconstant NEAR_HALF__COUNT_F := 2.675__count_f;\n";
    for body in [
        "    variable x__count_f := TENTH__COUNT_F;\n    write_output(\"{x__count_f}\\n\");\n",
        "    variable x__count_f := TENTH__COUNT_F;\n    write_output(x__count_f);\n",
    ] {
        let d = diags(&format!("{X}{}", main_with(body)));
        assert_eq!(d.len(), 1, "{body}: {d:#?}");
        assert_eq!(d[0].code, "L0860", "{body}");
        assert!(
            d[0].message.contains("a float has no plain form"),
            "{}",
            d[0].message
        );
        assert!(
            d[0].help
                .as_deref()
                .is_some_and(|h| h.contains("rounding: nearest_even,")
                    && h.contains("{x__count_f:two_places}")),
            "{:?}",
            d[0].help
        );
    }
    // A format shows it: with places and rounding, or every digit.
    let (b, e) = crate::bakery::parse(
        "format two_places {\n    places: 2,\n    rounding: nearest_even,\n}\n\nformat exact {}\n",
    );
    assert!(e.is_empty(), "{e:#?}");
    let src = format!(
        "{X}{}",
        main_with(
            "    variable x__count_f := TENTH__COUNT_F;\n    variable y__count_f := NEAR_HALF__COUNT_F;\n    write_output(\"{x__count_f:two_places} {y__count_f:two_places} {x__count_f:exact}\\n\");\n",
        )
    );
    assert_eq!(
        crate::tests::run_in_formats(&[], &b.formats, &src).unwrap(),
        "0.10 2.67 0.1000000000000000055511151231257827021181583404541015625\n"
    );
}

#[test]
fn a_nullable_hole_shows_null_or_is_known_present() {
    // A nullable number or character shows `null` when it is null
    // (LN-1531), on both engines.
    let src = main_with(
        "    variable n__count_i_n range 0 .. 9__count_i := null;\n    write_output(\"{n__count_i_n}\\n\");\n",
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(
        run_in(&holes_types(), &src, "main", ".".into()),
        Ok("null\n".to_string())
    );
    // Any other kind is known present first, as everywhere.
    let d = diags(&main_with(
        "    variable h__heading_n := null;\n    write_output(\"{h__heading_n}\");\n",
    ));
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0815"]);
}

#[test]
fn a_literal_with_holes_is_as_long_as_its_longest_text() {
    // A whole number with no range is up to 20 characters, so its text
    // may not fit: the store is checked when it runs (LN-232), on both
    // engines, and the text is never cut.
    let fits = main_with(
        "    variable n__count_i range ? := 1__count_i;\n    variable short__text[8__count_i] := \"n={n__count_i}\";\n    write_output(\"{short__text}\\n\");\n",
    );
    assert!(diags(&fits).is_empty(), "{:#?}", diags(&fits));
    assert_eq!(
        run_in(&[], &fits, "main", ".".into()),
        Ok("n=1\n".to_string())
    );
    let long = fits.replace(
        "    variable n__count_i range ? := 1__count_i;",
        "    constant BIG__COUNT_I := 1_234_567__count_i;
    variable n__count_i range ? := BIG__COUNT_I;",
    );
    assert_eq!(run_in(&[], &long, "main", ".".into()), Err(vec!["L1011"]));
    // A declared range narrows it.
    assert!(diags(&main_with(
        "    variable n__count_i range 0 .. 99__count_i := 1__count_i;\n    variable short__text[4__count_i] := \"n={n__count_i}\";\n    write_output(\"{short__text}\\n\");\n",
    ))
    .is_empty());
    // A text of a length known only when the program runs has no
    // longest length, except where it is written.
    let d = diags("procedure p(line__text[]) {\n    variable copy__text[8__count_i] := \"{line__text}\";\n    write_output(\"<{line__text}>\\n\");\n    return;\n} end p;\n");
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0861"]);
    // A literal with holes is never a character.
    let d = diags(&main_with(
        "    variable c__character := \"a\";\n    variable d__character := \"{c__character}\";\n",
    ));
    assert!(!d.is_empty(), "{d:#?}");
}

#[test]
fn there_is_no_print() {
    let d = diags(&main_with("    print(1__count_i);\n"));
    assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0862"]);
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("write_output(\"{x}\\n\");"));
}
