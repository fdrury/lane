//! Random programs as a differential oracle, in the spirit of Csmith and
//! EMI (findings LN-324, LN-430 on).
//!
//! `gen.rs` makes a valid Lane program from a seed; `oracle.rs` checks it
//! and runs it on the VM, on the VM with `--audit-checks`, natively on
//! Windows, natively on Linux (in WSL), and as WebAssembly under wasmtime
//! (`LANE_FUZZ_WASM=0` leaves it out; without wasmtime's Python bindings
//! the modules are built and not run); `reduce.rs` shrinks a program
//! that makes them disagree. Lane has no undefined behaviour and every
//! run-time stop is a coded error, so the engines must agree exactly:
//! standard output, the rendered error, and the exit status; and the
//! audit must never find a check left out as proved that fails (L1090).
//!
//! `cargo test` runs 200 seeds. More, from any start:
//!
//! ```text
//! LANE_FUZZ_SEEDS=10000 LANE_FUZZ_START=0 cargo test --release fuzz -- --nocapture
//! ```
//!
//! Every program the checker rejects, and every disagreement, is reduced
//! and saved with its seed in `target/lane-fuzz/seed-N/`, and fails the
//! run: no disagreement is counted as known.
//!
//! The oracle isn't independent where the engines share code: constant
//! folding, the ranges, and 64-bit arithmetic come from one definition
//! (`semantics.rs`), and both native targets share one code generator,
//! so a bug there gives the same wrong answer everywhere (certification
//! 4).

pub(crate) mod gen;
pub(crate) mod oracle;
pub(crate) mod reduce;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use gen::{Gen, Prog};
use oracle::{Engines, Mismatch, Outcome};

/// One generated program and what the engines did with it.
struct Case {
    seed: u64,
    prog: Prog,
    /// Stores clamped, and views brought inside their arrays, because the
    /// checker found them always outside (`reduce::repair`).
    repairs: usize,
    outcome: Outcome,
}

/// The program for `seed` as the fuzz tests check it, repaired as
/// `prepare` repairs it: its source, recipes and formats, for the
/// WebAssembly back end's tests (`wasm/tests.rs`); `None` if it doesn't
/// check.
pub(crate) fn sample(
    seed: u64,
) -> Option<(String, Vec<crate::Recipe>, Vec<crate::bakery::Format>)> {
    let none = Engines {
        audit: false,
        windows: false,
        linux: false,
        wasm: false,
    };
    let c = prepare(seed, none);
    c.outcome.vm.as_ref()?;
    Some((
        c.prog.render(),
        oracle::recipes(&c.prog.recipe),
        oracle::formats(),
    ))
}

/// Generate the program for `seed`, repair what the checker's sharper
/// intervals reject, and run it (Linux in a later batch).
fn prepare(seed: u64, engines: Engines) -> Case {
    let prog = Gen::program(seed);
    // Saved while it is checked and run, so a program that ends the
    // process (a stack overflow, LN-2305) leaves itself behind.
    let running = save_dir(seed).with_file_name(format!("running-{seed}.lane"));
    let _ = std::fs::create_dir_all(running.parent().unwrap());
    let recipe = running.with_extension("recipe");
    let _ = std::fs::write(&running, prog.render());
    let _ = std::fs::write(&recipe, &prog.recipe);
    let case = prepare_saved(seed, prog, engines);
    let _ = std::fs::remove_file(&running);
    let _ = std::fs::remove_file(&recipe);
    case
}

fn prepare_saved(seed: u64, mut prog: Prog, engines: Engines) -> Case {
    let mut repairs = 0;
    for _ in 0..8 {
        let src = prog.render();
        let o = oracle::evaluate(&src, &prog.recipe, engines);
        let only_ranges = !o.rejected.is_empty()
            && o.rejected
                .iter()
                .all(|(c, _)| matches!(c.as_str(), "L0724" | "L0726" | "L0727"));
        if only_ranges {
            let n = reduce::repair(&mut prog, &o.errors);
            if n > 0 {
                repairs += n;
                continue;
            }
        }
        return Case {
            seed,
            prog,
            repairs,
            outcome: o,
        };
    }
    let src = prog.render();
    let outcome = oracle::evaluate(&src, &prog.recipe, engines);
    Case {
        seed,
        prog,
        repairs,
        outcome,
    }
}

/// Whether the checker rejected a program only for failures it found
/// certain: an index always past its array or a divisor always 0.
fn certain_only(o: &Outcome) -> bool {
    !o.rejected.is_empty()
        && o.rejected
            .iter()
            .all(|(c, _)| matches!(c.as_str(), "L0726" | "L0727"))
}

/// What a run of many seeds found.
#[derive(Default)]
struct Summary {
    seeds: u64,
    ran: u64,
    finished: u64,
    repairs: usize,
    repaired_programs: u64,
    linux_runs: u64,
    windows_runs: u64,
    wasm_runs: u64,
    /// Why the WebAssembly back end didn't build a program (L1320), with
    /// names taken out, and the seeds.
    wasm_refused: BTreeMap<String, Vec<u64>>,
    /// Programs the checker rejected: seed and error codes.
    rejected: Vec<(u64, String)>,
    /// Programs the checker rejected only for a certain failure (L0726,
    /// L0727) the repair didn't take out.
    certain: Vec<u64>,
    /// Run-time stops by code, on the VM.
    stops: BTreeMap<String, u64>,
    /// Why native code didn't build a program (L0701), with names
    /// taken out, and the seeds.
    unsupported: BTreeMap<String, Vec<u64>>,
    /// Disagreements: seed, and what.
    mismatches: Vec<(u64, Vec<Mismatch>)>,
    lines: u64,
    /// Programs that compute with floats (R116).
    floats: u64,
    /// Programs that compute with fixed point (LN-108).
    fixed: u64,
    elapsed: Duration,
}

impl Summary {
    fn show(&self) -> String {
        let mut s = format!(
            "random programs: {} seeds in {:.1}s; {} ran ({} to the end), {} rejected; \
             {} stores or views repaired in {} programs; {} Windows, {} Linux and {} WebAssembly runs; {} lines generated\n",
            self.seeds,
            self.elapsed.as_secs_f64(),
            self.ran,
            self.finished,
            self.rejected.len(),
            self.repairs,
            self.repaired_programs,
            self.windows_runs,
            self.linux_runs,
            self.wasm_runs,
            self.lines,
        );
        s += &format!(
            "certain failures left in (L0726, L0727): {} programs\n",
            self.certain.len()
        );
        s += &format!("programs with floats: {}\n", self.floats);
        s += &format!("programs with fixed point: {}\n", self.fixed);
        s += &format!("run-time stops: {:?}\n", self.stops);
        for (why, seeds) in &self.unsupported {
            s += &format!(
                "not built natively (L0701): {why}: {} programs, seeds {:?}\n",
                seeds.len(),
                &seeds[..seeds.len().min(5)]
            );
        }
        for (why, seeds) in &self.wasm_refused {
            s += &format!(
                "not built as WebAssembly (L1320): {why}: {} programs, seeds {:?}\n",
                seeds.len(),
                &seeds[..seeds.len().min(5)]
            );
        }
        for (seed, codes) in &self.rejected {
            s += &format!("rejected: seed {seed}: {codes}\n");
        }
        for (seed, ms) in &self.mismatches {
            let engines: Vec<&str> = ms.iter().map(|m| m.engine.as_str()).collect();
            s += &format!("mismatch: seed {seed} ({})\n", engines.join(", "));
        }
        s
    }
}

/// Where failing programs are saved.
fn save_dir(seed: u64) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("lane-fuzz")
        .join(format!("seed-{seed}"))
}

fn signature(o: &Outcome) -> Vec<String> {
    let mut v: Vec<String> = o.mismatches.iter().map(|m| m.engine.clone()).collect();
    v.sort();
    v.dedup();
    v
}

/// Reduce a failing case and save it, with its report.
fn reduce_and_save(case: &Case, time: Duration) -> String {
    let dir = save_dir(case.seed);
    let _ = std::fs::create_dir_all(&dir);
    let src = case.prog.render();
    let _ = std::fs::write(dir.join("program.lane"), &src);
    let _ = std::fs::write(dir.join(oracle::RECIPE_FILE), &case.prog.recipe);
    let _ = std::fs::write(dir.join(oracle::BAKERY_FILE), oracle::BAKERY);
    let o = &case.outcome;
    let rejected_codes: Vec<String> = o.rejected.iter().map(|(c, _)| c.clone()).collect();
    let mut sig = signature(o);
    // Linux runs cost a WSL start each: reduce on Windows when it fails
    // there too.
    if sig.iter().any(|e| e == "windows") {
        sig.retain(|e| e != "linux");
    }
    let engines = Engines {
        audit: sig.iter().any(|e| e == "audit" || e == "soundness"),
        windows: sig
            .iter()
            .any(|e| e == "windows" || e == "build" || e.starts_with("panic")),
        linux: sig.iter().any(|e| e == "linux"),
        wasm: sig.iter().any(|e| e.contains("wasm")),
    };
    let recipe = case.prog.recipe.clone();
    let mut still = |p: &Prog| {
        let o = oracle::evaluate_fully(&p.render(), &recipe, engines);
        if rejected_codes.is_empty() {
            o.rejected.is_empty() && signature(&o) == sig
        } else {
            let mut c: Vec<String> = o.rejected.iter().map(|(c, _)| c.clone()).collect();
            c.dedup();
            let mut want = rejected_codes.clone();
            want.dedup();
            c == want
        }
    };
    let (small, tried) = reduce::reduce(case.prog.clone(), &mut still, time);
    let small_src = small.render();
    let after = oracle::evaluate_fully(&small_src, &recipe, Engines::ALL);
    let mut report = format!(
        "seed {}\nreduced from {} to {} lines ({tried} candidates)\n",
        case.seed,
        src.lines().count(),
        small_src.lines().count()
    );
    for (code, text) in &o.rejected {
        report += &format!("rejected [{code}]:\n{text}\n");
    }
    for m in &o.mismatches {
        report += &format!("mismatch ({}):\n{}\n", m.engine, m.detail);
    }
    report += "\nreduced program:\n";
    for (code, text) in &after.rejected {
        report += &format!("rejected [{code}]:\n{text}\n");
    }
    for m in &after.mismatches {
        report += &format!("mismatch ({}):\n{}\n", m.engine, m.detail);
    }
    if let Some(vm) = &after.vm {
        report += &format!(
            "VM: exit {}\nstdout:\n{}\nstderr:\n{}\n",
            vm.exit, vm.stdout, vm.stderr
        );
    }
    let _ = std::fs::write(dir.join("reduced.lane"), &small_src);
    let _ = std::fs::write(dir.join("report.txt"), &report);
    report
}

/// Run `count` seeds from `start` on every engine, `threads` at a time.
fn run(start: u64, count: u64, engines: Engines, reduce_time: Duration) -> Summary {
    let began = Instant::now();
    let next = AtomicU64::new(start);
    let end = start + count;
    let cases: Mutex<Vec<Case>> = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let progress = count >= 1000;
    std::thread::scope(|s| {
        for _ in 0..threads {
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn_scoped(s, || loop {
                    let seed = next.fetch_add(1, Ordering::Relaxed);
                    if seed >= end {
                        break;
                    }
                    if progress && (seed - start).is_multiple_of(500) {
                        eprintln!("seed {seed} ({:.0}s)", began.elapsed().as_secs_f64());
                    }
                    let case = prepare(seed, engines);
                    cases.lock().unwrap().push(case);
                })
                .unwrap();
        }
    });
    let mut cases = cases.into_inner().unwrap();
    cases.sort_by_key(|c| c.seed);
    // Linux: one WSL session per batch.
    if engines.linux && oracle::wsl() {
        let with: Vec<usize> = (0..cases.len())
            .filter(|&k| cases[k].outcome.linux_exe.is_some())
            .collect();
        for chunk in with.chunks(400) {
            let exes: Vec<Vec<u8>> = chunk
                .iter()
                .map(|&k| cases[k].outcome.linux_exe.take().unwrap())
                .collect();
            let refs: Vec<&[u8]> = exes.iter().map(Vec::as_slice).collect();
            let runs = oracle::run_linux_batch(&refs);
            for (&k, r) in chunk.iter().zip(runs) {
                cases[k].outcome.linux = Some(r);
                oracle::compare_linux(&mut cases[k].outcome);
            }
        }
    }
    // WebAssembly: one wasmtime process per batch.
    if engines.wasm {
        let with: Vec<usize> = (0..cases.len())
            .filter(|&k| cases[k].outcome.wasm_module.is_some())
            .collect();
        for chunk in with.chunks(400) {
            let modules: Vec<Vec<u8>> = chunk
                .iter()
                .map(|&k| cases[k].outcome.wasm_module.take().unwrap())
                .collect();
            let Some(runs) = oracle::run_wasm_batch(modules) else {
                break;
            };
            for (&k, r) in chunk.iter().zip(runs) {
                cases[k].outcome.wasm = Some(r);
                oracle::compare_wasm(&mut cases[k].outcome);
            }
        }
    }
    let mut sum = Summary {
        seeds: count,
        ..Summary::default()
    };
    for c in &cases {
        let text = c.prog.render();
        sum.lines += text.lines().count() as u64;
        sum.floats += u64::from(text.contains("__count_f"));
        sum.fixed += u64::from(text.contains("__count_q"));
        sum.repairs += c.repairs;
        sum.repaired_programs += u64::from(c.repairs > 0);
        let o = &c.outcome;
        if certain_only(o) {
            // A failure the checker finds certain (R100, LN-1487) that the
            // repair couldn't take out: both engines would stop there, so
            // nothing is compared, and nothing is wrong (LN-1505).
            sum.certain.push(c.seed);
        } else if !o.rejected.is_empty() {
            let mut codes: Vec<&str> = o.rejected.iter().map(|(c, _)| c.as_str()).collect();
            codes.dedup();
            sum.rejected.push((c.seed, codes.join(" ")));
        }
        if let Some(vm) = &o.vm {
            sum.ran += 1;
            match vm.code() {
                Some(code) => *sum.stops.entry(code).or_default() += 1,
                None => sum.finished += 1,
            }
        }
        if let Some(u) = &o.unsupported {
            let why: String = u
                .split('`')
                .enumerate()
                .map(|(k, part)| if k % 2 == 1 { "`x`" } else { part })
                .collect();
            sum.unsupported.entry(why).or_default().push(c.seed);
            // Kept, unreduced, for a look at what native code lacks.
            let dir = save_dir(c.seed);
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(dir.join("unsupported.lane"), c.prog.render());
            let _ = std::fs::write(dir.join(oracle::RECIPE_FILE), &c.prog.recipe);
            let _ = std::fs::write(dir.join(oracle::BAKERY_FILE), oracle::BAKERY);
        }
        if let Some(u) = &o.wasm_refused {
            let why: String = u
                .split('`')
                .enumerate()
                .map(|(k, part)| if k % 2 == 1 { "`x`" } else { part })
                .collect();
            sum.wasm_refused.entry(why).or_default().push(c.seed);
        }
        sum.wasm_runs += u64::from(o.wasm.is_some());
        sum.windows_runs += u64::from(o.windows.is_some());
        sum.linux_runs += u64::from(o.linux.is_some());
        if !o.mismatches.is_empty() {
            sum.mismatches.push((c.seed, o.mismatches.clone()));
        }
    }
    // Reduce and save every disagreement and each rejection.
    for c in &cases {
        if !c.outcome.mismatches.is_empty()
            || (!c.outcome.rejected.is_empty() && !certain_only(&c.outcome))
        {
            let report = reduce_and_save(c, reduce_time);
            eprintln!("{report}");
        }
    }
    sum.elapsed = began.elapsed();
    sum
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.replace('_', "").parse().ok())
        .unwrap_or(default)
}

/// 200 seeds on every engine (more with `LANE_FUZZ_SEEDS`): every
/// program checks cleanly, and every engine agrees.
#[test]
fn random_programs_agree_on_every_engine() {
    let count = env_u64("LANE_FUZZ_SEEDS", 200);
    let start = env_u64("LANE_FUZZ_START", 0);
    // `LANE_FUZZ_NATIVE=0` runs the VM and the audit only;
    // `LANE_FUZZ_REDUCE_SECS` bounds each reduction (0: save unreduced).
    let native = env_u64("LANE_FUZZ_NATIVE", 1) != 0;
    // `LANE_FUZZ_WASM=0` leaves WebAssembly out.
    let wasm = env_u64("LANE_FUZZ_WASM", 1) != 0;
    let engines = Engines {
        audit: true,
        windows: native,
        linux: native,
        wasm,
    };
    let reduce_time = Duration::from_secs(env_u64("LANE_FUZZ_REDUCE_SECS", 300));
    let sum = run(start, count, engines, reduce_time);
    eprintln!("{}", sum.show());
    // Every program that checks builds natively too (LN-980).
    assert!(
        sum.rejected.is_empty()
            && sum.mismatches.is_empty()
            && (!native || sum.unsupported.is_empty()),
        "{}\n(see target/lane-fuzz/)",
        sum.show()
    );
    // The programs do something: most run to their end, and some stop
    // at a run-time check.
    assert!(sum.finished * 4 >= sum.ran, "{}", sum.show());
    assert!(!sum.stops.is_empty(), "{}", sum.show());
}

/// Some programs pass, store or return a bit-pattern literal where a bit
/// pattern of some width is held (LN-1180).
#[test]
fn the_generator_writes_bit_literals() {
    let with = (0..200)
        .map(|s| Gen::program(s).render())
        .filter(|t| t.contains("(0x1") || t.contains(", 0x1") || t.contains(":= 0x1;"))
        .count();
    assert!(with >= 5, "{with}");
}

/// Some programs compute with 128-bit whole numbers (LN-1403): constants
/// beyond 64 bits, a variable of the full 128-bit range, and a narrowing
/// into 64 bits.
#[test]
fn the_generator_writes_128_bit_numbers() {
    // Every program of the generator checks and agrees on every engine
    // (`random_programs_agree_on_every_engine`); here, enough of them hold
    // a 128-bit context.
    let with = (0..300)
        .map(|s| Gen::program(s).render())
        .filter(|t| t.contains("170_141_183_460_469_231_731_687_303_715_884_105_727__count_i"))
        .count();
    assert!(with >= 5, "{with}");
}

/// Some programs name a view with a constant (LN-1103), some of them
/// views the block writes to later, which are copied, and some it
/// doesn't, which are read in place.
/// LN-2600: named indices are written in any order, and a dimension a
/// view keeps whole is left out wherever it stands.
#[test]
fn the_generator_writes_named_indices_in_any_order() {
    let (mut turned, mut column) = (0, 0);
    for seed in 0..400 {
        let text = Gen::program(seed).render();
        turned += text.matches("][row: ").count();
        column += text
            .match_indices("[col: ")
            .filter(|(at, _)| !text[..*at].ends_with(']'))
            .count();
    }
    assert!(turned > 0, "no index names `col` before `row`");
    assert!(column > 0, "no index leaves `row` out before `col`");
}

#[test]
fn the_generator_writes_held_views() {
    // The conditions are random, as in `oracle::evaluate` (L0728).
    crate::ranges::allow_constant_conditions_here(true);
    let (mut copied, mut in_place) = (0, 0);
    for seed in 0..600 {
        let g = Gen::program(seed);
        let text = g.render();
        if !text.contains("constant H") {
            continue;
        }
        let recipes = [crate::Recipe {
            file: oracle::RECIPE_FILE.into(),
            source: g.recipe.clone(),
        }];
        let (program, diags) = crate::front_end_with(&text, &recipes);
        if diags
            .iter()
            .any(|d| d.severity == crate::diag::Severity::Error)
        {
            continue;
        }
        for op in &crate::ir::lower(&program).code {
            match op {
                crate::ir::Op::DeclareView(_, Some(_)) => copied += 1,
                crate::ir::Op::DeclareView(_, None) => in_place += 1,
                _ => {}
            }
        }
    }
    assert!(copied >= 2 && in_place >= 10, "{copied} {in_place}");
}

#[test]
fn the_generator_is_deterministic() {
    for seed in [0, 1, 77, 12_345] {
        let a = Gen::program(seed);
        let b = Gen::program(seed);
        assert_eq!(a.render(), b.render());
        assert_eq!(a.recipe, b.recipe);
    }
    assert_ne!(Gen::program(1).render(), Gen::program(2).render());
}

/// Some programs have a record with a bit encoding (LN-207), and send its
/// values through `encoded` and `decoded`, in all four byte orders and
/// numberings.
#[test]
fn the_generator_writes_bit_encodings() {
    let progs: Vec<Prog> = (0..200).map(Gen::program).collect();
    let with = |text: &str| {
        progs
            .iter()
            .filter(|p| p.render().contains(text) || p.recipe.contains(text))
            .count()
    };
    assert!(
        with("decoded(encoded(") >= 5,
        "{}",
        with("decoded(encoded(")
    );
    assert!(
        with("to_count(encoded(") >= 2,
        "{}",
        with("to_count(encoded(")
    );
    for pair in [
        "LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_LEAST",
        "LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_MOST",
        "MOST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_LEAST",
        "MOST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_MOST",
        "TWOS_COMPLEMENT__SIGNEDNESS",
        " offset ",
        "unused := ",
    ] {
        assert!(with(pair) >= 3, "{pair}: {}", with(pair));
    }
}

/// Some programs have nullable choices (LN-980): dispatched on with
/// `null` and `not null`, and, where known present, on their members.
#[test]
fn the_generator_writes_nullable_choices() {
    let progs: Vec<String> = (0..300).map(|s| Gen::program(s).render()).collect();
    let count = |members: bool| {
        progs
            .iter()
            .filter(|text| {
                let lines: Vec<&str> = text.lines().collect();
                lines.windows(2).any(|w| {
                    let on_nullable = w[0].contains(" on ") && w[0].ends_with("_n {");
                    let null_arm = w[1].trim_start().starts_with("null")
                        || w[1].trim_start().starts_with("not null");
                    on_nullable && (members != null_arm)
                })
            })
            .count()
    };
    assert!(count(false) >= 10, "{}", count(false));
    assert!(count(true) >= 3, "{}", count(true));
}

/// Some programs have bounded recursion (R5, LN-065): a recursive
/// function, a recursive procedure, or two functions that call each
/// other, called from the routines after them.
#[test]
fn the_generator_writes_bounded_recursion() {
    let progs: Vec<Prog> = (0..200).map(Gen::program).collect();
    let recursive = |p: &Prog| -> Vec<String> {
        p.routines
            .iter()
            .filter(|r| !r.proofs.is_empty())
            .map(|r| r.name.clone())
            .collect()
    };
    let with = progs.iter().filter(|p| !recursive(p).is_empty()).count();
    let mutual = progs.iter().filter(|p| recursive(p).len() == 2).count();
    let procedures = progs
        .iter()
        .filter(|p| recursive(p).iter().any(|n| n.starts_with('q')))
        .count();
    // Called from outside its cycle, so it runs.
    let called = progs
        .iter()
        .filter(|p| {
            let names = recursive(p);
            p.routines.iter().filter(|r| r.proofs.is_empty()).any(|r| {
                let mut text = String::new();
                let one = Prog {
                    routines: vec![r.clone()],
                    consts: Vec::new(),
                    ..(*p).clone()
                };
                text.push_str(&one.render());
                names.iter().any(|n| text.contains(&format!("{n}(")))
            })
        })
        .count();
    assert!(with >= 40, "{with}");
    assert!(mutual >= 5, "{mutual}");
    assert!(procedures >= 5, "{procedures}");
    assert!(called * 2 >= with, "{called} of {with}");
}

/// The reducer keeps what the predicate needs and drops the rest.
#[test]
fn the_reducer_shrinks_a_program() {
    let checks = |p: &Prog, recipe: &str| {
        p.render().contains(" rem ")
            && oracle::evaluate(
                &p.render(),
                recipe,
                Engines {
                    audit: false,
                    windows: false,
                    linux: false,
                    wasm: false,
                },
            )
            .rejected
            .is_empty()
    };
    // One that checks as generated, with no store repaired.
    let prog = (0..50)
        .map(Gen::program)
        .find(|p| p.render().lines().count() > 40 && checks(p, &p.recipe))
        .expect("a program with `rem`");
    let recipe = prog.recipe.clone();
    let mut still = |p: &Prog| checks(p, &recipe);
    assert!(still(&prog));
    // The reduction ends when no candidate is smaller; the time is only a
    // backstop, far above what a loaded machine takes (LN-2304).
    let (small, _) = reduce::reduce(prog.clone(), &mut still, Duration::from_secs(600));
    assert!(still(&small));
    assert!(
        small.render().lines().count() * 3 < prog.render().lines().count(),
        "{}",
        small.render()
    );
}
