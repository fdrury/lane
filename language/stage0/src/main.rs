//! `lane`: Stage 0 bootstrap compiler for the Lane language.
//!
//! Usage (see `lane help` for the full explanation):
//!   lane check <file.lane>... [--format human|json]
//!   lane run <file.lane> --start <procedure> [--engine vm|tree] [-- arguments...]
//!   lane build <file.lane> --start <procedure> [--target <target>] [-o out]
//!   lane units <file.lane>
//!   lane taste <file.lane> --start <procedure> [--save run.taste]  (coverage)
//!   lane explain <CODE>
//!   lane preheat
//!   lane help

mod ast;
mod builtins;
mod check;
mod collections;
mod diag;
mod help;
mod interp;
mod lexer;
mod names;
mod native;
mod outcomes;
mod parser;
mod process;
mod project;
mod ranges;
mod scalars;
mod span;
mod taster;
#[cfg(test)]
mod tests_days_6_10;
#[cfg(test)]
mod tests_findings_2016;
#[cfg(test)]
mod tests_numbers;
#[cfg(test)]
mod tests_outcomes;
#[cfg(test)]
mod tests_ranges;
mod units;
mod vm;
mod walk;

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
pub struct Parsed {
    pub program: ast::Program,
    pub comment_lines: Vec<u32>,
    pub diags: Vec<Diagnostic>,
}

/// Lex and parse a `.lane` file. `file` numbers it among the program's
/// files (0 for the program itself), so every span says where it is.
pub fn parse_file(source: &str, file: u16) -> Parsed {
    let mut diags = Vec::new();
    let mut comment_lines = Vec::new();
    let tokens = lex_file(source, file, &mut diags, &mut comment_lines);
    let mut p = parser::Parser::new(&tokens).with_source(source);
    let program = p.parse_program();
    diags.extend(p.diags);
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
    let mut parsed = parse_file(source, 0);
    for u in &parsed.program.uses {
        parsed.diags.push(project::no_root(u.span));
    }
    check_parsed(parsed, recipes, Vec::new())
}

/// Check a parsed file with its recipes and the items it imports (already
/// checked in their modules), then lower it for the engines: arrays
/// indexed by a choice, outcomes, and unit conversions.
pub fn check_parsed(
    parsed: Parsed,
    recipes: &[Recipe],
    imported: Vec<ast::Imported>,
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
    let language = Recipe {
        file: process::RECIPE_FILE.to_string(),
        source: process::RECIPE.to_string(),
    };
    for r in std::iter::once(&language).chain(recipes) {
        let mut rdiags = Vec::new();
        let tokens = lexer::lex(&r.source, &mut rdiags, &mut Vec::new());
        let mut p = parser::Parser::new(&tokens);
        for mut item in p.parse_recipe() {
            match &mut item {
                ast::Item::Record(d) => d.file = Some(r.file.clone()),
                ast::Item::Choice(d) => d.file = Some(r.file.clone()),
                ast::Item::TextType(d) => d.file = Some(r.file.clone()),
                ast::Item::Unit(d) => d.file = Some(r.file.clone()),
                ast::Item::Outcome(d) => d.file = Some(r.file.clone()),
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
    diags.extend(parse_diags);
    let mut program = std::mem::take(&mut parsed_program);
    items.append(&mut program.items);
    program.items = items;
    program.imported = imported;
    let mut c = check::Checker::new(comment_lines);
    c.check_program(&program);
    // Type errors certain from the program alone (L0834), once the rest
    // checks: the VM would stop at them every time (R100).
    if !diags
        .iter()
        .chain(&c.diags)
        .any(|d| d.severity == Severity::Error)
    {
        c.diags.extend(scalars::check(&program));
    }
    // R102: arrays indexed by a choice become plain arrays for the unit
    // checker and the engines (member counts, lists in member order).
    check::lower_choice_arrays(&mut program);
    // R38: outcomes become records and choices the engines already run.
    outcomes::lower(&mut program);
    // Units (R96) are checked at compile time; the only thing that reaches
    // the engines is a conversion (R25), wrapped around the value it
    // converts, below.
    let (unit_diags, unit_report) = units::check(&program);
    c.diags.extend(unit_diags);
    units::apply(&mut program, &unit_report);
    // Ranges (R22, R98) are checked on the program as the engines will
    // see it; what reaches them is a range check around a stored value
    // that can't be proved in range, wrapped below.
    let errors = diags
        .iter()
        .chain(&c.diags)
        .any(|d| d.severity == Severity::Error);
    let (range_diags, range_report, range_plan) = ranges::check(&program, errors);
    c.diags.extend(range_diags);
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
    const CASCADE: &[&str] = &["L0502", "L0503", "L0504", "L0508", "L0605"];
    diags.extend(c.diags.into_iter().filter(|d| {
        !(d.file.is_none()
            && CASCADE.contains(&d.code)
            && broken
                .iter()
                .any(|(a, b)| d.span.line >= *a && d.span.line <= *b))
    }));
    diags.sort_by_key(|d| (d.file.clone(), d.span.file, d.span.line, d.span.col));
    // A place read and written by one statement (`x[i] += 2;`) is checked
    // twice; report each problem once.
    diags.dedup_by(|a, b| {
        a.code == b.code && a.file == b.file && a.span == b.span && a.message == b.message
    });
    ranges::apply(&mut program, &range_plan);
    (program, diags)
}

pub fn check_source(source: &str) -> Vec<Diagnostic> {
    front_end(source).1
}

/// Which execution engine runs a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// The Lane IR virtual machine (default).
    Vm,
    /// The original tree-walking interpreter, kept for cross-checking.
    Tree,
}

/// Check and run a program with the default engine (the VM).
/// Ok holds warnings; Err holds the errors that stopped it.
pub fn run_source(
    source: &str,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    run_source_with(Engine::Vm, source, entry, base_dir, out)
}

/// Check and run a program with the chosen engine.
pub fn run_source_with(
    engine: Engine,
    source: &str,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    run_program(engine, source, &[], entry, base_dir, out)
}

/// Check and run a program, with its folder's recipes, on an engine.
pub fn run_program(
    engine: Engine,
    source: &str,
    recipes: &[Recipe],
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let (program, diags) = front_end_with(source, recipes);
    run_checked(engine, program, diags, entry, base_dir, out)
}

/// Run a checked program (with its diagnostics) on an engine, unless it
/// has errors.
pub fn run_checked(
    engine: Engine,
    program: ast::Program,
    diags: Vec<Diagnostic>,
    entry: &str,
    base_dir: std::path::PathBuf,
    out: &mut dyn std::io::Write,
) -> Result<Vec<Diagnostic>, Vec<Diagnostic>> {
    let process = process::Process::real(Vec::new());
    run_process(engine, program, diags, entry, base_dir, out, process).map(|(d, _)| d)
}

/// `run_checked` in `process` (its arguments, standard input and error):
/// Ok holds the warnings and the exit status the program set.
pub fn run_process(
    engine: Engine,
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
    if engine == Engine::Vm {
        let ir = vm::compile(&program);
        let mut machine = vm::Vm::new(&ir, base_dir, out);
        machine.process = process;
        return match machine.run_entry(entry) {
            Ok(()) => Ok((diags, machine.process.exit_status)),
            Err(e) => Err(vec![e]),
        };
    }
    let mut it = match interp::Interp::new(&program, base_dir, out) {
        Ok(it) => it,
        Err(e) => return Err(vec![e]),
    };
    it.process = process;
    match it.run_entry(entry) {
        Ok(()) => Ok((diags, it.process.exit_status)),
        Err(e) => Err(vec![e]),
    }
}

/// The program's arguments as the bytes the system gave.
fn arguments_bytes(arguments: &[String]) -> Vec<Vec<u8>> {
    arguments.iter().map(|a| a.as_bytes().to_vec()).collect()
}

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  lane check <file.lane>... [--format human|json]\n  lane run <file.lane> --start <procedure> [--engine vm|tree] [-- arguments...]\n  lane build <file.lane> --start <procedure> [--target windows-x86-64|linux-x86-64] [-o out]\n  lane units <file.lane>\n  lane ranges <file.lane>\n  lane taste <file.lane> --start <procedure> [--save <file.taste>]   (coverage)\n  lane explain <CODE>\n  lane preheat\n  lane help        (start here: explains everything)"
    );
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        return usage();
    };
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
        "run" => {
            let Some(file) = args.get(1) else {
                return usage();
            };
            let mut entry = None;
            let mut engine = Engine::Vm;
            // Everything after `--` is the program's own arguments.
            let (args, arguments) = match args.iter().position(|a| a == "--") {
                Some(at) => (&args[..at], &args[at + 1..]),
                None => (&args[..], &[][..]),
            };
            let mut k = 2;
            while k < args.len() {
                match (args[k].as_str(), args.get(k + 1).map(String::as_str)) {
                    ("--start", Some(e)) => entry = Some(e.to_string()),
                    ("--engine", Some("vm")) => engine = Engine::Vm,
                    ("--engine", Some("tree")) => engine = Engine::Tree,
                    _ => return usage(),
                }
                k += 2;
            }
            let Some(entry) = entry else {
                eprintln!("lane run needs `--start <procedure>` (there is no implicit `main`)");
                return ExitCode::from(2);
            };
            let source = match std::fs::read_to_string(file) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("cannot read `{file}`: {e}");
                    return ExitCode::from(2);
                }
            };
            let base = std::path::Path::new(file)
                .parent()
                .map(|p| p.to_path_buf())
                .unwrap_or_default();
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
                }
            };
            let stdout = std::io::stdout();
            let mut out = std::io::BufWriter::new(stdout.lock());
            let process = process::Process::real(arguments_bytes(arguments));
            let result = run_process(
                engine,
                loaded.program,
                loaded.diags,
                &entry,
                base,
                &mut out,
                process,
            );
            drop(out);
            let (diags, code) = match result {
                Ok((w, status)) => (w, ExitCode::from(status)),
                Err(e) => (e, ExitCode::from(1)),
            };
            for d in &diags {
                eprint!("{}", loaded.sources.render(d));
            }
            code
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
                let loaded = match project::load(std::path::Path::new(f), &source) {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("{e}");
                        return ExitCode::from(2);
                    }
                };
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
                ExitCode::from(1)
            } else {
                ExitCode::SUCCESS
            }
        }
        "build" => native::build_command(&args[1..]),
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
                    return ExitCode::from(2);
                }
            };
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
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
                ExitCode::from(1)
            }
        }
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
                    return ExitCode::from(2);
                }
            };
            let loaded = match project::load(std::path::Path::new(file), &source) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{e}");
                    return ExitCode::from(2);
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
                ExitCode::from(1)
            }
        }
        _ => usage(),
    }
}

#[cfg(test)]
mod tests {
    use super::check_source;

    // Runnable programs, shared with the native back end's differential
    // tests (`native/mod.rs`), which run each on the VM and natively.
    pub(crate) const CONTEXTS_GUARDS_AND_CALLS: &str = r#"
function sum_to__count_i(limit__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable total__count_i range ? := 0;
    variable index__count_i range ? := 1;
    start context_sum {
        leave context_sum if index__count_i > limit__count_i;
        total__count_i := total__count_i + index__count_i;
        index__count_i := index__count_i + 1;
        restart context_sum;
    } end context_sum
    return total__count_i;
}

function double__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return value__count_i * 2;
}

procedure main(void) {
    variable result__count_i range ? := sum_to__count_i(10);
    variable grid__count_i[2][3] range ? := { all 7 };
    variable name__text[8] := "lane";
    result__count_i := double__count_i(result__count_i);
    print(result__count_i);
    grid__count_i[first + 1][first + 2] := 9;
    print(grid__count_i[first + 1][first + 2] + grid__count_i[first][first]);
    print(-7 mod 3);
    print((-7 / 2).round_toward_zero());
    print(name__text);
    return;
}
"#;

    pub(crate) const CHECK_BOUNDS: &str = "procedure main(void) {\n    variable a__count_i[2] range ? := { all 0 };\n    print(a__count_i[first + 2]);\n    return;\n}\n";

    pub(crate) const CHECK_DIVIDE: &str = "procedure main(void) {\n    print((7 / 2).round_toward_zero());\n    print(7 rem 3);\n    print(-7 rem 3);\n    print(7 mod 3);\n    print(-7 mod 3);\n    return;\n}\n";

    pub(crate) const CHECK_ZERO: &str = "procedure main(void) {\n    variable z__count_i range ? := 0;\n    print((7 / z__count_i).round_toward_zero());\n    return;\n}\n";

    pub(crate) const CHECK_ORDERED: &str = "procedure main(void) {
    variable n__count_i range ? := 5;
    variable a__count_i[2] range ? := { all 0 };
    variable i__count_i range ? := 2;
    start context_a if n__count_i > 3 {
        print(1);
        leave context_a;
    } else if n__count_i > 4 {
        print(2);
        leave context_a;
    } else {
        print(3);
        leave context_a;
    } end context_a
    start context_b if i__count_i >= 2 {
        print(4);
        leave context_b;
    } else if a__count_i[first + i__count_i] == 0 {
        print(5);
        leave context_b;
    } else {
        print(6);
        leave context_b;
    } end context_b
    return;
}
";

    pub(crate) const IF_AND_WHILE: &str = r#"
procedure main(void) {
    variable count__count_i range ? := 12;
    variable total__count_i range ? := 0;
    start context_clamp if count__count_i > 10 {
        count__count_i := 10;
        leave context_clamp;
    } else {
        // already within the limit
        leave context_clamp;
    } end context_clamp
    print(count__count_i);
    start context_add if total__count_i < 5 {
        total__count_i := total__count_i + 2;
        restart context_add;
    } else {
        // reached the target
        leave context_add;
    } end context_add
    print(total__count_i);
    start context_skipped if total__count_i < 0 {
        print(999);
        leave context_skipped;
    } else {
        // never negative
        leave context_skipped;
    } end context_skipped
    return;
}
"#;

    pub(crate) const ARMS_FLAGS_AND_CONTRACTS: &str = r#"
function sign_of__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000
ensures (sign_of__count_i >= -1) and (sign_of__count_i <= 1);
{
    start context_pick if value__count_i > 0 {
        return 1;
    } else if value__count_i < 0 {
        return -1;
    } else {
        return 0;
    } end context_pick
}

function half__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000
requires (value__count_i mod 2) == 0;
{
    return (value__count_i / 2).round_toward_zero();
}

procedure main(void) {
    variable seen__flag := false;
    print(sign_of__count_i(-5));
    start context_mark if sign_of__count_i(3) == 1 {
        seen__flag := true;
        leave context_mark;
    } else {
        // not positive: leave the flag unset
        leave context_mark;
    } end context_mark
    print(seen__flag);
    print(half__count_i(8));
    print(half__count_i(7));
    return;
}
"#;

    pub(crate) const INCREMENTS: &str = "procedure main(void) {\n    variable n__count_i range ? := 1;\n    n__count_i++;\n    n__count_i++;\n    n__count_i--;\n    print(n__count_i);\n    return;\n}\n";

    pub(crate) const COMPOUND_ASSIGNMENT: &str = "procedure main(void) {\n    variable n__count_i range ? := 10;\n    n__count_i += 5;\n    n__count_i -= (2 + 1);\n    print(n__count_i);\n    return;\n}\n";

    pub(crate) const LENGTH_AND_SIZE: &str = "procedure main(void) {\n    variable name__text[8] := \"lane\";\n    variable grid__count_i[3][5] range ? := { all 0 };\n    print(name__text.length);\n    print(name__text.size());\n    print(grid__count_i.length);\n    print(grid__count_i[first].length);\n    return;\n}\n";

    pub(crate) const BIT_PATTERNS: &str = r#"
procedure main(void) {
    variable a__bits32 := 0xffff_ffff;
    variable b__bits32 := 0x0000_000f;
    variable c__bits8 := to_bits8(200);
    print(a__bits32 +% 0x0000_0001);
    print(b__bits32 << 4);
    print(b__bits32 <<% 30);
    print(b__bits32 >>% 2);
    print((a__bits32 xor b__bits32) and 0x00ff_00ff);
    print(not b__bits32);
    print(to_count(0x10 +% b__bits32));
    print(c__bits8 *% 0x02);
    print(17 mod 5);
    return;
}
"#;

    pub(crate) const BITS_PLUS: &str = "procedure main(void) {\n    variable a__bits32 := 0x1;\n    print(a__bits32 + 0x1);\n    return;\n}\n";

    pub(crate) const BITS_SHIFT: &str = "procedure main(void) {\n    variable a__bits32 := 0x8000_0001;\n    print(a__bits32 << 32);\n    print(a__bits32 >> 40);\n    print(a__bits32 <<% 33);\n    return;\n}\n";

    pub(crate) const ARRAY_RESULTS: &str = "function double_all__count_i(values__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable out__count_i[3] range -1_000_000_000 to 1_000_000_000 := values__count_i;
    variable i__count_i range ? := 0;
    start context_each if i__count_i < 3 {
        out__count_i[first + i__count_i] := values__count_i[first + i__count_i] * 2;
        i__count_i++;
        restart context_each;
    } end context_each
    return out__count_i;
}
procedure main(void) {
    variable v__count_i[3] range ? := {
        1,
        2,
        3,
    };
    variable w__count_i[3] range ? := double_all__count_i(double_all__count_i(v__count_i));
    v__count_i := double_all__count_i(v__count_i);
    print(w__count_i);
    return;
}
";

    pub(crate) const ARRAY_COPY: &str = "procedure main(void) {
    variable a__count_i[3] range ? := { all 7 };
    variable b__count_i[3] range ? := { all 0 };
    b__count_i := a__count_i;
    print(b__count_i);
    return;
}
";

    pub(crate) const ARRAY_PARAMETERS: &str = r#"
function total__count_i(values__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable sum__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_each for value__count_i in values__count_i {
        sum__count_i += value__count_i;
        restart context_each;
    } end context_each
    return sum__count_i;
}

function first_of_three__count_i(values__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000
requires values__count_i.length == 3;
{
    return values__count_i[first];
}

procedure main(void) {
    variable short__count_i[2] range ? := { all 5 };
    variable long__count_i[4] range ? := { all 1 };
    print(total__count_i(short__count_i));
    print(total__count_i(long__count_i));
    print(first_of_three__count_i(long__count_i));
    return;
}
"#;

    pub(crate) const FOR_EACH_AND_RESTARTS: &str = r#"
procedure main(void) {
    variable word__text[8] := "lane";
    variable grid__count_i[2][3] range ? := { all 7 };
    start context_letters for letter__character in word__text {
        start context_stop if letter__character == " " {
            leave context_letters;
        } end context_stop
        print(context_letters.restarts());
        print(letter__character);
        restart context_letters;
    } end context_letters
    start context_ten if context_ten.restarts() < 3 {
        print(context_ten.restarts() * 10);
        restart context_ten;
    } end context_ten
    start context_rows for row__count_i in grid__count_i {
        start context_cells for cell__count_i in row__count_i {
            print((context_rows.restarts() * 10) + context_cells.restarts());
            restart context_cells;
        } end context_cells
        restart context_rows;
    } end context_rows
    return;
}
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
constant VNE_AIRSPEED__KNOTS_I := 250;
constant SAMPLE_COUNT__COUNT_I := 3;
variable samples__volts_i[SAMPLE_COUNT__COUNT_I] range -1_000_000_000 to 1_000_000_000 := {
    1,
    2,
    3,
};
variable history__volts_i[64] range -1_000_000_000 to 1_000_000_000 := { all 0 };

function add_wind__knots_i(
    true_airspeed__knots_i range -1_000_000_000 to 1_000_000_000,
    wind_speed__knots_i range -1_000_000_000 to 1_000_000_000,
) range -1_000_000_000 to 1_000_000_000 {
    return true_airspeed__knots_i + wind_speed__knots_i;
}

procedure scan(void) {
    variable index__count_i range ? := 0;
    start context_scan if index__count_i >= SAMPLE_COUNT__COUNT_I {
        leave context_scan;
    } else {
        samples__volts_i[first + index__count_i] := 0;
        index__count_i := index__count_i + 1;
        restart context_scan;
    } end context_scan
    return;
}
"#;

    #[test]
    fn good_program_has_no_diagnostics() {
        let d = super::front_end_with(GOOD, &test_units()).1;
        assert!(d.is_empty(), "unexpected diagnostics: {d:#?}");
    }

    #[test]
    fn lone_equals_is_rejected() {
        assert!(codes(
            "variable x__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nprocedure f(void) {\n    x__count_i = 1;\n    return;\n}\n"
        )
        .contains(&"L0104"));
    }

    #[test]
    fn mixed_operators_need_parentheses() {
        let src = "constant A__COUNT_I := 1;\nconstant B__COUNT_I := 2;\nconstant C__COUNT_I := A__COUNT_I * B__COUNT_I / 2;\n";
        assert!(codes(src).contains(&"L0301"));
        let ok = "constant A__COUNT_I := 1;\nconstant B__COUNT_I := 2;\nconstant C__COUNT_I := (A__COUNT_I * B__COUNT_I) / 2;\n";
        assert!(!codes(ok).contains(&"L0301"));
    }

    #[test]
    fn subtraction_cannot_chain() {
        assert!(codes("constant A__COUNT_I := 5 - 2 - 1;\n").contains(&"L0302"));
    }

    #[test]
    fn same_associative_operator_may_chain() {
        assert!(codes("constant A__COUNT_I := 1 + 2 + 3;\n").is_empty());
    }

    #[test]
    fn context_must_terminate() {
        let src = "procedure f(void) {\n    start context_a {\n        return;\n    } end context_a\n}\nprocedure g(void) {\n    variable x__count_i range ? := 0;\n    start context_b {\n        x__count_i := 1;\n    } end context_b\n    return;\n}\n";
        assert_eq!(codes(src), vec!["L0502"]);
    }

    #[test]
    fn context_prefix_rules() {
        let src = "procedure f(void) {\n    start scan {\n        leave scan;\n    } end scan\n    return;\n}\nvariable context_bad__count_i range -1_000_000_000 to 1_000_000_000 := 0;\n";
        let c = codes(src);
        assert!(c.contains(&"L0401"));
        assert!(c.contains(&"L0402"));
    }

    #[test]
    fn leave_must_name_enclosing_context() {
        let src = "procedure f(void) {\n    start context_a {\n        leave context_b;\n    } end context_a\n    return;\n}\n";
        assert!(codes(src).contains(&"L0501"));
    }

    #[test]
    fn array_rules() {
        let size =
            "variable a__count_i[3] range -1_000_000_000 to 1_000_000_000 := {\n    1,\n    2,\n};\n";
        assert!(codes(size).contains(&"L0601"));
        let comma =
            "variable a__count_i[2] range -1_000_000_000 to 1_000_000_000 := {\n    1,\n    2\n};\n";
        assert!(codes(comma).contains(&"L0602"));
        let layout =
            "variable a__count_i[2] range -1_000_000_000 to 1_000_000_000 := {\n    1, 2,\n};\n";
        assert!(codes(layout).contains(&"L0603"));
    }

    #[test]
    fn conditions_belong_to_contexts() {
        let src = "variable x__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nprocedure f(void) {\n    if x__count_i > 0 {\n        return;\n    }\n    return;\n}\n";
        assert!(codes(src).contains(&"L0209"));
    }

    #[test]
    fn unreachable_code_is_error() {
        let src =
            "variable x__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nprocedure f(void) {\n    return;\n    x__count_i := 1;\n}\n";
        assert!(codes(src).contains(&"L0508"));
    }

    #[test]
    fn valued_functions_are_pure() {
        let src = "variable g__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nfunction f__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    g__count_i := a__count_i;\n    return a__count_i;\n}\nfunction h__count_i(out b__count_i) range -1_000_000_000 to 1_000_000_000 {\n    return 1;\n}\n";
        let c = codes(src);
        assert!(c.contains(&"L0614"));
        assert!(c.contains(&"L0624"));
    }

    #[test]
    fn names_are_case_insensitive() {
        let src = "variable speed__knots_i range -1_000_000_000 to 1_000_000_000 := 0;\nvariable SPEED__KNOTS_I range -1_000_000_000 to 1_000_000_000 := 1;\n";
        assert!(codes(src).contains(&"L0604"));
    }

    #[test]
    fn one_statement_per_line() {
        let src = "variable a__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nprocedure f(void) {\n    a__count_i := 1; a__count_i := 2;\n    return;\n}\n";
        assert!(codes(src).contains(&"L0904"));
    }

    #[test]
    fn block_comments_rejected() {
        assert!(codes("/* nope */\n").contains(&"L0108"));
    }

    /// Run on both engines; they must agree exactly.
    fn run(src: &str) -> Result<String, Vec<&'static str>> {
        run_in(&[], src, "main", std::path::PathBuf::from("."))
    }

    /// Run with these recipes, entry point, and folder on both engines;
    /// they must agree exactly.
    pub(crate) fn run_in(
        recipes: &[super::Recipe],
        src: &str,
        entry: &str,
        dir: std::path::PathBuf,
    ) -> Result<String, Vec<&'static str>> {
        let go = |engine| {
            let mut out = Vec::new();
            let r = super::run_program(engine, src, recipes, entry, dir.clone(), &mut out);
            (
                String::from_utf8(out).unwrap(),
                r.map(|_| ())
                    .map_err(|d| d.iter().map(|d| d.code).collect::<Vec<_>>()),
            )
        };
        let vm = go(super::Engine::Vm);
        let tree = go(super::Engine::Tree);
        assert_eq!(vm, tree, "VM and tree-walker disagree");
        match vm.1 {
            Ok(()) => Ok(vm.0),
            Err(codes) => Err(codes),
        }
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
    fn arms_flags_and_contracts() {
        let src = ARMS_FLAGS_AND_CONTRACTS;
        let mut out = Vec::new();
        let result = super::run_source(src, "main", std::path::PathBuf::from("."), &mut out);
        assert_eq!(String::from_utf8(out).unwrap(), "-1\ntrue\n4\n");
        let codes: Vec<_> = result.unwrap_err().iter().map(|d| d.code).collect();
        assert_eq!(codes, vec!["L1013"]);
    }

    #[test]
    fn conditional_contexts_need_explained_else() {
        let single = "procedure f(void) {\n    start context_a if true {\n        return;\n    } end context_a\n    return;\n}\n";
        assert!(codes(single).is_empty());
        let no_else = "variable x__count_i range -1_000_000_000 to 1_000_000_000 := 0;\nprocedure f(void) {\n    start context_a if x__count_i > 1 {\n        return;\n    } else if x__count_i < 0 {\n        return;\n    } end context_a\n    return;\n}\n";
        assert!(codes(no_else).contains(&"L0211"));
        let silent = "procedure f(void) {\n    start context_a if true {\n        return;\n    } else {\n        leave context_a;\n    } end context_a\n    return;\n}\n";
        assert!(codes(silent).contains(&"L0210"));
        let explained = "procedure f(void) {\n    start context_a if true {\n        return;\n    } else {\n        // nothing to do\n        leave context_a;\n    } end context_a\n    return;\n}\n";
        assert!(codes(explained).is_empty());
    }

    #[test]
    fn increments_only_as_statements() {
        let ok = INCREMENTS;
        assert_eq!(run(ok).unwrap(), "2\n");
        let inside = "procedure main(void) {\n    variable n__count_i range ? := 1;\n    print(n__count_i++);\n    return;\n}\n";
        assert!(codes(inside).contains(&"L0111"));
        let prefix = "procedure main(void) {\n    variable n__count_i range ? := 1;\n    ++n__count_i;\n    return;\n}\n";
        assert!(codes(prefix).contains(&"L0111"));
        let compound = COMPOUND_ASSIGNMENT;
        assert_eq!(run(compound).unwrap(), "12\n");
        let unparenthesized = "procedure main(void) {\n    variable n__count_i range ? := 10;\n    n__count_i -= 2 + 1;\n    return;\n}\n";
        assert!(codes(unparenthesized).contains(&"L0114"));
        let times = "procedure main(void) {\n    variable n__count_i range ? := 10;\n    n__count_i *= 2;\n    return;\n}\n";
        assert!(codes(times).contains(&"L0110"));
    }

    #[test]
    fn newcomer_mistakes_get_targeted_errors_without_cascades() {
        let src = "procedure main(void) {\n    variable n__count_i range ? := 1;\n    while n__count_i < 3 {\n        n__count_i++;\n    }\n    return;\n}\n";
        assert_eq!(codes(src), vec!["L0212"]);
        let semi = "procedure main(void) {\n    variable n__count_i range ? := 1\n    print(n__count_i);\n    return;\n}\n";
        let d = check_source(semi);
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].code, d[0].span.line), ("L0213", 2));
    }

    #[test]
    fn length_is_capacity_size_is_used() {
        let src = LENGTH_AND_SIZE;
        assert_eq!(run(src).unwrap(), "8\n4\n3\n5\n");
        let mixed = "procedure main(void) {
    variable t__text[4] := \"ab\";
    print(t__text.length());
    return;
}
";
        assert!(codes(mixed).contains(&"L0215"));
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
        let percent = "procedure main(void) {\n    print(7 % 3);\n    return;\n}\n";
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
        let fine = "variable steps__count_i range -1_000_000_000 to 1_000_000_000 := 0;
variable ready__flag := true;
variable word__bits32 := 0x0;
variable letter__character := \"a\";
";
        assert!(codes(fine).is_empty());
        assert!(codes(
            "function half(a__count_i range -1_000_000_000 to 1_000_000_000) {
    return a__count_i;
}
"
        )
        .contains(&"L0405"));
        assert!(codes(
            "function half__count(a__count_i range -1_000_000_000 to 1_000_000_000) {
    return a__count_i;
}
"
        )
        .contains(&"L0409"));
    }

    #[test]
    fn values_cannot_share_a_function_name() {
        let src = "function step__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return a__count_i;
}
procedure main(void) {
    constant STEP__COUNT_I := step__count_i(1);
    print(STEP__COUNT_I);
    return;
}
";
        assert_eq!(codes(src), vec!["L0410"]);
        // The clash is the only error: uses of the value, which find the
        // function, are not reported again (no L0608, L0614).
        let uses = "function total__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return a__count_i + 1;
}
variable count__count_i range -1_000_000_000 to 1_000_000_000 := 0;
function sum__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable total__count_i range ? := 0;
    total__count_i += a__count_i;
    total__count_i := total__count_i + total__count_i(1);
    return total__count_i;
}
variable sum__count_i range -1_000_000_000 to 1_000_000_000 := 0;
procedure main(void) {
    sum__count_i := 1;
    print(sum__count_i + 1);
    count__count_i := sum__count_i(2);
    return;
}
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
    print(start__lights__flag);
    return;
}
function on__lights__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return a__count_i;
}
";
        assert_eq!(codes(src), vec!["L0403", "L0403"]);
    }

    /// Array sizes and constants made of constant arithmetic (L0615),
    /// folded when checking; both engines and native code agree.
    pub(crate) const CONSTANT_SIZES: &str = "constant CAPACITY__COUNT_I := 25;
constant SIZE__COUNT_I := CAPACITY__COUNT_I + 1;
constant MIXED__COUNT_I := ((SIZE__COUNT_I * 2) - (7 / 2).round_toward_zero()) + ((-7 rem 3) + (-7 mod 3));
variable table__count_i[SIZE__COUNT_I][CAPACITY__COUNT_I - 20] range -1_000_000_000 to 1_000_000_000 := { all 0 };
procedure main(void) {
    constant ROWS__COUNT_I := MIXED__COUNT_I / 10;
    variable ways__count_i[CAPACITY__COUNT_I + 1] range ? := { all 0 };
    variable grid__count_i[ROWS__COUNT_I][(ROWS__COUNT_I * 3) mod 4] range ? := { all 1 };
    print(ways__count_i.length);
    print(table__count_i.length);
    print(table__count_i[first].length);
    print(MIXED__COUNT_I);
    print(grid__count_i.length);
    print(grid__count_i[first].length);
    return;
}
";

    #[test]
    fn sizes_are_constant_arithmetic() {
        assert_eq!(run(CONSTANT_SIZES).unwrap(), "26\n26\n5\n50\n5\n3\n");
        let check = |decls: &str| codes(&format!("{decls}{}", main_with("    print(1);\n")));
        // Not constant: a variable, a call, `.length`.
        assert_eq!(
            check("variable n__count_i range -1_000_000_000 to 1_000_000_000 := 3;\nvariable a__count_i[n__count_i + 1] range -1_000_000_000 to 1_000_000_000 := { all 0 };\n"),
            vec!["L0615"]
        );
        assert_eq!(
            check("constant N__COUNT_I := 0;\nvariable a__count_i[N__COUNT_I * 5] range -1_000_000_000 to 1_000_000_000 := { all 0 };\n"),
            vec!["L0615"]
        );
        // Division by zero and leaving the 64-bit range fail when checking.
        assert_eq!(
            check("constant N__COUNT_I := 0;\nvariable a__count_i[4 / N__COUNT_I] range -1_000_000_000 to 1_000_000_000 := { all 0 };\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant N__COUNT_I := 5 mod (2 - 2);\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant BIG__COUNT_I := 9_223_372_036_854_775_807;\nconstant BIGGER__COUNT_I := BIG__COUNT_I + 1;\n"),
            vec!["L0625"]
        );
        assert_eq!(
            check("constant LOW__COUNT_I := -9_223_372_036_854_775_808;\nconstant LOWER__COUNT_I := LOW__COUNT_I / -1;\n"),
            vec!["L0625"]
        );
        assert!(check("constant LOW__COUNT_I := -9_223_372_036_854_775_808;\n").is_empty());
    }

    #[test]
    fn array_parameters_any_length_or_exact() {
        let src = ARRAY_PARAMETERS;
        // Any length works; a required size is a precondition.
        assert_eq!(run(src).unwrap_err(), vec!["L1013"]);
        let exact =
            "function f__count_i(values__count_i[3]) range -1_000_000_000 to 1_000_000_000 {
    return values__count_i[first];
}
";
        assert!(codes(exact).contains(&"L0413"));
        let scalar_to_array = "function f__count_i(values__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return values__count_i[first];\n}\nprocedure main(void) {\n    print(f__count_i(3));\n    return;\n}\n";
        assert!(codes(scalar_to_array).contains(&"L0411"));
        let array_to_scalar = "function f__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return value__count_i;\n}\nprocedure main(void) {\n    variable a__count_i[2] range ? := { all 0 };\n    print(f__count_i(a__count_i));\n    return;\n}\n";
        assert!(codes(array_to_scalar).contains(&"L0411"));
    }

    #[test]
    fn for_each_and_restarts() {
        let src = FOR_EACH_AND_RESTARTS;
        assert_eq!(
            run(src).unwrap(),
            "0\nl\n1\na\n2\nn\n3\ne\n0\n10\n20\n0\n1\n2\n10\n11\n12\n"
        );
        let stray = "procedure main(void) {\n    for x__count_i in y {\n    }\n    return;\n}\n";
        assert!(codes(stray).contains(&"L0212"));
    }

    #[test]
    fn restarts_le_warns() {
        let src = "procedure main(void) {
    start context_a if context_a.restarts() <= 3 {
        restart context_a;
    } end context_a
    return;
}
";
        assert_eq!(codes(src), vec!["L0905"]);
        let fine = "procedure main(void) {
    start context_a if context_a.restarts() < 3 {
        restart context_a;
    } end context_a
    return;
}
";
        assert!(codes(fine).is_empty());
    }

    #[test]
    fn parameters_are_read_only() {
        let src =
            "function f__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    a__count_i := 1;\n    return a__count_i;\n}\n";
        assert!(codes(src).contains(&"L0606"));
    }

    #[test]
    fn recursion_is_rejected() {
        let src = "function f__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return g__count_i(a__count_i);\n}\nfunction g__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return f__count_i(a__count_i);\n}\n";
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
        // Functions carry their result's unit; procedures carry none.
        assert!(codes(
            "function f(a__count_i range -1_000_000_000 to 1_000_000_000) {\n    return a__count_i;\n}\n"
        )
        .contains(&"L0405"));
        assert!(codes("procedure p__count_i(void) {\n    return;\n}\n").contains(&"L0405"));
    }

    #[test]
    fn functions_cannot_call_procedures() {
        let src = "procedure p(void) {\n    return;\n}\nfunction f__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    p();\n    return a__count_i;\n}\n";
        assert!(codes(src).contains(&"L0622"));
    }

    /// Every `"Lnnnn"` code written in the compiler's sources has a
    /// `lane explain` entry.
    #[test]
    fn every_code_used_has_an_explanation() {
        let sources = [
            include_str!("check.rs"),
            include_str!("parser.rs"),
            include_str!("lexer.rs"),
            include_str!("names.rs"),
            include_str!("units.rs"),
            include_str!("interp.rs"),
            include_str!("vm.rs"),
            include_str!("collections.rs"),
            include_str!("main.rs"),
            include_str!("native/codegen.rs"),
            include_str!("native/codegen/coll.rs"),
            include_str!("native/runtime.rs"),
        ];
        let mut missing = Vec::new();
        for text in sources {
            for (i, _) in text.match_indices("\"L") {
                let code = &text[i + 1..(i + 6).min(text.len())];
                let quoted = text[i + 6..].starts_with('"');
                if quoted && code[1..].bytes().all(|b| b.is_ascii_digit()) {
                    if crate::diag::explain(code).is_none() && !missing.contains(&code) {
                        missing.push(code);
                    }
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
record Wheel_State {
    speed__count_i range -1_000_000_000 to 1_000_000_000;
    slip__count_i range -1_000_000_000 to 1_000_000_000;
    brake__flag;
}

record Car {
    front__wheel_state;
    history__count_i[3] range -1_000_000_000 to 1_000_000_000;
    name__text[8];
    best__count_ni range -1_000_000_000 to 1_000_000_000;
}

choice Gate {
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
        format!("procedure main(void) {{\n{body}    return;\n}}\n")
    }

    /// What test programs print for a number that may be absent: the
    /// number, or the second argument when it is null.
    pub(crate) const SHOW_COUNT: &str = "procedure show_count(n__count_ni range -1_000_000_000 to 1_000_000_000, if_null__count_i range -1_000_000_000 to 1_000_000_000) {
    start context_show on n__count_ni {
        null {
            print(if_null__count_i);
            leave context_show;
        }
        not null {
            print(n__count_ni);
            leave context_show;
        }
    } end context_show
    return;
}
";

    /// `main_with`, followed by `show_count`.
    pub(crate) fn main_with_show(body: &str) -> String {
        format!("{}{SHOW_COUNT}", main_with(body))
    }

    const WHEEL: &str = "    variable Front__Wheel_State := Wheel_State {
        speed__count_i := 10,
        slip__count_i := 2,
        brake__flag := false,
    };
";

    /// Programs using records, with their output on both engines (and
    /// natively: `native/differential.rs` runs them too).
    pub(crate) fn record_programs() -> Vec<(String, &'static str)> {
        let fields = main_with(&format!(
            "{WHEEL}    print(Front__Wheel_State);
    Front__Wheel_State.speed__count_i++;
    Front__Wheel_State.slip__count_i += 3;
    print(Front__Wheel_State.speed__count_i);
    // Declarations come first (R97), so the copies of the changed
    // wheel are made in a nested context.
    start context_car {{
        variable my__car := Car {{
            front__wheel_state := Front__Wheel_State,
            history__count_i := {{ all 0 }},
            name__text := \"lane\",
            best__count_ni := null,
        }};
        variable wheels__wheel_state[2] := {{ all Front__Wheel_State }};
        my__car.history__count_i[first + 1] := 7;
        my__car.front__wheel_state.slip__count_i := 9;
        print(my__car.history__count_i);
        print(my__car.history__count_i.length);
        print(my__car.front__wheel_state.slip__count_i);
        print(my__car.name__text);
        wheels__wheel_state[first + 1].speed__count_i := 99;
        print(wheels__wheel_state[first + 1].speed__count_i);
        print(wheels__wheel_state[first] == wheels__wheel_state[first + 1]);
        print(wheels__wheel_state[first] == Front__Wheel_State);
        print(wheels__wheel_state[first] != Front__Wheel_State);
        leave context_car;
    }} end context_car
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
}}
{}",
            main_with(&format!(
                "{WHEEL}    print(stopped__wheel_state(Front__Wheel_State));
    print(stopped__wheel_state(Front__Wheel_State).brake__flag);
"
            ))
        );
        vec![
            (
                fields,
                "Wheel_State { speed__count_i := 10, slip__count_i := 2, brake__flag := false }\n\
                 11\n{0, 7, 0}\n3\n9\nlane\n99\nfalse\ntrue\nfalse\n",
            ),
            (
                results,
                "Wheel_State { speed__count_i := 0, slip__count_i := 2, brake__flag := true }\n\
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
            "    variable w__wheel_state := Wheel_State {
        speed__count_i := 1,
        speed__count_i := 2,
        flat__flag := true,
    };
",
        );
        let c = typed_codes(&missing);
        assert_eq!(c, vec!["L0806", "L0806", "L0806"], "{c:?}");
        let layout = main_with(
            "    variable w__wheel_state := Wheel_State { speed__count_i := 1,
        slip__count_i := 2,
        brake__flag := false };
",
        );
        assert!(typed_codes(&layout).contains(&"L0603"));
        let comma = main_with(
            "    variable w__wheel_state := Wheel_State {
        speed__count_i := 1,
        slip__count_i := 2,
        brake__flag := false
    };
",
        );
        assert_eq!(typed_codes(&comma), vec!["L0602"]);
        let unknown = main_with(
            "    variable w__wheel_state := Tyre {\n        speed__count_i := 1,\n    };\n",
        );
        assert!(typed_codes(&unknown).contains(&"L0805"));
        // Fields exist, belong to records, and arrays are indexed first.
        let field = main_with(&format!(
            "{WHEEL}    variable n__count_i range ? := 1;
    variable all__wheel_state[2] := {{ all Front__Wheel_State }};
    print(Front__Wheel_State.grip__count_i);
    print(n__count_i.speed__count_i);
    print(all__wheel_state.speed__count_i);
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
            "{WHEEL}    variable kind__gate := Front__Wheel_State;
    variable n__count_i range ? := Front__Wheel_State + 1;
    print(Front__Wheel_State < Front__Wheel_State);
"
        ));
        assert_eq!(typed_codes(&mismatch), vec!["L0818", "L0810", "L0810"]);
        // Fields of read-only values can't be assigned.
        let read_only =
            "function f__count_i(wheel__wheel_state) range -1_000_000_000 to 1_000_000_000 {
    wheel__wheel_state.speed__count_i := 0;
    return 1;
}
";
        assert_eq!(typed_codes(read_only), vec!["L0606"]);
    }

    #[test]
    fn methods_call_functions_on_their_first_parameter() {
        let (src, out) = methods_program();
        let wrong = src.replace(
            "    report(Front__Wheel_State);\n",
            "    Front__Wheel_State.report();\n",
        );
        let c = typed_codes(&wrong);
        assert_eq!(c, vec!["L0809"], "{c:?}");
        assert_eq!(typed(&src).unwrap(), out);
        // The first parameter must take the receiver, and there is no
        // statement form: a change is written `x := x.f(args);` (L0809).
        let wrong = format!(
            "function total__count_i(wheel__wheel_state) range -1_000_000_000 to 1_000_000_000 {{
    return wheel__wheel_state.speed__count_i;
}}
{}",
            main_with(&format!(
                "{WHEEL}    variable n__count_i range ? := 1;
    print(n__count_i.total__count_i());
    Front__Wheel_State.total__count_i();
    print(n__count_i.print());
"
            ))
        );
        assert_eq!(typed_codes(&wrong), vec!["L0808", "L0809", "L0808"]);
        // `.length`, `.size()` and `.restarts()` keep their meaning.
        assert_eq!(run(LENGTH_AND_SIZE).unwrap(), "8\n4\n3\n5\n");
    }

    /// Methods (R85), with the program's output.
    pub(crate) fn methods_program() -> (String, &'static str) {
        let src = format!(
            "function braked__wheel_state(wheel__wheel_state, amount__count_i range -1_000_000_000 to 1_000_000_000) {{
    variable result__wheel_state := wheel__wheel_state;
    result__wheel_state.speed__count_i -= amount__count_i;
    result__wheel_state.brake__flag := true;
    return result__wheel_state;
}}
function total__count_i(wheel__wheel_state) range -1_000_000_000 to 1_000_000_000 {{
    return wheel__wheel_state.speed__count_i + wheel__wheel_state.slip__count_i;
}}
function doubled__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {{
    return value__count_i * 2;
}}
procedure report(wheel__wheel_state) {{
    print(wheel__wheel_state.speed__count_i);
    return;
}}
{}",
            main_with(&format!(
                "{WHEEL}    variable n__count_i range ? := 5;
    variable wheels__wheel_state[2] := {{ all Front__Wheel_State }};
    print(Front__Wheel_State.total__count_i());
    Front__Wheel_State := Front__Wheel_State.braked__wheel_state(4);
    print(Front__Wheel_State.speed__count_i);
    print(Front__Wheel_State.braked__wheel_state(1).total__count_i());
    n__count_i := n__count_i.doubled__count_i();
    print(n__count_i.doubled__count_i());
    print(Front__Wheel_State.speed__count_i.doubled__count_i());
    wheels__wheel_state[first + 1] := wheels__wheel_state[first + 1].braked__wheel_state(10);
    print(wheels__wheel_state[first + 1].speed__count_i);
    report(Front__Wheel_State);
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
            "function apply__count_i(kind__gate, a__count_i range -1_000_000_000 to 1_000_000_000, b__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {{
    start context_apply on kind__gate {{
        AND__GATE {{
            return a__count_i * b__count_i;
        }}
        OR__GATE, NOT__GATE {{
            return a__count_i + b__count_i;
        }}
    }} end context_apply
}}
{}",
            main_with(
                "    variable kind__gate := OR__GATE;
    variable gates__gate[2] := { all NOT__GATE };
    print(kind__gate);
    print(apply__count_i(kind__gate, 3, 4));
    print(AND__GATE.apply__count_i(3, 4));
    print(kind__gate == AND__GATE);
    print(kind__gate != AND__GATE);
    print(gates__gate);
    start context_loop on kind__gate {
        AND__GATE {
            print(context_loop.restarts());
            leave context_loop;
        }
        OR__GATE {
            kind__gate := NOT__GATE;
            restart context_loop;
        }
        NOT__GATE {
            kind__gate := AND__GATE;
            restart context_loop;
        }
    } end context_loop
",
            )
        );
        (
            src,
            "OR__GATE\n7\n12\nfalse\ntrue\n{NOT__GATE, NOT__GATE}\n2\n",
        )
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
    } end context_a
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
    } end context_a
",
        );
        assert!(typed_codes(&with_else).contains(&"L0811"));
        // Branches end in leave, restart, or return.
        let open = main_with(
            "    variable kind__gate := AND__GATE;
    start context_a on kind__gate {
        AND__GATE, OR__GATE, NOT__GATE {
            print(1);
        }
    } end context_a
",
        );
        assert_eq!(typed_codes(&open), vec!["L0502"]);
        // `on` needs a choice or a nullable value.
        let plain = main_with(
            "    variable n__count_i range ? := 1;
    start context_a on n__count_i {
        null {
            leave context_a;
        }
    } end context_a
",
        );
        assert!(typed_codes(&plain).contains(&"L0812"));
        // No arithmetic and no ordering on choices.
        let arithmetic = main_with(
            "    variable kind__gate := AND__GATE;
    variable a__count_i[3] range ? := { all 0 };
    print(kind__gate + 1);
    print(kind__gate < OR__GATE);
    print(minimum(kind__gate, OR__GATE));
    print(a__count_i[kind__gate]);
    print(kind__gate == 1);
",
        );
        assert_eq!(
            typed_codes(&arithmetic),
            vec!["L0810", "L0810", "L0810", "L0810", "L0828", "L0810"]
        );
        // Choice values take no representation letter.
        assert!(typed_codes(
            "variable kind__gate_i range -1_000_000_000 to 1_000_000_000 := AND__GATE;\n"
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
            "function find__count_ni(values__count_i[] range -1_000_000_000 to 1_000_000_000, wanted__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {{
    start context_each for value__count_i in values__count_i {{
        start context_hit if value__count_i == wanted__count_i {{
            return context_each.restarts();
        }} end context_hit
        restart context_each;
    }} end context_each
    return null;
}}
function plus_one__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {{
    return value__count_i + 1;
}}
{}",
            main_with_show(
                "    variable values__count_i[4] range ? := {
        5,
        6,
        7,
        8,
    };
    variable where__count_ni range ? := find__count_ni(values__count_i, 7);
    variable seen__flag_n := null;
    variable nothing__count_ni[2] range ? := { all null };
    variable my__car := Car {
        front__wheel_state := Wheel_State {
            speed__count_i := 1,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := { all 0 },
        name__text := \"car\",
        best__count_ni := null,
    };
    variable other__car := my__car;
    start context_found on where__count_ni {
        null {
            print(0);
            leave context_found;
        }
        not null {
            print(where__count_ni + 100);
            leave context_found;
        }
    } end context_found
    where__count_ni := find__count_ni(values__count_i, 9);
    print(where__count_ni is null);
    print(where__count_ni is not null);
    show_count(where__count_ni, -1);
    start context_check if where__count_ni is not null {
        print(where__count_ni * 2);
        leave context_check;
    } else {
        // not found
        print(-2);
        leave context_check;
    } end context_check
    where__count_ni := 4;
    start context_first if where__count_ni is null {
        print(-3);
        leave context_first;
    } else if where__count_ni > 3 {
        print(where__count_ni.plus_one__count_i());
        leave context_first;
    } else {
        // small
        print(where__count_ni);
        leave context_first;
    } end context_first
    print((where__count_ni is not null) and (where__count_ni > 1));
    print((where__count_ni is null) or (where__count_ni > 10));
    null := find__count_ni(values__count_i, 5);
    seen__flag_n := true;
    start context_seen if seen__flag_n is not null {
        print(seen__flag_n);
        leave context_seen;
    } end context_seen
    show_count(nothing__count_ni[first], 7);
    my__car.best__count_ni := 3;
    start context_best if my__car.best__count_ni is not null {
        print(my__car.best__count_ni + 1);
        leave context_best;
    } end context_best
    other__car := my__car;
    other__car.best__count_ni := null;
    print(other__car == my__car);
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
        let header = "function find__count_ni(wanted__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return null;
}
function plus_one__count_i(value__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return value__count_i + 1;
}
";
        let check = |body: &str| typed_codes(&format!("{header}{}", main_with(body)));
        // `null` only goes in nullable names.
        assert_eq!(
            check("    variable n__count_i range ? := null;\n"),
            vec!["L0813"]
        );
        assert_eq!(check("    print(null + 1);\n"), vec!["L0813"]);
        // Tests are `is null` / `is not null`.
        assert_eq!(
            check("    variable n__count_ni range ? := null;\n    print(n__count_ni == null);\n    print(null != n__count_ni);\n"),
            vec!["L0814", "L0814"]
        );
        // Using a nullable value without a check: arithmetic, a parameter
        // that isn't nullable, an index, a condition, a plain variable.
        let unchecked = check(
            "    variable n__count_ni range ? := find__count_ni(1);
    variable flag__flag_n := null;
    variable m__count_i range ? := n__count_ni;
    variable a__count_i[3] range ? := { all 0 };
    print(n__count_ni + 1);
    print(plus_one__count_i(n__count_ni));
    print(a__count_i[first + n__count_ni]);
    start context_a if flag__flag_n {
        leave context_a;
    } end context_a
    print(n__count_ni.plus_one__count_i());
",
        );
        assert_eq!(unchecked, vec!["L0815"; 6], "{unchecked:?}");
        // A check doesn't hold where the variable is assigned, nor for
        // array elements, nor after a `leave ... if x is null;` once the
        // variable may be assigned again.
        let lost = check(
            "    variable n__count_ni range ? := find__count_ni(1);
    variable a__count_ni[2] range ? := { all null };
    start context_a if n__count_ni is not null {
        n__count_ni := null;
        print(n__count_ni + 1);
        leave context_a;
    } end context_a
    start context_b if a__count_ni[first] is not null {
        print(a__count_ni[first] + 1);
        leave context_b;
    } end context_b
    start context_c {
        leave context_c if n__count_ni is null;
        n__count_ni := find__count_ni(2);
        print(n__count_ni + 1);
        leave context_c;
    } end context_c
",
        );
        assert_eq!(lost, vec!["L0815"; 3], "{lost:?}");
        let d = super::front_end_with(
            &format!(
                "{header}{}",
                main_with(
                    "    variable n__count_ni range ? := find__count_ni(1);
    start context_a if n__count_ni is not null {
        n__count_ni := null;
        print(n__count_ni + 1);
        leave context_a;
    } end context_a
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
            check("    variable n__count_i range ? := 1;\n    print(n__count_i is null);\n"),
            vec!["L0816"]
        );
        // `on` a nullable needs both cases, once each, and a name.
        let on = check(
            "    variable n__count_ni range ? := null;
    start context_a on n__count_ni {
        null {
            leave context_a;
        }
    } end context_a
    start context_b on find__count_ni(2) {
        null {
            leave context_b;
        }
        not null {
            leave context_b;
        }
    } end context_b
",
        );
        assert_eq!(on, vec!["L0811", "L0812"], "{on:?}");
        // `null :=` discards a function's result, and only that.
        assert_eq!(check("    find__count_ni(1);\n"), vec!["L0612"]);
        assert!(check("    null := find__count_ni(1);\n").is_empty());
        assert_eq!(
            check("    null := 3;\n    null := print(1);\n"),
            vec!["L0817", "L0817"]
        );
        // A nullable result needs a nullable name.
        assert_eq!(
            check("    variable n__count_i range ? := find__count_ni(1);\n"),
            vec!["L0815"]
        );
        // Names: `n` goes before a number's letter; `_n` on others.
        assert_eq!(
            check("    variable a__count_n := null;\n    variable b__flag_ni := null;\n"),
            vec!["L0409", "L0409"]
        );
    }

    /// A walk over nullable values (R82, L0815): the proof from the
    /// context's condition covers the reads before the assignment, and the
    /// right side of the assignment itself.
    const NULL_WALK: &str = "function next__count_ni(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    start context_end if x__count_i >= 5 {
        return null;
    } end context_end
    return x__count_i + 1;
}
procedure main(void) {
    variable x__count_ni range ? := 1;
    variable total__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_walk if x__count_ni is not null {
        total__count_i += x__count_ni;
        x__count_ni := next__count_ni(x__count_ni);
        restart context_walk;
    } end context_walk
    print(total__count_i);
    x__count_ni := 2;
    start context_on on x__count_ni {
        null {
            leave context_on;
        }
        not null {
            print(x__count_ni * 10);
            x__count_ni := x__count_ni + 1;
            show_count(x__count_ni, 0);
            leave context_on;
        }
    } end context_on
    return;
}
procedure show_count(n__count_ni range -1_000_000_000 to 1_000_000_000, if_null__count_i range -1_000_000_000 to 1_000_000_000) {
    start context_show on n__count_ni {
        null {
            print(if_null__count_i);
            leave context_show;
        }
        not null {
            print(n__count_ni);
            leave context_show;
        }
    } end context_show
    return;
}
";

    #[test]
    fn null_proofs_last_until_the_first_assignment() {
        assert_eq!(run(NULL_WALK).unwrap(), "15\n20\n3\n");
        let header = "function next__count_ni(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return null;
}
variable shared__count_ni range -1_000_000_000 to 1_000_000_000 := 1;
procedure touch(void) {
    shared__count_ni := null;
    return;
}
";
        let check = |body: &str| codes(&format!("{header}{}", main_with(body)));
        // Reads after the assignment are not covered, to the end of the
        // branch, even inside a later context.
        let after = check(
            "    variable x__count_ni range ? := 1;
    start context_a if x__count_ni is not null {
        print(x__count_ni + 1);
        x__count_ni := next__count_ni(x__count_ni);
        print(x__count_ni + 1);
        start context_b if true {
            print(x__count_ni + 1);
            leave context_b;
        } end context_b
        leave context_a;
    } end context_a
",
        );
        assert_eq!(after, vec!["L0815", "L0815"], "{after:?}");
        // A nested context that assigns anywhere inside it ends the proof
        // before it: its reads come before the assignment only on the
        // first run.
        let nested = check(
            "    variable x__count_ni range ? := 1;
    start context_a if x__count_ni is not null {
        start context_loop if context_loop.restarts() < 3 {
            print(x__count_ni + 1);
            x__count_ni := null;
            restart context_loop;
        } end context_loop
        leave context_a;
    } end context_a
",
        );
        assert_eq!(nested, vec!["L0815"], "{nested:?}");
        // `x := x.f();` stores to `x`: its receiver is still
        // covered, the reads after it are not.
        let method = check(
            "    variable x__count_ni range ? := 1;
    start context_a if x__count_ni is not null {
        x__count_ni := x__count_ni.next__count_ni();
        print(x__count_ni + 1);
        leave context_a;
    } end context_a
",
        );
        assert_eq!(method, vec!["L0815"], "{method:?}");
        // Reads in a statement that assigns, other than the right side of
        // the assignment itself, are not covered: here a condition.
        let condition = check(
            "    variable x__count_ni range ? := 1;
    variable a__count_ni[3] range ? := { all null };
    start context_a if x__count_ni is not null {
        a__count_ni[first + x__count_ni] := x__count_ni;
        start context_b if x__count_ni > 0 {
            x__count_ni := null;
            leave context_b;
        } end context_b
        leave context_a;
    } end context_a
",
        );
        assert_eq!(condition, vec!["L0815"], "{condition:?}");
        // A module-level variable's proof ends at a procedure call.
        let global = check(
            "    start context_a if shared__count_ni is not null {
        print(shared__count_ni + 1);
        touch();
        print(shared__count_ni + 1);
        leave context_a;
    } end context_a
",
        );
        assert_eq!(global, vec!["L0815"], "{global:?}");
        // A new check after the assignment proves it again.
        let again = check(
            "    variable x__count_ni range ? := 1;
    start context_a if x__count_ni is not null {
        x__count_ni := next__count_ni(x__count_ni);
        start context_b if x__count_ni is not null {
            print(x__count_ni + 1);
            leave context_b;
        } end context_b
        leave context_a;
    } end context_a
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
        assert_eq!(codes_for("constant A__COUNT_I := 1;\n", ""), vec!["L0801"]);
        assert_eq!(
            codes_for(
                "",
                "record Pair {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n}\n"
            ),
            vec!["L0802"]
        );
        // Type names, members, emptiness, and containment.
        assert_eq!(
            codes_for(
                "record Pair__Thing {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n}\nchoice Empty {\n}\n",
                ""
            ),
            vec!["L0803", "L0803"]
        );
        assert_eq!(
            codes_for("record Node {\n    next__node;\n}\n", ""),
            vec!["L0803"]
        );
        assert_eq!(
            codes_for("choice Gate {\n    AND__GATE,\n    OR__DOOR,\n}\n", ""),
            vec!["L0804"]
        );
        assert_eq!(
            codes_for("choice Gate {\n    AND__GATE,\n    and__gate,\n}\n", ""),
            vec!["L0901", "L0604"]
        );
        assert_eq!(
            codes_for(
                "record wheel_state {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n}\n",
                ""
            ),
            vec!["L0906"]
        );
        assert_eq!(
            codes_for(
                "record Pair {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n    A__COUNT_I range -1_000_000_000 to 1_000_000_000;\n    b__count;\n}\n",
                ""
            ),
            vec!["L0902", "L0604", "L0409"]
        );
        // Recipe problems name the recipe file.
        let r = vec![super::Recipe {
            file: "bad.recipe".into(),
            source: "record Pair {\n    a__count;\n}\n".into(),
        }];
        let d = super::front_end_with("", &r).1;
        assert_eq!(d[0].file.as_deref(), Some("bad.recipe"));
        assert_eq!(d[0].span.line, 2);
        let shown = super::render(&d[0], "main.lane", "", &r);
        assert!(shown.contains("--> bad.recipe:2:5"), "{shown}");
        assert!(shown.contains("a__count;"), "{shown}");
        // Record values may be written in capitalized words (R79); other
        // values may not.
        let names = "variable Front__Wheel_State := Wheel_State {
    speed__count_i := 0,
    slip__count_i := 0,
    brake__flag := false,
};
variable Count__Count_I range -1_000_000_000 to 1_000_000_000 := 0;
";
        assert_eq!(typed_codes(names), vec!["L0902"]);
        // A record unit takes no representation letter.
        assert_eq!(
            typed_codes(
                "procedure f(void) {\n    variable w__wheel_state_i range ? := 0;\n    return;\n}\n"
            ),
            vec!["L0409"]
        );
    }

    #[test]
    fn recipes_are_loaded_from_the_program_folder() {
        let dir = std::env::temp_dir().join(format!("lane-recipes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("b.recipe"), "choice Gate {\n    AND__GATE,\n}\n").unwrap();
        std::fs::write(
            dir.join("a.recipe"),
            "record Pair {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n}\n",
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
        let dir = std::env::temp_dir().join(format!("lane-aoc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("input_day06.txt"),
            "[AoC example removed]\n[AoC example removed]\n\
             [AoC example removed]\n",
        )
        .unwrap();
        // Day 6 runs on the VM only: a million-cell grid takes the
        // tree-walker half a minute in a debug build. The constructs it uses
        // (views, `starts_with`, `find`, `parse_integer`, `on` over a
        // choice) are run on both engines by the tests above.
        assert_eq!(
            run_day("06", "solve", dir.clone(), &[super::Engine::Vm]).unwrap(),
            "[AoC example removed]\n[AoC example removed]\n"
        );
        std::fs::write(
            dir.join("input_day07.txt"),
            "[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n\
             [AoC example removed]\n[AoC example removed]\n[AoC example removed]\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("input_day09.txt"),
            "[AoC example removed]\n[AoC example removed]\n[AoC example removed]\n",
        )
        .unwrap();
        let both = [super::Engine::Vm, super::Engine::Tree];
        let results = (
            run_day("07", "example", dir.clone(), &both),
            run_day("07", "solve", dir.clone(), &both),
            run_day("09", "solve", dir.clone(), &both),
        );
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(
            results.0.unwrap(),
            "[AoC example removed]\n"
        );
        // The example has no wire a, so there is no answer (R91: no
        // default).
        assert_eq!(results.1.unwrap(), "");
        assert_eq!(results.2.unwrap(), "[AoC example removed]\n");
    }

    /// Run day `day` of AoC 2015 as it is on disk, with its project (its
    /// recipes and the shared `common.parsing` module), reading its input
    /// from `dir`, on each of `engines`; they must agree exactly.
    fn run_day(
        day: &str,
        entry: &str,
        dir: std::path::PathBuf,
        engines: &[super::Engine],
    ) -> Result<String, Vec<&'static str>> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../projects/advent-of-code/2015")
            .join(format!("day{day}.lane"));
        let source = std::fs::read_to_string(&path).unwrap();
        let loaded = super::project::load(&path, &source).unwrap();
        let mut results = Vec::new();
        for &engine in engines {
            let mut out = Vec::new();
            let r = super::run_checked(
                engine,
                loaded.program.clone(),
                loaded.diags.clone(),
                entry,
                dir.clone(),
                &mut out,
            );
            results.push((
                String::from_utf8(out).unwrap(),
                r.map(|_| ())
                    .map_err(|d| d.iter().map(|d| d.code).collect::<Vec<_>>()),
            ));
        }
        assert!(
            results.windows(2).all(|w| w[0] == w[1]),
            "the engines disagree: {results:?}"
        );
        let (out, r) = results.swap_remove(0);
        r.map(|()| out)
    }

    #[test]
    fn text_rows_in_a_list_are_padded_on_both_engines() {
        let out = run("procedure main(void) {
    variable r__text[2][4] := {
        \"ab\",
        \"c\",
    };
    print(r__text[first + 1].length);
    print(r__text[first + 1][first + 3] == \" \");
    return;
}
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

    const MORE_TYPES: &str = "type wire_name is text[2];
unit volts;

record Point {
    x__count_i range -1_000_000_000 to 1_000_000_000;
    y__count_i range -1_000_000_000 to 1_000_000_000;
}

record Link {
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
    variable names__wire_name[2] := { all \"b\" };
    variable link__link := Link {
        from__wire_name := \"e\",
        to__wire_name_n := null,
    };
    variable maybe__wire_name_n := null;
    print(name__wire_name.length);
    print(name__wire_name.size());
    print(name__wire_name == \"a \");
    name__wire_name := \"xy\";
    print(name__wire_name);
    name__wire_name := \"q\";
    print(name__wire_name == \"q \");
    names__wire_name[first + 1] := \"cd\";
    print(names__wire_name[first] == \"b \");
    print(names__wire_name[first + 1]);
    link__link.to__wire_name_n := \"fg\";
    print(link__link);
    start context_to on link__link.to__wire_name_n {
        null {
            leave context_to;
        }
        not null {
            print(link__link.to__wire_name_n == \"fg\");
            leave context_to;
        }
    } end context_to
    print(maybe__wire_name_n is null);
",
        );
        (
            src,
            "2\n1\ntrue\nxy\ntrue\ntrue\ncd\n\
             Link { from__wire_name := e, to__wire_name_n := fg }\ntrue\ntrue\n",
        )
    }

    /// A function whose parameter is a named text type.
    pub(crate) const SECOND_CHARACTER: &str = "function second__character(name__wire_name) {
    return name__wire_name[first + 1];
}
";

    /// A parameter of a named text type is padded on the way in.
    pub(crate) fn named_text_parameter_program() -> String {
        format!(
            "{SECOND_CHARACTER}{}",
            main_with(
                "    print(second__character(\"q\") == \" \");\n    print(second__character(\"qr\"));\n"
            )
        )
    }

    /// Text that doesn't fit a named text type: a parameter, then an
    /// assignment (L1011 for both).
    pub(crate) fn named_text_too_long() -> [String; 2] {
        [
            format!(
                "{SECOND_CHARACTER}{}",
                main_with("    print(second__character(\"qrs\"));\n")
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
        // The declaration: lower case, from `text`, a positive size, a name
        // that can't be mistaken for a unit, and only in a recipe.
        for bad in [
            "type Wire_Name is text[2];\n",
            "type count_i is text[2];\n",
            "type flag is text[2];\n",
            "type point_set is text[2];\n",
            "type tag is count[2];\n",
            "type tag is text[0];\n",
        ] {
            assert_eq!(recipe_codes(bad), vec!["L0819"], "{bad}");
        }
        assert_eq!(
            recipe_codes("type tag is text[2];\nrecord Tag {\n    a__count_i range -1_000_000_000 to 1_000_000_000;\n}\n"),
            vec!["L0604"]
        );
        assert!(codes("type tag is text[2];\n").contains(&"L0802"));
    }

    /// Queues, sets, and maps (R92), with their output (natively too).
    pub(crate) fn collections_program() -> (String, &'static str) {
        let src = format!(
            "function with_origin__point_set(points__point_set) {{
    variable result__point_set[4] := points__point_set;
    result__point_set := result__point_set.add(Point {{
        x__count_i := 0,
        y__count_i := 0,
    }});
    return result__point_set;
}}
function total__count_i(numbers__count_i_queue range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {{
    variable sum__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_each for n__count_i in numbers__count_i_queue {{
        sum__count_i += n__count_i;
        restart context_each;
    }} end context_each
    return sum__count_i;
}}
{}",
            main_with_show(
                "    variable todo__count_i_queue[3] range ? := {
        5,
        6,
    };
    variable empty__count_i_queue[2] range ? := {};
    variable seen__count_i_set[8] range ? := {
        30,
        -4,
        12,
    };
    variable names__wire_name_set[4] := {
        \"b\",
        \"ab\",
        \"B\",
    };
    variable points__point_set[4] := {
        Point {
            x__count_i := 2,
            y__count_i := 1,
        },
        Point {
            x__count_i := 1,
            y__count_i := 5,
        },
        Point {
            x__count_i := 1,
            y__count_i := 2,
        },
    };
    variable gates__gate_set[3] := {
        NOT__GATE,
        AND__GATE,
    };
    variable signals__wire_name_to_count_i_map[3] range ? := {};
    todo__count_i_queue := todo__count_i_queue.add(7);
    print(todo__count_i_queue);
    print(todo__count_i_queue.size());
    print(todo__count_i_queue.length);
    show_count(todo__count_i_queue.first(), 0);
    todo__count_i_queue := todo__count_i_queue.without_first();
    todo__count_i_queue := todo__count_i_queue.add(8);
    show_count(todo__count_i_queue.first(), 0);
    show_count(todo__count_i_queue.last(), 0);
    todo__count_i_queue := todo__count_i_queue.without_last();
    print(todo__count_i_queue);
    print(total__count_i(todo__count_i_queue));
    empty__count_i_queue := empty__count_i_queue.without_last();
    print(empty__count_i_queue.last() is null);
    seen__count_i_set := seen__count_i_set.add(12);
    seen__count_i_set := seen__count_i_set.add(0);
    print(seen__count_i_set);
    show_count(seen__count_i_set.index_of(12), -1);
    print(seen__count_i_set.index_of(5) is null);
    show_count(seen__count_i_set.first(), 0);
    print(names__wire_name_set);
    points__point_set := points__point_set.with_origin__point_set();
    start context_points for p__point in points__point_set {
        print((p__point.x__count_i * 10) + p__point.y__count_i);
        restart context_points;
    } end context_points
    print(gates__gate_set);
    signals__wire_name_to_count_i_map[\"x\"] := 1;
    signals__wire_name_to_count_i_map[\"ab\"] := 2;
    signals__wire_name_to_count_i_map[\"x\"] := 3;
    print(signals__wire_name_to_count_i_map);
    show_count(signals__wire_name_to_count_i_map[\"x\"], 0);
    print(signals__wire_name_to_count_i_map[\"zz\"] is null);
    print(signals__wire_name_to_count_i_map.size());
    start context_keys for key__wire_name in signals__wire_name_to_count_i_map {
        print(key__wire_name);
        restart context_keys;
    } end context_keys
    show_count(signals__wire_name_to_count_i_map.last(), 0);
    signals__wire_name_to_count_i_map := signals__wire_name_to_count_i_map.without_last();
    print(signals__wire_name_to_count_i_map);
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
            check("    variable q__count_i_queue[2][3] range ? := {};\n"),
            vec!["L0820"]
        );
        assert_eq!(
            check("    variable m__wire_name_to_count_i_map[2] range ? := {\n        \"a\",\n    };\n"),
            vec!["L0820"]
        );
        assert_eq!(
            check(
                "    variable q__count_i_queue[1] range ? := {\n        1,\n        2,\n    };\n"
            ),
            vec!["L0820"]
        );
        assert_eq!(
            check("    variable q__count_i_queue[2] range ? := { all 0 };\n"),
            vec!["L0820"]
        );
        assert_eq!(
            more_codes("function f__count_i(q__count_i_queue[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return 1;\n}\n"),
            vec!["L0820"]
        );
        assert_eq!(
            recipe_codes(
                "record Bag {\n    items__count_i_queue[4] range -1_000_000_000 to 1_000_000_000;\n}\n"
            ),
            vec!["L0820"]
        );
        // What a collection holds: exact keys, no nullable items, no
        // collections, sized text, and a representation letter.
        for bad in [
            "s__count_q_set",
            "m__count_i_map",
            "m__count_r_to_count_i_map",
            "q__text_queue",
            "q__count_ni_queue",
            "q__count_i_set_queue",
            "q__count_queue",
        ] {
            assert_eq!(
                check(&format!("    variable {bad}[2] := {{}};\n")),
                vec!["L0821"],
                "{bad}"
            );
        }
        // Values may carry error; only keys must be exact.
        assert!(check("    variable m__wire_name_to_volts_q_map[2] := {};\n").is_empty());
        let header = "    variable q__count_i_queue[2] range ? := {};
    variable m__wire_name_to_point_map[2] := {};
    variable n__count_i range ? := 1;
";
        let with = |body: &str| check(&format!("{header}{body}"));
        assert!(with("").is_empty());
        // Methods belong to the right kinds. They change nothing, so a
        // change is an assignment, and the old takes and peeks name their
        // replacements.
        assert_eq!(
            with("    m__wire_name_to_point_map := m__wire_name_to_point_map.add(1);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    print(q__count_i_queue.index_of(1) is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    print(q__count_i_queue.take_first() is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(
            with("    null := q__count_i_queue.add(1);\n"),
            vec!["L0817"]
        );
        assert_eq!(
            with("    null := q__count_i_queue.first();\n"),
            vec!["L0817"]
        );
        assert_eq!(
            with("    n__count_i := n__count_i.add(1);\n"),
            vec!["L0822"]
        );
        assert_eq!(with("    print(q__count_i_queue[0]);\n"), vec!["L0822"]);
        assert_eq!(
            with("    m__wire_name_to_point_map[\"a\"].x__count_i := 1;\n"),
            vec!["L0822"]
        );
        assert_eq!(with("    q__count_i_queue.take_first();\n"), vec!["L0822"]);
        assert_eq!(
            with("    print(q__count_i_queue.peek_last() is null);\n"),
            vec!["L0822"]
        );
        assert_eq!(with("    q__count_i_queue.first();\n"), vec!["L0612"]);
        assert_eq!(with("    q__count_i_queue.add(1);\n"), vec!["L0809"]);
        assert_eq!(
            with("    q__count_i_queue := q__count_i_queue.add();\n"),
            vec!["L0618"]
        );
        assert_eq!(
            with("    q__count_i_queue := q__count_i_queue.add(Point {\n        x__count_i := 1,\n        y__count_i := 2,\n    });\n"),
            vec!["L0818"]
        );
        assert_eq!(
            with("    print(q__count_i_queue == q__count_i_queue);\n"),
            vec!["L0810"]
        );
        // A map's value may be missing.
        assert_eq!(
            with("    print(m__wire_name_to_point_map[\"a\"].x__count_i);\n"),
            vec!["L0815"]
        );
        // Method names are reserved.
        assert_eq!(
            more_codes("procedure add(void) {\n    return;\n}\n"),
            vec!["L0604"]
        );
        // Parameters are read-only, and functions don't change globals.
        assert_eq!(
            more_codes(
                "function second__count_ni(q__count_i_queue range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    q__count_i_queue := q__count_i_queue.without_first();
    return q__count_i_queue.first();
}
"
            ),
            vec!["L0606"]
        );
        assert_eq!(
            more_codes(
                "variable g__count_i_queue[2] range -1_000_000_000 to 1_000_000_000 := {};
function f__count_i(a__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    g__count_i_queue := g__count_i_queue.add(a__count_i);
    return 1;
}
"
            ),
            vec!["L0614"]
        );
    }

    /// Programs that fill a collection (L1018), with the line that stops.
    pub(crate) fn full_collections() -> Vec<(String, u32)> {
        [
            ("    variable q__count_i_queue[1] range ? := {};\n    q__count_i_queue := q__count_i_queue.add(1);\n    q__count_i_queue := q__count_i_queue.add(2);\n", 4),
            ("    variable s__count_i_set[1] range ? := {};\n    s__count_i_set := s__count_i_set.add(1);\n    s__count_i_set := s__count_i_set.add(1);\n    s__count_i_set := s__count_i_set.add(2);\n", 5),
            ("    variable m__count_i_to_count_i_map[1] range ? := {};\n    m__count_i_to_count_i_map[1] := 1;\n    m__count_i_to_count_i_map[1] := 2;\n    m__count_i_to_count_i_map[2] := 3;\n", 5),
            ("    variable big__count_i_queue[3] range ? := {\n        1,\n        2,\n        3,\n    };\n    variable small__count_i_queue[2] range ? := big__count_i_queue;\n", 7),
        ]
        .into_iter()
        .map(|(body, line)| (main_with(&format!("{body}    print(0);\n")), line))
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
            "function count_spaces__count_i(text__text[]) range -1_000_000_000 to 1_000_000_000 {{
    variable n__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_each for c__character in text__text {{
        start context_space if c__character == \" \" {{
            n__count_i++;
            leave context_space;
        }} end context_space
        restart context_each;
    }} end context_each
    return n__count_i;
}}
{}",
            main_with(
                "    variable line__text[16] := \"turn on 0,0\";
    variable word__text[6] := line__text[first + 5 for 2];
    variable grid__count_i[2][4] range ? := { all 1 };
    print(line__text[first + 5 for 2]);
    print(line__text[first + 5 for 2] == \"on\");
    print(line__text[first for 4] != \"togg\");
    print(count_spaces__count_i(line__text[first for 8]));
    print(count_spaces__count_i(line__text[first + 8 for all]));
    print(word__text);
    print(word__text.size());
    word__text := line__text[first for 4];
    print(word__text);
    print(line__text[first + 8 for all].length);
    start context_letters for letter__character in line__text[first for 4] {
        print(letter__character);
        restart context_letters;
    } end context_letters
    grid__count_i[first + 1][first + 2] := 9;
    print(grid__count_i[first + 1][first + 1 for 3]);
    print(line__text[first + 16 for 0].length);
",
            )
        );
        (
            src,
            "on\ntrue\ntrue\n2\n5\non\n2\nturn\n8\nt\nu\nr\nn\n{1, 9, 1}\n0\n",
        )
    }

    /// Views outside their array (L1001 on line 3).
    pub(crate) fn views_out_of_bounds() -> Vec<String> {
        [
            "[first + 10 for 7]",
            "[first + 17 for all]",
            "[first - 1 for 2]",
            "[first + 2 for -1]",
        ]
        .iter()
        .map(|view| {
            main_with(&format!(
                "    variable line__text[16] := \"turn on\";\n    print(line__text{view});\n"
            ))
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
        // assigned to, or made from a single value.
        let check = |body: &str| {
            more_codes(&main_with(&format!(
                "    variable line__text[16] := \"turn on\";\n{body}"
            )))
        };
        assert_eq!(
            check("    line__text[first for 2] := \"ab\";\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check("    variable c__character := line__text[first for 1];\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check(
                "    variable c__character := \"a\";\n    c__character := line__text[first for 1];\n"
            ),
            vec!["L0823"]
        );
        assert_eq!(
            check("    variable n__count_i range ? := 5;\n    print(n__count_i[first for 1]);\n"),
            vec!["L0823"]
        );
        assert_eq!(
            check("    print(character_code(line__text[first for 1]) + 1);\n"),
            Vec::<&str>::new()
        );
        assert_eq!(
            more_codes("function f__text(t__text[]) {\n    return t__text[first for 2];\n}\n"),
            vec!["L0823"]
        );
    }

    /// Run on both engines and return the errors with their messages and
    /// places, which must match too.
    fn run_errors(recipes: &[super::Recipe], src: &str) -> Vec<(&'static str, String, u32, u32)> {
        let go = |engine| {
            let mut out = Vec::new();
            let r = super::run_program(engine, src, recipes, "main", ".".into(), &mut out);
            let errors = r.err().unwrap_or_default();
            errors
                .iter()
                .map(|d| (d.code, d.message.clone(), d.span.line, d.span.col))
                .collect::<Vec<_>>()
        };
        let vm = go(super::Engine::Vm);
        assert_eq!(vm, go(super::Engine::Tree), "VM and tree-walker disagree");
        vm
    }

    #[test]
    fn row_and_field_views_are_read_in_place() {
        // A view of a row, of a row of a row, and of an array field reads
        // the array in place (R84, 10.4): only the window is copied.
        let src = main_with(
            "    variable grid__count_i[3][5] range ? := { all 0 };
    variable cube__count_i[2][2][3] range ? := { all 4 };
    variable my__car := Car {
        front__wheel_state := Wheel_State {
            speed__count_i := 1,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := {
            3,
            6,
            9,
        },
        name__text := \"lane car\",
        best__count_ni := null,
    };
    grid__count_i[first + 1][first + 2] := 7;
    grid__count_i[first + 1][first + 3] := 8;
    print(grid__count_i[first + 1][first + 2 for 2]);
    print(grid__count_i[first + 1][first + 3 for all]);
    print(grid__count_i[first + 2][first for 0].length);
    cube__count_i[first + 1][first][first + 2] := 5;
    print(cube__count_i[first + 1][first][first + 1 for 2]);
    print(my__car.history__count_i[first + 1 for 2]);
    print(my__car.name__text[first + 5 for 3] == \"car\");
    start context_each for item__count_i in grid__count_i[first + 1][first + 1 for 3] {
        print(item__count_i);
        restart context_each;
    } end context_each
",
        );
        assert_eq!(
            typed(&src).unwrap(),
            "{7, 8}\n{8, 0}\n0\n{4, 5}\n{6, 9}\ntrue\n0\n7\n8\n"
        );
        // A row index out of range is reported at the row, the window at
        // the view, identically on both engines.
        for (view, message) in [
            ("[first + 3][first for 2]", "index 3 is outside 0..2"),
            (
                "[first + 1][first + 4 for 2]",
                "the view [4 for 2] goes past the end of an array of 5",
            ),
        ] {
            let src = main_with(&format!(
                "    variable grid__count_i[3][5] range ? := {{ all 0 }};\n    print(grid__count_i{view});\n"
            ));
            let errors = run_errors(&types(), &src);
            assert_eq!(
                errors,
                vec![("L1001", message.to_string(), 3, 11)],
                "{view}"
            );
        }
    }

    /// The text helpers and `character_from_code` (10.6), with their
    /// output (natively too).
    pub(crate) fn text_helpers_program() -> (String, &'static str) {
        let src = main_with_show(
            "    variable line__text[24] := \"turn on 12,-34 through\";
    variable pattern__text[8] := \"on\";
    variable name__wire_name := \"ab\";
    print(line__text.starts_with(\"turn on\"));
    print(line__text.starts_with(\"turn off\"));
    show_count(line__text.find(\",\"), -1);
    print(line__text.find(\"x\") is null);
    show_count(line__text.find(\" \"), -1);
    print(line__text[first + 18 for all].find(\" \") is null);
    show_count(line__text.find(pattern__text), -1);
    show_count(line__text[first + 8 for all].parse_integer(), 0);
    show_count(line__text[first + 11 for all].parse_integer(), 0);
    print(line__text.parse_integer() is null);
    print(line__text[first + 18 for all].starts_with(\"ou\"));
    print(name__wire_name.starts_with(\"a\"));
    print(character_from_code(character_code(\"a\") + 1));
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
        let wrong = main_with("    print(character_from_code(200));\n");
        assert_eq!(more_run(&wrong).unwrap_err(), vec!["L1019"]);
        let check = |body: &str| {
            more_codes(&main_with(&format!(
                "    variable line__text[16] := \"turn on\";\n    variable n__count_i range ? := 5;\n{body}"
            )))
        };
        assert_eq!(
            check("    print(n__count_i.find(\"a\") is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    print(line__text.find(3) is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    print(line__text.find(n__count_i) is null);\n"),
            vec!["L0824"]
        );
        assert_eq!(
            check("    print(line__text.find() is null);\n"),
            vec!["L0618"]
        );
        assert_eq!(check("    line__text.find(\"a\");\n"), vec!["L0612"]);
        assert_eq!(
            check("    print(line__text.take_first() is null);\n"),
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
        let sizeless = "constant ABC__TEXT := \"abc\";\nprocedure main(void) {\n    print(ABC__TEXT[first + 1]);\n    return;\n}\n";
        assert!(help(sizeless, "L0609").contains("ABC__TEXT[N]"));
        let case = "constant RACE__SECONDS_I := 5;\nfunction f__seconds_i(race__seconds_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return race__seconds_i;\n}\n";
        assert!(help(case, "L0607").contains("ignore case"));
        let unit = "function digit_value(c__character) {\n    return 1;\n}\n";
        assert!(help(unit, "L0405").contains("digit_value__count_i"));
    }

    // ----- found while writing AoC 2015 days 19-25 -------------------------

    /// Module-level initializers that call functions (natively too).
    pub(crate) const MODULE_INIT_CALLS: &str = r#"function twice__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return x__count_i * 2;
}

constant SIX__COUNT_I := twice__count_i(3);
constant TWELVE__COUNT_I := twice__count_i(SIX__COUNT_I);
variable total__count_i range -1_000_000_000 to 1_000_000_000 := twice__count_i(TWELVE__COUNT_I) + 1;
constant TABLE__COUNT_I[3] := make_table__count_i(SIX__COUNT_I);

function make_table__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable t__count_i[3] range ? := { all x__count_i };
    t__count_i[first + 2] := plus_six__count_i(1);
    return t__count_i;
}

function plus_six__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    return x__count_i + SIX__COUNT_I;
}

procedure main(void) {
    print(SIX__COUNT_I);
    print(TWELVE__COUNT_I);
    total__count_i++;
    print(total__count_i);
    print(TABLE__COUNT_I[first] + TABLE__COUNT_I[first + 2]);
    return;
}
"#;

    #[test]
    fn module_initializers_may_call_functions() {
        assert_eq!(run(MODULE_INIT_CALLS).unwrap(), "6\n12\n26\n13\n");
        // Real recursion is still found.
        let cycle = "function f__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return f__count_i(x__count_i);\n}\nconstant A__COUNT_I := f__count_i(1);\n";
        assert_eq!(codes(cycle), vec!["L0619"]);
        // An initializer uses only values declared above it, directly or
        // through the functions it calls (L0626).
        let later = "constant A__COUNT_I := B__COUNT_I + 1;\nconstant B__COUNT_I := 2;\n";
        assert_eq!(codes(later), vec!["L0626"]);
        let through = "function plus_b__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return x__count_i + B__COUNT_I;\n}\nconstant A__COUNT_I := plus_b__count_i(1);\nconstant B__COUNT_I := 2;\n";
        let d = check_source(through);
        assert_eq!(d.len(), 1, "{d:#?}");
        assert_eq!(d[0].code, "L0626");
        assert!(d[0].message.contains("through `plus_b__count_i`"), "{d:#?}");
        let itself = "function plus_a__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return x__count_i + A__COUNT_I;\n}\nconstant A__COUNT_I := plus_a__count_i(1);\n";
        assert_eq!(codes(itself), vec!["L0626"]);
        // Declared above: fine, also from a function declared anywhere.
        let fine = "constant B__COUNT_I := 2;\nconstant A__COUNT_I := plus_b__count_i(1);\nfunction plus_b__count_i(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return x__count_i + B__COUNT_I;\n}\n";
        assert!(codes(fine).is_empty(), "{:?}", codes(fine));
    }

    /// A case clash (R28, L0607) is reported once, with no follow-on errors
    /// from finding the outer name instead of the new one.
    #[test]
    fn a_case_clash_is_reported_once() {
        let local = "constant PLAYER__HIT_POINTS_I := 50;
procedure main(void) {
    variable player__hit_points_i range ? := 10;
    player__hit_points_i -= 3;
    player__hit_points_i := player__hit_points_i + 1;
    print(player__hit_points_i);
    return;
}
";
        assert_eq!(codes(local), vec!["L0607"]);
        let in_function = "constant PLAYER__HIT_POINTS_I := 50;
function hurt__hit_points_i(damage__hit_points_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable player__hit_points_i range ? := 10;
    player__hit_points_i -= damage__hit_points_i;
    return player__hit_points_i;
}
";
        assert_eq!(codes(in_function), vec!["L0607"]);
        let global_variable = "variable boss__hit_points_i range -1_000_000_000 to 1_000_000_000 := 50;
function hurt__hit_points_i(damage__hit_points_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable BOSS__HIT_POINTS_I range ? := 10;
    BOSS__HIT_POINTS_I -= damage__hit_points_i;
    return BOSS__HIT_POINTS_I;
}
";
        let d = codes(global_variable);
        assert!(
            d.contains(&"L0607") && !d.contains(&"L0614") && !d.contains(&"L0606"),
            "{d:?}"
        );
    }

    /// `leave context_x if x is null;` proves `x` present for the rest of
    /// the block (R82), until the first statement that may assign it.
    pub(crate) const LEAVE_PROVES_PRESENT: &str = r#"function half__count_ni(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    start context_even if (x__count_i rem 2) == 0 {
        return (x__count_i / 2).round_toward_zero();
    } end context_even
    return null;
}

procedure main(void) {
    variable total__count_i range ? := 0;
    variable a__count_ni range ? := half__count_ni(8);
    variable b__count_ni range ? := half__count_ni(6);
    start context_walk if context_walk.restarts() < 6 {
        variable h__count_ni range ? := half__count_ni(context_walk.restarts());
        restart context_walk if h__count_ni is null;
        total__count_i += h__count_ni;
        restart context_walk;
    } end context_walk
    print(total__count_i);
    start context_both {
        leave context_both if (a__count_ni is null) or (b__count_ni is null);
        print(a__count_ni * b__count_ni);
        leave context_both;
    } end context_both
    return;
}
"#;

    #[test]
    fn leave_if_null_proves_present() {
        assert_eq!(run(LEAVE_PROVES_PRESENT).unwrap(), "3\n12\n");
        let header = "function find__count_ni(x__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return null;\n}\n";
        let check = |body: &str| codes(&format!("{header}{}", main_with(body)));
        // The proof ends at an assignment, and with its block.
        let ended = check(
            "    variable n__count_ni range ? := find__count_ni(1);
    start context_a {
        leave context_a if n__count_ni is null;
        print(n__count_ni + 1);
        n__count_ni := find__count_ni(2);
        print(n__count_ni + 1);
        leave context_a;
    } end context_a
    print(n__count_ni + 1);
",
        );
        assert_eq!(ended, vec!["L0815", "L0815"], "{ended:?}");
        // `and` proves nothing when it is false, and `is not null` proves
        // nothing on the lines after it.
        let not_proven = check(
            "    variable n__count_ni range ? := find__count_ni(1);
    variable m__count_ni range ? := find__count_ni(2);
    start context_a {
        leave context_a if (n__count_ni is null) and (m__count_ni is null);
        leave context_a if m__count_ni is not null;
        print(n__count_ni + 1);
        leave context_a;
    } end context_a
",
        );
        assert_eq!(not_proven, vec!["L0815"], "{not_proven:?}");
    }

    /// A single character passed to a `name__text[]` or
    /// `name__character[]` parameter is a text of one (R21), and
    /// `parse_integer` reads a leading `+` (natively too).
    pub(crate) const CHARACTER_AS_TEXT: &str = r#"function count_of__count_i(line__text[], pattern__text[]) range -1_000_000_000 to 1_000_000_000 {
    variable total__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_scan for c__character in line__text {
        start context_hit if c__character == pattern__text[first] {
            total__count_i++;
            leave context_hit;
        } end context_hit
        restart context_scan;
    } end context_scan
    return total__count_i + (pattern__text.length * 100);
}

function last__character(letters__character[]) {
    return letters__character[last];
}

procedure show(line__text[]) {
    print(line__text);
    print(line__text.length);
    return;
}

procedure main(void) {
    variable line__text[8] := "aYbYcY";
    variable y__character := "Y";
    variable signed__text[8] := "+42,-7";
    print(count_of__count_i(line__text, "Y"));
    print(count_of__count_i(line__text, "YY"));
    print(count_of__count_i(line__text, y__character));
    print(count_of__count_i(line__text, line__text[first + 1]));
    print(last__character("q"));
    print(line__text.count_of__count_i("a"));
    show("z");
    show_count(signed__text.parse_integer(), 0);
    show_count(signed__text[first + 4 for all].parse_integer(), 0);
    print(signed__text[first + 3 for all].parse_integer() is null);
    return;
}
procedure show_count(n__count_ni range -1_000_000_000 to 1_000_000_000, if_null__count_i range -1_000_000_000 to 1_000_000_000) {
    start context_show on n__count_ni {
        null {
            print(if_null__count_i);
            leave context_show;
        }
        not null {
            print(n__count_ni);
            leave context_show;
        }
    } end context_show
    return;
}
"#;

    #[test]
    fn a_character_is_a_text_of_one_and_plus_signs_parse() {
        assert_eq!(
            run(CHARACTER_AS_TEXT).unwrap(),
            "103\n203\n103\n103\nq\n101\nz\n1\n42\n-7\ntrue\n"
        );
        // Still one value, not an array, for a parameter of numbers.
        let numbers = "function sum__count_i(a__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return a__count_i[first];\n}\nprocedure main(void) {\n    print(sum__count_i(3));\n    return;\n}\n";
        assert_eq!(codes(numbers), vec!["L0411"]);
    }

    /// A sorted set as a priority queue, and a map, with removals from the
    /// front between inserts (the start of the sorted items moves; natively
    /// too, where inserts move the nearer side).
    /// Methods change nothing (R92): `add` and `without_*` give a changed
    /// copy, except `x := x.add(...);` with the same variable on both sides,
    /// which runs in place. Declared text is padded from a call's result.
    pub(crate) const PURE_METHODS: &str = r#"function with_two__count_i_queue(q__count_i_queue range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable copy__count_i_queue[4] range ? := q__count_i_queue;
    copy__count_i_queue := copy__count_i_queue.add(2);
    return copy__count_i_queue;
}

function hello__text(void) {
    return "hi";
}

procedure main(void) {
    variable q__count_i_queue[4] range ? := {
        1,
    };
    variable r__count_i_queue[4] range ? := q__count_i_queue.add(5);
    variable s__count_i_set[4] range ? := {
        3,
        1,
    };
    variable t__count_i_set[4] range ? := s__count_i_set.without_first();
    variable u__count_i_queue[4] range ? := {};
    variable greeting__text[12] := hello__text();
    print(q__count_i_queue);
    print(r__count_i_queue);
    print(s__count_i_set);
    print(t__count_i_set);
    print(s__count_i_set.without_last().size());
    print(s__count_i_set.size());
    print(with_two__count_i_queue(q__count_i_queue));
    print(q__count_i_queue.add(7).add(8));
    u__count_i_queue := u__count_i_queue.without_first();
    print(u__count_i_queue.size());
    u__count_i_queue := q__count_i_queue.add(9);
    print(u__count_i_queue);
    q__count_i_queue := q__count_i_queue.add(q__count_i_queue.size());
    print(q__count_i_queue);
    print(greeting__text);
    print(greeting__text.size());
    return;
}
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
            "    variable q__count_i_queue[2] range ? := {};\n    q__count_i_queue.add(1);\n",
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
            "    variable q__count_i_queue[2] range ? := {};\n    print(q__count_i_queue.take_first() is null);\n",
        ));
        assert_eq!(d.len(), 1, "{d:?}");
        assert!(d[0].message.contains("read with `q__count_i_queue.first()`, then `q__count_i_queue := q__count_i_queue.without_first();`"), "{d:?}");
        // Declarations come first in every kind of block.
        for (src, line) in [
            (main_with("    print(1);\n    variable a__count_i range ? := 1;\n"), 3),
            (
                "procedure p(void) {\n    constant A__COUNT_I := 1;\n    print(A__COUNT_I);\n    constant B__COUNT_I := 2;\n    return;\n}\n".to_string(),
                4,
            ),
            (main_with("    start context_a {\n        print(1);\n        variable a__count_i range ? := 1;\n        leave context_a;\n    } end context_a\n"), 4),
            (main_with("    start context_e for c__character in \"ab\" {\n        print(c__character);\n        constant D__CHARACTER := c__character;\n        restart context_e;\n    } end context_e\n"), 4),
        ] {
            let d = check_source(&src);
            assert_eq!(d.iter().map(|d| d.code).collect::<Vec<_>>(), vec!["L0627"], "{src}");
            assert_eq!(d[0].span.line, line, "{src}");
        }
        let d = check_source(&main_with(
            "    print(1);\n    variable a__count_i range ? := 1;\n",
        ));
        assert!(d[0].message.contains("(line 2)"), "{d:?}");
        // A nested context starts a new block, so it may declare first.
        assert!(check_source(&main_with(
            "    variable a__count_i range ? := 1;\n    a__count_i++;\n    start context_b {\n        constant B__COUNT_I := a__count_i;\n        print(B__COUNT_I);\n        leave context_b;\n    } end context_b\n"
        ))
        .is_empty());
    }

    pub(crate) const PRIORITY_QUEUE: &str = r#"procedure main(void) {
    variable got__count_ni range ? := null;
    variable s__count_i_set[6] range ? := {};
    variable t__count_i_set[8] range ? := {};
    variable total__count_i range ? := 0;
    variable m__count_i_to_count_i_map[4] range ? := {};
    variable u__count_i_to_count_i_map[4] range ? := {};
    s__count_i_set := s__count_i_set.add(5);
    s__count_i_set := s__count_i_set.add(3);
    s__count_i_set := s__count_i_set.add(9);
    got__count_ni := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_ni, -1);
    s__count_i_set := s__count_i_set.add(1);
    print(s__count_i_set);
    got__count_ni := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_ni, -1);
    got__count_ni := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_ni, -1);
    s__count_i_set := s__count_i_set.add(7);
    s__count_i_set := s__count_i_set.add(8);
    s__count_i_set := s__count_i_set.add(20);
    s__count_i_set := s__count_i_set.add(30);
    s__count_i_set := s__count_i_set.add(25);
    print(s__count_i_set);
    show_count(s__count_i_set.index_of(20), -1);
    got__count_ni := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_ni, -1);
    got__count_ni := s__count_i_set.first();
    s__count_i_set := s__count_i_set.without_first();
    show_count(got__count_ni, -1);
    s__count_i_set := s__count_i_set.add(26);
    s__count_i_set := s__count_i_set.add(10);
    s__count_i_set := s__count_i_set.add(10);
    print(s__count_i_set);
    show_count(s__count_i_set.first(), -1);
    show_count(s__count_i_set.last(), -1);
    print(s__count_i_set.size());
    t__count_i_set := s__count_i_set;
    t__count_i_set := t__count_i_set.add(1);
    print(t__count_i_set);
    s__count_i_set := s__count_i_set.without_first();
    start context_each for item__count_i in s__count_i_set {
        total__count_i += item__count_i;
        restart context_each;
    } end context_each
    print(total__count_i);
    got__count_ni := s__count_i_set.last();
    s__count_i_set := s__count_i_set.without_last();
    show_count(got__count_ni, -1);
    start context_drain {
        variable next__count_ni range ? := s__count_i_set.first();
        s__count_i_set := s__count_i_set.without_first();
        leave context_drain if next__count_ni is null;
        print(next__count_ni);
        restart context_drain;
    } end context_drain
    s__count_i_set := s__count_i_set.add(4);
    s__count_i_set := s__count_i_set.add(2);
    print(s__count_i_set);
    m__count_i_to_count_i_map[5] := 50;
    m__count_i_to_count_i_map[1] := 10;
    got__count_ni := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_ni, -1);
    m__count_i_to_count_i_map[3] := 30;
    m__count_i_to_count_i_map[9] := 90;
    m__count_i_to_count_i_map[7] := 70;
    got__count_ni := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_ni, -1);
    m__count_i_to_count_i_map[4] := 40;
    print(m__count_i_to_count_i_map);
    show_count(m__count_i_to_count_i_map[7], -1);
    m__count_i_to_count_i_map[7] := 77;
    got__count_ni := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_ni, -1);
    got__count_ni := m__count_i_to_count_i_map.first();
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.without_first();
    show_count(got__count_ni, -1);
    m__count_i_to_count_i_map[8] := 80;
    print(m__count_i_to_count_i_map);
    show_count(m__count_i_to_count_i_map[9], -1);
    u__count_i_to_count_i_map := m__count_i_to_count_i_map;
    show_count(u__count_i_to_count_i_map.first(), -1);
    print(u__count_i_to_count_i_map);
    return;
}
procedure show_count(n__count_ni range -1_000_000_000 to 1_000_000_000, if_null__count_i range -1_000_000_000 to 1_000_000_000) {
    start context_show on n__count_ni {
        null {
            print(if_null__count_i);
            leave context_show;
        }
        not null {
            print(n__count_ni);
            leave context_show;
        }
    } end context_show
    return;
}
"#;

    /// Fixes found while writing AoC 2016 days 1-5 (with `more()`):
    /// `contains` on sets and maps, `find_last`, whole rows read and
    /// assigned, a 2-D character array listed as texts, and text methods
    /// on a function's text result (natively too).
    pub(crate) const AOC_2016_FIXES: &str = r#"constant KEYPAD__TEXT[3][4] := {
    "ab",
    " cd",
    "e",
};

function labelled__wire_name(n__count_i range -1_000_000_000 to 1_000_000_000) {
    variable name__wire_name := "x";
    name__wire_name[first + 1] := character_from_code(character_code("0") + n__count_i);
    return name__wire_name;
}

function banner__text(n__count_i range -1_000_000_000 to 1_000_000_000) {
    variable line__text[6] := "a-b-c";
    line__text[first + 5] := character_from_code(character_code("0") + n__count_i);
    return line__text;
}

function initial__character(n__count_i range -1_000_000_000 to 1_000_000_000) {
    return character_from_code(character_code("a") + n__count_i);
}

function row_of__count_i(first__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable row__count_i[3] range -1_000_000_000 to 1_000_000_000 := {
        first__count_i,
        first__count_i + 1,
        first__count_i + 2,
    };
    return row__count_i;
}

function total__count_i(values__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable sum__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_add for value__count_i in values__count_i {
        sum__count_i += value__count_i;
        restart context_add;
    } end context_add
    return sum__count_i;
}

procedure main(void) {
    variable seen__count_i_set[4] range ? := {};
    variable points__point_set[4] := {};
    variable names__wire_name_set[4] := {};
    variable signals__wire_name_to_count_i_map[4] range ? := {};
    variable line__text[16] := "ab-cd-ef[xy]";
    variable sides__count_i[2][3] range ? := { all 0 };
    variable rows__text[2][5] := { all "." };
    variable words__wire_name[2][2] := { all "zz" };
    seen__count_i_set := seen__count_i_set.add(3);
    seen__count_i_set := seen__count_i_set.add(7);
    print(seen__count_i_set.contains(7));
    print(seen__count_i_set.contains(4));
    points__point_set := points__point_set.add(Point {
        x__count_i := 1,
        y__count_i := 2,
    });
    print(points__point_set.contains(Point {
        x__count_i := 1,
        y__count_i := 2,
    }));
    print(points__point_set.contains(Point {
        x__count_i := 2,
        y__count_i := 1,
    }));
    names__wire_name_set := names__wire_name_set.add("a");
    print(names__wire_name_set.contains("a "));
    print(names__wire_name_set.contains("b"));
    signals__wire_name_to_count_i_map["ab"] := 5;
    print(signals__wire_name_to_count_i_map.contains("ab"));
    print(signals__wire_name_to_count_i_map.contains("b"));
    start context_found if seen__count_i_set.contains(3) and not seen__count_i_set.contains(5) {
        print("found");
        leave context_found;
    } end context_found

    show_count(line__text.find_last("-"), -1);
    show_count(line__text[first for 5].find_last("-"), -1);
    show_count(line__text.find_last("cd-"), -1);
    print(line__text.find_last(" ") is null);
    show_count(line__text.find_last("ab  "), -1);
    print(line__text.find_last("zz") is null);
    show_count("aaa".find_last("aa"), -1);
    print("ab".find_last("abc") is null);
    show_count(labelled__wire_name(4).find_last("4"), -1);

    print(labelled__wire_name(3));
    print(labelled__wire_name(3).starts_with("x3"));
    show_count(labelled__wire_name(3).find("3"), -1);
    show_count(banner__text(7).find_last("-"), -1);
    show_count(banner__text(7)[first + 5 for 1].parse_integer(), -1);
    print(initial__character(2).starts_with("c"));

    print(KEYPAD__TEXT[first + 1]);
    print(KEYPAD__TEXT[first + 1][first + 2]);
    print(KEYPAD__TEXT[first + 2][first + 3] == " ");
    show_count(KEYPAD__TEXT[first + 1].find("d"), -1);
    print(KEYPAD__TEXT[first + 1][first + 1 for 2] == "cd");

    sides__count_i[first + 1] := row_of__count_i(4);
    print(sides__count_i[first + 1]);
    print(total__count_i(sides__count_i[first + 1]));
    sides__count_i[first] := sides__count_i[first + 1];
    print(sides__count_i[first] == sides__count_i[first + 1]);
    print(sides__count_i);
    rows__text[first] := "ab";
    rows__text[first + 1] := "c";
    print(rows__text);
    print(rows__text[first].size());
    start context_each for item__character in rows__text[first + 1] {
        print(item__character);
        leave context_each if context_each.restarts() > 0;
        restart context_each;
    } end context_each
    words__wire_name[first + 1][first] := "a";
    words__wire_name[first] := words__wire_name[first + 1];
    print(words__wire_name);
    return;
}
procedure show_count(n__count_ni range -1_000_000_000 to 1_000_000_000, if_null__count_i range -1_000_000_000 to 1_000_000_000) {
    start context_show on n__count_ni {
        null {
            print(if_null__count_i);
            leave context_show;
        }
        not null {
            print(n__count_ni);
            leave context_show;
        }
    } end context_show
    return;
}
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
0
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
        let row_of = "function row_of__count_i(first__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    variable row__count_i[2] range ? := { all first__count_i };\n    return row__count_i;\n}\n";
        [
            ("    variable g__count_i[2][3] range ? := { all 1 };\n    variable at__count_i range ? := 2;\n    g__count_i[first + at__count_i] := g__count_i[first];\n", "L1001", 8),
            ("    variable g__count_i[2][3] range ? := { all 1 };\n    variable at__count_i range ? := 2;\n    print(g__count_i[first + at__count_i]);\n", "L1001", 8),
            ("    variable g__count_i[2][3] range ? := { all 1 };\n    g__count_i[first] := row_of__count_i(5);\n", "L1011", 7),
            ("    variable g__text[2][3] := { all \" \" };\n    g__text[first + 1] := \"abcd\";\n", "L1011", 7),
            ("    variable g__count_i[2][3] range ? := {\n        row_of__count_i(1),\n        row_of__count_i(2),\n    };\n    print(g__count_i);\n", "L1011", 7),
        ]
        .into_iter()
        .map(|(body, code, line)| (format!("{row_of}{}", main_with(body)), code, line))
        .collect()
    }

    #[test]
    fn rows_keep_their_bounds_and_lengths() {
        for (src, code, _) in row_errors() {
            assert_eq!(run(&src).unwrap_err(), vec![code], "{src}");
        }
        // Too few or too many indices elsewhere are still L0609.
        let src = main_with("    variable g__count_i[2][3] range ? := { all 1 };\n    print(g__count_i[first + 1] + 1);\n    print(g__count_i[first + 1][first + 2][first]);\n");
        assert_eq!(codes(&src), vec!["L0609", "L0609"]);
    }

    #[test]
    fn contains_find_last_and_call_results_are_checked() {
        for (body, code) in [
            // `contains` is for sets and maps, with an item or key of their type.
            ("    variable q__count_i_queue[2] range ? := {};\n    print(q__count_i_queue.contains(1));\n", "L0822"),
            ("    variable s__point_set[2] := {};\n    print(s__point_set.contains(1));\n", "L0818"),
            ("    variable n__count_i range ? := 1;\n    print(n__count_i.contains(1));\n", "L0822"),
            ("    variable s__count_i_set[2] range ? := {};\n    s__count_i_set.contains(1);\n", "L0612"),
            // `find_last` works on text and looks for text or a character.
            ("    variable n__count_i range ? := 1;\n    print(n__count_i.find_last(\"a\") is null);\n", "L0824"),
            ("    print(\"ab\".find_last(1) is null);\n", "L0824"),
            ("    variable n__count_i range ? := \"ab\".find_last(\"a\");\n", "L0815"),
        ] {
            assert_eq!(more_codes(&main_with(body)), vec![code], "{body}");
        }
        // A text method on a call works when the function's name says it
        // gives text; a number is still refused.
        let f = "function twice__count_i(n__count_i range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return n__count_i * 2;\n}\n";
        let src = format!(
            "{f}{}",
            main_with("    print(twice__count_i(1).starts_with(\"a\"));\n")
        );
        assert_eq!(more_codes(&src), vec!["L0824"]);
        // An undeclared function is reported once, with no follow-on errors
        // about its result.
        let src = main_with("    variable p__point := missing__point(3);\n    print(missing__point(1).x__count_i);\n    print(missing__point(2).find(\"a\") is null);\n");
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
    pub(crate) const LAST_AND_GUARDS: &str = r#"// The position after the first comma, or null if there is none.
function after_comma__count_ni(line__text[]) range -1_000_000_000 to 1_000_000_000 {
    constant AT__COUNT_NI := line__text.find(",");
    return null if AT__COUNT_NI is null;
    return AT__COUNT_NI + 1;
}

function final__character(letters__character[]) {
    return letters__character[last];
}

function digits__count_i(void) range -1_000_000_000 to 1_000_000_000 {
    variable result__count_i[3] range ? := { all 4 };
    result__count_i[last] := 5;
    return result__count_i;
}

procedure report(line__text[]) {
    constant AFTER__COUNT_NI := after_comma__count_ni(line__text);
    return if AFTER__COUNT_NI is null;
    print(AFTER__COUNT_NI * 10);
    return;
}

procedure main(void) {
    constant GRID__COUNT_I[2][3] := {
        {
            1,
            2,
            3,
        },
        {
            4,
            5,
            6,
        },
    };
    variable xs__count_i[4] range ? := { all 7 };
    variable word__text[8] := "abcdef";
    variable k__count_i range ? := 1;
    variable my__car := Car {
        front__wheel_state := Wheel_State {
            speed__count_i := 1,
            slip__count_i := 0,
            brake__flag := false,
        },
        history__count_i := { all 2 },
        name__text := "car",
        best__count_ni := null,
    };
    xs__count_i[last] := 9;
    xs__count_i[last - k__count_i]++;
    print(xs__count_i);
    print(xs__count_i[last]);
    print(GRID__COUNT_I[last][last - 2]);
    print(GRID__COUNT_I[first][last]);
    print(GRID__COUNT_I[last]);
    print(word__text[last] == " ");
    print(word__text[last - 7 for 3]);
    print(word__text[last - 1 for all] == "  ");
    print(final__character("xyz"));
    print(final__character(word__text[first for 3]));
    print(xs__count_i[first + GRID__COUNT_I[first][last]]);
    my__car.history__count_i[last] := 8;
    print(my__car.history__count_i[last]);
    print(my__car.name__text[last - 1 for 2] == "  ");
    print(digits__count_i()[last]);
    report("ab,cd");
    report("abcd");
    return;
}
"#;

    pub(crate) const LAST_AND_GUARDS_OUTPUT: &str =
        "{7, 7, 8, 9}\n9\n4\n3\n{4, 5, 6}\ntrue\nabc\ntrue\nz\nc\n9\n8\ntrue\n5\n30\n";

    #[test]
    fn last_positions_and_return_guards() {
        assert_eq!(more_run(LAST_AND_GUARDS).unwrap(), LAST_AND_GUARDS_OUTPUT);
        // Out of range is an error, never a wrap-around.
        for index in ["last + 1", "last - 2", "last - 9"] {
            let src = main_with(&format!(
                "    variable xs__count_i[2] range ? := {{ all 0 }};\n    print(xs__count_i[{index}]);\n"
            ));
            assert_eq!(run(&src), Err(vec!["L1001"]), "{index}");
        }
    }

    #[test]
    fn last_is_only_a_position_in_an_index() {
        for (body, says) in [
            ("    variable n__count_i range ? := last;\n", "only inside an index"),
            (
                "    variable line__text[4] := \"ab\";\n    print(line__text[0 for last]);\n",
                "can't be a view's length",
            ),
            (
                "    variable q__count_i_queue[2] range ? := {};\n    print(q__count_i_queue[last]);\n",
                "is a collection",
            ),
            ("    variable n__count_i range ? := first;\n", "only inside an index"),
            (
                "    variable line__text[4] := \"ab\";\n    print(line__text[first for first]);\n",
                "can't be a view's length",
            ),
            (
                "    variable m__count_i_to_count_i_map[2] range ? := {};\n    print(m__count_i_to_count_i_map[first]);\n",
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
        // `first()` and `last()` are still a collection's methods.
        assert!(check_source(&main_with(
            "    variable q__count_i_queue[2] range ? := {};\n    print(q__count_i_queue.last() is null);\n    print(q__count_i_queue.first() is null);\n"
        ))
        .is_empty());
        // Counting back by hand: unanchored, it is L0827 with the `last`
        // form; after `first +`, a warning with the `last` form.
        let d = check_source(&main_with(
            "    variable xs__count_i[4] range ? := { all 0 };\n    print(xs__count_i[xs__count_i.length - 1]);\n    print(xs__count_i[first + (xs__count_i.length - 3)]);\n    print(xs__count_i[first + 2 for xs__count_i.length - 2]);\n",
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
            d[1].message.contains("write `xs__count_i[last - 2]`"),
            "{d:?}"
        );
        assert_eq!(d[1].severity, super::Severity::Warning);
        // Another array's length is not the same thing.
        assert!(check_source(&main_with(
            "    variable xs__count_i[4] range ? := { all 0 };\n    variable ys__count_i[2] range ? := { all 0 };\n    print(xs__count_i[first + (ys__count_i.length - 1)]);\n"
        ))
        .is_empty());
    }

    /// Recipes for arrays indexed by a choice (R102).
    pub(crate) fn choice_array_types() -> Vec<super::Recipe> {
        vec![super::Recipe {
            file: "choices.recipe".into(),
            source: "choice Heading {
    NORTH__HEADING,
    EAST__HEADING,
    SOUTH__HEADING,
    WEST__HEADING,
}

choice Register {
    A__REGISTER,
    B__REGISTER,
}

record Machine {
    registers__count_i[Register] range -1_000_000_000 to 1_000_000_000;
    position__count_i range -1_000_000_000 to 1_000_000_000;
}
"
            .into(),
        }]
    }

    /// Arrays indexed by a choice (R102): a constant whose list is written
    /// out of member order, a fill, a choice before a size, a record
    /// field, a module-level and a local array, a parameter, and a
    /// for-each in member order (natively too).
    pub(crate) const CHOICE_ARRAYS: &str = r#"constant RIGHT_OF__HEADING[Heading] := {
    WEST__HEADING := NORTH__HEADING,
    NORTH__HEADING := EAST__HEADING,
    EAST__HEADING := SOUTH__HEADING,
    SOUTH__HEADING := WEST__HEADING,
};

function total__count_i(counts__count_i[] range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {
    variable sum__count_i range -1_000_000_000 to 1_000_000_000 := 0;
    start context_each for count__count_i in counts__count_i {
        sum__count_i += count__count_i;
        restart context_each;
    } end context_each
    return sum__count_i;
}

function stepped__machine(Current__Machine, register__register) {
    variable Next__Machine := Current__Machine;
    Next__Machine.registers__count_i[register__register] += 10;
    Next__Machine.position__count_i++;
    return Next__Machine;
}

procedure main(void) {
    variable facing__heading := NORTH__HEADING;
    variable steps__count_i[Heading] range ? := { all 0 };
    variable grid__count_i[Heading][2] range ? := {
        NORTH__HEADING := {
            1,
            2,
        },
        EAST__HEADING := {
            3,
            4,
        },
        SOUTH__HEADING := {
            5,
            6,
        },
        WEST__HEADING := {
            7,
            8,
        },
    };
    variable cpu__machine := Machine {
        registers__count_i := {
            B__REGISTER := 5,
            A__REGISTER := 1,
        },
        position__count_i := 0,
    };
    start context_turn if context_turn.restarts() < 6 {
        facing__heading := RIGHT_OF__HEADING[facing__heading];
        steps__count_i[facing__heading]++;
        restart context_turn;
    } end context_turn
    print(facing__heading);
    print(steps__count_i);
    print(steps__count_i[EAST__HEADING]);
    print(total__count_i(steps__count_i));
    print(grid__count_i[WEST__HEADING][last]);
    print(grid__count_i[SOUTH__HEADING]);
    cpu__machine := cpu__machine.stepped__machine(A__REGISTER);
    print(cpu__machine.registers__count_i);
    print(cpu__machine.registers__count_i[B__REGISTER]);
    print(RIGHT_OF__HEADING.length);
    start context_each for item__heading in RIGHT_OF__HEADING {
        print(item__heading);
        restart context_each;
    } end context_each
    return;
}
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
                "    variable facing__heading := NORTH__HEADING;\n    variable steps__count_i[Heading] range ? := {{ all 0 }};\n    variable plain__count_i[4] range ? := {{ all 0 }};\n{line}"
            ))
        };
        for (line, says) in [
            (
                "    steps__count_i[first] := 1;\n",
                "so its index is a `Heading` value",
            ),
            (
                "    steps__count_i[A__REGISTER] := 1;\n",
                "this is a `Register` choice",
            ),
            (
                "    plain__count_i[facing__heading] := 1;\n",
                "is indexed by position",
            ),
            (
                "    print(steps__count_i[first for 2]);\n",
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
                "constant R__HEADING[Heading] := {\n    WEST__HEADING := NORTH__HEADING,\n    NORTH__HEADING := EAST__HEADING,\n    NORTH__HEADING := SOUTH__HEADING,\n};\n",
                "missing `EAST__HEADING`, `SOUTH__HEADING`; listed more than once: `NORTH__HEADING`",
            ),
            (
                "constant R__HEADING[Heading] := {\n    NORTH__HEADING,\n    EAST__HEADING,\n    SOUTH__HEADING,\n    WEST__HEADING,\n};\n",
                "so each item names its member",
            ),
            (
                "constant R__COUNT_I[2] := {\n    A__REGISTER := 1,\n    B__REGISTER := 2,\n};\n",
                "is indexed by position, so its items don't name",
            ),
            (
                "constant R__COUNT_I[Register] := {\n    A__REGISTER := 1,\n    C__REGISTER := 2,\n};\n",
                "`C__REGISTER` is not a member of `Register`",
            ),
            (
                "variable q__count_i_queue[Register] range -1_000_000_000 to 1_000_000_000 := {};\n",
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
        let d = codes("constant R__COUNT_I[Register] := {\n    A__REGISTER := 1,\n    2,\n};\n");
        assert!(d.iter().any(|d| d.0 == "L0828"), "{d:?}");
    }

    /// Every anchor of R99, with and without a count, and a chain of `+`
    /// counts (natively too).
    pub(crate) fn anchors_program() -> String {
        main_with(
            "    variable xs__count_i[4] range ? := { all 7 };\n    variable line__text[16] := \"hello world\";\n    variable i__count_i range ? := 1;\n    xs__count_i[first] := 1;\n    xs__count_i[first + i__count_i] := 2;\n    xs__count_i[first + i__count_i + 1] := 3;\n    xs__count_i[last] := 9;\n    print(xs__count_i);\n    print(line__text[first + 6 for 5]);\n    print(line__text[line__text.size() - 1]);\n    print(line__text[last - 9 for 3]);\n    start context_walk if context_walk.restarts() < 4 {\n        print(xs__count_i[context_walk.restarts()]);\n        restart context_walk;\n    } end context_walk\n    start context_back if context_back.restarts() < 2 {\n        print(xs__count_i[context_back.restarts() + 2]);\n        restart context_back;\n    } end context_back\n",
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
                "    variable xs__count_i[4] range ? := {{ all 7 }};\n    variable line__text[16] := \"hello world\";\n    variable i__count_i range ? := 1;\n{line}"
            ))
        };
        for (line, fix) in [
            ("    print(xs__count_i[0]);\n", "xs__count_i[first]"),
            (
                "    print(xs__count_i[i__count_i]);\n",
                "xs__count_i[first + i__count_i]",
            ),
            (
                "    print(xs__count_i[i__count_i + 1]);\n",
                "xs__count_i[first + i__count_i + 1]",
            ),
            (
                "    print(xs__count_i[i__count_i - 1]);\n",
                "xs__count_i[first + (i__count_i - 1)]",
            ),
            ("    print(xs__count_i[-1]);\n", "xs__count_i[first - 1]"),
            (
                "    print(xs__count_i[i__count_i + first]);\n",
                "xs__count_i[first + i__count_i]",
            ),
            (
                "    print(line__text[6 for 5]);\n",
                "line__text[first + 6 for 5]",
            ),
            ("    xs__count_i[2] := 1;\n", "xs__count_i[first + 2]"),
            (
                "    xs__count_i[i__count_i] += 1;\n",
                "xs__count_i[first + i__count_i]",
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
        }
        // Every anchor, with and without a count; a chain of `+` counts.
        assert_eq!(run(&anchors_program()).unwrap(), ANCHORS_OUTPUT);
        // A position before `first` stops, never wrapping around.
        assert_eq!(
            run(&body("    print(xs__count_i[first - 1]);\n")),
            Err(vec!["L1001"])
        );
        // Map keys are keys, not positions; array sizes are capacities.
        assert!(check_source(&main_with(
            "    variable m__count_i_to_count_i_map[4] range ? := {};\n    variable v__count_ni range ? := null;\n    m__count_i_to_count_i_map[5] := 1;\n    v__count_ni := m__count_i_to_count_i_map[5];\n"
        ))
        .is_empty());
    }

    /// There is no null default (R91): `otherwise` is a targeted error.
    #[test]
    fn there_is_no_null_default() {
        let d = check_source(&main_with(
            "    variable at__count_ni range ? := \"a,b\".find(\",\");\n    variable n__count_i range ? := 0;\n    n__count_i := at__count_ni otherwise 0;\n",
        ));
        assert_eq!(
            d.iter().map(|d| d.code).collect::<Vec<_>>(),
            vec!["L0825"],
            "{d:?}"
        );
        let help = d[0].help.as_deref().unwrap();
        assert!(
            help.contains("on at__count_ni { null { ... } not null { ... } }")
                && help.contains("leave context_x if at__count_ni is null;")
                && help.contains("return ... if"),
            "{help}"
        );
        // A call is copied into a constant first.
        let d = check_source(&main_with("    print(\"a,b\".find(\",\") otherwise 0);\n"));
        assert_eq!(d[0].code, "L0825");
        assert!(
            d[0].help
                .as_deref()
                .unwrap()
                .contains("copy it into a constant first"),
            "{d:?}"
        );
        // `otherwise` is no longer a keyword: it is an ordinary word.
        assert!(!crate::lexer::KEYWORDS.iter().any(|k| k.word == "otherwise"));
        // A guard proves presence for the rest of the block; `return ...
        // if` in a function, too.
        assert!(check_source(
            "function plus__count_ni(x__count_ni range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return null if x__count_ni is null;\n    return x__count_ni + 1;\n}\n"
        )
        .is_empty());
        // A guard is not the end of a function: it still needs a return.
        let d = check_source(
            "function f__count_ni(x__count_ni range -1_000_000_000 to 1_000_000_000) range -1_000_000_000 to 1_000_000_000 {\n    return null if x__count_ni is null;\n}\n",
        );
        assert!(
            d.iter().any(|d| d.code == "L0503" || d.code == "L0504"),
            "{d:?}"
        );
    }
}
