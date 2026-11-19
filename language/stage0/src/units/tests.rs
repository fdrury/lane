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
    // `otherwise` needs one unit too.
    let nullable = "    variable m__metres_ni := null;\n";
    ok(&format!(
        "{nullable}    d__metres_i := m__metres_ni otherwise 0;\n"
    ));
    bad(&format!(
        "{nullable}    d__metres_i := m__metres_ni otherwise t__seconds_i;\n"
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
        "    variable q__metres_i_queue[2] := {};\n    q__metres_i_queue.add(t__seconds_i);\n",
        "    variable q__metres_i_set[2] := {};\n    print(q__metres_i_set.index_of(t__seconds_i) otherwise 0);\n",
        "    variable q__metres_i_set[2] := {};\n    print(q__metres_i_set.contains(t__seconds_i));\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    print(m__metres_i_to_count_i_map.contains(t__seconds_i));\n",
        // A whole row takes the array's unit.
        "    variable ts__seconds_i[2] := { all 0 };\n    variable g__metres_i[2][2] := { all 0 };\n    g__metres_i[1] := ts__seconds_i;\n",
        // `find_last` gives a count, as `find` does.
        "    t__seconds_i := \"a-b\".find_last(\"-\") otherwise 0;\n",
        "    variable m__metres_i_to_count_i_map[2] := {};\n    m__metres_i_to_count_i_map[t__seconds_i] := 1;\n",
        "    variable m__count_i_to_metres_i_map[2] := {};\n    m__count_i_to_metres_i_map[1] := t__seconds_i;\n",
        "    variable m__count_i_to_metres_i_map[2] := {};\n    t__seconds_i := m__count_i_to_metres_i_map.peek_first() otherwise 0;\n",
    ] {
        assert_eq!(errors(body), vec!["L0713"], "{body}");
    }
    assert!(errors("    variable n__count_i := to_count(t__seconds_i);\n").is_empty());
    // A method-style call stores its result in its receiver (R85), which
    // must have the same unit as written (L0809), reported once.
    let walk = "function walked__metres_i(t__seconds_i) {\n    return t__seconds_i * PACE__METRES_PER_SECOND_I;\n}\nconstant PACE__METRES_PER_SECOND_I := 2;\n";
    assert_eq!(
        codes(&format!(
            "{walk}{}",
            crate::tests::main_with(
                "    variable t__seconds_i := 1;\n    t__seconds_i.walked__metres_i();\n"
            )
        )),
        vec!["L0809"]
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
        "    a__count_i[line__text.parse_integer() otherwise 0] := 1;\n",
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
        "    n__count_i := \"abc\".find(\"b\") otherwise 0;\n",
        "    d__metres_i := \"12\".parse_integer() otherwise 0;\n",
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
