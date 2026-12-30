//! Tests of the fixes from AoC 2016 days 6-10 (findings 17-21 of
//! `projects/advent-of-code/2016/README.md`) and of per-set sort orders
//! (R103): the checker's rules, and the same results on the VM and
//! natively (`tests::run_in`; on Linux too in `native/differential.rs`).

use crate::tests::run_in;
use crate::Recipe;

pub(crate) const FIXES_TYPES: &str = "record letter_count {
    count__count_i range 0 .. 100__count_i;
    letter__character;
}
type tag is text[3__count_i];
choice heading {
    NORTH__HEADING,
    SOUTH__HEADING,
}
outcome measured_length {
    LENGTH__MEASURED_LENGTH gives length__count_i range 0 .. 1_000__count_i,
    MALFORMED__MEASURED_LENGTH,
}
";

pub(crate) fn fixes_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "fixes.recipe".into(),
        source: FIXES_TYPES.into(),
    }]
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&fixes_types(), src, "main", std::path::PathBuf::from("."))
}

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &fixes_types())
        .1
        .iter()
        .map(|d| d.code)
        .collect()
}

fn main_with(body: &str) -> String {
    format!("procedure main(void) {{\n{body}    return;\n}} end main;\n")
}

/// Views to the end of a long text, read in place (finding 17, R84), the
/// text helpers on them near the padding, the `\r` and `\t` escapes
/// (finding 21), and a context that acts as a guard (finding 19).
pub(crate) const VIEWS_ESCAPES_AND_GUARDS: &str = r#"constant CAPACITY__COUNT_I := 20_000__count_i;
constant RETURN_AT__COUNT_I := 2__count_i;
constant B_AT__COUNT_I := 2__count_i;
constant PADDING_AT__COUNT_I := 3__count_i;
constant SECOND_LINE_AT__COUNT_I := 4__count_i;
constant LAST_RETURN_AT__COUNT_I := 12__count_i;
constant TEXT_END__COUNT_I := 14__count_i;
constant APPLES__COUNT_I := 2__count_i;
constant PEARS__COUNT_I := 3__count_i;

// The length of the line at the start of `text`, without its line break
// or a carriage return before it.
function line_length__count_i(text__text[]) range 0 .. CAPACITY__COUNT_I {
    constant NEWLINE__INDEX_I_N := text__text.find("\n");
    variable length__count_i range 0 .. CAPACITY__COUNT_I := text__text.used();
    start context_end on NEWLINE__INDEX_I_N {
        null {
            leave context_end;
        }
        not null {
            length__count_i := NEWLINE__INDEX_I_N - first;
            leave context_end;
        }
    } end context_end;
    return length__count_i if length__count_i == 0;
    return length__count_i - 1__count_i if text__text[first + (length__count_i - 1__count_i)] == "\r";
    return length__count_i;
} end line_length__count_i;

// The sum of two numbers that may be absent, or -1: the context returns
// on every path, so after it both are known present.
function sum_or_none__count_i(a__count_i_n range 0 .. 100__count_i, b__count_i_n range 0 .. 100__count_i) range -1__count_i .. 200__count_i {
    variable missing__count_i range 0 .. 2__count_i := 0;
    start context_missing if (a__count_i_n is null) or (b__count_i_n is null) {
        missing__count_i := 1__count_i;
        return -missing__count_i;
    } end context_missing;
    return a__count_i_n + b__count_i_n;
} end sum_or_none__count_i;

procedure main(void) {
    variable input__text[CAPACITY__COUNT_I] := "";
    variable start__count_i range 0 .. CAPACITY__COUNT_I + 1__count_i := 0;
    variable lines__count_i range 0 .. CAPACITY__COUNT_I := 0;
    variable letters__count_i range 0 .. CAPACITY__COUNT_I := 0;
    variable spaced__text[8__count_i] := "a b  ";
    input__text := "ab\r\ncde\n\tfgh\r\n";
    // A loop over the lines, each a view to the end of the text.
    start loop_lines if start__count_i < input__text.used() {
        constant LENGTH__COUNT_I := line_length__count_i(input__text[first + start__count_i .. last]);
        lines__count_i := lines__count_i + 1__count_i;
        letters__count_i := letters__count_i + LENGTH__COUNT_I;
        write_output(input__text[first + start__count_i .. first + start__count_i + (LENGTH__COUNT_I - 1__count_i)]);
        write_output("\n");
        start__count_i := start__count_i + (LENGTH__COUNT_I + 1__count_i);
        start context_crlf if input__text[first + start__count_i] == "\n" {
            start__count_i := start__count_i + 1__count_i;
            leave context_crlf;
        } end context_crlf;
        restart loop_lines;
    } end loop_lines;
    write_output("{lines__count_i}\n");
    write_output("{letters__count_i}\n");
    start context_written_1 {
        constant SHOWN_1__COUNT_I := character_code("\r");
        write_output("{SHOWN_1__COUNT_I}");
        leave context_written_1;
    } end context_written_1;
    write_output("\n");
    start context_written_2 {
        constant SHOWN_2__COUNT_I := character_code("\t");
        write_output("{SHOWN_2__COUNT_I}");
        leave context_written_2;
    } end context_written_2;
    write_output("\n");
    write_output("{character_code(input__text[first + RETURN_AT__COUNT_I])}");
    write_output("\n");
    // Trailing spaces are data, so they match (LN-128).
    start context_shown_28 if spaced__text.find(" ") is null {
        write_output("true\n");
        leave context_shown_28;
    } else {
        write_output("false\n");
        leave context_shown_28;
    } end context_shown_28;
    start context_shown_29 if spaced__text[first + B_AT__COUNT_I .. last].find(" ") is null {
        write_output("true\n");
        leave context_shown_29;
    } else {
        write_output("false\n");
        leave context_shown_29;
    } end context_shown_29;
    start context_shown_30 if spaced__text[first + PADDING_AT__COUNT_I .. last].find(" ") is null {
        write_output("true\n");
        leave context_shown_30;
    } else {
        write_output("false\n");
        leave context_shown_30;
    } end context_shown_30;
    start context_shown_32 if spaced__text[first + 1__count_i .. last].starts_with(" ") {
        write_output("true\n");
        leave context_shown_32;
    } else {
        write_output("false\n");
        leave context_shown_32;
    } end context_shown_32;
    start context_shown_34 if spaced__text[first + PADDING_AT__COUNT_I .. last].starts_with(" ") {
        write_output("true\n");
        leave context_shown_34;
    } else {
        write_output("false\n");
        leave context_shown_34;
    } end context_shown_34;
    start context_shown_35 if spaced__text[first + B_AT__COUNT_I .. last].find_last("b") is null {
        write_output("true\n");
        leave context_shown_35;
    } else {
        write_output("false\n");
        leave context_shown_35;
    } end context_shown_35;
    start context_shown_36 if input__text[first + SECOND_LINE_AT__COUNT_I .. last].find("fgh") is null {
        write_output("true\n");
        leave context_shown_36;
    } else {
        write_output("false\n");
        leave context_shown_36;
    } end context_shown_36;
    start context_shown_37 if input__text[first + LAST_RETURN_AT__COUNT_I .. last].find("\n") is null {
        write_output("true\n");
        leave context_shown_37;
    } else {
        write_output("false\n");
        leave context_shown_37;
    } end context_shown_37;
    start context_shown_38 if input__text[first + TEXT_END__COUNT_I .. last].find("\n") is null {
        write_output("true\n");
        leave context_shown_38;
    } else {
        write_output("false\n");
        leave context_shown_38;
    } end context_shown_38;
    start context_shown_39 if "12 apples"[first + 1__count_i .. last].parse_integer() is null {
        write_output("true\n");
        leave context_shown_39;
    } else {
        write_output("false\n");
        leave context_shown_39;
    } end context_shown_39;
    write_output("{sum_or_none__count_i(APPLES__COUNT_I, PEARS__COUNT_I)}");
    write_output("\n");
    write_output("{sum_or_none__count_i(null, PEARS__COUNT_I)}");
    write_output("\n");
    write_output("{sum_or_none__count_i(APPLES__COUNT_I, null)}");
    write_output("\n");
    return;
} end main;
"#;

pub(crate) const VIEWS_ESCAPES_AND_GUARDS_OUTPUT: &str = "ab\ncde\n\tfgh\n3\n9\n13\n9\n13\nfalse\nfalse\nfalse\ntrue\ntrue\nfalse\nfalse\nfalse\ntrue\nfalse\n5\n-1\n-1\n";

/// Sets in their own order (R103): a set of records and sets of single
/// values (numbers and a named text type), through `add`, `first()`,
/// `last()`, `without_first()`, `contains`, `index_of`, iteration,
/// printing, a parameter, and a function's result.
pub(crate) const SET_ORDERS: &str = r#"constant TOP__COUNT_I := 2__count_i;
constant FREQUENT__COUNT_I := 3__count_i;
constant OCCASIONAL__COUNT_I := 2__count_i;
constant SEEN_LOW__COUNT_I := 5__count_i;
constant SEEN_MIDDLE__COUNT_I := 7__count_i;
constant SEEN_HIGH__COUNT_I := 50__count_i;

function counted__letter_count(count__count_i range 0 .. 100__count_i, letter__character) {
    return letter_count {
        count__count_i := count__count_i,
        letter__character := letter__character,
    };
} end counted__letter_count;

// The first two items of a set, in the same order.
function top__letter_count_set(tallies__letter_count_set order (count__count_i descending, letter__character ascending)) order (count__count_i descending, letter__character ascending) {
    variable best__letter_count_set[4__count_i] order (count__count_i descending, letter__character ascending) := {};
    start loop_take for tally__letter_count in tallies__letter_count_set {
        leave loop_take if best__letter_count_set.used() == TOP__COUNT_I;
        best__letter_count_set := best__letter_count_set.add(tally__letter_count);
        restart loop_take;
    } end loop_take;
    return best__letter_count_set;
} end top__letter_count_set;

procedure ends(tallies__letter_count_set order (count__count_i descending, letter__character ascending)) {
    constant FIRST__LETTER_COUNT_N := tallies__letter_count_set.first();
    constant LAST__LETTER_COUNT_N := tallies__letter_count_set.last();
    constant AT__INDEX_I_N := tallies__letter_count_set.index_of(counted__letter_count(OCCASIONAL__COUNT_I, "c"));
    return if (FIRST__LETTER_COUNT_N is null) or (LAST__LETTER_COUNT_N is null) or (AT__INDEX_I_N is null);
    write_output("{FIRST__LETTER_COUNT_N.letter__character}\n");
    write_output("{LAST__LETTER_COUNT_N.letter__character}\n");
    start context_shown {
        constant AT__COUNT_I := AT__INDEX_I_N - first;
        write_output("{AT__COUNT_I}\n");
        leave context_shown;
    } end context_shown;
    return;
} end ends;

procedure main(void) {
    variable common__letter_count_set[26__count_i] order (count__count_i descending, letter__character ascending) := {};
    variable copy__letter_count_set[26__count_i] order (count__count_i descending, letter__character ascending) := {};
    variable plain__letter_count_set[26__count_i] := {};
    variable seen__count_i_set[10__count_i] range 0 .. 100__count_i order (descending) := {
        SEEN_LOW__COUNT_I,
        SEEN_HIGH__COUNT_I,
    };
    variable tags__tag_set[4__count_i] order (descending) := {};
    variable kept__count_i range 0 .. 26__count_i := 0;
    common__letter_count_set := common__letter_count_set.add(counted__letter_count(1__count_i, "z"));
    common__letter_count_set := common__letter_count_set.add(counted__letter_count(FREQUENT__COUNT_I, "b"));
    common__letter_count_set := common__letter_count_set.add(counted__letter_count(FREQUENT__COUNT_I, "a"));
    common__letter_count_set := common__letter_count_set.add(counted__letter_count(OCCASIONAL__COUNT_I, "c"));
    common__letter_count_set := common__letter_count_set.add(counted__letter_count(FREQUENT__COUNT_I, "a"));
    plain__letter_count_set := plain__letter_count_set.add(counted__letter_count(1__count_i, "z"));
    plain__letter_count_set := plain__letter_count_set.add(counted__letter_count(FREQUENT__COUNT_I, "b"));
    write_output("{{");
    start loop_shown_53 for shown_53__letter_count in common__letter_count_set {
        start context_shown_54 if loop_shown_53.restarts() > 0 {
            write_output(", ");
            leave context_shown_54;
        } end context_shown_54;
        write_output("letter_count {{ ");
        write_output("count__count_i := ");
        write_output("{shown_53__letter_count.count__count_i}");
        write_output(", letter__character := ");
        write_output("{shown_53__letter_count.letter__character}");
        write_output(" }}");
        restart loop_shown_53;
    } end loop_shown_53;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_42 for shown_42__letter_count in plain__letter_count_set {
        start context_shown_43 if loop_shown_42.restarts() > 0 {
            write_output(", ");
            leave context_shown_43;
        } end context_shown_43;
        write_output("letter_count {{ ");
        write_output("count__count_i := ");
        write_output("{shown_42__letter_count.count__count_i}");
        write_output(", letter__character := ");
        write_output("{shown_42__letter_count.letter__character}");
        write_output(" }}");
        restart loop_shown_42;
    } end loop_shown_42;
    write_output("}}");
    write_output("\n");
    ends(common__letter_count_set);
    write_output("{common__letter_count_set.used()}");
    write_output("\n");
    start context_shown_47 if common__letter_count_set.contains(counted__letter_count(OCCASIONAL__COUNT_I, "c")) {
        write_output("true\n");
        leave context_shown_47;
    } else {
        write_output("false\n");
        leave context_shown_47;
    } end context_shown_47;
    start context_shown_49 if common__letter_count_set.contains(counted__letter_count(OCCASIONAL__COUNT_I, "d")) {
        write_output("true\n");
        leave context_shown_49;
    } else {
        write_output("false\n");
        leave context_shown_49;
    } end context_shown_49;
    write_output("{{");
    start loop_shown_50 for shown_50__letter_count in top__letter_count_set(common__letter_count_set) {
        start context_shown_51 if loop_shown_50.restarts() > 0 {
            write_output(", ");
            leave context_shown_51;
        } end context_shown_51;
        write_output("letter_count {{ ");
        write_output("count__count_i := ");
        write_output("{shown_50__letter_count.count__count_i}");
        write_output(", letter__character := ");
        write_output("{shown_50__letter_count.letter__character}");
        write_output(" }}");
        restart loop_shown_50;
    } end loop_shown_50;
    write_output("}}");
    write_output("\n");
    copy__letter_count_set := common__letter_count_set;
    common__letter_count_set := common__letter_count_set.without_first();
    write_output("{{");
    start loop_shown_53_2 for shown_53__letter_count in common__letter_count_set {
        start context_shown_54_2 if loop_shown_53_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_54_2;
        } end context_shown_54_2;
        write_output("letter_count {{ ");
        write_output("count__count_i := ");
        write_output("{shown_53__letter_count.count__count_i}");
        write_output(", letter__character := ");
        write_output("{shown_53__letter_count.letter__character}");
        write_output(" }}");
        restart loop_shown_53_2;
    } end loop_shown_53_2;
    write_output("}}");
    write_output("\n");
    write_output("{copy__letter_count_set.used()}");
    write_output("\n");
    // A priority queue, most common first.
    start loop_drain if copy__letter_count_set.used() > 0 {
        constant NEXT__LETTER_COUNT_N := copy__letter_count_set.first();
        copy__letter_count_set := copy__letter_count_set.without_first();
        leave loop_drain if NEXT__LETTER_COUNT_N is null;
        write_output("{NEXT__LETTER_COUNT_N.letter__character}\n");
        kept__count_i := kept__count_i + 1__count_i;
        restart loop_drain;
    } end loop_drain;
    write_output("{kept__count_i}\n");
    seen__count_i_set := seen__count_i_set.add(SEEN_MIDDLE__COUNT_I);
    seen__count_i_set := seen__count_i_set.add(SEEN_HIGH__COUNT_I);
    write_output("{{");
    start loop_shown_63 for shown_63__count_i in seen__count_i_set {
        start context_shown_64 if loop_shown_63.restarts() > 0 {
            write_output(", ");
            leave context_shown_64;
        } end context_shown_64;
        write_output("{shown_63__count_i}");
        restart loop_shown_63;
    } end loop_shown_63;
    write_output("}}");
    write_output("\n");
    start loop_each for seen__count_i in seen__count_i_set {
        write_output("{seen__count_i}\n");
        restart loop_each;
    } end loop_each;
    seen__count_i_set := seen__count_i_set.without_last();
    write_output("{{");
    start loop_shown_63_2 for shown_63__count_i in seen__count_i_set {
        start context_shown_64_2 if loop_shown_63_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_64_2;
        } end context_shown_64_2;
        write_output("{shown_63__count_i}");
        restart loop_shown_63_2;
    } end loop_shown_63_2;
    write_output("}}");
    write_output("\n");
    tags__tag_set := tags__tag_set.add("ab");
    tags__tag_set := tags__tag_set.add("abc");
    tags__tag_set := tags__tag_set.add("b");
    write_output("{{");
    start loop_shown_tags for shown_tag__tag in tags__tag_set {
        start context_shown_tags_comma if loop_shown_tags.restarts() > 0 {
            write_output(", ");
            leave context_shown_tags_comma;
        } end context_shown_tags_comma;
        write_output("{shown_tag__tag}");
        restart loop_shown_tags;
    } end loop_shown_tags;
    write_output("}}");
    write_output("\n");
    start context_shown_70 if tags__tag_set.contains("ab") {
        write_output("true\n");
        leave context_shown_70;
    } else {
        write_output("false\n");
        leave context_shown_70;
    } end context_shown_70;
    return;
} end main;
"#;

pub(crate) const SET_ORDERS_OUTPUT: &str = "{letter_count { count__count_i := 3, letter__character := a }, letter_count { count__count_i := 3, letter__character := b }, letter_count { count__count_i := 2, letter__character := c }, letter_count { count__count_i := 1, letter__character := z }}
{letter_count { count__count_i := 1, letter__character := z }, letter_count { count__count_i := 3, letter__character := b }}
a
z
2
4
true
false
{letter_count { count__count_i := 3, letter__character := a }, letter_count { count__count_i := 3, letter__character := b }}
{letter_count { count__count_i := 3, letter__character := b }, letter_count { count__count_i := 2, letter__character := c }, letter_count { count__count_i := 1, letter__character := z }}
4
a
b
c
z
4
{50, 7, 5}
50
7
5
{50, 7}
{b, abc, ab}
true
";

#[test]
fn views_escapes_and_guards_run_the_same_on_both_engines() {
    assert_eq!(
        run(VIEWS_ESCAPES_AND_GUARDS).unwrap(),
        VIEWS_ESCAPES_AND_GUARDS_OUTPUT
    );
}

#[test]
fn a_view_is_a_window_not_a_copy() {
    use crate::span::Span;
    use crate::value::Value;
    // A view of a long array shares its items (R84, 10.4): a pointer and a
    // length, whatever the length.
    let long = Value::array(vec![Value::Char(b'x'); 100_000]);
    let cuts = [crate::collections::Cut::Range(99_990, None)];
    let sels = crate::collections::view_cuts(&long, &cuts, Span::default()).unwrap();
    let view = crate::collections::view_read(&long, &sels);
    let (Value::Array(whole), Value::Array(window)) = (&long, &view) else {
        panic!("arrays");
    };
    assert_eq!(window.len(), 10);
    assert!(!window.is_whole());
    assert!(
        std::ptr::eq(&whole[99_990], &window[0]),
        "the window is copied"
    );
    // Kept in a variable, the window is copied out, so it holds only
    // itself.
    let Value::Array(kept) = view.clone().kept() else {
        panic!("an array");
    };
    assert!(kept.is_whole());
    assert_eq!(kept.len(), 10);
    assert_eq!(view, Value::Array(kept));
}

#[test]
fn escapes_in_text_and_characters() {
    // `\r` and `\t` are characters; other escapes are still L0103.
    assert!(codes(&main_with("    start context_written_3 {\n        constant SHOWN_3__COUNT_I := character_code(\"\\r\");\n        write_output(\"{SHOWN_3__COUNT_I}\");\n        leave context_written_3;\n    } end context_written_3;\n")).is_empty());
    assert!(codes(&main_with("    write_output(\"a\\tb\\r\\n\");\n")).is_empty());
    assert_eq!(
        codes(&main_with("    write_output(\"\\q\\n\");\n")),
        vec!["L0103"]
    );
    let help = crate::diag::explain("L0103").unwrap();
    assert!(help.contains("`\\r` (a carriage return, 13)"), "{help}");
}

#[test]
fn a_context_that_always_returns_is_a_guard() {
    let function = |body: &str| {
        codes(&format!(
            "function f__count_i(a__count_i_n range 0 .. 9__count_i, b__count_i_n range 0 .. 9__count_i) range 0 .. 18__count_i {{
    variable seen__count_i range 0 .. 1__count_i := 0;
{body}    return a__count_i_n + b__count_i_n;
}} end f__count_i;
"
        ))
    };
    // Every path returns: the lines after it know both are present.
    let guard = "    start context_missing if (a__count_i_n is null) or (b__count_i_n is null) {
        seen__count_i := 1__count_i;
        return 0;
    } end context_missing;
";
    assert!(function(guard).is_empty(), "{:?}", function(guard));
    // Paths that return, restart the context (which tests the condition
    // again), or leave an enclosing context.
    let nested = "    start context_outer {
        start loop_missing if a__count_i_n is null {
            start context_which if seen__count_i == 0 {
                seen__count_i := 1__count_i;
                restart loop_missing;
            } end context_which;
            return 0;
        } end loop_missing;
        start context_other if b__count_i_n is null {
            leave context_outer;
        } end context_other;
        return a__count_i_n + b__count_i_n;
    } end context_outer;
    return 0;
";
    let nested_codes = codes(&format!(
        "function f__count_i(a__count_i_n range 0 .. 9__count_i, b__count_i_n range 0 .. 9__count_i) range 0 .. 18__count_i {{
    variable seen__count_i range 0 .. 1__count_i := 0;
{nested}}} end f__count_i;
"
    ));
    // Only that `loop_missing`, which restarts, has no bound and no
    // measure (L0955, LN-548).
    assert_eq!(nested_codes, vec!["L0955"], "{nested_codes:?}");
    // Not a guard: a path leaves the context itself, there is an `else`,
    // or a second arm.
    for body in [
        "    start context_missing if (a__count_i_n is null) or (b__count_i_n is null) {
        leave context_missing if seen__count_i == 0;
        return 0;
    } end context_missing;
",
    ] {
        assert!(function(body).contains(&"L0815"), "{body}");
    }
    // The proof ends at the first assignment, as for other guards.
    let assigned = function(
        "    start context_missing if a__count_i_n is null {
        return 0;
    } end context_missing;
    a__count_i_n := null;
",
    );
    assert!(assigned.contains(&"L0815"), "{assigned:?}");
    // Where every path out of a context knows the values present, the
    // lines after it do too (LN-1522): here the one path out is the
    // `else`, after both tests failed.
    let joined = function(
        "    start context_missing if (a__count_i_n is null) or (b__count_i_n is null) {
        return 0;
    } else {
        // both are present here, and the only way out is this
        leave context_missing;
    } end context_missing;
",
    );
    assert!(joined.is_empty(), "{joined:?}");
    // Two arms that return: the one way past is when both tests failed,
    // so both are present after (an `else if` chain still ends in `else`,
    // L0211).
    let chain = function(
        "    start context_missing if a__count_i_n is null {
        return 0;
    } else if b__count_i_n is null {
        return 1__count_i;
    } end context_missing;
",
    );
    assert_eq!(chain, vec!["L0211"], "{chain:?}");
    let help = crate::diag::explain("L0815").unwrap();
    assert!(help.contains("a context that acts as a guard"), "{help}");
}

#[test]
fn a_value_named_like_a_member_is_one_error() {
    // A parameter with an outcome member's name (finding 18): one error,
    // naming the member, and nothing for its uses.
    let src = "procedure show(length__measured_length) {
    start context_show on length__measured_length {
        LENGTH__MEASURED_LENGTH {
            write_output(\"{length__measured_length.length__count_i}\\n\");
            leave context_show;
        }
        MALFORMED__MEASURED_LENGTH {
            leave context_show;
        }
    } end context_show;
    return;
} end show;
";
    let diags = crate::front_end_with(src, &fixes_types()).1;
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].code, "L0607");
    assert_eq!(
        diags[0].message,
        "`length__measured_length` is the name of `LENGTH__MEASURED_LENGTH`, a member of the outcome `measured_length` (names ignore case)"
    );
    // A local constant, and a choice member.
    let local = main_with(
        "    constant LENGTH__MEASURED_LENGTH := MALFORMED__MEASURED_LENGTH;
    variable north__heading := SOUTH__HEADING;
    write_output(north__heading == SOUTH__HEADING);
",
    );
    let diags = crate::front_end_with(&local, &fixes_types()).1;
    let messages: Vec<(&str, &str)> = diags.iter().map(|d| (d.code, d.message.as_str())).collect();
    assert_eq!(
        messages,
        vec![
            ("L0607", "`LENGTH__MEASURED_LENGTH` is the name of `LENGTH__MEASURED_LENGTH`, a member of the outcome `measured_length` (names ignore case)"),
            ("L0607", "`north__heading` is the name of `NORTH__HEADING`, a member of the choice `heading` (names ignore case)"),
        ]
    );
    // A module-level value: L0604, naming the member too.
    let global = "constant MALFORMED__MEASURED_LENGTH := LENGTH__MEASURED_LENGTH(3__count_i);\n";
    let diags = crate::front_end_with(global, &fixes_types()).1;
    assert_eq!(diags.len(), 1, "{diags:#?}");
    assert_eq!(diags[0].code, "L0604");
    assert!(diags[0]
        .message
        .contains("a member of the outcome `measured_length`"));
    // Elsewhere, the member is still the member.
    let elsewhere = format!(
        "{src_fixed}{main}",
        src_fixed = src.replace("length__measured_length", "result__measured_length"),
        main = main_with(
            "    constant MEASURED__COUNT_I := 4__count_i;\n    show(LENGTH__MEASURED_LENGTH(MEASURED__COUNT_I));\n    show(MALFORMED__MEASURED_LENGTH);\n"
        )
    );
    assert_eq!(run(&elsewhere).unwrap(), "4\n");
}

#[test]
fn sets_run_in_their_own_order_on_both_engines() {
    assert_eq!(run(SET_ORDERS).unwrap(), SET_ORDERS_OUTPUT);
}

#[test]
fn set_orders_are_checked() {
    let decl = |clause: &str| {
        codes(&main_with(&format!(
            "    variable s__letter_count_set[26__count_i] {clause} := {{}};\n"
        )))
    };
    for clause in [
        // Every field, exactly once, each with a direction.
        "order (count__count_i descending)",
        "order (count__count_i descending, count__count_i ascending)",
        "order (count__count_i, letter__character ascending)",
        "order (count__count_i descending, nope__flag ascending)",
        "order (descending)",
        // The default order, written out.
        "order (count__count_i ascending, letter__character ascending)",
    ] {
        assert_eq!(decl(clause), vec!["L0833"], "{clause}");
    }
    // Another field order, all ascending, is not the default.
    assert!(decl("order (letter__character ascending, count__count_i ascending)").is_empty());
    let other = |d: &str| codes(&main_with(&format!("{d}\n")));
    for d in [
        // Single values: one direction, not the default.
        "    variable s__count_i_set[4__count_i] range 0 .. 9__count_i order (ascending) := {};",
        "    variable s__count_i_set[4__count_i] range 0 .. 9__count_i order (x__count_i descending) := {};",
        "    variable s__count_i_set[4__count_i] range 0 .. 9__count_i order (descending, ascending) := {};",
        // Only a set takes an order.
        "    variable m__character_to_count_i_map[4__count_i] range 0 .. 9__count_i order (descending) := {};",
        "    variable q__count_i_queue[4__count_i] range 0 .. 9__count_i order (descending) := {};",
        "    variable n__count_i range 0 .. 9__count_i order (descending) := 0;",
    ] {
        assert_eq!(other(d), vec!["L0833"], "{d}");
    }
    let map =
        other("    variable m__character_to_count_i_map[4__count_i] range 0 .. 9__count_i order (descending) := {};");
    assert_eq!(map, vec!["L0833"]);
    let message = crate::front_end_with(
        &main_with(
            "    variable m__character_to_count_i_map[4__count_i] range 0 .. 9__count_i order (descending) := {};\n",
        ),
        &[],
    )
    .1[0]
        .message
        .clone();
    assert_eq!(
        message,
        "`m__character_to_count_i_map` is a map, and a map takes no `order`"
    );
    // The order is part of the type: assigning, copying, and passing
    // between orders are errors.
    let ordered = "order (count__count_i descending, letter__character ascending)";
    let types = codes(&format!(
        "procedure show(s__letter_count_set) {{
    write_output(\"{{s__letter_count_set.used()}}\");
    return;
}} end show;
procedure show_ordered(s__letter_count_set {ordered}) {{
    write_output(\"{{s__letter_count_set.used()}}\");
    return;
}} end show_ordered;
function same__letter_count_set(s__letter_count_set {ordered}) {{
    return s__letter_count_set;
}} end same__letter_count_set;
{}",
        main_with(&format!(
            "    variable a__letter_count_set[26__count_i] {ordered} := {{}};
    variable b__letter_count_set[26__count_i] := a__letter_count_set;
    variable c__letter_count_set[26__count_i] {ordered} := a__letter_count_set;
    b__letter_count_set := a__letter_count_set;
    c__letter_count_set := a__letter_count_set.add(letter_count {{
        count__count_i := 1__count_i,
        letter__character := \"a\",
    }});
    show(a__letter_count_set);
    show_ordered(c__letter_count_set);
"
        ))
    ));
    // `b := a` twice (declared and assigned), `show(a)`, and the result
    // of `same`, whose name has no order.
    assert_eq!(types, vec!["L0833", "L0833", "L0833", "L0833"], "{types:?}");
    // `order`, `ascending`, and `descending` are reserved.
    assert!(!codes("procedure order(void) {\n    return;\n} end order;\n").is_empty());
    for word in ["order", "ascending", "descending"] {
        assert!(
            crate::lexer::KEYWORDS
                .iter()
                .any(|k| k.word == word && k.token.is_some()),
            "{word}"
        );
    }
    let help = crate::diag::explain("L0833").unwrap();
    assert!(help.contains("order (descending)"), "{help}");
}
