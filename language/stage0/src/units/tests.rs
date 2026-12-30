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
type tag is text[2__count_i];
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
        (
            "variable x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\n",
            "L0801",
        ),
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
    let src = "constant SERVING__TEASPOONS_I := 2__teaspoons_i;\nvariable a__teaspoons_i range -1_000_000_000__teaspoons_i .. 1_000_000_000__teaspoons_i := 1__teaspoons_i;\nvariable b__teaspoons_i range -1_000_000_000__teaspoons_i .. 1_000_000_000__teaspoons_i := SERVING__TEASPOONS_I;\nfunction f__points_i(x__points_i range -1_000_000_000__points_i .. 1_000_000_000__points_i) range -1_000_000_000__points_i .. 1_000_000_000__points_i {\n    return x__points_i;\n} end f__points_i;\n";
    let d = diags(src);
    let got: Vec<&str> = d.iter().map(|d| d.code).collect();
    assert_eq!(got, vec!["L0710", "L0710"], "{d:#?}");
    assert!(d[0].message.contains("unit `teaspoons`"), "{d:#?}");
    assert!(d[0].help.as_deref().unwrap().contains("`unit teaspoons;`"));
    // A compound-looking name gets its likely definition.
    let d = diags("variable v__furlongs_per_fortnight_q := 1__furlongs_per_fortnight_q;\n");
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("`unit furlongs_per_fortnight is furlongs / fortnight;`"),
        "{help}"
    );
    let d = diags("variable v__cubic_metres_i range -1_000_000_000__cubic_metres_i .. 1_000_000_000__cubic_metres_i := 1__cubic_metres_i;\n");
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("metres * metres * metres"));
    // Collections, record fields (named by their recipe), and parameters
    // are names too.
    assert_eq!(
        codes("variable q__grams_i_queue[2__count_i] range -1_000_000_000__grams_i .. 1_000_000_000__grams_i := {};\n"),
        vec!["L0710"]
    );
    assert_eq!(
        codes("variable m__tag_to_grams_i_map[2__count_i] range -1_000_000_000__grams_i .. 1_000_000_000__grams_i := {};\n"),
        vec!["L0710"]
    );
    assert_eq!(
        codes("function f__count_i(x__grams_i range -1_000_000_000__grams_i .. 1_000_000_000__grams_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return 1__count_i;\n} end f__count_i;\n"),
        vec!["L0710"]
    );
    let mut r = units();
    r.push(Recipe {
        file: "more.recipe".into(),
        source: "record box {\n    mass__grams_i range -1_000_000_000__grams_i .. 1_000_000_000__grams_i;\n}\n"
            .into(),
    });
    let d = diags_with(&r, "");
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        (d[0].code, d[0].file.as_deref()),
        ("L0710", Some("more.recipe"))
    );
    // Built-in units and types are not reported.
    let builtin = "variable n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 1__count_i;\nvariable f__flag := true;\nvariable t__tag := \"ab\";\nvariable b__bits8 := 0x1;\n";
    assert!(codes(builtin).is_empty(), "{:?}", codes(builtin));
}

#[test]
fn same_unit_for_addition_comparison_and_their_friends() {
    let decls = "    constant GAP__METRES_I := 2__metres_i;\n    constant WAIT__SECONDS_I := 3__seconds_i;\n    constant LAPS__COUNT_I := 4__count_i;\n    variable d__metres_i range ? := 1__metres_i;\n    variable e__metres_i range ? := GAP__METRES_I;\n    variable t__seconds_i range ? := WAIT__SECONDS_I;\n    variable n__count_i range ? := LAPS__COUNT_I;\n    variable f__flag := false;\n";
    let ok = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert!(got.is_empty(), "{line}: {got:?}");
    };
    let bad = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert_eq!(got, vec!["L0712"], "{line}");
    };
    ok("    d__metres_i := d__metres_i + e__metres_i;\n");
    ok("    d__metres_i := (d__metres_i - e__metres_i) + 1__metres_i;\n");
    ok("    f__flag := d__metres_i < 1__metres_i;\n");
    ok("    d__metres_i := d__metres_i + e__metres_i;\n");
    ok("    d__metres_i := d__metres_i + 1__metres_i;\n");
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
    bad("    d__metres_i := d__metres_i + t__seconds_i;\n");
    bad("    d__metres_i := d__metres_i - n__count_i;\n");
    bad("    d__metres_i := maximum(d__metres_i, t__seconds_i);\n");
    bad("    n__count_i := minimum(n__count_i, d__metres_i) * 0;\n");
    // `rem` and `mod` keep the left side's unit; the right side has it or
    // is `count`.
    ok("    d__metres_i := d__metres_i rem e__metres_i;\n");
    ok("    d__metres_i := d__metres_i mod n__count_i;\n");
    ok("    d__metres_i := d__metres_i mod 1__metres_i;\n");
    bad("    d__metres_i := d__metres_i mod t__seconds_i;\n");
    bad("    n__count_i := n__count_i rem d__metres_i;\n");
    // `last` is a position, so it is a count (R99).
    let array = "    variable a__metres_i[5__count_i] range ? := { all := 0 };\n";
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
    let decls = "    constant CRUISE__KILOMETRES_PER_SECOND_I := 3__kilometres_per_second_i;\n    constant FLIGHT__SECONDS_I := 4__seconds_i;\n    constant EDGE__FEET_I := 2__feet_i;\n    constant PASSES__COUNT_I := 5__count_i;\n    constant LEGS__COUNT_I := 2__count_i;\n    variable speed__kilometres_per_second_i range ? := CRUISE__KILOMETRES_PER_SECOND_I;\n    variable flown__seconds_i range ? := FLIGHT__SECONDS_I;\n    variable distance__kilometres_i range 0 .. 1_000__kilometres_i := 0;\n    variable side__feet_i range ? := EDGE__FEET_I;\n    variable n__count_i range ? := PASSES__COUNT_I;\n";
    let ok = |line: &str| {
        let got = body_codes(&format!("{decls}{line}"));
        assert!(got.is_empty(), "{line}: {got:?}");
    };
    ok("    distance__kilometres_i := speed__kilometres_per_second_i * flown__seconds_i;\n");
    ok("    speed__kilometres_per_second_i := (distance__kilometres_i / flown__seconds_i).round_toward_zero();\n");
    ok("    variable area__square_feet_i range ? := side__feet_i * side__feet_i;\n");
    ok("    variable rate__hertz_i range ? := (n__count_i / flown__seconds_i).round_toward_zero();\n");
    ok("    variable per__hertz_i range ? := (1__count_i / flown__seconds_i).round_toward_zero();\n");
    ok("    distance__kilometres_i := ((n__count_i * distance__kilometres_i) / LEGS__COUNT_I).round_toward_zero();\n");
    ok("    n__count_i := (distance__kilometres_i / distance__kilometres_i).round_toward_zero();\n");
    ok("    variable a__metres_per_second_squared_i range ? := 0;\n    variable v__metres_per_second_i range ? := a__metres_per_second_squared_i * flown__seconds_i;\n");
    // The owner's example: kilometres per second times seconds is
    // kilometres, not metres.
    let d = diags(&crate::tests::main_with(&format!(
        "{decls}    variable far__metres_i range ? := speed__kilometres_per_second_i * flown__seconds_i;\n"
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
    let fns = "function stretch__metres_i(by__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i) range -1_000_000_000__metres_i .. 1_000_000_000__metres_i {\n    return by__metres_i * STRETCH__COUNT_I;\n} end stretch__metres_i;\nconstant STRETCH__COUNT_I := 2__count_i;\nconstant REACH__METRES_I := 5__metres_i;\n";
    let errors = |body: &str| {
        codes(&format!(
            "{fns}{}",
            crate::tests::main_with(&format!(
                "    variable t__seconds_i range ? := 1__seconds_i;\n{body}"
            ))
        ))
    };
    assert!(
        errors("    variable d__metres_i range ? := stretch__metres_i(REACH__METRES_I);\n")
            .is_empty()
    );
    for body in [
        "    variable d__metres_i range ? := t__seconds_i;\n",
        "    variable d__metres_i range ? := 0;\n    d__metres_i := t__seconds_i;\n",
        "    variable d__metres_i range ? := stretch__metres_i(t__seconds_i);\n",
        "    variable d__metres_i[2__count_i] range ? := {\n        1__metres_i,\n        t__seconds_i,\n    };\n",
        "    variable d__metres_i[2__count_i] range ? := { all := t__seconds_i };\n",
        // A count destination takes no other unit.
        "    variable n__count_i range ? := t__seconds_i;\n",
        // For-each items, collection items, and map keys and values.
        "    variable ts__seconds_i[2__count_i] range ? := { all := 0 };\n    start loop_each for d__metres_i in ts__seconds_i {\n        restart loop_each;\n    } end loop_each;\n",
        "    variable q__metres_i_queue[2__count_i] range ? := {};\n    q__metres_i_queue := q__metres_i_queue.add(t__seconds_i);\n",
        "    variable q__metres_i_set[2__count_i] range ? := {};\n    variable found__flag := q__metres_i_set.index_of(t__seconds_i) is null;\n",
        "    variable q__metres_i_set[2__count_i] range ? := {};\n    write_output(q__metres_i_set.contains(t__seconds_i));\n",
        "    variable m__metres_i_to_count_i_map[2__count_i] range ? := {};\n    write_output(m__metres_i_to_count_i_map.contains(t__seconds_i));\n",
        // A whole row takes the array's unit.
        "    variable ts__seconds_i[2__count_i] range ? := { all := 0 };\n    variable g__metres_i[x: 2__count_i, y: 2__count_i] range ? := { all := 0 };\n    g__metres_i[x: first + 1__count_i, y: all] := ts__seconds_i;\n",
        // `find_last` gives a count, as `find` does.
        "    variable at__seconds_i_n range ? := \"a-b\".find_last(\"-\");\n",
        "    variable m__metres_i_to_count_i_map[2__count_i] range ? := {};\n    m__metres_i_to_count_i_map := m__metres_i_to_count_i_map.add(t__seconds_i, 1__count_i);\n",
        "    variable m__count_i_to_metres_i_map[2__count_i] range ? := {};\n    m__count_i_to_metres_i_map := m__count_i_to_metres_i_map.add(1__count_i, t__seconds_i);\n",
        "    variable m__count_i_to_metres_i_map[2__count_i] range ? := {};\n    variable v__seconds_i_n range ? := m__count_i_to_metres_i_map.first();\n",
    ] {
        assert_eq!(errors(body), vec!["L0713"], "{body}");
    }
    assert!(errors("    variable n__count_i range ? := to_count(t__seconds_i);\n").is_empty());
    // `x := x.f(args);` stores `f`'s result in `x`, so the units must
    // match (R85), reported once.
    let walk = "function walked__metres_i(t__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i) range -1_000_000_000__metres_i .. 1_000_000_000__metres_i {\n    return t__seconds_i * PACE__METRES_PER_SECOND_I;\n} end walked__metres_i;\nconstant PACE__METRES_PER_SECOND_I := 2__metres_per_second_i;\n";
    assert_eq!(
        codes(&format!(
            "{walk}{}",
            crate::tests::main_with(
                "    variable t__seconds_i range ? := 1__seconds_i;\n    t__seconds_i := t__seconds_i.walked__metres_i();\n"
            )
        )),
        vec!["L0713"]
    );
    // A function's result has its name's unit (R66).
    let wrong = "function wrong__metres_i(t__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i) range -1_000_000_000__metres_i .. 1_000_000_000__metres_i {\n    return t__seconds_i;\n} end wrong__metres_i;\n";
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
        source: "record leg {\n    length__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i;\n    time__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i;\n}\n".into(),
    });
    let src = |length: &str| {
        crate::tests::main_with(&format!(
            "    constant LEG_TIME__SECONDS_I := 2__seconds_i;\n    variable t__seconds_i range ? := LEG_TIME__SECONDS_I;\n    variable trip__leg := leg {{\n        length__metres_i := {length},\n        time__seconds_i := t__seconds_i,\n    }};\n    variable s__metres_per_second_i range ? := (trip__leg.length__metres_i / trip__leg.time__seconds_i).round_toward_zero();\n    write_output(\"{{s__metres_per_second_i}}\\n\");\n"
        ))
    };
    let codes = |s: &str| -> Vec<&str> { diags_with(&r, s).iter().map(|d| d.code).collect() };
    assert!(
        codes(&src("1__metres_i")).is_empty(),
        "{:?}",
        codes(&src("1__metres_i"))
    );
    assert_eq!(codes(&src("t__seconds_i")), vec!["L0713"]);
}

#[test]
fn indices_and_sizes_are_counts() {
    let decls = "    constant SLOT__COUNT_I := 2__count_i;\n    constant TAIL__COUNT_I := 3__count_i;\n    constant SPAN__COUNT_I := 2__count_i;\n    variable d__metres_i range ? := 1__metres_i;\n    variable a__count_i[4__count_i] range ? := { all := 0 };\n    variable line__text[8__count_i] := \"abcdefgh\";\n";
    let check = |line: &str| body_codes(&format!("{decls}{line}"));
    for fine in [
        "    a__count_i[first + SLOT__COUNT_I] := a__count_i[first + to_count(d__metres_i)];\n",
        "    a__count_i[last - 1__count_i] := a__count_i[last];\n",
        "    write_output(line__text[last - TAIL__COUNT_I .. last + ((SPAN__COUNT_I - TAIL__COUNT_I) - 1__count_i)]);\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    // The arithmetic after an anchor (R99) is in counts.
    for bad in [
        "    a__count_i[first + d__metres_i] := 1__count_i;\n",
        "    write_output(line__text[last - d__metres_i]);\n",
        "    write_output(line__text[first + d__metres_i .. first + d__metres_i + (SPAN__COUNT_I - 1__count_i)]);\n",
    ] {
        assert_eq!(check(bad), vec!["L0712"], "{bad}");
    }
    assert_eq!(
        check("    write_output(line__text[first .. first + (d__metres_i - 1__count_i)]);\n"),
        vec!["L0714"]
    );
    assert_eq!(
        codes("constant SIZE__METRES_I := 3__metres_i;\nvariable a__count_i[SIZE__METRES_I] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };\n"),
        vec!["L0714"]
    );
    assert_eq!(
        codes("constant SIZE__METRES_I := 3__metres_i;\nvariable q__count_i_queue[SIZE__METRES_I] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {};\n"),
        vec!["L0714"]
    );
    // `to_count` folds, so a size may strip a unit.
    let size = "constant SIZE__METRES_I := 3__metres_i;\nvariable a__count_i[to_count(SIZE__METRES_I) + 1__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };\n";
    assert!(codes(size).is_empty(), "{:?}", codes(size));
}

#[test]
fn built_ins_have_units() {
    let decls = "    constant DIGITS__COUNT_I := 2__count_i;\n    variable d__metres_i range ? := 1__metres_i;\n    variable n__count_i range ? := DIGITS__COUNT_I;\n    variable c__character := \"a\";\n";
    let check = |line: &str| body_codes(&format!("{decls}{line}"));
    for fine in [
        "    n__count_i := character_code(c__character) - character_code(\"0\");\n",
        "    variable at__index_i_n range ? := \"abc\".find(\"b\");\n",
        "    variable p__metres_i_n range ? := \"12\".parse_integer();\n",
        "    n__count_i := file_length(\"x.txt\");\n",
        "    write_output(to_bits8(n__count_i));\n",
        "    write_output(character_from_code(to_count(d__metres_i)));\n",
        "    write_output(to_bits8(to_count(0x1)));\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    for bad in [
        "    d__metres_i := character_code(c__character);\n",
        "    write_output(to_bits8(d__metres_i));\n",
        "    write_output(character_from_code(d__metres_i));\n",
        "    d__metres_i := to_count(d__metres_i);\n",
    ] {
        assert_eq!(check(bad), vec!["L0713"], "{bad}");
    }
}

#[test]
fn to_count_is_listed_and_runs_on_both_engines() {
    let src = "constant RUN__METRES_I := 7__metres_i;
constant PACE__SECONDS_I := 2__seconds_i;
constant MARKER__BITS8 := 0x10;

procedure main(void) {
    variable d__metres_i range ? := RUN__METRES_I;
    variable t__seconds_i range ? := PACE__SECONDS_I;
    constant NEXT__COUNT_I := to_count(d__metres_i) + 1__count_i;
    write_output(\"{NEXT__COUNT_I}\\n\");
    write_output(\"{to_count((d__metres_i / t__seconds_i).round_toward_zero())}\");
    write_output(\"\\n\");
    write_output(\"{to_count(MARKER__BITS8)}\");
    write_output(\"\\n\");
    return;
} end main;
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
        listing.contains("main.lane:8:31  to_count(d__metres_i)  strips metres (to count)"),
        "{listing}"
    );
    assert!(
        listing.contains(
            "to_count((d__metres_i / t__seconds_i).round_toward_zero())  strips metres_per_second (metres / seconds)"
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
unit feet equals 381/1_250 * metres;
unit kilometres equals 1_000 * metres;
unit inches equals 0.025_4 * metres;
unit half_metres equals 1/2 * metres;
unit hours equals 3_600 * seconds;
unit metres_per_second is metres / seconds;
unit kilometres_per_hour is kilometres / hours;
unit knots equals 1_852/3_600 * metres_per_second;
record leg {
    length__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i;
    time__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i;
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

/// Every place a value converts, exact and rounded (down, up, and to
/// nearest with ties to even, both ways and below zero), with compound
/// units and scaled factors. Shared with the native differential tests.
pub(crate) fn conversion_program() -> (String, &'static str) {
    let src = "constant MILE__FEET_I := 5_280__feet_i;
constant MILE__METRES_I := MILE__FEET_I.round_nearest_even();
constant DOUBLING__COUNT_I := 2__count_i;
constant TRAIL__KILOMETRES_I := 3__kilometres_i;
constant DESCENT__FEET_I := -1_000__feet_i;
constant RULER__INCHES_I := 1_000__inches_i;
constant CRUISE__KILOMETRES_PER_HOUR_I := 90__kilometres_per_hour_i;
constant BREEZE__KNOTS_I := 20__knots_i;
constant HALF_HOUR__SECONDS_I := 1_800__seconds_i;
constant TIES__HALF_METRES_I := {
    1__half_metres_i,
    3__half_metres_i,
    5__half_metres_i,
    -1__half_metres_i,
    -3__half_metres_i,
    -5__half_metres_i,
};
constant SURVEY__METRES_I := 100__metres_i;
constant LEG_TIME__SECONDS_I := 60__seconds_i;

function doubled__metres_i(d__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i) range -1_000_000_000__metres_i .. 1_000_000_000__metres_i {
    return d__metres_i * DOUBLING__COUNT_I;
} end doubled__metres_i;

function in_feet__feet_i(d__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i) range -1_000_000_000__feet_i .. 1_000_000_000__feet_i {
    return d__metres_i.round_nearest_even();
} end in_feet__feet_i;

procedure main(void) {
    variable k__kilometres_i range ? := TRAIL__KILOMETRES_I;
    variable m__metres_i range ? := k__kilometres_i;
    variable f__feet_i range ? := DESCENT__FEET_I;
    variable i__inches_i range ? := RULER__INCHES_I;
    variable speed__kilometres_per_hour_i range ? := CRUISE__KILOMETRES_PER_HOUR_I;
    variable v__metres_per_second_i range ? := speed__kilometres_per_hour_i.round_nearest_even();
    variable wind__knots_i range ? := BREEZE__KNOTS_I;
    variable flown__seconds_i range ? := HALF_HOUR__SECONDS_I;
    variable far__kilometres_i range ? := (speed__kilometres_per_hour_i * flown__seconds_i).round_nearest_even();
    variable halves__half_metres_i[6__count_i] range ? := TIES__HALF_METRES_I;
    variable row__metres_i[2__count_i] range ? := { all := k__kilometres_i };
    variable n__metres_i_n range ? := k__kilometres_i;
    variable q__metres_i_queue[2__count_i] range ? := {
        k__kilometres_i,
        i__inches_i.round_nearest_even(),
    };
    variable map__count_i_to_metres_i_map[2__count_i] range ? := {};
    variable trip__leg := leg {
        length__metres_i := k__kilometres_i,
        time__seconds_i := LEG_TIME__SECONDS_I,
    };
    write_output(\"{MILE__METRES_I}\\n\");
    write_output(\"{m__metres_i}\\n\");
    write_output(\"{doubled__metres_i(k__kilometres_i)}\");
    write_output(\"\\n\");
    write_output(in_feet__feet_i(SURVEY__METRES_I) + 1__feet_i);
    write_output(\"\\n\");
    m__metres_i := f__feet_i.round_nearest_even();
    write_output(\"{m__metres_i}\\n\");
    m__metres_i := i__inches_i.round_nearest_even();
    write_output(\"{m__metres_i}\\n\");
    write_output(\"{v__metres_per_second_i}\\n\");
    v__metres_per_second_i := wind__knots_i.round_nearest_even();
    write_output(\"{v__metres_per_second_i}\\n\");
    write_output(\"{far__kilometres_i}\\n\");
    start loop_each for half__half_metres_i in halves__half_metres_i {
        m__metres_i := half__half_metres_i.round_nearest_even();
        write_output(\"{m__metres_i}\\n\");
        m__metres_i := half__half_metres_i.round_toward_negative();
        write_output(\"{m__metres_i}\\n\");
        m__metres_i := half__half_metres_i.round_toward_positive();
        write_output(\"{m__metres_i}\\n\");
        restart loop_each;
    } end loop_each;
    write_output(\"{{\");
    start loop_shown_53 for shown_53__metres_i in row__metres_i {
        start context_shown_55 if loop_shown_53.restarts() > 0 {
            write_output(\", \");
            leave context_shown_55;
        } end context_shown_55;
        write_output(\"{shown_53__metres_i}\");
        restart loop_shown_53;
    } end loop_shown_53;
    write_output(\"}}\");
    write_output(\"\\n\");
    show_metres(n__metres_i_n);
    start loop_items for item__metres_i in q__metres_i_queue {
        write_output(\"{item__metres_i}\\n\");
        restart loop_items;
    } end loop_items;
    map__count_i_to_metres_i_map := map__count_i_to_metres_i_map.add(1__count_i, k__kilometres_i);
    show_metres(map__count_i_to_metres_i_map[1__count_i]);
    write_output(\"{trip__leg.length__metres_i}\\n\");
    return;
} end main;

// A distance that may be absent, or 0 when it is.
procedure show_metres(d__metres_i_n range -1_000_000_000__metres_i .. 1_000_000_000__metres_i) {
    start context_show on d__metres_i_n {
        null {
            write_output(\"0\\n\");
            leave context_show;
        }
        not null {
            write_output(\"{d__metres_i_n}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_metres;
";
    (
        src.to_string(),
        // The halves 0.5, 1.5, 2.5, -0.5, -1.5, -2.5: to nearest (ties to
        // even), down (toward negative infinity), and up.
        "1609\n3000\n6000\n329\n-305\n25\n25\n10\n45\n\
         0\n0\n1\n2\n1\n2\n2\n2\n3\n0\n-1\n0\n-2\n-2\n-1\n-2\n-3\n-2\n\
         {3000, 3000}\n3000\n3000\n25\n3000\n3000\n",
    )
}

#[test]
fn scaled_units_are_declared_with_exact_factors() {
    let (program, d) = crate::front_end_with("", &conversions());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    for line in [
        "feet                 381/1_250 metres  (conversions.recipe)",
        "kilometres           1_000 metres  (conversions.recipe)",
        "inches               0.025_4 metres, which is 127/5_000 metres",
        "kilometres_per_hour  kilometres / hours, which is 5/18 metres / seconds",
        "knots                1_852/3_600 metres_per_second, which is 463/900 metres / seconds",
        "No conversions.",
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
        ("unit yards equals 0 * metres;\n", "zero"),
        ("unit yards equals -3 * feet;\n", "negative"),
        ("unit yards equals 3/0 * feet;\n", "divides by zero"),
        ("unit celsius equals 1 * metres + 273;\n", "offset"),
        ("unit celsius equals ((5/9) + 32) * metres;\n", "offset"),
        ("unit yards equals 3;\n", "needs the units"),
        ("unit yards equals 1 * feet;\n", "another spelling"),
        ("unit yards equals three * feet;\n", "not an exact number"),
        ("unit yards equals 3 * furlongs;\n", "not a declared unit"),
        ("unit ratio equals 1_000 * count;\n", "no dimension"),
        (
            "unit yards equals 3 * fathoms;\nunit fathoms equals 2 * yards;\n",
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
    // LN-390: `*` joins the factor and the units, so a factor never runs
    // into them.
    for old in [
        "unit yards equals 3 feet;\n",
        "unit yards equals 2 - feet;\n",
    ] {
        let mut r = conversions();
        r.push(Recipe {
            file: "bad.recipe".into(),
            source: old.into(),
        });
        let d = diags_with(&r, "");
        assert_eq!(d.len(), 1, "{old}: {d:#?}");
        assert!(
            d[0].message.contains(
                "`*` and the units (a conversion is `unit feet equals 381/1_250 * metres;`)"
            ),
            "{old}: {}",
            d[0].message
        );
    }
    // A factor's units may be compound, and scaled units compound.
    let fine = "unit miles equals 5_280 * feet;\nunit miles_per_hour is miles / hours;\nunit furlongs equals 0.125 * miles;\nunit speed_units equals 3 * (kilometres / hours);\n";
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
    let big = "    constant VAST__KILOMETRES_I := 1_000_000_000_000_000_000__kilometres_i;\n    variable big__kilometres_i range -1_000_000_000__kilometres_i .. 1_000_000_000__kilometres_i := VAST__KILOMETRES_I;\n    variable m__metres_i range ? := 0;\n    m__metres_i := big__kilometres_i;\n    write_output(\"{m__metres_i}\\n\");\n";
    assert_eq!(
        crate::tests::run_in(
            &conversions(),
            &crate::tests::main_with(big),
            "main",
            ".".into()
        ),
        Err(vec!["L0724"])
    );
}

#[test]
fn every_implicit_conversion_is_listed() {
    let (src, _) = conversion_program();
    let (program, d) = crate::front_end_with(&src, &conversions());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    for line in [
        "main.lane:2:28  `MILE__FEET_I` into `MILE__METRES_I`: feet -> metres, × 381/1_250 (rounds to nearest, ties to even)",
        "main.lane:26:12  `d__metres_i` into the result of `in_feet__feet_i`: metres -> feet, × 1_250/381 (rounds to nearest, ties to even)",
        "main.lane:31:37  `k__kilometres_i` into `m__metres_i`: kilometres -> metres, × 1_000 (exact)",
        "`k__kilometres_i` into parameter `d__metres_i` of `doubled__metres_i`: kilometres -> metres, × 1_000 (exact)",
        "`speed__kilometres_per_hour_i` into `v__metres_per_second_i`: kilometres_per_hour -> metres_per_second, × 5/18 (rounds to nearest, ties to even)",
        "`wind__knots_i` into `v__metres_per_second_i`: knots -> metres_per_second, × 463/900 (rounds to nearest, ties to even)",
        "`speed__kilometres_per_hour_i * flown__seconds_i` into `far__kilometres_i`: 5/18 metres -> kilometres, × 1/3_600 (rounds to nearest, ties to even)",
        "`half__half_metres_i` into `m__metres_i`: half_metres -> metres, × 1/2 (rounds to nearest, ties to even)",
        "`half__half_metres_i` into `m__metres_i`: half_metres -> metres, × 1/2 (rounds toward negative infinity)",
        "`half__half_metres_i` into `m__metres_i`: half_metres -> metres, × 1/2 (rounds toward positive infinity)",
        "`k__kilometres_i` into an item of `q__metres_i_queue`: kilometres -> metres, × 1_000 (exact)",
        "`i__inches_i` into an item of `q__metres_i_queue`: inches -> metres, × 127/5_000 (rounds to nearest, ties to even)",
        "`k__kilometres_i` into `map__count_i_to_metres_i_map[1__count_i]`: kilometres -> metres",
        "`k__kilometres_i` into field `length__metres_i`: kilometres -> metres",
        "`k__kilometres_i` into `n__metres_i_n`: kilometres -> metres",
    ] {
        assert!(listing.contains(line), "{line}\n{listing}");
    }
    assert_eq!(listing.matches(" -> ").count(), 18, "{listing}");
}

#[test]
fn conversions_only_where_a_value_is_stored() {
    let decls = "    constant WIDTH__METRES_I := 2__metres_i;\n    constant STRIDE__FEET_I := 3__feet_i;\n    constant SCALE_NUMERATOR__COUNT_I := 1_250__count_i;\n    constant SCALE_DENOMINATOR__COUNT_I := 381__count_i;\n    variable a__feet_i range ? := 1__feet_i;\n    variable b__metres_i range ? := WIDTH__METRES_I;\n    variable fs__feet_i[2__count_i] range ? := { all := STRIDE__FEET_I };\n    variable on__flag := false;\n";
    let check = |line: &str| conversion_codes(&format!("{decls}{line}"));
    // Operations need the same scale: the message says how to convert.
    for line in [
        "    b__metres_i := a__feet_i + b__metres_i;\n",
        "    b__metres_i := b__metres_i - a__feet_i;\n",
        "    on__flag := a__feet_i < b__metres_i;\n",
        "    on__flag := a__feet_i == b__metres_i;\n",
        "    b__metres_i := b__metres_i + a__feet_i;\n",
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
        "`a__feet_i + b__metres_i` mixes feet and metres; convert one first by storing it, e.g. `variable a__metres_i range ? := a__feet_i.round_nearest_even();`"
    );
    // `total += x` converts `x`.
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    b__metres_i := b__metres_i + a__feet_i;\n"
    )));
    assert!(
        d[0].message
            .ends_with("e.g. `variable a__metres_i range ? := a__feet_i.round_nearest_even();`"),
        "{}",
        d[0].message
    );
    // `*` and `/` combine scales; a literal only scales the value.
    for line in [
        "    variable n__count_i range ? := ((a__feet_i * b__metres_i) / (b__metres_i * a__feet_i)).round_toward_zero();\n",
        // The division rounds first (R104), then the conversion.
        "    b__metres_i := ((a__feet_i * SCALE_NUMERATOR__COUNT_I) / SCALE_DENOMINATOR__COUNT_I).round_toward_zero().round_toward_negative();\n",
    ] {
        assert!(check(line).is_empty(), "{line}: {:?}", check(line));
    }
    // Never into a key, a whole array, a for-each item, a built-in, or
    // from a value that may be null into one that may be null.
    for line in [
        "    variable s__metres_i_set[2__count_i] range ? := {\n        a__feet_i,\n    };\n",
        "    variable m__metres_i_to_count_i_map[2__count_i] range ? := {};\n    m__metres_i_to_count_i_map := m__metres_i_to_count_i_map.add(a__feet_i, 1__count_i);\n",
        "    variable m__metres_i_to_count_i_map[2__count_i] range ? := {};\n    write_output(m__metres_i_to_count_i_map.contains(a__feet_i));\n",
        "    variable bs__metres_i[2__count_i] range ? := fs__feet_i;\n",
        "    start loop_each for x__metres_i in fs__feet_i {\n        restart loop_each;\n    } end loop_each;\n",
        "    variable n__feet_i_n range ? := null;\n    variable o__metres_i_n range ? := n__feet_i_n;\n",
    ] {
        assert_eq!(check(line), vec!["L0713"], "{line}");
    }
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    variable m__metres_i_to_count_i_map[2__count_i] range ? := {{}};\n    m__metres_i_to_count_i_map := m__metres_i_to_count_i_map.add(a__feet_i, 1__count_i);\n"
    )));
    assert!(
        d[0].message
            .ends_with("a key is never converted, because two keys could become one"),
        "{}",
        d[0].message
    );
    // A value known present converts into a nullable.
    assert!(
        check("    variable o__metres_i_n range ? := a__feet_i.round_toward_positive();\n")
            .is_empty()
    );
}

#[test]
fn rounding_is_written_where_a_conversion_can_round() {
    let decls = "    constant WIDTH__METRES_I := 2__metres_i;\n    constant TRAIL__KILOMETRES_I := 3__kilometres_i;\n    constant STRIDE__FEET_I := 3__feet_i;\n    constant DOUBLING__COUNT_I := 2__count_i;\n    variable a__feet_i range ? := 1__feet_i;\n    variable b__metres_i range ? := WIDTH__METRES_I;\n    variable k__kilometres_i range ? := TRAIL__KILOMETRES_I;\n    variable fs__feet_i[2__count_i] range ? := { all := STRIDE__FEET_I };\n";
    let check = |line: &str| conversion_codes(&format!("{decls}{line}"));
    // Exact conversions are implicit; one that can round says how.
    for line in [
        "    b__metres_i := k__kilometres_i;\n",
        "    b__metres_i := a__feet_i.round_toward_negative();\n",
        "    b__metres_i := a__feet_i.round_toward_positive();\n",
        "    b__metres_i := a__feet_i.ROUND_NEAREST_EVEN();\n",
        "    b__metres_i := (a__feet_i + a__feet_i).round_toward_positive();\n",
        "    variable c__metres_i range ? := a__feet_i.round_toward_negative();\n",
        "    variable q__metres_i_queue[2__count_i] range ? := {};\n    q__metres_i_queue := q__metres_i_queue.add(a__feet_i.round_toward_negative());\n",
    ] {
        assert!(check(line).is_empty(), "{line}: {:?}", check(line));
    }
    let d = conversion_diags(&crate::tests::main_with("    variable distance__feet_i range ? := 1__feet_i;\n    variable d__metres_i range ? := distance__feet_i;\n"));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!((d[0].code, d[0].span.line), ("L0715", 3));
    assert_eq!(
        d[0].message,
        "`distance__feet_i` converted to metres can round (× 381/1_250); say how: `distance__feet_i.round_toward_negative()`, `.round_toward_positive()`, `.round_toward_zero()`, `.round_away_from_zero()`, or `.round_nearest_even()`"
    );
    // An operation is parenthesized in the suggestion.
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    b__metres_i := a__feet_i * DOUBLING__COUNT_I;\n"
    )));
    assert!(
        d[0].message
            .contains("say how: `(a__feet_i * DOUBLING__COUNT_I).round_toward_negative()`"),
        "{}",
        d[0].message
    );
    // Every place that converts needs it: results, arguments, fields.
    let src = "function to_metres__metres_i(d__feet_i range -1_000_000_000__feet_i .. 1_000_000_000__feet_i) range -1_000_000_000__metres_i .. 1_000_000_000__metres_i {\n    return d__feet_i;\n} end to_metres__metres_i;\n\nprocedure main(void) {\n    variable a__feet_i range ? := 1__feet_i;\n    variable m__metres_i range ? := to_metres__metres_i(1__feet_i);\n    variable leg__leg := leg {\n        length__metres_i := a__feet_i,\n        time__seconds_i := 1__seconds_i,\n    };\n    take(a__feet_i);\n    return;\n} end main;\n\nprocedure take(d__metres_i range -1_000_000_000__metres_i .. 1_000_000_000__metres_i) {\n    return;\n} end take;\n";
    let codes: Vec<&str> = conversion_diags(src).iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["L0715", "L0715", "L0715"], "{src}");
    // Nothing to round: no conversion, an exact one, or no destination.
    for (line, says) in [
        (
            "    b__metres_i := b__metres_i.round_toward_negative();\n",
            "without converting",
        ),
        (
            "    b__metres_i := k__kilometres_i.round_toward_positive();\n",
            "kilometres converts to metres exactly (× 1_000)",
        ),
        (
            "    write_output(\"{a__feet_i.round_nearest_even()}\");\n",
            "isn't stored where it converts",
        ),
        (
            "    b__metres_i := a__feet_i.round_toward_negative() + 1__feet_i;\n",
            "isn't stored where it converts",
        ),
        (
            "    variable s__metres_i_set[2__count_i] range ? := {\n        a__feet_i.round_toward_negative(),\n    };\n",
            "key",
        ),
    ] {
        let d = conversion_diags(&crate::tests::main_with(&format!("{decls}{line}")));
        assert!(d.iter().any(|d| d.message.contains(says)), "{line}: {d:#?}");
        assert!(
            d.iter()
                .all(|d| d.code == "L0715" || d.code == "L0713" || d.code == "L0712"),
            "{line}: {d:#?}"
        );
    }
    let d = conversion_diags(&crate::tests::main_with(&format!(
        "{decls}    b__metres_i := k__kilometres_i.round_toward_positive();\n"
    )));
    assert_eq!(
        d[0].message,
        "`k__kilometres_i.round_toward_positive()` has nothing to round: kilometres converts to metres exactly (× 1_000)"
    );
    // The rounding methods take nothing, and can't be redeclared.
    assert_eq!(
        check("    b__metres_i := a__feet_i.round_toward_negative(1__count_i);\n"),
        vec!["L0808"]
    );
    assert!(codes_of(
        "procedure round_toward_negative(void) {\n    return;\n} end round_toward_negative;\n"
    )
    .contains(&"L0604"));
}

/// Codes for a whole program with the scaled units.
fn codes_of(src: &str) -> Vec<&'static str> {
    conversion_diags(src).iter().map(|d| d.code).collect()
}

// ----- Readings and differences (R101) ---------------------------------------

/// Reading scales for the tests: temperatures, time stamps, and a clock
/// whose 0 is half a minute in, for ties.
pub(crate) const READINGS: &str = "// Readings and differences (R101).
unit kelvin;
unit rankine equals 5/9 * kelvin;
unit centikelvin equals 1/100 * kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit fahrenheit is reading of rankine offset 45_967/100;
unit absolute_kelvin is reading of kelvin;
unit absolute_centikelvin is reading of centikelvin;
unit seconds;
unit minutes equals 60 * seconds;
unit timestamp_seconds is reading of seconds;
unit clock_minutes is reading of minutes offset 1/2;
unit early_seconds is reading of seconds offset -5;
";

pub(crate) fn readings() -> Vec<Recipe> {
    vec![Recipe {
        file: "readings.recipe".into(),
        source: READINGS.into(),
    }]
}

fn reading_diags(src: &str) -> Vec<Diagnostic> {
    diags_with(&readings(), src)
}

/// Temperatures converted both ways (negative and fractional, in every
/// rounding direction), differences by scale only, time stamps minus time
/// stamps, and ties on a clock whose 0 is half a minute in. Shared with
/// the native differential tests.
pub(crate) fn reading_program() -> (String, &'static str) {
    let src = "constant TEMPERATURES__CELSIUS_I := {
    -40__celsius_i,
    -3__celsius_i,
    0,
    37__celsius_i,
    100__celsius_i,
};
constant SAMPLE_STAMPS__TIMESTAMP_SECONDS_I := {
    -60__timestamp_seconds_i,
    0,
    60__timestamp_seconds_i,
    120__timestamp_seconds_i,
};
constant DEPARTURE__TIMESTAMP_SECONDS_I := 36_000__timestamp_seconds_i;
constant DURATION__SECONDS_I := 9_000__seconds_i;
constant MORNING__CELSIUS_I := -3__celsius_i;
constant AFTERNOON__CELSIUS_I := 12__celsius_i;
constant DRIFT__RANKINE_I := -7__rankine_i;
constant ROOM__CELSIUS_I := 20__celsius_i;
constant CAP__CELSIUS_I := 30__celsius_i;
constant BOILING__CELSIUS_I := 100__celsius_i;

function warming__kelvin_i(from__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i, to__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i) range -1_000_000_000__kelvin_i .. 1_000_000_000__kelvin_i {
    return to__celsius_i - from__celsius_i;
} end warming__kelvin_i;

// Above absolute zero, rounded down.
function absolute__absolute_kelvin_i(t__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i) range -1_000_000_000__absolute_kelvin_i .. 1_000_000_000__absolute_kelvin_i {
    return t__celsius_i.round_toward_negative();
} end absolute__absolute_kelvin_i;

procedure main(void) {
    variable temps__celsius_i[5__count_i] range ? := TEMPERATURES__CELSIUS_I;
    variable stamps__timestamp_seconds_i[4__count_i] range ? := SAMPLE_STAMPS__TIMESTAMP_SECONDS_I;
    variable f__fahrenheit_i range -1_000_000_000__fahrenheit_i .. 1_000_000_000__fahrenheit_i := 0;
    variable c__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i := 0;
    variable k__absolute_centikelvin_i range ? := 0;
    variable d__kelvin_i range ? := 0;
    variable r__rankine_i range ? := 0;
    variable m__clock_minutes_i range ? := 0;
    variable e__early_seconds_i range ? := 0;
    variable takeoff__timestamp_seconds_i range ? := DEPARTURE__TIMESTAMP_SECONDS_I;
    variable landing__timestamp_seconds_i range ? := takeoff__timestamp_seconds_i + DURATION__SECONDS_I;
    variable flight__seconds_i range ? := landing__timestamp_seconds_i - takeoff__timestamp_seconds_i;
    start loop_each for t__celsius_i in temps__celsius_i {
        f__fahrenheit_i := t__celsius_i.round_toward_negative();
        write_output(\"{f__fahrenheit_i}\\n\");
        f__fahrenheit_i := t__celsius_i.round_toward_positive();
        write_output(\"{f__fahrenheit_i}\\n\");
        f__fahrenheit_i := t__celsius_i.round_nearest_even();
        write_output(\"{f__fahrenheit_i}\\n\");
        c__celsius_i := f__fahrenheit_i.round_toward_negative();
        write_output(\"{c__celsius_i}\\n\");
        c__celsius_i := f__fahrenheit_i.round_toward_positive();
        write_output(\"{c__celsius_i}\\n\");
        c__celsius_i := f__fahrenheit_i.round_nearest_even();
        write_output(\"{c__celsius_i}\\n\");
        k__absolute_centikelvin_i := t__celsius_i;
        write_output(\"{k__absolute_centikelvin_i}\\n\");
        write_output(\"{absolute__absolute_kelvin_i(t__celsius_i)}\");
        write_output(\"\\n\");
        restart loop_each;
    } end loop_each;
    d__kelvin_i := warming__kelvin_i(MORNING__CELSIUS_I, AFTERNOON__CELSIUS_I);
    r__rankine_i := d__kelvin_i.round_nearest_even();
    write_output(\"{r__rankine_i}\\n\");
    r__rankine_i := DRIFT__RANKINE_I;
    d__kelvin_i := r__rankine_i.round_toward_negative();
    write_output(\"{d__kelvin_i}\\n\");
    d__kelvin_i := r__rankine_i.round_toward_positive();
    write_output(\"{d__kelvin_i}\\n\");
    d__kelvin_i := r__rankine_i.round_nearest_even();
    write_output(\"{d__kelvin_i}\\n\");
    c__celsius_i := ROOM__CELSIUS_I;
    c__celsius_i := c__celsius_i - d__kelvin_i;
    write_output(\"{c__celsius_i}\\n\");
    write_output(\"{minimum(c__celsius_i, CAP__CELSIUS_I)}\");
    write_output(\"\\n\");
    start context_written_2 {
        constant SHOWN_2__KELVIN_I := BOILING__CELSIUS_I - c__celsius_i;
        write_output(\"{SHOWN_2__KELVIN_I}\");
        leave context_written_2;
    } end context_written_2;
    write_output(\"\\n\");
    start loop_stamps for s__timestamp_seconds_i in stamps__timestamp_seconds_i {
        m__clock_minutes_i := s__timestamp_seconds_i.round_nearest_even();
        write_output(\"{m__clock_minutes_i}\\n\");
        m__clock_minutes_i := s__timestamp_seconds_i.round_toward_negative();
        write_output(\"{m__clock_minutes_i}\\n\");
        m__clock_minutes_i := s__timestamp_seconds_i.round_toward_positive();
        write_output(\"{m__clock_minutes_i}\\n\");
        e__early_seconds_i := s__timestamp_seconds_i;
        write_output(\"{e__early_seconds_i}\\n\");
        restart loop_stamps;
    } end loop_stamps;
    write_output(\"{flight__seconds_i}\\n\");
    return;
} end main;
";
    (
        src.to_string(),
        // Each temperature: to fahrenheit down, up, and to nearest; back to
        // celsius down, up, and to nearest; hundredths of a kelvin above
        // absolute zero; whole kelvin rounded down. -3 celsius is 26.6
        // fahrenheit, 27 fahrenheit is -2.78 celsius; 37 is 98.6, and 99
        // is 37.2.
        "-40\n-40\n-40\n-40\n-40\n-40\n23315\n233\n\
         26\n27\n27\n-3\n-2\n-3\n27015\n270\n\
         32\n32\n32\n0\n0\n0\n27315\n273\n\
         98\n99\n99\n37\n38\n37\n31015\n310\n\
         212\n212\n212\n100\n100\n100\n37315\n373\n\
         27\n-4\n-3\n-4\n24\n24\n76\n\
         -2\n-2\n-1\n-55\n\
         0\n-1\n0\n5\n\
         0\n0\n1\n65\n\
         2\n1\n2\n125\n\
         9000\n",
    )
}

#[test]
fn reading_scales_are_declared_as_points() {
    let (program, d) = crate::front_end_with("", &readings());
    assert!(d.is_empty(), "{d:#?}");
    let listing = super::listing(&program, "main.lane");
    for line in [
        "celsius               a reading: reading of kelvin offset 273.15, so 0 celsius is 273.15 kelvin  (readings.recipe)",
        "fahrenheit            a reading: reading of rankine offset 459.67, so 0 fahrenheit is 45_967/180 kelvin",
        "timestamp_seconds     a reading: reading of seconds, so 0 timestamp_seconds is 0 seconds",
        "clock_minutes         a reading: reading of minutes offset 0.5, so 0 clock_minutes is 30 seconds",
        "early_seconds         a reading: reading of seconds offset -5, so 0 early_seconds is -5 seconds",
    ] {
        assert!(listing.contains(line), "{line}\n{listing}");
    }
    // `point` is no longer a keyword (R101 uses `reading`), so a record may
    // be called `point`.
    let src = "procedure main(void) {\n    variable p__point := point {\n        x__count_i := 1__count_i,\n    };\n    write_output(\"{p__point.x__count_i}\\n\");\n    return;\n} end main;\n";
    let mut r = readings();
    r.push(Recipe {
        file: "point.recipe".into(),
        source: "record point {\n    x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\nunit point_units;\nunit offset_units is reading of point_units offset 2;\n".into(),
    });
    let d = diags_with(&r, src);
    assert!(d.is_empty(), "{d:#?}");
}

#[test]
fn bad_reading_scales() {
    for (recipe, says) in [
        ("unit gauge is reading of count;\n", "`count` has no unit"),
        ("unit gauge is reading of pascals;\n", "not a declared unit"),
        ("unit gauge is reading of celsius;\n", "is a reading itself"),
        (
            "unit gauge is reading of kelvin offset hot;\n",
            "not an exact number",
        ),
        (
            "unit gauge equals 1 * kelvin + 273;\n",
            "reading of kelvin offset",
        ),
        ("unit per_degree is count / celsius;\n", "is a reading"),
        ("unit warm equals 2 * celsius;\n", "is a reading"),
    ] {
        let mut r = readings();
        r.push(Recipe {
            file: "bad.recipe".into(),
            source: recipe.into(),
        });
        let d = diags_with(&r, "");
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0711"],
            "{recipe}: {d:#?}"
        );
        let text = format!("{} {}", d[0].message, d[0].help.as_deref().unwrap_or(""));
        assert!(text.contains(says), "{recipe}: {text}");
        assert_eq!(d[0].file.as_deref(), Some("bad.recipe"));
    }
}

#[test]
fn readings_run_on_both_engines() {
    let (src, out) = reading_program();
    let d = reading_diags(&src);
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        crate::tests::run_in(&readings(), &src, "main", ".".into()),
        Ok(out.to_string())
    );
    let (program, _) = crate::front_end_with(&src, &readings());
    let listing = super::listing(&program, "main.lane");
    for line in [
        "`t__celsius_i` into `f__fahrenheit_i`: celsius -> fahrenheit, × 9/5 + 32 (rounds toward negative infinity)",
        "`f__fahrenheit_i` into `c__celsius_i`: fahrenheit -> celsius, × 5/9 - 160/9 (rounds toward positive infinity)",
        "`t__celsius_i` into `k__absolute_centikelvin_i`: celsius -> absolute_centikelvin, × 100 + 27_315 (exact)",
        "`t__celsius_i` into the result of `absolute__absolute_kelvin_i`: celsius -> absolute_kelvin, + 273.15 (rounds toward negative infinity)",
        "`d__kelvin_i` into `r__rankine_i`: kelvin -> rankine, × 9/5 (rounds to nearest, ties to even)",
        "`s__timestamp_seconds_i` into `m__clock_minutes_i`: timestamp_seconds -> clock_minutes, × 1/60 - 0.5 (rounds to nearest, ties to even)",
        "`s__timestamp_seconds_i` into `e__early_seconds_i`: timestamp_seconds -> early_seconds, + 5 (exact)",
    ] {
        assert!(listing.contains(line), "{line}\n{listing}");
    }
}

#[test]
fn readings_and_differences_follow_their_rules() {
    let decls = "    constant WARMER__CELSIUS_I := 2__celsius_i;\n    constant MILD__FAHRENHEIT_I := 3__fahrenheit_i;\n    constant WARMING__KELVIN_I := 3__kelvin_i;\n    constant DRIFT__RANKINE_I := 3__rankine_i;\n    constant PAUSE__SECONDS_I := 3__seconds_i;\n    constant STAMP__TIMESTAMP_SECONDS_I := 3__timestamp_seconds_i;\n    constant GAIN__COUNT_I := 2__count_i;\n    variable a__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i := 1__celsius_i;\n    variable b__celsius_i range -1_000_000_000__celsius_i .. 1_000_000_000__celsius_i := WARMER__CELSIUS_I;\n    variable f__fahrenheit_i range -1_000_000_000__fahrenheit_i .. 1_000_000_000__fahrenheit_i := MILD__FAHRENHEIT_I;\n    variable d__kelvin_i range -1_000_000_000__kelvin_i .. 1_000_000_000__kelvin_i := WARMING__KELVIN_I;\n    variable r__rankine_i range -1_000_000_000__rankine_i .. 1_000_000_000__rankine_i := DRIFT__RANKINE_I;\n    variable s__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i := PAUSE__SECONDS_I;\n    variable t__timestamp_seconds_i range -1_000_000_000__timestamp_seconds_i .. 1_000_000_000__timestamp_seconds_i := STAMP__TIMESTAMP_SECONDS_I;\n    variable on__flag := false;\n";
    let check = |line: &str| -> Vec<&'static str> {
        reading_diags(&crate::tests::main_with(&format!("{decls}{line}")))
            .iter()
            .map(|d| d.code)
            .collect()
    };
    for line in [
        "    d__kelvin_i := b__celsius_i - a__celsius_i;\n",
        "    a__celsius_i := a__celsius_i + d__kelvin_i;\n",
        "    a__celsius_i := d__kelvin_i + a__celsius_i;\n",
        "    a__celsius_i := a__celsius_i - d__kelvin_i;\n",
        "    a__celsius_i := a__celsius_i + d__kelvin_i;\n",
        "    a__celsius_i := a__celsius_i - 1__kelvin_i;\n",
        "    a__celsius_i := a__celsius_i + 1__kelvin_i;\n",
        "    a__celsius_i := a__celsius_i + 1__kelvin_i;\n",
        "    d__kelvin_i := 1__celsius_i - a__celsius_i;\n",
        "    on__flag := a__celsius_i < b__celsius_i;\n",
        "    on__flag := a__celsius_i == 0;\n",
        "    a__celsius_i := minimum(a__celsius_i, b__celsius_i);\n",
        "    a__celsius_i := maximum(a__celsius_i, 1__celsius_i);\n",
        "    s__seconds_i := t__timestamp_seconds_i - t__timestamp_seconds_i;\n",
        "    d__kelvin_i := -d__kelvin_i * GAIN__COUNT_I;\n",
        "    variable n__count_i range ? := to_count(a__celsius_i);\n",
    ] {
        assert!(check(line).is_empty(), "{line}: {:?}", check(line));
    }
    for (line, code, says) in [
        (
            "    a__celsius_i := a__celsius_i + b__celsius_i;\n",
            "L0716",
            "`a__celsius_i + b__celsius_i` adds two readings; subtract them for a difference (kelvin), or add a difference to a reading",
        ),
        ("    a__celsius_i := a__celsius_i * GAIN__COUNT_I;\n", "L0716", "`a__celsius_i * GAIN__COUNT_I` multiplies a reading (celsius); only a difference (kelvin) can be multiplied"),
        ("    a__celsius_i := GAIN__COUNT_I * a__celsius_i;\n", "L0716", "multiplies a reading"),
        ("    a__celsius_i := (a__celsius_i / GAIN__COUNT_I).round_toward_zero();\n", "L0716", "divides a reading"),
        ("    variable x__count_i range ? := to_count((a__celsius_i / s__seconds_i).round_toward_zero());\n", "L0716", "divides a reading"),
        ("    a__celsius_i := a__celsius_i rem GAIN__COUNT_I;\n", "L0716", "remainder of a reading"),
        ("    a__celsius_i := -a__celsius_i;\n", "L0716", "`-a__celsius_i` negates a reading (celsius)"),
        ("    d__kelvin_i := absolute_value(a__celsius_i);\n", "L0716", "absolute value of a reading"),
        ("    d__kelvin_i := d__kelvin_i - a__celsius_i;\n", "L0716", "subtracts a reading (celsius) from a difference (kelvin)"),
        ("    on__flag := a__celsius_i < d__kelvin_i;\n", "L0716", "`a__celsius_i < d__kelvin_i` mixes a reading (celsius) and a difference (kelvin)"),
        ("    d__kelvin_i := minimum(a__celsius_i, d__kelvin_i);\n", "L0716", "mixes a reading (celsius) and a difference (kelvin)"),
        ("    d__kelvin_i := a__celsius_i;\n", "L0716", "`a__celsius_i` is a reading (celsius), but `d__kelvin_i` is a difference (kelvin)"),
        ("    a__celsius_i := d__kelvin_i;\n", "L0716", "`d__kelvin_i` is a difference (kelvin), but `a__celsius_i` is a reading (celsius)"),
        ("    a__celsius_i := a__celsius_i - b__celsius_i;\n", "L0716", "is a difference (kelvin), but `a__celsius_i` is a reading"),
        ("    a__celsius_i := r__rankine_i;\n", "L0716", "is a difference (rankine), but `a__celsius_i` is a reading (celsius)"),
        ("    a__celsius_i := a__celsius_i + r__rankine_i;\n", "L0712", "e.g. `variable r__kelvin_i range ? := r__rankine_i.round_nearest_even();`"),
        ("    d__kelvin_i := a__celsius_i - f__fahrenheit_i;\n", "L0712", "`a__celsius_i - f__fahrenheit_i` mixes celsius and fahrenheit; convert one first by storing it, e.g. `variable a__fahrenheit_i range ? := a__celsius_i.round_nearest_even();`"),
        ("    on__flag := a__celsius_i < f__fahrenheit_i;\n", "L0712", "mixes celsius and fahrenheit"),
        ("    a__celsius_i := a__celsius_i + s__seconds_i;\n", "L0712", "moves a reading in celsius by seconds, but its differences are kelvin"),
        ("    a__celsius_i := f__fahrenheit_i;\n", "L0715", "`f__fahrenheit_i` converted to celsius can round (× 5/9 - 160/9); say how"),
        ("    variable c__count_i range ? := a__celsius_i;\n", "L0713", "but `c__count_i` is count"),
    ] {
        let d = reading_diags(&crate::tests::main_with(&format!("{decls}{line}")));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec![code],
            "{line}: {d:#?}"
        );
        assert!(d[0].message.contains(says), "{line}: {}", d[0].message);
    }
    // A reading is never converted into a key, as no key is.
    let line =
        "    variable seen__fahrenheit_i_set[2__count_i] range ? := {\n        a__celsius_i.round_toward_negative(),\n    };\n";
    assert_eq!(check(line), vec!["L0713"], "{line}");
    let line = "    variable seen__celsius_i_set[2__count_i] range ? := {\n        a__celsius_i,\n    };\n";
    assert!(check(line).is_empty(), "{line}: {:?}", check(line));
}

/// LN-1013: `index` is a built-in reading of `count`. A position minus a
/// position is a count, a position moves by a count, two positions never
/// add, and a position is its own anchor in brackets.
#[test]
fn index_is_a_position() {
    let decls = "    constant LINE__TEXT := \"key: value\";\n    constant AT__INDEX_I_N := LINE__TEXT.find(\":\");\n    variable p__index_i range ? := first;\n    variable n__count_i range ? := 0;\n    variable c__character := \" \";\n";
    let check = |line: &str| body_codes(&format!("{decls}{line}"));
    for fine in [
        "    n__count_i := p__index_i - first;\n",
        "    p__index_i := p__index_i + n__count_i;\n",
        "    c__character := LINE__TEXT[p__index_i];\n",
        "    c__character := LINE__TEXT[p__index_i + 1__count_i];\n",
        "    write_output(LINE__TEXT[p__index_i .. last]);\n",
        "    write_output(LINE__TEXT[first .. p__index_i]);\n",
        "    n__count_i := to_count(p__index_i);\n",
    ] {
        assert!(check(fine).is_empty(), "{fine}: {:?}", check(fine));
    }
    for (bad, code) in [
        ("    n__count_i := p__index_i;\n", "L0716"),
        ("    p__index_i := n__count_i;\n", "L0716"),
        (
            "    c__character := LINE__TEXT[first + p__index_i];\n",
            "L0716",
        ),
        ("    n__count_i := p__index_i * n__count_i;\n", "L0716"),
        (
            "    variable q__count_i_n range ? := LINE__TEXT.find(\":\");\n",
            "L0716",
        ),
    ] {
        assert_eq!(check(bad), vec![code], "{bad}");
    }
    // `index` is built in: a recipe can't declare it, nor build on it.
    assert_eq!(recipe_codes("unit index;\n"), vec!["L0711"]);
    assert_eq!(
        recipe_codes("unit places is index * metres;\n"),
        vec!["L0711"]
    );
}
