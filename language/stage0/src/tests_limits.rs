//! The limits every engine shares (`limits.rs`): nesting (L0120, LN-351),
//! array dimensions (L0870, LN-352) and elements (L0871, LN-353), and a
//! single value as an array's starting value (L0834, LN-354), all found
//! when checking, not while running.

use crate::diag::Diagnostic;

fn diags(src: &str) -> Vec<Diagnostic> {
    crate::front_end(src).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

/// Run `f` on a thread with a stack large enough for the programs below
/// in a debug build (`lane`'s own, main.rs, is larger), so a deep program
/// tests the nesting limit, not the test thread's stack.
fn on_compiler_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

fn program_with(value: &str) -> String {
    format!(
        "procedure main(void) {{\n    variable x__count_i range ? := 1__count_i;\n    variable y__count_i range ? := {value};\n    write_output(\"{{y__count_i}}\\n\");\n    return;\n}} end main;\n"
    )
}

#[test]
fn deep_nesting_is_one_diagnostic_not_a_crash() {
    on_compiler_stack(|| {
        let parens = format!("{}x__count_i{}", "(".repeat(1000), ")".repeat(1000));
        let d = diags(&program_with(&parens));
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0120");
        assert_eq!(d[0].span.line, 3);
        assert!(
            d[0].message.contains("more than 256 levels"),
            "{}",
            d[0].message
        );
        // A chain of one operator is one level (LN-474), however long,
        // but its operators are bounded on their own (L0121).
        let sum = vec!["x__count_i"; 1000].join(" + ");
        assert!(codes(&program_with(&sum)).is_empty());
        let deep = format!("{}{sum}{}", "(".repeat(250), ")".repeat(250));
        assert!(codes(&program_with(&deep)).is_empty());
        let long = vec!["x__count_i"; 10_001].join(" + ");
        let d = diags(&program_with(&long));
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0121");
        assert_eq!(
            d[0].message,
            "this expression is more than 10000 operators deep"
        );
        // Chains inside chains count together: 20 chains of 600.
        let mut nested = String::from("x__count_i");
        for _ in 0..20 {
            nested = format!("({nested}{})", " + x__count_i".repeat(599));
        }
        assert_eq!(codes(&program_with(&nested)), vec!["L0121"]);
        // Blocks nest too.
        let mut body = String::new();
        for k in 0..300 {
            body.push_str(&format!("start context_n{k} {{\n"));
        }
        body.push_str("return;\n");
        for k in (0..300).rev() {
            body.push_str(&format!("}} end context_n{k};\n"));
        }
        let blocks = format!("procedure main(void) {{\n{body}}} end main;\n");
        assert_eq!(codes(&blocks), vec!["L0120"]);
        // So do postfix steps and calls.
        let calls = format!(
            "{}x__count_i{}",
            "absolute_value(".repeat(300),
            ")".repeat(300)
        );
        assert_eq!(codes(&program_with(&calls)), vec!["L0120"]);
    });
}

/// A chain of one operator costs the compiler no stack (LN-758): every pass
/// reads it in a loop. 9,000 operators, each of the chaining operators, are
/// checked and run on a 4 MiB stack; a pass that recursed once per operator
/// needed 2.5 KiB a level in a release build and 13.6 KiB in a debug build,
/// far more, and would overflow it (which ends the test run).
#[test]
fn a_chain_costs_the_passes_no_stack() {
    const TERMS: usize = 9_000;
    let ran = std::thread::Builder::new()
        .stack_size(4 * 1024 * 1024)
        .spawn(|| {
            let chain = |term: &str, op: &str| vec![term; TERMS].join(&format!(" {op} "));
            let numbers = |op: &str| {
                format!(
                    "procedure main(void) {{\n    variable x__count_i range ? := 1__count_i;\n    variable y__count_i range ? := {};\n    write_output(\"{{y__count_i}}\");\n    return;\n}} end main;\n",
                    chain("x__count_i", op)
                )
            };
            let flags = |op: &str| {
                format!(
                    "procedure main(void) {{\n    variable f__flag := true;\n    variable g__flag := {};\n    start context_a if {} {{\n        write_output(\"yes\");\n        leave context_a;\n    }} end context_a;\n    return;\n}} end main;\n",
                    chain("f__flag", op),
                    chain("f__flag", op)
                )
            };
            let mut ran = Vec::new();
            for (src, want) in [
                (numbers("+"), "9000"),
                (numbers("*"), "1"),
                (flags("and"), "yes"),
                (flags("or"), "yes"),
            ] {
                let mut out = Vec::new();
                let result = crate::run_source(&src, "main", ".".into(), &mut out);
                assert!(result.is_ok(), "{result:?}");
                ran.push((String::from_utf8(out).unwrap(), want));
            }
            ran
        })
        .unwrap()
        .join()
        .unwrap();
    for (got, want) in ran {
        assert_eq!(got, want);
    }
}

#[test]
fn nesting_within_the_limit_runs_on_both_engines() {
    let out = on_compiler_stack(|| {
        let parens = format!("{}x__count_i{}", "(".repeat(250), ")".repeat(250));
        // A 1,000-term chain is flat (LN-474), here inside 250 levels.
        let sum = format!(
            "{}{}{}",
            "(".repeat(250),
            vec!["x__count_i"; 1000].join(" + "),
            ")".repeat(250)
        );
        let src = program_with(&parens).replace(
            "    write_output(\"{y__count_i}\\n\");\n",
            &format!("    write_output(\"{{y__count_i}}\\n\");\n    start context_sum {{\n        constant SUM__COUNT_I := {sum};\n        write_output(\"{{SUM__COUNT_I}}\\n\");\n        leave context_sum;\n    }} end context_sum;\n"),
        );
        crate::tests::run_in(&[], &src, "main", std::path::PathBuf::from("."))
    });
    assert_eq!(out.unwrap(), "1\n1000\n");
}

#[test]
fn arrays_have_at_most_8_dimensions() {
    // Every dimension named (R56): `[a: 2, b: 2, ...]`.
    let named = |n: usize| {
        let parts: Vec<String> = "abcdefghi"
            .chars()
            .take(n)
            .map(|c| format!("{c}: 2__count_i"))
            .collect();
        format!("[{}]", parts.join(", "))
    };
    let dims = |n: usize| {
        format!(
            "procedure main(void) {{\n    variable g__count_i{} range ? := {{ all := 0 }};\n    write_output(\"{{g__count_i.a.capacity()}}\");\n    return;\n}} end main;\n",
            named(n)
        )
    };
    assert!(codes(&dims(8)).is_empty(), "{:?}", codes(&dims(8)));
    let d = diags(&dims(9));
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0870");
    assert_eq!(
        d[0].message,
        "`g__count_i` has 9 dimensions; an array has at most 8"
    );
    let recipe = crate::Recipe {
        file: "deep.recipe".into(),
        source: format!(
            "record deep {{\n    cells__count_i{} range 0 .. 9__count_i;\n}}\n",
            named(9)
        ),
    };
    let d = crate::front_end_with("", &[recipe]).1;
    let found: Vec<&str> = d.iter().map(|d| d.code).collect();
    assert_eq!(found, vec!["L0870"]);
}

#[test]
fn arrays_have_at_most_2_to_the_27_elements() {
    let src = "constant N__COUNT_I := 4_294_967_296__count_i;\nprocedure main(void) {\n    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I, z: N__COUNT_I] range ? := { all := 0 };\n    write_output(\"{g__count_i.x.capacity()}\");\n    return;\n} end main;\n";
    let d = diags(src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0871");
    assert!(
        d[0].message
            .contains("more than 2^64 elements (4294967296 x 4294967296 x 4294967296)"),
        "{}",
        d[0].message
    );
    let big = "constant N__COUNT_I := 65_536__count_i;\nprocedure main(void) {\n    variable g__count_i[x: N__COUNT_I, y: N__COUNT_I] range ? := { all := 0 };\n    write_output(\"{g__count_i.x.capacity()}\");\n    return;\n} end main;\n";
    let d = diags(big);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(
        d[0].message,
        "`g__count_i` has 4294967296 elements (65536 x 65536); an array holds at most 134217728 (8 bytes each in the target's 1024 MiB)"
    );
    // The largest allowed is accepted.
    let fits = big.replace("65_536__count_i;", "11_585__count_i;");
    assert!(codes(&fits).is_empty(), "{:?}", codes(&fits));
    let queue = "constant N__COUNT_I := 134_217_729__count_i;\nprocedure main(void) {\n    variable q__count_i_queue[N__COUNT_I] range 0 .. 9__count_i := {};\n    write_output(\"{q__count_i_queue.used()}\");\n    return;\n} end main;\n";
    assert_eq!(codes(queue), vec!["L0871"]);
}

#[test]
fn a_single_value_is_not_an_array() {
    let src = "constant ZERO__COUNT_I := 0;\nvariable g__count_i[x: 2__count_i, y: 2__count_i, z: 2__count_i] range 0 .. 9__count_i := ZERO__COUNT_I;\nprocedure main(void) {\n    write_output(\"{g__count_i[x: first, y: first, z: first]}\");\n    return;\n} end main;\n";
    let d = diags(src);
    assert_eq!(d.len(), 1, "{d:#?}");
    assert_eq!(d[0].code, "L0834");
    assert_eq!(d[0].span.line, 2);
    assert!(
        d[0].message.contains(
            "`ZERO__COUNT_I` is a single value, but `g__count_i` is an array of 3 dimension(s)"
        ),
        "{}",
        d[0].message
    );
    // Filled, it is fine; and a character is a text of one (R21).
    let filled = src.replace(":= ZERO__COUNT_I;", ":= { all := ZERO__COUNT_I };");
    assert!(codes(&filled).is_empty(), "{:?}", codes(&filled));
    let text = "constant DASH__CHARACTER := \"-\";\nprocedure main(void) {\n    variable t__text[4__count_i] := DASH__CHARACTER;\n    write_output(t__text);\n    return;\n} end main;\n";
    assert!(codes(text).is_empty(), "{:?}", codes(text));
}
