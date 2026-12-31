//! `lane taste`: run a program with coverage, combine runs, report.

use std::process::ExitCode;

use super::report::{Analysis, Source};
use super::{store, Hits, Model};
use crate::diag::Severity;
use crate::project;

const USAGE: &str = "usage:
  lane taste <file.lane> --main <procedure> [--native [--object]] [--report text|json|none] [--output <file>]
             [--save <file.taste>] [--load <file.taste>]... [--gaps] [--checks]
  lane taste <file.lane> --load <file.taste>... [options]     (report only, no run)
  lane taste merge <a.taste> <b.taste>... [--save <file.taste>] [options]
(`lane help` explains each option)";

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::from(crate::diag::exit::USAGE)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Format {
    Text,
    Json,
    None,
}

struct Options {
    start: Option<String>,
    format: Format,
    output: Option<String>,
    save: Option<String>,
    load: Vec<String>,
    gaps: bool,
    checks: bool,
    /// Run the native executable instead of the VM (LN-2390).
    native: bool,
    /// With `--native`: object-code branch coverage too (LN-2392).
    object: bool,
    /// Files named without an option (the program, or for `merge` the
    /// `.taste` files).
    files: Vec<String>,
    args: Vec<String>,
}

fn parse(args: &[String]) -> Option<Options> {
    let mut o = Options {
        start: None,
        format: Format::Text,
        output: None,
        save: None,
        load: Vec::new(),
        gaps: false,
        checks: false,
        native: false,
        object: false,
        files: Vec::new(),
        args: Vec::new(),
    };
    let mut k = 0;
    while k < args.len() {
        let value = args.get(k + 1).cloned();
        match args[k].as_str() {
            "--" => {
                o.args = args[k + 1..].to_vec();
                break;
            }
            "--main" => o.start = Some(value?),
            "--report" => {
                o.format = match value?.as_str() {
                    "text" => Format::Text,
                    "json" => Format::Json,
                    "none" => Format::None,
                    _ => return None,
                }
            }
            "--output" => o.output = Some(value?),
            "--save" => o.save = Some(value?),
            "--load" => o.load.push(value?),
            "--gaps" => {
                o.gaps = true;
                k += 1;
                continue;
            }
            "--checks" => {
                o.checks = true;
                k += 1;
                continue;
            }
            "--native" => {
                o.native = true;
                k += 1;
                continue;
            }
            "--object" => {
                o.object = true;
                k += 1;
                continue;
            }
            f if f.starts_with("--") => return None,
            f => {
                o.files.push(f.to_string());
                k += 1;
                continue;
            }
        }
        k += 2;
    }
    Some(o)
}

/// `lane taste ...` (the arguments after `taste`).
pub fn command(args: &[String]) -> ExitCode {
    let merging = args.first().is_some_and(|a| a == "merge");
    let Some(mut o) = parse(if merging { &args[1..] } else { args }) else {
        return usage();
    };
    if !o.args.is_empty() {
        eprintln!(
            "stage 0 programs read no command-line arguments (`lane run` passes none either)"
        );
        return ExitCode::from(crate::diag::exit::USAGE);
    }
    let program = if merging {
        if o.files.is_empty() || o.start.is_some() {
            return usage();
        }
        let first = match std::fs::read_to_string(&o.files[0]) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("cannot read `{}`: {e}", o.files[0]);
                return ExitCode::from(crate::diag::exit::NO_INPUT);
            }
        };
        let (shown, at) = match store::program_of(&first) {
            Ok(p) => p,
            Err(e) => {
                eprintln!("{}: {e}", o.files[0]);
                return ExitCode::from(crate::diag::exit::NO_INPUT);
            }
        };
        let mut load = std::mem::take(&mut o.files);
        load.append(&mut o.load);
        o.load = load;
        if std::path::Path::new(&shown).is_file() {
            shown
        } else {
            at
        }
    } else {
        match o.files.as_slice() {
            [f] => f.clone(),
            _ => return usage(),
        }
    };
    if o.object && !o.native {
        eprintln!(
            "`lane taste --object` measures the native executable's branches: it needs `--native`"
        );
        return ExitCode::from(crate::diag::exit::USAGE);
    }
    if o.native && o.start.is_none() {
        eprintln!("`lane taste --native` runs the program natively: it needs `--main <procedure>`");
        return ExitCode::from(crate::diag::exit::USAGE);
    }
    if o.start.is_none() && o.load.is_empty() {
        eprintln!("lane taste needs `--main <procedure>` to run the program, or `--load <file.taste>` to report on earlier runs");
        return ExitCode::from(crate::diag::exit::USAGE);
    }
    let source = match std::fs::read_to_string(&program) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{program}`: {e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    let loaded = match project::load(std::path::Path::new(&program), &source) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(crate::diag::exit::NO_INPUT);
        }
    };
    if loaded.diags.iter().any(|d| d.severity == Severity::Error) {
        // As `lane run`: the program doesn't run.
        for d in &loaded.diags {
            eprint!("{}", loaded.sources.render(d));
        }
        return ExitCode::from(crate::diag::exit::COMPILE);
    }
    let files: Vec<Source> = loaded
        .sources
        .files
        .iter()
        .map(|f| Source {
            path: f.path.clone(),
            text: f.source.clone(),
        })
        .collect();
    let (ir, mut model) = crate::ir::lower_covered(&loaded.program);
    // A test program's coupling between tasks (LN-2380).
    let scenario_system = match (&loaded.tests, &loaded.system) {
        (Some(_), Some(s)) => Some(s.clone()),
        _ => None,
    };
    if let Some(s) = &scenario_system {
        model.coupling =
            super::coupling::Index::new(s, loaded.bakery.as_ref().map(|b| &*b.0)).items;
    }
    // The probes are all Taster adds to the IR every engine shares.
    debug_assert_eq!(
        ir.without_probes(),
        crate::ir::lower(&loaded.program).without_probes()
    );
    let mut hits = Hits::new(&model);
    for f in &o.load {
        match load(f, &model, &files) {
            Ok(h) => hits.merge(&h),
            Err(e) => {
                eprintln!("{e}");
                return ExitCode::from(crate::diag::exit::NO_INPUT);
            }
        }
    }
    let mut code = ExitCode::SUCCESS;
    // `--object`: the native run's object-code section (LN-2392).
    let mut object: Option<String> = None;
    // `--main check` names the bakery's start `check` (LN-1107).
    let entry = o.start.as_deref().and_then(|e| loaded.entry(Some(e)));
    if let (true, Some(entry)) = (o.native, &entry) {
        // The native executable, its probes compiled in (LN-2390): its
        // output, errors and exit status are `lane run`'s.
        match super::native::run(&loaded, &ir, &model, entry, &program, o.object) {
            Ok(run) => {
                object = run.object;
                hits.merge(&run.hits);
                code = ExitCode::from(run.status);
                if !run.stopped {
                    for d in &loaded.diags {
                        eprint!("{}", loaded.sources.render(d));
                    }
                }
            }
            Err(code) => return code,
        }
    } else if let (Some(entry), Some(system)) = (&entry, &scenario_system) {
        // A test program's scenario drives its system in logical time, as
        // `lane run` runs it (`tasks::run::run_scenario`), with the probes
        // and the coupling counting (LN-2380).
        let base = std::path::Path::new(&program)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let stdout = std::io::stdout();
        let mut out = std::io::BufWriter::new(stdout.lock());
        let mut machine = crate::vm::Vm::new(&ir, base, &mut out);
        machine.set_coverage(Hits::new(&model));
        let result =
            crate::tasks::run::scenario(&loaded.program, system, entry).and_then(|(f, args)| {
                if f.result.is_some() {
                    machine.process.exit_codes =
                        crate::start::exit_codes(&loaded.program, f).unwrap_or_default();
                }
                let index = ir.func_index[&f.name.norm];
                crate::tasks::run::start(&mut machine, system)
                    .and_then(|()| crate::tasks::run::drive(&mut machine, index, &args))
            });
        let counts: Vec<u64> = machine
            .process
            .tasks
            .as_ref()
            .map(|l| l.coupling_counts().to_vec())
            .unwrap_or_default();
        let mut run = machine.take_coverage().expect("coverage");
        drop(machine);
        let _ = std::io::Write::flush(&mut out);
        drop(out);
        run.runs += 1;
        if counts.len() == run.coupling.len() {
            run.coupling = counts;
        }
        if let Err(e) = &result {
            run.stopped(e.code);
        }
        hits.merge(&run);
        let diags = match result {
            Ok(status) => {
                code = ExitCode::from(status);
                loaded.diags.clone()
            }
            Err(e) => {
                code = ExitCode::from(crate::diag::exit::CHECK_FAILED);
                let e = if e.code == "L0623" || e.code == "L0865" {
                    e
                } else {
                    e.at_run_time()
                };
                vec![e]
            }
        };
        for d in &diags {
            eprint!("{}", loaded.sources.render(d));
        }
    } else if let Some(entry) = &entry {
        // Exactly as `lane run` runs it (main.rs), with the probes counting.
        let base = std::path::Path::new(&program)
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let stdout = std::io::stdout();
        let mut out = std::io::BufWriter::new(stdout.lock());
        let mut machine = crate::vm::Vm::new(&ir, base, &mut out);
        machine.set_coverage(Hits::new(&model));
        let result = crate::start::find(&loaded.program, entry)
            .map(|f| {
                machine.process.exit_codes =
                    crate::start::exit_codes(&loaded.program, f).unwrap_or_default();
            })
            .and_then(|()| machine.run_entry_covered(entry));
        let status = machine.process.exit_status;
        let run = machine.take_coverage().expect("coverage");
        drop(machine);
        drop(out);
        hits.merge(&run);
        let diags = match result {
            Ok(()) => {
                code = ExitCode::from(status);
                loaded.diags.clone()
            }
            Err(e) => {
                code = ExitCode::from(crate::diag::exit::CHECK_FAILED);
                vec![e]
            }
        };
        for d in &diags {
            eprint!("{}", loaded.sources.render(d));
        }
    }
    if let Some(path) = &o.save {
        let at = std::fs::canonicalize(&program)
            .map(|p| {
                let p = p.display().to_string();
                // Windows' verbatim prefix, which no one types.
                p.strip_prefix(r"\\?\").map_or(p.clone(), str::to_string)
            })
            .unwrap_or_else(|_| program.clone());
        let text = store::save(&model, &hits, &files, &program, &at);
        if let Err(e) = std::fs::write(path, text) {
            eprintln!("cannot write `{path}`: {e}");
            return ExitCode::from(crate::diag::exit::CANT_CREATE);
        }
    }
    if let Err(e) = report(&o, &program, &model, &hits, &files, object.as_deref()) {
        eprintln!("{e}");
        return ExitCode::from(crate::diag::exit::NO_INPUT);
    }
    code
}

fn load(path: &str, model: &Model, files: &[Source]) -> Result<Hits, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read `{path}`: {e}"))?;
    store::load(&text, model, files).map_err(|e| format!("{path}: {e}"))
}

fn report(
    o: &Options,
    program: &str,
    model: &Model,
    hits: &Hits,
    files: &[Source],
    object: Option<&str>,
) -> Result<(), String> {
    let analysis = Analysis::new(model, hits, files);
    let text = match o.format {
        Format::None => return Ok(()),
        Format::Text => analysis.text(program, o.gaps, o.checks) + object.unwrap_or(""),
        Format::Json => analysis.json(program),
    };
    match &o.output {
        Some(path) => std::fs::write(path, text).map_err(|e| format!("cannot write `{path}`: {e}")),
        None => {
            eprint!("{text}");
            Ok(())
        }
    }
}
