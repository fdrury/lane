//! `lane`: Stage 0 bootstrap compiler for the Lane language.
//!
//! Usage (see `lane help` for the full explanation):
//!   lane check <file.lane>... [--format human|json] [--target <target>]
//!   lane run <file.lane> [--main <procedure>] [--target <target>] [--checks needed|all] [-- arguments...]
//!   lane build <file.lane> [--main <procedure>] [--target <target>] [-o out]
//!   lane build <package.lane> --library [--target <system>] [-o <object>] [--header <file.h>]
//!   lane header <package.lane> [--target <system>] [-o <file.h>]
//!   lane timing <file.lane> [--target <target>] [--checks needed|all|none]
//!   lane test [<file.lane> | <folder>]...
//!   lane fetch [<folder>]
//!   lane ir <file.lane> --main <procedure>
//!   lane syntax <file.lane>   (the syntax tree, for stage 1)
//!   lane units <file.lane>
//!   lane taste <file.lane> --main <procedure> [--save run.taste]  (coverage)
//!   lane explain <CODE>
//!   lane preheat
//!   lane help

mod arrays;
mod ast;
mod bakery;
mod bitpack;
mod builtins;
mod check;
mod checks_option;
mod collections;
mod command;
mod debug;
mod decide;
mod definite;
mod devices;
mod diag;
mod dims;
mod fetch;
mod fixed;
mod floats;
mod flow;
mod formats;
mod fpga;
mod fractions;
#[cfg(test)]
mod fuzz;
mod help;
mod int;
mod ir;
mod lexer;
mod limits;
mod literals;
mod names;
mod narrow;
mod native;
mod operators;
mod outcomes;
mod parser;
mod process;
mod project;
mod proofcheck;
mod qualified;
mod ranges;
mod recursion;
mod regex;
mod same_as;
mod scalars;
mod semantics;
mod sha256;
mod sizes;
mod span;
mod start;
mod syntax;
mod tasks;
mod taster;
#[cfg(test)]
mod test_projects;
mod testrun;
#[cfg(test)]
mod tests_aoc_2026;
#[cfg(test)]
mod tests_arrays;
#[cfg(test)]
mod tests_assignment;
#[cfg(test)]
mod tests_bitpack;
#[cfg(test)]
mod tests_days_6_10;
#[cfg(test)]
mod tests_decide;
#[cfg(test)]
mod tests_devices;
#[cfg(test)]
mod tests_dims;
#[cfg(test)]
mod tests_explain;
#[cfg(test)]
mod tests_findings_2016;
#[cfg(test)]
mod tests_fixed;
#[cfg(test)]
mod tests_floats;
#[cfg(test)]
mod tests_formats;
#[cfg(test)]
mod tests_fractions;
#[cfg(test)]
mod tests_help;
#[cfg(test)]
mod tests_holes;
#[cfg(test)]
mod tests_huge;
#[cfg(test)]
mod tests_limits;
#[cfg(test)]
mod tests_literals;
#[cfg(test)]
mod tests_numbers;
#[cfg(test)]
mod tests_outcomes;
#[cfg(test)]
mod tests_patterns;
#[cfg(test)]
mod tests_procedures;
#[cfg(test)]
mod tests_proofs;
#[cfg(test)]
mod tests_ranges;
#[cfg(test)]
mod tests_recursion;
#[cfg(test)]
mod tests_relations;
#[cfg(test)]
mod tests_tasks;
#[cfg(test)]
mod tests_views;
#[cfg(test)]
mod tests_wide;
#[cfg(test)]
mod tests_wrapping;
mod timing;
mod type_alias;
mod typed;
mod types;
mod units;
mod value;
mod view_ends;
mod vm;
mod walk;
mod wasm;
mod wide;
mod wrapping;

use std::process::ExitCode;

use diag::{Diagnostic, Severity};

/// A `.recipe` file: the record and choice declarations for the programs in
/// its folder.
#[derive(Debug, Clone)]
pub struct Recipe {
    /// The path shown in diagnostics.
    pub file: String,
    pub source: String,
}

/// The recipes that apply to the program at `program_path`: every
/// `*.recipe` file in the program's folder, in file-name order. (Stage 0
/// keeps this simple; the build file, the bakery, will control it.)
pub fn load_recipes(program_path: &std::path::Path) -> Result<Vec<Recipe>, String> {
    let dir = match program_path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => std::path::PathBuf::from("."),
    };
    let entries =
        std::fs::read_dir(&dir).map_err(|e| format!("cannot list `{}`: {e}", dir.display()))?;
    let mut paths: Vec<std::path::PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "recipe"))
        .collect();
    paths.sort();
    let shown_dir = program_path.parent().unwrap_or(std::path::Path::new(""));
    paths
        .into_iter()
        .map(|p| {
            let source = std::fs::read_to_string(&p)
                .map_err(|e| format!("cannot read `{}`: {e}", p.display()))?;
            let name = p.file_name().unwrap_or_default();
            Ok(Recipe {
                file: shown_dir.join(name).display().to_string(),
                source,
            })
        })
        .collect()
}

/// Render a diagnostic of a program (in `file`) or of one of its recipes.
#[cfg(test)]
pub fn render(d: &Diagnostic, file: &str, source: &str, recipes: &[Recipe]) -> String {
    match &d.file {
        Some(f) => {
            let text = recipes
                .iter()
                .find(|r| r.file == *f)
                .map_or("", |r| &r.source);
            diag::render_human(d, f, text)
        }
        None => diag::render_human(d, file, source),
    }
}

/// Run the full front end on one source text.
pub fn front_end(source: &str) -> (ast::Program, Vec<Diagnostic>) {
    front_end_with(source, &[])
}

/// One parsed source file: its syntax tree, the lines holding comments
/// (for L0210), and its syntax errors.
#[derive(Clone)]
pub struct Parsed {
    pub program: ast::Program,
    pub comment_lines: Vec<u32>,
    pub diags: Vec<Diagnostic>,
}

/// Lex and parse a `.lane` file. `file` numbers it among the program's
/// files (0 for the program itself), so every span says where it is.
pub fn parse_file(source: &str, file: u16) -> Parsed {
    parse_file_with(source, file, &limits::Limits::default())
}

/// `parse_file`, with the bakery's nesting and operator limits (LN-525).
pub fn parse_file_with(source: &str, file: u16, limits: &limits::Limits) -> Parsed {
    parse_file_rewritten(source, file, limits, &mut |_| {})
}

/// `parse_file_with`, with `rewrite` given the tokens before they are
/// parsed: a type renamed on a `use` line is mapped back to its own name
/// in every name of the file (LN-1340, `type_alias::rewrite`).
pub fn parse_file_rewritten(
    source: &str,
    file: u16,
    limits: &limits::Limits,
    rewrite: &mut dyn FnMut(&mut Vec<lexer::Token>),
) -> Parsed {
    let mut diags = Vec::new();
    let mut comment_lines = Vec::new();
    let mut tokens = lex_file(source, file, &mut diags, &mut comment_lines);
    rewrite(&mut tokens);
    let mut p = parser::Parser::new(&tokens)
        .with_source(source)
        .with_limits(limits);
    let program = p.parse_program();
    // LN-006: a name qualified by its module names one of the file's
    // imports.
    p.diags
        .extend(qualified::check(&program.uses, &p.qualified));
    // A text left open swallows what closed the statement (`)`, `;`):
    // the syntax errors on its line and the next follow from it, and are
    // not reported again (LN-1499).
    let open_text: Vec<u32> = diags
        .iter()
        .filter(|d| d.code == "L0102")
        .map(|d| d.span.line)
        .collect();
    diags.extend(p.diags.into_iter().filter(|d| {
        !(d.code.starts_with("L02")
            && open_text
                .iter()
                .any(|l| d.span.line == *l || d.span.line == l + 1))
    }));
    Parsed {
        program,
        comment_lines,
        diags,
    }
}

/// Lex `source` as file number `file`.
pub fn lex_file(
    source: &str,
    file: u16,
    diags: &mut Vec<Diagnostic>,
    comment_lines: &mut Vec<u32>,
) -> Vec<lexer::Token> {
    let start = diags.len();
    let mut tokens = lexer::lex(source, diags, comment_lines);
    if file != 0 {
        for t in &mut tokens {
            t.span.file = file;
        }
        for d in &mut diags[start..] {
            d.span.file = file;
        }
    }
    tokens
}

/// Run the full front end on one source text and the recipes of its
/// folder. Recipe declarations come first in the program's items. A
/// program read this way has no project, so a `use` line is an error
/// (`project::load` reads programs that import).
pub fn front_end_with(source: &str, recipes: &[Recipe]) -> (ast::Program, Vec<Diagnostic>) {
    front_end_formats(source, recipes, &[])
}

/// `front_end_with`, with a bakery's formats (for tests of holes that name
/// one, LN-484).
pub fn front_end_formats(
    source: &str,
    recipes: &[Recipe],
    formats: &[bakery::Format],
) -> (ast::Program, Vec<Diagnostic>) {
    let mut parsed = parse_file(source, 0);
    for u in &parsed.program.uses {
        parsed.diags.push(project::no_root(u.span));
    }
    check_parsed_in(
        parsed,
        recipes,
        Vec::new(),
        &limits::Limits::default(),
        formats,
    )
}

/// Check a parsed file with its recipes and the items it imports (already
/// checked in their modules), then lower it for the engines: arrays
/// indexed by a choice, outcomes, and unit conversions.
pub fn check_parsed(
    parsed: Parsed,
    recipes: &[Recipe],
    imported: Vec<ast::Imported>,
) -> (ast::Program, Vec<Diagnostic>) {
    check_parsed_with(parsed, recipes, imported, &limits::Limits::default())
}

/// `check_parsed`, against the bakery's limits (LN-525).
pub fn check_parsed_with(
    parsed: Parsed,
    recipes: &[Recipe],
    imported: Vec<ast::Imported>,
    limits: &limits::Limits,
) -> (ast::Program, Vec<Diagnostic>) {
    check_parsed_in(parsed, recipes, imported, limits, &[])
}

/// `check_parsed_with`, with the formats of the bakery of the file's own
/// project, which its holes name (LN-484, LN-526).
///
/// A `range ?` local whose calculated range passes 64 bits holds 128, or
/// 256 if 128 don't hold it (LN-1753, LN-1940), and the calculations
/// stored into it are done in as many (LN-1572): its width decides their
/// types, and the ranges, which come after the types, decide its width.
/// So the ranges name such locals (`ranges::Report::widen`), and the
/// program is checked again from the start with them held so, until no
/// more are found.
pub fn check_parsed_in(
    mut parsed: Parsed,
    recipes: &[Recipe],
    imported: Vec<ast::Imported>,
    limits: &limits::Limits,
    formats: &[bakery::Format],
) -> (ast::Program, Vec<Diagnostic>) {
    let again = has_calculated(&mut parsed.program).then(|| (parsed.clone(), imported.clone()));
    let mut wide = std::collections::HashMap::new();
    let (mut program, mut diags) =
        check_parsed_once(parsed, recipes, imported, limits, formats, &wide);
    let Some((parsed, imported)) = again else {
        return (program, diags);
    };
    // Each round finds at least one more, or stops; a few rounds settle
    // any program (a local found wide makes those computed from it wide
    // in the same round, LN-1570).
    for _ in 0..6 {
        let before = wide.clone();
        for &(span, w) in &program.ranges.widen {
            let held = wide.entry(span).or_insert(w);
            *held = (*held).max(w);
        }
        if wide == before {
            break;
        }
        (program, diags) = check_parsed_once(
            parsed.clone(),
            recipes,
            imported.clone(),
            limits,
            formats,
            &wide,
        );
    }
    (program, diags)
}

/// Does the program declare a `range ?` local (LN-1753)?
fn has_calculated(program: &mut ast::Program) -> bool {
    struct Find(bool);
    impl walk::VisitMut for Find {
        fn stmt(&mut self, s: &mut ast::Stmt) {
            if let ast::StmtKind::Decl(d) = &s.kind {
                self.0 |= matches!(d.range, Some(ast::RangeSpec::Calculated { .. }));
            }
            if !self.0 {
                walk::walk_stmt(self, s);
            }
        }
    }
    let mut f = Find(false);
    walk::walk_items(&mut f, &mut program.items);
    f.0
}

/// `check_parsed_in`, once, with the `range ?` locals found to hold 128
/// or 256 bits so far (LN-1753, LN-1940).
fn check_parsed_once(
    parsed: Parsed,
    recipes: &[Recipe],
    imported: Vec<ast::Imported>,
    limits: &limits::Limits,
    formats: &[bakery::Format],
    wide: &std::collections::HashMap<span::Span, types::Width>,
) -> (ast::Program, Vec<Diagnostic>) {
    let Parsed {
        program: mut parsed_program,
        comment_lines,
        diags: parse_diags,
    } = parsed;
    let mut diags = Vec::new();
    let mut items = Vec::new();
    // The language's own recipe comes first: the types its built-ins give
    // (provisional, design notes 13.10).
    // A program with tasks also reads what its health step is told
    // (LN-508).
    let language = Recipe {
        file: process::RECIPE_FILE.to_string(),
        source: match &parsed_program.clock {
            Some(clock) => format!(
                "{}{}",
                process::RECIPE,
                tasks::recipe(clock, &parsed_program.task_parts)
            ),
            None => process::RECIPE.to_string(),
        },
    };
    // LN-198: each `command` comes out of its recipe, to be expanded below.
    let (recipes, commands, command_diags) = command::extract(recipes);
    diags.extend(command_diags);
    for r in std::iter::once(&language).chain(&recipes) {
        let mut rdiags = Vec::new();
        let tokens = lexer::lex_declarations(&r.source, &mut rdiags, &mut Vec::new());
        let mut p = parser::Parser::new(&tokens).with_limits(limits);
        for mut item in p.parse_recipe() {
            match &mut item {
                ast::Item::Record(d) => d.file = Some(r.file.clone()),
                ast::Item::Choice(d) => d.file = Some(r.file.clone()),
                ast::Item::TextType(d) => d.file = Some(r.file.clone()),
                ast::Item::Unit(d) => d.file = Some(r.file.clone()),
                ast::Item::Outcome(d) => d.file = Some(r.file.clone()),
                ast::Item::Encoding(d) => d.file = Some(r.file.clone()),
                _ => {}
            }
            items.push(item);
        }
        rdiags.extend(p.diags);
        for d in &mut rdiags {
            d.file = Some(r.file.clone());
        }
        diags.extend(rdiags);
    }
    // A statement the parser couldn't read is missing from what is
    // checked, so a for-each whose `restart` it held would look as if it
    // never restarts (L0918, LN-1533): that warning waits for a program
    // that parses.
    let unparsed = parse_diags.iter().any(|d| d.severity == Severity::Error);
    diags.extend(parse_diags);
    let mut program = std::mem::take(&mut parsed_program);
    program.wide_calculated.clone_from(wide);
    items.append(&mut program.items);
    program.items = items;
    program.imported = imported;
    // LN-198: each command declares its record, and a main procedure that
    // takes one gets a main procedure written for it, which everything
    // below checks as it checks the program's own.
    diags.extend(command::expand(&mut program, &commands));
    // LN-1144: every number but `0` carries its name, checked as written,
    // before anything adds numbers of its own (sizes, encodings).
    let bare_at = diags.len();
    // A number the lexer already refused (L0106, L0107, L0312) is not
    // reported again as bare.
    let refused: Vec<span::Span> = diags
        .iter()
        .filter(|d| matches!(d.code, "L0106" | "L0107" | "L0312"))
        .map(|d| d.span)
        .collect();
    diags.extend(literals::check(&program.items).into_iter().filter(|d| {
        d.code != "L0311"
            || !refused.iter().any(|r| {
                r.file == d.span.file
                    && r.line == d.span.line
                    && r.col < d.span.end_col
                    && d.span.col < r.end_col
            })
    }));
    // LN-207: bit encodings of records are checked, and each `encoded` and
    // `decoded` becomes a call of a Lane function written for it, which
    // everything below checks as it checks the program's own.
    // LN-561: each register read and write becomes an access and a
    // `decoded` or `encoded`, expanded with the rest just below.
    diags.extend(devices::expand::expand(&mut program));
    let expanded = bitpack::expand(&mut program);
    // LN-058: a local the shape of an array parameter, `[same as xs]`,
    // takes its sizes and dimensions' names, before they are read.
    diags.extend(same_as::lower(&mut program));
    // R56: named dimensions are checked, and every named index becomes
    // the positional form the rest of the compiler reads.
    diags.extend(dims::resolve(&mut program));
    // LN-066: bounded fractions are checked, and become records and calls
    // of the Lane functions their operators stand for.
    diags.extend(fractions::lower(&mut program));
    // LN-484: each hole's format, from the project's own bakery (LN-526).
    diags.extend(formats::resolve(&mut program, formats));
    // R109: a constant without a written size takes its value's.
    diags.extend(sizes::infer(&mut program));
    // LN-476: a pattern named by a constant is its literal from here on.
    regex::resolve(&mut program);
    // LN-1836: a pattern compiled while running is a call of Lane code.
    diags.extend(regex::library::add(&mut program));
    // LN-502: where connections stand, and how the concurrency built-ins
    // use them.
    diags.extend(tasks::check_source(&program, program.clock.as_deref()));
    // LN-547: each checked narrowing becomes the compares and the store it
    // stands for, which everything below checks and runs.
    diags.extend(narrow::lower(&mut program));
    // LN-028: wrapping ranges are checked, and their arithmetic becomes
    // the plain arithmetic it stands for.
    diags.extend(wrapping::lower(&mut program));
    let mut c = check::Checker::new(comment_lines);
    c.limits = *limits;
    c.clock.clone_from(&program.clock);
    c.check_program(&program);
    if unparsed {
        // Nor does L0912: the self-call may be in the statement lost
        // (LN-1649).
        c.diags.retain(|d| d.code != "L0918" && d.code != "L0912");
    }
    // A position in brackets L0633 rewrites, each from an anchor, isn't
    // reported again (LN-1456).
    let rewritten: Vec<span::Span> = diags
        .iter()
        .filter(|d| d.code == "L0633")
        .map(|d| d.span)
        .collect();
    c.diags
        .retain(|d| d.code != "L0827" || !rewritten.iter().any(|r| r.contains(&d.span)));
    // A list on one line is one error, whose help names its numbers
    // (LN-1494): not each number again, nor its missing last comma.
    let one_line: Vec<span::Span> = c
        .diags
        .iter()
        .filter(|d| d.code == "L0603" && d.message == check::ONE_LINE_LIST)
        .map(|d| d.span)
        .collect();

    // R112: a variable declared with no value is assigned before any read.
    c.diags.extend(definite::check(&program));
    // Type errors certain from the program alone (L0834) are reported
    // once the rest checks, below, in this place among the diagnostics.
    let certain = !diags
        .iter()
        .chain(&c.diags)
        .any(|d| d.severity == Severity::Error);
    let certain_at = c.diags.len();
    // R102: arrays indexed by a choice become plain arrays for the unit
    // checker and the engines (member counts, lists in member order).
    check::lower_choice_arrays(&mut program);
    // LN-1524: a map's `add` is a store under its key from here on.
    check::lower_map_adds(&mut program);
    // R38: outcomes become records and choices the engines already run.
    outcomes::lower(&mut program);
    // Units (R96) are checked at compile time; the only thing that reaches
    // the engines is a conversion (R25), wrapped around the value it
    // converts, below.
    let (unit_diags, unit_report) = units::check(&program);
    c.diags.extend(unit_diags);
    // L0311's help names the number as the unit checker found it, from
    // the unit of where it stands (LN-1144).
    units::name_bare(&mut diags[bare_at..], &unit_report);
    diags.retain(|d| {
        !(matches!(d.code, "L0311" | "L0602") && one_line.iter().any(|r| r.contains(&d.span)))
    });
    units::apply(&mut program, &unit_report);
    // Every name resolved and every expression typed (LN-320, LN-325),
    // for the checks below; again at the end, once range checks and
    // starting values are in.
    program.typed = typed::analyse(&mut program);
    // A number beside a bit pattern (`flags__bits8 or 16`) is meant as a
    // pattern: L0315, whose help writes it in hex (R61, LN-1344).
    c.diags.extend(literals::beside_bits(&program));
    // A 128-bit whole number where a 64-bit one is needed (L0866,
    // LN-1403).
    c.diags.extend(wide::check(&program));
    // A literal with holes holds its 128-bit numbers' longest forms.
    wide::widen_hole_caps(&mut program);
    // The type errors the VM would stop at every time (R100).
    if certain {
        let found = scalars::check(&program, &program.typed);
        c.diags.splice(certain_at..certain_at, found);
        // LN-590: an array operation's lengths known when compiling.
        c.diags.extend(arrays::check(&program));
        // LN-597, LN-598: a loop that is one array operation.
        c.diags.extend(arrays::lint(&program));
    }
    // Ranges (R22, R98) are checked on the program as the engines will
    // see it; what reaches them is a range check around a stored value
    // that can't be proved in range, wrapped below.
    let errors = diags
        .iter()
        .chain(&c.diags)
        .any(|d| d.severity == Severity::Error);
    let (range_diags, range_report, range_plan) = ranges::check(&program, errors);
    c.diags.extend(range_diags);
    // Information flow (LN-543): written `-- derives` lines against what
    // each result is derived from.
    if !errors {
        c.diags.extend(flow::analyse(&program).1);
    }
    program.ranges = range_report;
    // Avoid cascades: inside a function that already has a syntax error,
    // drop follow-on errors that the syntax error usually causes.
    let syntax_lines: Vec<u32> = diags
        .iter()
        .filter(|d| d.file.is_none())
        .filter(|d| d.code.starts_with("L01") || d.code.starts_with("L02"))
        .map(|d| d.span.line)
        .collect();
    let broken: Vec<(u32, u32)> = program
        .items
        .iter()
        .filter_map(|i| match i {
            ast::Item::Function(f) => Some((f.span.line, f.span.end_line)),
            _ => None,
        })
        .filter(|(a, b)| syntax_lines.iter().any(|l| l >= a && l <= b))
        .collect();
    // A loop whose `restart` was in a statement that didn't parse isn't
    // said never to restart (LN-1463).
    const CASCADE: &[&str] = &[
        "L0307", "L0502", "L0503", "L0504", "L0508", "L0605", "L0860",
    ];
    // An `encoded` or `decoded` left as written (its encoding has errors,
    // or the call does) is reported once, by `bitpack`, not again as an
    // unknown name.
    let inside = |s: span::Span, o: &span::Span| {
        s.file == o.file
            && (s.line, s.col) >= (o.line, o.col)
            && (s.end_line, s.end_col) <= (o.end_line, o.end_col)
    };
    // A `leave` or `restart` of a context that isn't there (L0501) leaves
    // nothing, so what follows it isn't unreachable (LN-1499).
    let lost_lines: Vec<u32> = c
        .diags
        .iter()
        .filter(|d| d.file.is_none() && d.code == "L0501")
        .map(|d| d.span.line)
        .collect();
    let lost: Vec<(u32, u32)> = program
        .items
        .iter()
        .filter_map(|i| match i {
            ast::Item::Function(f) => Some((f.span.line, f.span.end_line)),
            _ => None,
        })
        .filter(|(a, b)| lost_lines.iter().any(|l| l >= a && l <= b))
        .collect();
    diags.extend(c.diags.into_iter().filter(|d| {
        !(d.file.is_none()
            && CASCADE.contains(&d.code)
            && broken
                .iter()
                .any(|(a, b)| d.span.line >= *a && d.span.line <= *b))
            && !(d.file.is_none() && expanded.untouched.iter().any(|o| inside(d.span, o)))
            && !(d.file.is_none()
                && matches!(d.code, "L0502" | "L0503" | "L0504" | "L0508")
                && lost
                    .iter()
                    .any(|(a, b)| d.span.line >= *a && d.span.line <= *b))
    }));
    diags.extend(expanded.diags);
    // LN-620: a float rounded by another method where binary32 is wanted
    // is L0898, which says what to write; the whole number the method
    // gives isn't reported again as a store of the wrong type.
    let narrowed: Vec<span::Span> = diags
        .iter()
        .filter(|d| d.code == "L0898")
        .map(|d| d.span)
        .collect();
    diags.retain(|d| d.code != "L0834" || !narrowed.iter().any(|n| inside(*n, &d.span)));
    // A bare number where a bit pattern is wanted is L0315, which says
    // how to write it, and not L0311 too (R61, LN-1344).
    let decimal: Vec<(Option<String>, span::Span)> = diags
        .iter()
        .filter(|d| d.code == "L0315")
        .map(|d| (d.file.clone(), d.span))
        .collect();
    diags.retain(|d| d.code != "L0311" || !decimal.contains(&(d.file.clone(), d.span)));
    // LN-668: an item renamed on its `use` line has its new name alone in
    // this file, so its old name is not declared here; say what to write.
    for u in &program.uses {
        for (item, alias) in u.items.iter().zip(&u.aliases) {
            let Some(alias) = alias else { continue };
            let unknown = format!("`{}` is not declared", item.text);
            for d in diags.iter_mut().filter(|d| {
                d.code == "L0605" && d.message.to_ascii_lowercase() == unknown.to_ascii_lowercase()
            }) {
                d.message = format!(
                    "`{}` is imported as `{}`, its only name in this file",
                    item.text, alias.text
                );
                d.help = Some(format!(
                    "write `{}`, or import it by its own name (R119, LN-668)",
                    alias.text
                ));
            }
        }
    }
    // LN-292: a number written without a hole (L0250) whose expression
    // has an error of its own is reported by that error alone: its fix
    // comes first.
    let numbers: Vec<span::Span> = diags
        .iter()
        .filter(|d| d.code == "L0250")
        .map(|d| d.span)
        .collect();
    let has_own = |n: &span::Span| {
        diags
            .iter()
            .any(|d| d.code != "L0250" && d.severity == Severity::Error && inside(d.span, n))
    };
    let covered: Vec<span::Span> = numbers.into_iter().filter(|n| has_own(n)).collect();
    diags.retain(|d| d.code != "L0250" || !covered.contains(&d.span));
    diags.sort_by_key(|d| (d.file.clone(), d.span.file, d.span.line, d.span.col));
    // A place read and written by one statement (`x[i] += 2;`) is checked
    // twice; report each problem once.
    diags.dedup_by(|a, b| {
        a.code == b.code && a.file == b.file && a.span == b.span && a.message == b.message
    });
    ranges::apply(&mut program, &range_plan, &unit_report.fixed_stores());
    // LN-590: each array operation becomes the loop it stands for, so
    // the VM and native code run the same loops.
    if !diags.iter().any(|d| d.severity == Severity::Error) {
        arrays::lower(&mut program);
        // LN-1524: an update of a map's key checks that it is there.
        check::guard_map_updates(&mut program);
    }
    // R112: the engines give a variable declared with no value a starting
    // value nobody reads.
    definite::lower(&mut program);
    // Every name resolved and every expression typed, on the program the
    // engines get (LN-320, LN-325).
    program.typed = typed::analyse(&mut program);
    recipe_errors_first(&mut diags);
    (program, diags)
}

/// A recipe's errors come first, and the program's errors that a type it
/// failed to declare would cause (an unknown type, record, or field) are
/// left for after it is fixed (LN-1489).
fn recipe_errors_first(diags: &mut Vec<Diagnostic>) {
    let in_recipe = |d: &Diagnostic| d.file.as_deref().is_some_and(|f| f.ends_with(".recipe"));
    if !diags
        .iter()
        .any(|d| d.severity == Severity::Error && in_recipe(d))
    {
        return;
    }
    diags
        .retain(|d| !(d.file.is_none() && matches!(d.code, "L0409" | "L0805" | "L0807" | "L0811")));
    // A stable sort: each file's in their order.
    diags.sort_by_key(|d| !in_recipe(d));
}

pub fn check_source(source: &str) -> Vec<Diagnostic> {
    front_end(source).1
}

/// Check and run a program on the VM, the engine `lane run` uses (native
/// code is `lane build`'s). Ok holds warnings; Err holds the errors that
/// stopped it.
pub fn run_source(
    source: &str,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    run_program(source, &[], entry, base_dir, out)
}

/// Check and run a program, with its folder's recipes, on the VM.
pub fn run_program(
    source: &str,
    recipes: &[Recipe],
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let (program, diags) = front_end_with(source, recipes);
    run_checked(program, diags, entry, base_dir, out)
}

/// Run a checked program (with its diagnostics) on the VM, unless it has
/// errors.
pub fn run_checked(
    program: ast::Program,
    diags: Vec<Diagnostic>,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let process = process::Process::real(Vec::new());
    run_process(program, diags, entry, base_dir, out, process).map(|(d, _)| d)
}

/// `run_checked` in `process` (its arguments, standard input and error):
/// Ok holds the warnings and the exit status the program set.
pub fn run_process(
    program: ast::Program,
    diags: Vec<Diagnostic>,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
    process: process::Process,
) -> Result<(Vec<Diagnostic>, u8), Vec<Diagnostic>> {
    if diags.iter().any(|d| d.severity == Severity::Error) {
        return Err(diags);
    }
    // A program starts only where a program may start (R37), and ends
    // with its status's exit code (R122), on every engine.
    let mut process = process;
    match start::find(&program, entry) {
        Ok(f) => process.exit_codes = start::exit_codes(&program, f).unwrap_or_default(),
        Err(d) => return Err(vec![d]),
    }
    let ir = ir::lower(&program);
    debug_assert_eq!(ir.validate(), Ok(()));
    match run_ir(&ir, entry, base_dir, out, process) {
        Ok(status) => Ok((diags, status)),
        Err(e) => Err(vec![ranges::audit_remap(&program.ranges, e).at_run_time()]),
    }
}

/// Run the Lane IR on the VM from its main procedure `entry`, in
/// `process` (whose exit codes are its status's): Ok holds the exit
/// status the program set, Err the run-time error that stopped it (not
/// yet marked as one).
pub fn run_ir(
    ir: &ir::Program,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
    process: process::Process,
) -> Result<u8, Diagnostic> {
    let mut machine = vm::Vm::new(ir, base_dir, out);
    machine.process = process;
    machine.run_entry(entry)?;
    Ok(machine.process.exit_status)
}

/// The IR text's header for a loaded program that starts at `entry`
/// (`lane ir`, `lane proof`): its status's exit codes, its files, and
/// the target it was checked for.
pub fn ir_header(loaded: &project::Loaded, entry: &str) -> ir::Header {
    let exit_codes = start::find(&loaded.program, entry)
        .ok()
        .and_then(|f| start::exit_codes(&loaded.program, f));
    ir::Header {
        start: entry.to_string(),
        exit_codes,
        files: loaded
            .sources
            .files
            .iter()
            .map(|f| f.path.clone())
            .collect(),
        target: Some((
            loaded.target.name.clone(),
            loaded.target.system,
            loaded.target.stack_kibibytes,
        )),
    }
}

/// Read an IR file (`lane run --ir`, `lane build --ir`, LN-1129): the
/// program and its header, or the exit code after reporting why not.
pub fn read_ir_file(path: &str) -> Result<ir::Read, ExitCode> {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("cannot read `{path}`: {e}");
            return Err(ExitCode::from(diag::exit::NO_INPUT));
        }
    };
    let fail = |msg: &str| {
        let d = Diagnostic::error("L0270", span::Span::default(), msg.to_string())
            .with_help("write the IR with `lane ir <file.lane> --main <procedure> -o <file.ir>`");
        eprint!("{}", diag::render_human(&d, path, ""));
        Err(ExitCode::from(diag::exit::COMPILE))
    };
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return fail(
            "the file is UTF-16 text (as PowerShell's `>` writes it), and Lane IR text is ASCII",
        );
    }
    // A byte order mark is no part of the text.
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
    let Ok(text) = std::str::from_utf8(bytes) else {
        return fail("the file is not UTF-8 text, and Lane IR text is ASCII");
    };
    ir::read(text).map_err(|d| {
        eprint!(
            "{}",
            diag::render_human(&d, path, &text.replace("\r\n", "\n"))
        );
        ExitCode::from(diag::exit::COMPILE)
    })
}

/// How a run-time error of a program read from IR text is shown: its
/// file and line, from the IR's file table, with no source line (the IR
/// carries none).
pub fn render_from_ir(d: &Diagnostic, header: &ir::Header) -> String {
    let file = header
        .files
        .get(d.span.file as usize)
        .or(header.files.first())
        .map_or("", String::as_str);
    diag::render_human(d, file, "")
}

/// `lane run --ir <file.ir> [-- arguments...]` (LN-1129): run the Lane IR
/// a compiler wrote (`lane ir`, or stage 1) on the VM.
fn run_ir_command(args: &[String]) -> ExitCode {
    let (args, arguments) = match args.iter().position(|a| a == "--") {
        Some(at) => (&args[..at], &args[at + 1..]),
        None => (args, &[][..]),
    };
    let [file] = args else {
        eprintln!("usage: lane run --ir <file.ir> [-- arguments...]: the IR names its main procedure (its `start` line) and keeps the checks it was written with (`lane ir --checks all`)");
        return ExitCode::from(diag::exit::USAGE);
    };
    let read = match read_ir_file(file) {
        Ok(r) => r,
        Err(code) => return code,
    };
    let base = std::path::Path::new(file)
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_default();
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut process = process::Process::real(arguments_bytes(arguments));
    process.exit_codes = read.header.exit_codes.clone().unwrap_or_default();
    let result = run_ir(&read.program, &read.header.start, base, &mut out, process);
    let flushed = std::io::Write::flush(&mut out);
    drop(out);
    if flushed.is_err() {
        return ExitCode::from(diag::exit::WRITE_FAILED);
    }
    match result {
        Ok(status) => ExitCode::from(status),
        Err(e) => {
            let e = e.at_run_time();
            eprint!("{}", render_from_ir(&e, &read.header));
            ExitCode::from(diag::exit::of_failure(&[e]))
        }
    }
}

/// `lane ir <file.lane> --main <procedure>`: the Lane IR every engine
/// runs or compiles, written out (`ir/print.rs`).
/// `--checks needed|all|none` at `args[k]` (LN-1334), or the exit code
/// of its usage message; `none` only where `takes_none` (a command that
/// can refuse to build).
fn checks_or_usage(
    args: &[String],
    k: usize,
    command: &str,
    takes_none: bool,
) -> Result<checks_option::Checks, ExitCode> {
    match checks_option::read(args, k) {
        Some(Ok(checks_option::Checks::None)) if !takes_none => {
            eprintln!("`{command} --checks none`: a proven build is one `lane check --checks none` or `lane build --checks none` makes, refused while a run-time check remains unproven; `{command}` takes `--checks needed` or `--checks all` (LN-1334)");
            Err(ExitCode::from(diag::exit::USAGE))
        }
        Some(Ok(checks)) => Ok(checks),
        Some(Err(message)) => {
            eprintln!("{message}");
            Err(ExitCode::from(diag::exit::USAGE))
        }
        None => Err(usage()),
    }
}

fn ir_command(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut entry = None;
    let mut output = None;
    let mut target = None;
    let mut k = 0;
    while k < args.len() {
        match (args[k].as_str(), args.get(k + 1)) {
            ("--main", Some(e)) => entry = Some(e.clone()),
            ("-o", Some(o)) => output = Some(o.clone()),
            ("--target", Some(t)) => target = Some(t.clone()),
            // `--checks all`: every run-time check kept, as a compiler
            // with no range prover writes the IR (LN-1129, LN-1334).
            ("--checks", _) | ("--keep-checks", _) | ("--audit-checks", _) | ("--proven", _) => {
                match checks_or_usage(args, k, "lane ir", false) {
                    Ok(checks) => checks.apply(),
                    Err(code) => return code,
                }
            }
            (f, _) if file.is_none() && !f.starts_with('-') => {
                file = Some(f.to_string());
                k += 1;
                continue;
            }
            _ => return usage(),
        }
        k += 2;
    }
    let Some(file) = file else {
        return usage();
    };
    let Some(entry) = entry else {
        eprintln!("lane ir needs `--main <procedure>`: no procedure is the main one by its name");
        return ExitCode::from(diag::exit::USAGE);
    };
    let (file, entry) = (&file, &entry);
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let options = project::Options {
        target,
        proven: false,
    };
    let loaded = match project::load_with(std::path::Path::new(file), &source, &options) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    for d in &loaded.diags {
        eprint!("{}", loaded.sources.render(d));
    }
    if loaded.diags.iter().any(|d| d.severity == Severity::Error) {
        return ExitCode::from(diag::exit::COMPILE);
    }
    // `--main check` names the bakery's start `check` (LN-1107).
    let entry = &loaded.entry(Some(entry)).unwrap_or_default();
    if let Err(d) = start::find(&loaded.program, entry) {
        eprint!("{}", loaded.sources.render(&d));
        return ExitCode::from(diag::exit::COMPILE);
    }
    let lowered = ir::lower(&loaded.program);
    let text = ir::print_with(&lowered, &ir_header(&loaded, entry));
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("error: cannot write {path}: {e}");
                return ExitCode::from(diag::exit::CANT_CREATE);
            }
        }
        None => {
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            if out
                .write_all(text.as_bytes())
                .and_then(|()| out.flush())
                .is_err()
            {
                return ExitCode::from(diag::exit::WRITE_FAILED);
            }
        }
    }
    ExitCode::SUCCESS
}

/// `lane run` on a test program (LN-1265): its scenario drives the
/// program with tasks it tests on the VM, in logical time (`tasks::run`).
/// `entry` is the scenario, the bakery's `main` or `--main`'s.
fn run_scenario(
    loaded: project::Loaded,
    entry: Option<&str>,
    base: std::path::PathBuf,
    arguments: &[String],
) -> ExitCode {
    let report = |loaded: &project::Loaded, diags: &[Diagnostic]| {
        for d in diags {
            eprint!("{}", loaded.sources.render(d));
        }
    };
    let failed = loaded.diags.iter().any(|d| d.severity == Severity::Error);
    report(&loaded, &loaded.diags);
    let system = match (&loaded.system, failed) {
        (Some(s), false) => s.clone(),
        _ => return ExitCode::from(diag::exit::COMPILE),
    };
    let Some(entry) = loaded.entry(entry) else {
        eprintln!("{}", no_main_of(&loaded, "lane run"));
        return ExitCode::from(diag::exit::USAGE);
    };
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let process = process::Process::real(arguments_bytes(arguments));
    let result =
        tasks::run::run_scenario(&loaded.program, &system, &entry, base, &mut out, process);
    let flushed = std::io::Write::flush(&mut out);
    drop(out);
    if flushed.is_err() {
        return ExitCode::from(diag::exit::WRITE_FAILED);
    }
    match result {
        Ok(status) => ExitCode::from(status),
        Err(e) => {
            let e = ranges::audit_remap(&loaded.program.ranges, e);
            let e = if e.code == "L0623" || e.code == "L0865" {
                e
            } else {
                e.at_run_time()
            };
            report(&loaded, std::slice::from_ref(&e));
            ExitCode::from(diag::exit::of_failure(&[e]))
        }
    }
}

/// `lane timing <file.lane> [--target <target>] [--checks none]` (section 4.3
/// of the concurrency proposal): each function's WCET, and for a program
/// with tasks each step's WCET against its budget and each task's
/// response time against its deadline (`timing::report`).
fn timing_command(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut target = None;
    let mut proven = false;
    let mut k = 0;
    // The options may come before or after the file.
    while k < args.len() {
        match (args[k].as_str(), args.get(k + 1)) {
            ("--target", Some(t)) => {
                target = Some(t.clone());
                k += 2;
            }
            ("--checks", _) | ("--proven", _) | ("--keep-checks", _) | ("--audit-checks", _) => {
                // `--checks none`: a proven build's timing (LN-1334).
                match checks_or_usage(args, k, "lane timing", true) {
                    Ok(checks) => proven = checks.proven(),
                    Err(code) => return code,
                }
                k += 2;
            }
            (f, _) if file.is_none() && !f.starts_with("--") => {
                file = Some(args[k].clone());
                k += 1;
            }
            _ => return usage(),
        }
    }
    let Some(file) = file else {
        return usage();
    };
    let file = &file;
    let source = match std::fs::read_to_string(file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let loaded = match project::load(std::path::Path::new(file), &source) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let errors: Vec<&Diagnostic> = loaded
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    // A test program's timing is the program's it tests (LN-1265).
    if let Some(tested) = &loaded.tests {
        eprintln!("lane timing: `{file}` is a test program: time the program it tests, `{tested}`, by its own file");
        return ExitCode::from(diag::exit::USAGE);
    }
    if !errors.is_empty() || (loaded.has_tasks && loaded.system.is_none()) {
        for d in &errors {
            eprint!("{}", loaded.sources.render(d));
        }
        return ExitCode::from(diag::exit::COMPILE);
    }
    let model =
        match timing::report::model(loaded.bakery.as_ref().map(|(b, _)| &**b), target.as_deref()) {
            Ok(m) => m,
            Err(e) => {
                eprintln!("lane timing: {e}");
                return ExitCode::from(diag::exit::USAGE);
            }
        };
    let (text, diags) = timing::report::analyse(&loaded, &model, proven);
    print!("{text}");
    for d in &diags {
        eprint!("{}", loaded.sources.render(d));
    }
    if diags.iter().any(|d| d.severity == Severity::Error) {
        ExitCode::from(diag::exit::COMPILE)
    } else {
        ExitCode::SUCCESS
    }
}

/// The program's arguments as the bytes the system gave.
fn arguments_bytes(arguments: &[String]) -> Vec<Vec<u8>> {
    arguments.iter().map(|a| a.as_bytes().to_vec()).collect()
}

/// The error when a command has no main procedure: none on the command
/// line, and no bakery `program` block for the file (R45, K10).
pub fn no_main(command: &str) -> String {
    format!("{command} needs a main procedure: write `--main <procedure>`, or give the program a block in the bakery, `program head {{` with `main: head__head_status,` (no procedure is the main one by its name)")
}

/// `no_main`, for a program whose bakery block names starts but no `main`
/// (LN-1107): it lists them.
pub fn no_main_of(loaded: &project::Loaded, command: &str) -> String {
    if loaded.starts.is_empty() {
        return no_main(command);
    }
    let name = loaded.name.as_deref().unwrap_or("?");
    format!(
        "{command} needs a main procedure: program `{name}` has no `main` in the bakery, so name one of its starts, {}, or a procedure, `--main <procedure>`",
        loaded.starts_shown()
    )
}

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  lane check <file.lane>... [--format human|json] [--target <target>] [--checks needed|all|none [--main <procedure>]]\n  lane run <file.lane> [--main <procedure>] [--target <target>] [--checks needed|all] [-- arguments...]\n  lane run --ir <file.ir> [-- arguments...]\n  lane debug --dap\n  lane build <file.lane> [--main <procedure>] [--target <target>] [-o out] [--checks needed|all|none] [--debug-info[=embedded]] [--real-time]\n  lane build --ir <file.ir> [--target <system>] [-o out] [--debug-info[=embedded]]\n  lane timing <file.lane> [--target <target>] [--checks needed|all|none]\n  lane test [<file.lane> | <folder>]...\n  lane fetch [<folder>]\n  lane ir <file.lane> --main <procedure> [--target <target>] [-o <file.ir>] [--checks needed|all]\n  lane syntax <file.lane>   (the syntax tree, for stage 1)\n  lane units <file.lane>\n  lane floats <file.lane>\n  lane ranges <file.lane>\n  lane flow <file.lane>\n  lane proof <file.lane> --main <procedure> [-o <file.proof>] [--check <file.proof>]\n  lane taste <file.lane> --main <procedure> [--save <file.taste>]   (coverage)\n  lane explain <CODE> | --list\n  lane preheat\n  lane help        (start here: explains everything)"
    );
    ExitCode::from(diag::exit::USAGE)
}

/// The stack the compiler works on (LN-351, LN-754). The nesting limit
/// (`limits::MAX_NESTING`, L0120) and the chain bound (`limits::MAX_CHAIN`,
/// L0121) bound how deeply every pass recurses, up to the bakery's
/// ceilings; this holds the deepest program they allow with room to spare,
/// on a thread of its own rather than the main thread's (1 MiB on Windows,
/// 8 MiB on Linux). Only touched pages are committed: the rest is address
/// space reserved, not memory.
///
/// What the ceilings need, measured on Windows x86-64. A chain (`a + b +
/// ...`) costs no recursion: every pass reads one in a loop (LN-758), so
/// 100,000 operators (`limits::OPERATORS_CEILING`) need under 256 KiB in
/// both builds, run or built. Nesting still recurses, once per level, in
/// the parser and, for calls, the passes: 4096 levels
/// (`limits::NESTING_CEILING`) of parentheses or calls need under 32 MiB
/// in a release build and 80 MiB (parentheses) to 128 MiB (calls) in a
/// debug build (no inlining, every local in a slot of its own; LN-835). So
/// a release build gets 64 MiB and a debug build (`cargo test`) 256 MiB.
///
/// How others do it: rustc grows its stack as it goes (the `stacker`
/// crate), Clang moves to a new thread when its stack runs low
/// (`runWithSufficientStackSpace`), and Go grows every goroutine's stack.
/// Stage 0 has no dependencies, so it reserves a fixed stack instead. The
/// self-hosted compiler has no recursion (R5): its passes read a chain in
/// a loop, with explicit work stacks the limits bound.
#[cfg_attr(target_os = "wasi", allow(dead_code))]
const COMPILER_STACK: usize = if cfg!(debug_assertions) {
    256 << 20
} else {
    64 << 20
};

/// Under WASI (`wasm32-wasip1`, the playground) there are no threads: the
/// stack is the module's own, sized when linking
/// (`tools/playground/README.md`).
#[cfg(target_os = "wasi")]
fn main() -> ExitCode {
    command()
}

#[cfg(not(target_os = "wasi"))]
fn main() -> ExitCode {
    let worker = std::thread::Builder::new()
        .name("lane".into())
        .stack_size(COMPILER_STACK)
        .spawn(command);
    match worker.map(|w| w.join()) {
        Ok(Ok(code)) => code,
        // A panic is a bug in the compiler; Rust has already printed it.
        _ => {
            eprintln!("error: internal compiler error: please report it");
            ExitCode::from(diag::exit::INTERNAL)
        }
    }
}

fn command() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return usage();
    };
    // K10: the entry point is the main procedure, named with `--main`.
    let own = args.iter().take_while(|a| *a != "--");
    if own.into_iter().any(|a| a == "--start") {
        eprintln!(
            "`--start` is now `--main` (K10): `lane run day01.lane --main solve` runs from the main procedure `solve`"
        );
        return ExitCode::from(diag::exit::USAGE);
    }
    match cmd.as_str() {
        "help" | "--help" | "-h" => {
            print!("{}", help::HELP);
            ExitCode::SUCCESS
        }
        "preheat" => help::preheat(),
        "explain" => {
            let Some(code) = args.get(1) else {
                return usage();
            };
            if code == "--list" {
                print!("{}", diag::list());
                return ExitCode::SUCCESS;
            }
            match diag::explain(code)
                .or_else(|| diag::normalized(code).and_then(|c| diag::explain(&c)))
            {
                Some(text) => {
                    print!("{text}");
                    ExitCode::SUCCESS
                }
                None => {
                    // The codes near it, and where the rest are (LN-1498).
                    eprintln!("unknown error code `{code}`{}", diag::near(code));
                    eprintln!("`lane explain --list` lists every code with its title");
                    ExitCode::from(diag::exit::USAGE)
                }
            }
        }
        "run" if args.get(1).is_some_and(|a| a == "--ir") => run_ir_command(&args[2..]),
        "debug" => debug::command(&args[1..]),
        "run" => {
            let Some(file) = args.get(1) else {
                return usage();
            };
            let mut entry = None;
            // Everything after `--` is the program's own arguments.
            let (args, arguments) = match args.iter().position(|a| a == "--") {
                Some(at) => (&args[..at], &args[at + 1..]),
                None => (&args[..], &[][..]),
            };
            let mut target = None;
            let mut k = 2;
            while k < args.len() {
                match (args[k].as_str(), args.get(k + 1).map(String::as_str)) {
                    ("--main", Some(e)) => entry = Some(e.to_string()),
                    ("--target", Some(t)) => target = Some(t.to_string()),
                    // `--checks all`: every check kept, whatever the
                    // ranges prove, and one they proved that fails is a
                    // bug in `lane` (L1090, LN-1334).
                    ("--checks", _)
                    | ("--keep-checks", _)
                    | ("--audit-checks", _)
                    | ("--proven", _) => match checks_or_usage(args, k, "lane run", false) {
                        Ok(checks) => checks.apply(),
                        Err(code) => return code,
                    },
                    _ => return usage(),
                }
                k += 2;
            }
            // `--target wasi-wasm32`, or a bakery block whose `system` is:
            // the module, run under a WASI engine (LN-2031).
            if let Some(t) = target.as_deref().filter(|t| wasm::is_target(file, t)) {
                return wasm::run::run_command(file, entry.as_deref(), t, arguments);
            }
            let source = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot read `{file}`: {e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let base = std::path::Path::new(file)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default();
            let options = project::Options {
                target,
                proven: false,
            };
            let loaded = match project::load_with(std::path::Path::new(file), &source, &options) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(e.exit_code());
                }
            };
            // LN-1265: a test program's scenario drives the program with
            // tasks it tests, in logical time (section 7.2 of the
            // concurrency proposal); a program with tasks has no main of
            // its own.
            if loaded.tests.is_some() {
                return run_scenario(loaded, entry.as_deref(), base, arguments);
            }
            if loaded.has_tasks && entry.is_none() {
                for d in &loaded.diags {
                    eprint!("{}", loaded.sources.render(d));
                }
                let name = loaded.name.as_deref().unwrap_or("?");
                eprintln!("lane run: program `{name}` has tasks, and no main: its steps run in logical time when a test program drives them. Declare one in the bakery, `program {name}_test {{` with `tests: {name},` and `main: <scenario>,`, and run that (LN-1265)");
                return ExitCode::from(diag::exit::USAGE);
            }
            // R45: the main procedure is the bakery's for this program,
            // unless `--main` names another.
            let Some(entry) = loaded.entry(entry.as_deref()) else {
                eprintln!("{}", no_main_of(&loaded, "lane run"));
                return ExitCode::from(diag::exit::USAGE);
            };
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            let process = process::Process::real(arguments_bytes(arguments));
            let result = run_process(
                loaded.program,
                loaded.diags,
                &entry,
                base,
                &mut out,
                process,
            );
            // What is still buffered is written now: if it can't be, the
            // program failed to write, whatever else happened (LN-361), as
            // a native program's last flush fails.
            let flushed = std::io::Write::flush(&mut out);
            drop(out);
            if flushed.is_err() {
                return ExitCode::from(diag::exit::WRITE_FAILED);
            }
            let (diags, code) = match result {
                Ok((w, status)) => (w, ExitCode::from(status)),
                Err(e) => {
                    let status = diag::exit::of_failure(&e);
                    (e, ExitCode::from(status))
                }
            };
            for d in &diags {
                eprint!("{}", loaded.sources.render(d));
            }
            code
        }
        "check" => {
            let mut json = false;
            let mut proven = false;
            let mut entry: Option<String> = None;
            let mut target: Option<String> = None;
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
                    "--checks" | "--proven" | "--keep-checks" | "--audit-checks" => {
                        // `--checks none`: compile it as a proven build
                        // would (R115, LN-1334); `all` checks as `needed`
                        // does, since nothing is built or run.
                        match checks_or_usage(&args, i, "lane check", true) {
                            Ok(checks) => proven = checks.proven(),
                            Err(code) => return code,
                        }
                        i += 1;
                    }
                    "--main" => {
                        let Some(e) = args.get(i + 1) else {
                            return usage();
                        };
                        entry = Some(e.clone());
                        i += 1;
                    }
                    "--target" => {
                        let Some(t) = args.get(i + 1) else {
                            return usage();
                        };
                        target = Some(t.clone());
                        i += 1;
                    }
                    f => files.push(f.to_string()),
                }
                i += 1;
            }
            if files.is_empty() {
                return usage();
            }
            let options = project::Options { target, proven };
            let mut all: Vec<(String, Diagnostic)> = Vec::new();
            let mut failed = false;
            for f in &files {
                let source = match std::fs::read_to_string(f) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("cannot read `{f}`: {e}");
                        return ExitCode::from(diag::exit::NO_INPUT);
                    }
                };
                let mut loaded =
                    match project::load_with(std::path::Path::new(f), &source, &options) {
                        Ok(l) => l,
                        Err(e) => {
                            eprintln!("{e}");
                            return ExitCode::from(e.exit_code());
                        }
                    };
                // R45: the main procedure is the bakery's for this program,
                // unless `--main` names another.
                let start = loaded.entry(entry.as_deref());
                // LN-1310: a program with tasks has no main; its steps'
                // WCET bounds need no timing model, so `lane check` reports
                // a step with none (L0875), an error in a proven build.
                if loaded.system.is_some() && entry.is_none() {
                    let found = timing::report::unbounded_steps(&loaded, proven);
                    loaded.diags.extend(found);
                }
                if proven && start.is_none() && !loaded.has_tasks {
                    eprintln!(
                        "{}: a proven build compiles what the program's main procedure reaches",
                        no_main("lane check --checks none")
                    );
                    return ExitCode::from(diag::exit::USAGE);
                }
                // R115: compile it as a proven build would, and report
                // every run-time check that remains unproven (L0853).
                let clean = !loaded.diags.iter().any(|d| d.severity == Severity::Error);
                // LN-1330: nothing calls the main procedure `--main` names
                // (the bakery's starts are checked when the program loads).
                if let (true, Some(_), Some(start)) = (clean, &entry, &start) {
                    let calls: Vec<Diagnostic> = start::calls_to(&loaded.program, start)
                        .into_iter()
                        .filter(|d| {
                            !loaded
                                .diags
                                .iter()
                                .any(|e| e.code == d.code && e.span == d.span)
                        })
                        .collect();
                    loaded.diags.extend(calls);
                }
                let clean = !loaded.diags.iter().any(|d| d.severity == Severity::Error);
                if let (true, true, Some(entry)) = (proven, clean, &start) {
                    match native::codegen::build_files_for(
                        &native::proven_program(&loaded.program),
                        entry,
                        loaded.sources.file_table(),
                        loaded.target.system,
                    ) {
                        Ok(built) => {
                            if let Some((diags, summary)) =
                                native::certify_output(&built, &loaded.program, entry)
                            {
                                loaded.diags.extend(diags);
                                if !json {
                                    eprintln!("{f}: proven build refused: {summary}");
                                }
                            }
                        }
                        Err(d) => loaded.diags.push(d),
                    }
                }
                for d in loaded.diags {
                    if d.severity == Severity::Error {
                        failed = true;
                    }
                    if !json {
                        eprint!("{}", loaded.sources.render(&d));
                    }
                    let shown = loaded.sources.file_of(&d).0.to_string();
                    all.push((shown, d));
                }
            }
            if json {
                println!("{}", diag::render_json(&all));
            } else {
                let errors = all
                    .iter()
                    .filter(|(_, d)| d.severity == Severity::Error)
                    .count();
                let warnings = all.len() - errors;
                eprintln!(
                    "{} file(s) checked: {errors} error(s), {warnings} warning(s)",
                    files.len()
                );
            }
            if failed {
                ExitCode::from(diag::exit::COMPILE)
            } else {
                ExitCode::SUCCESS
            }
        }
        "build" => native::build_command(&args[1..]),
        "header" => native::library::header_command(&args[1..]),
        "timing" => timing_command(&args[1..]),
        "test" => testrun::command(&args[1..]),
        "fetch" => fetch::command(&args[1..]),
        "import" => devices::import_command(&args[1..]),
        "ir" => ir_command(&args[1..]),
        "syntax" => syntax::command(&args[1..]),
        "fpga" => fpga::command(&args[1..]),
        "taste" => taster::command(&args[1..]),
        "native-selftest" => native::selftest_command(&args[1..]),
        "keywords" => lexer::keywords_command(&args[1..]),
        "units" => {
            // The units the recipes declare, and every deliberate conversion
            // (`to_count`) in the program.
            let [_, file] = args.as_slice() else {
                return usage();
            };
            let source = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot read `{file}`: {e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            print!("{}", units::listing(&loaded.program, file));
            let errors: Vec<&Diagnostic> = loaded
                .diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .collect();
            for d in &errors {
                eprint!("{}", loaded.sources.render(d));
            }
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(diag::exit::COMPILE)
            }
        }
        "floats" => {
            // Every float literal that isn't exact in binary, with the
            // float it names (LN-624).
            let [_, file] = args.as_slice() else {
                return usage();
            };
            let source = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot read `{file}`: {e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let errors: Vec<&Diagnostic> = loaded
                .diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .collect();
            if errors.is_empty() {
                print!("{}", floats::listing(&loaded.program, file));
                return ExitCode::SUCCESS;
            }
            for d in &errors {
                eprint!("{}", loaded.sources.render(d));
            }
            ExitCode::from(diag::exit::COMPILE)
        }
        "flow" => flow::command(&args[1..]),
        "proof" => proofcheck::command(&args[1..]),
        "ranges" => {
            // Every whole number's range, declared or calculated, and every
            // run-time range check, kept or omitted (R22, R98, R100).
            let [_, file] = args.as_slice() else {
                return usage();
            };
            let source = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot read `{file}`: {e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(diag::exit::NO_INPUT);
                }
            };
            let file_of = |s: span::Span| {
                loaded
                    .sources
                    .files
                    .get(s.file as usize)
                    .map_or(file.clone(), |f| f.path.clone())
            };
            print!("{}", ranges::listing(&loaded.program.ranges, &file_of));
            let errors: Vec<&Diagnostic> = loaded
                .diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .collect();
            for d in &errors {
                eprint!("{}", loaded.sources.render(d));
            }
            if errors.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(diag::exit::COMPILE)
            }
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::check_source;
    use crate::diag::Diagnostic;

    // Runnable programs, shared with the native back end's differential
    // tests (`native/mod.rs`), which run each on the VM and natively.
    pub(crate) const CONTEXTS_GUARDS_AND_CALLS: &str = r#"
function sum_to__count_i(limit__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable total__count_i range ? := 0;
    variable index__count_i range ? := 1__count_i;
    start loop_sum {
        leave loop_sum if index__count_i > limit__count_i;
        total__count_i := total__count_i + index__count_i;
        index__count_i := index__count_i + 1__count_i;
        restart loop_sum;
    } end loop_sum;
    return total__count_i;
} end sum_to__count_i;

constant SUM_UP_TO__COUNT_I := 10__count_i;
constant DOUBLING__COUNT_I := 2__count_i;
constant FILL__COUNT_I := 7__count_i;
constant LAST_COLUMN__COUNT_I := 2__count_i;
constant MARK__COUNT_I := 9__count_i;
constant DIVIDEND__COUNT_I := -7__count_i;
constant DIVISOR__COUNT_I := 3__count_i;
constant HALVING__COUNT_I := 2__count_i;

function double__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return value__count_i * DOUBLING__COUNT_I;
} end double__count_i;

procedure main(void) {
    variable result__count_i range ? := sum_to__count_i(SUM_UP_TO__COUNT_I);
    variable grid__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := FILL__COUNT_I };
    variable name__text[8__count_i] := "lane";
    result__count_i := double__count_i(result__count_i);
    write_output("{result__count_i}\n");
    grid__count_i[x: first + 1__count_i][y: first + LAST_COLUMN__COUNT_I] := MARK__COUNT_I;
    start context_written_50 {
        constant SHOWN_50__COUNT_I := grid__count_i[x: first + 1__count_i][y: first + LAST_COLUMN__COUNT_I] + grid__count_i[x: first][y: first];
        write_output("{SHOWN_50__COUNT_I}");
        leave context_written_50;
    } end context_written_50;
    write_output("\n");
    start context_written_51 {
        constant SHOWN_51__COUNT_I := DIVIDEND__COUNT_I mod DIVISOR__COUNT_I;
        write_output("{SHOWN_51__COUNT_I}");
        leave context_written_51;
    } end context_written_51;
    write_output("\n");
    start context_written_52 {
        constant SHOWN_52__COUNT_I := (DIVIDEND__COUNT_I / HALVING__COUNT_I).round_toward_zero();
        write_output("{SHOWN_52__COUNT_I}");
        leave context_written_52;
    } end context_written_52;
    write_output("\n");
    write_output("{name__text}\n");
    return;
} end main;
"#;

    pub(crate) const CHECK_BOUNDS: &str = "procedure main(void) {\n    variable a__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := SIZE__COUNT_I };\n    write_output(\"{a__count_i[first + a__count_i[first]]}\");\n    write_output(\"\\n\");\n    return;\n} end main;\nconstant SIZE__COUNT_I := 2__count_i;\n";

    pub(crate) const CHECK_DIVIDE: &str = "constant DIVIDEND__COUNT_I := 7__count_i;\nconstant DIVISOR__COUNT_I := 3__count_i;\nconstant HALVING__COUNT_I := 2__count_i;\nprocedure main(void) {\n    start context_written_53 {\n        constant SHOWN_53__COUNT_I := (DIVIDEND__COUNT_I / HALVING__COUNT_I).round_toward_zero();\n        write_output(\"{SHOWN_53__COUNT_I}\");\n        leave context_written_53;\n    } end context_written_53;\n    write_output(\"\\n\");\n    start context_written_54 {\n        constant SHOWN_54__COUNT_I := DIVIDEND__COUNT_I rem DIVISOR__COUNT_I;\n        write_output(\"{SHOWN_54__COUNT_I}\");\n        leave context_written_54;\n    } end context_written_54;\n    write_output(\"\\n\");\n    start context_written_55 {\n        constant SHOWN_55__COUNT_I := -DIVIDEND__COUNT_I rem DIVISOR__COUNT_I;\n        write_output(\"{SHOWN_55__COUNT_I}\");\n        leave context_written_55;\n    } end context_written_55;\n    write_output(\"\\n\");\n    start context_written_56 {\n        constant SHOWN_56__COUNT_I := DIVIDEND__COUNT_I mod DIVISOR__COUNT_I;\n        write_output(\"{SHOWN_56__COUNT_I}\");\n        leave context_written_56;\n    } end context_written_56;\n    write_output(\"\\n\");\n    start context_written_57 {\n        constant SHOWN_57__COUNT_I := -DIVIDEND__COUNT_I mod DIVISOR__COUNT_I;\n        write_output(\"{SHOWN_57__COUNT_I}\");\n        leave context_written_57;\n    } end context_written_57;\n    write_output(\"\\n\");\n    return;\n} end main;\n";

    pub(crate) const CHECK_ZERO: &str = "procedure main(void) {\n    variable z__count_i range 0 .. 9__count_i := 0;\n    constant SHOWN_60__COUNT_I := (DIVIDEND__COUNT_I / z__count_i).round_toward_zero();\n    write_output(\"{SHOWN_60__COUNT_I}\");\n    return;\n} end main;\nconstant DIVIDEND__COUNT_I := 7__count_i;\n";

    pub(crate) const CHECK_ORDERED: &str = "constant START__COUNT_I := 5__count_i;
constant LOW_BAR__COUNT_I := 3__count_i;
constant HIGH_BAR__COUNT_I := 4__count_i;
constant SIZE__COUNT_I := 2__count_i;
constant ARM_A2__COUNT_I := 2__count_i;
constant ARM_A3__COUNT_I := 3__count_i;
constant ARM_B1__COUNT_I := 4__count_i;
constant ARM_B2__COUNT_I := 5__count_i;
constant ARM_B3__COUNT_I := 6__count_i;
procedure main(void) {
    variable n__count_i range 0 .. 9__count_i := START__COUNT_I;
    variable a__count_i[SIZE__COUNT_I] range 0 .. 9__count_i := { all := 0 };
    variable i__count_i range 0 .. 9__count_i := SIZE__COUNT_I;
    start context_a if n__count_i > HIGH_BAR__COUNT_I {
        write_output(\"1\\n\");
        leave context_a;
    } else if n__count_i > LOW_BAR__COUNT_I {
        write_output(\"{ARM_A2__COUNT_I}\\n\");
        leave context_a;
    } else {
        write_output(\"{ARM_A3__COUNT_I}\\n\");
        leave context_a;
    } end context_a;
    start context_b if i__count_i >= SIZE__COUNT_I {
        write_output(\"{ARM_B1__COUNT_I}\\n\");
        leave context_b;
    } else if a__count_i[first + i__count_i] == 0 {
        write_output(\"{ARM_B2__COUNT_I}\\n\");
        leave context_b;
    } else {
        write_output(\"{ARM_B3__COUNT_I}\\n\");
        leave context_b;
    } end context_b;
    return;
} end main;
";

    pub(crate) const IF_AND_WHILE: &str = r#"
constant START__COUNT_I := 12__count_i;
constant LIMIT__COUNT_I := 10__count_i;
constant TARGET__COUNT_I := 5__count_i;
constant STEP__COUNT_I := 2__count_i;
constant NEVER_SHOWN__COUNT_I := 999__count_i;

procedure main(void) {
    variable count__count_i range 0 .. 100__count_i := START__COUNT_I;
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start context_clamp if count__count_i > LIMIT__COUNT_I {
        count__count_i := LIMIT__COUNT_I;
        leave context_clamp;
    } else {
        // already within the limit
        leave context_clamp;
    } end context_clamp;
    write_output("{count__count_i}\n");
    start loop_add if total__count_i < TARGET__COUNT_I {
        total__count_i := total__count_i + STEP__COUNT_I;
        restart loop_add;
    } else {
        // reached the target
        leave loop_add;
    } end loop_add;
    write_output("{total__count_i}\n");
    start context_skipped if total__count_i > LIMIT__COUNT_I {
        write_output("{NEVER_SHOWN__COUNT_I}\n");
        leave context_skipped;
    } else {
        // not past the limit
        leave context_skipped;
    } end context_skipped;
    return;
} end main;
"#;

    pub(crate) const ARMS_FLAGS_AND_CONTRACTS: &str = r#"
function sign_of__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- ensures (sign_of__count_i >= -1__count_i) and (sign_of__count_i <= 1__count_i);
{
    start context_pick if value__count_i > 0 {
        return 1__count_i;
    } else if value__count_i < 0 {
        return -1__count_i;
    } else {
        return 0;
    } end context_pick;
} end sign_of__count_i;

function half__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires (value__count_i mod HALVING__COUNT_I) == 0;
{
    return (value__count_i / HALVING__COUNT_I).round_toward_zero();
} end half__count_i;

procedure main(void) {
    variable seen__flag := false;
    write_output("{sign_of__count_i(NEGATIVE_PROBE__COUNT_I)}");
    write_output("\n");
    start context_mark if sign_of__count_i(POSITIVE_PROBE__COUNT_I) == 1__count_i {
        seen__flag := true;
        leave context_mark;
    } else {
        // not positive: leave the flag unset
        leave context_mark;
    } end context_mark;
    start context_shown_76 if seen__flag {
        write_output("true\n");
        leave context_shown_76;
    } else {
        write_output("false\n");
        leave context_shown_76;
    } end context_shown_76;
    write_output("{half__count_i(EVEN_PROBE__COUNT_I)}");
    write_output("\n");
    write_output("{half__count_i(ODD_PROBE__COUNT_I)}");
    write_output("\n");
    return;
} end main;

constant HALVING__COUNT_I := 2__count_i;
constant NEGATIVE_PROBE__COUNT_I := -5__count_i;
constant POSITIVE_PROBE__COUNT_I := 3__count_i;
constant EVEN_PROBE__COUNT_I := 8__count_i;
constant ODD_PROBE__COUNT_I := 7__count_i;
"#;

    pub(crate) const INCREMENTS: &str = "procedure main(void) {\n    variable n__count_i range ? := 1__count_i;\n    n__count_i := n__count_i + 1__count_i;\n    n__count_i := n__count_i + 1__count_i;\n    n__count_i := n__count_i - 1__count_i;\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n";

    pub(crate) const COMPOUND_ASSIGNMENT: &str = "constant START__COUNT_I := 10__count_i;\nconstant GAIN__COUNT_I := 5__count_i;\nconstant LOSS__COUNT_I := 2__count_i;\nprocedure main(void) {\n    variable n__count_i range ? := START__COUNT_I;\n    n__count_i := n__count_i + GAIN__COUNT_I;\n    n__count_i := n__count_i - (LOSS__COUNT_I + 1__count_i);\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n";

    pub(crate) const LENGTH_AND_SIZE: &str = "procedure main(void) {\n    variable name__text[8__count_i] := \"lane\";\n    variable grid__count_i[x: 3__count_i][y: 5__count_i] range ? := { all := 0 };\n    write_output(\"{name__text.capacity()}\");\n    write_output(\"\\n\");\n    write_output(\"{name__text.used()}\");\n    write_output(\"\\n\");\n    write_output(\"{grid__count_i.x.capacity()}\");\n    write_output(\"\\n\");\n    write_output(\"{grid__count_i.y.capacity()}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";

    /// Writes a bit pattern as `0x` and `digits` hex digits, and a line
    /// break: a bit pattern has no default format in a hole (LN-253).
    macro_rules! hex_helper {
        () => {
            r#"
constant HEX_DIGITS__TEXT := "0123456789abcdef";
constant NIBBLE_BITS__COUNT_I := 4__count_i;
constant LOW_NIBBLE__BITS64 := 0x0000_0000_0000_000f;
constant DIGITS8__COUNT_I := 2__count_i;
constant DIGITS16__COUNT_I := 4__count_i;
constant DIGITS32__COUNT_I := 8__count_i;
constant DIGITS64__COUNT_I := 16__count_i;
procedure write_hex(value__bits64, digits__count_i range 1__count_i .. 16__count_i) {
    write_hex_digits(value__bits64, digits__count_i);
    write_output("\n");
    return;
} end write_hex;
procedure write_hex_digits(value__bits64, digits__count_i range 1__count_i .. 16__count_i) {
    write_output("0x");
    start loop_digit if loop_digit.restarts() < digits__count_i {
        constant SHIFT__COUNT_I := ((digits__count_i - 1__count_i) - loop_digit.restarts()) * NIBBLE_BITS__COUNT_I;
        constant DIGIT__COUNT_I := to_count((value__bits64 >> SHIFT__COUNT_I) and LOW_NIBBLE__BITS64);
        write_output(HEX_DIGITS__TEXT[first + DIGIT__COUNT_I]);
        restart loop_digit;
    } end loop_digit;
    return;
} end write_hex_digits;
"#
        };
    }
    pub(crate) use hex_helper;

    pub(crate) const BIT_PATTERNS: &str = concat!(
        r#"
constant ALL_ONES__BITS32 := 0xffff_ffff;
constant LOW_NIBBLE__BITS32 := 0x0000_000f;
constant SAMPLE__COUNT_I := 200__count_i;
constant NIBBLE_WIDTH__COUNT_I := 4__count_i;
constant ROTATE_LEFT__COUNT_I := 30__count_i;
constant ROTATE_RIGHT__COUNT_I := 2__count_i;
constant ALTERNATE_BYTES__BITS32 := 0x00ff_00ff;
constant BIT_FOUR__BITS32 := 0x10;
constant DOUBLER__BITS8 := 0x02;
constant DIVIDEND__COUNT_I := 17__count_i;
constant DIVISOR__COUNT_I := 5__count_i;

procedure main(void) {
    variable a__bits32 := ALL_ONES__BITS32;
    variable b__bits32 := LOW_NIBBLE__BITS32;
    variable c__bits8 := to_bits8(SAMPLE__COUNT_I);
    write_hex(to_bits64(to_count(a__bits32 +% 0x0000_0001)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(b__bits32 << NIBBLE_WIDTH__COUNT_I)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(b__bits32 <<% ROTATE_LEFT__COUNT_I)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(b__bits32 >>% ROTATE_RIGHT__COUNT_I)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count((a__bits32 xor b__bits32) and ALTERNATE_BYTES__BITS32)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(not b__bits32)), DIGITS32__COUNT_I);
    write_output("{to_count(BIT_FOUR__BITS32 +% b__bits32)}");
    write_output("\n");
    write_hex(to_bits64(to_count(c__bits8 *% DOUBLER__BITS8)), DIGITS8__COUNT_I);
    start context_written_58 {
        constant SHOWN_58__COUNT_I := DIVIDEND__COUNT_I mod DIVISOR__COUNT_I;
        write_output("{SHOWN_58__COUNT_I}");
        leave context_written_58;
    } end context_written_58;
    write_output("\n");
    return;
} end main;
"#,
        hex_helper!()
    );

    pub(crate) const BITS_PLUS: &str = "procedure main(void) {\n    variable a__bits32 := 0x1;\n    write_output(a__bits32 + 0x1);\n    return;\n} end main;\n";

    pub(crate) const BITS_SHIFT: &str = concat!(
        "constant HIGH_AND_LOW__BITS32 := 0x8000_0001;
constant WORD_WIDTH__COUNT_I := 32__count_i;
constant OVERSHIFT__COUNT_I := 40__count_i;
procedure main(void) {
    variable a__bits32 := HIGH_AND_LOW__BITS32;
    write_hex(to_bits64(to_count(a__bits32 << WORD_WIDTH__COUNT_I)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(a__bits32 >> OVERSHIFT__COUNT_I)), DIGITS32__COUNT_I);
    write_hex(to_bits64(to_count(a__bits32 <<% (WORD_WIDTH__COUNT_I + 1__count_i))), DIGITS32__COUNT_I);
    return;
} end main;
",
        hex_helper!()
    );

    pub(crate) const ARRAY_RESULTS: &str = "constant LENGTH__COUNT_I := 3__count_i;
constant DOUBLING__COUNT_I := 2__count_i;
constant STARTING_VALUES__COUNT_I[3__count_i] := {
    1__count_i,
    2__count_i,
    3__count_i,
};
function double_all__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires values__count_i.capacity() == LENGTH__COUNT_I;
{
    variable out__count_i[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := values__count_i;
    variable i__count_i range ? := 0;
    start loop_each if i__count_i < LENGTH__COUNT_I {
        out__count_i[first + i__count_i] := values__count_i[first + i__count_i] * DOUBLING__COUNT_I;
        i__count_i := i__count_i + 1__count_i;
        restart loop_each;
    } end loop_each;
    return out__count_i;
} end double_all__count_i;
procedure main(void) {
    variable v__count_i[3__count_i] range ? := STARTING_VALUES__COUNT_I;
    variable w__count_i[3__count_i] range ? := double_all__count_i(double_all__count_i(v__count_i));
    v__count_i := double_all__count_i(v__count_i);
    write_output(\"{{\");
    start loop_shown_160 for shown_160__count_i in w__count_i {
        start context_shown_162 if loop_shown_160.restarts() > 0 {
            write_output(\", \");
            leave context_shown_162;
        } end context_shown_162;
        write_output(\"{shown_160__count_i}\");
        restart loop_shown_160;
    } end loop_shown_160;
    write_output(\"}}\");
    write_output(\"\\n\");
    return;
} end main;
";

    pub(crate) const ARRAY_COPY: &str = "constant FILL__COUNT_I := 7__count_i;
procedure main(void) {
    variable a__count_i[3__count_i] range ? := { all := FILL__COUNT_I };
    variable b__count_i[3__count_i] range ? := { all := 0 };
    b__count_i := a__count_i;
    write_output(\"{{\");
    start loop_shown_172 for shown_172__count_i in b__count_i {
        start context_shown_174 if loop_shown_172.restarts() > 0 {
            write_output(\", \");
            leave context_shown_174;
        } end context_shown_174;
        write_output(\"{shown_172__count_i}\");
        restart loop_shown_172;
    } end loop_shown_172;
    write_output(\"}}\");
    write_output(\"\\n\");
    return;
} end main;
";

    pub(crate) const ARRAY_PARAMETERS: &str = r#"
function total__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for value__count_i in values__count_i {
        sum__count_i := sum__count_i + value__count_i;
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end total__count_i;

function first_of_three__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i
-- requires values__count_i.capacity() == EXPECTED_LENGTH__COUNT_I;
{
    return values__count_i[first];
} end first_of_three__count_i;

procedure main(void) {
    variable short__count_i[2__count_i] range ? := { all := SHORT_FILL__COUNT_I };
    variable long__count_i[4__count_i] range ? := { all := 1__count_i };
    write_output("{total__count_i(short__count_i)}");
    write_output("\n");
    write_output("{total__count_i(long__count_i)}");
    write_output("\n");
    write_output("{first_of_three__count_i(long__count_i)}");
    write_output("\n");
    return;
} end main;

constant EXPECTED_LENGTH__COUNT_I := 3__count_i;
constant SHORT_FILL__COUNT_I := 5__count_i;
"#;

    pub(crate) const FOR_EACH_AND_RESTARTS: &str = r#"
constant FILL__COUNT_I := 7__count_i;
constant ROUNDS__COUNT_I := 3__count_i;
constant DIGIT_PLACE__COUNT_I := 10__count_i;

procedure main(void) {
    variable word__text[8__count_i] := "lane";
    variable grid__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := FILL__COUNT_I };
    start loop_letters for letter__character in word__text {
        start context_stop if letter__character == " " {
            leave loop_letters;
        } end context_stop;
        write_output("{loop_letters.restarts()}");
        write_output("\n");
        write_output("{letter__character}\n");
        restart loop_letters;
    } end loop_letters;
    start loop_ten if loop_ten.restarts() < ROUNDS__COUNT_I {
        start context_written_61 {
            constant SHOWN_61__COUNT_I := loop_ten.restarts() * DIGIT_PLACE__COUNT_I;
            write_output("{SHOWN_61__COUNT_I}");
            leave context_written_61;
        } end context_written_61;
        write_output("\n");
        restart loop_ten;
    } end loop_ten;
    start loop_rows for row__count_i in grid__count_i {
        start loop_cells for cell__count_i in row__count_i {
            start context_written_62 {
                constant SHOWN_62__COUNT_I := (loop_rows.restarts() * DIGIT_PLACE__COUNT_I) + loop_cells.restarts();
                write_output("{SHOWN_62__COUNT_I}");
                leave context_written_62;
            } end context_written_62;
            write_output("\n");
            restart loop_cells;
        } end loop_cells;
        restart loop_rows;
    } end loop_rows;
    return;
} end main;
"#;

    /// The units the small test programs use (Lane ships none, R96).
    pub(crate) fn test_units() -> Vec<super::Recipe> {
        vec![super::Recipe {
            file: "units.recipe".into(),
            source: "unit knots;\nunit volts;\nunit seconds;\nunit hit_points;\n".into(),
        }]
    }

    fn codes(src: &str) -> Vec<&'static str> {
        super::front_end_with(src, &test_units())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    }

    const GOOD: &str = r#"
// A valid stage 0 program.
constant VNE_AIRSPEED__KNOTS_I := 250__knots_i;
constant SAMPLE_COUNT__COUNT_I := 3__count_i;
constant INITIAL_SAMPLES__VOLTS_I[SAMPLE_COUNT__COUNT_I] := {
    1__volts_i,
    2__volts_i,
    3__volts_i,
};
variable samples__volts_i[SAMPLE_COUNT__COUNT_I] range -1_000_000_000__volts_i .. 1_000_000_000__volts_i := INITIAL_SAMPLES__VOLTS_I;
variable history__volts_i[64__count_i] range -1_000_000_000__volts_i .. 1_000_000_000__volts_i := { all := 0 };

function add_wind__knots_i(
    true_airspeed__knots_i range -1_000_000_000__knots_i .. 1_000_000_000__knots_i,
    wind_speed__knots_i range -1_000_000_000__knots_i .. 1_000_000_000__knots_i
) range -1_000_000_000__knots_i .. 1_000_000_000__knots_i {
    return true_airspeed__knots_i + wind_speed__knots_i;
} end add_wind__knots_i;

procedure scan(void) {
    variable index__count_i range ? := 0;
    start loop_scan if index__count_i >= SAMPLE_COUNT__COUNT_I {
        leave loop_scan;
    } else {
        samples__volts_i[first + index__count_i] := 0;
        index__count_i := index__count_i + 1__count_i;
        restart loop_scan;
    } end loop_scan;
    return;
} end scan;
"#;

    #[test]
    fn good_program_has_no_diagnostics() {
        let d = super::front_end_with(GOOD, &test_units()).1;
        assert!(d.is_empty(), "unexpected diagnostics: {d:#?}");
    }

    #[test]
    fn lone_equals_is_rejected() {
        assert!(codes(
            "variable x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nprocedure f(void) {\n    x__count_i = 1__count_i;\n    return;\n} end f;\n"
        )
        .contains(&"L0104"));
    }

    #[test]
    fn mixed_operators_need_parentheses() {
        let src = "constant A__COUNT_I := 1__count_i;\nconstant B__COUNT_I := 2__count_i;\nconstant C__COUNT_I := A__COUNT_I * B__COUNT_I / 2__count_i;\n";
        assert!(codes(src).contains(&"L0301"));
        let ok = "constant A__COUNT_I := 1__count_i;\nconstant B__COUNT_I := 2__count_i;\nconstant C__COUNT_I := (A__COUNT_I * B__COUNT_I) / 2__count_i;\n";
        assert!(!codes(ok).contains(&"L0301"));
    }

    #[test]
    fn not_takes_parentheses_beside_and_or() {
        // LN-007: `not` has no binding order, so it never stands bare in a
        // chain of `and` or `or`, first or later, nor in a header.
        let src = "function f__flag(p__flag, q__flag) {
    constant A__FLAG := not p__flag and q__flag;
    constant B__FLAG := p__flag or not q__flag;
    constant C__FLAG := (not p__flag) and q__flag;
    constant D__FLAG := not (p__flag or q__flag);
    constant E__FLAG := (not p__flag) xor q__flag;
    constant F__FLAG := p__flag xor not q__flag;
    return true if not A__FLAG and B__FLAG;
    return C__FLAG or D__FLAG or E__FLAG or F__FLAG;
} end f__flag;
";
        let found: Vec<(&str, u32, u32)> = crate::check_source(src)
            .iter()
            .filter(|d| d.code == "L0301")
            .map(|d| (d.code, d.span.line, d.span.col))
            .collect();
        assert_eq!(
            found,
            [("L0301", 2, 25), ("L0301", 3, 36), ("L0301", 8, 20)]
        );
        let d = crate::check_source(src)
            .into_iter()
            .find(|d| d.code == "L0301")
            .unwrap();
        assert_eq!(d.message, "`not` and `and` are mixed without parentheses");
        assert_eq!(
            d.help.as_deref(),
            Some("`not` has no binding order: write `(not p) and q`, or `not (p and q)`")
        );
    }

    #[test]
    fn a_chain_of_plus_and_minus_reads_left_to_right() {
        // LN-1655: `+` and `-` mix in one chain, read left to right.
        for chain in [
            "5__count_i - 2__count_i - 1__count_i",
            "5__count_i + 2__count_i - 1__count_i",
            "5__count_i - 2__count_i + 1__count_i - 3__count_i",
            "(5__count_i - 2__count_i) - 1__count_i",
        ] {
            assert!(
                codes(&format!("constant A__COUNT_I := {chain};\n")).is_empty(),
                "{chain}"
            );
        }
        // Any other mix keeps its parentheses, the help writing both
        // groupings from the line; `rem` and comparisons never chain.
        let d = crate::check_source(
            "constant A__COUNT_I := 1__count_i;\nconstant B__COUNT_I := 2__count_i;\nconstant C__COUNT_I := A__COUNT_I + B__COUNT_I * 3__count_i;\n",
        );
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), ["L0301"]);
        assert_eq!(d[0].message, "`+` and `*` are mixed without parentheses");
        assert!(
            d[0].help.as_deref().unwrap().contains(
                "write `(A__COUNT_I + B__COUNT_I) * 3__count_i` or `A__COUNT_I + (B__COUNT_I * 3__count_i)`"
            ),
            "{:?}",
            d[0].help
        );
        let d = crate::check_source(
            "constant A__COUNT_I := 1__count_i;\nconstant B__COUNT_I := A__COUNT_I - 1__count_i + A__COUNT_I * 3__count_i;\n",
        );
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), ["L0301"]);
        assert_eq!(d[0].message, "`+` and `*` are mixed without parentheses");
        let d = crate::check_source(
            "constant A__COUNT_I := 8__count_i;\nconstant B__COUNT_I := A__COUNT_I rem 3__count_i rem 2__count_i;\n",
        );
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), ["L0302"]);
        assert!(d[0]
            .help
            .as_deref()
            .unwrap()
            .starts_with("write `(A__COUNT_I rem 3__count_i) rem 2__count_i` or `A__COUNT_I rem (3__count_i rem 2__count_i)`"));
    }

    #[test]
    fn same_associative_operator_may_chain() {
        assert!(codes("constant A__COUNT_I := 1__count_i + 2__count_i + 3__count_i;\n").is_empty());
    }

    #[test]
    fn context_must_terminate() {
        let src = "procedure f(void) {\n    start context_a {\n        return;\n    } end context_a;\n} end f;\nprocedure g(void) {\n    variable x__count_i range ? := 0;\n    start context_b {\n        x__count_i := 1__count_i;\n    } end context_b;\n    return;\n} end g;\n";
        assert_eq!(codes(src), vec!["L0502"]);
    }

    #[test]
    fn context_prefix_rules() {
        let src = "procedure f(void) {\n    start scan {\n        leave scan;\n    } end scan;\n    return;\n} end f;\nvariable context_bad__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\n";
        let c = codes(src);
        assert!(c.contains(&"L0401"));
        assert!(c.contains(&"L0402"));
        let loop_value = "variable loop_bad__count_i range 0 .. 9__count_i := 0;\n";
        assert_eq!(codes(loop_value), vec!["L0402"]);
        // `loop` as the whole description is no prefix.
        assert!(codes("variable loop__count_i range 0 .. 9__count_i := 0;\n").is_empty());
    }

    /// LN-1012, LN-1383: a for-each, and a context a `restart` names,
    /// from any arm or from a context inside it, loops and is named
    /// `loop_`; any other is `context_` (L0307). A for-each that never
    /// restarts reads one item (L0918, a warning).
    #[test]
    fn a_context_that_loops_is_named_loop() {
        let diags_of = |src: &str| super::front_end_with(src, &test_units()).1;
        let wrap = |body: &str| {
            format!(
                "constant LIMIT__COUNT_I := 9__count_i;\nprocedure f(items__count_i[] range 0 .. 9__count_i) {{\n    variable n__count_i range 0 .. 9__count_i := 0;\n{body}    return;\n}} end f;\n"
            )
        };
        let fine = [
            "    start loop_a if n__count_i < LIMIT__COUNT_I {\n        n__count_i := n__count_i + 1__count_i;\n        restart loop_a;\n    } end loop_a;\n",
            "    start loop_a for item__count_i in items__count_i {\n        start context_b if item__count_i > 0 {\n            restart loop_a;\n        } end context_b;\n        restart loop_a;\n    } end loop_a;\n",
            "    start context_a if n__count_i < LIMIT__COUNT_I {\n        leave context_a;\n    } end context_a;\n",
        ];
        for body in fine {
            assert!(
                codes(&wrap(body)).is_empty(),
                "{body}{:?}",
                codes(&wrap(body))
            );
        }
        let once_each = wrap("    start loop_a for item__count_i in items__count_i {\n        leave loop_a;\n    } end loop_a;\n");
        let d = diags_of(&once_each);
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0918"]);
        assert_eq!(d[0].severity, crate::diag::Severity::Warning);
        assert!(d[0]
            .help
            .as_deref()
            .unwrap_or("")
            .contains("`restart loop_a`"));
        let each_named_context = wrap("    start context_a for item__count_i in items__count_i {\n        leave context_a;\n    } end context_a;\n");
        let d = diags_of(&each_named_context);
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0307", "L0918"]
        );
        assert!(d[0]
            .help
            .as_deref()
            .unwrap_or("")
            .starts_with("rename it `loop_a`"));
        let looping = wrap("    start context_a if n__count_i < LIMIT__COUNT_I {\n        n__count_i := n__count_i + 1__count_i;\n        restart context_a;\n    } end context_a;\n");
        let d = diags_of(&looping);
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0307"]);
        assert!(
            d[0].message.contains("is named `loop_a`"),
            "{}",
            d[0].message
        );
        assert!(d[0]
            .help
            .as_deref()
            .unwrap_or("")
            .starts_with("rename it `loop_a`"));
        let once =
            wrap("    start loop_a if n__count_i < LIMIT__COUNT_I {\n        leave loop_a;\n    } end loop_a;\n");
        let d = diags_of(&once);
        assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0307"]);
        assert!(d[0]
            .help
            .as_deref()
            .unwrap_or("")
            .starts_with("rename it `context_a`"));
        let unnamed =
            wrap("    start a if n__count_i < LIMIT__COUNT_I {\n        restart a;\n    } end a\n");
        let d = diags_of(&unnamed);
        assert_eq!(d[0].code, "L0401");
        assert_eq!(d[0].help.as_deref(), Some("rename it `loop_a`"));
    }

    #[test]
    fn leave_must_name_enclosing_context() {
        let src = "procedure f(void) {\n    start context_a {\n        leave context_b;\n    } end context_a;\n    return;\n} end f;\n";
        assert!(codes(src).contains(&"L0501"));
    }

    #[test]
    fn array_rules() {
        let size =
            "variable a__count_i[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {\n    0,\n    1__count_i,\n};\n";
        assert!(codes(size).contains(&"L0601"));
        let comma =
            "variable a__count_i[2__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {\n    0,\n    1__count_i\n};\n";
        assert!(codes(comma).contains(&"L0602"));
        let layout =
            "variable a__count_i[2__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {\n    0, 1__count_i,\n};\n";
        assert!(codes(layout).contains(&"L0603"));
    }

    #[test]
    fn conditions_belong_to_contexts() {
        let src = "variable x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nprocedure f(void) {\n    if x__count_i > 0 {\n        return;\n    }\n    return;\n} end f;\n";
        assert!(codes(src).contains(&"L0209"));
    }

    #[test]
    fn unreachable_code_is_error() {
        let src =
            "variable x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nprocedure f(void) {\n    return;\n    x__count_i := 1__count_i;\n} end f;\n";
        assert!(codes(src).contains(&"L0508"));
    }

    #[test]
    fn valued_functions_are_pure() {
        let src = "variable g__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nfunction f__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    g__count_i := a__count_i;\n    return a__count_i;\n} end f__count_i;\nfunction h__count_i(out b__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return 1__count_i;\n} end h__count_i;\n";
        let c = codes(src);
        assert!(c.contains(&"L0614"));
        assert!(c.contains(&"L0624"));
    }

    #[test]
    fn names_are_case_insensitive() {
        let src = "variable speed__knots_i range -1_000_000_000__knots_i .. 1_000_000_000__knots_i := 0;\nvariable SPEED__KNOTS_I range -1_000_000_000__knots_i .. 1_000_000_000__knots_i := 1__knots_i;\n";
        assert!(codes(src).contains(&"L0604"));
    }

    #[test]
    fn one_statement_per_line() {
        let src = "variable a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nprocedure f(void) {\n    a__count_i := 1__count_i; a__count_i := 0;\n    return;\n} end f;\n";
        assert!(codes(src).contains(&"L0904"));
    }

    #[test]
    fn block_comments_rejected() {
        assert!(codes("/* nope */\n").contains(&"L0108"));
    }

    /// LN-380: every value's name carries a unit (L0406), so a certain
    /// type error, such as text stored in a number, is found when
    /// checking: `x := "a"` can't be written without naming `x`'s type.
    #[test]
    fn a_value_name_with_no_unit_is_an_error() {
        let src = "procedure show(n) {\n    write_output(n);\n    return;\n} end show;\nprocedure main(void) {\n    variable x := 1;\n    constant Y := 2;\n    x := \"a\";\n    show(x);\n    return;\n} end main;\n";
        let d = super::front_end_with(src, &test_units()).1;
        let found: Vec<(&str, u32)> = d.iter().map(|d| (d.code, d.span.line)).collect();
        assert_eq!(
            found,
            vec![("L0406", 1), ("L0406", 6), ("L0406", 7)],
            "{d:#?}"
        );
        assert_eq!(
            d[1].message,
            "`x` has no unit: a value's name ends with `__` and its unit"
        );
        assert!(d[2].help.as_deref().unwrap().contains("`Y__COUNT_I`"));
        // Contexts, dimensions, types, and procedures that give nothing
        // are named without a unit.
        assert!(codes(CONTEXTS_GUARDS_AND_CALLS).is_empty());
    }

    /// LN-394: parameters and arguments have no trailing comma (L0216),
    /// as a `use` list has none.
    #[test]
    fn parameters_and_arguments_have_no_trailing_comma() {
        let routine = |params: &str, args: &str| {
            format!(
                "function sum__count_i({params}) range 0 .. 18__count_i {{\n    return a__count_i + b__count_i;\n}} end sum__count_i;\nprocedure main(void) {{\n    write_output(\"{{sum__count_i({args})}}\");\n    return;\n}} end main;\n"
            )
        };
        let ab = "a__count_i range 0 .. 9__count_i, b__count_i range 0 .. 9__count_i";
        assert!(codes(&routine(ab, "1__count_i, 1__count_i")).is_empty());
        assert_eq!(
            codes(&routine(&format!("{ab},"), "1__count_i, 1__count_i")),
            vec!["L0216"]
        );
        assert_eq!(
            codes(&routine(ab, "1__count_i, 1__count_i,")),
            vec!["L0216"]
        );
        let d = super::front_end_with(&routine(ab, "1__count_i, 1__count_i,"), &test_units()).1;
        assert_eq!(d[0].message, "a list of arguments has no trailing comma");
        assert_eq!((d[0].span.line, d[0].span.col), (5, 55));
    }

    /// LN-358: a character that isn't Lane poisons its statement, so the
    /// lexer's error is the only one (no wrong argument count after it).
    #[test]
    fn a_bad_character_is_reported_once() {
        let src = "procedure main(void) {\n    write_output('\u{e9}');\n    return;\n} end main;\n";
        let d = super::front_end_with(src, &test_units()).1;
        assert!(!d.is_empty());
        assert!(d.iter().all(|d| d.code == "L0101"), "{d:#?}");
        let ascii = "procedure main(void) {\n    write_output(1 $ 2);\n    return;\n} end main;\n";
        assert_eq!(codes(ascii), vec!["L0101"]);
    }

    /// Run on the VM, and natively where native code supports the
    /// program; they must agree exactly.
    fn run(src: &str) -> Result<String, Vec<&'static str>> {
        run_in(&[], src, "main", std::path::PathBuf::from("."))
    }

    /// Run with these recipes, entry point, and folder on the VM, and as
    /// a native executable where native code supports the program
    /// (`native::agree`): the output, every error as a person sees it
    /// (code, message, line, column, help; LN-355), and the exit status
    /// must agree exactly.
    pub(crate) fn run_in(
        recipes: &[super::Recipe],
        src: &str,
        entry: &str,
        dir: std::path::PathBuf,
    ) -> Result<String, Vec<&'static str>> {
        let (out, r) = run_shown(recipes, src, entry, dir);
        r.map(|_| out)
            .map_err(|d| d.iter().map(|d| d.code).collect::<Vec<_>>())
    }

    /// `run_in`, giving the standard output and the VM's diagnostics.
    pub(crate) fn run_shown(
        recipes: &[super::Recipe],
        src: &str,
        entry: &str,
        dir: std::path::PathBuf,
    ) -> (String, Result<Vec<Diagnostic>, Vec<Diagnostic>>) {
        run_shown_formats(recipes, &[], src, entry, dir)
    }

    /// `run_in`, with a bakery's formats (a float in a hole names one,
    /// LN-960).
    pub(crate) fn run_in_formats(
        recipes: &[super::Recipe],
        formats: &[super::bakery::Format],
        src: &str,
    ) -> Result<String, Vec<&'static str>> {
        let (out, r) = run_shown_formats(recipes, formats, src, "main", ".".into());
        r.map(|_| out)
            .map_err(|d| d.iter().map(|d| d.code).collect::<Vec<_>>())
    }

    /// A bakery format with no keys, `{x__count_f:exact}`: a float's
    /// every digit, for tests of exact float arithmetic (LN-960).
    pub(crate) fn exact_format() -> Vec<super::bakery::Format> {
        let (b, d) = super::bakery::parse("format exact {}\n");
        assert!(d.is_empty(), "{d:#?}");
        b.formats
    }

    /// `run_shown`, with a bakery's formats.
    pub(crate) fn run_shown_formats(
        recipes: &[super::Recipe],
        formats: &[super::bakery::Format],
        src: &str,
        entry: &str,
        dir: std::path::PathBuf,
    ) -> (String, Result<Vec<Diagnostic>, Vec<Diagnostic>>) {
        let (program, diags) = super::front_end_formats(src, recipes, formats);
        let files = vec![("main.lane".to_string(), src.to_string())];
        let render = |d: &Diagnostic| super::render(d, "main.lane", src, recipes);
        let (out, r) =
            crate::native::agree::vm_and_native(program, diags, files, entry, &dir, &render);
        (out, r.map(|(d, _)| d))
    }

    #[test]
    fn runs_contexts_guards_and_calls() {
        let src = CONTEXTS_GUARDS_AND_CALLS;
        assert_eq!(run(src).unwrap(), "110\n16\n2\n-3\nlane\n");
    }

    #[test]
    fn runtime_checks_stand_in_for_proofs() {
        let bounds = CHECK_BOUNDS;
        assert_eq!(run(bounds).unwrap_err(), vec!["L1001"]);
        let divide = CHECK_DIVIDE;
        assert_eq!(run(divide).unwrap(), "3\n1\n-1\n1\n2\n");
        let zero = CHECK_ZERO;
        assert_eq!(run(zero).unwrap_err(), vec!["L1002"]);
        // R55: first match wins, and later conditions are not evaluated.
        let ordered = CHECK_ORDERED;
        assert_eq!(
            run(ordered).unwrap(),
            "1
4
"
        );
    }

    #[test]
    fn context_entry_condition_makes_if_and_while() {
        let src = IF_AND_WHILE;
        assert_eq!(run(src).unwrap(), "10\n6\n");
    }

    #[test]
    fn flags_differ_by_xor_and_are_never_compared() {
        // LN-144: `xor` of two flags, on the VM and natively alike, in a
        // function, a chain, and a condition.
        let xor = "constant ONE__COUNT_I := 1__count_i;
constant THREE__COUNT_I := 3__count_i;

function differ__flag(a__flag, b__flag) {
    return a__flag xor b__flag;
} end differ__flag;

procedure main(void) {
    constant P__FLAG := true;
    constant Q__FLAG := false;
    variable n__count_i range 0 .. 9__count_i := THREE__COUNT_I;
    start context_one if differ__flag(P__FLAG, Q__FLAG) {
        write_output(\"differ\\n\");
        leave context_one;
    } end context_one;
    start context_two if P__FLAG xor (n__count_i > ONE__COUNT_I) xor Q__FLAG {
        write_output(\"odd\\n\");
        leave context_two;
    } end context_two;
    start context_three if not (Q__FLAG xor differ__flag(Q__FLAG, Q__FLAG)) {
        write_output(\"same\\n\");
        leave context_three;
    } end context_three;
    n__count_i := 0;
    start context_four if Q__FLAG xor (n__count_i > ONE__COUNT_I) {
        write_output(\"never\\n\");
        leave context_four;
    } end context_four;
    return;
} end main;
";
        assert_eq!(run(xor).unwrap(), "differ\nsame\n");
        // `xor` of a flag and a whole number stops every time (L0834).
        let mixed = "procedure main(void) {
    constant P__FLAG := true;
    constant N__COUNT_I := 3__count_i;
    start context_one if P__FLAG xor N__COUNT_I {
        leave context_one;
    } end context_one;
    return;
} end main;
";
        assert_eq!(codes(mixed), ["L0834"]);
        // A flag is tested as it is, and two flags differ by `xor`
        // (L0838): each help writes the replacement.
        let compared = "constant ONE__COUNT_I := 1__count_i;

function same__flag(a__flag, b__flag) {
    return a__flag == b__flag;
} end same__flag;

function other__flag(a__flag, b__flag, n__count_i range 0 .. 9__count_i) {
    return (n__count_i > ONE__COUNT_I) != a__flag if b__flag != false;
    return a__flag == true;
} end other__flag;
";
        let found: Vec<(&str, String)> = crate::check_source(compared)
            .iter()
            .map(|d| (d.code, d.help.clone().unwrap_or_default()))
            .collect();
        assert_eq!(
            found,
            [
                (
                    "L0838",
                    "two flags differ by `xor`: write `not (a__flag xor b__flag)`".to_string()
                ),
                (
                    "L0838",
                    "two flags differ by `xor`: write `(n__count_i > ONE__COUNT_I) xor a__flag`"
                        .to_string()
                ),
                ("L0838", "write `b__flag`".to_string()),
                ("L0838", "write `a__flag`".to_string()),
            ]
        );
    }

    #[test]
    fn arms_flags_and_contracts() {
        let src = ARMS_FLAGS_AND_CONTRACTS;
        // A precondition not shown is an error (LN-601); with the error
        // off, the run-time check a development build keeps still fires.
        assert!(codes(src).contains(&"L0909"));
        crate::ranges::allow_unshown_here(true);
        let mut out = Vec::new();
        let result = super::run_source(src, "main", std::path::PathBuf::from("."), &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "-1\ntrue\n4\n");
        let codes: Vec<_> = result.unwrap_err().iter().map(|d| d.code).collect();
        crate::ranges::allow_unshown_here(false);
        assert_eq!(codes, vec!["L1013"]);
    }

    #[test]
    fn conditional_contexts_need_explained_else() {
        let single = "procedure f(ready__flag) {\n    start context_a if ready__flag {\n        return;\n    } end context_a;\n    return;\n} end f;\n";
        assert!(codes(single).is_empty());
        let no_else = "variable x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;\nprocedure f(void) {\n    start context_a if x__count_i > 1__count_i {\n        return;\n    } else if x__count_i < 0 {\n        return;\n    } end context_a;\n    return;\n} end f;\n";
        assert!(codes(no_else).contains(&"L0211"));
        let silent = "procedure f(ready__flag) {\n    start context_a if ready__flag {\n        return;\n    } else {\n        leave context_a;\n    } end context_a;\n    return;\n} end f;\n";
        assert!(codes(silent).contains(&"L0210"));
        let explained = "procedure f(ready__flag) {\n    start context_a if ready__flag {\n        return;\n    } else {\n        // nothing to do\n        leave context_a;\n    } end context_a;\n    return;\n} end f;\n";
        assert!(codes(explained).is_empty());
    }

    #[test]
    fn changes_are_assignments_with_no_shortcuts() {
        // LN-316: `x := x + 1;` is the one way to change a value.
        assert_eq!(run(INCREMENTS).unwrap(), "2\n");
        assert_eq!(run(COMPOUND_ASSIGNMENT).unwrap(), "12\n");
        let with = |line: &str| {
            format!("constant START__COUNT_I := 10__count_i;\nconstant LOSS__COUNT_I := 2__count_i;\nprocedure main(void) {{\n    variable n__count_i range ? := START__COUNT_I;\n    variable xs__count_i[3__count_i] range ? := {{ all := 0 }};\n{line}    return;\n}} end main;\n")
        };
        // Each shortcut is one targeted error whose fix-it is the
        // assignment, and nothing cascades from it.
        for (line, code, help) in [
            (
                "    n__count_i++;\n",
                "L0111",
                "write `n__count_i := n__count_i + 1__count_i;`",
            ),
            (
                "    n__count_i--;\n",
                "L0111",
                "write `n__count_i := n__count_i - 1__count_i;`",
            ),
            (
                "    ++n__count_i;\n",
                "L0111",
                "write `n__count_i := n__count_i + 1__count_i;`",
            ),
            (
                "    write_output(n__count_i++);\n",
                "L0111",
                "write `n__count_i := n__count_i + 1__count_i;`",
            ),
            (
                "    xs__count_i[first + 1__count_i]++;\n",
                "L0111",
                "write `xs__count_i[first + 1__count_i] := xs__count_i[first + 1__count_i] + 1__count_i;`",
            ),
            (
                "    n__count_i += LOSS__COUNT_I;\n",
                "L0110",
                "write `n__count_i := n__count_i + LOSS__COUNT_I;`",
            ),
            (
                "    n__count_i -= LOSS__COUNT_I - 1__count_i;\n",
                "L0110",
                "write `n__count_i := n__count_i - (LOSS__COUNT_I - 1__count_i);`",
            ),
            (
                "    n__count_i += LOSS__COUNT_I + 1__count_i;\n",
                "L0110",
                "write `n__count_i := n__count_i + LOSS__COUNT_I + 1__count_i;`",
            ),
            (
                "    n__count_i *= LOSS__COUNT_I;\n",
                "L0110",
                "write `x := x * value;`",
            ),
        ] {
            let (_, diags) = crate::front_end(&with(line));
            let errors: Vec<&crate::Diagnostic> = diags
                .iter()
                .filter(|d| d.severity == crate::Severity::Error)
                .collect();
            assert_eq!(errors.len(), 1, "{line}: {errors:?}");
            assert_eq!(errors[0].code, code, "{line}");
            assert_eq!(errors[0].help.as_deref(), Some(help), "{line}");
        }
    }

    #[test]
    fn newcomer_mistakes_get_targeted_errors_without_cascades() {
        let src = "procedure main(void) {\n    variable n__count_i range ? := 1__count_i;\n    while n__count_i < 3 {\n        n__count_i := n__count_i + 1__count_i;\n    }\n    return;\n} end main;\n";
        assert_eq!(codes(src), vec!["L0212"]);
        let semi = "procedure main(void) {\n    variable n__count_i range ? := 1__count_i\n    write_output(\"{n__count_i}\\n\");\n    return;\n} end main;\n";
        let d = check_source(semi);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].code, d[0].span.line), ("L0213", 2));
    }

    #[test]
    fn length_is_capacity_size_is_used() {
        let src = LENGTH_AND_SIZE;
        assert_eq!(run(src).unwrap(), "8\n4\n3\n5\n");
        let mixed = "procedure main(void) {
    variable t__text[4__count_i] := \"ab\";
    write_output(t__text.capacity);
    return;
} end main;
";
        assert!(codes(mixed).contains(&"L0215"));
        // The spellings before LN-006 name the new ones.
        let length = "procedure main(void) {\n    variable t__text[4__count_i] := \"ab\";\n    write_output(t__text.length);\n    return;\n} end main;\n";
        let d = check_source(length);
        assert_eq!(d[0].code, "L0240");
        assert_eq!(d[0].message, "`.length` is now written `.capacity()`");
        assert!(
            d[0].help.as_deref().unwrap().contains("t__text.capacity()"),
            "{d:?}"
        );
        let size = "procedure main(void) {\n    variable t__text[4__count_i] := \"ab\";\n    write_output(t__text.size());\n    return;\n} end main;\n";
        let d = check_source(size);
        assert_eq!(d[0].code, "L0241");
        assert!(
            d[0].help.as_deref().unwrap().contains("t__text.used()"),
            "{d:?}"
        );
    }

    #[test]
    fn bit_patterns_shift_rotate_and_wrap() {
        let src = BIT_PATTERNS;
        assert_eq!(
            run(src).unwrap(),
            "0x00000000\n0x000000f0\n0xc0000003\n0xc0000003\n0x00ff00f0\n0xfffffff0\n31\n0x90\n2\n"
        );
        let plus = BITS_PLUS;
        // `+` on bit patterns can never work: a check error (L0834, R100).
        assert_eq!(run(plus).unwrap_err(), vec!["L0834"]);
        let shift = BITS_SHIFT;
        assert_eq!(run(shift).unwrap(), "0x00000000\n0x00000000\n0x00000003\n");
        let percent = "constant DIVIDEND__COUNT_I := 7__count_i;\nconstant DIVISOR__COUNT_I := 3__count_i;\nprocedure main(void) {\n    write_output(DIVIDEND__COUNT_I % DIVISOR__COUNT_I);\n    return;\n} end main;\n";
        assert!(codes(percent).contains(&"L0116"));
    }

    #[test]
    fn functions_return_arrays() {
        let src = ARRAY_RESULTS;
        assert_eq!(
            run(src).unwrap(),
            "{4, 8, 12}
"
        );
    }

    #[test]
    fn whole_local_arrays_can_be_copied() {
        let src = ARRAY_COPY;
        assert_eq!(
            run(src).unwrap(),
            "{7, 7, 7}
"
        );
    }

    #[test]
    fn numbers_carry_a_representation_letter() {
        assert!(codes(
            "variable steps__count := 0;
"
        )
        .contains(&"L0409"));
        assert!(codes(
            "variable steps__count_x := 0;
"
        )
        .contains(&"L0409"));
        assert!(codes(
            "variable ready__flag_i := true;
"
        )
        .contains(&"L0409"));
        let fine =
            "variable steps__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
variable ready__flag := true;
variable word__bits32 := 0x0;
variable letter__character := \"a\";
";
        assert!(codes(fine).is_empty());
        assert!(codes(
            "function half(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    return a__count_i;
} end half;
"
        )
        .contains(&"L0405"));
        assert!(codes(
            "function half__count(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    return a__count_i;
} end half__count;
"
        )
        .contains(&"L0409"));
    }

    /// LN-005: one nullable marker, always last. The old spelling with `n`
    /// before the letter is L0409 alone, and its help is the new name,
    /// written in the same case; the new spelling checks clean (LN-1000).
    #[test]
    fn the_nullable_marker_goes_last() {
        let fine = "procedure report(void) {
    variable best__count_i_n range 0 .. 9__count_i := null;
    variable signals__count_i_n[3__count_i] range 0 .. 9__count_i := { all := null };
    variable found__flag_n := null;
    best__count_i_n := signals__count_i_n[first];
    found__flag_n := best__count_i_n is null;
    return;
} end report;
";
        assert!(codes(fine).is_empty(), "{:?}", codes(fine));
        for (old, new) in [
            ("best__count_ni", "best__count_i_n"),
            ("BEST__COUNT_NI", "BEST__COUNT_I_N"),
        ] {
            let src = format!(
                "procedure report(void) {{\n    variable {old} range 0 .. 9__count_i := null;\n    return;\n}} end report;\n"
            );
            let d = super::front_end_with(&src, &test_units()).1;
            let codes: Vec<&str> = d.iter().map(|d| d.code).collect();
            assert!(
                codes.iter().all(|c| ["L0409", "L0902"].contains(c)),
                "{codes:?}"
            );
            let l = d.iter().find(|d| d.code == "L0409").expect("L0409");
            assert_eq!(l.help.as_deref(), Some(format!("write `{new}`").as_str()));
        }
        // The fix-it never garbles the new form (LN-1000), and a flag has
        // no letter to put the marker after.
        assert!(codes("variable n__count_i_n range 0 .. 9__count_i := null;\n").is_empty());
        let d = super::front_end_with("variable f__flag_ni := null;\n", &test_units()).1;
        assert!(d
            .iter()
            .any(|d| d.code == "L0409" && d.message.contains("`__flag_n`")));
        assert!(codes("variable q__count_i_queue_n[2__count_i] := { };\n").contains(&"L0409"));
    }

    /// LN-981: a procedure named `x__y` whose `y` is no unit gets the
    /// naming rule (a procedure that gives nothing has no `__` part), not
    /// a number's representation letter (`__report_i`).
    #[test]
    fn a_procedure_named_like_a_result_gets_the_naming_rule() {
        let src = "procedure cruise__report(void) {\n    return;\n} end cruise__report;\n";
        let d = super::front_end_with(src, &test_units()).1;
        let l = d.iter().find(|d| d.code == "L0409").expect("L0409");
        let help = l.help.as_deref().unwrap_or_default();
        assert!(!l.message.contains("_i`"), "{}", l.message);
        assert!(
            help.contains("no `__` part") && help.contains("`cruise_report`"),
            "{help}"
        );
        let fine = "procedure cruise_report(void) {\n    return;\n} end cruise_report;\n";
        assert!(codes(fine).is_empty());
    }

    /// LN-982: names that clash only by case say so, naming the other
    /// spelling (L0604, L0607); the same spelling keeps the short message.
    #[test]
    fn a_clash_only_by_case_names_the_other_spelling() {
        let src = "constant SEED__COUNT_I := 42__count_i;\nvariable seed__count_i range 0 .. 99__count_i := 0;\nprocedure main(void) {\n    variable seed__count_i range 0 .. 99__count_i := 0;\n    variable limit__count_i range 0 .. 99__count_i := 0;\n    variable limit__count_i range 0 .. 99__count_i := 0;\n    return;\n} end main;\n";
        let d = super::front_end_with(src, &test_units()).1;
        let found: Vec<(&str, bool)> = d
            .iter()
            .filter(|d| matches!(d.code, "L0604" | "L0607"))
            .map(|d| {
                (
                    d.code,
                    d.message
                        .contains("`SEED__COUNT_I` spelled in another case"),
                )
            })
            .collect();
        assert_eq!(
            found,
            [("L0604", true), ("L0607", true), ("L0604", false)],
            "{d:#?}"
        );
    }

    #[test]
    fn values_cannot_share_a_function_name() {
        let src = "function step__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return a__count_i;
} end step__count_i;
procedure main(void) {
    constant STEP__COUNT_I := step__count_i(1__count_i);
    write_output(STEP__COUNT_I);
    return;
} end main;
";
        assert_eq!(codes(src), vec!["L0410"]);
        // The clash is the only error: uses of the value, which find the
        // function, are not reported again (no L0608, L0614).
        let uses = "function total__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return a__count_i + 1__count_i;
} end total__count_i;
variable count__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
function sum__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable total__count_i range ? := 0;
    total__count_i := total__count_i + a__count_i;
    total__count_i := total__count_i + total__count_i(1__count_i);
    return total__count_i;
} end sum__count_i;
variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
procedure main(void) {
    sum__count_i := 1__count_i;
    write_output(sum__count_i + 1__count_i);
    count__count_i := sum__count_i(1__count_i);
    return;
} end main;
";
        let d = check_source(uses);
        assert_eq!(
            d.iter().map(|d| (d.code, d.span.line)).collect::<Vec<_>>(),
            vec![("L0410", 6), ("L0410", 11)],
            "{d:#?}"
        );
    }

    #[test]
    fn malformed_names_get_no_representation_hint() {
        // L0403 already says what is wrong; L0409 would guess from a unit
        // that isn't there (`__lights__flag_i`).
        let src = "procedure main(void) {
    variable start__lights__flag := true;
    write_output(start__lights__flag);
    return;
} end main;
function on__lights__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return a__count_i;
} end on__lights__count_i;
";
        assert_eq!(codes(src), vec!["L0403", "L0403"]);
    }

    /// Array sizes and constants made of constant arithmetic (L0615),
    /// folded when checking; the VM and native code agree.
    pub(crate) const CONSTANT_SIZES: &str = "constant CAPACITY__COUNT_I := 25__count_i;
constant SIZE__COUNT_I := CAPACITY__COUNT_I + 1__count_i;
constant MIXED__COUNT_I := ((SIZE__COUNT_I * 2__count_i) - (7__count_i / 2__count_i).round_toward_zero()) + ((-7__count_i rem 3__count_i) + (-7__count_i mod 3__count_i));
variable table__count_i[x: SIZE__COUNT_I][y: CAPACITY__COUNT_I - 20__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };
procedure main(void) {
    constant ROWS__COUNT_I := MIXED__COUNT_I / 10__count_i;
    variable ways__count_i[CAPACITY__COUNT_I + 1__count_i] range ? := { all := 0 };
    variable grid__count_i[x: ROWS__COUNT_I][y: (ROWS__COUNT_I * 3__count_i) mod 4__count_i] range ? := { all := 1__count_i };
    write_output(\"{ways__count_i.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{table__count_i.x.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{table__count_i.y.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{MIXED__COUNT_I}\\n\");
    write_output(\"{grid__count_i.x.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{grid__count_i.y.capacity()}\");
    write_output(\"\\n\");
    return;
} end main;
";

    #[test]
    fn sizes_are_constant_arithmetic() {
        assert_eq!(run(CONSTANT_SIZES).unwrap(), "26\n26\n5\n50\n5\n3\n");
        let check = |decls: &str| {
            codes(&format!(
                "{decls}{}",
                main_with("    write_output(\"1\");\n")
            ))
        };
        // Not constant: a variable, a call, `.capacity()`.
        assert_eq!(
            check("variable n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 1__count_i;\nvariable a__count_i[n__count_i + 1__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };\n"),
            vec!["L0615"]
        );
        assert_eq!(
            check("constant N__COUNT_I := 0;\nvariable a__count_i[N__COUNT_I * 5__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };\n"),
            vec!["L0615"]
        );
        // Division by zero and leaving the 64-bit range fail when checking.
        assert_eq!(
            check("constant N__COUNT_I := 0;\nvariable a__count_i[4__count_i / N__COUNT_I] range -1_000_000_000__count_i .. 1_000_000_000__count_i := { all := 0 };\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant N__COUNT_I := 5__count_i mod (2__count_i - 2__count_i);\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant BIG__COUNT_I := 9_223_372_036_854_775_807__count_i;\nconstant BIGGER__COUNT_I := BIG__COUNT_I + 1__count_i;\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant LOW__COUNT_I := -9_223_372_036_854_775_808__count_i;\nconstant LOWER__COUNT_I := LOW__COUNT_I / -1__count_i;\n"),
            vec!["L0625"]
        );
        assert!(
            check("constant LOW__COUNT_I := -9_223_372_036_854_775_808__count_i;\n").is_empty()
        );
    }

    #[test]
    fn array_parameters_any_length_or_exact() {
        let src = ARRAY_PARAMETERS;
        // Any length works; a required size is a precondition, refused
        // where the call can't show it (LN-601), and checked when the
        // callee runs.
        assert!(codes(src).contains(&"L0909"));
        crate::ranges::allow_unshown_here(true);
        let ran = run(src).unwrap_err();
        crate::ranges::allow_unshown_here(false);
        assert_eq!(ran, vec!["L1013"]);
        let exact =
            "function f__count_i(values__count_i[3]) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return values__count_i[first];
} end f__count_i;
";
        assert!(codes(exact).contains(&"L0413"));
        let scalar_to_array = "function f__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return values__count_i[first];\n} end f__count_i;\nprocedure main(void) {\n    write_output(\"{f__count_i(1__count_i)}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
        assert!(codes(scalar_to_array).contains(&"L0411"));
        let array_to_scalar = "function f__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return value__count_i;\n} end f__count_i;\nprocedure main(void) {\n    variable a__count_i[2__count_i] range ? := { all := 0 };\n    write_output(\"{f__count_i(a__count_i)}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
        assert!(codes(array_to_scalar).contains(&"L0411"));
    }

    #[test]
    fn for_each_and_restarts() {
        let src = FOR_EACH_AND_RESTARTS;
        assert_eq!(
            run(src).unwrap(),
            "0\nl\n1\na\n2\nn\n3\ne\n0\n10\n20\n0\n1\n2\n10\n11\n12\n"
        );
        let stray =
            "procedure main(void) {\n    for x__count_i in y {\n    }\n    return;\n} end main;\n";
        assert!(codes(stray).contains(&"L0212"));
    }

    #[test]
    fn restarts_le_warns() {
        let src = "constant ROUNDS__COUNT_I := 3__count_i;
procedure main(void) {
    start loop_a if loop_a.restarts() <= ROUNDS__COUNT_I {
        restart loop_a;
    } end loop_a;
    return;
} end main;
";
        assert_eq!(codes(src), vec!["L0905"]);
        let fine = "constant ROUNDS__COUNT_I := 3__count_i;
procedure main(void) {
    start loop_a if loop_a.restarts() < ROUNDS__COUNT_I {
        restart loop_a;
    } end loop_a;
    return;
} end main;
";
        assert!(codes(fine).is_empty());
    }

    #[test]
    fn parameters_are_read_only() {
        let src =
            "function f__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    a__count_i := 1__count_i;\n    return a__count_i;\n} end f__count_i;\n";
        assert!(codes(src).contains(&"L0606"));
    }

    #[test]
    fn recursion_is_rejected() {
        let src = "function f__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return g__count_i(a__count_i);\n} end f__count_i;\nfunction g__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return f__count_i(a__count_i);\n} end g__count_i;\n";
        assert!(codes(src).contains(&"L0619"));
    }

    #[test]
    fn function_void_suggests_procedure() {
        assert!(codes("function void f(void) {\n    return;\n}\n").contains(&"L0208"));
        // The old two-name form gets a targeted error (R66).
        assert!(
            codes("function r__count_i f(a__count_i) {\n    return a__count_i;\n}\n")
                .contains(&"L0407")
        );
        // Functions carry their result's unit; a procedure with a unit
        // gives a result, so a bare `return` is refused (R37).
        assert!(codes(
            "function f(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {\n    return a__count_i;\n} end f;\n"
        )
        .contains(&"L0405"));
        assert!(codes(
            "procedure p__count_i(void) range 0 .. 1__count_i {\n    return;\n} end p__count_i;\n"
        )
        .contains(&"L0506"));
        assert!(
            codes("procedure p(void) {\n    return 1__count_i;\n} end p;\n").contains(&"L0507")
        );
    }

    #[test]
    fn functions_cannot_call_procedures() {
        let src = "procedure p(void) {\n    return;\n} end p;\nfunction f__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    p();\n    return a__count_i;\n} end f__count_i;\n";
        assert!(codes(src).contains(&"L0622"));
    }

    /// Every `"Lnnnn"` code written in the compiler's sources has a
    /// `lane explain` entry.
    #[test]
    fn every_code_used_has_an_explanation() {
        let sources = [
            include_str!("check.rs"),
            include_str!("check/array_ops.rs"),
            include_str!("arrays/lower.rs"),
            include_str!("arrays/lint.rs"),
            include_str!("arrays/shapes.rs"),
            include_str!("dims.rs"),
            include_str!("parser.rs"),
            include_str!("lexer.rs"),
            include_str!("names.rs"),
            include_str!("units.rs"),
            include_str!("bitpack.rs"),
            include_str!("value.rs"),
            include_str!("operators.rs"),
            include_str!("builtins.rs"),
            include_str!("vm.rs"),
            include_str!("collections.rs"),
            include_str!("main.rs"),
            include_str!("native/codegen.rs"),
            include_str!("native/codegen/coll.rs"),
            include_str!("native/codegen/export.rs"),
            include_str!("native/library.rs"),
            include_str!("native/runtime.rs"),
        ];
        let mut missing = Vec::new();
        for text in sources {
            for (i, _) in text.match_indices("\"L") {
                let code = &text[i + 1..(i + 6).min(text.len())];
                let quoted = text[i + 6..].starts_with('"');
                if quoted
                    && code[1..].bytes().all(|b| b.is_ascii_digit())
                    && crate::diag::explain(code).is_none()
                    && !missing.contains(&code)
                {
                    missing.push(code);
                }
            }
        }
        assert!(
            missing.is_empty(),
            "no `lane explain` entry for {missing:?}"
        );
        for (code, _, _) in crate::diag::EXPLANATIONS {
            assert!(crate::diag::explain(code).is_some());
        }
    }

    // ----- records, choices, nullable values, `on`, methods (R79-R94) -----

    pub(crate) const TYPES: &str = "// Types for the tests.
record wheel_state {
    speed__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    slip__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    brake__flag;
}

record car {
    front__wheel_state;
    history__count_i[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    name__text[8__count_i];
    best__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}

choice gate {
    AND__GATE,
    OR__GATE,
    NOT__GATE,
}
";

    pub(crate) fn types() -> Vec<super::Recipe> {
        vec![super::Recipe {
            file: "types.recipe".into(),
            source: TYPES.into(),
        }]
    }

    fn typed(src: &str) -> Result<String, Vec<&'static str>> {
        run_in(&types(), src, "main", std::path::PathBuf::from("."))
    }

    fn typed_codes(src: &str) -> Vec<&'static str> {
        super::front_end_with(src, &types())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    }

    /// A procedure `main` with `body`, indented by the caller.
    pub(crate) fn main_with(body: &str) -> String {
        format!("procedure main(void) {{\n{body}    return;\n}} end main;\n")
    }

    /// What test programs print for a number that may be absent: the
    /// number, or the second argument when it is null.
    pub(crate) const SHOW_COUNT: &str = "procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output(\"{if_null__count_i}\\n\");
            leave context_show;
        }
        not null {
            write_output(\"{n__count_i_n}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output(\"{if_null__count_i}\\n\");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output(\"{N__COUNT_I}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;
";

    /// `main_with`, followed by `show_count`.
    pub(crate) fn main_with_show(body: &str) -> String {
        format!("{}{SHOW_COUNT}", main_with(body))
    }

    const WHEEL: &str = "    constant ROLLING__WHEEL_STATE := wheel_state {
        speed__count_i := 10__count_i,
        slip__count_i := 2__count_i,
        brake__flag := false,
    };
    variable front__wheel_state := ROLLING__WHEEL_STATE;
";

    /// Programs using records, with their output on the VM (and
    /// natively: `native/differential.rs` runs them too).
    pub(crate) fn record_programs() -> Vec<(String, &'static str)> {
        let fields = main_with(&format!(
            "{WHEEL}    constant SKID__COUNT_I := 3__count_i;
    constant LOGGED__COUNT_I := 7__count_i;
    constant SLIPPING__COUNT_I := 9__count_i;
    constant TOP_SPEED__COUNT_I := 99__count_i;
    write_output(\"wheel_state {{{{ \");
    write_output(\"speed__count_i := \");
    write_output(\"{{front__wheel_state.speed__count_i}}\");
    write_output(\", slip__count_i := \");
    write_output(\"{{front__wheel_state.slip__count_i}}\");
    write_output(\", brake__flag := \");
    start context_shown_14 if front__wheel_state.brake__flag {{
        write_output(\"true\");
        leave context_shown_14;
    }} else {{
        write_output(\"false\");
        leave context_shown_14;
    }} end context_shown_14;
    write_output(\" }}}}\");
    write_output(\"\\n\");
    front__wheel_state.speed__count_i := front__wheel_state.speed__count_i + 1__count_i;
    front__wheel_state.slip__count_i := front__wheel_state.slip__count_i + SKID__COUNT_I;
    write_output(\"{{front__wheel_state.speed__count_i}}\\n\");
    // Declarations come first (R97), so the copies of the changed
    // wheel are made in a nested context.
    start context_car {{
        variable my__car := car {{
            front__wheel_state := front__wheel_state,
            history__count_i := {{ all := 0 }},
            name__text := \"lane\",
            best__count_i_n := null,
        }};
        variable wheels__wheel_state[2__count_i] := {{ all := front__wheel_state }};
        my__car.history__count_i[first + 1__count_i] := LOGGED__COUNT_I;
        my__car.front__wheel_state.slip__count_i := SLIPPING__COUNT_I;
        write_output(\"{{{{\");
        start loop_shown_17 for shown_17__count_i in my__car.history__count_i {{
            start context_shown_18 if loop_shown_17.restarts() > 0 {{
                write_output(\", \");
                leave context_shown_18;
            }} end context_shown_18;
            write_output(\"{{shown_17__count_i}}\");
            restart loop_shown_17;
        }} end loop_shown_17;
        write_output(\"}}}}\");
        write_output(\"\\n\");
        write_output(\"{{my__car.history__count_i.capacity()}}\");
        write_output(\"\\n\");
        write_output(\"{{my__car.front__wheel_state.slip__count_i}}\\n\");
        write_output(\"{{my__car.name__text}}\\n\");
        wheels__wheel_state[first + 1__count_i].speed__count_i := TOP_SPEED__COUNT_I;
        write_output(\"{{wheels__wheel_state[first + 1__count_i].speed__count_i}}\");
        write_output(\"\\n\");
        start context_shown_24 if wheels__wheel_state[first] == wheels__wheel_state[first + 1__count_i] {{
            write_output(\"true\");
            leave context_shown_24;
        }} else {{
            write_output(\"false\");
            leave context_shown_24;
        }} end context_shown_24;
        write_output(\"\\n\");
        start context_shown_25 if wheels__wheel_state[first] == front__wheel_state {{
            write_output(\"true\");
            leave context_shown_25;
        }} else {{
            write_output(\"false\");
            leave context_shown_25;
        }} end context_shown_25;
        write_output(\"\\n\");
        start context_shown_26 if wheels__wheel_state[first] != front__wheel_state {{
            write_output(\"true\");
            leave context_shown_26;
        }} else {{
            write_output(\"false\");
            leave context_shown_26;
        }} end context_shown_26;
        write_output(\"\\n\");
        leave context_car;
    }} end context_car;
"
        ));
        // Records are passed and returned: a function returns several
        // results this way (R79).
        let results = format!(
            "function stopped__wheel_state(wheel__wheel_state) {{
    variable result__wheel_state := wheel__wheel_state;
    result__wheel_state.speed__count_i := 0;
    result__wheel_state.brake__flag := true;
    return result__wheel_state;
}} end stopped__wheel_state;
{}",
            main_with(&format!(
                "{WHEEL}    constant HALTED__WHEEL_STATE := stopped__wheel_state(front__wheel_state);
    write_output(\"wheel_state {{{{ speed__count_i := {{HALTED__WHEEL_STATE.speed__count_i}}, slip__count_i := {{HALTED__WHEEL_STATE.slip__count_i}}, brake__flag := \");
    start context_brake if HALTED__WHEEL_STATE.brake__flag {{
        write_output(\"true }}}}\\n\");
        leave context_brake;
    }} else {{
        write_output(\"false }}}}\\n\");
        leave context_brake;
    }} end context_brake;
    start context_shown_34 if stopped__wheel_state(front__wheel_state).brake__flag {{
        write_output(\"true\");
        leave context_shown_34;
    }} else {{
        write_output(\"false\");
        leave context_shown_34;
    }} end context_shown_34;
    write_output(\"\\n\");
"
            ))
        );
        vec![
            (
                fields,
                "wheel_state { speed__count_i := 10, slip__count_i := 2, brake__flag := false }\n\
                 11\n{0, 7, 0}\n3\n9\nlane\n99\nfalse\ntrue\nfalse\n",
            ),
            (
                results,
                "wheel_state { speed__count_i := 0, slip__count_i := 2, brake__flag := true }\n\
                 true\n",
            ),
        ]
    }

    #[test]
    fn records_have_fields_literals_and_equality() {
        for (src, out) in record_programs() {
            assert_eq!(typed(&src).unwrap(), out);
        }
    }

    #[test]
    fn record_errors() {
        // A record literal names every field once, one per line.
        let missing = main_with(
            "    variable w__wheel_state := wheel_state {
        speed__count_i := 1__count_i,
        speed__count_i := 0,
        flat__flag := true,
    };
",
        );
        let c = typed_codes(&missing);
        assert_eq!(c, vec!["L0806", "L0806", "L0806"], "{c:?}");
        let layout = main_with(
            "    variable w__wheel_state := wheel_state { speed__count_i := 1__count_i,
        slip__count_i := 0,
        brake__flag := false };
",
        );
        assert!(typed_codes(&layout).contains(&"L0603"));
        let comma = main_with(
            "    variable w__wheel_state := wheel_state {
        speed__count_i := 1__count_i,
        slip__count_i := 0,
        brake__flag := false
    };
",
        );
        assert_eq!(typed_codes(&comma), vec!["L0602"]);
        let unknown = main_with(
            "    variable w__wheel_state := Tyre {\n        speed__count_i := 1__count_i,\n    };\n",
        );
        assert!(typed_codes(&unknown).contains(&"L0805"));
        // Fields exist, belong to records, and arrays are indexed first.
        let field = main_with(&format!(
            "{WHEEL}    variable n__count_i range ? := 1__count_i;
    variable all__wheel_state[2__count_i] := {{ all := front__wheel_state }};
    write_output(front__wheel_state.grip__count_i);
    write_output(n__count_i.speed__count_i);
    write_output(all__wheel_state.speed__count_i);
"
        ));
        assert_eq!(
            typed_codes(&field),
            vec!["L0807", "L0807", "L0807"],
            "{:?}",
            typed_codes(&field)
        );
        // Types must match; records have no arithmetic or ordering.
        let mismatch = main_with(&format!(
            "{WHEEL}    variable kind__gate := front__wheel_state;
    variable n__count_i range ? := front__wheel_state + 1__count_i;
    write_output(front__wheel_state < front__wheel_state);
"
        ));
        assert_eq!(typed_codes(&mismatch), vec!["L0818", "L0810", "L0810"]);
        // Fields of read-only values can't be assigned.
        let read_only =
            "function f__count_i(wheel__wheel_state) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    wheel__wheel_state.speed__count_i := 0;
    return 1__count_i;
} end f__count_i;
";
        assert_eq!(typed_codes(read_only), vec!["L0606"]);
    }

    #[test]
    fn methods_call_functions_on_their_first_parameter() {
        let (src, out) = methods_program();
        let wrong = src.replace(
            "    report(front__wheel_state);\n",
            "    front__wheel_state.report();\n",
        );
        let c = typed_codes(&wrong);
        assert_eq!(c, vec!["L0809"], "{c:?}");
        assert_eq!(typed(&src).unwrap(), out);
        // The first parameter must take the receiver, and there is no
        // statement form: a change is written `x := x.f(args);` (L0809).
        let wrong = format!(
            "function total__count_i(wheel__wheel_state) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    return wheel__wheel_state.speed__count_i;
}} end total__count_i;
{}",
            main_with(&format!(
                "{WHEEL}    variable n__count_i range ? := 1__count_i;
    write_output(n__count_i.total__count_i());
    write_output(\"\\n\");
    front__wheel_state.total__count_i();
    write_output(n__count_i.absolute_value());
"
            ))
        );
        assert_eq!(typed_codes(&wrong), vec!["L0808", "L0809", "L0808"]);
        // `.capacity()`, `.used()` and `.restarts()` keep their meaning.
        assert_eq!(run(LENGTH_AND_SIZE).unwrap(), "8\n4\n3\n5\n");
    }

    /// Methods (R85), with the program's output.
    pub(crate) fn methods_program() -> (String, &'static str) {
        let src = format!(
            "constant DOUBLING__COUNT_I := 2__count_i;
constant START__COUNT_I := 5__count_i;
constant LIGHT_BRAKING__COUNT_I := 4__count_i;
constant HARD_BRAKING__COUNT_I := 10__count_i;
function braked__wheel_state(wheel__wheel_state, amount__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {{
    variable result__wheel_state := wheel__wheel_state;
    result__wheel_state.speed__count_i := result__wheel_state.speed__count_i - amount__count_i;
    result__wheel_state.brake__flag := true;
    return result__wheel_state;
}} end braked__wheel_state;
function total__count_i(wheel__wheel_state) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    return wheel__wheel_state.speed__count_i + wheel__wheel_state.slip__count_i;
}} end total__count_i;
function doubled__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    return value__count_i * DOUBLING__COUNT_I;
}} end doubled__count_i;
procedure report(wheel__wheel_state) {{
    write_output(\"{{wheel__wheel_state.speed__count_i}}\\n\");
    return;
}} end report;
{}",
            main_with(&format!(
                "{WHEEL}    variable n__count_i range ? := START__COUNT_I;
    variable wheels__wheel_state[2__count_i] := {{ all := front__wheel_state }};
    write_output(\"{{front__wheel_state.total__count_i()}}\");
    write_output(\"\\n\");
    front__wheel_state := front__wheel_state.braked__wheel_state(LIGHT_BRAKING__COUNT_I);
    write_output(\"{{front__wheel_state.speed__count_i}}\\n\");
    write_output(\"{{front__wheel_state.braked__wheel_state(1__count_i).total__count_i()}}\");
    write_output(\"\\n\");
    n__count_i := n__count_i.doubled__count_i();
    write_output(\"{{n__count_i.doubled__count_i()}}\");
    write_output(\"\\n\");
    write_output(\"{{front__wheel_state.speed__count_i.doubled__count_i()}}\");
    write_output(\"\\n\");
    wheels__wheel_state[first + 1__count_i] := wheels__wheel_state[first + 1__count_i].braked__wheel_state(HARD_BRAKING__COUNT_I);
    write_output(\"{{wheels__wheel_state[first + 1__count_i].speed__count_i}}\");
    write_output(\"\\n\");
    report(front__wheel_state);
"
            ))
        );
        (src, "12\n6\n7\n20\n12\n0\n6\n")
    }

    #[test]
    fn choices_and_on() {
        let (src, out) = choices_program();
        assert_eq!(typed(&src).unwrap(), out);
    }

    /// Choices and `on` (R80, R81), with the program's output.
    pub(crate) fn choices_program() -> (String, &'static str) {
        let src = format!(
            "constant LEFT__COUNT_I := 3__count_i;
constant RIGHT__COUNT_I := 4__count_i;
function apply__count_i(kind__gate, a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i, b__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    start context_apply on kind__gate {{
        AND__GATE {{
            return a__count_i * b__count_i;
        }}
        OR__GATE, NOT__GATE {{
            return a__count_i + b__count_i;
        }}
    }} end context_apply;
}} end apply__count_i;
{}",
            main_with(
                "    variable kind__gate := OR__GATE;
    variable gates__gate[2__count_i] := { all := NOT__GATE };
    start context_shown_25 on kind__gate {
        AND__GATE {
            write_output(\"AND__GATE\");
            leave context_shown_25;
        }
        OR__GATE {
            write_output(\"OR__GATE\");
            leave context_shown_25;
        }
        NOT__GATE {
            write_output(\"NOT__GATE\");
            leave context_shown_25;
        }
    } end context_shown_25;
    write_output(\"\\n\");
    write_output(\"{apply__count_i(kind__gate, LEFT__COUNT_I, RIGHT__COUNT_I)}\");
    write_output(\"\\n\");
    write_output(\"{AND__GATE.apply__count_i(LEFT__COUNT_I, RIGHT__COUNT_I)}\");
    write_output(\"\\n\");
    start context_shown_29 if kind__gate == AND__GATE {
        write_output(\"true\\n\");
        leave context_shown_29;
    } else {
        write_output(\"false\\n\");
        leave context_shown_29;
    } end context_shown_29;
    start context_shown_30 if kind__gate != AND__GATE {
        write_output(\"true\\n\");
        leave context_shown_30;
    } else {
        write_output(\"false\\n\");
        leave context_shown_30;
    } end context_shown_30;
    write_output(\"{{\");
    start loop_shown_31 for shown_31__gate in gates__gate {
        start context_shown_34 if loop_shown_31.restarts() > 0 {
            write_output(\", \");
            leave context_shown_34;
        } end context_shown_34;
        start context_shown_32 on shown_31__gate {
            AND__GATE {
                write_output(\"AND__GATE\");
                leave context_shown_32;
            }
            OR__GATE {
                write_output(\"OR__GATE\");
                leave context_shown_32;
            }
            NOT__GATE {
                write_output(\"NOT__GATE\");
                leave context_shown_32;
            }
        } end context_shown_32;
        restart loop_shown_31;
    } end loop_shown_31;
    write_output(\"}}\");
    write_output(\"\\n\");
    start loop_loop on kind__gate {
        AND__GATE {
            write_output(\"{loop_loop.restarts()}\");
            write_output(\"\\n\");
            leave loop_loop;
        }
        OR__GATE {
            kind__gate := NOT__GATE;
            restart loop_loop;
        }
        NOT__GATE {
            kind__gate := AND__GATE;
            restart loop_loop;
        }
    } end loop_loop;
",
            )
        );
        (
            src,
            "OR__GATE\n7\n12\nfalse\ntrue\n{NOT__GATE, NOT__GATE}\n2\n",
        )
    }

    /// LN-407: a call that gives a choice compares with `==` and `!=`, on
    /// either side, as a name holding its result does.
    #[test]
    fn a_call_giving_a_choice_compares() {
        let src = "function same__gate(g__gate) {
    return g__gate;
} end same__gate;
procedure main(void) {
    constant G__GATE := OR__GATE;
    constant A__FLAG := G__GATE == same__gate(G__GATE);
    constant B__FLAG := same__gate(AND__GATE) != G__GATE;
    constant C__FLAG := same__gate(G__GATE) == same__gate(OR__GATE);
    start context_all if A__FLAG and B__FLAG and C__FLAG {
        write_output(\"same\\n\");
        leave context_all;
    } else {
        write_output(\"different\\n\");
        leave context_all;
    } end context_all;
    return;
} end main;
";
        assert_eq!(typed(src).unwrap(), "same\n");
    }

    #[test]
    fn choice_and_on_errors() {
        // Every member exactly once, with no `else`.
        let cases = main_with(
            "    variable kind__gate := AND__GATE;
    start context_a on kind__gate {
        AND__GATE, AND__GATE {
            leave context_a;
        }
        XOR__GATE {
            leave context_a;
        }
        null {
            leave context_a;
        }
    } end context_a;
",
        );
        let d = super::front_end_with(&cases, &types()).1;
        let c: Vec<_> = d.iter().map(|d| d.code).collect();
        assert_eq!(c, vec!["L0811", "L0811", "L0811"], "{d:#?}");
        let whole = d.iter().find(|d| d.message.contains("missing")).unwrap();
        assert!(
            whole.message.contains("missing `OR__GATE`, `NOT__GATE`")
                && whole.message.contains("more than once: `AND__GATE`"),
            "{}",
            whole.message
        );
        let with_else = main_with(
            "    variable kind__gate := AND__GATE;
    start context_a on kind__gate {
        AND__GATE {
            leave context_a;
        }
        else {
            leave context_a;
        }
    } end context_a;
",
        );
        assert!(typed_codes(&with_else).contains(&"L0811"));
        // Branches end in leave, restart, or return.
        let open = main_with(
            "    variable kind__gate := AND__GATE;
    start context_a on kind__gate {
        AND__GATE, OR__GATE, NOT__GATE {
            write_output(\"1\\n\");
        }
    } end context_a;
",
        );
        assert_eq!(typed_codes(&open), vec!["L0502"]);
        // `on` needs a choice or a nullable value.
        let plain = main_with(
            "    variable n__count_i range ? := 1__count_i;
    start context_a on n__count_i {
        null {
            leave context_a;
        }
    } end context_a;
",
        );
        assert!(typed_codes(&plain).contains(&"L0812"));
        // No arithmetic and no ordering on choices.
        let arithmetic = main_with(
            "    variable kind__gate := AND__GATE;
    variable a__count_i[3__count_i] range ? := { all := 0 };
    write_output(kind__gate + 1__count_i);
    write_output(kind__gate < OR__GATE);
    write_output(minimum(kind__gate, OR__GATE));
    write_output(\"{a__count_i[kind__gate]}\");
    write_output(\"\\n\");
    write_output(kind__gate == 1__count_i);
",
        );
        assert_eq!(
            typed_codes(&arithmetic),
            vec!["L0810", "L0810", "L0810", "L0810", "L0828", "L0810"]
        );
        // Choice values take no representation letter.
        assert!(typed_codes(
            "variable kind__gate_i range -1_000_000_000__gate_i .. 1_000_000_000__gate_i := AND__GATE;\n"
        )
        .contains(&"L0409"));
    }

    #[test]
    fn nullable_values() {
        let (src, out) = nullables_program();
        assert_eq!(typed(&src).unwrap(), out);
    }

    /// Nullable values, `on`, `is null`, guards, and `null :=` (R82, R91,
    /// R94), with the program's output.
    pub(crate) fn nullables_program() -> (String, &'static str) {
        let src = format!(
            "constant SAMPLE_VALUES__COUNT_I[4__count_i] := {{
    5__count_i,
    6__count_i,
    7__count_i,
    8__count_i,
}};
constant PRESENT__COUNT_I := 7__count_i;
constant ABSENT__COUNT_I := 9__count_i;
constant MARK_OFFSET__COUNT_I := 100__count_i;
constant DOUBLING__COUNT_I := 2__count_i;
constant NOT_FOUND_MARK__COUNT_I := -2__count_i;
constant NULL_MARK__COUNT_I := -3__count_i;
constant GUESS__COUNT_I := 4__count_i;
constant SMALL_LIMIT__COUNT_I := 3__count_i;
constant LARGE_LIMIT__COUNT_I := 10__count_i;
constant MISSING_MARK__COUNT_I := 7__count_i;
constant BEST_LAP__COUNT_I := 3__count_i;
function find__count_i_n(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i, wanted__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    start loop_each for value__count_i in values__count_i {{
        start context_hit if value__count_i == wanted__count_i {{
            return loop_each.restarts();
        }} end context_hit;
        restart loop_each;
    }} end loop_each;
    return null;
}} end find__count_i_n;
function plus_one__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    return value__count_i + 1__count_i;
}} end plus_one__count_i;
{}",
            main_with_show(
                "    variable values__count_i[4__count_i] range ? := SAMPLE_VALUES__COUNT_I;
    variable where__count_i_n range ? := find__count_i_n(values__count_i, PRESENT__COUNT_I);
    variable seen__flag_n := null;
    variable nothing__count_i_n[2__count_i] range ? := { all := null };
    variable my__car := car {
        front__wheel_state := wheel_state {
            speed__count_i := 1__count_i,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := { all := 0 },
        name__text := \"car\",
        best__count_i_n := null,
    };
    variable other__car := my__car;
    start context_found on where__count_i_n {
        null {
            write_output(\"0\\n\");
            leave context_found;
        }
        not null {
            write_output(where__count_i_n + MARK_OFFSET__COUNT_I);
            write_output(\"\\n\");
            leave context_found;
        }
    } end context_found;
    where__count_i_n := find__count_i_n(values__count_i, ABSENT__COUNT_I);
    start context_shown_39 if where__count_i_n is null {
        write_output(\"true\\n\");
        leave context_shown_39;
    } else {
        write_output(\"false\\n\");
        leave context_shown_39;
    } end context_shown_39;
    start context_shown_40 if where__count_i_n is not null {
        write_output(\"true\\n\");
        leave context_shown_40;
    } else {
        write_output(\"false\\n\");
        leave context_shown_40;
    } end context_shown_40;
    show_count(where__count_i_n, -1__count_i);
    start context_check if where__count_i_n is not null {
        write_output(where__count_i_n * DOUBLING__COUNT_I);
        leave context_check;
    } else {
        // not found
        write_output(\"{NOT_FOUND_MARK__COUNT_I}\\n\");
        leave context_check;
    } end context_check;
    where__count_i_n := GUESS__COUNT_I;
    start context_first if where__count_i_n is null {
        write_output(\"{NULL_MARK__COUNT_I}\\n\");
        leave context_first;
    } else if where__count_i_n > SMALL_LIMIT__COUNT_I {
        write_output(\"{where__count_i_n.plus_one__count_i()}\");
        write_output(\"\\n\");
        leave context_first;
    } else {
        // small
        write_output(\"{where__count_i_n}\\n\");
        leave context_first;
    } end context_first;
    start context_shown_46 if (where__count_i_n is not null) and (where__count_i_n > 1__count_i) {
        write_output(\"true\\n\");
        leave context_shown_46;
    } else {
        write_output(\"false\\n\");
        leave context_shown_46;
    } end context_shown_46;
    start context_shown_47 if (where__count_i_n is null) or (where__count_i_n > LARGE_LIMIT__COUNT_I) {
        write_output(\"true\\n\");
        leave context_shown_47;
    } else {
        write_output(\"false\\n\");
        leave context_shown_47;
    } end context_shown_47;
    null := find__count_i_n(values__count_i, PRESENT__COUNT_I);
    seen__flag_n := true;
    start context_seen if seen__flag_n is not null {
        start context_shown_49 if seen__flag_n {
            write_output(\"true\\n\");
            leave context_shown_49;
        } else {
            write_output(\"false\\n\");
            leave context_shown_49;
        } end context_shown_49;
        leave context_seen;
    } end context_seen;
    show_count(nothing__count_i_n[first], MISSING_MARK__COUNT_I);
    my__car.best__count_i_n := BEST_LAP__COUNT_I;
    start context_best if my__car.best__count_i_n is not null {
        write_output(my__car.best__count_i_n + 1__count_i);
        write_output(\"\\n\");
        leave context_best;
    } end context_best;
    other__car := my__car;
    other__car.best__count_i_n := null;
    start context_shown_51 if other__car == my__car {
        write_output(\"true\\n\");
        leave context_shown_51;
    } else {
        write_output(\"false\\n\");
        leave context_shown_51;
    } end context_shown_51;
",
            )
        );
        (
            src,
            "102\ntrue\nfalse\n-1\n-2\n5\ntrue\nfalse\ntrue\n7\n4\nfalse\n",
        )
    }

    #[test]
    fn nullable_errors() {
        let header = "function find__count_i_n(wanted__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return null;
} end find__count_i_n;
function plus_one__count_i(value__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return value__count_i + 1__count_i;
} end plus_one__count_i;
";
        let check = |body: &str| typed_codes(&format!("{header}{}", main_with(body)));
        // `null` only goes in nullable names.
        assert_eq!(
            check("    variable n__count_i range ? := null;\n"),
            vec!["L0813"]
        );
        assert_eq!(
            check("    write_output(null + 1__count_i);\n"),
            vec!["L0813"]
        );
        // Tests are `is null` / `is not null`.
        assert_eq!(
            check("    variable n__count_i_n range ? := null;\n    write_output(n__count_i_n == null);\n    write_output(null != n__count_i_n);\n"),
            vec!["L0814", "L0814"]
        );
        // Using a nullable value without a check: arithmetic, a parameter
        // that isn't nullable, an index, a condition, a plain variable.
        let unchecked = check(
            "    variable n__count_i_n range ? := find__count_i_n(1__count_i);
    variable flag__flag_n := null;
    variable m__count_i range ? := n__count_i_n;
    variable a__count_i[3__count_i] range ? := { all := 0 };
    write_output(n__count_i_n + 1__count_i);
    write_output(\"{plus_one__count_i(n__count_i_n)}\");
    write_output(\"\\n\");
    write_output(\"{a__count_i[first + n__count_i_n]}\");
    write_output(\"\\n\");
    start context_a if flag__flag_n {
        leave context_a;
    } end context_a;
    write_output(\"{n__count_i_n.plus_one__count_i()}\");
    write_output(\"\\n\");
",
        );
        assert_eq!(unchecked, vec!["L0815"; 6], "{unchecked:?}");
        // A check doesn't hold where the variable is assigned, nor for
        // array elements, nor after a `leave ... if x is null;` once the
        // variable may be assigned again.
        let lost = check(
            "    variable n__count_i_n range ? := find__count_i_n(1__count_i);
    variable a__count_i_n[2__count_i] range ? := { all := null };
    start context_a if n__count_i_n is not null {
        n__count_i_n := null;
        write_output(n__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
    start context_b if a__count_i_n[first] is not null {
        write_output(a__count_i_n[first] + 1__count_i);
        leave context_b;
    } end context_b;
    start context_c {
        leave context_c if n__count_i_n is null;
        n__count_i_n := find__count_i_n(0);
        write_output(n__count_i_n + 1__count_i);
        leave context_c;
    } end context_c;
",
        );
        assert_eq!(lost, vec!["L0815"; 3], "{lost:?}");
        let d = super::front_end_with(
            &format!(
                "{header}{}",
                main_with(
                    "    variable n__count_i_n range ? := find__count_i_n(1__count_i);
    start context_a if n__count_i_n is not null {
        n__count_i_n := null;
        write_output(n__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
"
                )
            ),
            &types(),
        )
        .1;
        let help = d[0].help.as_deref().unwrap();
        assert!(
            help.contains("may be assigned before this point")
                && help.contains("check it again after it")
                && !help.contains("constant"),
            "{help}"
        );
        // `is null` needs a nullable value.
        assert_eq!(
            check("    variable n__count_i range ? := 1__count_i;\n    write_output(n__count_i is null);\n"),
            vec!["L0816"]
        );
        // `on` a nullable needs both cases, once each, and a name.
        let on = check(
            "    variable n__count_i_n range ? := null;
    start context_a on n__count_i_n {
        null {
            leave context_a;
        }
    } end context_a;
    start context_b on find__count_i_n(0) {
        null {
            leave context_b;
        }
        not null {
            leave context_b;
        }
    } end context_b;
",
        );
        assert_eq!(on, vec!["L0811", "L0812"], "{on:?}");
        // `null :=` discards a function's result, and only that.
        assert_eq!(check("    find__count_i_n(1__count_i);\n"), vec!["L0612"]);
        assert!(check("    null := find__count_i_n(1__count_i);\n").is_empty());
        assert_eq!(
            check("    null := 0;\n    null := write_output(\"1\");\n"),
            vec!["L0817", "L0817"]
        );
        // A nullable result needs a nullable name.
        assert_eq!(
            check("    variable n__count_i range ? := find__count_i_n(1__count_i);\n"),
            vec!["L0815"]
        );
        // Names: `n` goes before a number's letter; `_n` on others.
        assert_eq!(
            check("    variable a__count_n := null;\n    variable b__flag_i_n := null;\n"),
            vec!["L0409", "L0409"]
        );
    }

    /// A walk over nullable values (R82, L0815): the proof from the
    /// context's condition covers the reads before the assignment, and the
    /// right side of the assignment itself.
    const NULL_WALK: &str = "constant END__COUNT_I := 5__count_i;
constant SECOND_START__COUNT_I := 2__count_i;
constant SCALE__COUNT_I := 10__count_i;
function next__count_i_n(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    start context_end if x__count_i >= END__COUNT_I {
        return null;
    } end context_end;
    return x__count_i + 1__count_i;
} end next__count_i_n;
procedure main(void) {
    variable x__count_i_n range ? := 1__count_i;
    variable total__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_walk if x__count_i_n is not null {
        total__count_i := total__count_i + x__count_i_n;
        x__count_i_n := next__count_i_n(x__count_i_n);
        restart loop_walk;
    } end loop_walk;
    write_output(\"{total__count_i}\\n\");
    x__count_i_n := SECOND_START__COUNT_I;
    start context_on on x__count_i_n {
        null {
            leave context_on;
        }
        not null {
            write_output(x__count_i_n * SCALE__COUNT_I);
            write_output(\"\\n\");
            x__count_i_n := x__count_i_n + 1__count_i;
            show_count(x__count_i_n, 0);
            leave context_on;
        }
    } end context_on;
    return;
} end main;
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output(\"{if_null__count_i}\\n\");
            leave context_show;
        }
        not null {
            write_output(\"{n__count_i_n}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output(\"{if_null__count_i}\\n\");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output(\"{N__COUNT_I}\\n\");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;
";

    #[test]
    fn null_proofs_last_until_the_first_assignment() {
        assert_eq!(run(NULL_WALK).unwrap(), "15\n20\n3\n");
        let header = "function next__count_i_n(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return null;
} end next__count_i_n;
variable shared__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i := 1__count_i;
constant ROUNDS__COUNT_I := 3__count_i;
procedure touch(void) {
    shared__count_i_n := null;
    return;
} end touch;
";
        let check = |body: &str| codes(&format!("{header}{}", main_with(body)));
        // Reads after the assignment are not covered, to the end of the
        // branch, even inside a later context.
        let after = check(
            "    variable x__count_i_n range ? := 1__count_i;
    start context_a if x__count_i_n is not null {
        write_output(x__count_i_n + 1__count_i);
        x__count_i_n := next__count_i_n(x__count_i_n);
        write_output(x__count_i_n + 1__count_i);
        start context_b if true {
            write_output(x__count_i_n + 1__count_i);
            leave context_b;
        } end context_b;
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(after, vec!["L0815", "L0815"], "{after:?}");
        // A nested context that assigns anywhere inside it ends the proof
        // before it: its reads come before the assignment only on the
        // first run.
        let nested = check(
            "    variable x__count_i_n range ? := 1__count_i;
    start context_a if x__count_i_n is not null {
        start loop_loop if loop_loop.restarts() < ROUNDS__COUNT_I {
            write_output(x__count_i_n + 1__count_i);
            x__count_i_n := null;
            restart loop_loop;
        } end loop_loop;
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(nested, vec!["L0815"], "{nested:?}");
        // `x := x.f();` stores to `x`: its receiver is still
        // covered, the reads after it are not.
        let method = check(
            "    variable x__count_i_n range ? := 1__count_i;
    start context_a if x__count_i_n is not null {
        x__count_i_n := x__count_i_n.next__count_i_n();
        write_output(x__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(method, vec!["L0815"], "{method:?}");
        // Reads in a statement that assigns, other than the right side of
        // the assignment itself, are not covered: here a condition.
        let condition = check(
            "    variable x__count_i_n range ? := 1__count_i;
    variable a__count_i_n[3__count_i] range ? := { all := null };
    start context_a if x__count_i_n is not null {
        a__count_i_n[first + x__count_i_n] := x__count_i_n;
        start context_b if x__count_i_n > 0 {
            x__count_i_n := null;
            leave context_b;
        } end context_b;
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(condition, vec!["L0815"], "{condition:?}");
        // A module-level variable's proof ends at a procedure call.
        let global = check(
            "    start context_a if shared__count_i_n is not null {
        write_output(shared__count_i_n + 1__count_i);
        touch();
        write_output(shared__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(global, vec!["L0815"], "{global:?}");
        // A new check after the assignment proves it again.
        let again = check(
            "    variable x__count_i_n range ? := 1__count_i;
    start context_a if x__count_i_n is not null {
        x__count_i_n := next__count_i_n(x__count_i_n);
        start context_b if x__count_i_n is not null {
            write_output(x__count_i_n + 1__count_i);
            leave context_b;
        } end context_b;
        leave context_a;
    } end context_a;
",
        );
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn recipe_rules() {
        let codes_for = |recipe: &str, src: &str| -> Vec<&'static str> {
            let r = vec![super::Recipe {
                file: "bad.recipe".into(),
                source: recipe.into(),
            }];
            super::front_end_with(src, &r)
                .1
                .iter()
                .map(|d| d.code)
                .collect()
        };
        // Recipes hold only records and choices, and those live only there.
        assert_eq!(
            codes_for("constant A__COUNT_I := 1__count_i;\n", ""),
            vec!["L0801"]
        );
        assert_eq!(
            codes_for(
                "",
                "record pair {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\n"
            ),
            vec!["L0802"]
        );
        // Type names, members, emptiness, and containment.
        assert_eq!(
            codes_for(
                "record pair__thing {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\nchoice empty {\n}\n",
                ""
            ),
            vec!["L0803", "L0803"]
        );
        assert_eq!(
            codes_for("record node {\n    next__node;\n}\n", ""),
            vec!["L0803"]
        );
        assert_eq!(
            codes_for("choice gate {\n    AND__GATE,\n    OR__DOOR,\n}\n", ""),
            vec!["L0804"]
        );
        assert_eq!(
            codes_for("choice gate {\n    AND__GATE,\n    and__gate,\n}\n", ""),
            vec!["L0901", "L0604"]
        );
        assert_eq!(
            codes_for(
                "record Wheel_State {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\n",
                ""
            ),
            vec!["L0906"]
        );
        assert_eq!(
            codes_for(
                "record pair {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n    A__COUNT_I range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n    b__count;\n}\n",
                ""
            ),
            vec!["L0902", "L0604", "L0409"]
        );
        // Recipe problems name the recipe file.
        let r = vec![super::Recipe {
            file: "bad.recipe".into(),
            source: "record pair {\n    a__count;\n}\n".into(),
        }];
        let d = super::front_end_with("", &r).1;
        assert_eq!(d[0].file.as_deref(), Some("bad.recipe"));
        assert_eq!(d[0].span.line, 2);
        let shown = super::render(&d[0], "main.lane", "", &r);
        assert!(shown.contains("--> bad.recipe:2:5"), "{shown}");
        assert!(shown.contains("a__count;"), "{shown}");
        // A record value is lower case like every variable (R79, LN-003):
        // capitalized words are a casing warning.
        let names = "variable Front__Wheel_State := wheel_state {
    speed__count_i := 0,
    slip__count_i := 0,
    brake__flag := false,
};
variable count__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
";
        assert_eq!(typed_codes(names), vec!["L0902"]);
        // A record unit takes no representation letter.
        assert_eq!(
            typed_codes(
                "procedure f(void) {\n    variable w__wheel_state_i range ? := 0;\n    return;\n} end f;\n"
            ),
            vec!["L0409"]
        );
    }

    #[test]
    fn recipes_are_loaded_from_the_program_folder() {
        let dir = std::env::temp_dir().join(format!("lane-recipes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.recipe"), "choice gate {\n    AND__GATE,\n}\n").unwrap();
        std::fs::write(
            dir.join("a.recipe"),
            "record pair {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("notes.txt"), "not a recipe").unwrap();
        let recipes = super::load_recipes(&dir.join("main.lane")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let files: Vec<String> = recipes
            .iter()
            .map(|r| r.file.rsplit(['/', '\\']).next().unwrap().to_string())
            .collect();
        assert_eq!(files, vec!["a.recipe", "b.recipe"]);
    }

    /// The native back end compiles them too (`native/differential.rs`
    /// runs the programs and compares them with the VM on Windows).
    #[test]
    fn records_choices_and_nullables_compile_natively() {
        let mut programs: Vec<String> = record_programs().into_iter().map(|p| p.0).collect();
        programs.extend([
            methods_program().0,
            choices_program().0,
            nullables_program().0,
        ]);
        for src in programs {
            let (program, diags) = super::front_end_with(&src, &types());
            assert!(diags.is_empty(), "{diags:#?}");
            if let Err(e) = crate::native::codegen::build(&program, "main", "main.lane", &src) {
                panic!("{}", crate::diag::render_human(&e, "main.lane", &src));
            }
        }
    }

    #[test]
    fn aoc_days_6_7_and_9_use_records_collections_and_views() {
        // The puzzles' worked examples are in the private Advent of Code
        // project (`testdata/examples`), not here.
        let (Some(day06), Some(day07), Some(day09)) = (
            crate::test_projects::aoc_example("day06"),
            crate::test_projects::aoc_example("day07"),
            crate::test_projects::aoc_example("day09"),
        ) else {
            return;
        };
        if crate::test_projects::project_dir("advent-of-code/2015").is_none() {
            return;
        }
        let answer = |name: &str| crate::test_projects::aoc_answer(name).unwrap();
        let dir = std::env::temp_dir().join(format!("lane-aoc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("input_day06.txt"), day06).unwrap();
        assert_eq!(
            run_day("06", "solve", dir.clone()).unwrap(),
            answer("day06")
        );
        std::fs::write(dir.join("input_day07.txt"), day07).unwrap();
        std::fs::write(dir.join("input_day09.txt"), day09).unwrap();
        let results = (
            run_day("07", "example", dir.clone()),
            run_day("07", "solve", dir.clone()),
            run_day("09", "solve", dir.clone()),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(results.0.unwrap(), answer("day07_wires"));
        // The example has no wire a, so there is no answer (R91: no
        // default).
        assert_eq!(results.1.unwrap(), answer("day07_no_a"));
        assert_eq!(results.2.unwrap(), answer("day09"));
    }

    /// Run day `day` of AoC 2015 as it is on disk, with its project (its
    /// recipes and the shared `common::parsing` module), reading its input
    /// from `dir`, on the VM and natively; they must agree exactly.
    fn run_day(
        day: &str,
        entry: &str,
        dir: std::path::PathBuf,
    ) -> Result<String, Vec<&'static str>> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../projects/advent-of-code/2015")
            .join(format!("day{day}.lane"));
        let source = std::fs::read_to_string(&path).unwrap();
        let loaded = super::project::load(&path, &source).unwrap();
        let sources = &loaded.sources;
        let (out, r) = crate::native::agree::vm_and_native(
            loaded.program.clone(),
            loaded.diags.clone(),
            sources.file_table(),
            entry,
            &dir,
            &|d| sources.render(d),
        );
        r.map(|_| out)
            .map_err(|d| d.iter().map(|d| d.code).collect::<Vec<_>>())
    }

    #[test]
    fn character_rows_in_a_list_are_full_on_both_engines() {
        // A row of a character array is filled only by a literal of its
        // length (LN-234, L0244); text has one size (L0243).
        let short = "procedure main(void) {
    variable r__character[x: 2__count_i][y: 4__count_i] := {
        \"ab\",
        \"cdef\",
    };
    return;
} end main;
";
        assert_eq!(codes(short), vec!["L0244"]);
        assert_eq!(
            codes("procedure main(void) {\n    variable r__text[x: 2__count_i][y: 4__count_i] := { all := \" \" };\n    return;\n} end main;\n")[0],
            "L0243"
        );
        let out = run("constant LAST_COLUMN__COUNT_I := 3__count_i;
procedure main(void) {
    variable r__character[x: 2__count_i][y: 4__count_i] := {
        \"abcd\",
        \"c  d\",
    };
    write_output(\"{r__character[x: first + 1__count_i].capacity()}\");
    write_output(\"\\n\");
    start context_shown_4 if r__character[x: first + 1__count_i][y: first + LAST_COLUMN__COUNT_I] == \"d\" {
        write_output(\"true\\n\");
        leave context_shown_4;
    } else {
        write_output(\"false\\n\");
        leave context_shown_4;
    } end context_shown_4;
    return;
} end main;
")
        .unwrap();
        assert_eq!(
            out,
            "4
true
"
        );
    }

    // ----- named text types, collections, views, text helpers -------------
    // (R84, R85, R88, R92, R95)

    const MORE_TYPES: &str = "type wire_name is text[2__count_i];
unit volts;

record point {
    x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    y__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}

record link {
    from__wire_name;
    to__wire_name_n;
}
";

    /// The test types plus a named text type and two more records.
    pub(crate) fn more() -> Vec<super::Recipe> {
        let mut r = types();
        r.push(super::Recipe {
            file: "more.recipe".into(),
            source: MORE_TYPES.into(),
        });
        r
    }

    fn more_run(src: &str) -> Result<String, Vec<&'static str>> {
        run_in(&more(), src, "main", std::path::PathBuf::from("."))
    }

    fn more_codes(src: &str) -> Vec<&'static str> {
        super::front_end_with(src, &more())
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    }

    /// Codes for a recipe on its own (and an empty program).
    fn recipe_codes(recipe: &str) -> Vec<&'static str> {
        let r = vec![super::Recipe {
            file: "bad.recipe".into(),
            source: recipe.into(),
        }];
        super::front_end_with("", &r)
            .1
            .iter()
            .map(|d| d.code)
            .collect()
    }

    /// Named text types (R95), with their output (natively too).
    pub(crate) fn named_text_program() -> (String, &'static str) {
        let src = main_with(
            "    variable name__wire_name := \"a\";
    variable names__wire_name[2__count_i] := { all := \"b\" };
    variable link__link := link {
        from__wire_name := \"e\",
        to__wire_name_n := null,
    };
    variable maybe__wire_name_n := null;
    write_output(\"{name__wire_name.capacity()}\");
    write_output(\"\\n\");
    write_output(\"{name__wire_name.used()}\");
    write_output(\"\\n\");
    start context_shown_22 if name__wire_name == \"a\" {
        write_output(\"true\\n\");
        leave context_shown_22;
    } else {
        write_output(\"false\\n\");
        leave context_shown_22;
    } end context_shown_22;
    name__wire_name := \"xy\";
    write_output(\"{name__wire_name}\\n\");
    name__wire_name := \"q\";
    start context_shown_26 if name__wire_name == \"q\" {
        write_output(\"true\\n\");
        leave context_shown_26;
    } else {
        write_output(\"false\\n\");
        leave context_shown_26;
    } end context_shown_26;
    names__wire_name[first + 1__count_i] := \"cd\";
    start context_shown_27 if names__wire_name[first] == \"b\" {
        write_output(\"true\\n\");
        leave context_shown_27;
    } else {
        write_output(\"false\\n\");
        leave context_shown_27;
    } end context_shown_27;
    write_output(names__wire_name[first + 1__count_i]);
    write_output(\"\\n\");
    link__link.to__wire_name_n := \"fg\";
    write_output(\"link {{ from__wire_name := {link__link.from__wire_name}, to__wire_name_n := \");
    start context_shown_to on link__link.to__wire_name_n {
        null {
            write_output(\"null\");
            leave context_shown_to;
        }
        not null {
            write_output(\"{link__link.to__wire_name_n}\");
            leave context_shown_to;
        }
    } end context_shown_to;
    write_output(\" }}\\n\");
    start context_to on link__link.to__wire_name_n {
        null {
            leave context_to;
        }
        not null {
            start context_shown_37 if link__link.to__wire_name_n == \"fg\" {
                write_output(\"true\\n\");
                leave context_shown_37;
            } else {
                write_output(\"false\\n\");
                leave context_shown_37;
            } end context_shown_37;
            leave context_to;
        }
    } end context_to;
    start context_shown_38 if maybe__wire_name_n is null {
        write_output(\"true\\n\");
        leave context_shown_38;
    } else {
        write_output(\"false\\n\");
        leave context_shown_38;
    } end context_shown_38;
",
        );
        (
            src,
            "2\n1\ntrue\nxy\ntrue\ntrue\ncd\n\
             link { from__wire_name := e, to__wire_name_n := fg }\ntrue\ntrue\n",
        )
    }

    /// A function whose parameter is a named text type.
    pub(crate) const SECOND_CHARACTER: &str = "function second__character(name__wire_name) {
    return name__wire_name[first + 1__count_i];
} end second__character;
";

    /// A parameter of a named text type is fitted to it on the way in.
    pub(crate) fn named_text_parameter_program() -> String {
        format!(
            "{SECOND_CHARACTER}{}",
            main_with(
                "    start context_space if second__character(\"xy\") == \"y\" {\n        write_output(\"true\\n\");\n        leave context_space;\n    } else {\n        write_output(\"false\\n\");\n        leave context_space;\n    } end context_space;\n    write_output(second__character(\"qr\"));\n    write_output(\"\\n\");\n"
            )
        )
    }

    /// Text that doesn't fit a named text type: a parameter, then an
    /// assignment (L1011 for both).
    pub(crate) fn named_text_too_long() -> [String; 2] {
        [
            format!(
                "{SECOND_CHARACTER}{}",
                main_with("    write_output(second__character(\"qrs\"));\n")
            ),
            main_with("    variable name__wire_name := \"a\";\n    name__wire_name := \"abc\";\n"),
        ]
    }

    #[test]
    fn named_text_types() {
        let (src, out) = named_text_program();
        assert_eq!(more_run(&src).unwrap(), out);
        assert_eq!(
            more_run(&named_text_parameter_program()).unwrap(),
            "true\nr\n"
        );
        // Text never silently loses characters.
        for src in named_text_too_long() {
            assert_eq!(more_run(&src).unwrap_err(), vec!["L1011"]);
        }
        assert_eq!(
            more_codes(&main_with("    variable name__wire_name := \"abc\";\n")),
            vec!["L0620"]
        );
        // A named text type takes no representation letter.
        assert_eq!(
            more_codes(&main_with(
                "    variable name__wire_name_i range ? := \"a\";\n"
            )),
            vec!["L0409"]
        );
        // The declaration: from `text`, a positive size, a name that can't
        // be mistaken for a unit, and only in a recipe. Its name is
        // lower case like every type's (LN-1317): a capital is a
        // warning, as for a record.
        assert_eq!(
            recipe_codes("type Wire_Name is text[2__count_i];\n"),
            vec!["L0906"]
        );
        assert!(recipe_codes("type wire_name is text[2__count_i];\n").is_empty());
        for bad in [
            "type count_i is text[2__count_i];\n",
            "type flag is text[2__count_i];\n",
            "type point_set is text[2__count_i];\n",
            "type tag is count[2__count_i];\n",
            "type tag is text[0];\n",
        ] {
            assert_eq!(recipe_codes(bad), vec!["L0819"], "{bad}");
        }
        assert_eq!(
            recipe_codes("type tag is text[2__count_i];\nrecord tag {\n    a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\n"),
            vec!["L0604"]
        );
        assert!(codes("type tag is text[2__count_i];\n").contains(&"L0802"));
    }

    /// Queues, sets, and maps (R92), with their output (natively too).
    pub(crate) fn collections_program() -> (String, &'static str) {
        let src = format!(
            "constant PENDING__COUNT_I_QUEUE[3__count_i] := {{
    5__count_i,
    6__count_i,
}};
constant FIRST_SEEN__COUNT_I_SET[8__count_i] := {{
    30__count_i,
    -4__count_i,
    12__count_i,
}};
constant CORNERS__POINT_SET[4__count_i] := {{
    point {{
        x__count_i := 2__count_i,
        y__count_i := 1__count_i,
    }},
    point {{
        x__count_i := 1__count_i,
        y__count_i := 5__count_i,
    }},
    point {{
        x__count_i := 1__count_i,
        y__count_i := 2__count_i,
    }},
}};
constant NEXT_TASK__COUNT_I := 7__count_i;
constant LATE_TASK__COUNT_I := 8__count_i;
constant SEEN_AGAIN__COUNT_I := 12__count_i;
constant NEVER_SEEN__COUNT_I := 5__count_i;
constant DIGIT_PLACE__COUNT_I := 10__count_i;
constant AB_SIGNAL__COUNT_I := 2__count_i;
constant X_SIGNAL__COUNT_I := 3__count_i;
function with_origin__point_set(points__point_set) {{
    variable result__point_set[4__count_i] := points__point_set;
    result__point_set := result__point_set.add(point {{
        x__count_i := 0,
        y__count_i := 0,
    }});
    return result__point_set;
}} end with_origin__point_set;
function total__count_i(numbers__count_i_queue range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for n__count_i in numbers__count_i_queue {{
        sum__count_i := sum__count_i + n__count_i;
        restart loop_each;
    }} end loop_each;
    return sum__count_i;
}} end total__count_i;
{}",
            main_with_show(
                "    variable todo__count_i_queue[3__count_i] range ? := PENDING__COUNT_I_QUEUE;
    variable empty__count_i_queue[2__count_i] range ? := {};
    variable seen__count_i_set[8__count_i] range ? := FIRST_SEEN__COUNT_I_SET;
    variable names__wire_name_set[4__count_i] := {
        \"b\",
        \"ab\",
        \"B\",
    };
    variable points__point_set[4__count_i] := CORNERS__POINT_SET;
    variable gates__gate_set[3__count_i] := {
        NOT__GATE,
        AND__GATE,
    };
    variable signals__wire_name_to_count_i_map[3__count_i] range ? := {};
    todo__count_i_queue := todo__count_i_queue.add(NEXT_TASK__COUNT_I);
    write_output(\"{{\");
    start loop_shown_43 for shown_43__count_i in todo__count_i_queue {
        start context_shown_44 if loop_shown_43.restarts() > 0 {
            write_output(\", \");
            leave context_shown_44;
        } end context_shown_44;
        write_output(\"{shown_43__count_i}\");
        restart loop_shown_43;
    } end loop_shown_43;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{todo__count_i_queue.used()}\");
    write_output(\"\\n\");
    write_output(\"{todo__count_i_queue.capacity()}\");
    write_output(\"\\n\");
    show_count(todo__count_i_queue.first(), 0);
    todo__count_i_queue := todo__count_i_queue.without_first();
    todo__count_i_queue := todo__count_i_queue.add(LATE_TASK__COUNT_I);
    show_count(todo__count_i_queue.first(), 0);
    show_count(todo__count_i_queue.last(), 0);
    todo__count_i_queue := todo__count_i_queue.without_last();
    write_output(\"{{\");
    start loop_shown_43_2 for shown_43__count_i in todo__count_i_queue {
        start context_shown_44_2 if loop_shown_43_2.restarts() > 0 {
            write_output(\", \");
            leave context_shown_44_2;
        } end context_shown_44_2;
        write_output(\"{shown_43__count_i}\");
        restart loop_shown_43_2;
    } end loop_shown_43_2;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{total__count_i(todo__count_i_queue)}\");
    write_output(\"\\n\");
    empty__count_i_queue := empty__count_i_queue.without_last();
    start context_shown_47 if empty__count_i_queue.last() is null {
        write_output(\"true\\n\");
        leave context_shown_47;
    } else {
        write_output(\"false\\n\");
        leave context_shown_47;
    } end context_shown_47;
    seen__count_i_set := seen__count_i_set.add(SEEN_AGAIN__COUNT_I);
    seen__count_i_set := seen__count_i_set.add(0);
    write_output(\"{{\");
    start loop_shown_63 for shown_63__count_i in seen__count_i_set {
        start context_shown_64 if loop_shown_63.restarts() > 0 {
            write_output(\", \");
            leave context_shown_64;
        } end context_shown_64;
        write_output(\"{shown_63__count_i}\");
        restart loop_shown_63;
    } end loop_shown_63;
    write_output(\"}}\");
    write_output(\"\\n\");
    show_index(seen__count_i_set.index_of(SEEN_AGAIN__COUNT_I), -1__count_i);
    start context_shown_51 if seen__count_i_set.index_of(NEVER_SEEN__COUNT_I) is null {
        write_output(\"true\\n\");
        leave context_shown_51;
    } else {
        write_output(\"false\\n\");
        leave context_shown_51;
    } end context_shown_51;
    show_count(seen__count_i_set.first(), 0);
    write_output(\"{{\");
    start loop_shown_52 for shown_52__wire_name in names__wire_name_set {
        start context_shown_53 if loop_shown_52.restarts() > 0 {
            write_output(\", \");
            leave context_shown_53;
        } end context_shown_53;
        write_output(\"{shown_52__wire_name}\");
        restart loop_shown_52;
    } end loop_shown_52;
    write_output(\"}}\");
    write_output(\"\\n\");
    points__point_set := points__point_set.with_origin__point_set();
    start loop_points for p__point in points__point_set {
        write_output((p__point.x__count_i * DIGIT_PLACE__COUNT_I) + p__point.y__count_i);
        write_output(\"\\n\");
        restart loop_points;
    } end loop_points;
    write_output(\"{{\");
    start loop_shown_56 for shown_56__gate in gates__gate_set {
        start context_shown_57 if loop_shown_56.restarts() > 0 {
            write_output(\", \");
            leave context_shown_57;
        } end context_shown_57;
        start context_shown_58 on shown_56__gate {
            AND__GATE {
                write_output(\"AND__GATE\");
                leave context_shown_58;
            }
            OR__GATE {
                write_output(\"OR__GATE\");
                leave context_shown_58;
            }
            NOT__GATE {
                write_output(\"NOT__GATE\");
                leave context_shown_58;
            }
        } end context_shown_58;
        restart loop_shown_56;
    } end loop_shown_56;
    write_output(\"}}\");
    write_output(\"\\n\");
    signals__wire_name_to_count_i_map := signals__wire_name_to_count_i_map.add(\"x\", 1__count_i);
    signals__wire_name_to_count_i_map := signals__wire_name_to_count_i_map.add(\"ab\", AB_SIGNAL__COUNT_I);
    signals__wire_name_to_count_i_map[\"x\"] := X_SIGNAL__COUNT_I;
    write_output(\"{{\");
    start loop_shown_69 for shown_69__wire_name in signals__wire_name_to_count_i_map {
        constant SHOWN_VALUE_69__COUNT_I_N := signals__wire_name_to_count_i_map[shown_69__wire_name];
        start context_shown_70 if loop_shown_69.restarts() > 0 {
            write_output(\", \");
            leave context_shown_70;
        } end context_shown_70;
        write_output(\"{shown_69__wire_name}\");
        write_output(\" := \");
        start context_shown_71 on SHOWN_VALUE_69__COUNT_I_N {
            null {
                write_output(\"null\");
                leave context_shown_71;
            }
            not null {
                write_output(\"{SHOWN_VALUE_69__COUNT_I_N}\");
                leave context_shown_71;
            }
        } end context_shown_71;
        restart loop_shown_69;
    } end loop_shown_69;
    write_output(\"}}\");
    write_output(\"\\n\");
    show_count(signals__wire_name_to_count_i_map[\"x\"], 0);
    start context_shown_64_2 if signals__wire_name_to_count_i_map[\"zz\"] is null {
        write_output(\"true\\n\");
        leave context_shown_64_2;
    } else {
        write_output(\"false\\n\");
        leave context_shown_64_2;
    } end context_shown_64_2;
    write_output(\"{signals__wire_name_to_count_i_map.used()}\");
    write_output(\"\\n\");
    start loop_keys for key__wire_name in signals__wire_name_to_count_i_map {
        write_output(\"{key__wire_name}\\n\");
        restart loop_keys;
    } end loop_keys;
    show_count(signals__wire_name_to_count_i_map.last(), 0);
    signals__wire_name_to_count_i_map := signals__wire_name_to_count_i_map.without_last();
    write_output(\"{{\");
    start loop_shown_69_2 for shown_69__wire_name in signals__wire_name_to_count_i_map {
        constant SHOWN_VALUE_69__COUNT_I_N := signals__wire_name_to_count_i_map[shown_69__wire_name];
        start context_shown_70_2 if loop_shown_69_2.restarts() > 0 {
            write_output(\", \");
            leave context_shown_70_2;
        } end context_shown_70_2;
        write_output(\"{shown_69__wire_name}\");
        write_output(\" := \");
        start context_shown_71_2 on SHOWN_VALUE_69__COUNT_I_N {
            null {
                write_output(\"null\");
                leave context_shown_71_2;
            }
            not null {
                write_output(\"{SHOWN_VALUE_69__COUNT_I_N}\");
                leave context_shown_71_2;
            }
        } end context_shown_71_2;
        restart loop_shown_69_2;
    } end loop_shown_69_2;
    write_output(\"}}\");
    write_output(\"\\n\");
",
            )
        );
        (
            src,
            "{5, 6, 7}\n3\n3\n5\n6\n8\n{6, 7}\n13\ntrue\n\
             {-4, 0, 12, 30}\n2\ntrue\n-4\n{B, ab, b}\n0\n12\n15\n21\n\
             {AND__GATE, NOT__GATE}\n{ab := 2, x := 3}\n3\ntrue\n2\nab\nx\n3\n{ab := 2}\n",
        )
    }

    #[test]
    fn queues_sets_and_maps() {
        let (src, out) = collections_program();
        assert_eq!(more_run(&src).unwrap(), out);
    }

    #[test]
    fn collection_errors() {
        let check = |body: &str| more_codes(&main_with(body));
        // Declarations: one capacity, starting empty or with items.
        assert_eq!(
            check("    variable q__count_i_queue range ? := {};\n"),
            vec!["L0820"]
        );
        assert_eq!(
            check("    variable q__count_i_queue[2__count_i][3__count_i] range ? := {};\n"),
            vec!["L0820"]
        );
        assert_eq!(
            check("    variable m__wire_name_to_count_i_map[2__count_i] range ? := {\n        \"a\",\n    };\n"),
            vec!["L0820"]
        );
        assert_eq!(
            check(
                "    variable q__count_i_queue[1__count_i] range ? := {\n        0,\n        1__count_i,\n    };\n"
            ),
            vec!["L0820"]
        );
        assert_eq!(
            check("    variable q__count_i_queue[2__count_i] range ? := { all := 0 };\n"),
            vec!["L0820"]
        );
        assert_eq!(
            more_codes("function f__count_i(q__count_i_queue[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return 1__count_i;\n} end f__count_i;\n"),
            vec!["L0820"]
        );
        assert_eq!(
            recipe_codes(
                "record bag {\n    items__count_i_queue[4__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i;\n}\n"
            ),
            vec!["L0820"]
        );
        // What a collection holds: exact keys, no nullable items, no
        // collections, sized text, and a representation letter.
        for bad in [
            "s__count_f_set",
            "m__count_i_map",
            "m__count_r_to_count_i_map",
            "q__text_queue",
            "q__count_ni_queue",
            "q__count_i_set_queue",
            "q__count_queue",
        ] {
            assert_eq!(
                check(&format!("    variable {bad}[2__count_i] := {{}};\n")),
                vec!["L0821"],
                "{bad}"
            );
        }
        // Values may carry error; only keys must be exact.
        assert!(check("    variable m__wire_name_to_volts_f_map[2__count_i] := {};\n").is_empty());
        // No collection holds fixed point yet (LN-108).
        for bad in [
            "s__count_q_set",
            "m__wire_name_to_volts_q_map",
            "q__count_q_queue",
        ] {
            let codes = check(&format!(
                "    variable {bad}[2__count_i] range 0 .. 9__count_i := {{}};\n"
            ));
            assert_eq!(codes.first(), Some(&"L0310"), "{bad}");
        }
        let header = "    variable q__count_i_queue[2__count_i] range ? := {};
    variable m__wire_name_to_point_map[2__count_i] := {};
    variable n__count_i range ? := 1__count_i;
";
        let with = |body: &str| check(&format!("{header}{body}"));
        assert!(with("").is_empty());
        // Methods belong to the right kinds. They change nothing, so a
        // change is an assignment, and the old takes and peeks name their
        // replacements.
        // A map's `add` takes a key and its value (LN-1524).
        assert_eq!(
            with("    m__wire_name_to_point_map := m__wire_name_to_point_map.add(1__count_i);\n"),
            vec!["L0618"]
        );
        assert_eq!(
            with("    write_output(q__count_i_queue.index_of(1__count_i) is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    write_output(q__count_i_queue.take_first() is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    null := q__count_i_queue.add(1__count_i);\n"),
            vec!["L0817"]
        );
        assert_eq!(
            with("    null := q__count_i_queue.first();\n"),
            vec!["L0817"]
        );
        assert_eq!(
            with("    n__count_i := n__count_i.add(1__count_i);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    write_output(q__count_i_queue[0]);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    m__wire_name_to_point_map[\"a\"].x__count_i := 1__count_i;\n"),
            vec!["L0822"]
        );
        assert_eq!(with("    q__count_i_queue.take_first();\n"), vec!["L0822"]);
        assert_eq!(
            with("    write_output(q__count_i_queue.peek_last() is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(with("    q__count_i_queue.first();\n"), vec!["L0612"]);
        assert_eq!(with("    q__count_i_queue.add(1);\n"), vec!["L0809"]);
        assert_eq!(
            with("    q__count_i_queue := q__count_i_queue.add();\n"),
            vec!["L0618"]
        );
        assert_eq!(
            with("    q__count_i_queue := q__count_i_queue.add(point {\n        x__count_i := 1__count_i,\n        y__count_i := 0,\n    });\n"),
            vec!["L0818"]
        );
        assert_eq!(
            with("    write_output(q__count_i_queue == q__count_i_queue);\n"),
            vec!["L0810"]
        );
        // A map's value may be missing.
        assert_eq!(
            with(
                "    variable x__count_i range ? := m__wire_name_to_point_map[\"a\"].x__count_i;\n"
            ),
            vec!["L0815"]
        );
        // Method names are reserved.
        assert_eq!(
            more_codes("procedure add(void) {\n    return;\n} end add;\n"),
            vec!["L0604"]
        );
        // Parameters are read-only, and functions don't change globals.
        assert_eq!(
            more_codes(
                "function second__count_i_n(q__count_i_queue range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    q__count_i_queue := q__count_i_queue.without_first();
    return q__count_i_queue.first();
} end second__count_i_n;
"
            ),
            vec!["L0606"]
        );
        assert_eq!(
            more_codes(
                "variable g__count_i_queue[2__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {};
function f__count_i(a__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    g__count_i_queue := g__count_i_queue.add(a__count_i);
    return 1__count_i;
} end f__count_i;
"
            ),
            vec!["L0614"]
        );
    }

    /// Programs that fill a collection (L1018), with the line that stops.
    pub(crate) fn full_collections() -> Vec<(String, u32)> {
        [
            ("    variable q__count_i_queue[1__count_i] range ? := {};\n    q__count_i_queue := q__count_i_queue.add(1__count_i);\n    q__count_i_queue := q__count_i_queue.add(0);\n", 4),
            ("    variable s__count_i_set[1__count_i] range ? := {};\n    s__count_i_set := s__count_i_set.add(1__count_i);\n    s__count_i_set := s__count_i_set.add(1__count_i);\n    s__count_i_set := s__count_i_set.add(0);\n", 5),
            ("    variable m__count_i_to_count_i_map[1__count_i] range ? := {};\n    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(1__count_i, 1__count_i);\n    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(0, 1__count_i);\n", 4),
            ("    variable big__count_i_queue[3__count_i] range ? := {\n        1__count_i,\n        0,\n        1__count_i,\n    };\n    variable small__count_i_queue[2__count_i] range ? := big__count_i_queue;\n", 7),
        ]
        .into_iter()
        .map(|(body, line)| (main_with(&format!("{body}    write_output(\"0\");\n")), line))
        .collect()
    }

    #[test]
    fn a_full_collection_stops_with_l1018() {
        for (src, _) in full_collections() {
            assert_eq!(more_run(&src).unwrap_err(), vec!["L1018"], "{src}");
        }
    }

    /// Views (R84), with their output (natively too).
    pub(crate) fn views_program() -> (String, &'static str) {
        let src = format!(
            "// Where the words of \"turn on 0,0\" are, and the grid's marks.
constant LINE_CAPACITY__COUNT_I := 16__count_i;
constant LINE_LENGTH__COUNT_I := 11__count_i;
constant VERB_LENGTH__COUNT_I := 4__count_i;
constant SWITCH_START__COUNT_I := 5__count_i;
constant SWITCH_LENGTH__COUNT_I := 2__count_i;
constant CORNER_START__COUNT_I := 8__count_i;
constant MARKED_COLUMN__COUNT_I := 2__count_i;
constant MARK__COUNT_I := 9__count_i;
constant WINDOW__COUNT_I := 3__count_i;
function count_spaces__count_i(text__text[]) range -1_000_000_000__count_i .. 1_000_000_000__count_i {{
    variable n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for c__character in text__text {{
        start context_space if c__character == \" \" {{
            n__count_i := n__count_i + 1__count_i;
            leave context_space;
        }} end context_space;
        restart loop_each;
    }} end loop_each;
    return n__count_i;
}} end count_spaces__count_i;
{}",
            main_with(
                "    variable line__text[LINE_CAPACITY__COUNT_I] := \"turn on 0,0\";
    variable word__text[6__count_i] := line__text[first + SWITCH_START__COUNT_I .. first + SWITCH_START__COUNT_I + (SWITCH_LENGTH__COUNT_I - 1__count_i)];
    variable grid__count_i[x: 2__count_i][y: 4__count_i] range ? := { all := 1__count_i };
    write_output(line__text[first + SWITCH_START__COUNT_I .. first + SWITCH_START__COUNT_I + (SWITCH_LENGTH__COUNT_I - 1__count_i)]);
    write_output(\"\\n\");
    start context_shown_16 if line__text[first + SWITCH_START__COUNT_I .. first + SWITCH_START__COUNT_I + (SWITCH_LENGTH__COUNT_I - 1__count_i)] == \"on\" {
        write_output(\"true\\n\");
        leave context_shown_16;
    } else {
        write_output(\"false\\n\");
        leave context_shown_16;
    } end context_shown_16;
    start context_shown_17 if line__text[first .. first + (VERB_LENGTH__COUNT_I - 1__count_i)] != \"togg\" {
        write_output(\"true\\n\");
        leave context_shown_17;
    } else {
        write_output(\"false\\n\");
        leave context_shown_17;
    } end context_shown_17;
    write_output(\"{count_spaces__count_i(line__text[first .. first + (CORNER_START__COUNT_I - 1__count_i)])}\");
    write_output(\"\\n\");
    write_output(\"{count_spaces__count_i(line__text[first + CORNER_START__COUNT_I .. last])}\");
    write_output(\"\\n\");
    write_output(\"{word__text}\\n\");
    write_output(\"{word__text.used()}\");
    write_output(\"\\n\");
    word__text := line__text[first .. first + (VERB_LENGTH__COUNT_I - 1__count_i)];
    write_output(\"{word__text}\\n\");
    write_output(\"{line__text[first + CORNER_START__COUNT_I .. last].capacity()}\");
    write_output(\"\\n\");
    start loop_letters for letter__character in line__text[first .. first + (VERB_LENGTH__COUNT_I - 1__count_i)] {
        write_output(\"{letter__character}\\n\");
        restart loop_letters;
    } end loop_letters;
    grid__count_i[x: first + 1__count_i][y: first + MARKED_COLUMN__COUNT_I] := MARK__COUNT_I;
    write_output(\"{{\");
    start loop_shown_25 for shown_25__count_i in grid__count_i[x: first + 1__count_i][y: first + 1__count_i .. first + WINDOW__COUNT_I] {
        start context_shown_26 if loop_shown_25.restarts() > 0 {
            write_output(\", \");
            leave context_shown_26;
        } end context_shown_26;
        write_output(\"{shown_25__count_i}\");
        restart loop_shown_25;
    } end loop_shown_25;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{line__text[first + LINE_LENGTH__COUNT_I .. first + (LINE_LENGTH__COUNT_I - 1__count_i)].capacity()}\");
    write_output(\"\\n\");
",
            )
        );
        (
            src,
            "on\ntrue\ntrue\n2\n0\non\n2\nturn\n3\nt\nu\nr\nn\n{1, 9, 1}\n0\n",
        )
    }

    /// Views outside their array (L1001 on line 4).
    pub(crate) fn views_out_of_bounds() -> Vec<String> {
        // The view's start and length are named after `main`, which keeps
        // the view on line 4; its start or length is held in a variable
        // whose range
        // allows a view inside the array, since one certain .. go past it
        // is a check error (L0726).
        [
            (
                "LATE_START__COUNT_I",
                "[first + at__count_i .. first + at__count_i + (LONG_LENGTH__COUNT_I - 1__count_i)]",
                "constant LATE_START__COUNT_I := 10__count_i;\nconstant LONG_LENGTH__COUNT_I := 7__count_i;\n",
            ),
            (
                "PAST_END__COUNT_I",
                "[first + at__count_i .. last]",
                "constant PAST_END__COUNT_I := 17__count_i;\n",
            ),
            (
                "-1__count_i",
                "[first + at__count_i .. first + at__count_i + (PAIR__COUNT_I - 1__count_i)]",
                "constant PAIR__COUNT_I := 2__count_i;\n",
            ),
            (
                "-1__count_i",
                "[first + PAIR__COUNT_I .. first + PAIR__COUNT_I + (at__count_i - 1__count_i)]",
                "constant PAIR__COUNT_I := 2__count_i;\n",
            ),
        ]
        .iter()
        .map(|(at, view, names)| {
            let body = format!(
                "    variable line__text[16__count_i] := \"turn on\";\n    variable at__count_i range -20__count_i .. 20__count_i := {at};\n    write_output(line__text{view});\n"
            );
            format!("{}{names}", main_with(&body))
        })
        .collect()
    }

    #[test]
    fn views() {
        let (src, out) = views_program();
        assert_eq!(more_run(&src).unwrap(), out);
        // Bounds are checked when the view is made.
        for src in views_out_of_bounds() {
            assert_eq!(more_run(&src).unwrap_err(), vec!["L1001"], "{src}");
        }
        // Views are read where they are written: never stored, returned,
        // or made from a single value. A view of a variable may be the
        // place of `:=`, which writes its array (R84, R113).
        let check = |body: &str| {
            more_codes(&main_with(&format!(
                "    variable line__text[16__count_i] := \"turn on\";\n{body}"
            )))
        };
        assert_eq!(
            check("    constant PAIR__COUNT_I := 2__count_i;\n    line__text[first .. first + (PAIR__COUNT_I - 1__count_i)] := \"ab\";\n"),
            Vec::<&str>::new()
        );
        // `[all]` last adds nothing: the dimension is whole when it is
        // left out; and `[first .. last]` is written `[all]`.
        assert_eq!(check("    write_output(line__text[all]);\n"), vec!["L0823"]);
        assert_eq!(
            check("    write_output(line__text[first .. last]);\n"),
            vec!["L0823", "L0823"]
        );
        // One bracket per dimension.
        assert_eq!(
            check("    write_output(line__text[first .. first][first]);\n"),
            vec!["L0609"]
        );
        // A list fills a view only when its lengths are known.
        assert_eq!(
            check("    variable at__count_i range 0 .. 2__count_i := 1__count_i;\n    line__text[first + at__count_i .. last] := {\n        \"a\",\n    };\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check("    line__text[first + 1__count_i .. last] := {\n        \"a\",\n    };\n"),
            vec!["L0601"]
        );
        // A parameter's view is read-only, as the parameter is.
        assert_eq!(
            more_codes("constant PAIR__COUNT_I := 2__count_i;\nprocedure f(t__text[]) {\n    t__text[first .. first + (PAIR__COUNT_I - 1__count_i)] := \"ab\";\n    return;\n} end f;\n"),
            vec!["L0606"]
        );
        assert_eq!(
            check("    variable c__character := line__text[first .. first];\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check(
                "    variable c__character := \"a\";\n    c__character := line__text[first .. first];\n"
            ),
            vec!["L0823"]
        );
        assert_eq!(
            check("    variable n__count_i range ? := 1__count_i;\n    write_output(\"{n__count_i[first .. first]}\");\n    write_output(\"\\n\");\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check("    start context_written_63 {\n        constant SHOWN_63__COUNT_I := character_code(line__text[first .. first]) + 1__count_i;\n        write_output(\"{SHOWN_63__COUNT_I}\");\n        leave context_written_63;\n    } end context_written_63;\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            more_codes("constant PAIR__COUNT_I := 2__count_i;\nfunction f__text(t__text[]) {\n    return t__text[first .. first + (PAIR__COUNT_I - 1__count_i)];\n} end f__text;\n"),
            vec!["L0823"]
        );
    }

    /// Run as `run_in` does (natively too, where native code supports the
    /// program, with the same rendered errors) and give the errors with
    /// their messages and places.
    fn run_errors(recipes: &[super::Recipe], src: &str) -> Vec<(&'static str, String, u32, u32)> {
        let (_, r) = run_shown(recipes, src, "main", ".".into());
        r.err()
            .unwrap_or_default()
            .iter()
            .map(|d| (d.code, d.message.clone(), d.span.line, d.span.col))
            .collect()
    }

    #[test]
    fn row_and_field_views_are_read_in_place() {
        // A view of a row, of a row of a row, and of an array field reads
        // the array in place (R84, 10.4): only the window is copied.
        let src = main_with(
            "    constant CUBE_FILL__COUNT_I := 4__count_i;
    constant LAPS__COUNT_I[3__count_i] := {
        3__count_i,
        6__count_i,
        9__count_i,
    };
    constant MARKED_COLUMN__COUNT_I := 2__count_i;
    constant NEXT_COLUMN__COUNT_I := 3__count_i;
    constant FIRST_MARK__COUNT_I := 7__count_i;
    constant SECOND_MARK__COUNT_I := 8__count_i;
    constant PAIR__COUNT_I := 2__count_i;
    constant LAST_ROW__COUNT_I := 2__count_i;
    constant LAST_CELL__COUNT_I := 2__count_i;
    constant CUBE_MARK__COUNT_I := 5__count_i;
    constant SECOND_WORD_START__COUNT_I := 5__count_i;
    constant SECOND_WORD_LENGTH__COUNT_I := 3__count_i;
    constant WINDOW__COUNT_I := 3__count_i;
    variable grid__count_i[x: 3__count_i][y: 5__count_i] range ? := { all := 0 };
    variable cube__count_i[x: 2__count_i][y: 2__count_i][z: 3__count_i] range ? := { all := CUBE_FILL__COUNT_I };
    variable my__car := car {
        front__wheel_state := wheel_state {
            speed__count_i := 1__count_i,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := LAPS__COUNT_I,
        name__text := \"lane car\",
        best__count_i_n := null,
    };
    grid__count_i[x: first + 1__count_i][y: first + MARKED_COLUMN__COUNT_I] := FIRST_MARK__COUNT_I;
    grid__count_i[x: first + 1__count_i][y: first + NEXT_COLUMN__COUNT_I] := SECOND_MARK__COUNT_I;
    write_output(\"{{\");
    start loop_shown_16 for shown_16__count_i in grid__count_i[x: first + 1__count_i][y: first + MARKED_COLUMN__COUNT_I .. first + MARKED_COLUMN__COUNT_I + (PAIR__COUNT_I - 1__count_i)] {
        start context_shown_17 if loop_shown_16.restarts() > 0 {
            write_output(\", \");
            leave context_shown_17;
        } end context_shown_17;
        write_output(\"{shown_16__count_i}\");
        restart loop_shown_16;
    } end loop_shown_16;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{{\");
    start loop_shown_19 for shown_19__count_i in grid__count_i[x: first + 1__count_i][y: first + NEXT_COLUMN__COUNT_I .. last] {
        start context_shown_20 if loop_shown_19.restarts() > 0 {
            write_output(\", \");
            leave context_shown_20;
        } end context_shown_20;
        write_output(\"{shown_19__count_i}\");
        restart loop_shown_19;
    } end loop_shown_19;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{grid__count_i[x: first + LAST_ROW__COUNT_I][y: first .. first - 1__count_i].capacity()}\");
    write_output(\"\\n\");
    cube__count_i[x: first + 1__count_i][y: first][z: first + LAST_CELL__COUNT_I] := CUBE_MARK__COUNT_I;
    write_output(\"{{\");
    start loop_shown_23 for shown_23__count_i in cube__count_i[x: first + 1__count_i][y: first][z: first + 1__count_i .. first + PAIR__COUNT_I] {
        start context_shown_24 if loop_shown_23.restarts() > 0 {
            write_output(\", \");
            leave context_shown_24;
        } end context_shown_24;
        write_output(\"{shown_23__count_i}\");
        restart loop_shown_23;
    } end loop_shown_23;
    write_output(\"}}\");
    write_output(\"\\n\");
    write_output(\"{{\");
    start loop_shown_26 for shown_26__count_i in my__car.history__count_i[first + 1__count_i .. first + PAIR__COUNT_I] {
        start context_shown_27 if loop_shown_26.restarts() > 0 {
            write_output(\", \");
            leave context_shown_27;
        } end context_shown_27;
        write_output(\"{shown_26__count_i}\");
        restart loop_shown_26;
    } end loop_shown_26;
    write_output(\"}}\");
    write_output(\"\\n\");
    start context_shown_29 if my__car.name__text[first + SECOND_WORD_START__COUNT_I .. first + SECOND_WORD_START__COUNT_I + (SECOND_WORD_LENGTH__COUNT_I - 1__count_i)] == \"car\" {
        write_output(\"true\\n\");
        leave context_shown_29;
    } else {
        write_output(\"false\\n\");
        leave context_shown_29;
    } end context_shown_29;
    start loop_each for item__count_i in grid__count_i[x: first + 1__count_i][y: first + 1__count_i .. first + WINDOW__COUNT_I] {
        write_output(\"{item__count_i}\\n\");
        restart loop_each;
    } end loop_each;
",
        );
        assert_eq!(
            typed(&src).unwrap(),
            "{7, 8}\n{8, 0}\n0\n{4, 5}\n{6, 9}\ntrue\n0\n7\n8\n"
        );
        // A row index out of range is reported at the row, the window at
        // the view, identically on both engines.
        // The numbers are named after `main`, which keeps the view on line
        // 4; the row and the window's start are variables, since a
        // constant one past the row is a check error (L0726).
        let names = "constant ROWS__COUNT_I := 3__count_i;\nconstant LAST_COLUMN__COUNT_I := 4__count_i;\nconstant PAIR__COUNT_I := 2__count_i;\n";
        for (view, message) in [
            (
                "[x: first + (at__count_i - 1__count_i)][y: first .. first + (PAIR__COUNT_I - 1__count_i)]",
                "first + 3 is past last (first + 2) in dimension 1",
            ),
            (
                "[x: first + 1__count_i][y: first + at__count_i .. first + at__count_i + (PAIR__COUNT_I - 1__count_i)]",
                "the view from first + 4, 2 long, goes past the end of an array of 5",
            ),
        ] {
            // A view of whole numbers has no bytes to write (L0834,
            // LN-984), so the view is looped over.
            let looped = format!(
                "    start loop_each for x__count_i in grid__count_i{view} {{\n        write_output(\"{{x__count_i}}\");\n        restart loop_each;\n    }} end loop_each;\n"
            );
            for (line, column) in [(looped, 39)] {
                let src = format!(
                    "{}{names}",
                    main_with(&format!(
                        "    variable grid__count_i[x: 3__count_i][y: 5__count_i] range ? := {{ all := 0 }};\n    variable at__count_i range 0 .. 9__count_i := LAST_COLUMN__COUNT_I;\n{line}"
                    ))
                );
                let errors = run_errors(&types(), &src);
                assert_eq!(
                    errors,
                    vec![("L1001", message.to_string(), 4, column)],
                    "{line}"
                );
            }
        }
    }

    /// The text helpers and `character_from_code` (10.6), with their
    /// output (natively too).
    pub(crate) fn text_helpers_program() -> (String, &'static str) {
        let src = main_with_show(
            "    constant X_START__COUNT_I := 8__count_i;
    constant Y_START__COUNT_I := 11__count_i;
    constant LAST_WORD_TAIL__COUNT_I := 18__count_i;
    variable line__text[24__count_i] := \"turn on 12,-34 through\";
    variable pattern__text[8__count_i] := \"on\";
    variable name__wire_name := \"ab\";
    start context_shown_16 if line__text.starts_with(\"turn on\") {
        write_output(\"true\\n\");
        leave context_shown_16;
    } else {
        write_output(\"false\\n\");
        leave context_shown_16;
    } end context_shown_16;
    start context_shown_18 if line__text.starts_with(\"turn off\") {
        write_output(\"true\\n\");
        leave context_shown_18;
    } else {
        write_output(\"false\\n\");
        leave context_shown_18;
    } end context_shown_18;
    show_index(line__text.find(\",\"), -1__count_i);
    start context_shown_19 if line__text.find(\"x\") is null {
        write_output(\"true\\n\");
        leave context_shown_19;
    } else {
        write_output(\"false\\n\");
        leave context_shown_19;
    } end context_shown_19;
    show_index(line__text.find(\" \"), -1__count_i);
    start context_shown_20 if line__text[first + LAST_WORD_TAIL__COUNT_I .. last].find(\" \") is null {
        write_output(\"true\\n\");
        leave context_shown_20;
    } else {
        write_output(\"false\\n\");
        leave context_shown_20;
    } end context_shown_20;
    show_index(line__text.find(pattern__text), -1__count_i);
    show_count(line__text[first + X_START__COUNT_I .. last].parse_integer(), 0);
    show_count(line__text[first + Y_START__COUNT_I .. last].parse_integer(), 0);
    start context_shown_21 if line__text.parse_integer() is null {
        write_output(\"true\\n\");
        leave context_shown_21;
    } else {
        write_output(\"false\\n\");
        leave context_shown_21;
    } end context_shown_21;
    start context_shown_23 if line__text[first + LAST_WORD_TAIL__COUNT_I .. last].starts_with(\"ou\") {
        write_output(\"true\\n\");
        leave context_shown_23;
    } else {
        write_output(\"false\\n\");
        leave context_shown_23;
    } end context_shown_23;
    start context_shown_25 if name__wire_name.starts_with(\"a\") {
        write_output(\"true\\n\");
        leave context_shown_25;
    } else {
        write_output(\"false\\n\");
        leave context_shown_25;
    } end context_shown_25;
    write_output(character_from_code(character_code(\"a\") + 1__count_i));
    write_output(\"\\n\");
",
        );
        (
            src,
            "true\nfalse\n10\ntrue\n4\ntrue\n5\n12\n-34\ntrue\ntrue\ntrue\nb\n",
        )
    }

    #[test]
    fn text_helpers() {
        let (src, out) = text_helpers_program();
        assert_eq!(more_run(&src).unwrap(), out);
        let wrong = main_with(
            "    constant PAST_ASCII__COUNT_I := 200__count_i;\n    write_output(character_from_code(PAST_ASCII__COUNT_I));\n",
        );
        assert_eq!(more_run(&wrong).unwrap_err(), vec!["L1019"]);
        let check = |body: &str| {
            more_codes(&main_with(&format!(
                "    variable line__text[16__count_i] := \"turn on\";\n    variable n__count_i range ? := 1__count_i;\n{body}"
            )))
        };
        assert_eq!(
            check("    write_output(n__count_i.find(\"a\") is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    write_output(line__text.find(1__count_i) is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    write_output(line__text.find(n__count_i) is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    write_output(line__text.find() is null);\n"),
            vec!["L0618"]
        );
        assert_eq!(check("    line__text.find(\"a\");\n"), vec!["L0612"]);
        assert_eq!(
            check("    write_output(line__text.take_first() is null);\n"),
            vec!["L0822"]
        );
    }
    /// Help that newcomers hit while writing AoC 2015 days 11-14.
    #[test]
    fn targeted_help_for_common_mistakes() {
        let help = |src: &str, code: &str| {
            super::front_end_with(src, &[])
                .1
                .into_iter()
                .find(|d| d.code == code)
                .and_then(|d| d.help)
                .unwrap_or_default()
        };
        let sizeless = "procedure main(void) {\n    variable word__text := \"abc\";\n    write_output(word__text[first + 1__count_i]);\n    return;\n} end main;\n";
        assert!(help(sizeless, "L0609").contains("`variable word__text[80__count_i] := ...;`"));
        // A constant takes its size from its text (R109), so it indexes.
        let sized = "constant ABC__TEXT := \"abc\";\nprocedure main(void) {\n    write_output(ABC__TEXT[first + 1__count_i]);\n    return;\n} end main;\n";
        let d = check_source(sized);
        assert!(d.is_empty(), "{d:#?}");
        let case = "constant RACE__SECONDS_I := 5__seconds_i;\nfunction f__seconds_i(race__seconds_i range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i) range -1_000_000_000__seconds_i .. 1_000_000_000__seconds_i {\n    return race__seconds_i;\n} end f__seconds_i;\n";
        assert!(help(case, "L0607").contains("ignore case"));
        let unit =
            "function digit_value(c__character) {\n    return 1__count_i;\n} end digit_value;\n";
        assert!(help(unit, "L0405").contains("digit_value__count_i"));
    }

    // ----- found while writing AoC 2015 days 19-25 -------------------------

    /// Module-level initializers that call functions (natively too).
    pub(crate) const MODULE_INIT_CALLS: &str = r#"constant DOUBLING__COUNT_I := 2__count_i;
constant LAST_SLOT__COUNT_I := 2__count_i;

function twice__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return x__count_i * DOUBLING__COUNT_I;
} end twice__count_i;

constant SIX__COUNT_I := twice__count_i(3__count_i);
constant TWELVE__COUNT_I := twice__count_i(SIX__COUNT_I);
variable total__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := twice__count_i(TWELVE__COUNT_I) + 1__count_i;
constant TABLE__COUNT_I[3__count_i] := make_table__count_i(SIX__COUNT_I);

function make_table__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable t__count_i[3__count_i] range ? := { all := x__count_i };
    t__count_i[first + LAST_SLOT__COUNT_I] := plus_six__count_i(1__count_i);
    return t__count_i;
} end make_table__count_i;

function plus_six__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    return x__count_i + SIX__COUNT_I;
} end plus_six__count_i;

procedure main(void) {
    write_output("{SIX__COUNT_I}\n");
    write_output("{TWELVE__COUNT_I}\n");
    total__count_i := total__count_i + 1__count_i;
    write_output("{total__count_i}\n");
    start context_written_59 {
        constant SHOWN_59__COUNT_I := TABLE__COUNT_I[first] + TABLE__COUNT_I[first + LAST_SLOT__COUNT_I];
        write_output("{SHOWN_59__COUNT_I}");
        leave context_written_59;
    } end context_written_59;
    write_output("\n");
    return;
} end main;
"#;

    #[test]
    fn module_initializers_may_call_functions() {
        assert_eq!(run(MODULE_INIT_CALLS).unwrap(), "6\n12\n26\n13\n");
        // Real recursion is still found.
        let cycle = "function f__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return f__count_i(x__count_i);\n} end f__count_i;\nconstant A__COUNT_I := f__count_i(1__count_i);\n";
        assert_eq!(codes(cycle), vec!["L0619"]);
        // An initializer uses only values declared above it, directly or
        // through the functions it calls (L0626).
        let later =
            "constant A__COUNT_I := B__COUNT_I + 1__count_i;\nconstant B__COUNT_I := 2__count_i;\n";
        assert_eq!(codes(later), vec!["L0626"]);
        let through = "function plus_b__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return x__count_i + B__COUNT_I;\n} end plus_b__count_i;\nconstant A__COUNT_I := plus_b__count_i(1__count_i);\nconstant B__COUNT_I := 2__count_i;\n";
        let d = check_source(through);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0626");
        assert!(d[0].message.contains("through `plus_b__count_i`"), "{d:#?}");
        let itself = "function plus_a__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return x__count_i + A__COUNT_I;\n} end plus_a__count_i;\nconstant A__COUNT_I := plus_a__count_i(1__count_i);\n";
        assert_eq!(codes(itself), vec!["L0626"]);
        // Declared above: fine, also from a function declared anywhere.
        let fine = "constant B__COUNT_I := 2__count_i;\nconstant A__COUNT_I := plus_b__count_i(1__count_i);\nfunction plus_b__count_i(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return x__count_i + B__COUNT_I;\n} end plus_b__count_i;\n";
        assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    }

    /// A case clash (R28, L0607) is reported once, with no follow-on errors
    /// from finding the outer name instead of the new one.
    #[test]
    fn a_case_clash_is_reported_once() {
        let local = "constant PLAYER__HIT_POINTS_I := 50__hit_points_i;
constant START__HIT_POINTS_I := 10__hit_points_i;
constant HIT__HIT_POINTS_I := 3__hit_points_i;
procedure main(void) {
    variable player__hit_points_i range ? := START__HIT_POINTS_I;
    player__hit_points_i := player__hit_points_i - HIT__HIT_POINTS_I;
    player__hit_points_i := player__hit_points_i + 1__hit_points_i;
    write_output(\"{player__hit_points_i}\\n\");
    return;
} end main;
";
        assert_eq!(codes(local), vec!["L0607"]);
        let in_function = "constant PLAYER__HIT_POINTS_I := 50__hit_points_i;
constant START__HIT_POINTS_I := 10__hit_points_i;
function hurt__hit_points_i(damage__hit_points_i range -1_000_000_000__hit_points_i .. 1_000_000_000__hit_points_i) range -1_000_000_000__hit_points_i .. 1_000_000_000__hit_points_i {
    variable player__hit_points_i range ? := START__HIT_POINTS_I;
    player__hit_points_i := player__hit_points_i - damage__hit_points_i;
    return player__hit_points_i;
} end hurt__hit_points_i;
";
        assert_eq!(codes(in_function), vec!["L0607"]);
        let global_variable = "constant BOSS_START__HIT_POINTS_I := 50__hit_points_i;
constant START__HIT_POINTS_I := 10__hit_points_i;
variable boss__hit_points_i range -1_000_000_000__hit_points_i .. 1_000_000_000__hit_points_i := BOSS_START__HIT_POINTS_I;
function hurt__hit_points_i(damage__hit_points_i range -1_000_000_000__hit_points_i .. 1_000_000_000__hit_points_i) range -1_000_000_000__hit_points_i .. 1_000_000_000__hit_points_i {
    variable BOSS__HIT_POINTS_I range ? := START__HIT_POINTS_I;
    BOSS__HIT_POINTS_I := BOSS__HIT_POINTS_I - damage__hit_points_i;
    return BOSS__HIT_POINTS_I;
} end hurt__hit_points_i;
";
        let d = codes(global_variable);
        assert!(
            d.contains(&"L0607") && !d.contains(&"L0614") && !d.contains(&"L0606"),
            "{d:?}"
        );
    }

    /// `leave context_x if x is null;` proves `x` present for the rest of
    /// the block (R82), until the first statement that may assign it.
    pub(crate) const LEAVE_PROVES_PRESENT: &str = r#"constant HALVING__COUNT_I := 2__count_i;
constant FIRST_PROBE__COUNT_I := 8__count_i;
constant SECOND_PROBE__COUNT_I := 6__count_i;
constant ROUNDS__COUNT_I := 6__count_i;

function half__count_i_n(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    start context_even if (x__count_i rem HALVING__COUNT_I) == 0 {
        return (x__count_i / HALVING__COUNT_I).round_toward_zero();
    } end context_even;
    return null;
} end half__count_i_n;

procedure main(void) {
    variable total__count_i range ? := 0;
    variable a__count_i_n range ? := half__count_i_n(FIRST_PROBE__COUNT_I);
    variable b__count_i_n range ? := half__count_i_n(SECOND_PROBE__COUNT_I);
    start loop_walk if loop_walk.restarts() < ROUNDS__COUNT_I {
        variable h__count_i_n range ? := half__count_i_n(loop_walk.restarts());
        restart loop_walk if h__count_i_n is null;
        total__count_i := total__count_i + h__count_i_n;
        restart loop_walk;
    } end loop_walk;
    write_output("{total__count_i}\n");
    start context_both {
        leave context_both if (a__count_i_n is null) or (b__count_i_n is null);
        write_output(a__count_i_n * b__count_i_n);
        write_output("\n");
        leave context_both;
    } end context_both;
    return;
} end main;
"#;

    #[test]
    fn leave_if_null_proves_present() {
        assert_eq!(run(LEAVE_PROVES_PRESENT).unwrap(), "3\n12\n");
        let header = "function find__count_i_n(x__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return null;\n} end find__count_i_n;\n";
        let check = |body: &str| codes(&format!("{header}{}", main_with(body)));
        // The proof ends at an assignment, and with its block.
        let ended = check(
            "    variable n__count_i_n range ? := find__count_i_n(1__count_i);
    start context_a {
        leave context_a if n__count_i_n is null;
        write_output(n__count_i_n + 1__count_i);
        n__count_i_n := find__count_i_n(0);
        write_output(n__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
    write_output(n__count_i_n + 1__count_i);
",
        );
        assert_eq!(ended, vec!["L0815", "L0815"], "{ended:?}");
        // `and` proves nothing when it is false, and `is not null` proves
        // nothing on the lines after it.
        let not_proven = check(
            "    variable n__count_i_n range ? := find__count_i_n(1__count_i);
    variable m__count_i_n range ? := find__count_i_n(0);
    start context_a {
        leave context_a if (n__count_i_n is null) and (m__count_i_n is null);
        leave context_a if m__count_i_n is not null;
        write_output(n__count_i_n + 1__count_i);
        leave context_a;
    } end context_a;
",
        );
        assert_eq!(not_proven, vec!["L0815"], "{not_proven:?}");
    }

    /// A single character passed to a `name__text[]` or
    /// `name__character[]` parameter is a text of one (R21), and
    /// `parse_integer` reads a leading `+` (natively too).
    pub(crate) const CHARACTER_AS_TEXT: &str = r#"constant PATTERN_WEIGHT__COUNT_I := 100__count_i;
constant COMMA_AT__COUNT_I := 3__count_i;
constant SECOND_NUMBER_AT__COUNT_I := 4__count_i;

function count_of__count_i(line__text[], pattern__text[]) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable total__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_scan for c__character in line__text {
        start context_hit if c__character == pattern__text[first] {
            total__count_i := total__count_i + 1__count_i;
            leave context_hit;
        } end context_hit;
        restart loop_scan;
    } end loop_scan;
    return total__count_i + (pattern__text.capacity() * PATTERN_WEIGHT__COUNT_I);
} end count_of__count_i;

function last__character(letters__character[]) {
    return letters__character[last];
} end last__character;

procedure show(line__text[]) {
    write_output("{line__text}\n");
    write_output("{line__text.capacity()}");
    write_output("\n");
    return;
} end show;

procedure main(void) {
    variable line__text[8__count_i] := "aYbYcY";
    variable y__character := "Y";
    variable signed__text[8__count_i] := "+42,-7";
    constant SHOWN_45__COUNT_I := count_of__count_i(line__text, "Y");
    write_output("{SHOWN_45__COUNT_I}");
    write_output("\n");
    start context_written_46 {
        constant SHOWN_46__COUNT_I := count_of__count_i(line__text, "YY");
        write_output("{SHOWN_46__COUNT_I}");
        leave context_written_46;
    } end context_written_46;
    write_output("\n");
    write_output("{count_of__count_i(line__text, y__character)}");
    write_output("\n");
    write_output("{count_of__count_i(line__text, line__text[first + 1__count_i])}");
    write_output("\n");
    write_output(last__character("q"));
    write_output("\n");
    start context_written_49 {
        constant SHOWN_49__COUNT_I := line__text.count_of__count_i("a");
        write_output("{SHOWN_49__COUNT_I}");
        leave context_written_49;
    } end context_written_49;
    write_output("\n");
    show("z");
    show_count(signed__text.parse_integer(), 0);
    show_count(signed__text[first + SECOND_NUMBER_AT__COUNT_I .. last].parse_integer(), 0);
    start context_shown_20 if signed__text[first + COMMA_AT__COUNT_I .. last].parse_integer() is null {
        write_output("true\n");
        leave context_shown_20;
    } else {
        write_output("false\n");
        leave context_shown_20;
    } end context_shown_20;
    return;
} end main;
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;
"#;

    #[test]
    fn a_character_is_a_text_of_one_and_plus_signs_parse() {
        assert_eq!(
            run(CHARACTER_AS_TEXT).unwrap(),
            "103\n203\n103\n103\nq\n101\nz\n1\n42\n-7\ntrue\n"
        );
        // Still one value, not an array, for a parameter of numbers.
        let numbers = "function sum__count_i(a__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return a__count_i[first];\n} end sum__count_i;\nprocedure main(void) {\n    write_output(\"{sum__count_i(1__count_i)}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
        assert_eq!(codes(numbers), vec!["L0411"]);
    }

    /// A sorted set as a priority queue, and a map, with removals from the
    /// front between inserts (the start of the sorted items moves; natively
    /// too, where inserts move the nearer side).
    /// Methods change nothing (R92): `add` and `without_*` give a changed
    /// copy, except `x := x.add(...);` with the same variable on both sides,
    /// which runs in place. Declared text is padded from a call's result.
    pub(crate) const PURE_METHODS: &str = r#"constant EXTRA_ITEM__COUNT_I := 2__count_i;
constant STARTING__COUNT_I_SET[4__count_i] := {
    3__count_i,
    1__count_i,
};
constant ADDED__COUNT_I := 5__count_i;
constant CHAINED_FIRST__COUNT_I := 7__count_i;
constant CHAINED_SECOND__COUNT_I := 8__count_i;
constant COPIED__COUNT_I := 9__count_i;

function with_two__count_i_queue(q__count_i_queue range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable copy__count_i_queue[4__count_i] range ? := q__count_i_queue;
    copy__count_i_queue := copy__count_i_queue.add(EXTRA_ITEM__COUNT_I);
    return copy__count_i_queue;
} end with_two__count_i_queue;

function hello__text(void) {
    return "hi";
} end hello__text;

procedure main(void) {
    variable q__count_i_queue[4__count_i] range ? := {
        1__count_i,
    };
    variable r__count_i_queue[4__count_i] range ? := q__count_i_queue.add(ADDED__COUNT_I);
    variable s__count_i_set[4__count_i] range ? := STARTING__COUNT_I_SET;
    variable t__count_i_set[4__count_i] range ? := s__count_i_set.without_first();
    variable u__count_i_queue[4__count_i] range ? := {};
    variable greeting__text[12__count_i] := hello__text();
    write_output("{{");
    start loop_shown_54 for shown_54__count_i in q__count_i_queue {
        start context_shown_55 if loop_shown_54.restarts() > 0 {
            write_output(", ");
            leave context_shown_55;
        } end context_shown_55;
        write_output("{shown_54__count_i}");
        restart loop_shown_54;
    } end loop_shown_54;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_33 for shown_33__count_i in r__count_i_queue {
        start context_shown_34 if loop_shown_33.restarts() > 0 {
            write_output(", ");
            leave context_shown_34;
        } end context_shown_34;
        write_output("{shown_33__count_i}");
        restart loop_shown_33;
    } end loop_shown_33;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_48 for shown_48__count_i in s__count_i_set {
        start context_shown_49 if loop_shown_48.restarts() > 0 {
            write_output(", ");
            leave context_shown_49;
        } end context_shown_49;
        write_output("{shown_48__count_i}");
        restart loop_shown_48;
    } end loop_shown_48;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_43 for shown_43__count_i in t__count_i_set {
        start context_shown_44 if loop_shown_43.restarts() > 0 {
            write_output(", ");
            leave context_shown_44;
        } end context_shown_44;
        write_output("{shown_43__count_i}");
        restart loop_shown_43;
    } end loop_shown_43;
    write_output("}}");
    write_output("\n");
    write_output("{s__count_i_set.without_last().used()}");
    write_output("\n");
    write_output("{s__count_i_set.used()}");
    write_output("\n");
    write_output("{{");
    start loop_shown_44 for shown_44__count_i in with_two__count_i_queue(q__count_i_queue) {
        start context_shown_45 if loop_shown_44.restarts() > 0 {
            write_output(", ");
            leave context_shown_45;
        } end context_shown_45;
        write_output("{shown_44__count_i}");
        restart loop_shown_44;
    } end loop_shown_44;
    write_output("}}");
    write_output("\n");
    write_output("{{");
    start loop_shown_47 for shown_47__count_i in q__count_i_queue.add(CHAINED_FIRST__COUNT_I).add(CHAINED_SECOND__COUNT_I) {
        start context_shown_48 if loop_shown_47.restarts() > 0 {
            write_output(", ");
            leave context_shown_48;
        } end context_shown_48;
        write_output("{shown_47__count_i}");
        restart loop_shown_47;
    } end loop_shown_47;
    write_output("}}");
    write_output("\n");
    u__count_i_queue := u__count_i_queue.without_first();
    write_output("{u__count_i_queue.used()}");
    write_output("\n");
    u__count_i_queue := q__count_i_queue.add(COPIED__COUNT_I);
    write_output("{{");
    start loop_shown_51 for shown_51__count_i in u__count_i_queue {
        start context_shown_52 if loop_shown_51.restarts() > 0 {
            write_output(", ");
            leave context_shown_52;
        } end context_shown_52;
        write_output("{shown_51__count_i}");
        restart loop_shown_51;
    } end loop_shown_51;
    write_output("}}");
    write_output("\n");
    q__count_i_queue := q__count_i_queue.add(q__count_i_queue.used());
    write_output("{{");
    start loop_shown_54_2 for shown_54__count_i in q__count_i_queue {
        start context_shown_55_2 if loop_shown_54_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_55_2;
        } end context_shown_55_2;
        write_output("{shown_54__count_i}");
        restart loop_shown_54_2;
    } end loop_shown_54_2;
    write_output("}}");
    write_output("\n");
    write_output("{greeting__text}\n");
    write_output("{greeting__text.used()}");
    write_output("\n");
    return;
} end main;
"#;

    pub(crate) const PURE_METHODS_OUTPUT: &str =
        "{1}\n{1, 5}\n{1, 3}\n{3}\n1\n2\n{1, 2}\n{1, 7, 8}\n0\n{1, 9}\n{1, 1}\nhi\n2\n";

    #[test]
    fn methods_change_nothing_and_run_in_place() {
        assert_eq!(run(PURE_METHODS).unwrap(), PURE_METHODS_OUTPUT);
    }

    /// No hidden changes (R37, R85, R92) and declarations first (R97).
    #[test]
    fn changes_are_assignments_and_declarations_come_first() {
        // A method statement is an error with a fix-it.
        let d = check_source(&main_with(
            "    variable q__count_i_queue[2__count_i] range ? := {};\n    q__count_i_queue.add(1);\n",
        ));
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].code, "L0809");
        assert!(
            d[0].help
                .as_deref()
                .is_some_and(|h| h.contains("q__count_i_queue := q__count_i_queue.add(1);")),
            "{d:?}"
        );
        // The old names say what replaced them.
        let d = check_source(&main_with(
            "    variable q__count_i_queue[2__count_i] range ? := {};\n    write_output(q__count_i_queue.take_first() is null);\n",
        ));
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].message.contains("read with `q__count_i_queue.first()`, then `q__count_i_queue := q__count_i_queue.without_first();`"), "{d:?}");
        // Declarations come first in every kind of block.
        for (src, line) in [
            (main_with("    write_output(\"1\");\n    variable a__count_i range ? := 1__count_i;\n"), 3),
            (
                "procedure p(void) {\n    constant A__COUNT_I := 1__count_i;\n    write_output(\"{A__COUNT_I}\\n\");\n    constant B__COUNT_I := 2__count_i;\n    return;\n} end p;\n".to_string(),
                4,
            ),
            (main_with("    start context_a {\n        write_output(\"1\\n\");\n        variable a__count_i range ? := 1__count_i;\n        leave context_a;\n    } end context_a;\n"), 4),
            (main_with("    start loop_e for c__character in \"ab\" {\n        write_output(\"{c__character}\\n\");\n        constant D__CHARACTER := c__character;\n        restart loop_e;\n    } end loop_e;\n"), 4),
        ] {
            let d = check_source(&src);
            assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0627"], "{src}");
            assert_eq!(d[0].span.line, line, "{src}");
        }
        let d = check_source(&main_with(
            "    write_output(\"1\");\n    variable a__count_i range ? := 1__count_i;\n",
        ));
        assert!(d[0].message.contains("(line 2)"), "{d:?}");
        // A nested context starts a new block, so it may declare first.
        assert!(check_source(&main_with(
            "    variable a__count_i range ? := 1__count_i;\n    a__count_i := a__count_i + 1__count_i;\n    start context_b {\n        constant B__COUNT_I := a__count_i;\n        write_output(\"{B__COUNT_I}\\n\");\n        leave context_b;\n    } end context_b;\n"
        ))
        .is_empty());
    }

    pub(crate) const PRIORITY_QUEUE: &str = r#"// Jobs by priority, taken from the front (lowest first); the map holds a
// job's cost, ten times its priority.
constant MIDDLE_JOB__COUNT_I := 5__count_i;
constant URGENT_JOB__COUNT_I := 3__count_i;
constant IDLE_JOB__COUNT_I := 9__count_i;
constant SOON_JOB__COUNT_I := 7__count_i;
constant NEXT_SOON_JOB__COUNT_I := 8__count_i;
constant LATER_JOB__COUNT_I := 20__count_i;
constant LAST_JOB__COUNT_I := 30__count_i;
constant BETWEEN_JOB__COUNT_I := 25__count_i;
constant AFTER_BETWEEN_JOB__COUNT_I := 26__count_i;
constant REPEATED_JOB__COUNT_I := 10__count_i;
constant REFILL_HIGH_JOB__COUNT_I := 4__count_i;
constant REFILL_LOW_JOB__COUNT_I := 2__count_i;
constant COST_SCALE__COUNT_I := 10__count_i;
constant REVISED_COST__COUNT_I := 77__count_i;

procedure main(void) {
    variable got__count_i_n range ? := null;
    variable s__count_i_set[6__count_i] range ? := {};
    variable t__count_i_set[8__count_i] range ? := {};
    variable total__count_i range ? := 0;
    variable m__count_i_to_count_i_map[4__count_i] range ? := {};
    variable u__count_i_to_count_i_map[4__count_i] range ? := {};
    s__count_i_set := s__count_i_set.add(MIDDLE_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(URGENT_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(IDLE_JOB__COUNT_I);
    got__count_i_n := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_i_n, -1__count_i);
    s__count_i_set := s__count_i_set.add(1__count_i);
    write_output("{{");
    start loop_shown_48 for shown_48__count_i in s__count_i_set {
        start context_shown_49 if loop_shown_48.restarts() > 0 {
            write_output(", ");
            leave context_shown_49;
        } end context_shown_49;
        write_output("{shown_48__count_i}");
        restart loop_shown_48;
    } end loop_shown_48;
    write_output("}}");
    write_output("\n");
    got__count_i_n := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_i_n, -1__count_i);
    got__count_i_n := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_i_n, -1__count_i);
    s__count_i_set := s__count_i_set.add(SOON_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(NEXT_SOON_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(LATER_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(LAST_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(BETWEEN_JOB__COUNT_I);
    write_output("{{");
    start loop_shown_48_2 for shown_48__count_i in s__count_i_set {
        start context_shown_49_2 if loop_shown_48_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_49_2;
        } end context_shown_49_2;
        write_output("{shown_48__count_i}");
        restart loop_shown_48_2;
    } end loop_shown_48_2;
    write_output("}}");
    write_output("\n");
    show_index(s__count_i_set.index_of(LATER_JOB__COUNT_I), -1__count_i);
    got__count_i_n := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_i_n, -1__count_i);
    got__count_i_n := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_i_n, -1__count_i);
    s__count_i_set := s__count_i_set.add(AFTER_BETWEEN_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(REPEATED_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(REPEATED_JOB__COUNT_I);
    write_output("{{");
    start loop_shown_48_3 for shown_48__count_i in s__count_i_set {
        start context_shown_49_3 if loop_shown_48_3.restarts() > 0 {
            write_output(", ");
            leave context_shown_49_3;
        } end context_shown_49_3;
        write_output("{shown_48__count_i}");
        restart loop_shown_48_3;
    } end loop_shown_48_3;
    write_output("}}");
    write_output("\n");
    show_count(s__count_i_set.first(), -1__count_i);
    show_count(s__count_i_set.last(), -1__count_i);
    write_output("{s__count_i_set.used()}");
    write_output("\n");
    t__count_i_set := s__count_i_set;
    t__count_i_set := t__count_i_set.add(1__count_i);
    write_output("{{");
    start loop_shown_43 for shown_43__count_i in t__count_i_set {
        start context_shown_44 if loop_shown_43.restarts() > 0 {
            write_output(", ");
            leave context_shown_44;
        } end context_shown_44;
        write_output("{shown_43__count_i}");
        restart loop_shown_43;
    } end loop_shown_43;
    write_output("}}");
    write_output("\n");
    s__count_i_set := s__count_i_set.without_first();
    start loop_each for item__count_i in s__count_i_set {
        total__count_i := total__count_i + item__count_i;
        restart loop_each;
    } end loop_each;
    write_output("{total__count_i}\n");
    got__count_i_n := s__count_i_set.last();
    s__count_i_set := s__count_i_set.without_last();
    show_count(got__count_i_n, -1__count_i);
    start loop_drain {
        variable next__count_i_n range ? := s__count_i_set.first();
        s__count_i_set := s__count_i_set.without_first();
        leave loop_drain if next__count_i_n is null;
        write_output("{next__count_i_n}\n");
        restart loop_drain;
    } end loop_drain;
    s__count_i_set := s__count_i_set.add(REFILL_HIGH_JOB__COUNT_I);
    s__count_i_set := s__count_i_set.add(REFILL_LOW_JOB__COUNT_I);
    write_output("{{");
    start loop_shown_48_4 for shown_48__count_i in s__count_i_set {
        start context_shown_49_4 if loop_shown_48_4.restarts() > 0 {
            write_output(", ");
            leave context_shown_49_4;
        } end context_shown_49_4;
        write_output("{shown_48__count_i}");
        restart loop_shown_48_4;
    } end loop_shown_48_4;
    write_output("}}");
    write_output("\n");
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(MIDDLE_JOB__COUNT_I, MIDDLE_JOB__COUNT_I * COST_SCALE__COUNT_I);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(1__count_i, COST_SCALE__COUNT_I);
    got__count_i_n := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_i_n, -1__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(URGENT_JOB__COUNT_I, URGENT_JOB__COUNT_I * COST_SCALE__COUNT_I);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(IDLE_JOB__COUNT_I, IDLE_JOB__COUNT_I * COST_SCALE__COUNT_I);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(SOON_JOB__COUNT_I, SOON_JOB__COUNT_I * COST_SCALE__COUNT_I);
    got__count_i_n := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_i_n, -1__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(REFILL_HIGH_JOB__COUNT_I, REFILL_HIGH_JOB__COUNT_I * COST_SCALE__COUNT_I);
    write_output("{{");
    start loop_shown_55 for shown_55__count_i in m__count_i_to_count_i_map {
        constant SHOWN_VALUE_55__COUNT_I_N := m__count_i_to_count_i_map[shown_55__count_i];
        start context_shown_56 if loop_shown_55.restarts() > 0 {
            write_output(", ");
            leave context_shown_56;
        } end context_shown_56;
        write_output("{shown_55__count_i}");
        write_output(" := ");
        start context_shown_57 on SHOWN_VALUE_55__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_57;
            }
            not null {
                write_output("{SHOWN_VALUE_55__COUNT_I_N}");
                leave context_shown_57;
            }
        } end context_shown_57;
        restart loop_shown_55;
    } end loop_shown_55;
    write_output("}}");
    write_output("\n");
    show_count(m__count_i_to_count_i_map[SOON_JOB__COUNT_I], -1__count_i);
    start context_revise if m__count_i_to_count_i_map.contains(SOON_JOB__COUNT_I) {
        m__count_i_to_count_i_map[SOON_JOB__COUNT_I] := REVISED_COST__COUNT_I;
        leave context_revise;
    } end context_revise;
    got__count_i_n := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_i_n, -1__count_i);
    got__count_i_n := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_i_n, -1__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(NEXT_SOON_JOB__COUNT_I, NEXT_SOON_JOB__COUNT_I * COST_SCALE__COUNT_I);
    write_output("{{");
    start loop_shown_55_2 for shown_55__count_i in m__count_i_to_count_i_map {
        constant SHOWN_VALUE_55__COUNT_I_N := m__count_i_to_count_i_map[shown_55__count_i];
        start context_shown_56_2 if loop_shown_55_2.restarts() > 0 {
            write_output(", ");
            leave context_shown_56_2;
        } end context_shown_56_2;
        write_output("{shown_55__count_i}");
        write_output(" := ");
        start context_shown_57_2 on SHOWN_VALUE_55__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_57_2;
            }
            not null {
                write_output("{SHOWN_VALUE_55__COUNT_I_N}");
                leave context_shown_57_2;
            }
        } end context_shown_57_2;
        restart loop_shown_55_2;
    } end loop_shown_55_2;
    write_output("}}");
    write_output("\n");
    show_count(m__count_i_to_count_i_map[IDLE_JOB__COUNT_I], -1__count_i);
    u__count_i_to_count_i_map := m__count_i_to_count_i_map;
    show_count(u__count_i_to_count_i_map.first(), -1__count_i);
    write_output("{{");
    start loop_shown_59 for shown_59__count_i in u__count_i_to_count_i_map {
        constant SHOWN_VALUE_59__COUNT_I_N := u__count_i_to_count_i_map[shown_59__count_i];
        start context_shown_60 if loop_shown_59.restarts() > 0 {
            write_output(", ");
            leave context_shown_60;
        } end context_shown_60;
        write_output("{shown_59__count_i}");
        write_output(" := ");
        start context_shown_61 on SHOWN_VALUE_59__COUNT_I_N {
            null {
                write_output("null");
                leave context_shown_61;
            }
            not null {
                write_output("{SHOWN_VALUE_59__COUNT_I_N}");
                leave context_shown_61;
            }
        } end context_shown_61;
        restart loop_shown_59;
    } end loop_shown_59;
    write_output("}}");
    write_output("\n");
    return;
} end main;
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;
"#;

    /// Fixes found while writing AoC 2016 days 1-5 (with `more()`):
    /// `contains` on sets and maps, `find_last`, whole rows read and
    /// assigned, a 2-D character array listed as texts, and text methods
    /// on a function's text result (natively too).
    pub(crate) const AOC_2016_FIXES: &str = r#"constant KEYPAD__CHARACTER[x: 3__count_i][y: 3__count_i] := {
    "ab ",
    " cd",
    "e  ",
};
constant D_COLUMN__COUNT_I := 2__count_i;
constant LAST_ROW__COUNT_I := 2__count_i;
constant LAST_COLUMN__COUNT_I := 2__count_i;
constant PAIR__COUNT_I := 2__count_i;
constant FIRST_SEEN__COUNT_I := 3__count_i;
constant SECOND_SEEN__COUNT_I := 7__count_i;
constant UNSEEN__COUNT_I := 4__count_i;
constant SIGNAL__COUNT_I := 5__count_i;
constant TWO_WORDS__COUNT_I := 5__count_i;
constant LABEL__COUNT_I := 3__count_i;
constant OTHER_LABEL__COUNT_I := 4__count_i;
constant BANNER_DIGIT__COUNT_I := 7__count_i;
constant DIGIT_SLOT__COUNT_I := 5__count_i;
constant LETTER_INDEX__COUNT_I := 2__count_i;
constant ROW_START__COUNT_I := 4__count_i;
constant ROW_LAST_STEP__COUNT_I := 2__count_i;

function labelled__wire_name(n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    constant DIGIT__CHARACTER := character_from_code(character_code("0") + n__count_i);
    variable name__wire_name := "x";
    name__wire_name := "{name__wire_name}{DIGIT__CHARACTER}";
    return name__wire_name;
} end labelled__wire_name;

function banner__text(n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    constant DIGIT__CHARACTER := character_from_code(character_code("0") + n__count_i);
    variable line__text[6__count_i] := "a-b-c";
    line__text := "{line__text}{DIGIT__CHARACTER}";
    return line__text;
} end banner__text;

function initial__character(n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    return character_from_code(character_code("a") + n__count_i);
} end initial__character;

function row_of__count_i(first__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable row__count_i[3__count_i] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {
        first__count_i,
        first__count_i + 1__count_i,
        first__count_i + ROW_LAST_STEP__COUNT_I,
    };
    return row__count_i;
} end row_of__count_i;

function total__count_i(values__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_add for value__count_i in values__count_i {
        sum__count_i := sum__count_i + value__count_i;
        restart loop_add;
    } end loop_add;
    return sum__count_i;
} end total__count_i;

procedure main(void) {
    constant KEYPAD_ROW__CHARACTER := KEYPAD__CHARACTER[x: first + 1__count_i];
    constant KEYPAD_ROW__TEXT := "{KEYPAD_ROW__CHARACTER}";
    variable seen__count_i_set[4__count_i] range ? := {};
    variable points__point_set[4__count_i] := {};
    variable names__wire_name_set[4__count_i] := {};
    variable signals__wire_name_to_count_i_map[4__count_i] range ? := {};
    variable line__text[16__count_i] := "ab-cd-ef[xy]";
    variable sides__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 0 };
    variable rows__wire_name[2__count_i] := { all := "." };
    variable words__wire_name[x: 2__count_i][y: 2__count_i] := { all := "zz" };
    seen__count_i_set := seen__count_i_set.add(FIRST_SEEN__COUNT_I);
    seen__count_i_set := seen__count_i_set.add(SECOND_SEEN__COUNT_I);
    start context_shown_58 if seen__count_i_set.contains(SECOND_SEEN__COUNT_I) {
        write_output("true\n");
        leave context_shown_58;
    } else {
        write_output("false\n");
        leave context_shown_58;
    } end context_shown_58;
    start context_shown_60 if seen__count_i_set.contains(UNSEEN__COUNT_I) {
        write_output("true\n");
        leave context_shown_60;
    } else {
        write_output("false\n");
        leave context_shown_60;
    } end context_shown_60;
    points__point_set := points__point_set.add(point {
        x__count_i := 1__count_i,
        y__count_i := 0,
    });
    start context_has_right if points__point_set.contains(point {
        x__count_i := 1__count_i,
        y__count_i := 0,
    }) {
        write_output("true\n");
        leave context_has_right;
    } else {
        write_output("false\n");
        leave context_has_right;
    } end context_has_right;
    start context_has_up if points__point_set.contains(point {
        x__count_i := 0,
        y__count_i := 1__count_i,
    }) {
        write_output("true\n");
        leave context_has_up;
    } else {
        write_output("false\n");
        leave context_has_up;
    } end context_has_up;
    names__wire_name_set := names__wire_name_set.add("a");
    start context_shown_66 if names__wire_name_set.contains("a") {
        write_output("true\n");
        leave context_shown_66;
    } else {
        write_output("false\n");
        leave context_shown_66;
    } end context_shown_66;
    start context_shown_68 if names__wire_name_set.contains("b") {
        write_output("true\n");
        leave context_shown_68;
    } else {
        write_output("false\n");
        leave context_shown_68;
    } end context_shown_68;
    signals__wire_name_to_count_i_map := signals__wire_name_to_count_i_map.add("ab", SIGNAL__COUNT_I);
    start context_shown_70 if signals__wire_name_to_count_i_map.contains("ab") {
        write_output("true\n");
        leave context_shown_70;
    } else {
        write_output("false\n");
        leave context_shown_70;
    } end context_shown_70;
    start context_shown_72 if signals__wire_name_to_count_i_map.contains("b") {
        write_output("true\n");
        leave context_shown_72;
    } else {
        write_output("false\n");
        leave context_shown_72;
    } end context_shown_72;
    start context_found if seen__count_i_set.contains(FIRST_SEEN__COUNT_I) and (not seen__count_i_set.contains(UNSEEN__COUNT_I)) {
        write_output("found\n");
        leave context_found;
    } end context_found;

    show_index(line__text.find_last("-"), -1__count_i);
    show_index(line__text[first .. first + (TWO_WORDS__COUNT_I - 1__count_i)].find_last("-"), -1__count_i);
    show_index(line__text.find_last("cd-"), -1__count_i);
    start context_shown_74 if line__text.find_last(" ") is null {
        write_output("true\n");
        leave context_shown_74;
    } else {
        write_output("false\n");
        leave context_shown_74;
    } end context_shown_74;
    show_index(line__text.find_last("ab  "), -1__count_i);
    start context_shown_75 if line__text.find_last("zz") is null {
        write_output("true\n");
        leave context_shown_75;
    } else {
        write_output("false\n");
        leave context_shown_75;
    } end context_shown_75;
    show_index("aaa".find_last("aa"), -1__count_i);
    start context_shown_76 if "ab".find_last("abc") is null {
        write_output("true\n");
        leave context_shown_76;
    } else {
        write_output("false\n");
        leave context_shown_76;
    } end context_shown_76;
    show_index(labelled__wire_name(OTHER_LABEL__COUNT_I).find_last("4"), -1__count_i);

    write_output(labelled__wire_name(LABEL__COUNT_I));
    write_output("\n");
    start context_shown_79 if labelled__wire_name(LABEL__COUNT_I).starts_with("x3") {
        write_output("true\n");
        leave context_shown_79;
    } else {
        write_output("false\n");
        leave context_shown_79;
    } end context_shown_79;
    show_index(labelled__wire_name(LABEL__COUNT_I).find("3"), -1__count_i);
    show_index(banner__text(BANNER_DIGIT__COUNT_I).find_last("-"), -1__count_i);
    show_count(banner__text(BANNER_DIGIT__COUNT_I)[first + DIGIT_SLOT__COUNT_I .. first + DIGIT_SLOT__COUNT_I].parse_integer(), -1__count_i);
    start context_shown_81 if initial__character(LETTER_INDEX__COUNT_I).starts_with("c") {
        write_output("true\n");
        leave context_shown_81;
    } else {
        write_output("false\n");
        leave context_shown_81;
    } end context_shown_81;

    show_line(KEYPAD__CHARACTER[x: first + 1__count_i]);
    write_output(KEYPAD__CHARACTER[x: first + 1__count_i][y: first + D_COLUMN__COUNT_I]);
    write_output("\n");
    start context_shown_84 if KEYPAD__CHARACTER[x: first + LAST_ROW__COUNT_I][y: first + LAST_COLUMN__COUNT_I] == " " {
        write_output("true\n");
        leave context_shown_84;
    } else {
        write_output("false\n");
        leave context_shown_84;
    } end context_shown_84;
    show_index(KEYPAD_ROW__TEXT.find("d"), -1__count_i);
    start context_shown_85 if KEYPAD__CHARACTER[x: first + 1__count_i][y: first + 1__count_i .. first + PAIR__COUNT_I] == "cd" {
        write_output("true\n");
        leave context_shown_85;
    } else {
        write_output("false\n");
        leave context_shown_85;
    } end context_shown_85;

    sides__count_i[x: first + 1__count_i] := row_of__count_i(ROW_START__COUNT_I);
    write_output("{{");
    start loop_shown_86 for shown_86__count_i in sides__count_i[x: first + 1__count_i] {
        start context_shown_87 if loop_shown_86.restarts() > 0 {
            write_output(", ");
            leave context_shown_87;
        } end context_shown_87;
        write_output("{shown_86__count_i}");
        restart loop_shown_86;
    } end loop_shown_86;
    write_output("}}");
    write_output("\n");
    write_output("{total__count_i(sides__count_i[x: first + 1__count_i])}");
    write_output("\n");
    sides__count_i[x: first] := sides__count_i[x: first + 1__count_i];
    start context_shown_90 if sides__count_i[x: first] == sides__count_i[x: first + 1__count_i] {
        write_output("true\n");
        leave context_shown_90;
    } else {
        write_output("false\n");
        leave context_shown_90;
    } end context_shown_90;
    write_output("{{");
    start loop_shown_91 for shown_91__count_i in sides__count_i {
        start context_shown_95 if loop_shown_91.restarts() > 0 {
            write_output(", ");
            leave context_shown_95;
        } end context_shown_95;
        write_output("{{");
        start loop_shown_92 for shown_92__count_i in shown_91__count_i {
            start context_shown_94 if loop_shown_92.restarts() > 0 {
                write_output(", ");
                leave context_shown_94;
            } end context_shown_94;
            write_output("{shown_92__count_i}");
            restart loop_shown_92;
        } end loop_shown_92;
        write_output("}}");
        restart loop_shown_91;
    } end loop_shown_91;
    write_output("}}");
    write_output("\n");
    rows__wire_name[first] := "ab";
    rows__wire_name[first + 1__count_i] := "c";
    write_output("{{");
    start loop_shown_97 for shown_97__text in rows__wire_name {
        start context_shown_99 if loop_shown_97.restarts() > 0 {
            write_output(", ");
            leave context_shown_99;
        } end context_shown_99;
        write_output("{shown_97__text}");
        restart loop_shown_97;
    } end loop_shown_97;
    write_output("}}");
    write_output("\n");
    write_output("{rows__wire_name[first].used()}");
    write_output("\n");
    start loop_each for item__character in rows__wire_name[first + 1__count_i] {
        write_output("{item__character}\n");
        leave loop_each if loop_each.restarts() > 0;
        restart loop_each;
    } end loop_each;
    words__wire_name[x: first + 1__count_i][y: first] := "a";
    words__wire_name[x: first] := words__wire_name[x: first + 1__count_i];
    write_output("{{");
    start loop_shown_rows for shown_row__wire_name in words__wire_name {
        start context_shown_rows_comma if loop_shown_rows.restarts() > 0 {
            write_output(", ");
            leave context_shown_rows_comma;
        } end context_shown_rows_comma;
        write_output("{{");
        start loop_shown_words for shown_word__wire_name in shown_row__wire_name {
            start context_shown_words_comma if loop_shown_words.restarts() > 0 {
                write_output(", ");
                leave context_shown_words_comma;
            } end context_shown_words_comma;
            write_output("{shown_word__wire_name}");
            restart loop_shown_words;
        } end loop_shown_words;
        write_output("}}");
        restart loop_shown_rows;
    } end loop_shown_rows;
    write_output("}}");
    write_output("\n");
    return;
} end main;
procedure show_count(n__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__count_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            write_output("{n__count_i_n}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_count;

procedure show_index(n__index_i_n range 0 .. 1_000_000_000__index_i, if_null__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) {
    start context_show on n__index_i_n {
        null {
            write_output("{if_null__count_i}\n");
            leave context_show;
        }
        not null {
            constant N__COUNT_I := n__index_i_n - first;
            write_output("{N__COUNT_I}\n");
            leave context_show;
        }
    } end context_show;
    return;
} end show_index;
procedure show_line(line__character[]) {
    write_output("{line__character}\n");
    return;
} end show_line;
"#;

    #[test]
    fn aoc_2016_fixes_run_on_both_engines() {
        assert_eq!(more_run(AOC_2016_FIXES).unwrap(), AOC_2016_FIXES_OUT);
    }

    pub(crate) const AOC_2016_FIXES_OUT: &str = "true
false
true
false
true
false
true
false
found
5
2
3
true
-1
true
1
true
1
x3
true
1
3
7
true
 cd
d
true
2
true
{4, 5, 6}
15
true
{{4, 5, 6}, {4, 5, 6}}
{ab, c}
2
c
{{a, zz}, {a, zz}}
";

    /// Run-time errors of whole rows, with the line they stop at: the
    /// index is checked (L1001), and a row must have the array's row
    /// length (L1011), also as a list item; text longer than its row is
    /// never truncated.
    pub(crate) fn row_errors() -> Vec<(String, &'static str, u32)> {
        let row_of = "function row_of__count_i(first__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    variable row__count_i[2__count_i] range ? := { all := first__count_i };\n    return row__count_i;\n} end row_of__count_i;\n";
        [
            ("    variable g__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 1__count_i };\n    variable at__count_i range 0 .. 9__count_i := ROWS__COUNT_I;\n    g__count_i[x: first + at__count_i] := g__count_i[x: first];\n", "L1001", 8),
            ("    variable g__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 1__count_i };\n    variable at__count_i range 0 .. 9__count_i := ROWS__COUNT_I;\n    write_output(\"{g__count_i[x: first + at__count_i][y: first]}\");\n", "L1001", 8),
            ("    variable g__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 1__count_i };\n    g__count_i[x: first] := row_of__count_i(1__count_i);\n", "L1011", 7),
            ("    variable g__character[x: 2__count_i][y: 3__count_i] := { all := \" \" };\n    g__character[x: first + 1__count_i] := \"abcd\";\n", "L1011", 7),
            ("    variable g__count_i[x: 2__count_i][y: 3__count_i] range ? := {\n        row_of__count_i(0),\n        row_of__count_i(1__count_i),\n    };\n    write_output(\"{g__count_i[x: first][y: first]}\");\n", "L1011", 7),
        ]
        .into_iter()
        // The row count is named after `main`, which keeps the lines.
        .map(|(body, code, line)| {
            (
                format!("{row_of}{}constant ROWS__COUNT_I := 2__count_i;\n", main_with(body)),
                code,
                line,
            )
        })
        .collect()
    }

    #[test]
    fn rows_keep_their_bounds_and_lengths() {
        for (src, code, _) in row_errors() {
            assert_eq!(run(&src).unwrap_err(), vec![code], "{src}");
        }
        // A row plus a number is an array operation, which is no argument
        // (L0920, LN-590); a dimension the array lacks is L0634 (R56).
        let src = main_with("    variable g__count_i[x: 2__count_i][y: 3__count_i] range ? := { all := 1__count_i };\n    write_output(g__count_i[x: first + 1__count_i] + 1__count_i);\n    write_output(g__count_i[x: first + 1__count_i][y: first + 1__count_i][z: first]);\n    write_output(\"\\n\");\n");
        assert_eq!(codes(&src), vec!["L0920", "L0634"]);
    }

    #[test]
    fn contains_find_last_and_call_results_are_checked() {
        for (body, code) in [
            // `contains` is for sets and maps, with an item or key of their type.
            ("    variable q__count_i_queue[2__count_i] range ? := {};\n    write_output(q__count_i_queue.contains(1__count_i));\n", "L0822"),
            ("    variable s__point_set[2__count_i] := {};\n    write_output(s__point_set.contains(1__count_i));\n", "L0818"),
            ("    variable n__count_i range ? := 1__count_i;\n    write_output(n__count_i.contains(1__count_i));\n", "L0822"),
            ("    variable s__count_i_set[2__count_i] range ? := {};\n    s__count_i_set.contains(1__count_i);\n", "L0612"),
            // `find_last` works on text and looks for text or a character.
            ("    variable n__count_i range ? := 1__count_i;\n    write_output(n__count_i.find_last(\"a\") is null);\n", "L0824"),
            ("    write_output(\"ab\".find_last(1__count_i) is null);\n", "L0824"),
            ("    variable n__index_i range ? := \"ab\".find_last(\"a\");\n", "L0815"),
        ] {
            assert_eq!(more_codes(&main_with(body)), vec![code], "{body}");
        }
        // A text method on a call works when the function's name says it
        // gives text; a number is still refused.
        let f = "constant DOUBLING__COUNT_I := 2__count_i;\nfunction twice__count_i(n__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return n__count_i * DOUBLING__COUNT_I;\n} end twice__count_i;\n";
        let src = format!(
            "{f}{}",
            main_with("    write_output(twice__count_i(1__count_i).starts_with(\"a\"));\n")
        );
        assert_eq!(more_codes(&src), vec!["L0824"]);
        // An undeclared function is reported once, with no follow-on errors
        // about its result.
        let src = main_with("    variable p__point := missing__point(0);\n    write_output(missing__point(1__count_i).x__count_i);\n    write_output(missing__point(1__count_i).find(\"a\") is null);\n");
        assert_eq!(more_codes(&src), vec!["L0605", "L0605", "L0605"]);
    }

    #[test]
    fn sets_and_maps_take_from_the_front() {
        assert_eq!(
            run(PRIORITY_QUEUE).unwrap(),
            "3\n{1, 5, 9}\n1\n5\n{7, 8, 9, 20, 25, 30}\n3\n7\n8\n{9, 10, 20, 25, 26, 30}\n9\n30\n6\n{1, 9, 10, 20, 25, 26, 30}\n111\n30\n10\n20\n25\n26\n{2, 4}\n10\n30\n{4 := 40, 5 := 50, 7 := 70, 9 := 90}\n70\n40\n50\n{7 := 77, 8 := 80, 9 := 90}\n90\n77\n{7 := 77, 8 := 80, 9 := 90}\n"
        );
    }

    /// `last` (R99) in indices, rows, views, parameters, fields, and call
    /// results, and `return ... if` guards (R91), with the output (natively
    /// too).
    pub(crate) const LAST_AND_GUARDS: &str = r#"constant DIGIT_FILL__COUNT_I := 4__count_i;
constant LAST_DIGIT__COUNT_I := 5__count_i;
constant SCALE__COUNT_I := 10__count_i;
constant FILL__COUNT_I := 7__count_i;
constant HISTORY_FILL__COUNT_I := 2__count_i;
constant LAST_MARK__COUNT_I := 9__count_i;
constant GRID_BACK__COUNT_I := 2__count_i;
constant WORD_BACK__COUNT_I := 5__count_i;
constant PREFIX_LENGTH__COUNT_I := 3__count_i;
constant LAST_LAP__COUNT_I := 8__count_i;
constant PAIR__COUNT_I := 2__count_i;

// The position after the first comma, or null if there is none.
function after_comma__count_i_n(line__text[]) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    constant AT__INDEX_I_N := line__text.find(",");
    return null if AT__INDEX_I_N is null;
    return (AT__INDEX_I_N - first) + 1__count_i;
} end after_comma__count_i_n;

function final__character(letters__character[]) {
    return letters__character[last];
} end final__character;

function digits__count_i(void) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable result__count_i[3__count_i] range ? := { all := DIGIT_FILL__COUNT_I };
    result__count_i[last] := LAST_DIGIT__COUNT_I;
    return result__count_i;
} end digits__count_i;

procedure report(line__text[]) {
    constant AFTER__COUNT_I_N := after_comma__count_i_n(line__text);
    return if AFTER__COUNT_I_N is null;
    write_output(AFTER__COUNT_I_N * SCALE__COUNT_I);
    write_output("\n");
    return;
} end report;

procedure main(void) {
    constant GRID__COUNT_I[x: 2__count_i][y: 3__count_i] := {
        {
            1__count_i,
            2__count_i,
            3__count_i,
        },
        {
            4__count_i,
            5__count_i,
            6__count_i,
        },
    };
    variable xs__count_i[4__count_i] range ? := { all := FILL__COUNT_I };
    variable word__text[8__count_i] := "abcdef";
    variable k__count_i range ? := 1__count_i;
    variable my__car := car {
        front__wheel_state := wheel_state {
            speed__count_i := 1__count_i,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := { all := HISTORY_FILL__COUNT_I },
        name__text := "car",
        best__count_i_n := null,
    };
    xs__count_i[last] := LAST_MARK__COUNT_I;
    xs__count_i[last - k__count_i] := xs__count_i[last - k__count_i] + 1__count_i;
    write_output("{{");
    start loop_shown_17 for shown_17__count_i in xs__count_i {
        start context_shown_19 if loop_shown_17.restarts() > 0 {
            write_output(", ");
            leave context_shown_19;
        } end context_shown_19;
        write_output("{shown_17__count_i}");
        restart loop_shown_17;
    } end loop_shown_17;
    write_output("}}");
    write_output("\n");
    write_output("{xs__count_i[last]}");
    write_output("\n");
    write_output("{GRID__COUNT_I[x: last][y: last - GRID_BACK__COUNT_I]}");
    write_output("\n");
    write_output("{GRID__COUNT_I[x: first][y: last]}");
    write_output("\n");
    write_output("{{");
    start loop_shown_29 for shown_29__count_i in GRID__COUNT_I[x: last] {
        start context_shown_30 if loop_shown_29.restarts() > 0 {
            write_output(", ");
            leave context_shown_30;
        } end context_shown_30;
        write_output("{shown_29__count_i}");
        restart loop_shown_29;
    } end loop_shown_29;
    write_output("}}");
    write_output("\n");
    start context_shown_32 if word__text[last] == "f" {
        write_output("true\n");
        leave context_shown_32;
    } else {
        write_output("false\n");
        leave context_shown_32;
    } end context_shown_32;
    write_output(word__text[last - WORD_BACK__COUNT_I .. last + ((PREFIX_LENGTH__COUNT_I - WORD_BACK__COUNT_I) - 1__count_i)]);
    write_output("\n");
    start context_shown_34 if word__text[last - 1__count_i .. last] == "ef" {
        write_output("true\n");
        leave context_shown_34;
    } else {
        write_output("false\n");
        leave context_shown_34;
    } end context_shown_34;
    write_output(final__character("xyz"));
    write_output("\n");
    write_output(final__character(word__text[first .. first + (PREFIX_LENGTH__COUNT_I - 1__count_i)]));
    write_output("\n");
    write_output("{xs__count_i[first + GRID__COUNT_I[x: first][y: last]]}");
    write_output("\n");
    my__car.history__count_i[last] := LAST_LAP__COUNT_I;
    write_output("{my__car.history__count_i[last]}");
    write_output("\n");
    start context_shown_39 if my__car.name__text[last - 1__count_i .. last + ((PAIR__COUNT_I - 1__count_i) - 1__count_i)] == "ar" {
        write_output("true\n");
        leave context_shown_39;
    } else {
        write_output("false\n");
        leave context_shown_39;
    } end context_shown_39;
    write_output("{digits__count_i()[last]}");
    write_output("\n");
    report("ab,cd");
    report("abcd");
    return;
} end main;
"#;

    pub(crate) const LAST_AND_GUARDS_OUTPUT: &str =
        "{7, 7, 8, 9}\n9\n4\n3\n{4, 5, 6}\ntrue\nabc\ntrue\nz\nc\n9\n8\ntrue\n5\n30\n";

    #[test]
    fn last_positions_and_return_guards() {
        assert_eq!(more_run(LAST_AND_GUARDS).unwrap(), LAST_AND_GUARDS_OUTPUT);
        // Out of range is an error, never a wrap-around.
        for index in [
            "last + 1__count_i",
            "last - XS_LENGTH__COUNT_I",
            "last - FAR_BACK__COUNT_I",
        ] {
            let src = main_with(&format!(
                "    constant XS_LENGTH__COUNT_I := 2__count_i;\n    constant FAR_BACK__COUNT_I := 9__count_i;\n    variable xs__count_i[2__count_i] range ? := {{ all := 0 }};\n    write_output(\"{{xs__count_i[{index}]}}\");\n"
            ));
            // Known when compiling, it is an error then (R100, LN-1487).
            assert_eq!(codes(&src), vec!["L0726"], "{index}");
        }
    }

    #[test]
    fn last_is_only_a_position_in_an_index() {
        for (body, says) in [
            ("    variable n__count_i range ? := last;\n", "only inside an index"),
            (
                "    variable line__text[4__count_i] := \"ab\";\n    write_output(line__text[first .. last + last]);\n",
                "counts from an anchor twice",
            ),
            (
                "    variable q__count_i_queue[2__count_i] range ? := {};\n    write_output(q__count_i_queue[last]);\n",
                "is a collection",
            ),
            (
                "    variable line__text[4__count_i] := \"ab\";\n    write_output(line__text[first .. first + (first - 1__count_i)]);\n",
                "counts from an anchor twice",
            ),
            (
                "    variable m__count_i_to_count_i_map[2__count_i] range ? := {};\n    write_output(\"{m__count_i_to_count_i_map[first]}\");\n",
                "is a collection",
            ),
        ] {
            let d = check_source(&main_with(body));
            assert!(
                d.iter()
                    .any(|d| d.code == "L0826" && d.message.contains(says)),
                "{body}: {d:?}"
            );
        }
        // `first` is a position anywhere (LN-1013): an `index`, never a
        // count.
        assert!(codes(&main_with("    variable at__index_i range ? := first;\n")).is_empty());
        assert_eq!(
            codes(&main_with("    variable n__count_i range ? := first;\n")),
            vec!["L0716"]
        );
        // `first()` and `last()` are still a collection's methods.
        assert!(check_source(&main_with(
            "    variable q__count_i_queue[2__count_i] range ? := {};\n    variable empty__flag := q__count_i_queue.last() is null;\n    variable none__flag := q__count_i_queue.first() is null;\n"
        ))
        .is_empty());
        // Counting back by hand: unanchored, it is L0827 with the `last`
        // form; after `first +`, a warning with the `last` form.
        let d = check_source(&main_with(
            "    constant FROM_END__COUNT_I := 3__count_i;\n    constant SKIP__COUNT_I := 2__count_i;\n    variable xs__count_i[4__count_i] range ? := { all := 0 };\n    write_output(\"{xs__count_i[xs__count_i.capacity() - 1__count_i]}\");\n    write_output(\"\\n\");\n    write_output(\"{xs__count_i[first + (xs__count_i.capacity() - FROM_END__COUNT_I)]}\");\n    write_output(\"\\n\");\n    write_output(\"{xs__count_i[first + SKIP__COUNT_I .. last].sum()}\");\n",
        ));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0827", "L0907"],
            "{d:?}"
        );
        assert!(
            d[0].help
                .as_deref()
                .is_some_and(|h| h.contains("write `xs__count_i[last]`")),
            "{d:?}"
        );
        assert!(
            d[1].message
                .contains("write `xs__count_i[last - FROM_END__COUNT_I + 1__count_i]`"),
            "{d:?}"
        );
        assert_eq!(d[1].severity, super::Severity::Warning);
        // The same without parentheses, a chain read left to right
        // (LN-1655), is the same warning, quoting it as written (LN-1691).
        let d = check_source(&main_with(
            "    constant FROM_END__COUNT_I := 3__count_i;\n    variable xs__count_i[4__count_i] range ? := { all := 0 };\n    write_output(\"{xs__count_i[first + xs__count_i.capacity() - FROM_END__COUNT_I]}\");\n    write_output(\"\\n\");\n",
        ));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0907"],
            "{d:?}"
        );
        assert!(
            d[0].message.contains(
                "`xs__count_i[first + xs__count_i.capacity() - FROM_END__COUNT_I]` counts back from the end by hand: write `xs__count_i[last - FROM_END__COUNT_I + 1__count_i]`"
            ),
            "{d:?}"
        );
        // Another array's length is not the same thing.
        assert!(check_source(&main_with(
            "    variable xs__count_i[4__count_i] range ? := { all := 0 };\n    variable ys__count_i[2__count_i] range ? := { all := 0 };\n    write_output(\"{xs__count_i[first + (ys__count_i.capacity() - 1__count_i)]}\");\n    write_output(\"\\n\");\n"
        ))
        .is_empty());
    }

    /// Recipes for arrays indexed by a choice (R102).
    pub(crate) fn choice_array_types() -> Vec<super::Recipe> {
        vec![super::Recipe {
            file: "choices.recipe".into(),
            source: "choice heading {
    NORTH__HEADING,
    EAST__HEADING,
    SOUTH__HEADING,
    WEST__HEADING,
}

choice register {
    A__REGISTER,
    B__REGISTER,
}

record machine {
    registers__count_i[register] range -1_000_000_000__count_i .. 1_000_000_000__count_i;
    position__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i;
}
"
            .into(),
        }]
    }

    /// Arrays indexed by a choice (R102): a constant whose list is written
    /// out of member order, a fill, a choice before a size, a record
    /// field, a module-level and a local array, a parameter, and a
    /// for-each in member order (natively too).
    pub(crate) const CHOICE_ARRAYS: &str = r#"constant RIGHT_OF__HEADING[heading] := {
    WEST__HEADING := NORTH__HEADING,
    NORTH__HEADING := EAST__HEADING,
    EAST__HEADING := SOUTH__HEADING,
    SOUTH__HEADING := WEST__HEADING,
};
constant START_GRID__COUNT_I[x: heading][y: 2__count_i] := {
    NORTH__HEADING := {
        1__count_i,
        2__count_i,
    },
    EAST__HEADING := {
        3__count_i,
        4__count_i,
    },
    SOUTH__HEADING := {
        5__count_i,
        6__count_i,
    },
    WEST__HEADING := {
        7__count_i,
        8__count_i,
    },
};
constant START_REGISTERS__COUNT_I[register] := {
    B__REGISTER := 5__count_i,
    A__REGISTER := 1__count_i,
};
constant STEP_GAIN__COUNT_I := 10__count_i;
constant TURNS__COUNT_I := 6__count_i;

function total__count_i(counts__count_i[] range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {
    variable sum__count_i range -1_000_000_000__count_i .. 1_000_000_000__count_i := 0;
    start loop_each for count__count_i in counts__count_i {
        sum__count_i := sum__count_i + count__count_i;
        restart loop_each;
    } end loop_each;
    return sum__count_i;
} end total__count_i;

function stepped__machine(current__machine, register__register) {
    variable next__machine := current__machine;
    next__machine.registers__count_i[register__register] := next__machine.registers__count_i[register__register] + STEP_GAIN__COUNT_I;
    next__machine.position__count_i := next__machine.position__count_i + 1__count_i;
    return next__machine;
} end stepped__machine;

procedure main(void) {
    variable facing__heading := NORTH__HEADING;
    variable steps__count_i[heading] range ? := { all := 0 };
    variable grid__count_i[x: heading][y: 2__count_i] range ? := START_GRID__COUNT_I;
    variable cpu__machine := machine {
        registers__count_i := START_REGISTERS__COUNT_I,
        position__count_i := 0,
    };
    start loop_turn if loop_turn.restarts() < TURNS__COUNT_I {
        facing__heading := RIGHT_OF__HEADING[facing__heading];
        steps__count_i[facing__heading] := steps__count_i[facing__heading] + 1__count_i;
        restart loop_turn;
    } end loop_turn;
    start context_shown_20 on facing__heading {
        NORTH__HEADING {
            write_output("NORTH__HEADING");
            leave context_shown_20;
        }
        EAST__HEADING {
            write_output("EAST__HEADING");
            leave context_shown_20;
        }
        SOUTH__HEADING {
            write_output("SOUTH__HEADING");
            leave context_shown_20;
        }
        WEST__HEADING {
            write_output("WEST__HEADING");
            leave context_shown_20;
        }
    } end context_shown_20;
    write_output("\n");
    write_output("{{");
    start loop_shown_22 for shown_22__count_i in steps__count_i {
        start context_shown_24 if loop_shown_22.restarts() > 0 {
            write_output(", ");
            leave context_shown_24;
        } end context_shown_24;
        write_output("{shown_22__count_i}");
        restart loop_shown_22;
    } end loop_shown_22;
    write_output("}}");
    write_output("\n");
    write_output("{steps__count_i[EAST__HEADING]}");
    write_output("\n");
    write_output("{total__count_i(steps__count_i)}");
    write_output("\n");
    write_output("{grid__count_i[x: WEST__HEADING][y: last]}");
    write_output("\n");
    write_output("{{");
    start loop_shown_29 for shown_29__count_i in grid__count_i[x: SOUTH__HEADING] {
        start context_shown_30 if loop_shown_29.restarts() > 0 {
            write_output(", ");
            leave context_shown_30;
        } end context_shown_30;
        write_output("{shown_29__count_i}");
        restart loop_shown_29;
    } end loop_shown_29;
    write_output("}}");
    write_output("\n");
    cpu__machine := cpu__machine.stepped__machine(A__REGISTER);
    write_output("{{");
    start loop_shown_32 for shown_32__count_i in cpu__machine.registers__count_i {
        start context_shown_33 if loop_shown_32.restarts() > 0 {
            write_output(", ");
            leave context_shown_33;
        } end context_shown_33;
        write_output("{shown_32__count_i}");
        restart loop_shown_32;
    } end loop_shown_32;
    write_output("}}");
    write_output("\n");
    write_output("{cpu__machine.registers__count_i[B__REGISTER]}");
    write_output("\n");
    write_output("{RIGHT_OF__HEADING.capacity()}");
    write_output("\n");
    start loop_each for item__heading in RIGHT_OF__HEADING {
        start context_shown_37 on item__heading {
            NORTH__HEADING {
                write_output("NORTH__HEADING");
                leave context_shown_37;
            }
            EAST__HEADING {
                write_output("EAST__HEADING");
                leave context_shown_37;
            }
            SOUTH__HEADING {
                write_output("SOUTH__HEADING");
                leave context_shown_37;
            }
            WEST__HEADING {
                write_output("WEST__HEADING");
                leave context_shown_37;
            }
        } end context_shown_37;
        write_output("\n");
        restart loop_each;
    } end loop_each;
    return;
} end main;
"#;

    pub(crate) const CHOICE_ARRAYS_OUTPUT: &str = "SOUTH__HEADING\n{1, 2, 2, 1}\n2\n6\n8\n{5, 6}\n{11, 5}\n5\n4\nEAST__HEADING\nSOUTH__HEADING\nWEST__HEADING\nNORTH__HEADING\n";

    #[test]
    fn arrays_indexed_by_a_choice() {
        let types = choice_array_types();
        assert_eq!(
            run_in(&types, CHOICE_ARRAYS, "main", ".".into()).unwrap(),
            CHOICE_ARRAYS_OUTPUT
        );
        let codes = |src: &str| -> Vec<(&'static str, String)> {
            super::front_end_with(src, &types)
                .1
                .iter()
                .map(|d| (d.code, d.message.clone()))
                .collect()
        };
        let body = |line: &str| {
            main_with(&format!(
                "    variable facing__heading := NORTH__HEADING;\n    variable steps__count_i[heading] range ? := {{ all := 0 }};\n    variable plain__count_i[4__count_i] range ? := {{ all := 0 }};\n{line}"
            ))
        };
        for (line, says) in [
            (
                "    steps__count_i[first] := 1__count_i;\n",
                "so its index is a `heading` value",
            ),
            (
                "    steps__count_i[A__REGISTER] := 1__count_i;\n",
                "this is a `register` choice",
            ),
            (
                "    plain__count_i[facing__heading] := 1__count_i;\n",
                "is indexed by position",
            ),
            (
                "    write_output(\"{steps__count_i[first .. first].sum()}\");\n",
                "has no positions to view",
            ),
        ] {
            let d = codes(&body(line));
            assert!(
                d.len() == 1 && d[0].0 == "L0828" && d[0].1.contains(says),
                "{line}: {d:?}"
            );
        }
        for (decl, says) in [
            (
                "constant R__HEADING[heading] := {\n    WEST__HEADING := NORTH__HEADING,\n    NORTH__HEADING := EAST__HEADING,\n    NORTH__HEADING := SOUTH__HEADING,\n};\n",
                "missing `EAST__HEADING`, `SOUTH__HEADING`; listed more than once: `NORTH__HEADING`",
            ),
            (
                "constant R__HEADING[heading] := {\n    NORTH__HEADING,\n    EAST__HEADING,\n    SOUTH__HEADING,\n    WEST__HEADING,\n};\n",
                "so each item names its member",
            ),
            (
                "constant R__COUNT_I[2__count_i] := {\n    A__REGISTER := 1__count_i,\n    B__REGISTER := 2__count_i,\n};\n",
                "is indexed by position, so its items don't name",
            ),
            (
                "constant R__COUNT_I[register] := {\n    A__REGISTER := 1__count_i,\n    C__REGISTER := 2__count_i,\n};\n",
                "`C__REGISTER` is not a member of `register`",
            ),
            (
                "variable q__count_i_queue[register] range -1_000_000_000__count_i .. 1_000_000_000__count_i := {};\n",
                "a collection's capacity is a number",
            ),
        ] {
            let d = codes(&format!("{decl}{}", main_with("")));
            assert!(
                d.iter().any(|d| d.0 == "L0828" && d.1.contains(says)),
                "{decl}: {d:?}"
            );
        }
        // Mixing named and plain items is a syntax error.
        let d = codes(
            "constant R__COUNT_I[register] := {\n    A__REGISTER := 1__count_i,\n    2,\n};\n",
        );
        assert!(d.iter().any(|d| d.0 == "L0828"), "{d:?}");
    }

    /// K11: a proof-line word is a name outside proof lines, so a record
    /// may be called `invariant`, while the same word opens a proof line.
    #[test]
    fn a_proof_word_names_a_type_outside_proof_lines() {
        let recipes = vec![super::Recipe {
            file: "words.recipe".into(),
            source: "record invariant {\n    from__count_i range 0 .. 9__count_i;\n}\n".into(),
        }];
        let src = "procedure main(void) {\n    variable x__invariant := invariant {\n        from__count_i := 1__count_i,\n    };\n    -- invariant x__invariant.from__count_i >= 0;\n    write_output(\"{x__invariant.from__count_i}\");\n    write_output(\"\\n\");\n    return;\n} end main;\n";
        let (_, diags) = super::front_end_with(src, &recipes);
        let errors: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == crate::diag::Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:#?}");
        assert_eq!(run_in(&recipes, src, "main", ".".into()).unwrap(), "1\n");
    }

    /// A fill with keys (LN-482): `all := value,` first, then the members
    /// it doesn't cover, in a declaration and an assignment (R113).
    pub(crate) const KEYED_FILL: &str = r#"procedure main(void) {
    constant FIVE__COUNT_I := 5__count_i;
    constant SEVEN__COUNT_I := 7__count_i;
    variable steps__count_i[heading] range ? := {
        all := 0,
        WEST__HEADING := SEVEN__COUNT_I,
        EAST__HEADING := FIVE__COUNT_I,
    };
    start loop_each for s__count_i in steps__count_i {
        write_output("{s__count_i} ");
        restart loop_each;
    } end loop_each;
    write_output("\n");
    steps__count_i := {
        all := 1__count_i,
        NORTH__HEADING := FIVE__COUNT_I,
    };
    start loop_again for s__count_i in steps__count_i {
        write_output("{s__count_i} ");
        restart loop_again;
    } end loop_again;
    write_output("\n");
    return;
} end main;
"#;

    pub(crate) const KEYED_FILL_OUTPUT: &str = "0 5 0 7 \n5 1 1 1 \n";

    #[test]
    fn a_keyed_fill_gives_all_the_rest_and_comes_first() {
        let types = choice_array_types();
        assert_eq!(
            run_in(&types, KEYED_FILL, "main", ".".into()).unwrap(),
            KEYED_FILL_OUTPUT
        );
        let found = |decl: &str| -> Vec<(&'static str, String, Option<String>)> {
            super::front_end_with(&format!("{decl}{}", main_with("")), &types)
                .1
                .iter()
                .filter(|d| d.severity == crate::diag::Severity::Error)
                .map(|d| (d.code, d.message.clone(), d.help.clone()))
                .collect()
        };
        // The fill before LN-482.
        assert_eq!(
            found("variable g__count_i[4__count_i] range 0 .. 9__count_i := { all 0 };\n"),
            vec![(
                "L0233",
                "a fill is written `{ all := value }`".to_string(),
                Some(
                    "write `{ all := 0 }` (LN-482): `all` is a key, the rest of the positions"
                        .to_string()
                ),
            )]
        );
        // `all` comes first, and a fill alone has no comma.
        let d = found(
            "constant R__COUNT_I[heading] := {\n    NORTH__HEADING := 1__count_i,\n    all := 0,\n};\n",
        );
        assert!(
            d.iter()
                .any(|d| d.0 == "L0234" && d.1.contains("comes first")),
            "{d:?}"
        );
        let d = found("variable g__count_i[4__count_i] range 0 .. 9__count_i := { all := 0, };\n");
        assert_eq!(d.len(), 1, "{d:?}");
        assert_eq!(d[0].0, "L0234");
        // A member named twice, and keys on an array indexed by position.
        let d = found("constant R__COUNT_I[heading] := {\n    all := 0,\n    NORTH__HEADING := 1__count_i,\n    NORTH__HEADING := 1__count_i,\n};\n");
        assert!(
            d.iter().any(|d| d.0 == "L0828"
                && d.1.contains("listed more than once: `NORTH__HEADING`")
                && !d.1.contains("missing")),
            "{d:?}"
        );
        let d = found("constant R__COUNT_I[4__count_i] := {\n    all := 0,\n    NORTH__HEADING := 1__count_i,\n};\n");
        assert!(
            d.iter()
                .any(|d| d.0 == "L0828" && d.1.contains("indexed by position")),
            "{d:?}"
        );
    }

    /// Every anchor of R99, with and without a count, and a chain of `+`
    /// counts (natively too).
    pub(crate) fn anchors_program() -> String {
        main_with(
            "    constant FILL__COUNT_I := 7__count_i;\n    constant SECOND_MARK__COUNT_I := 2__count_i;\n    constant THIRD_MARK__COUNT_I := 3__count_i;\n    constant LAST_MARK__COUNT_I := 9__count_i;\n    constant WORLD_START__COUNT_I := 6__count_i;\n    constant WORLD_LENGTH__COUNT_I := 5__count_i;\n    constant WORLD_FROM_END__COUNT_I := 4__count_i;\n    constant PREFIX_LENGTH__COUNT_I := 3__count_i;\n    constant XS_LENGTH__COUNT_I := 4__count_i;\n    constant TAIL_LENGTH__COUNT_I := 2__count_i;\n    constant TAIL_START__COUNT_I := 2__count_i;\n    variable xs__count_i[4__count_i] range ? := { all := FILL__COUNT_I };\n    variable line__text[16__count_i] := \"hello world\";\n    variable i__count_i range ? := 1__count_i;\n    xs__count_i[first] := 1__count_i;\n    xs__count_i[first + i__count_i] := SECOND_MARK__COUNT_I;\n    xs__count_i[first + i__count_i + 1__count_i] := THIRD_MARK__COUNT_I;\n    xs__count_i[last] := LAST_MARK__COUNT_I;\n    write_output(\"{{\");\n    start loop_shown_17 for shown_17__count_i in xs__count_i {\n        start context_shown_19 if loop_shown_17.restarts() > 0 {\n            write_output(\", \");\n            leave context_shown_19;\n        } end context_shown_19;\n        write_output(\"{shown_17__count_i}\");\n        restart loop_shown_17;\n    } end loop_shown_17;\n    write_output(\"}}\");\n    write_output(\"\\n\");\n    write_output(line__text[first + WORLD_START__COUNT_I .. first + WORLD_START__COUNT_I + (WORLD_LENGTH__COUNT_I - 1__count_i)]);\n    write_output(\"\\n\");\n    write_output(line__text[last]);\n    write_output(\"\\n\");\n    write_output(line__text[last - WORLD_FROM_END__COUNT_I .. last + ((PREFIX_LENGTH__COUNT_I - WORLD_FROM_END__COUNT_I) - 1__count_i)]);\n    write_output(\"\\n\");\n    start loop_walk if loop_walk.restarts() < XS_LENGTH__COUNT_I {\n        write_output(\"{xs__count_i[first + loop_walk.restarts()]}\");\n        write_output(\"\\n\");\n        restart loop_walk;\n    } end loop_walk;\n    start loop_back if loop_back.restarts() < TAIL_LENGTH__COUNT_I {\n        write_output(\"{xs__count_i[first + loop_back.restarts() + TAIL_START__COUNT_I]}\");\n        write_output(\"\\n\");\n        restart loop_back;\n    } end loop_back;\n",
        )
    }

    /// The output of `anchors_program`.
    pub(crate) const ANCHORS_OUTPUT: &str = "{1, 2, 3, 9}\nworld\nd\nwor\n1\n2\n3\n9\n3\n9\n";

    /// R99: every position is written from an anchor; a bare number or
    /// variable is L0827 with the anchored form to write.
    #[test]
    fn positions_are_written_from_an_anchor() {
        let body = |line: &str| {
            main_with(&format!(
                "    constant FILL__COUNT_I := 7__count_i;\n    variable xs__count_i[4__count_i] range ? := {{ all := FILL__COUNT_I }};\n    variable line__text[16__count_i] := \"hello world\";\n    variable i__count_i range ? := 1__count_i;\n{line}"
            ))
        };
        for (line, fix) in [
            ("    write_output(\"{xs__count_i[0]}\");\n", "xs__count_i[first]"),
            (
                "    write_output(\"{xs__count_i[i__count_i]}\");\n",
                "xs__count_i[first + i__count_i]",
            ),
            (
                "    write_output(xs__count_i[i__count_i + 1__count_i]);\n",
                "xs__count_i[first + i__count_i + 1__count_i]",
            ),
            (
                "    write_output(xs__count_i[i__count_i - 1__count_i]);\n",
                "xs__count_i[first + i__count_i - 1__count_i]",
            ),
            (
                "    write_output(xs__count_i[-1__count_i]);\n",
                "xs__count_i[last]",
            ),
            (
                "    write_output(xs__count_i[i__count_i + first]);\n",
                "xs__count_i[first + i__count_i]",
            ),
            (
                "    write_output(line__text[1__count_i .. first + 1__count_i]);\n",
                "line__text[first + 1__count_i .. first + 1__count_i]",
            ),
            ("    xs__count_i[1__count_i] := 1__count_i;\n", "xs__count_i[first + 1__count_i]"),
            (
                "    xs__count_i[i__count_i] := FILL__COUNT_I;\n",
                "xs__count_i[first + i__count_i]",
            ),
            // A context's pass number is a count, not an anchor (LN-316).
            (
                "    start loop_walk if loop_walk.restarts() < 1__count_i {\n        write_output(xs__count_i[loop_walk.restarts()]);\n        restart loop_walk;\n    } end loop_walk;\n",
                "xs__count_i[first + loop_walk.restarts()]",
            ),
            (
                "    start loop_walk if loop_walk.restarts() < 1__count_i {\n        write_output(xs__count_i[loop_walk.restarts() + 1__count_i]);\n        restart loop_walk;\n    } end loop_walk;\n",
                "xs__count_i[first + loop_walk.restarts() + 1__count_i]",
            ),
            (
                "    start loop_walk if loop_walk.restarts() < 1__count_i {\n        write_output(xs__count_i[loop_walk.restarts() - 1__count_i]);\n        restart loop_walk;\n    } end loop_walk;\n",
                "xs__count_i[first + loop_walk.restarts() - 1__count_i]",
            ),
        ] {
            let d = check_source(&body(line));
            assert_eq!(
                d.iter().map(|d| d.code).collect::<Vec<_>>(),
                vec!["L0827"],
                "{line}: {d:?}"
            );
            let help = d[0].help.clone().unwrap_or_default();
            assert!(help.contains(&format!("write `{fix}`")), "{line}: {help}");
            if line.contains("restarts()]") || line.contains("restarts() ") {
                assert!(
                    d[0].message
                        .contains("`loop_walk.restarts()` is a count of passes, not an anchor"),
                    "{}",
                    d[0].message
                );
            }
        }
        // Every anchor, with and without a count; a chain of `+` counts.
        assert_eq!(run(&anchors_program()).unwrap(), ANCHORS_OUTPUT);
        // A position before `first` is an error, never wrapping around:
        // known when compiling, it is reported then (R100, LN-1487).
        assert_eq!(
            check_source(&body(
                "    write_output(\"{xs__count_i[first - 1__count_i]}\");\n"
            ))
            .iter()
            .map(|d| d.code)
            .collect::<Vec<_>>(),
            vec!["L0726"]
        );
        // Map keys are keys, not positions; array sizes are capacities.
        assert!(check_source(&main_with(
            "    constant KEY__COUNT_I := 5__count_i;\n    variable m__count_i_to_count_i_map[4__count_i] range ? := {};\n    variable v__count_i_n range ? := null;\n    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(KEY__COUNT_I, 1__count_i);\n    v__count_i_n := m__count_i_to_count_i_map[KEY__COUNT_I];\n"
        ))
        .is_empty());
    }

    /// There is no null default (R91): `otherwise` is a targeted error.
    #[test]
    fn there_is_no_null_default() {
        let d = check_source(&main_with(
            "    variable at__index_i_n range ? := \"a,b\".find(\",\");\n    variable n__index_i range ? := first;\n    n__index_i := at__index_i_n otherwise first;\n",
        ));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0825"],
            "{d:?}"
        );
        let help = d[0].help.as_deref().unwrap();
        assert!(
            help.contains("on at__index_i_n { null { ... } not null { ... } }")
                && help.contains("leave context_x if at__index_i_n is null;")
                && help.contains("return ... if"),
            "{help}"
        );
        // A call is copied into a constant first.
        let d = check_source(&main_with(
            "    write_output(\"a,b\".find(\",\") otherwise 0);\n",
        ));
        assert_eq!(d[0].code, "L0825");
        assert!(
            d[0].help
                .as_deref()
                .unwrap()
                .contains("copy it into a constant first"),
            "{d:?}"
        );
        // The declaration is kept, its value the left operand, so its name
        // is declared after (LN-1737): only L0825 is reported.
        let d = check_source(&main_with(
            "    variable x__count_i_n range 0 .. 9__count_i := null;\n    variable y__count_i range 0 .. 9__count_i := x__count_i_n ?? 0;\n    y__count_i := y__count_i + 1__count_i;\n    write_output(\"{y__count_i}\");\n",
        ));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0825"],
            "{d:?}"
        );
        // `otherwise` is no longer a keyword: it is an ordinary word.
        assert!(!crate::lexer::KEYWORDS.iter().any(|k| k.word == "otherwise"));
        // A guard proves presence for the rest of the block; `return ...
        // if` in a function, too.
        assert!(check_source(
            "function plus__count_i_n(x__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return null if x__count_i_n is null;\n    return x__count_i_n + 1__count_i;\n} end plus__count_i_n;\n"
        )
        .is_empty());
        // A guard is not the end of a function: it still needs a return.
        let d = check_source(
            "function f__count_i_n(x__count_i_n range -1_000_000_000__count_i .. 1_000_000_000__count_i) range -1_000_000_000__count_i .. 1_000_000_000__count_i {\n    return null if x__count_i_n is null;\n} end f__count_i_n;\n",
        );
        assert!(
            d.iter().any(|d| d.code == "L0503" || d.code == "L0504"),
            "{d:?}"
        );
    }
}
