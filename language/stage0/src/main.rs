//! `lane`: Stage 0 bootstrap compiler for the Lane language.
//!
//! Usage:
//!   lane check <file.lane>... [--format human|json]
//!   lane explain <CODE>

mod ast;
mod check;
mod diag;
mod lexer;
mod names;
mod parser;
mod span;

use std::process::ExitCode;

use diag::{Diagnostic, Severity};

/// Run the full front end on one source text.
pub fn check_source(source: &str) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let tokens = lexer::lex(source, &mut diags);
    let mut p = parser::Parser::new(&tokens);
    let program = p.parse_program();
    diags.extend(p.diags);
    let mut c = check::Checker::new();
    c.check_program(&program);
    diags.extend(c.diags);
    diags.sort_by_key(|d| (d.span.line, d.span.col));
    diags
}

fn usage() -> ExitCode {
    eprintln!("usage:\n  lane check <file.lane>... [--format human|json]\n  lane explain <CODE>");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else { return usage() };
    match cmd.as_str() {
        "explain" => {
            let Some(code) = args.get(1) else { return usage() };
            match diag::explain(code) {
                Some(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("unknown error code `{code}`");
                    ExitCode::from(2)
                }
            }
        }
        "check" => {
            let mut json = false;
            let mut files = Vec::new();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--format" => {
                        match args.get(i + 1).map(String::as_str) {
                            Some("json") => json = true,
                            Some("human") => json = false,
                            _ => return usage(),
                        }
                        i += 1;
                    }
                    f => files.push(f.to_string()),
                }
                i += 1;
            }
            if files.is_empty() {
                return usage();
            }
            let mut all: Vec<(String, Diagnostic)> = Vec::new();
            let mut failed = false;
            for f in &files {
                let source = match std::fs::read_to_string(f) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("cannot read `{f}`: {e}");
                        return ExitCode::from(2);
                    }
                };
                for d in check_source(&source) {
                    if d.severity == Severity::Error {
                        failed = true;
                    }
                    if !json {
                        eprint!("{}", diag::render_human(&d, f, &source));
                    }
                    all.push((f.clone(), d));
                }
            }
            if json {
                println!("{}", diag::render_json(&all));
            } else {
                let errors = all.iter().filter(|(_, d)| d.severity == Severity::Error).count();
                let warnings = all.len() - errors;
                eprintln!("{} file(s) checked: {errors} error(s), {warnings} warning(s)", files.len());
            }
            if failed {
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::check_source;

    fn codes(src: &str) -> Vec<&'static str> {
        check_source(src).iter().map(|d| d.code).collect()
    }

    const GOOD: &str = r#"
// A valid stage 0 program.
constant VNE_AIRSPEED__KNOT := 250;
constant SAMPLE_COUNT__EACH := 3;
variable samples__volt[SAMPLE_COUNT__EACH] := {
    1,
    2,
    3,
};
variable history__volt[64] := { all 0 };

function ground_speed__knot add_wind(
    in true_airspeed__knot,
    in wind_speed__knot,
) {
    return true_airspeed__knot + wind_speed__knot;
}

function void scan(void) {
    variable index__each := 0;
    start context_scan {
        when index__each >= SAMPLE_COUNT__EACH {
            leave context_scan;
        }
        otherwise {
            samples__volt[index__each] := 0;
            index__each := index__each + 1;
            restart context_scan;
        }
    } end context_scan
    return;
}
"#;

    #[test]
    fn good_program_has_no_diagnostics() {
        let d = check_source(GOOD);
        assert!(d.is_empty(), "unexpected diagnostics: {d:#?}");
    }

    #[test]
    fn lone_equals_is_rejected() {
        assert!(codes("variable x__each := 0;\nfunction void f(void) {\n    x__each = 1;\n    return;\n}\n").contains(&"L0104"));
    }

    #[test]
    fn mixed_operators_need_parentheses() {
        let src = "constant A__EACH := 1;\nconstant B__EACH := 2;\nconstant C__EACH := A__EACH * B__EACH / 2;\n";
        assert!(codes(src).contains(&"L0301"));
        let ok = "constant A__EACH := 1;\nconstant B__EACH := 2;\nconstant C__EACH := (A__EACH * B__EACH) / 2;\n";
        assert!(!codes(ok).contains(&"L0301"));
    }

    #[test]
    fn subtraction_cannot_chain() {
        assert!(codes("constant A__EACH := 5 - 2 - 1;\n").contains(&"L0302"));
    }

    #[test]
    fn same_associative_operator_may_chain() {
        assert!(codes("constant A__EACH := 1 + 2 + 3;\n").is_empty());
    }

    #[test]
    fn context_must_terminate() {
        let src = "function void f(void) {\n    start context_a {\n        return;\n    } end context_a\n    return;\n}\nfunction void g(void) {\n    variable x__each := 0;\n    start context_b {\n        x__each := 1;\n    } end context_b\n    return;\n}\n";
        assert_eq!(codes(src), vec!["L0502"]);
    }

    #[test]
    fn context_prefix_rules() {
        let src = "function void f(void) {\n    start scan {\n        leave scan;\n    } end scan\n    return;\n}\nvariable context_bad__each := 0;\n";
        let c = codes(src);
        assert!(c.contains(&"L0401"));
        assert!(c.contains(&"L0402"));
    }

    #[test]
    fn leave_must_name_enclosing_context() {
        let src = "function void f(void) {\n    start context_a {\n        leave context_b;\n    } end context_a\n    return;\n}\n";
        assert!(codes(src).contains(&"L0501"));
    }

    #[test]
    fn array_rules() {
        let size = "variable a__each[3] := {\n    1,\n    2,\n};\n";
        assert!(codes(size).contains(&"L0601"));
        let comma = "variable a__each[2] := {\n    1,\n    2\n};\n";
        assert!(codes(comma).contains(&"L0602"));
        let layout = "variable a__each[2] := {\n    1, 2,\n};\n";
        assert!(codes(layout).contains(&"L0603"));
    }

    #[test]
    fn guards_need_otherwise_in_stage0() {
        let src = "variable x__each := 0;\nfunction void f(void) {\n    when x__each > 0 {\n        return;\n    }\n    return;\n}\n";
        assert!(codes(src).contains(&"L0505"));
    }

    #[test]
    fn unreachable_code_is_error() {
        let src = "variable x__each := 0;\nfunction void f(void) {\n    return;\n    x__each := 1;\n}\n";
        assert!(codes(src).contains(&"L0508"));
    }

    #[test]
    fn valued_functions_are_pure() {
        let src = "variable g__each := 0;\nfunction r__each f(in a__each) {\n    g__each := a__each;\n    return a__each;\n}\nfunction r__each h(out b__each) {\n    return 1;\n}\n";
        let c = codes(src);
        assert!(c.contains(&"L0614"));
        assert!(c.contains(&"L0613"));
    }

    #[test]
    fn names_are_case_insensitive() {
        let src = "variable speed__knot := 0;\nvariable SPEED__KNOT := 1;\n";
        assert!(codes(src).contains(&"L0604"));
    }

    #[test]
    fn one_statement_per_line() {
        let src = "variable a__each := 0;\nfunction void f(void) {\n    a__each := 1; a__each := 2;\n    return;\n}\n";
        assert!(codes(src).contains(&"L0904"));
    }

    #[test]
    fn block_comments_rejected() {
        assert!(codes("/* nope */\n").contains(&"L0108"));
    }

    #[test]
    fn every_code_used_has_an_explanation() {
        for (code, _, _) in crate::diag::EXPLANATIONS {
            assert!(crate::diag::explain(code).is_some());
        }
    }
}
