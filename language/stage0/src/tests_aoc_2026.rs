//! The Advent of Code 2026 feedback (LN-1514 to LN-1535): null checks
//! that follow every path, maps' lookups, defaults, holes that show
//! `null`, context names, range bounds, and the errors around a
//! context's end. Programs run on the VM and natively (`tests::run_in`,
//! which must agree).

use crate::diag::Diagnostic;
use crate::tests::{main_with, run_in};

fn diags(src: &str) -> Vec<Diagnostic> {
    crate::front_end_with(src, &[]).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", std::path::PathBuf::from("."))
}

/// Three numbers, one of them null, to walk.
const VALUES: &str = "    variable values__count_i_n[3__count_i] range 0 .. 9__count_i := {
        1__count_i,
        null,
        3__count_i,
    };
    variable total__count_i range 0 .. 100__count_i := 0;
";

#[test]
fn a_guard_inside_a_nested_context_holds_after_it() {
    // LN-1523: the one way out of `context_get` is after the guard, so
    // the lines after the context know the value is present.
    let src = main_with(&format!(
        "{VALUES}    start loop_walk for each__count_i_n in values__count_i_n {{
        start context_get {{
            leave loop_walk if each__count_i_n is null;
            leave context_get;
        }} end context_get;
        total__count_i := total__count_i + each__count_i_n;
        restart loop_walk;
    }} end loop_walk;
    start loop_more for each__count_i_n in values__count_i_n {{
        restart loop_more if (each__count_i_n is null) or (total__count_i > 50__count_i);
        total__count_i := total__count_i + each__count_i_n;
        restart loop_more;
    }} end loop_more;
    write_output(\"{{total__count_i}}\\n\");
"
    ));
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src).unwrap(), "5\n");
    // A way out that doesn't know it: not present after.
    let src = main_with(&format!(
        "{VALUES}    start loop_walk for each__count_i_n in values__count_i_n {{
        start context_get if total__count_i == 0 {{
            leave loop_walk if each__count_i_n is null;
            leave context_get;
        }} end context_get;
        total__count_i := total__count_i + each__count_i_n;
        restart loop_walk;
    }} end loop_walk;
"
    ));
    assert_eq!(codes(&src), vec!["L0815"]);
}

/// A function of two values that may be null, with `body` before its
/// `return`.
fn branches(body: &str, result: &str) -> String {
    format!(
        "function f__count_i(a__count_i_n range 0 .. 9__count_i, flag__flag) range 0 .. 18__count_i {{
    variable x__count_i_n range 0 .. 9__count_i := a__count_i_n;
    variable total__count_i range 0 .. 18__count_i := 0;
{body}    return {result};
}} end f__count_i;
procedure main(void) {{
    constant NONE__COUNT_I := f__count_i(null, true);
    constant FIVE__COUNT_I := f__count_i(5__count_i, false);
    write_output(\"{{NONE__COUNT_I}} {{FIVE__COUNT_I}}\\n\");
    return;
}} end main;
"
    )
}

#[test]
fn null_checks_follow_every_path_through_a_context() {
    // LN-1522: an earlier arm's test holds in later arms, and what every
    // way out of a context knows holds after it.
    let later_arms = branches(
        "    start context_a if x__count_i_n is null {
        leave context_a;
    } else if x__count_i_n > 3__count_i {
        total__count_i := x__count_i_n;
        leave context_a;
    } else {
        total__count_i := x__count_i_n + 1__count_i;
        leave context_a;
    } end context_a;
",
        "total__count_i",
    );
    assert!(codes(&later_arms).is_empty(), "{:#?}", diags(&later_arms));
    assert_eq!(run(&later_arms).unwrap(), "0 5\n");
    // A default given where the value is null (the form for `??`,
    // LN-1521): present on both ways out.
    let default = branches(
        "    start context_default if x__count_i_n is null {
        x__count_i_n := 4__count_i;
        leave context_default;
    } end context_default;
",
        "x__count_i_n",
    );
    assert!(codes(&default).is_empty(), "{:#?}", diags(&default));
    assert_eq!(run(&default).unwrap(), "4 5\n");
    // The same in an `on`: one branch stores, the other knows.
    let on = branches(
        "    start context_default on x__count_i_n {
        null {
            x__count_i_n := 0;
            leave context_default;
        }
        not null {
            leave context_default;
        }
    } end context_default;
",
        "x__count_i_n",
    );
    assert!(codes(&on).is_empty(), "{:#?}", diags(&on));
    assert_eq!(run(&on).unwrap(), "0 5\n");
    // Not when one way out doesn't know it: here, when `flag__flag` is
    // false.
    let one_way = branches(
        "    start context_some if flag__flag {
        x__count_i_n := 4__count_i;
        leave context_some;
    } end context_some;
",
        "x__count_i_n",
    );
    assert_eq!(codes(&one_way), vec!["L0815"]);
    // A store of a value that is never null holds until the next store.
    let stored = branches(
        "    x__count_i_n := 2__count_i;
    total__count_i := x__count_i_n;
    x__count_i_n := a__count_i_n;
",
        "x__count_i_n",
    );
    assert_eq!(codes(&stored), vec!["L0815"]);
    // Nor after a loop that may store null.
    let looped = branches(
        "    x__count_i_n := 2__count_i;
    start loop_again if loop_again.restarts() < 2__count_i {
        -- decreases 2__count_i - loop_again.restarts();
        total__count_i := x__count_i_n;
        x__count_i_n := a__count_i_n;
        restart loop_again;
    } end loop_again;
",
        "total__count_i",
    );
    assert_eq!(codes(&looped), vec!["L0815"]);
    // `return v if c` reads `v` where `c` is true.
    let returned = branches(
        "    return a__count_i_n + 1__count_i if a__count_i_n is not null;\n",
        "0",
    );
    assert!(codes(&returned).is_empty(), "{:#?}", diags(&returned));
    assert_eq!(run(&returned).unwrap(), "0 6\n");
}

/// A map with one key, 2, holding 5.
const MAP: &str = "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    variable k__count_i range 0 .. 9__count_i := 2__count_i;
    variable total__count_i range 0 .. 999__count_i := 0;
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(2__count_i, 5__count_i);
";

#[test]
fn a_maps_lookup_is_checked_as_a_name_is() {
    // LN-1520: `contains`, `is not null`, `on`, a store, and a for-each
    // over the map each prove `m[k]` present.
    let src = main_with(&format!(
        "{MAP}    start loop_keys for key__count_i in m__count_i_to_count_i_map {{
        total__count_i := total__count_i + m__count_i_to_count_i_map[key__count_i];
        m__count_i_to_count_i_map[key__count_i] := m__count_i_to_count_i_map[key__count_i] + 1__count_i;
        total__count_i := total__count_i + m__count_i_to_count_i_map[key__count_i];
        restart loop_keys;
    }} end loop_keys;
    start context_has if m__count_i_to_count_i_map.contains(k__count_i) {{
        total__count_i := total__count_i + m__count_i_to_count_i_map[k__count_i];
        leave context_has;
    }} end context_has;
    start context_got if m__count_i_to_count_i_map[2__count_i] is not null {{
        total__count_i := total__count_i + m__count_i_to_count_i_map[2__count_i];
        leave context_got;
    }} end context_got;
    start context_on on m__count_i_to_count_i_map[k__count_i] {{
        null {{
            leave context_on;
        }}
        not null {{
            total__count_i := total__count_i + m__count_i_to_count_i_map[k__count_i];
            leave context_on;
        }}
    }} end context_on;
    start context_new if not m__count_i_to_count_i_map.contains(7__count_i) {{
        m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(7__count_i, 0);
        leave context_new;
    }} end context_new;
    m__count_i_to_count_i_map[7__count_i] := m__count_i_to_count_i_map[7__count_i] + 1__count_i;
    leave_if_missing(m__count_i_to_count_i_map, 7__count_i);
    write_output(\"{{total__count_i}}\\n\");
"
    )) + "procedure leave_if_missing(m__count_i_to_count_i_map range 0 .. 99__count_i, k__count_i range 0 .. 9__count_i) {
    variable copy__count_i range 0 .. 99__count_i := 0;
    leave_if_missing_guard(m__count_i_to_count_i_map[k__count_i]);
    start context_read {
        return if m__count_i_to_count_i_map[k__count_i] is null;
        copy__count_i := m__count_i_to_count_i_map[k__count_i];
        leave context_read;
    } end context_read;
    write_output(\"{copy__count_i} \");
    return;
} end leave_if_missing;
procedure leave_if_missing_guard(v__count_i_n range 0 .. 99__count_i) {
    write_output(\"{v__count_i_n} \");
    return;
} end leave_if_missing_guard;
";
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src).unwrap(), "1 1 29\n");
    // Not after the map is assigned whole, nor after the key changes,
    // nor in a for-each that assigns the map whole.
    for body in [
        "    start context_b if m__count_i_to_count_i_map.contains(k__count_i) {
        m__count_i_to_count_i_map := {};
        total__count_i := m__count_i_to_count_i_map[k__count_i];
        leave context_b;
    } end context_b;
",
        "    start context_c if m__count_i_to_count_i_map.contains(k__count_i) {
        k__count_i := 3__count_i;
        total__count_i := m__count_i_to_count_i_map[k__count_i];
        leave context_c;
    } end context_c;
",
        "    start loop_drop for key__count_i in m__count_i_to_count_i_map {
        total__count_i := m__count_i_to_count_i_map[key__count_i];
        m__count_i_to_count_i_map := {};
        restart loop_drop;
    } end loop_drop;
",
        "    total__count_i := m__count_i_to_count_i_map[k__count_i + 1__count_i];\n",
    ] {
        let src = main_with(&format!("{MAP}{body}"));
        assert_eq!(codes(&src), vec!["L0815"], "{body}");
    }
    // The help says how to check a lookup, or to name a worked-out key.
    let d = diags(&main_with(&format!(
        "{MAP}    total__count_i := m__count_i_to_count_i_map[k__count_i];\n"
    )));
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("leave context_x if m__count_i_to_count_i_map[k__count_i] is null;"),
        "{help}"
    );
    let d = diags(&main_with(&format!(
        "{MAP}    total__count_i := m__count_i_to_count_i_map[k__count_i + 1__count_i];\n"
    )));
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("copy the key into a constant first"),
        "{help}"
    );
}

#[test]
fn a_nullable_value_goes_into_a_nullable_place_and_a_map_holds_none() {
    // LN-1530: a nullable value stored in a nullable variable, field,
    // array element, parameter, or result needs no check; a map's item
    // is never null, which its message says.
    let src = "function pick__count_i_n(a__count_i_n range 0 .. 9__count_i) range 0 .. 9__count_i {
    return a__count_i_n;
} end pick__count_i_n;
procedure main(void) {
    variable values__count_i_n[2__count_i] range 0 .. 9__count_i := { all := null };
    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 9__count_i := {};
    variable a__count_i_n range ? := m__count_i_to_count_i_map[1__count_i];
    variable b__count_i_n range 0 .. 9__count_i;
    b__count_i_n := a__count_i_n;
    b__count_i_n := pick__count_i_n(values__count_i_n[first]);
    values__count_i_n[last] := m__count_i_to_count_i_map[2__count_i];
    values__count_i_n[first] := b__count_i_n;
    write_output(\"{b__count_i_n}\\n\");
    return;
} end main;
";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    assert_eq!(run(src).unwrap(), "null\n");
    let d = diags(&main_with(&format!(
        "{MAP}    m__count_i_to_count_i_map[2__count_i] := m__count_i_to_count_i_map[3__count_i];\n"
    )));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(
        d[0].message.contains("a map holds no null"),
        "{}",
        d[0].message
    );
}

#[test]
fn other_languages_null_defaults_and_tests_say_how_lane_writes_them() {
    // LN-1521: `??` and `?:` are L0825, whose help gives the forms.
    for op in ["??", "?:"] {
        let d = diags(&main_with(&format!(
            "{MAP}    total__count_i := m__count_i_to_count_i_map[k__count_i] {op} 0;\n"
        )));
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0825");
        assert!(
            d[0].message.contains(&format!("no `{op}`")),
            "{}",
            d[0].message
        );
        let help = d[0].help.as_deref().unwrap();
        assert!(help.contains("is null { value__count_i_n := 0;"), "{help}");
    }
    // `x not null` is one error, and is read as the test it means.
    let src = main_with(
        "    variable a__count_i_n range 0 .. 9__count_i := null;
    variable total__count_i range 0 .. 9__count_i := 0;
    start context_a if a__count_i_n not null {
        total__count_i := a__count_i_n;
        leave context_a;
    } end context_a;
",
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0814");
    assert_eq!(
        d[0].message,
        "a null test is written `a__count_i_n is not null`, with `is`"
    );
    // In an `on`, a branch is labelled by its case alone.
    let src = main_with(
        "    variable a__count_i_n range 0 .. 9__count_i := null;
    start context_a on a__count_i_n {
        null {
            leave context_a;
        }
        value not null {
            leave context_a;
        }
    } end context_a;
",
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert!(
        d[0].message.contains("labelled `not null`"),
        "{}",
        d[0].message
    );
}

#[test]
fn a_plain_hole_shows_null() {
    // LN-1531: a nullable number or character shows `null` when it is
    // null, written or as a value, on both engines.
    let src = main_with(
        "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    variable a__count_i_n range 0 .. 9__count_i := null;
    variable c__character_n := null;
    variable line__text[40__count_i] := \"\";
    constant B__COUNT_I_N := m__count_i_to_count_i_map[3__count_i];
    write_output(\"a={a__count_i_n} c={c__character_n} b={B__COUNT_I_N}\\n\");
    line__text := \"[{a__count_i_n}|{c__character_n}]\";
    write_output(\"{line__text}\\n\");
    a__count_i_n := 7__count_i;
    c__character_n := \"z\";
    line__text := \"[{a__count_i_n}|{c__character_n}]\";
    write_output(\"{line__text} {a__count_i_n}\\n\");
",
    );
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(
        run(&src).unwrap(),
        "a=null c=null b=null\n[null|null]\n[7|z] 7\n"
    );
}

#[test]
fn two_contexts_named_alike_in_one_routine_are_l0414() {
    // LN-1527.
    let src = main_with(
        "    variable total__count_i range 0 .. 9__count_i := 0;
    start context_a {
        total__count_i := 1__count_i;
        leave context_a;
    } end context_a;
    start context_a {
        total__count_i := 2__count_i;
        leave context_a;
    } end context_a;
",
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0414");
    assert!(d[0].message.contains("(line 3)"), "{}", d[0].message);
    // In two routines, a name may repeat.
    let two = format!(
        "{}procedure other(void) {{\n    start context_a {{\n        leave context_a;\n    }} end context_a;\n    return;\n}} end other;\n",
        main_with("    start context_a {\n        leave context_a;\n    } end context_a;\n")
    );
    assert!(codes(&two).is_empty(), "{:#?}", diags(&two));
}

#[test]
fn a_range_bound_may_be_a_capacity_or_a_constant_texts_used() {
    // LN-1532.
    let src = "constant WAYPOINT__TEXT := \"abcdef\";
constant SIZE__COUNT_I := WAYPOINT__TEXT.capacity();
procedure main(void) {
    constant LOCAL__TEXT := \"abc\";
    variable a__count_i range 0 .. WAYPOINT__TEXT.capacity() := 0;
    variable b__count_i range 0 .. WAYPOINT__TEXT.used() - 1__count_i := 0;
    variable c__count_i range 0 .. SIZE__COUNT_I := 0;
    variable d__count_i range 0 .. LOCAL__TEXT.capacity() := 0;
    variable line__text[80__count_i] := \"\";
    variable e__count_i range 0 .. line__text.capacity() := 0;
    a__count_i := 6__count_i;
    b__count_i := 5__count_i;
    c__count_i := SIZE__COUNT_I;
    d__count_i := 3__count_i;
    e__count_i := 80__count_i;
    write_output(\"{a__count_i} {b__count_i} {c__count_i} {d__count_i} {e__count_i}\\n\");
    return;
} end main;
";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    assert_eq!(run(src).unwrap(), "6 5 6 3 80\n");
    // A constant worked out while the program runs can't bound a range.
    let late = "procedure f(line__text[]) {
    constant USED__COUNT_I := line__text.used();
    variable a__count_i range 0 .. USED__COUNT_I := 0;
    return;
} end f;
";
    let d = diags(late);
    let bound: Vec<&Diagnostic> = d.iter().filter(|d| d.code == "L0722").collect();
    assert_eq!(bound.len(), 1, "{d:#?}");
    assert!(
        bound[0].message.contains("known when compiling"),
        "{}",
        bound[0].message
    );
}

#[test]
fn a_contexts_end_gives_one_error_when_it_or_its_semicolon_is_missing() {
    // LN-1533: no L0918 for a for-each whose `restart` the parser lost,
    // and the error names the context to close.
    let src = main_with(
        "    variable values__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    variable total__count_i range 0 .. 100__count_i := 0;
    start loop_walk for each__count_i in values__count_i {
        start context_big if each__count_i > 5__count_i {
            total__count_i := total__count_i + each__count_i;
            leave context_big;
        }
        restart loop_walk;
    } end loop_walk;
",
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0201");
    assert!(
        d[0].message.contains("`end context_big;`"),
        "{}",
        d[0].message
    );
    // LN-1515 (which reversed LN-1534): the end takes a `;`, and a
    // missing one is one error, L0219.
    let src = main_with(
        "    start context_a {
        leave context_a;
    } end context_a
",
    );
    let d = diags(&src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0219");
    assert_eq!(d[0].message, "`end context_a` ends with `;`");
    assert!(codes(&src.replace("end context_a\n", "end context_a;\n")).is_empty());
}

#[test]
fn a_map_indexed_from_first_is_one_error_naming_the_key() {
    // LN-1519: `m[first + k]` is L0826 alone, and its help gives `m[k]`.
    let d = diags(&main_with(&format!(
        "{MAP}    m__count_i_to_count_i_map[first + k__count_i] := 1__count_i;\n"
    )));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0826");
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.starts_with("write the key alone, `m__count_i_to_count_i_map[k__count_i]`"),
        "{help}"
    );
}

#[test]
fn an_argument_of_another_kind_than_its_parameter_is_refused_when_checking() {
    // LN-1567: these stopped `lane run` with L1010 inside the function.
    let src = "constant DASH__BYTE := 0x2D;
constant LETTER__CHARACTER := \"a\";
function is_zero__flag(symbol__character) {
    return symbol__character == \"0\";
} end is_zero__flag;
function twice__count_i(n__count_i range 0 .. 99__count_i) range 0 .. 198__count_i {
    return n__count_i * 2__count_i;
} end twice__count_i;
procedure main(void) {
    constant A__FLAG := is_zero__flag(DASH__BYTE);
    constant B__FLAG := is_zero__flag(5__count_i);
    constant C__COUNT_I := twice__count_i(LETTER__CHARACTER);
    constant D__FLAG := LETTER__CHARACTER.is_zero__flag();
    return;
} end main;
";
    assert_eq!(codes(src), vec!["L0835", "L0834", "L0834"]);
}

#[test]
fn a_map_adds_a_key_with_add_and_updates_one_that_is_present() {
    // LN-1524: `m := m.add(k, v);` adds a missing key (LN-1550), and
    // `m[k] := v;` updates a key known present, on both engines.
    let src = main_with(
        "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    variable k__count_i range 0 .. 9__count_i := 2__count_i;
    variable total__count_i range 0 .. 999__count_i := 0;
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(k__count_i, 5__count_i);
    m__count_i_to_count_i_map[k__count_i] := m__count_i_to_count_i_map[k__count_i] + 1__count_i;
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(3__count_i, 7__count_i);
    m__count_i_to_count_i_map[3__count_i] := 8__count_i;
    start loop_keys for key__count_i in m__count_i_to_count_i_map {
        m__count_i_to_count_i_map[key__count_i] := m__count_i_to_count_i_map[key__count_i] * 2__count_i;
        total__count_i := total__count_i + m__count_i_to_count_i_map[key__count_i];
        restart loop_keys;
    } end loop_keys;
    write_output(\"{total__count_i}\\n\");
",
    );
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src).unwrap(), "28\n");
    // LN-1550: adding a key known present is L0878, with a store as its
    // help; one that may be present stops when it is (L1027), on both
    // engines, before the map changes.
    let d = diags(&main_with(
        "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(3__count_i, 7__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(3__count_i, 8__count_i);
",
    ));
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0878"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .starts_with("update a key that is present with a store, `m__count_i_to_count_i_map[3__count_i] := 8__count_i;`"));
    let src = main_with(
        "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    variable k__count_i range 0 .. 9__count_i := 3__count_i;
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(k__count_i, 7__count_i);
    write_output(\"added\\n\");
    k__count_i := 3__count_i;
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(k__count_i, 8__count_i);
    write_output(\"{m__count_i_to_count_i_map[k__count_i]}\\n\");
",
    );
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src).unwrap_err(), vec!["L1027"]);
    // Added where it is missing, the same program runs.
    assert_eq!(
        run(&src.replace("k__count_i := 3__count_i;", "k__count_i := 4__count_i;")).unwrap(),
        "added\n8\n"
    );
    // An update of a key that may be missing, and `add` anywhere but its
    // own statement.
    let d = diags(&main_with(
        "    variable m__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    variable n__count_i_to_count_i_map[8__count_i] range 0 .. 99__count_i := {};
    m__count_i_to_count_i_map[1__count_i] := 4__count_i;
    n__count_i_to_count_i_map := m__count_i_to_count_i_map.add(1__count_i, 4__count_i);
",
    ));
    let found: Vec<&str> = d.iter().map(|d| d.code).collect();
    assert_eq!(found, vec!["L0839", "L0822"], "{d:#?}");
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .starts_with("add the key with its value, `m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(1__count_i, 4__count_i);`"));
}

#[test]
fn a_size_may_be_a_capacity_or_a_constant_texts_used() {
    // LN-1532 for sizes: what a range bound may be, an array's size, a
    // collection's capacity and a text's capacity may be too.
    let src = "constant GLOBAL__TEXT := \"abcdefgh\";
constant G__COUNT_I := GLOBAL__TEXT.capacity() - 2__count_i;
procedure main(void) {
    constant LINE__TEXT := \"abcde\";
    constant W__COUNT_I := LINE__TEXT.used();
    constant H__COUNT_I := W__COUNT_I * 2__count_i;
    variable row__character[W__COUNT_I] := { all := \" \" };
    variable grid__character[x: W__COUNT_I][y: H__COUNT_I] := { all := \".\" };
    variable q__count_i_queue[H__COUNT_I] range 0 .. 9__count_i := {};
    variable t__text[LINE__TEXT.capacity()] := \"\";
    variable g__character[G__COUNT_I] := { all := \"a\" };
    variable u__text[GLOBAL__TEXT.used()] := \"\";
    write_output(\"{W__COUNT_I} {H__COUNT_I} {row__character}|\\n\");
    return;
} end main;
";
    assert!(codes(src).is_empty(), "{:#?}", diags(src));
    assert_eq!(run(src).unwrap(), "5 10      |\n");
    // One worked out while the program runs says so, and how to size it.
    let late = "procedure main(void) {
    constant INPUT__TEXT[100__count_i] := read_file(\"x.txt\");
    constant W__COUNT_I := INPUT__TEXT.used();
    variable row__character[W__COUNT_I] := { all := \" \" };
    variable col__character[INPUT__TEXT.used()] := { all := \" \" };
    return;
} end main;
";
    let d = diags(late);
    assert_eq!(d.len(), 2, "{d:#?}");
    assert!(
        d[0].message
            .contains("`W__COUNT_I` is a constant worked out while the program runs"),
        "{}",
        d[0].message
    );
    assert!(
        d[1].message.contains("known only while the program runs"),
        "{}",
        d[1].message
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("[MAX_WIDTH__COUNT_I]"));
}

// The owner's days 3 and 4 (LN-1643 to LN-1662).

#[test]
fn a_chain_of_plus_and_minus_runs_on_both_engines() {
    // LN-1655, LN-1648: `first + w - 1` and `(first + w) - 1` are one
    // position, and a chain of `+` and `-` reads left to right.
    let src = main_with(
        "    constant W__COUNT_I := 3__count_i;
    variable xs__count_i[5__count_i] range -99__count_i .. 99__count_i := { all := 0 };
    xs__count_i[first + W__COUNT_I - 1__count_i] := 10__count_i - 3__count_i - 2__count_i + 1__count_i;
    xs__count_i[(first + W__COUNT_I) - 2__count_i] := 7__count_i;
    xs__count_i[last - W__COUNT_I + 1__count_i] := xs__count_i[first + 2__count_i] - 1__count_i;
    xs__count_i[(last - 1__count_i) + 1__count_i] := 9__count_i;
    write_output(\"{xs__count_i[first + 1__count_i]} {xs__count_i[first + 2__count_i]} {xs__count_i[last]}\\n\");
",
    );
    assert!(codes(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src).unwrap(), "7 5 9\n");
}

#[test]
fn a_while_on_a_start_line_gets_the_loop_from_the_line() {
    // LN-1643.
    let src = main_with(
        "    variable x__count_i range 0 .. 99__count_i := 0;
    start loop_x while x__count_i < 10__count_i {
        x__count_i := x__count_i + 1__count_i;
        restart loop_x;
    } end loop_x;
",
    );
    let d = diags(&src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0212"],
        "{d:#?}"
    );
    assert!(
        d[0].help.as_deref().unwrap().starts_with(
            "write `start loop_x if x__count_i < 10__count_i {`, and end the body with `restart loop_x;`"
        ),
        "{d:#?}"
    );
}

#[test]
fn counting_in_a_for_each_gets_the_loop_from_the_line() {
    // LN-1644: the program's own loop name, count and value.
    let src = main_with(
        "    start loop_k for i__count_i in 3__count_i .. 7__count_i {
        restart loop_k;
    } end loop_k;
",
    );
    let d = diags(&src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0201"],
        "{d:#?}"
    );
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("`start loop_k if loop_k.restarts() < 5__count_i {`"),
        "{help}"
    );
    assert!(
        help.contains("`constant I__COUNT_I := 3__count_i + loop_k.restarts();`"),
        "{help}"
    );
    // Python's `range`, which stops before its end.
    let src = main_with(
        "    start loop_r for i__count_i in range(2, 10) {
        restart loop_r;
    } end loop_r;
",
    );
    let d = diags(&src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0201"],
        "{d:#?}"
    );
    let help = d[0].help.as_deref().unwrap();
    assert!(
        help.contains("`start loop_r if loop_r.restarts() < 8__count_i {`"),
        "{help}"
    );
    assert!(help.contains("`2__count_i + loop_r.restarts()`"), "{help}");
}

#[test]
fn a_near_miss_of_a_jump_names_the_keyword() {
    // LN-1645.
    for (line, code, fix) in [
        ("repeat loop_y;", "L0212", "write `restart loop_y;`"),
        ("continue loop_y;", "L0212", "write `restart loop_y;`"),
        ("break loop_y;", "L0212", "write `leave loop_y;`"),
        (
            "restrat loop_y if x__count_i < 5__count_i;",
            "L0201",
            "write `restart loop_y if x__count_i < 5__count_i;`",
        ),
        ("leve loop_y;", "L0201", "write `leave loop_y;`"),
    ] {
        let src = main_with(&format!(
            "    variable x__count_i range 0 .. 99__count_i := 0;
    start loop_y if x__count_i < 10__count_i {{
        x__count_i := x__count_i + 1__count_i;
        {line}
        restart loop_y;
    }} end loop_y;
"
        ));
        let d = diags(&src);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            [code],
            "{line}: {d:#?}"
        );
        assert_eq!(d[0].help.as_deref(), Some(fix), "{line}");
    }
    let d = diags("function f__count_i(void) range 0 .. 1__count_i {\n    retrun 1__count_i;\n} end f__count_i;\n");
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0201"],
        "{d:#?}"
    );
    assert!(d[0].message.contains("did you mean `return`?"));
}

#[test]
fn a_measure_naming_a_value_of_its_loop_states_the_scope_rule() {
    // LN-1646.
    let src = "function f__count_i(n__count_i range 0 .. 99__count_i) range 0 .. 99__count_i {
    variable i__count_i range 0 .. 99__count_i := 0;
    start loop_x if i__count_i < n__count_i {
        -- decreases LEFT__COUNT_I;
        constant LEFT__COUNT_I := n__count_i - i__count_i;
        i__count_i := i__count_i + 1__count_i;
        restart loop_x;
    } end loop_x;
    return i__count_i;
} end f__count_i;
";
    let d = diags(src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0605"],
        "{d:#?}"
    );
    assert!(d[0].message.starts_with(
        "`LEFT__COUNT_I` is declared inside `loop_x`, after its measure: a loop's `-- decreases` names only what is in scope where the loop starts"
    ));
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("`-- decreases n__count_i - i__count_i;`"));
}

#[test]
fn a_two_dimensional_index_without_names_or_anchors_says_how() {
    // LN-1647.
    let src = |index: &str| {
        main_with(&format!(
            "    variable grid__count_i[y: 3__count_i][x: 3__count_i] range 0 .. 9__count_i := {{ all := 0 }};
    constant I__COUNT_I := 1__count_i;
    constant J__COUNT_I := 2__count_i;
    write_output(\"{{grid__count_i[{index}]}}\\n\");
"
        ))
    };
    let d = diags(&src("first + I__COUNT_I, first + J__COUNT_I"));
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0633"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("`grid__count_i[y: first + I__COUNT_I][x: first + J__COUNT_I]`"));
    let d = diags(&src("y: I__COUNT_I][x: J__COUNT_I"));
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0827"],
        "{d:#?}"
    );
    assert!(d[0]
        .message
        .starts_with("`grid__count_i[y: I__COUNT_I][x: J__COUNT_I]`"));
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .starts_with("write `grid__count_i[y: first + I__COUNT_I][x: first + J__COUNT_I]`"));
    let fine = src("y: (last - I__COUNT_I) - 1__count_i][x: first + J__COUNT_I - 1__count_i");
    assert!(codes(&fine).is_empty(), "{:#?}", diags(&fine));
}

#[test]
fn a_self_call_with_an_error_is_not_a_missing_recursion() {
    // LN-1649: the misspelt self-call is L0605 alone.
    let src = "function fact__count_i(n__count_i range 0 .. 10__count_i) range 1__count_i .. 3_628_800__count_i
-- recursion <= 10__count_i;
-- decreases n__count_i;
{
    return 1__count_i if n__count_i == 0;
    return n__count_i * fact(n__count_i - 1__count_i);
} end fact__count_i;
";
    let d = diags(src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0605"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("did you mean `fact__count_i`?"));
}

#[test]
fn a_context_named_by_its_prefix_alone_needs_a_word() {
    // LN-1650.
    for name in ["loop_", "context_", "loop"] {
        let src = main_with(&format!(
            "    variable x__count_i range 0 .. 9__count_i := 0;
    start {name} if x__count_i < 5__count_i {{
        x__count_i := x__count_i + 1__count_i;
        restart {name};
    }} end {name};
"
        ));
        let d = diags(&src);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            ["L0401"],
            "{name}: {d:#?}"
        );
        assert!(
            d[0].message
                .contains("the prefix needs a word after it, `loop_scan`"),
            "{}",
            d[0].message
        );
    }
}

#[test]
fn a_constant_read_from_a_file_is_one_error() {
    // LN-1662.
    let src = main_with(
        "    constant INPUT__TEXT := read_file(\"x.txt\");
    write_output(INPUT__TEXT[first .. first + 2__count_i]);
    write_output(\"{INPUT__TEXT.used()} {INPUT__TEXT.capacity()} {INPUT__TEXT[first]}\\n\");
",
    );
    let d = diags(&src);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0852"],
        "{d:#?}"
    );
    assert!(d[0]
        .help
        .as_deref()
        .unwrap()
        .contains("`variable input__text[20_000__count_i] := read_file(\"x.txt\");`"));
}

/// Every function and procedure ends `} end name;`, its own name, as a
/// context does (LN-1653): a bare `}` is one L0220 at it, whose help
/// gives the end; another name is L0404, naming the routine; a missing
/// `;` is L0219. Each is read as if it were right, so nothing cascades.
#[test]
fn a_routine_ends_with_its_own_name() {
    let fine = "function twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {\n    return x__count_i * 2__count_i;\n} end twice__count_i;\nprocedure main(void) {\n    write_output(\"{twice__count_i(4__count_i)}\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(fine), Vec::<&str>::new());
    assert_eq!(run(fine).unwrap(), "8\n");

    let bare = "procedure solve(void) {\n    return;\n}\nprocedure main(void) {\n    solve();\n    return;\n} end main;\n";
    let d = diags(bare);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0220"],
        "{d:#?}"
    );
    assert_eq!((d[0].span.line, d[0].span.col), (3, 1));
    assert_eq!(d[0].message, "the procedure `solve` ends with `end solve;`");
    assert!(
        d[0].help
            .as_deref()
            .unwrap()
            .starts_with("write `} end solve;`"),
        "{d:#?}"
    );

    let other = "function twice__count_i(x__count_i range 0 .. 9__count_i) range 0 .. 18__count_i {\n    return x__count_i * 2__count_i;\n} end twice;\n";
    let d = diags(other);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0404"],
        "{d:#?}"
    );
    assert_eq!(
        d[0].message,
        "`end twice` does not match `function twice__count_i`"
    );
    assert!(
        d[0].help
            .as_deref()
            .unwrap()
            .contains("`} end twice__count_i;`"),
        "{d:#?}"
    );

    let semi = "procedure solve(void) {\n    return;\n} end solve\nprocedure main(void) {\n    solve();\n    return;\n} end main;\n";
    let d = diags(semi);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0219"],
        "{d:#?}"
    );
    assert!(
        d[0].help.as_deref().unwrap().contains("`} end solve;`"),
        "{d:#?}"
    );
}

/// LN-1656: one bracket per dimension, each named. A row is the first
/// bracket of an element, a mapping and a renaming go per bracket, and
/// the comma form before LN-1656 is one L0221, read as if each `,` were
/// `][`, so nothing else is reported.
#[test]
fn each_dimension_has_its_own_bracket() {
    let fine = "function total__count_i(cells__count_i[row:][column:] range 0 .. 9__count_i) range 0 .. 81__count_i {\n    return cells__count_i.sum();\n} end total__count_i;\nprocedure main(void) {\n    variable grid__count_i[y: 3__count_i][x: 3__count_i] range 0 .. 9__count_i := { all := 1__count_i };\n    grid__count_i[y: first + 1__count_i][x: first + 2__count_i] := 5__count_i;\n    grid__count_i[y: last] := { all := 2__count_i };\n    write_output(\"{grid__count_i[y: first + 1__count_i].sum()} {grid__count_i[x: last].sum()} {grid__count_i[y: last][x: first .. first + 1__count_i].sum()} {total__count_i(grid__count_i[y is row][x is column])}\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(fine), Vec::<&str>::new(), "{:#?}", diags(fine));
    assert_eq!(run(fine).unwrap(), "7 8 4 16\n");

    let commas = fine
        .replace(
            "[y: 3__count_i][x: 3__count_i]",
            "[y: 3__count_i, x: 3__count_i]",
        )
        .replace(
            "[y: first + 1__count_i][x: first + 2__count_i] :=",
            "[y: first + 1__count_i, x: first + 2__count_i] :=",
        )
        .replace("[row:][column:]", "[row:, column:]");
    let d = diags(&commas);
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        ["L0221", "L0221", "L0221"],
        "{d:#?}"
    );
    let helps: Vec<&str> = d.iter().map(|d| d.help.as_deref().unwrap()).collect();
    assert!(
        helps[0].starts_with("write `cells__count_i[row:][column:]`"),
        "{helps:?}"
    );
    assert!(
        helps[1].starts_with("write `grid__count_i[y: 3__count_i][x: 3__count_i]`"),
        "{helps:?}"
    );
    assert!(
        helps[2].starts_with("write `grid__count_i[y: first + 1__count_i][x: first + 2__count_i]`"),
        "{helps:?}"
    );

    // `all` is not written, at the end or before another dimension
    // (LN-2600).
    let trailing = fine.replace(
        "grid__count_i[y: last] :=",
        "grid__count_i[y: last][x: all] :=",
    );
    assert_eq!(codes(&trailing), ["L0823"]);
    let middle = fine.replace("grid__count_i[x: last]", "grid__count_i[y: all][x: last]");
    assert_eq!(codes(&middle), ["L0823"]);
}

/// LN-2600: an index names the dimensions it fixes or narrows in any
/// order, and every dimension it doesn't name is whole; the declaration's
/// order lays the array out. The same on the VM and natively.
#[test]
fn named_dimensions_in_any_order() {
    let src = "function total__count_i(cells__count_i[row:][column:] range 0 .. 99__count_i) range 0 .. 9_999__count_i {\n    return cells__count_i[row: first].sum() + (10__count_i * cells__count_i[column: last].sum());\n} end total__count_i;\nprocedure main(void) {\n    variable grid__count_i[y: 3__count_i][x: 4__count_i] range 0 .. 99__count_i := { all := 0 };\n    grid__count_i[x: first + 1__count_i][y: first + 2__count_i] := 7__count_i;\n    grid__count_i[y: first + 2__count_i][x: first + 2__count_i] := 1__count_i;\n    grid__count_i[x: last] := { all := 5__count_i };\n    grid__count_i[x: first .. first + 1__count_i][y: first] := { all := 2__count_i };\n    write_output(\"{grid__count_i[y: first + 2__count_i][x: first + 1__count_i]} {grid__count_i[x: first + 1__count_i][y: first + 2__count_i]}\\n\");\n    write_output(\"{grid__count_i[x: last].sum()} {grid__count_i[y: first].sum()} {grid__count_i[y: last].sum()}\\n\");\n    write_output(\"{grid__count_i[x: first + 1__count_i .. first + 2__count_i][y: first + 1__count_i .. last].sum()} {grid__count_i[y: first + 1__count_i .. last][x: first + 1__count_i .. first + 2__count_i].sum()}\\n\");\n    write_output(\"{total__count_i(grid__count_i[x is column][y is row])} {total__count_i(grid__count_i[y is row][x is column])}\\n\");\n    return;\n} end main;\n";
    assert_eq!(codes(src), Vec::<&str>::new(), "{:#?}", diags(src));
    // Row y0: 2 2 0 5; row y1: 0 0 0 5; row y2: 0 7 1 5.
    assert_eq!(run(src).unwrap(), "7 7\n15 9 13\n8 8\n159 159\n");
}
