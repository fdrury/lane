//! Tests of unit checking (R96): recipe declarations, every rule, and
//! every error code (L0710-L0714).

use crate::diag::Diagnostic;
use crate::Recipe;

/// A recipe for the unit tests.
pub(crate) const UNITS: &str = "// Units for the tests.
unit metres;
unit kilometres;
unit seconds;
unit feet;
unit kilometres_per_second is kilometres / seconds;
unit metres_per_second is metres / seconds;
unit square_feet is feet * feet;
unit hertz is count / seconds;
unit metres_per_second_squared is metres / (seconds * seconds);
type tag is text[2];
";

pub(crate) fn units() -> Vec<Recipe> {
    vec![Recipe {
        file: "units.recipe".into(),
        source: UNITS.into(),
    }]
}

fn diags_with(recipes: &[Recipe], src: &str) -> Vec<Diagnostic> {
    crate::front_end_with(src, recipes).1
}

fn diags(src: &str) -> Vec<Diagnostic> {
    diags_with(&units(), src)
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// Codes for `body` inside `procedure main(void) { ... return; }`.
fn body_codes(body: &str) -> Vec<&'static str> {
    codes(&crate::tests::main_with(body))
}

/// Codes for a recipe beside the test units (and an empty program).
fn recipe_codes(recipe: &str) -> Vec<&'static str> {
    let mut r = units();
    r.push(Recipe {
        file: "bad.recipe".into(),
        source: recipe.into(),
    });
    diags_with(&r, "").iter().map(|d| d.code).collect()
}

#[test]
fn recipes_declare_base_and_compound_units() {
    assert!(codes("").is_empty(), "{:#?}", diags(""));
    let fine = "unit newtons;\nunit newton_metres is newtons * metres;\nunit joules is (newtons * metres) / count;\n";
    assert!(recipe_codes(fine).is_empty(), "{:?}", recipe_codes(fine));
    // A compound unit may use units declared after it, or elsewhere.
    let later = "unit grams_per_litre is grams / litres;\nunit grams;\nunit litres;\n";
    assert!(recipe_codes(later).is_empty(), "{:?}", recipe_codes(later));
}

#[test]
fn bad_unit_declarations() {
    for (recipe, code) in [
        ("unit metres;\n", "L0711"),
        ("unit METRES;\n", "L0711"),
        ("unit speed is metres / hours;\n", "L0711"),
        ("unit distance is metres;\n", "L0711"),
        ("unit ratio is metres / metres;\n", "L0711"),
        ("unit count;\n", "L0711"),
        ("unit flag;\n", "L0711"),
        ("unit metres_i;\n", "L0711"),
        ("unit points_set;\n", "L0711"),
        ("unit tag;\n", "L0711"),
        ("unit odd is metres + seconds;\n", "L0711"),
        ("unit odd is 2 * metres;\n", "L0711"),
        ("unit a__b;\n", "L0711"),
        // R14: no precedence, so mixing needs parentheses, and `/` doesn't
        // chain.
        ("unit odd is metres * seconds / feet;\n", "L0301"),
        ("unit odd is metres / seconds / seconds;\n", "L0302"),
        ("unit odd\n", "L0213"),
        ("variable x__count_i := 0;\n", "L0801"),
    ] {
        let got = recipe_codes(recipe);
        assert!(got.contains(&code), "{recipe}: {got:?}");
    }
    // A cycle is reported once.
    assert_eq!(
        recipe_codes("unit a is b * metres;\nunit b is a / metres;\n"),
        vec!["L0711"]
    );
    // Casing is a warning, as for other names (R31).
    assert_eq!(recipe_codes("unit Grams;\n"), vec!["L0902"]);
    // Problems name the recipe, and say where the first declaration is.
    let mut r = units();
    r.push(Recipe {
        file: "bad.recipe".into(),
        source: "unit seconds;\n".into(),
    });
    let d = diags_with(&r, "");
    assert_eq!(d[0].file.as_deref(), Some("bad.recipe"));
    assert!(
        d[0].message.contains("already declared in units.recipe"),
        "{d:#?}"
    );
    // In a program, a unit is L0802.
    assert_eq!(codes("unit grams;\n"), vec!["L0802"]);
}

#[test]
fn undeclared_units_are_reported_once_with_the_line_to_add() {
    let src = "variable a__teaspoons_i := 1;\nvariable b__teaspoons_i := 2;\nfunction f__points_i(x__points_i) {\n    return x__points_i;\n}\n";
    let d = diags(src);
    let got: Vec<&str> = d.iter().map(|d| d.code).collect();
    assert_eq!(got, vec!["L0710", "L0710"], "{d:#?}");
    assert!(d[0].message.contains("unit `teaspoons`"), "{d:#?}");
    assert!(d[0].help.as_deref().unwrap().contains("`unit teaspoons;`"));
    // A compound-looking name gets its likely definition.
    let d = diags("variable v__furlongs_per_fortnight_q := 1;\n");
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("`unit furlongs_per_fortnight is furlongs / fortnight;`"),
        "{help}"
    );
    let d = diags("variable v__cubic_metres_i := 1;\n");
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("metres * metres * metres"));
    // Collections, record fields (named by their recipe), and parameters
    // are names too.
    assert_eq!(
        codes("variable q__grams_i_queue[2] := {};\n"),
        vec!["L0710"]
    );
    assert_eq!(
        codes("variable m__tag_to_grams_i_map[2] := {};\n"),
        vec!["L0710"]
    );
    assert_eq!(
        codes("function f__count_i(x__grams_i) {\n    return 1;\n}\n"),
        vec!["L0710"]
    );
    let mut r = units();
    r.push(Recipe {
        file: "more.recipe".into(),
        source: "record Box {\n    mass__grams_i;\n}\n".into(),
    });
    let d = diags_with(&r, "");
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        (d[0].code, d[0].file.as_deref()),
        ("L0710", Some("more.recipe"))
    );
    // Built-in units and types are not reported.
    let builtin = "variable n__count_i := 1;\nvariable f__flag := true;\nvariable t__tag := \"ab\";\nvariable b__bits8 := 0x1;\n";
    assert!(codes(builtin).is_empty(), "{:?}", codes(builtin));
}

#[test]
fn same_unit_for_addition_comparison_and_their_friends() {
    let decls = "    variable d__metres_i := 1;\n    variable e__metres_i := 2;\n    variable t__seconds_i := 3;\n    variable n__count_i := 4;\n    variable f__flag := false;\n";
    let ok = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert!(got.is_empty(), "{line}: {got:?}");
    };
    let bad = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert_eq!(got, vec!["L0712"], "{line}");
    };
    ok("    d__metres_i := d__metres_i + e__metres_i;\n");
    ok("    d__metres_i := (d__metres_i - e__metres_i) + 5;\n");
    ok("    f__flag := d__metres_i < 5;\n");
    ok("    d__metres_i += e__metres_i;\n");
    ok("    d__metres_i++;\n");
    ok("    d__metres_i := minimum(d__metres_i, e__metres_i);\n");
    ok("    d__metres_i := -absolute_value(d__metres_i);\n");
    bad("    d__metres_i := d__metres_i + t__seconds_i;\n");
    bad("    d__metres_i := d__metres_i - n__count_i;\n");
    bad("    f__flag := d__metres_i == t__seconds_i;\n");
    bad("    f__flag := d__metres_i != t__seconds_i;\n");
    bad("    f__flag := d__metres_i <= n__count_i;\n");
    bad("    f__flag := d__metres_i > t__seconds_i;\n");
    bad("    f__flag := d__metres_i >= t__seconds_i;\n");
    bad("    f__flag := d__metres_i < t__seconds_i;\n");
    bad("    d__metres_i += t__seconds_i;\n");
    bad("    d__metres_i -= n__count_i;\n");
    bad("    d__metres_i := maximum(d__metres_i, t__seconds_i);\n");
    bad("    n__count_i := minimum(n__count_i, d__metres_i) * 0;\n");
    // `rem` and `mod` keep the left side's unit; the right side has it or
    // is `count`.
    ok("    d__metres_i := d__metres_i rem e__metres_i;\n");
    ok("    d__metres_i := d__metres_i mod n__count_i;\n");
    ok("    d__metres_i := d__metres_i mod 7;\n");
    bad("    d__metres_i := d__metres_i mod t__seconds_i;\n");
    bad("    n__count_i := n__count_i rem d__metres_i;\n");
    // `last` is a position, so it is a count (R99).
    let array = "    variable a__metres_i[3] := { all 0 };\n";
    ok(&format!(
        "{array}    d__metres_i := a__metres_i[last - n__count_i];\n"
    ));
    bad(&format!(
        "{array}    d__metres_i := a__metres_i[last - d__metres_i];\n"
    ));
    // The message says both units and where each came from.
    let d = diags(&crate::tests::main_with(&format!(
        "{decls}    d__metres_i := d__metres_i + (n__count_i * t__seconds_i);\n"
    )));
    assert_eq!(
        d[0].message,
        "`+` needs the same unit on both sides: `d__metres_i` is metres, but `n__count_i * t__seconds_i` is seconds (count × seconds)"
    );
}

#[test]
fn multiplication_and_division_combine_dimensions() {
    let decls = "    variable speed__kilometres_per_second_i := 3;\n    variable flown__seconds_i := 4;\n    variable distance__kilometres_i := 0;\n    variable side__feet_i := 2;\n    variable n__count_i := 5;\n";
    let ok = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert!(got.is_empty(), "{line}: {got:?}");
    };
    ok("    distance__kilometres_i := speed__kilometres_per_second_i * flown__seconds_i;\n");
    ok("    speed__kilometres_per_second_i := distance__kilometres_i / flown__seconds_i;\n");
    ok("    variable area__square_feet_i := side__feet_i * side__feet_i;\n");
    ok("    variable rate__hertz_i := n__count_i / flown__seconds_i;\n");
    ok("    variable per__hertz_i := 1 / flown__seconds_i;\n");
    ok("    distance__kilometres_i := (n__count_i * distance__kilometres_i) / 2;\n");
    ok("    n__count_i := distance__kilometres_i / distance__kilometres_i;\n");
    ok("    variable a__metres_per_second_squared_i := 0;\n    variable v__metres_per_second_i := a__metres_per_second_squared_i * flown__seconds_i;\n");
    // The owner's example: kilometres per second times seconds is
    // kilometres, not metres.
    let d = diags(&crate::tests::main_with(&format!(
        "{decls}    variable far__metres_i := speed__kilometres_per_second_i * flown__seconds_i;\n"
    )));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0713");
    assert_eq!(
        d[0].message,
        "`speed__kilometres_per_second_i * flown__seconds_i` is kilometres (kilometres_per_second × seconds), but `far__metres_i` is metres"
    );
    let help = d[0].help.as_deref().unwrap();
    assert!(help.contains("name it `far__kilometres_i`"), "{help}");
    // A unit that no recipe names: the message shows how it arose, and the
    // help gives the declaration.
    let d = diags(&crate::tests::main_with(&format!(
        "{decls}    side__feet_i := side__feet_i * flown__seconds_i;\n"
    )));
    assert_eq!(d[0].code, "L0713");
    assert!(d[0].message.contains("is feet × seconds, but"), "{d:#?}");
    assert!(
        d[0].help
            .as_deref()
            .unwrap()
            .contains("`unit name is feet * seconds;`"),
        "{d:#?}"
    );
}

#[test]
fn stores_need_the_destination_unit() {
    let fns = "function stretch__metres_i(by__metres_i) {\n    return by__metres_i * 2;\n}\n";
    let errors = |body: &str| {
        codes(&format!(
            "{fns}{}",
            crate::tests::main_with(&format!("    variable t__seconds_i := 1;\n{body}"))
        ))
    };
    assert!(errors("    variable d__metres_i := stretch__metres_i(5);\n").is_empty());
    for body in [
        "    variable d__metres_i := t__seconds_i;\n",
        "    variable d__metres_i := 0;\n    d__metres_i := t__seconds_i;\n",
        "    variable d__metres_i := stretch__metres_i(t__seconds_i);\n",
        "    variable d__metres_i[2] := {\n        1,\n        t__seconds_i,\n    };\n",
        "    variable d__metres_i[2] := { all t__seconds_i };\n",
        // A count destination takes no other unit.
        "    variable n__count_i := t__seconds_i;\n",
        // For-each items, collection items, and map keys and values.
        "    variable ts__seconds_i[2] := { all 0 };\n    start context_each for d__metres_i in ts__seconds_i {\n        restart context_each;\n    } end context_each\n",
        "    variable q__metres_i_queue[2] := {};\n    q__metres_i_queue := q__metres_i_queue.add(t__seconds_i);\n",
        "    variable q__metres_i_set[2] := {};\n    print(q__metres_i_set.index_of(t__seconds_i) is null);\n",
        "    variable q__metres_i_set[2] := {};\n    print(q__metres_i_set.contains(t__seconds_i));\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    print(m__metres_i_to_count_i_map.contains(t__seconds_i));\n",
        // A whole row takes the array's unit.
        "    variable ts__seconds_i[2] := { all 0 };\n    variable g__metres_i[2][2] := { all 0 };\n    g__metres_i[1] := ts__seconds_i;\n",
        // `find_last` gives a count, as `find` does.
        "    variable at__seconds_ni := \"a-b\".find_last(\"-\");\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    m__metres_i_to_count_i_map[t__seconds_i] := 1;\n",
        "    variable m__count_i_to_metres_i_map[2] := {};\n    m__count_i_to_metres_i_map[1] := t__seconds_i;\n",
        "    variable m__count_i_to_metres_i_map[2] := {};\n    variable v__seconds_ni := m__count_i_to_metres_i_map.first();\n",
    ] {
        assert_eq!(errors(body), vec!["L0713"], "{body}");
    }
    assert!(errors("    variable n__count_i := to_count(t__seconds_i);\n").is_empty());
    // `x := x.f(args);` stores `f`'s result in `x`, so the units must
    // match (R85), reported once.
    let walk = "function walked__metres_i(t__seconds_i) {\n    return t__seconds_i * PACE__METRES_PER_SECOND_I;\n}\nconstant PACE__METRES_PER_SECOND_I := 2;\n";
    assert_eq!(
        codes(&format!(
            "{walk}{}",
            crate::tests::main_with(
                "    variable t__seconds_i := 1;\n    t__seconds_i := t__seconds_i.walked__metres_i();\n"
            )
        )),
        vec!["L0713"]
    );
    // A function's result has its name's unit (R66).
    let wrong = "function wrong__metres_i(t__seconds_i) {\n    return t__seconds_i;\n}\n";
    let d = diags(wrong);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        d[0].message,
        "`t__seconds_i` is seconds, but the result of `wrong__metres_i` is metres"
    );
}

#[test]
fn record_fields_take_their_names_units() {
    let mut r = units();
    r.push(Recipe {
        file: "more.recipe".into(),
        source: "record Leg {\n    length__metres_i;\n    time__seconds_i;\n}\n".into(),
    });
    let src = |length: &str| {
        crate::tests::main_with(&format!(
            "    variable t__seconds_i := 2;\n    variable Trip__Leg := Leg {{\n        length__metres_i := {length},\n        time__seconds_i := t__seconds_i,\n    }};\n    variable s__metres_per_second_i := Trip__Leg.length__metres_i / Trip__Leg.time__seconds_i;\n    print(s__metres_per_second_i);\n"
        ))
    };
    let codes = |s: &str| -> Vec<&str> { diags_with(&r, s).iter().map(|d| d.code).collect() };
    assert!(codes(&src("3")).is_empty(), "{:?}", codes(&src("3")));
    assert_eq!(codes(&src("t__seconds_i")), vec!["L0713"]);
}

#[test]
fn indices_and_sizes_are_counts() {
    let decls = "    variable d__metres_i := 1;\n    variable a__count_i[4] := { all 0 };\n    variable line__text[8] := \"abcdefgh\";\n";
    let check = |line: &str| body_codes(&format!("{decls}{line}"));
    for fine in [
        "    a__count_i[2] := a__count_i[to_count(d__metres_i)];\n",
        "    a__count_i[last - 1] := a__count_i[last];\n",
        "    print(line__text[last - 3 for 2]);\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    for bad in [
        "    a__count_i[d__metres_i] := 1;\n",
        "    print(line__text[d__metres_i]);\n",
        "    print(line__text[d__metres_i for 2]);\n",
        "    print(line__text[0 for d__metres_i]);\n",
    ] {
        assert_eq!(check(bad), vec!["L0714"], "{bad}");
    }
    assert_eq!(
        codes("constant SIZE__METRES_I := 3;\nvariable a__count_i[SIZE__METRES_I] := { all 0 };\n"),
        vec!["L0714"]
    );
    assert_eq!(
        codes("constant SIZE__METRES_I := 3;\nvariable q__count_i_queue[SIZE__METRES_I] := {};\n"),
        vec!["L0714"]
    );
    // `to_count` folds, so a size may strip a unit.
    let size = "constant SIZE__METRES_I := 3;\nvariable a__count_i[to_count(SIZE__METRES_I) + 1] := { all 0 };\n";
    assert!(codes(size).is_empty(), "{:?}", codes(size));
}

#[test]
fn built_ins_have_units() {
    let decls = "    variable d__metres_i := 1;\n    variable n__count_i := 2;\n    variable c__character := \"a\";\n";
    let check = |line: &str| body_codes(&format!("{decls}{line}"));
    for fine in [
        "    n__count_i := character_code(c__character) - character_code(\"0\");\n",
        "    variable at__count_ni := \"abc\".find(\"b\");\n",
        "    variable p__metres_ni := \"12\".parse_integer();\n",
        "    n__count_i := file_length(\"x.txt\");\n",
        "    print(to_bits8(n__count_i));\n",
        "    print(character_from_code(to_count(d__metres_i)));\n",
        "    print(to_bits8(to_count(0x1)));\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    for bad in [
        "    d__metres_i := character_code(c__character);\n",
        "    print(to_bits8(d__metres_i));\n",
        "    print(character_from_code(d__metres_i));\n",
        "    d__metres_i := to_count(d__metres_i);\n",
    ] {
        assert_eq!(check(bad), vec!["L0713"], "{bad}");
    }
}

#[test]
fn to_count_is_listed_and_runs_on_both_engines() {
    let src = "procedure main(void) {
    variable d__metres_i := 7;
    variable t__seconds_i := 2;
    print(to_count(d__metres_i) + 1);
    print(to_count(d__metres_i / t__seconds_i));
    print(to_count(0x10));
    return;
}
";
    let out = crate::tests::run_in(&units(), src, "main", ".".into());
    assert_eq!(out.unwrap(), "8\n3\n16\n");
    let (program, d) = crate::front_end_with(src, &units());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    assert!(
        listing.contains("metres_per_second          metres / seconds  (units.recipe)"),
        "{listing}"
    );
    assert!(
        listing.contains("metres_per_second_squared  metres / (seconds * seconds)"),
        "{listing}"
    );
    assert!(
        listing.contains("main.lane:4:11  to_count(d__metres_i)  strips metres (to count)"),
        "{listing}"
    );
    assert!(
        listing.contains(
            "to_count(d__metres_i / t__seconds_i)  strips metres_per_second (metres / seconds)"
        ),
        "{listing}"
    );
    // A bit pattern has no unit to strip.
    assert_eq!(listing.matches("strips").count(), 2, "{listing}");
}

// ----- Conversions (R25) ------------------------------------------------------

/// Scaled units for the conversion tests.
pub(crate) const CONVERSIONS: &str = "// Scaled units (R25).
unit metres;
unit seconds;
unit feet equals 381/1250 metres;
unit kilometres equals 1000 metres;
unit inches equals 0.0254 metres;
unit half_metres equals 1/2 metres;
unit hours equals 3600 seconds;
unit metres_per_second is metres / seconds;
unit kilometres_per_hour is kilometres / hours;
unit knots equals 1852/3600 metres_per_second;
record Leg {
    length__metres_i;
    time__seconds_i;
}
";

pub(crate) fn conversions() -> Vec<Recipe> {
    vec![Recipe {
        file: "conversions.recipe".into(),
        source: CONVERSIONS.into(),
    }]
}

fn conversion_diags(src: &str) -> Vec<Diagnostic> {
    diags_with(&conversions(), src)
}

/// Codes for `body` (declarations first) in `main`, with the scaled units.
fn conversion_codes(body: &str) -> Vec<&'static str> {
    conversion_diags(&crate::tests::main_with(body))
        .iter()
        .map(|d| d.code)
        .collect()
}

/// Every place a value converts, exact and rounded (ties to even, both
/// ways and below zero), with compound units and scaled factors. Shared
/// with the native differential tests.
pub(crate) fn conversion_program() -> (String, &'static str) {
    let src = "constant MILE__FEET_I := 5280;
constant MILE__METRES_I := MILE__FEET_I;

function doubled__metres_i(d__metres_i) {
    return d__metres_i * 2;
}

function in_feet__feet_i(d__metres_i) {
    return d__metres_i;
}

procedure main(void) {
    variable k__kilometres_i := 3;
    variable m__metres_i := k__kilometres_i;
    variable f__feet_i := -1000;
    variable i__inches_i := 1000;
    variable speed__kilometres_per_hour_i := 90;
    variable v__metres_per_second_i := speed__kilometres_per_hour_i;
    variable wind__knots_i := 20;
    variable flown__seconds_i := 1800;
    variable far__kilometres_i := speed__kilometres_per_hour_i * flown__seconds_i;
    variable halves__half_metres_i[6] := {
        1,
        3,
        5,
        -1,
        -3,
        -5,
    };
    variable row__metres_i[2] := { all k__kilometres_i };
    variable n__metres_ni := k__kilometres_i;
    variable q__metres_i_queue[2] := {
        k__kilometres_i,
        i__inches_i,
    };
    variable map__count_i_to_metres_i_map[2] := {};
    variable Trip__Leg := Leg {
        length__metres_i := k__kilometres_i,
        time__seconds_i := 60,
    };
    print(MILE__METRES_I);
    print(m__metres_i);
    print(doubled__metres_i(k__kilometres_i));
    print(in_feet__feet_i(100) + 1);
    m__metres_i := f__feet_i;
    print(m__metres_i);
    m__metres_i := i__inches_i;
    print(m__metres_i);
    print(v__metres_per_second_i);
    v__metres_per_second_i := wind__knots_i;
    print(v__metres_per_second_i);
    print(far__kilometres_i);
    start context_each for half__half_metres_i in halves__half_metres_i {
        m__metres_i := half__half_metres_i;
        print(m__metres_i);
        restart context_each;
    } end context_each
    print(row__metres_i);
    show_metres(n__metres_ni);
    start context_items for item__metres_i in q__metres_i_queue {
        print(item__metres_i);
        restart context_items;
    } end context_items
    map__count_i_to_metres_i_map[1] := k__kilometres_i;
    show_metres(map__count_i_to_metres_i_map[1]);
    print(Trip__Leg.length__metres_i);
    return;
}

// A distance that may be absent, or 0 when it is.
procedure show_metres(d__metres_ni) {
    start context_show on d__metres_ni {
        null {
            print(0);
            leave context_show;
        }
        not null {
            print(d__metres_ni);
            leave context_show;
        }
    } end context_show
    return;
}
";
    (
        src.to_string(),
        "1609\n3000\n6000\n329\n-305\n25\n25\n10\n45\n0\n2\n2\n0\n-2\n-2\n{3000, 3000}\n3000\n3000\n25\n3000\n3000\n",
    )
}

#[test]
fn scaled_units_are_declared_with_exact_factors() {
    let (program, d) = crate::front_end_with("", &conversions());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    for line in [
        "feet                 381/1250 metres  (conversions.recipe)",
        "kilometres           1000 metres  (conversions.recipe)",
        "inches               0.0254 metres, which is 127/5000 metres",
        "kilometres_per_hour  kilometres / hours, which is 5/18 metres / seconds",
        "knots                1852/3600 metres_per_second, which is 463/900 metres / seconds",
        "No implicit conversions.",
    ] {
        assert!(listing.contains(line), "{line}\n{listing}");
    }
}

#[test]
fn bad_conversions_in_recipes() {
    let codes = |recipe: &str| -> Vec<&str> {
        let mut r = conversions();
        r.push(Recipe {
            file: "bad.recipe".into(),
            source: recipe.into(),
        });
        diags_with(&r, "").iter().map(|d| d.code).collect()
    };
    for (recipe, says) in [
        ("unit yards equals 0 metres;\n", "zero"),
        ("unit yards equals -3 feet;\n", "negative"),
        ("unit yards equals 3/0 feet;\n", "divides by zero"),
        ("unit celsius equals 1 metres + 273;\n", "offset"),
        ("unit celsius equals (5/9) + 32 metres;\n", "offset"),
        ("unit yards equals 3;\n", "needs the units"),
        ("unit yards equals 1 feet;\n", "another spelling"),
        ("unit yards equals three feet;\n", "not an exact number"),
        ("unit yards equals 3 furlongs;\n", "not a declared unit"),
        ("unit ratio equals 1000 count;\n", "no dimension"),
        (
            "unit yards equals 3 fathoms;\nunit fathoms equals 2 yards;\n",
            "in terms of itself",
        ),
    ] {
        let mut r = conversions();
        r.push(Recipe {
            file: "bad.recipe".into(),
            source: recipe.into(),
        });
        let d = diags_with(&r, "");
        assert_eq!(codes(recipe), vec!["L0711"], "{recipe}: {d:#?}");
        assert!(d[0].message.contains(says), "{recipe}: {}", d[0].message);
        assert_eq!(d[0].file.as_deref(), Some("bad.recipe"));
    }
    // A factor's units may be compound, and scaled units compound.
    let fine = "unit miles equals 5280 feet;\nunit miles_per_hour is miles / hours;\nunit furlongs equals 0.125 miles;\nunit speed_units equals 3 (kilometres / hours);\n";
    assert!(codes(fine).is_empty(), "{:?}", codes(fine));
}

#[test]
fn conversions_run_on_both_engines() {
    let (src, out) = conversion_program();
    let d = conversion_diags(&src);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        crate::tests::run_in(&conversions(), &src, "main", ".".into()),
        Ok(out.to_string())
    );
    // The result must fit (the VM's whole numbers are 128-bit).
    let big = "    variable big__kilometres_i := 1000000000000000000000000000000000000;\n    variable m__metres_i := 0;\n    m__metres_i := big__kilometres_i;\n    print(m__metres_i);\n";
    assert_eq!(
        crate::tests::run_in(
            &conversions(),
            &crate::tests::main_with(big),
            "main",
            ".".into()
        ),
        Err(vec!["L1009"])
    );
}

#[test]
fn every_implicit_conversion_is_listed() {
    let (src, _) = conversion_program();
    let (program, d) = crate::front_end_with(&src, &conversions());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    for line in [
        "main.lane:2:28  `MILE__FEET_I` into `MILE__METRES_I`: feet -> metres, × 381/1250 (can round)",
        "main.lane:9:12  `d__metres_i` into the result of `in_feet__feet_i`: metres -> feet, × 1250/381 (can round)",
        "main.lane:14:29  `k__kilometres_i` into `m__metres_i`: kilometres -> metres, × 1000 (exact)",
        "`k__kilometres_i` into parameter `d__metres_i` of `doubled__metres_i`: kilometres -> metres, × 1000 (exact)",
        "`speed__kilometres_per_hour_i` into `v__metres_per_second_i`: kilometres_per_hour -> metres_per_second, × 5/18 (can round)",
        "`wind__knots_i` into `v__metres_per_second_i`: knots -> metres_per_second, × 463/900 (can round)",
        "`speed__kilometres_per_hour_i * flown__seconds_i` into `far__kilometres_i`: 5/18 metres -> kilometres, × 1/3600 (can round)",
        "`half__half_metres_i` into `m__metres_i`: half_metres -> metres, × 1/2 (can round)",
        "`k__kilometres_i` into an item of `q__metres_i_queue`: kilometres -> metres, × 1000 (exact)",
        "`k__kilometres_i` into `map__count_i_to_metres_i_map[1]`: kilometres -> metres",
        "`k__kilometres_i` into field `length__metres_i`: kilometres -> metres",
        "`k__kilometres_i` into `n__metres_ni`: kilometres -> metres",
    ] {
        assert!(listing.contains(line), "{line}\n{listing}");
    }
    assert_eq!(listing.matches(" -> ").count(), 16, "{listing}");
}

#[test]
fn conversions_only_where_a_value_is_stored() {
    let decls = "    variable a__feet_i := 1;\n    variable b__metres_i := 2;\n    variable fs__feet_i[2] := { all 3 };\n    variable on__flag := false;\n";
    let check = |line: &str| conversion_codes(&format!("{decls}{line}"));
    // Operations need the same scale: the message says how to convert.
    for line in [
        "    b__metres_i := a__feet_i + b__metres_i;\n",
        "    b__metres_i := b__metres_i - a__feet_i;\n",
        "    on__flag := a__feet_i < b__metres_i;\n",
        "    on__flag := a__feet_i == b__metres_i;\n",
        "    b__metres_i += a__feet_i;\n",
        "    b__metres_i := minimum(a__feet_i, b__metres_i);\n",
        "    b__metres_i := b__metres_i rem a__feet_i;\n",
    ] {
        assert_eq!(check(line), vec!["L0712"], "{line}");
    }
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    b__metres_i := a__feet_i + b__metres_i;\n"
    )));
    assert_eq!(
        d[0].message,
        "`a__feet_i + b__metres_i` mixes feet and metres; convert one first by storing it, e.g. `variable a__metres_i := a__feet_i;`"
    );
    // `total += x` converts `x`.
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    b__metres_i += a__feet_i;\n"
    )));
    assert!(
        d[0].message
            .ends_with("e.g. `variable a__metres_i := a__feet_i;`"),
        "{}",
        d[0].message
    );
    // `*` and `/` combine scales; a literal only scales the value.
    for line in [
        "    variable n__count_i := (a__feet_i * b__metres_i) / (b__metres_i * a__feet_i);\n",
        "    b__metres_i := (a__feet_i * 1250) / 381;\n",
    ] {
        assert!(check(line).is_empty(), "{line}: {:?}", check(line));
    }
    // Never into a key, a whole array, a for-each item, a built-in, or
    // from a value that may be null into one that may be null.
    for line in [
        "    variable s__metres_i_set[2] := {\n        a__feet_i,\n    };\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    m__metres_i_to_count_i_map[a__feet_i] := 1;\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    print(m__metres_i_to_count_i_map.contains(a__feet_i));\n",
        "    variable bs__metres_i[2] := fs__feet_i;\n",
        "    start context_each for x__metres_i in fs__feet_i {\n        restart context_each;\n    } end context_each\n",
        "    variable n__feet_ni := null;\n    variable o__metres_ni := n__feet_ni;\n",
    ] {
        assert_eq!(check(line), vec!["L0713"], "{line}");
    }
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    variable m__metres_i_to_count_i_map[2] := {{}};\n    m__metres_i_to_count_i_map[a__feet_i] := 1;\n"
    )));
    assert!(
        d[0].message
            .ends_with("a key is never converted, because two keys could become one"),
        "{}",
        d[0].message
    );
    // A value known present converts into a nullable.
    assert!(check("    variable o__metres_ni := a__feet_i;\n").is_empty());
}
