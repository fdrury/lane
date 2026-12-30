//! Where a program starts (R37, R45, R122): a procedure with no
//! parameters, named by the build (`--main`, or the bakery's `main:`, K10). Its result, if it
//! gives one, is a status the program declares: a member of a choice
//! (`choice head_status { SUCCESS__HEAD_STATUS, FAILED__HEAD_STATUS, }`)
//! with an encoding to process exit codes, declared in a recipe
//! (`encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0,
//! FAILED__HEAD_STATUS := 1, }`). A main procedure that gives nothing exits with 0
//! when it ends normally; a run-time error exits with 1.
//!
//! Elsewhere: C's `int main` and Zig's `u8` main give a plain integer;
//! Rust's `main() -> ExitCode` and Ada's `Ada.Command_Line.Exit_Status`
//! give a type of its own, but still a number. Lane's status says what
//! each outcome means, and the number it leaves the process with is
//! written once, at the boundary, as Ada's representation clause (`for
//! Status use (Success => 0, Failed => 1);`) gives an enumeration its
//! outside values apart from the type (R80). Every engine and the native
//! back end ask this module, so they refuse the same main procedures with the same
//! message, and read the same exit codes.

use crate::ast::{ChoiceDecl, EncodingDecl, Function, Item, Program};
use crate::diag::Diagnostic;
use crate::span::Span;

/// The boundary an encoding gives a choice's exit codes at.
pub const EXIT_CODE: &str = "exit_code";

/// The function or procedure `entry` names in `program`, or why it can't
/// be where the program starts.
pub fn find<'p>(program: &'p Program, entry: &str) -> Result<&'p Function, Diagnostic> {
    let norm = entry.to_ascii_lowercase();
    let f = program
        .items
        .iter()
        .find_map(|i| match i {
            Item::Function(f) if f.name.norm == norm => Some(f),
            _ => None,
        })
        .ok_or_else(|| {
            // The procedures that can start a program (LN-1466).
            let starts: Vec<String> = program
                .items
                .iter()
                .filter_map(|i| match i {
                    Item::Function(f)
                        if f.is_procedure && f.params.is_empty() && f.name.span.file == 0 =>
                    {
                        Some(format!("`{}`", f.name.text))
                    }
                    _ => None,
                })
                .collect();
            let d = Diagnostic::error(
                "L0623",
                Span::default(),
                format!("no procedure `{entry}` to start at"),
            );
            if starts.is_empty() {
                d.with_help("a program starts at a procedure with `(void)`; this file has none")
            } else {
                d.with_help(format!(
                    "the procedures this file can start at: {}",
                    starts.join(", ")
                ))
            }
        })?;
    if !f.is_procedure {
        return Err(Diagnostic::error(
            "L0623",
            f.name.span,
            format!(
                "`{}` is a function, and a program starts with a procedure",
                f.name.text
            ),
        )
        .with_help(
            "a function is pure (R37): it can't read input, write output, or give an exit status \
             that depends on them, and a program's main procedure is where its effects begin; write \
             `procedure head(void)`, or `procedure head__head_status(void)` to give a status \
             (R122)",
        ));
    }
    if !f.params.is_empty() {
        return Err(Diagnostic::error(
            "L0623",
            f.name.span,
            format!(
                "the main procedure takes no parameters: `procedure {}(void)`",
                f.name.text
            ),
        )
        .with_help("arguments are read with `argument_count()` and `argument(position)`"));
    }
    if f.result.is_some() {
        exit_codes_of(program, f)?;
    }
    if let Some(d) = calls_to(program, entry).into_iter().next() {
        return Err(d);
    }
    Ok(f)
}

/// L0640 (LN-1330): every call to the main procedure `entry`. Nothing may
/// call it, so it is in no recursion cycle, runs once, and its locals are
/// static memory (LN-1125). C++ forbids using `main` at all; C and Rust
/// let a program call it, and Ada's main subprogram is an ordinary one.
pub fn calls_to(program: &Program, entry: &str) -> Vec<Diagnostic> {
    struct Calls<'a> {
        norm: &'a str,
        found: Vec<Span>,
    }
    impl crate::walk::VisitMut for Calls<'_> {
        fn expr(&mut self, e: &mut crate::ast::Expr) {
            if let crate::ast::ExprKind::Call { callee, .. } = &e.kind {
                if callee.norm == self.norm {
                    self.found.push(callee.span);
                }
            }
            crate::walk::walk_expr(self, e);
        }
    }
    let norm = entry.to_ascii_lowercase();
    let mut diags = Vec::new();
    for item in &program.items {
        let Item::Function(f) = item else { continue };
        let mut calls = Calls {
            norm: &norm,
            found: Vec::new(),
        };
        crate::walk::walk_function(&mut calls, &mut f.clone());
        for span in calls.found {
            diags.push(
                Diagnostic::error(
                    "L0640",
                    span,
                    format!(
                        "`{}` calls `{entry}`, the main procedure, which nothing may call",
                        f.name.text
                    ),
                )
                .with_help(format!(
                    "the main procedure runs once, where the program starts, so its locals are \
                     static memory (LN-1330, LN-1125): move what both need into a procedure \
                     `{entry}` calls, and call that instead"
                )),
            );
        }
    }
    diags
}

/// The exit code of each member of the main procedure's status, in member order,
/// or `None` for a main procedure that gives nothing. `find` has accepted `f`.
pub fn exit_codes(program: &Program, f: &Function) -> Option<Vec<u8>> {
    f.result.as_ref()?;
    exit_codes_of(program, f).ok()
}

/// The exit codes of the choice `f` gives, or why its result can't be a
/// status: it isn't a single member of a choice, or the choice has no
/// `exit_code` encoding.
pub fn exit_codes_of(program: &Program, f: &Function) -> Result<Vec<u8>, Diagnostic> {
    let stem = f.name.text.split("__").next().unwrap_or(&f.name.text);
    let unit = crate::names::unit(&f.name.norm).unwrap_or("");
    let choice = program.items.iter().find_map(|i| match i {
        Item::Choice(c) if c.name.norm == unit => Some(c),
        _ => None,
    });
    let choice = match choice {
        Some(c) if f.result_dims.is_none() => c,
        _ => {
            return Err(Diagnostic::error(
                "L0631",
                f.name.span,
                format!(
                    "the main procedure's result is a status the program declares, a choice, and `{unit}` is not one"
                ),
            )
            .with_help(format!(
                "declare in a recipe `choice {stem}_status {{`, then `SUCCESS__{STEM}_STATUS,` and \
                 `FAILED__{STEM}_STATUS,` on lines of their own, then `}}` (one member per line, \
                 L0603), and its `encoding {stem}_status exit_code {{` likewise, then write \
                 `procedure {stem}__{stem}_status(void)`; or give nothing, to exit with 0",
                STEM = stem.to_ascii_uppercase(),
            )));
        }
    };
    let encoding = program.items.iter().find_map(|i| match i {
        Item::Encoding(e) if e.target.norm == EXIT_CODE && e.of.norm == choice.name.norm => Some(e),
        _ => None,
    });
    let Some(encoding) = encoding else {
        return Err(Diagnostic::error(
            "L0631",
            f.name.span,
            format!(
                "`{}` has no `exit_code` encoding, so the main procedure's status has no exit code",
                choice.name.text
            ),
        )
        .with_help(format!(
            "declare one in a recipe, with each member's exit code (0 to 255): `encoding {} \
             exit_code {{ {} }}` (R122)",
            choice.name.text,
            choice
                .members
                .iter()
                .enumerate()
                .map(|(k, m)| format!("{} := {},", m.text, k.min(1)))
                .collect::<Vec<_>>()
                .join(" ")
        )));
    };
    Ok(codes(choice, encoding))
}

/// Each member's code, in member order (the checker has required every
/// member once, each in 0 to 255; anything else reads as 1).
fn codes(choice: &ChoiceDecl, encoding: &EncodingDecl) -> Vec<u8> {
    choice
        .members
        .iter()
        .map(|m| {
            encoding
                .members
                .iter()
                .find(|e| e.name.norm == m.norm)
                .and_then(|e| e.value)
                .and_then(|v| u8::try_from(v).ok())
                .unwrap_or(1)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::Recipe;

    /// The status choice and encoding the tests share.
    const STATUS: &str = "choice main_status {
    SUCCESS__MAIN_STATUS,
    MISSING__MAIN_STATUS,
    FAILED__MAIN_STATUS,
}

encoding main_status exit_code {
    SUCCESS__MAIN_STATUS := 0,
    FAILED__MAIN_STATUS := 1,
    MISSING__MAIN_STATUS := 3,
}
";

    fn recipe(source: &str) -> Vec<Recipe> {
        vec![Recipe {
            file: "status.recipe".into(),
            source: source.into(),
        }]
    }

    /// The diagnostics and exit status of running `src` from `entry` on
    /// the VM, and natively where native code supports the program (the
    /// output, errors, and exit status must agree).
    fn run(src: &str, recipes: &[Recipe], entry: &str) -> (Vec<&'static str>, u8, String) {
        let (program, diags) = crate::front_end_with(src, recipes);
        let files = vec![("main.lane".to_string(), src.to_string())];
        let render = |d: &crate::diag::Diagnostic| crate::render(d, "main.lane", src, recipes);
        let dir = std::path::Path::new(".");
        match crate::native::agree::vm_and_native(program, diags, files, entry, dir, &render) {
            (out, Ok((_, status))) => (Vec::new(), status, out),
            (_, Err(e)) => (e.iter().map(|d| d.code).collect(), 1, String::new()),
        }
    }

    #[test]
    fn the_start_gives_a_declared_status() {
        let src = "procedure checked__main_status(n__count_i range 0 .. 9__count_i) {
    write_output(\"{n__count_i}\");
    return MISSING__MAIN_STATUS if n__count_i > 1__count_i;
    return SUCCESS__MAIN_STATUS;
} end checked__main_status;

procedure main__main_status(void) {
    constant TWO__COUNT_I := 2__count_i;
    variable status__main_status := checked__main_status(TWO__COUNT_I);
    return status__main_status;
} end main__main_status;

procedure failing__main_status(void) {
    return FAILED__MAIN_STATUS;
} end failing__main_status;

procedure quiet(void) {
    return;
} end quiet;
";
        let recipes = recipe(STATUS);
        assert_eq!(
            run(src, &recipes, "main__main_status"),
            (vec![], 3, "2".to_string())
        );
        assert_eq!(
            run(src, &recipes, "failing__main_status"),
            (vec![], 1, String::new())
        );
        assert_eq!(run(src, &recipes, "quiet"), (vec![], 0, String::new()));
    }

    #[test]
    fn a_function_or_a_wrong_result_cant_be_the_start() {
        let cases = [
            // A function: pure, so it can't be where effects begin.
            (
                "function answer__count_i(void) range 0 .. 1__count_i {\n    return 1__count_i;\n} end answer__count_i;\n",
                "answer__count_i",
                "L0623",
            ),
            // A whole number: there is no built-in exit-status unit (R122).
            (
                "procedure main__count_i(void) range 0 .. 1__count_i {\n    return 1__count_i;\n} end main__count_i;\n",
                "main__count_i",
                "L0631",
            ),
            // A choice with no `exit_code` encoding.
            (
                "procedure main__plain_status(void) {\n    return DONE__PLAIN_STATUS;\n} end main__plain_status;\n",
                "main__plain_status",
                "L0631",
            ),
            // Parameters.
            (
                "procedure main(n__count_i range 0 .. 1__count_i) {\n    write_output(\"{n__count_i}\");\n    return;\n} end main;\n",
                "main",
                "L0623",
            ),
        ];
        let recipes = recipe(&format!(
            "{STATUS}\nchoice plain_status {{\n    DONE__PLAIN_STATUS,\n}}\n"
        ));
        for (src, entry, code) in cases {
            assert_eq!(run(src, &recipes, entry).0, vec![code], "{src}");
        }
        let (program, _) = crate::front_end_with(cases[1].0, &recipes);
        let d = super::find(&program, "main__count_i").unwrap_err();
        assert_eq!(
            d.message,
            "the main procedure's result is a status the program declares, a choice, and `count_i` is not one"
        );
        assert!(
            d.help
                .as_deref()
                .unwrap()
                .contains("`procedure main__main_status(void)`"),
            "{:?}",
            d.help
        );
        let (program, _) = crate::front_end_with(cases[2].0, &recipes);
        let d = super::find(&program, "main__plain_status").unwrap_err();
        assert_eq!(
            d.message,
            "`plain_status` has no `exit_code` encoding, so the main procedure's status has no exit code"
        );
        assert!(
            d.help
                .as_deref()
                .unwrap()
                .contains("`encoding plain_status exit_code { DONE__PLAIN_STATUS := 0, }`"),
            "{:?}",
            d.help
        );
        // The old built-in unit is gone, and its message says what replaced it.
        let (_, diags) = crate::front_end(
            "procedure main__exit_status_i(void) range 0 .. 1__count_i {\n    return 1__count_i;\n} end main__exit_status_i;\n",
        );
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].code, "L0710");
        assert!(
            diags[0]
                .help
                .as_deref()
                .unwrap()
                .starts_with("there is no built-in exit-status unit (R122)"),
            "{:?}",
            diags[0].help
        );
    }

    /// The codes of an encoding's problems, in a recipe of its own.
    fn encoding_codes(recipe_source: &str) -> Vec<(&'static str, String)> {
        let (_, diags) = crate::front_end_with(
            "procedure main(void) {\n    return;\n} end main;\n",
            &recipe(recipe_source),
        );
        let errors: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .collect();
        // Each is reported in the recipe it is in.
        for d in &errors {
            assert_eq!(d.file.as_deref(), Some("status.recipe"), "{d:?}");
        }
        errors.iter().map(|d| (d.code, d.message.clone())).collect()
    }

    #[test]
    fn an_encoding_covers_every_member_once_in_0_to_255() {
        let choice =
            "choice tool_status {\n    SUCCESS__TOOL_STATUS,\n    FAILED__TOOL_STATUS,\n}\n";
        let with = |body: &str| format!("{choice}\nencoding tool_status exit_code {{\n{body}}}\n");
        // Members may share a value, and come in any order.
        assert_eq!(
            encoding_codes(&with(
                "    FAILED__TOOL_STATUS := 0,\n    SUCCESS__TOOL_STATUS := 0,\n"
            )),
            vec![]
        );
        // Any other boundary is a bit encoding's, whose codes decode: each
        // once, with `null` lines for codes that mean nothing.
        assert_eq!(
            encoding_codes(&format!(
                "{choice}\nencoding tool_status wire {{\n    FAILED__TOOL_STATUS := 0b00,\n    SUCCESS__TOOL_STATUS := 0b10,\n    null := 0b01,\n    null := 0x3,\n}}\n"
            )),
            vec![]
        );
        // `is`, the spelling before LN-301, names `:=`.
        assert_eq!(
            encoding_codes(&with(
                "    SUCCESS__TOOL_STATUS is 0,\n    FAILED__TOOL_STATUS := 1,\n"
            )),
            vec![(
                "L0836",
                "an encoding's line gives its value with `:=`".to_string()
            )]
        );
        let cases = [
            (
                with("    SUCCESS__TOOL_STATUS := 0,\n"),
                "the `exit_code` encoding of `tool_status` must give every member a value: missing `FAILED__TOOL_STATUS`",
            ),
            (
                with("    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 256,\n"),
                "`FAILED__TOOL_STATUS` is encoded as an exit code beyond 0 to 255",
            ),
            (
                with("    SUCCESS__TOOL_STATUS := 0,\n    SUCCESS__TOOL_STATUS := 1,\n    FAILED__TOOL_STATUS := 1,\n"),
                "`SUCCESS__TOOL_STATUS` is encoded twice (first on line 7)",
            ),
            (
                with("    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 1,\n    LOST__TOOL_STATUS := 2,\n"),
                "`LOST__TOOL_STATUS` is not a member of `tool_status`",
            ),
            (
                format!("{choice}\nencoding other_status exit_code {{\n    A__OTHER_STATUS := 0,\n}}\n"),
                "`other_status` is not declared: an encoding encodes a choice or a record",
            ),
            (
                with("    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 1,\n    null := 2,\n"),
                "an exit code can't stand for `null`",
            ),
            (
                format!("{choice}\nencoding tool_status wire {{\n    SUCCESS__TOOL_STATUS := 0b0,\n    FAILED__TOOL_STATUS := 0b0,\n}}\n"),
                "`FAILED__TOOL_STATUS` has the code 0, which `SUCCESS__TOOL_STATUS` already has",
            ),
            (
                format!("{choice}\nencoding tool_status wire {{\n    SUCCESS__TOOL_STATUS := 0b0,\n    FAILED__TOOL_STATUS := 0b1,\n    null := 0b1,\n}}\n"),
                "`null` has the code 1, which `FAILED__TOOL_STATUS` already has",
            ),
            (
                format!("{choice}\nencoding tool_status wire {{\n    byte[8],\n    SUCCESS__TOOL_STATUS := 0b0,\n    FAILED__TOOL_STATUS := 0b1,\n}}\n"),
                "`byte` is a line of a record's bit encoding, and `tool_status` is a choice",
            ),
            (
                format!("{}\nencoding tool_status exit_code {{\n    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 1,\n}}\n", with("    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 1,\n")),
                "`tool_status` already has an `exit_code` encoding (line 6)",
            ),
        ];
        for (source, message) in cases {
            assert_eq!(
                encoding_codes(&source),
                vec![("L0836", message.to_string())],
                "{source}"
            );
        }
        // Declared in a recipe only, and laid out as a choice is.
        let (_, diags) = crate::front_end_with(
            "encoding tool_status exit_code {\n    SUCCESS__TOOL_STATUS := 0,\n}\n\nprocedure main(void) {\n    return;\n} end main;\n",
            &[],
        );
        assert!(diags.iter().any(|d| d.code == "L0802"), "{diags:?}");
        assert_eq!(
            encoding_codes(&format!(
                "{choice}\nencoding tool_status exit_code {{\n    SUCCESS__TOOL_STATUS := 0,\n    FAILED__TOOL_STATUS := 1\n}}\n"
            ))
            .iter()
            .map(|d| d.0)
            .collect::<Vec<_>>(),
            vec!["L0602"]
        );
    }
}
