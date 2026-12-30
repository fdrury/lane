//! Every code example in every `lane explain` entry is checked
//! (LN-1450 to LN-1499: help that taught retired forms).
//!
//! An example is a span in backticks, or a block of lines indented by four
//! spaces. One that is a whole piece of Lane (a declaration, a statement,
//! or a recipe line, ending in `;` or `}`, with no `...` placeholder) is
//! checked in a small program: a declaration or a statement in the body of
//! a procedure, a function, procedure or `use` line at file level, a
//! recipe line in a recipe. The units its names carry are declared for it
//! ([`WORLD`], or as base units), but not the values it names, so a name
//! the example doesn't declare (L0605) and a context it doesn't enclose
//! (L0501) are not held against it.
//!
//! The convention: an example compiles, unless the words after it say it
//! is wrong: `is this error` (the entry's own code), `is L0nnn` or
//! `gives L0nnn` (that code), or `is an error` (any code). `` `a` or `b` is
//! this error `` says it of both. A shape that isn't whole Lane is written
//! with `...` (`start context_x if a { ... } end context_x;`) and isn't
//! checked; an example in another language, or one that only works in a
//! place a small program can't give it, is listed in [`NOT_CHECKED`] with
//! why.

use crate::diag::{Diagnostic, EXPLANATIONS};

/// Examples that aren't checked: (code, example, why).
const NOT_CHECKED: &[(&str, &str, &str)] = &[
    ("L0260", "use a::b as c;", "Rust"),
    ("L0260", "function C renames A.B;", "Ada"),
    (
        "L0848",
        "function digit_value__count_i(symbol__character);",
        "a `.liner`'s signature",
    ),
    (
        "L0865",
        "raise(OVERSPEED_SWITCH__TASK_PART);",
        "a test program's scenario",
    ),
    (
        "L0865",
        "overrun(IDLE_CONTROL__TASK_PART);",
        "a test program's scenario",
    ),
    (
        "L0860",
        "write_output(\"{x__metres_f:two_places}\\n\");",
        "names a bakery's format",
    ),
    (
        "help",
        "write_output(\"Total: {total__cents_i:money}\\n\");",
        "names a bakery's format",
    ),
    (
        "L0606",
        "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;",
        "needs a routine's array parameter (LN-058)",
    ),
    (
        "L0868",
        "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;",
        "needs a routine's array parameter (LN-058)",
    ),
    (
        "L0877",
        "variable copy__count_i[8__count_i] range 0 .. 9__count_i := xs__count_i;",
        "needs a routine's array parameter (LN-1652)",
    ),
    (
        "L0877",
        "variable copy__count_i[same as xs__count_i] range 0 .. 9__count_i := xs__count_i;",
        "needs a routine's array parameter (LN-058)",
    ),
    (
        "help",
        "variable copy__flag[same as grid__flag] := grid__flag;",
        "needs a routine's array parameter (LN-058)",
    ),
];

/// What an example takes as given, declared before it: (code, example,
/// its recipe in place of [`WORLD`], file-level items, the body's
/// declarations).
const GIVEN: &[(&str, &str, &str, &str, &str)] = &[
    (
        "L0927",
        "c__count_i[first .. first + N__COUNT_I - 1__count_i] := a__count_i[first .. first + N__COUNT_I - 1__count_i] + 1__count_i;",
        "",
        "constant N__COUNT_I := 4__count_i;\n",
        "variable a__count_i[N__COUNT_I] range 0 .. 9__count_i := { all := 0 };\nvariable c__count_i[N__COUNT_I] range 0 .. 10__count_i := { all := 0 };",
    ),
    (
        "L0261",
        "v__volts_q := to_fixed(model__volts_f).round_nearest_even();",
        "",
        "",
        "variable v__volts_q range -100.0__volts_q .. 100.0__volts_q delta 0.01 := 0;\nvariable model__volts_f := 12.345__volts_f;",
    ),
    (
        "L0715",
        "v__volts_q := to_fixed(model__volts_f).round_nearest_even();",
        "",
        "",
        "variable v__volts_q range -100.0__volts_q .. 100.0__volts_q delta 0.01 := 0;\nvariable model__volts_f := 12.345__volts_f;",
    ),
    (
        "L0262",
        "x__kilovolts_f := to_float(v__volts_q);",
        "",
        "",
        "variable v__volts_q range -100.0__volts_q .. 100.0__volts_q delta 0.01 := 0;\nvariable x__kilovolts_f := 0.0f;",
    ),
    (
        "L0715",
        "variable n__volts_i range ? := x__kilovolts_q.round_toward_zero();",
        "",
        "",
        "constant START__KILOVOLTS_Q delta 0.001 := 1.5__kilovolts_q;\nvariable x__kilovolts_q range 0.0 .. 10.0__kilovolts_q delta 0.001 := START__KILOVOLTS_Q;",
    ),
    (
        "help",
        "p__watts_q := (2.5__volts_q * i__amperes_q).round_nearest_even();",
        "unit volts;\nunit amperes;\nunit watts is volts * amperes;\n",
        "",
        "variable i__amperes_q range 0.0 .. 10.0__amperes_q delta 0.01 := 1.25__amperes_q;\nvariable p__watts_q range 0.0 .. 100.0__watts_q delta 0.01 := 0;",
    ),
    (
        "L0717",
        "constant HALF__COUNT_I := GRID__COUNT_I / 2__count_i;",
        "",
        "",
        "constant GRID__COUNT_I := 10__count_i;",
    ),
    (
        "L0820",
        "variable todo__point_queue[256__count_i] := {};",
        "record point {\n    x__count_i range 0 .. 9__count_i;\n}\n",
        "",
        "",
    ),
    (
        "L0828",
        "variable registers__count_i[register] range ? := { all := 0 };",
        "choice register {\n    A__REGISTER,\n    B__REGISTER,\n}\n",
        "",
        "",
    ),
    (
        "L0852",
        "constant HASH__TEXT := md5_hex__text(input__text);",
        "",
        "function md5_hex__text(input__text[]) {\n    return \"0123456789abcdef0123456789abcdef\";\n} end md5_hex__text;\n",
        "variable input__text[8__count_i] := \"abc\";",
    ),
    (
        "L0898",
        "v__volts_f := reading__millivolts_f.round_nearest_even();",
        "unit volts float 32;\nunit millivolts equals 1/1_000 * volts;\n",
        "",
        "variable v__volts_f := 0.0f;\nvariable reading__millivolts_f := 0.0f;",
    ),
    (
        "L0899",
        "p__watts_f := v__volts_f * i__amps_f;",
        "unit volts float 32;\nunit amps float 32;\nunit watts is volts * amps;\n",
        "",
        "variable p__watts_f := 0.0f;\nvariable v__volts_f := 0.0f;\nvariable i__amps_f := 0.0f;",
    ),
    (
        "help",
        "todo__point_queue := todo__point_queue.add(next__point);\nnext__point_n := todo__point_queue.first();\ntodo__point_queue := todo__point_queue.without_first();",
        "record point {\n    x__count_i range 0 .. 9__count_i;\n}\n",
        "",
        "variable todo__point_queue[8__count_i] := {};\nvariable next__point := point {\n    x__count_i := 0,\n};\nvariable next__point_n;",
    ),
    (
        "help",
        "outcome parsed_line {\n    WIRE__PARSED_LINE gives instruction__instruction,\n    MALFORMED__PARSED_LINE,\n}",
        "record instruction {\n    x__count_i range 0 .. 9__count_i;\n}\n",
        "",
        "",
    ),
    (
        "help",
        "outcome parsed_ranges {\n    RANGES__PARSED_RANGES gives ranges__ip_range_set[1_000__count_i],\n    MALFORMED__PARSED_RANGES,\n}",
        "record ip_range {\n    low__count_i range 0 .. 9__count_i;\n}\n",
        "",
        "",
    ),
    (
        "help",
        "c__count_i := a__count_i + (b__count_i * TWO__COUNT_I);\nhot__flag := temperature__count_i > LIMIT__COUNT_I;\ngrid__count_i := grid__count_i + other__count_i[row is x][col is y];",
        "",
        "constant TWO__COUNT_I := 2__count_i;\nconstant LIMIT__COUNT_I := 50__count_i;\n",
        "variable a__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };\nvariable b__count_i[4__count_i] range 0 .. 9__count_i := { all := 0 };\nvariable c__count_i[4__count_i] range 0 .. 99__count_i := { all := 0 };\nvariable temperature__count_i[4__count_i] range 0 .. 99__count_i := { all := 0 };\nvariable hot__flag[4__count_i] := { all := false };\nvariable grid__count_i[x: 2__count_i][y: 3__count_i] range 0 .. 99__count_i := { all := 0 };\nvariable other__count_i[row: 2__count_i][col: 3__count_i] range 0 .. 9__count_i := { all := 0 };",
    ),
    (
        "help",
        "constant RIGHT_OF__HEADING[heading] := {\n    NORTH__HEADING := EAST__HEADING,\n    EAST__HEADING := SOUTH__HEADING,\n    SOUTH__HEADING := WEST__HEADING,\n    WEST__HEADING := NORTH__HEADING,\n};\nvariable registers__count_i[register] range ? := { all := 0 };",
        "choice heading {\n    NORTH__HEADING,\n    EAST__HEADING,\n    SOUTH__HEADING,\n    WEST__HEADING,\n}\nchoice register {\n    A__REGISTER,\n    B__REGISTER,\n}\n",
        "",
        "",
    ),
    (
        "L0861",
        "line__text := \"{line__text}{word__text} \";",
        "",
        "",
        "variable line__text[80__count_i] := \"\";\nvariable word__text[8__count_i] := \"word\";",
    ),
];

/// The units the examples use, with the conversions between them.
const WORLD: &str = "unit metres;
unit kilometres equals 1_000 * metres;
unit centimetres equals 1/100 * metres;
unit feet equals 381/1_250 * metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit square_metres is metres * metres;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit volts;
unit kilovolts equals 1_000 * volts;
unit amps;
unit litres;
";

/// Where an example goes in its small program.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Recipe,
    File,
    Body,
}

/// What the prose says of an example.
#[derive(Clone, Debug, PartialEq)]
enum Expect {
    Compiles,
    /// Fails with this code, or with any (`None`).
    Fails(Option<String>),
}

#[derive(Debug)]
struct Example {
    text: String,
    expect: Expect,
}

/// The examples of one explanation: its backticked spans and indented
/// blocks, with what the prose after each says of it.
fn examples(code: &'static str, text: &str) -> Vec<Example> {
    let mut found = Vec::new();
    let mut prose = String::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if let Some(first) = line.strip_prefix("    ") {
            let mut block = vec![first.to_string()];
            loop {
                match lines.peek() {
                    Some(l) if l.starts_with("    ") => block.push(l[4..].to_string()),
                    // A blank line inside a block, if the block goes on.
                    Some(l) if l.is_empty() => {
                        let mut ahead = lines.clone();
                        ahead.next();
                        if !ahead.peek().is_some_and(|n| n.starts_with("    ")) {
                            break;
                        }
                        block.push(String::new());
                    }
                    _ => break,
                }
                lines.next();
            }
            found.push(Example {
                text: block.join("\n"),
                expect: Expect::Compiles,
            });
            prose.push_str("\n`` ");
            continue;
        }
        prose.push_str(line);
        prose.push('\n');
    }
    // Inline spans: alternate pieces of `prose` split at backticks.
    let pieces: Vec<&str> = prose.split('`').collect();
    let mut spans: Vec<(String, &str)> = Vec::new();
    for k in (1..pieces.len()).step_by(2) {
        let after = pieces.get(k + 1).copied().unwrap_or("");
        spans.push((pieces[k].to_string(), after));
    }
    let mut inline: Vec<Example> = Vec::new();
    let mut inherited: Option<Expect> = None;
    for (span, after) in spans.iter().rev() {
        let said = said_of(code, after);
        let joins = matches!(after.trim(), "or" | "," | "and" | "or the");
        let expect = match (said, joins) {
            (Some(e), _) => e,
            (None, true) => inherited.clone().unwrap_or(Expect::Compiles),
            (None, false) => Expect::Compiles,
        };
        inherited = Some(expect.clone());
        if !span.is_empty() {
            inline.push(Example {
                text: span.clone(),
                expect,
            });
        }
    }
    inline.reverse();
    found.extend(inline);
    found
}

/// What the words after an example say of it, if they say it is wrong.
fn said_of(code: &str, after: &str) -> Option<Expect> {
    let words = after.trim_start_matches([')', ',', ':', ' ']).trim_start();
    for lead in ["is ", "are ", "gives ", "gets "] {
        let Some(rest) = words.strip_prefix(lead) else {
            continue;
        };
        if rest.starts_with("this error") {
            return Some(Expect::Fails(Some(code.to_string())));
        }
        if rest.starts_with("an error") || rest.starts_with("errors") {
            return Some(Expect::Fails(None));
        }
        if rest.starts_with('L') && rest[1..].chars().take(4).all(|c| c.is_ascii_digit()) {
            return Some(Expect::Fails(Some(rest[..5].to_string())));
        }
    }
    None
}

/// Where a whole piece of Lane goes, or `None` for a shape or a fragment.
fn place(text: &str) -> Option<Place> {
    let t = text.trim();
    let ends = t.ends_with(';')
        || t.ends_with('}')
        || t.rsplit_once("end ")
            .is_some_and(|(_, n)| n.starts_with("context_") || n.starts_with("loop_"));
    if !ends || t.contains("...") || t.starts_with("--") || t.starts_with('{') {
        return None;
    }
    // A placeholder such as `<value>`.
    if let Some(open) = t.find('<') {
        if t[open + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic())
            && t[open..].contains('>')
        {
            return None;
        }
    }
    // A sketch of a block, or of a list, on one line.
    let one_line = !t.contains('\n');
    if one_line
        && (t.matches(';').count() > 1
            || t.starts_with("start ")
            || (t.ends_with('}') && t.contains(',')))
    {
        return None;
    }
    let first = t.split_whitespace().next().unwrap_or("");
    // A sketch with bare names (`m[key] := v;`) shows a shape only, as on
    // the reference card: a value's name carries its unit.
    let declares = matches!(
        first,
        "unit" | "type" | "record" | "choice" | "ordered" | "encoding" | "outcome" | "use"
    );
    if !declares && !t.contains("__") {
        return None;
    }
    match first {
        "unit" | "type" | "record" | "choice" | "ordered" | "encoding" | "outcome" => {
            Some(Place::Recipe)
        }
        "function" | "procedure" | "use" => Some(Place::File),
        _ if t.ends_with(';')
            && (t.contains(":=")
                || t.contains('(')
                || first == "leave"
                || first == "restart"
                || first == "return") =>
        {
            Some(Place::Body)
        }
        "constant" | "variable" => Some(Place::Body),
        _ => None,
    }
}

const BUILT_IN_UNITS: &[&str] = &[
    "count",
    "index",
    "flag",
    "character",
    "text",
    "byte",
    "bits8",
    "bits16",
    "bits32",
    "bits64",
];

/// The units an example's names carry that [`WORLD`] doesn't declare.
fn units_of(text: &str, recipe: &str) -> Vec<String> {
    let mut units = Vec::new();
    let declared = |u: &str| {
        BUILT_IN_UNITS.contains(&u)
            || recipe.lines().any(|l| {
                l.split_whitespace()
                    .nth(1)
                    .map(|w| w.trim_end_matches([';', ' ', '{']))
                    == Some(u)
            })
    };
    let bytes = text.as_bytes();
    let mut i = 0;
    while let Some(at) = text[i..].find("__") {
        let start = i + at + 2;
        let mut end = start;
        while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
            end += 1;
        }
        let mut unit = text[start..end].to_ascii_lowercase();
        for suffix in ["_n", "_queue", "_set", "_stack", "_i", "_q", "_f", "_r"] {
            if let Some(u) = unit.strip_suffix(suffix) {
                unit = u.to_string();
            }
        }
        if let Some((u, _)) = unit.split_once("_to_") {
            unit = u.to_string();
        }
        for suffix in ["_i", "_q", "_f", "_n"] {
            if let Some(u) = unit.strip_suffix(suffix) {
                unit = u.to_string();
            }
        }
        if !unit.is_empty() && !declared(&unit) && !units.contains(&unit) {
            units.push(unit);
        }
        i = end.max(start);
    }
    units
}

/// The small program an example is checked in: (program, recipe).
fn program(code: &str, place: Place, text: &str) -> (String, String) {
    let (given_recipe, given_items, given_locals) = GIVEN
        .iter()
        .find(|(c, t, ..)| *c == code && *t == text)
        .map_or(("", "", ""), |(_, _, r, i, l)| (*r, *i, *l));
    // A given recipe stands in place of the world's.
    let world = if given_recipe.is_empty() {
        WORLD
    } else {
        given_recipe
    };
    let body = |t: &str| {
        let mut s = format!("{given_items}procedure main(void) {{\n");
        for l in given_locals.lines().chain(t.lines()) {
            s.push_str("    ");
            s.push_str(l);
            s.push('\n');
        }
        s.push_str("    return;\n} end main;\n");
        s
    };
    match place {
        Place::Recipe => {
            // The units the line names, other than its own, are base units.
            let mut recipe = String::new();
            let own = text
                .split_whitespace()
                .nth(1)
                .unwrap_or("")
                .trim_end_matches(';');
            if text.trim_start().starts_with("unit ") {
                for w in text
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .filter(|w| w.starts_with(|c: char| c.is_ascii_lowercase()))
                {
                    let keyword = ["unit", "is", "equals", "reading", "of", "offset", "float"];
                    if w != own && !keyword.contains(&w) && !recipe.contains(&format!("unit {w};"))
                    {
                        recipe.push_str(&format!("unit {w};\n"));
                    }
                }
            } else {
                recipe.push_str(world);
                for u in units_of(text, &format!("{world}{text}")) {
                    recipe.push_str(&format!("unit {u};\n"));
                }
            }
            recipe.push_str(text);
            recipe.push('\n');
            (body(""), recipe)
        }
        Place::File | Place::Body => {
            let mut recipe = world.to_string();
            for u in units_of(&format!("{given_items}{given_locals}{text}"), &recipe) {
                recipe.push_str(&format!("unit {u};\n"));
            }
            let src = if place == Place::File {
                format!("{given_items}{text}\n")
            } else {
                body(text)
            };
            (src, recipe)
        }
    }
}

/// The codes an example gets that it is answerable for: not a name or a
/// context it doesn't declare, nor what follows from one.
fn codes(code: &str, place: Place, text: &str) -> Vec<&'static str> {
    let (src, recipe) = program(code, place, text);
    let recipes = [crate::Recipe {
        file: "world.recipe".into(),
        source: recipe,
    }];
    let (_, diags) = crate::front_end_with(&src, &recipes);
    let context = |d: &Diagnostic| {
        matches!(d.code, "L0605" | "L0501")
            // A `use` line's module isn't there.
            || (place == Place::File && text.starts_with("use ") && d.code.starts_with("L08"))
            // A `return` of a value, from the procedure it sits in.
            || (text.contains("return ") && matches!(d.code, "L0507" | "L0508"))
    };
    diags
        .iter()
        .filter(|d| !context(d))
        .map(|d| d.code)
        .collect()
}

/// The examples that don't check as their prose says, of `texts`
/// (code, text), and how many were checked.
fn wrong_examples(texts: &[(&'static str, String)]) -> (Vec<String>, usize) {
    let mut wrong = Vec::new();
    let mut checked = 0;
    for (code, text) in texts {
        for ex in examples(code, text) {
            let Some(place) = place(&ex.text) else {
                continue;
            };
            if NOT_CHECKED
                .iter()
                .any(|(c, t, _)| c == code && *t == ex.text)
            {
                continue;
            }
            checked += 1;
            let got = codes(code, place, &ex.text);
            let ok = match &ex.expect {
                Expect::Compiles => got.is_empty(),
                Expect::Fails(None) => !got.is_empty(),
                Expect::Fails(Some(c)) => got.contains(&c.as_str()),
            };
            if !ok {
                wrong.push(format!(
                    "{code}: `{}` should {}, got {got:?}",
                    ex.text,
                    match &ex.expect {
                        Expect::Compiles => "compile".to_string(),
                        Expect::Fails(Some(c)) => format!("give {c}"),
                        Expect::Fails(None) => "give an error".to_string(),
                    }
                ));
            }
        }
    }
    (wrong, checked)
}

#[test]
fn every_example_in_every_explanation_checks_as_its_prose_says() {
    let texts: Vec<(&'static str, String)> = EXPLANATIONS
        .iter()
        .map(|(code, _, text)| (*code, text.to_string()))
        .collect();
    let (wrong, checked) = wrong_examples(&texts);
    assert!(checked > 100, "only {checked} examples were found");
    assert!(
        wrong.is_empty(),
        "{} of {checked} examples don't check as their explanation says:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// `lane help` in the form of an explanation: its prose (indented two
/// spaces) as prose, and a block indented six spaces after a line that
/// ends in `:` as a block of four.
fn help_text() -> String {
    let mut out = String::new();
    let (mut in_block, mut after_colon) = (false, false);
    for line in crate::help::HELP.lines() {
        let indent = line.len() - line.trim_start().len();
        if indent >= 6 && (in_block || after_colon) && !line.trim().is_empty() {
            out.push_str("    ");
            out.push_str(&line[6..]);
            in_block = true;
        } else {
            in_block = false;
            out.push_str(line.trim_start());
        }
        out.push('\n');
        after_colon = line.trim_end().ends_with(':');
    }
    out
}

/// The same convention holds for `lane help` (LN-1474 and the rest of the
/// help audit): every whole example in it checks.
#[test]
fn every_example_in_lane_help_checks_as_its_prose_says() {
    let (wrong, checked) = wrong_examples(&[("help", help_text())]);
    assert!(
        checked >= 15,
        "only {checked} examples were found in `lane help`"
    );
    assert!(
        wrong.is_empty(),
        "{} of {checked} examples in `lane help` don't check as its prose says:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// Every example [`NOT_CHECKED`] lists is still in its explanation.
#[test]
fn every_example_not_checked_is_still_there() {
    for (code, text, why) in NOT_CHECKED {
        assert!(!why.is_empty());
        let explanation = if *code == "help" {
            help_text()
        } else {
            EXPLANATIONS
                .iter()
                .find(|(c, _, _)| c == code)
                .unwrap_or_else(|| panic!("{code} has no explanation"))
                .2
                .to_string()
        };
        assert!(
            examples(code, &explanation).iter().any(|e| e.text == *text),
            "{code} no longer has `{text}`: take it off NOT_CHECKED"
        );
    }
}
