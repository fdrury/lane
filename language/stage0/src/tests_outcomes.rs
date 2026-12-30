//! Tests of outcomes (R38): the checker's rules, and the same results on
//! the VM and natively (`tests::run_in`; on Linux too in
//! `native/differential.rs`).

use crate::tests::run_in;
use crate::Recipe;

pub(crate) const OUTCOME_TYPES: &str = "unit metres;
unit centimetres equals 1/100 * metres;
type tag is text[3__count_i];
record point {
    x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    y__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}
outcome parsed {
    NUMBER__PARSED gives value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i,
    WORD__PARSED gives word__tag,
    SPOT__PARSED gives spot__point,
    LENGTH__PARSED gives length__centimetres_i range -1_000_000_000__centimetres_i .. 1_000_000_000__centimetres_i,
    MAYBE__PARSED gives best__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i,
    NOTHING__PARSED,
}
record line {
    number__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    result__parsed;
}
";

pub(crate) fn outcome_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "outcomes.recipe".into(),
        source: OUTCOME_TYPES.into(),
    }]
}

/// Builds every member, passes outcomes through functions, records, and
/// arrays, and handles each with `on`.
pub(crate) const OUTCOMES_PROGRAM: &str = "constant NONE__PARSED := NOTHING__PARSED;
constant NUMBER_SCALE__COUNT_I := 10__count_i;
constant WORD_CODE__COUNT_I := 2__count_i;
constant SPOT_CODE__COUNT_I := 3__count_i;
constant LENGTH_CODE__COUNT_I := 4__count_i;
constant ABSENT_CODE__COUNT_I := 5__count_i;
constant BEST_CODE__COUNT_I := 6__count_i;
constant CORNER__POINT := point {
    x__count_i := 3__count_i,
    y__count_i := 4__count_i,
};
constant TOP_SCORE__COUNT_I := 9__count_i;
constant LINE_NUMBER__COUNT_I := 7__count_i;

function parsed_of__parsed(code__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    constant SIX__METRES_I := 6__metres_i;
    return NUMBER__PARSED(code__count_i * NUMBER_SCALE__COUNT_I) if code__count_i == 1__count_i;
    return WORD__PARSED(\"ab\") if code__count_i == WORD_CODE__COUNT_I;
    return SPOT__PARSED(CORNER__POINT) if code__count_i == SPOT_CODE__COUNT_I;
    return LENGTH__PARSED(SIX__METRES_I) if code__count_i == LENGTH_CODE__COUNT_I;
    return MAYBE__PARSED(null) if code__count_i == ABSENT_CODE__COUNT_I;
    return MAYBE__PARSED(TOP_SCORE__COUNT_I) if code__count_i == BEST_CODE__COUNT_I;
    return NONE__PARSED;
} end parsed_of__parsed;

procedure show(item__parsed) {
    start context_show on item__parsed {
        NUMBER__PARSED {
            write_output(\"{item__parsed.value__count_i}\\n\");
            leave context_show;
        }
        WORD__PARSED {
            write_output(\"{item__parsed.word__tag}\\n\");
            write_output(\"{item__parsed.word__tag.capacity()}\");
            write_output(\"\\n\");
            leave context_show;
        }
        SPOT__PARSED {
            write_output(item__parsed.spot__point.x__count_i + item__parsed.spot__point.y__count_i);
            write_output(\"\\n\");
            leave context_show;
        }
        LENGTH__PARSED {
            write_output(\"{item__parsed.length__centimetres_i}\\n\");
            leave context_show;
        }
        MAYBE__PARSED {
            start context_best on item__parsed.best__count_i_n {
                null {
                    write_output(\"no best\\n\");
                    leave context_best;
                }
                not null {
                    write_output(\"{item__parsed.best__count_i_n}\\n\");
                    leave context_best;
                }
            } end context_best;
            leave context_show;
        }
        NOTHING__PARSED {
            write_output(\"nothing\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    variable all__parsed[8__count_i] := { all := NOTHING__PARSED };
    variable line__line := line {
        number__count_i := LINE_NUMBER__COUNT_I,
        result__parsed := parsed_of__parsed(1__count_i),
    };
    variable retries__parsed := parsed_of__parsed(1__count_i);
    start loop_fill if loop_fill.restarts() < all__parsed.capacity() {
        all__parsed[first + loop_fill.restarts()] := parsed_of__parsed(loop_fill.restarts());
        restart loop_fill;
    } end loop_fill;
    start loop_each for item__parsed in all__parsed {
        show(item__parsed);
        restart loop_each;
    } end loop_each;
    show(line__line.result__parsed);
    line__line.result__parsed := WORD__PARSED(\"xyz\");
    start context_line on line__line.result__parsed {
        WORD__PARSED, NUMBER__PARSED {
            write_output(\"{line__line.number__count_i}\\n\");
            leave context_line;
        }
        SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_line;
        }
    } end context_line;
    // `restart` evaluates the value again.
    start loop_retry on retries__parsed {
        NUMBER__PARSED {
            retries__parsed := parsed_of__parsed(WORD_CODE__COUNT_I);
            restart loop_retry;
        }
        WORD__PARSED {
            write_output(\"{retries__parsed.word__tag}\\n\");
            write_output(\"{loop_retry.restarts()}\");
            write_output(\"\\n\");
            leave loop_retry;
        }
        SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave loop_retry;
        }
    } end loop_retry;
    return;
} end main;
";

pub(crate) const OUTCOMES_OUTPUT: &str =
    "nothing\n10\nab\n3\n7\n600\nno best\n9\nnothing\n10\n7\nab\n1\n";

fn codes(src: &str) -> Vec<&'static str> {
    crate::front_end_with(src, &outcome_types())
        .1
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .map(|d| d.code)
        .collect()
}

fn main_with(body: &str) -> String {
    format!("procedure main(void) {{\n    variable p__parsed := NUMBER__PARSED(1__count_i);\n{body}    return;\n}} end main;\n")
}

#[test]
fn outcomes_run_the_same_on_both_engines() {
    let out = run_in(
        &outcome_types(),
        OUTCOMES_PROGRAM,
        "main",
        std::path::PathBuf::from("."),
    );
    assert_eq!(out.unwrap(), OUTCOMES_OUTPUT);
}

#[test]
fn outcome_declarations_are_checked() {
    let recipe = |text: &str| {
        let r = vec![Recipe {
            file: "bad.recipe".into(),
            source: text.into(),
        }];
        crate::front_end_with("procedure main(void) {\n    return;\n} end main;\n", &r)
            .1
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };
    assert!(recipe("outcome read {\n    GOOD__READING,\n}\n").contains(&"L0804"));
    assert!(recipe(
        "outcome read {\n    A__READ gives x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i,\n    B__READ gives x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i,\n}\n"
    )
    .contains(&"L0829"));
    assert!(recipe(
        "outcome read {\n    A__READ gives x__count_i_queue range -1_000_000_000__count_i .. 1_000_000_000__count_i,\n}\n"
    )
    .contains(&"L0829"));
    assert!(recipe("outcome read {\n    A__READ gives x__text,\n}\n").contains(&"L0829"));
    assert!(recipe("outcome read {\n}\n").contains(&"L0803"));
    assert!(recipe("outcome read {\n    A__READ gives n__read,\n}\n").contains(&"L0803"));
    assert!(recipe("outcome read {\n    A__READ\n}\n").contains(&"L0602"));
    // An outcome in a `.lane` file belongs in a recipe.
    let c = crate::front_end_with("outcome read {\n    A__READ,\n}\n", &[]).1;
    assert!(c.iter().any(|d| d.code == "L0802"));
}

#[test]
fn outcomes_are_built_with_their_payload() {
    assert_eq!(
        codes(&main_with("    p__parsed := NUMBER__PARSED;\n")),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with(
            "    p__parsed := NOTHING__PARSED(1__count_i);\n"
        )),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with(
            "    p__parsed := NUMBER__PARSED(1__count_i, 1__count_i);\n"
        )),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := NUMBER__PARSED(null);\n")),
        ["L0813"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := SPOT__PARSED(1__count_i);\n")),
        ["L0818"]
    );
    assert!(codes(&main_with(
        "    variable n__count_i range ? := NOTHING__PARSED;\n"
    ))
    .contains(&"L0818"));
    assert!(codes(&main_with("    NUMBER__PARSED(1__count_i);\n")).contains(&"L0832"));
}

#[test]
fn payloads_are_readable_only_in_their_branch() {
    assert_eq!(
        codes(&main_with(
            "    write_output(\"{p__parsed.value__count_i}\\n\");\n"
        )),
        ["L0831"]
    );
    // The wrong branch, and a shared branch.
    let wrong = "    start context_p on p__parsed {
        NUMBER__PARSED, WORD__PARSED {
            write_output(\"{p__parsed.value__count_i}\\n\");
            leave context_p;
        }
        SPOT__PARSED {
            write_output(\"{p__parsed.value__count_i}\\n\");
            leave context_p;
        }
        LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p;
";
    assert_eq!(codes(&main_with(wrong)), ["L0831", "L0831"]);
    // After an assignment in the branch, the check no longer holds.
    let killed = "    start context_p on p__parsed {
        NUMBER__PARSED {
            p__parsed := NOTHING__PARSED;
            write_output(\"{p__parsed.value__count_i}\\n\");
            leave context_p;
        }
        WORD__PARSED, SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p;
";
    assert_eq!(codes(&main_with(killed)), ["L0831"]);
    // A payload is read-only, and only a member's own payload exists.
    let write = "    start context_p on p__parsed {
        NUMBER__PARSED {
            p__parsed.value__count_i := 1__count_i;
            write_output(p__parsed.missing__count_i);
            leave context_p;
        }
        WORD__PARSED, SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p;
";
    assert_eq!(codes(&main_with(write)), ["L0831", "L0807"]);
}

#[test]
fn outcomes_are_handled_only_with_on() {
    // Every member exactly once.
    let missing = "    start context_p on p__parsed {
        NUMBER__PARSED {
            leave context_p;
        }
    } end context_p;
";
    assert_eq!(codes(&main_with(missing)), ["L0811"]);
    // `on` needs a variable or field.
    let call = "    start context_p on NUMBER__PARSED(1__count_i) {
        NUMBER__PARSED, WORD__PARSED, SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p;
";
    assert_eq!(codes(&main_with(call)), ["L0812"]);
    let compare = "    start context_p if p__parsed == NOTHING__PARSED {\n        leave context_p;\n    } end context_p;\n";
    assert_eq!(codes(&main_with(compare)), ["L0832"]);
    let null = "    start context_p if p__parsed is null {\n        leave context_p;\n    } end context_p;\n";
    assert_eq!(codes(&main_with(null)), ["L0832"]);
    assert_eq!(
        codes(&main_with("    write_output(p__parsed);\n")),
        ["L0832"]
    );
    // A record holding an outcome isn't compared either.
    let record = "    variable a__line := line {
        number__count_i := 1__count_i,
        result__parsed := p__parsed,
    };
    start context_p if a__line == a__line {
        leave context_p;
    } end context_p;
";
    assert_eq!(codes(&main_with(record)), ["L0832"]);
    // Nullable outcomes and collections of outcomes don't exist.
    assert_eq!(
        codes(&main_with("    variable q__parsed_n := null;\n")),
        ["L0832"]
    );
    assert_eq!(
        codes(&main_with(
            "    variable q__parsed_queue[4__count_i] := {};\n"
        )),
        ["L0821"]
    );
    assert_eq!(
        codes(&main_with("    variable q__line_set[4__count_i] := {};\n")),
        ["L0821"]
    );
}

#[test]
fn an_outcome_result_is_never_discarded() {
    let src = "function try__parsed(void) {
    return NOTHING__PARSED;
} end try__parsed;
procedure main(void) {
    null := try__parsed();
    try__parsed();
    return;
} end main;
";
    assert_eq!(codes(src), ["L0832", "L0612"]);
}

#[test]
fn outcome_codes_are_explained() {
    for code in ["L0829", "L0830", "L0831", "L0832"] {
        assert!(crate::diag::explain(code).is_some(), "{code}");
    }
}

// ----- LN-1105: a collection as an outcome's payload ------------------------

/// Outcomes whose payloads are collections, with their capacities fixed
/// in the declaration (LN-1105): a set, a map beside a whole number, and
/// a queue; and an outcome held in a record.
pub(crate) const COLLECTION_PAYLOAD_TYPES: &str = r#"record ip_range {
    low__count_i range 0 .. 4_294_967_295__count_i;
    high__count_i range 0 .. 4_294_967_295__count_i;
}

outcome parsed_ranges {
    RANGES__PARSED_RANGES gives ranges__ip_range_set[8__count_i],
    MALFORMED__PARSED_RANGES,
}

outcome pair {
    TWO__PAIR gives pair__ip_range_set[2__count_i],
    NO_PAIR__PAIR,
}

outcome counted {
    WORDS__COUNTED gives (counts__character_to_count_i_map[4__count_i] range 0 .. 100__count_i, total__count_i range 0 .. 100__count_i),
    QUEUE__COUNTED gives todo__count_i_queue[3__count_i] range 0 .. 9__count_i,
    NOTHING__COUNTED,
}

record line {
    number__count_i range 0 .. 100__count_i;
    result__counted;
}
"#;

pub(crate) fn collection_payload_types() -> Vec<Recipe> {
    vec![Recipe {
        file: "payloads.recipe".into(),
        source: COLLECTION_PAYLOAD_TYPES.into(),
    }]
}

/// A parsing function gives "these ranges, or malformed": the set is
/// copied into the payload when the member is built, returned with the
/// outcome, read in its member's branch (its size, passed on, walked by
/// `for`), and copied out into a variable, which keeps it after the
/// outcome is assigned again.
pub(crate) const SET_PAYLOAD: &str = r#"constant FIVE__COUNT_I := 5__count_i;
constant NINE__COUNT_I := 9__count_i;

function ranges_of__parsed_ranges(n__count_i range 0 .. 10__count_i) {
    variable found__ip_range_set[4__count_i] := {};
    start context_bad if n__count_i > NINE__COUNT_I {
        return MALFORMED__PARSED_RANGES;
    } end context_bad;
    start loop_fill if loop_fill.restarts() < n__count_i {
        found__ip_range_set := found__ip_range_set.add(ip_range {
            low__count_i := loop_fill.restarts(),
            high__count_i := loop_fill.restarts() + FIVE__COUNT_I,
        });
        restart loop_fill;
    } end loop_fill;
    return RANGES__PARSED_RANGES(found__ip_range_set);
} end ranges_of__parsed_ranges;

function total__count_i(ranges__ip_range_set) range 0 .. 1_000__count_i {
    variable sum__count_i range 0 .. 1_000__count_i := 0;
    start loop_each for r__ip_range in ranges__ip_range_set {
        sum__count_i := sum__count_i + (r__ip_range.high__count_i - r__ip_range.low__count_i);
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end total__count_i;

procedure show(parsed__parsed_ranges) {
    start context_show on parsed__parsed_ranges {
        RANGES__PARSED_RANGES {
            write_output("{parsed__parsed_ranges.ranges__ip_range_set.used()} ranges, total {total__count_i(parsed__parsed_ranges.ranges__ip_range_set)}\n");
            leave context_show;
        }
        MALFORMED__PARSED_RANGES {
            write_output("malformed\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure main(void) {
    constant THREE__COUNT_I := 3__count_i;
    constant TEN__COUNT_I := 10__count_i;
    variable kept__ip_range_set[8__count_i] := {};
    variable p__parsed_ranges := ranges_of__parsed_ranges(THREE__COUNT_I);
    show(p__parsed_ranges);
    show(ranges_of__parsed_ranges(0));
    show(ranges_of__parsed_ranges(TEN__COUNT_I));
    start context_keep on p__parsed_ranges {
        RANGES__PARSED_RANGES {
            kept__ip_range_set := p__parsed_ranges.ranges__ip_range_set;
            leave context_keep;
        }
        MALFORMED__PARSED_RANGES {
            leave context_keep;
        }
    } end context_keep;
    p__parsed_ranges := MALFORMED__PARSED_RANGES;
    show(p__parsed_ranges);
    write_output("{kept__ip_range_set.used()} kept\n");
    return;
} end main;
"#;

pub(crate) const SET_PAYLOAD_OUTPUT: &str = "3 ranges, total 15
0 ranges, total 0
malformed
malformed
3 kept
";

/// A map payload beside a number, a queue payload walked by `for`, an
/// outcome kept in a record and an array of records; and a payload built
/// from a set holding more items than its capacity, which stops the
/// program where it is built (L1018).
pub(crate) const MORE_PAYLOADS: &str = r#"constant FIVE__COUNT_I := 5__count_i;
constant NONE__LINE := line {
    number__count_i := 0,
    result__counted := NOTHING__COUNTED,
};

function counted__counted(n__count_i range 0 .. 10__count_i) {
    variable m__character_to_count_i_map[8__count_i] range 0 .. 100__count_i := {};
    variable q__count_i_queue[3__count_i] range 0 .. 9__count_i := {};
    start context_pick if n__count_i == 0 {
        return NOTHING__COUNTED;
    } end context_pick;
    start context_q if n__count_i == 1__count_i {
        q__count_i_queue := q__count_i_queue.add(FIVE__COUNT_I);
        q__count_i_queue := q__count_i_queue.add(1__count_i);
        return QUEUE__COUNTED(q__count_i_queue);
    } end context_q;
    m__character_to_count_i_map := m__character_to_count_i_map.add("a", n__count_i);
    m__character_to_count_i_map := m__character_to_count_i_map.add("b", 1__count_i);
    return WORDS__COUNTED(m__character_to_count_i_map, n__count_i);
} end counted__counted;

procedure show(line__line) {
    variable has__flag := false;
    start context_show on line__line.result__counted {
        WORDS__COUNTED {
            has__flag := line__line.result__counted.counts__character_to_count_i_map.contains("a");
            write_output("{line__line.number__count_i}: {line__line.result__counted.counts__character_to_count_i_map.used()} {line__line.result__counted.total__count_i}\n");
            start context_has if has__flag {
                write_output("has a");
                leave context_has;
            } end context_has;
            leave context_show;
        }
        QUEUE__COUNTED {
            start loop_each for x__count_i in line__line.result__counted.todo__count_i_queue {
                write_output("{x__count_i} ");
                restart loop_each;
            } end loop_each;
            write_output("\n");
            leave context_show;
        }
        NOTHING__COUNTED {
            write_output("nothing\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show;

procedure show_pair(p__pair) {
    start context_s on p__pair {
        TWO__PAIR {
            write_output("{p__pair.pair__ip_range_set.used()}\n");
            leave context_s;
        }
        NO_PAIR__PAIR {
            leave context_s;
        }
    } end context_s;
    return;
} end show_pair;

procedure main(void) {
    constant THREE__COUNT_I := 3__count_i;
    variable lines__line[3__count_i] := { all := NONE__LINE };
    variable big__ip_range_set[8__count_i] := {};
    lines__line[first] := line {
        number__count_i := 1__count_i,
        result__counted := counted__counted(THREE__COUNT_I),
    };
    lines__line[first + 1__count_i] := line {
        number__count_i := THREE__COUNT_I,
        result__counted := counted__counted(1__count_i),
    };
    start loop_all for l__line in lines__line {
        show(l__line);
        restart loop_all;
    } end loop_all;
    big__ip_range_set := big__ip_range_set.add(ip_range {
        low__count_i := 1__count_i,
        high__count_i := 1__count_i,
    });
    big__ip_range_set := big__ip_range_set.add(ip_range {
        low__count_i := 0,
        high__count_i := 1__count_i,
    });
    show_pair(TWO__PAIR(big__ip_range_set));
    big__ip_range_set := big__ip_range_set.add(ip_range {
        low__count_i := 0,
        high__count_i := 0,
    });
    show_pair(TWO__PAIR(big__ip_range_set));
    return;
} end main;
"#;

pub(crate) const MORE_PAYLOADS_OUTPUT: &str = "1: 2 3
has a5 1 
nothing
2
";

#[test]
fn a_collection_payload_runs_the_same_on_both_engines() {
    assert_eq!(
        run_in(
            &collection_payload_types(),
            SET_PAYLOAD,
            "main",
            std::path::PathBuf::from(".")
        ),
        Ok(SET_PAYLOAD_OUTPUT.to_string())
    );
    let (out, r) = crate::tests::run_shown(
        &collection_payload_types(),
        MORE_PAYLOADS,
        "main",
        std::path::PathBuf::from("."),
    );
    assert_eq!(out, MORE_PAYLOADS_OUTPUT);
    let e = r.expect_err("a payload past its capacity");
    assert_eq!((e[0].code, e[0].span.line), ("L1018", 93));
}

/// A collection payload has exactly one capacity, a positive whole
/// number; a nullable collection's L0409 points to such an outcome.
#[test]
fn a_collection_payload_has_its_capacity() {
    let recipe = |text: &str| {
        let r = vec![Recipe {
            file: "bad.recipe".into(),
            source: text.into(),
        }];
        crate::front_end_with(
            "procedure main(void) {
    return;
} end main;
",
            &r,
        )
        .1
        .iter()
        .map(|d| d.code)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        recipe(
            "outcome read {
    A__READ gives x__count_i_set[8__count_i] range 0 .. 9__count_i,
    B__READ,
}
"
        ),
        Vec::<&str>::new()
    );
    assert!(recipe(
        "outcome read {
    A__READ gives x__count_i_set range 0 .. 9__count_i,
}
"
    )
    .contains(&"L0829"));
    assert!(recipe(
        "outcome read {
    A__READ gives x__count_i_set[8__count_i][2__count_i] range 0 .. 9__count_i,
}
"
    )
    .contains(&"L0829"));
    assert!(recipe(
        "outcome read {
    A__READ gives x__count_i_set[0] range 0 .. 9__count_i,
}
"
    )
    .contains(&"L0615"));
    let d = crate::front_end(
        "function ranges_of__count_i_set_n(n__count_i range 0 .. 9__count_i) {
    return null;
} end ranges_of__count_i_set_n;
",
    )
    .1;
    let l = d.iter().find(|d| d.code == "L0409").expect("L0409");
    assert!(
        l.message.contains("never null, and its items never are"),
        "{}",
        l.message
    );
    let help = l.help.as_deref().unwrap_or("");
    assert!(
        help.contains("write `ranges_of__count_i_set`")
            && help.contains("outcome")
            && help.contains("LN-1105"),
        "{help}"
    );
}
