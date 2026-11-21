//! Where a program starts (R37, R45, LN-197): a procedure with no
//! parameters, named by the build (`--start` in stage 0). Its result, if it
//! gives one, is the exit status: a whole number in the unit `exit_status`
//! (the language's recipe), with a declared range inside 0 to 255
//! (`procedure main__exit_status_i(void) range 0 to 1`). A start that gives
//! nothing exits with 0 when it ends normally.
//!
//! Elsewhere: C's `int main` and Zig's `u8` main give a plain integer;
//! Rust's `main() -> ExitCode` and Ada's `Ada.Command_Line.Exit_Status`
//! give a type of its own, as Lane's unit does, so a count can't become a
//! status by accident. Every engine and the native back end ask this
//! module, so they refuse the same starts with the same message.

use crate::ast::{Function, Item, Program, RangeSpec};
use crate::diag::Diagnostic;
use crate::span::Span;

/// The unit of the start's result.
pub const EXIT_STATUS_UNIT: &str = "exit_status_i";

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
            Diagnostic::error(
                "L0623",
                Span::default(),
                format!("no procedure `{entry}` to start at"),
            )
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
             that depends on them, and a program's start is where its effects begin; write \
             `procedure main(void)`, or `procedure main__exit_status_i(void) range 0 to 1` to \
             give an exit status",
        ));
    }
    if !f.params.is_empty() {
        return Err(Diagnostic::error(
            "L0623",
            f.name.span,
            format!(
                "the start takes no parameters: `procedure {}(void)`",
                f.name.text
            ),
        )
        .with_help("arguments are read with `argument_count()` and `argument(position)`"));
    }
    if let Some(r) = &f.result {
        let unit = crate::names::unit(&r.norm).unwrap_or("");
        if unit != EXIT_STATUS_UNIT {
            let stem = f.name.text.split("__").next().unwrap_or(&f.name.text);
            return Err(Diagnostic::error(
                "L0631",
                f.name.span,
                format!(
                    "the start's result is the exit status, so its unit is `exit_status_i`, not `{unit}`"
                ),
            )
            .with_help(format!(
                "write `procedure {stem}__exit_status_i(void) range 0 to 1`, or give nothing"
            )));
        }
        match bounds(program, f) {
            None => return Err(Diagnostic::error(
                "L0631",
                f.result_range.as_ref().map_or(f.name.span, |r| r.span()),
                "the start declares the exit statuses it gives, as numbers: `range 0 to 1`",
            )
            .with_help(
                "operating systems keep 8 bits of the status, so its range must lie in 0 to 255",
            )),
            Some((low, high)) if low < 0 || high > 255 => {
                return Err(Diagnostic::error(
                    "L0631",
                    f.result_range.as_ref().map_or(f.name.span, |r| r.span()),
                    format!("the exit status's range, {low} to {high}, doesn't lie in 0 to 255"),
                )
                .with_help(
                    "operating systems keep 8 bits of the status: declare a range inside 0 to 255",
                ))
            }
            Some((0, 0)) => {
                return Err(Diagnostic::error(
                    "L0631",
                    f.result_range.as_ref().map_or(f.name.span, |r| r.span()),
                    "the start always gives 0, which is what a start that gives nothing exits with",
                )
                .with_help(format!(
                    "give nothing instead: `procedure {}(void)` (R103: a default isn't written)",
                    f.name.text.split("__").next().unwrap_or(&f.name.text)
                )))
            }
            Some(_) => {}
        }
    }
    Ok(f)
}

/// The declared range of `f`'s result, folded with the program's constants.
fn bounds(program: &Program, f: &Function) -> Option<(i128, i128)> {
    let Some(RangeSpec::Bounds { low, high, .. }) = &f.result_range else {
        return None;
    };
    let consts = crate::ranges::constants(program);
    let low = crate::ranges::fold_with(low, &consts)?;
    let high = crate::ranges::fold_with(high, &consts)?;
    Some((low, high))
}

#[cfg(test)]
mod tests {
    use crate::Engine;

    /// The diagnostics and exit status of running `src` from `entry`.
    fn run(engine: Engine, src: &str, entry: &str) -> (Vec<&'static str>, u8, String) {
        let (program, diags) = crate::front_end(src);
        let mut out = Vec::new();
        let process = crate::process::Process::new(
            Vec::new(),
            Box::new(std::io::empty()),
            Box::new(std::io::sink()),
        );
        match crate::run_process(
            engine,
            program,
            diags,
            entry,
            std::path::PathBuf::new(),
            &mut out,
            process,
        ) {
            Ok((_, status)) => (Vec::new(), status, String::from_utf8(out).unwrap()),
            Err(e) => (e.iter().map(|d| d.code).collect(), 1, String::new()),
        }
    }

    #[test]
    fn the_start_gives_the_exit_status() {
        let src = "constant FAILED__EXIT_STATUS_I := 3;

procedure checked__exit_status_i(n__count_i range 0 to 9) range 0 to 3 {
    print(n__count_i);
    return FAILED__EXIT_STATUS_I if n__count_i > 1;
    return 0;
}

procedure main__exit_status_i(void) range 0 to 3 {
    constant TWO__COUNT_I := 2;
    variable status__exit_status_i range 0 to 3 := checked__exit_status_i(TWO__COUNT_I);
    return status__exit_status_i;
}

procedure quiet(void) {
    return;
}
";
        for engine in [Engine::Vm, Engine::Tree] {
            assert_eq!(
                run(engine, src, "main__exit_status_i"),
                (vec![], 3, "2\n".to_string())
            );
            assert_eq!(run(engine, src, "quiet"), (vec![], 0, String::new()));
        }
    }

    #[test]
    fn a_function_or_a_wrong_result_cant_be_the_start() {
        let cases = [
            // A function: pure, so it can't be where effects begin.
            (
                "function answer__count_i(void) range 0 to 1 {\n    return 1;\n}\n",
                "answer__count_i",
                "L0623",
            ),
            // A result in another unit.
            (
                "procedure main__count_i(void) range 0 to 1 {\n    return 1;\n}\n",
                "main__count_i",
                "L0631",
            ),
            // A range beyond 8 bits.
            (
                "procedure main__exit_status_i(void) range 0 to 256 {\n    return 1;\n}\n",
                "main__exit_status_i",
                "L0631",
            ),
            // Always 0: give nothing instead.
            (
                "procedure main__exit_status_i(void) range 0 to 0 {\n    return 0;\n}\n",
                "main__exit_status_i",
                "L0631",
            ),
            // Parameters.
            (
                "procedure main(n__count_i range 0 to 1) {\n    print(n__count_i);\n    return;\n}\n",
                "main",
                "L0623",
            ),
        ];
        for (src, entry, code) in cases {
            for engine in [Engine::Vm, Engine::Tree] {
                assert_eq!(run(engine, src, entry).0, vec![code], "{src}");
            }
        }
    }
}
