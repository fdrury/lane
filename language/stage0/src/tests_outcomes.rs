//! Tests of outcomes (R38): the checker's rules, and the same results on
//! the VM and natively (`tests::run_in`; on Linux too in
//! `native/differential.rs`).

use crate::tests::run_in;
use crate::Recipe;

pub(crate) const OUTCOME_TYPES: &str = "unit metres;
unit centimetres equals 1/100 * metres;
type Tag is text[3];
record Point {
    x__count_i range -1_000_000_000 .. 1_000_000_000;
    y__count_i range -1_000_000_000 .. 1_000_000_000;
}
outcome Parsed {
    NUMBER__PARSED gives value__count_i range -1_000_000_000 .. 1_000_000_000,
    WORD__PARSED gives word__tag,
    SPOT__PARSED gives spot__point,
    LENGTH__PARSED gives length__centimetres_i range -1_000_000_000 .. 1_000_000_000,
    MAYBE__PARSED gives best__count_i_n range -1_000_000_000 .. 1_000_000_000,
    NOTHING__PARSED,
}
record Line {
    number__count_i range -1_000_000_000 .. 1_000_000_000;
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
constant NUMBER_SCALE__COUNT_I := 10;
constant WORD_CODE__COUNT_I := 2;
constant SPOT_CODE__COUNT_I := 3;
constant LENGTH_CODE__COUNT_I := 4;
constant ABSENT_CODE__COUNT_I := 5;
constant BEST_CODE__COUNT_I := 6;
constant CORNER__POINT := Point {
    x__count_i := 3,
    y__count_i := 4,
};
constant TOP_SCORE__COUNT_I := 9;
constant LINE_NUMBER__COUNT_I := 7;

function parsed_of__parsed(code__count_i range -1_000_000_000 .. 1_000_000_000) {
    constant SIX__METRES_I := 6;
    return NUMBER__PARSED(code__count_i * NUMBER_SCALE__COUNT_I) if code__count_i == 1;
    return WORD__PARSED(\"ab\") if code__count_i == WORD_CODE__COUNT_I;
    return SPOT__PARSED(CORNER__POINT) if code__count_i == SPOT_CODE__COUNT_I;
    return LENGTH__PARSED(SIX__METRES_I) if code__count_i == LENGTH_CODE__COUNT_I;
    return MAYBE__PARSED(null) if code__count_i == ABSENT_CODE__COUNT_I;
    return MAYBE__PARSED(TOP_SCORE__COUNT_I) if code__count_i == BEST_CODE__COUNT_I;
    return NONE__PARSED;
}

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
            } end context_best
            leave context_show;
        }
        NOTHING__PARSED {
            write_output(\"nothing\\n\");
            leave context_show;
        }
    } end context_show
    return;
}

procedure main(void) {
    variable all__parsed[8] := { all := NOTHING__PARSED };
    variable line__line := Line {
        number__count_i := LINE_NUMBER__COUNT_I,
        result__parsed := parsed_of__parsed(1),
    };
    variable retries__parsed := parsed_of__parsed(1);
    start context_fill if context_fill.restarts() < all__parsed.capacity() {
        all__parsed[first + context_fill.restarts()] := parsed_of__parsed(context_fill.restarts());
        restart context_fill;
    } end context_fill
    start context_each for item__parsed in all__parsed {
        show(item__parsed);
        restart context_each;
    } end context_each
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
    } end context_line
    // `restart` evaluates the value again.
    start context_retry on retries__parsed {
        NUMBER__PARSED {
            retries__parsed := parsed_of__parsed(WORD_CODE__COUNT_I);
            restart context_retry;
        }
        WORD__PARSED {
            write_output(\"{retries__parsed.word__tag}\\n\");
            write_output(\"{context_retry.restarts()}\");
            write_output(\"\\n\");
            leave context_retry;
        }
        SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_retry;
        }
    } end context_retry
    return;
}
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
    format!("procedure main(void) {{\n    variable p__parsed := NUMBER__PARSED(1);\n{body}    return;\n}}\n")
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
        crate::front_end_with("procedure main(void) {\n    return;\n}\n", &r)
            .1
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>()
    };
    assert!(recipe("outcome Read {\n    GOOD__READING,\n}\n").contains(&"L0804"));
    assert!(recipe(
        "outcome Read {\n    A__READ gives x__count_i range -1_000_000_000 .. 1_000_000_000,\n    B__READ gives x__count_i range -1_000_000_000 .. 1_000_000_000,\n}\n"
    )
    .contains(&"L0829"));
    assert!(recipe(
        "outcome Read {\n    A__READ gives x__count_i_queue range -1_000_000_000 .. 1_000_000_000,\n}\n"
    )
    .contains(&"L0829"));
    assert!(recipe("outcome Read {\n    A__READ gives x__text,\n}\n").contains(&"L0829"));
    assert!(recipe("outcome Read {\n}\n").contains(&"L0803"));
    assert!(recipe("outcome Read {\n    A__READ gives n__read,\n}\n").contains(&"L0803"));
    assert!(recipe("outcome Read {\n    A__READ\n}\n").contains(&"L0602"));
    // An outcome in a `.lane` file belongs in a recipe.
    let c = crate::front_end_with("outcome Read {\n    A__READ,\n}\n", &[]).1;
    assert!(c.iter().any(|d| d.code == "L0802"));
}

#[test]
fn outcomes_are_built_with_their_payload() {
    assert_eq!(
        codes(&main_with("    p__parsed := NUMBER__PARSED;\n")),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := NOTHING__PARSED(1);\n")),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := NUMBER__PARSED(1, 1);\n")),
        ["L0830"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := NUMBER__PARSED(null);\n")),
        ["L0813"]
    );
    assert_eq!(
        codes(&main_with("    p__parsed := SPOT__PARSED(1);\n")),
        ["L0818"]
    );
    assert!(codes(&main_with(
        "    variable n__count_i range ? := NOTHING__PARSED;\n"
    ))
    .contains(&"L0818"));
    assert!(codes(&main_with("    NUMBER__PARSED(1);\n")).contains(&"L0832"));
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
    } end context_p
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
    } end context_p
";
    assert_eq!(codes(&main_with(killed)), ["L0831"]);
    // A payload is read-only, and only a member's own payload exists.
    let write = "    start context_p on p__parsed {
        NUMBER__PARSED {
            p__parsed.value__count_i := 1;
            write_output(p__parsed.missing__count_i);
            leave context_p;
        }
        WORD__PARSED, SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p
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
    } end context_p
";
    assert_eq!(codes(&main_with(missing)), ["L0811"]);
    // `on` needs a variable or field.
    let call = "    start context_p on NUMBER__PARSED(1) {
        NUMBER__PARSED, WORD__PARSED, SPOT__PARSED, LENGTH__PARSED, MAYBE__PARSED, NOTHING__PARSED {
            leave context_p;
        }
    } end context_p
";
    assert_eq!(codes(&main_with(call)), ["L0812"]);
    let compare = "    start context_p if p__parsed == NOTHING__PARSED {\n        leave context_p;\n    } end context_p\n";
    assert_eq!(codes(&main_with(compare)), ["L0832"]);
    let null = "    start context_p if p__parsed is null {\n        leave context_p;\n    } end context_p\n";
    assert_eq!(codes(&main_with(null)), ["L0832"]);
    assert_eq!(
        codes(&main_with("    write_output(p__parsed);\n")),
        ["L0832"]
    );
    // A record holding an outcome isn't compared either.
    let record = "    variable a__line := Line {
        number__count_i := 1,
        result__parsed := p__parsed,
    };
    start context_p if a__line == a__line {
        leave context_p;
    } end context_p
";
    assert_eq!(codes(&main_with(record)), ["L0832"]);
    // Nullable outcomes and collections of outcomes don't exist.
    assert_eq!(
        codes(&main_with("    variable q__parsed_n := null;\n")),
        ["L0832"]
    );
    assert_eq!(
        codes(&main_with("    variable q__parsed_queue[4] := {};\n")),
        ["L0821"]
    );
    assert_eq!(
        codes(&main_with("    variable q__line_set[4] := {};\n")),
        ["L0821"]
    );
}

#[test]
fn an_outcome_result_is_never_discarded() {
    let src = "function try__parsed(void) {
    return NOTHING__PARSED;
}
procedure main(void) {
    null := try__parsed();
    try__parsed();
    return;
}
";
    assert_eq!(codes(src), ["L0832", "L0612"]);
}

#[test]
fn outcome_codes_are_explained() {
    for code in ["L0829", "L0830", "L0831", "L0832"] {
        assert!(crate::diag::explain(code).is_some(), "{code}");
    }
}
