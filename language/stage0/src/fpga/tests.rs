//! The FPGA target's tests: refusals, and differential tests that run
//! each function on the VM (the reference, as `lane run` does) and as
//! the circuit Yosys synthesizes from the Verilog, gate by gate
//! (`blif.rs`), and compare every answer and every fault.
//!
//! Yosys is found as `$LANE_YOSYS`, `yosys` or `yowasp-yosys` on the
//! path, or YoWASP's Python script (`pip install --user yowasp-yosys`);
//! without it the differential tests say so once and pass, as the Linux
//! runs of `native/differential.rs` do without WSL.

use std::path::PathBuf;
use std::sync::OnceLock;

use super::blif::Sim;
use super::graph::Kind;
use super::*;
use crate::types::Type;
use crate::Recipe;

fn front(src: &str, recipes: &[Recipe]) -> crate::ast::Program {
    let (program, diags) = crate::front_end_with(src, recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors: {errors:#?}");
    program
}

fn recipes(recipe: Option<&str>) -> Vec<Recipe> {
    recipe
        .map(|r| Recipe {
            file: "fpga.recipe".to_string(),
            source: r.to_string(),
        })
        .into_iter()
        .collect()
}

fn design(src: &str, recipe: Option<&str>, top: &str) -> Result<Design, Refusal> {
    let program = front(src, &recipes(recipe));
    let lowered = crate::ir::lower(&program);
    synthesize(&lowered, top, "test.lane")
}

fn proven_design(src: &str, top: &str) -> Result<Design, Refusal> {
    let program = crate::native::proven_program(&front(src, &[]));
    let lowered = crate::ir::lower(&program);
    let d = synthesize(&lowered, top, "test.lane")?;
    proven_check(&lowered, top, &d)?;
    Ok(d)
}

/// Yosys, if it can be found and runs.
fn yosys() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Ok(p) = std::env::var("LANE_YOSYS") {
                candidates.push(PathBuf::from(p));
            }
            candidates.push(PathBuf::from("yosys"));
            candidates.push(PathBuf::from("yowasp-yosys"));
            if let Ok(appdata) = std::env::var("APPDATA") {
                if let Ok(entries) = std::fs::read_dir(PathBuf::from(appdata).join("Python")) {
                    for e in entries.flatten() {
                        candidates.push(e.path().join("Scripts").join("yowasp-yosys.exe"));
                    }
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                candidates.push(PathBuf::from(home).join(".local/bin/yowasp-yosys"));
            }
            let found = candidates.into_iter().find(|c| {
                std::process::Command::new(c)
                    .arg("-V")
                    .output()
                    .is_ok_and(|o| o.status.success())
            });
            if found.is_none() {
                eprintln!(
                    "note: Yosys is not available (pip install --user yowasp-yosys, or set LANE_YOSYS), so the FPGA designs are generated but not simulated"
                );
            }
            found
        })
        .clone()
}

/// A fresh directory, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("lane-fpga-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs a Yosys script on the design's Verilog in a fresh directory;
/// gives the directory and Yosys's output.
fn run_yosys(name: &str, verilog: &str, script: &str) -> Option<(Dir, String)> {
    let y = yosys()?;
    let dir = Dir::new(name);
    std::fs::write(dir.0.join("design.v"), verilog).unwrap();
    let out = std::process::Command::new(y)
        .args(["-q", "-p", script])
        .current_dir(&dir.0)
        .output()
        .expect("yosys runs");
    let text =
        String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "yosys failed on:\n{verilog}\n{text}");
    Some((dir, text))
}

/// The design synthesized and read back as gates.
fn netlist(name: &str, d: &Design) -> Option<Sim> {
    let v = d.verilog();
    let script = format!(
        "read_verilog design.v; hierarchy -check -top {top}; synth -flatten -noabc -top {top}; dffunmap; opt_clean; write_blif design.blif",
        top = d.top
    );
    let (dir, _) = run_yosys(name, &v, &script)?;
    let text = std::fs::read_to_string(dir.0.join("design.blif")).unwrap();
    Some(Sim::parse(&text).unwrap_or_else(|e| panic!("{e}\n{v}")))
}

fn port_width(kind: Kind) -> (u32, bool) {
    match kind {
        Kind::Flag => (1, false),
        Kind::Num(lo, hi) if lo >= 0 => (graph::unsigned_width(hi), false),
        k => (k.width(), true),
    }
}

/// The circuit's answer for one set of inputs: (result, fault, cycles).
fn on_hardware(sim: &mut Sim, d: &Design, args: &[i128]) -> (i128, bool, u32) {
    let (w, signed) = port_width(d.output.kind);
    let fault = |sim: &Sim| sim.has("fault__flag") && sim.get("fault__flag", 1, false) == 1;
    if !d.sequential() {
        for (p, a) in d.inputs.iter().zip(args) {
            sim.set(&p.name, port_width(p.kind).0, *a);
        }
        sim.eval();
        return (sim.get(&d.output.name, w, signed), fault(sim), 0);
    }
    sim.set("reset__flag", 1, 1);
    sim.set("start__flag", 1, 0);
    sim.clock();
    sim.set("reset__flag", 1, 0);
    for (p, a) in d.inputs.iter().zip(args) {
        sim.set(&p.name, port_width(p.kind).0, *a);
    }
    sim.set("start__flag", 1, 1);
    sim.clock();
    sim.set("start__flag", 1, 0);
    // The inputs are read only with `start__flag`: change them now.
    for p in &d.inputs {
        sim.set(&p.name, port_width(p.kind).0, 0);
    }
    let mut cycles = 1;
    while sim.get("done__flag", 1, false) == 0 {
        assert!(cycles < 200_000, "`{}` never finished", d.top);
        sim.clock();
        cycles += 1;
    }
    (sim.get(&d.output.name, w, signed), fault(sim), cycles)
}

/// A test function: its source, and the delta 1/N of each fixed-point
/// parameter and of the result (0: not fixed point).
struct Case<'a> {
    name: &'a str,
    src: &'a str,
    recipe: Option<&'a str>,
    top: &'a str,
    dens: &'a [u64],
    result_den: u64,
}

/// Digits grouped by threes as a Lane literal wants them (four or more
/// digits only): the whole part from the right, the fraction from the
/// left.
fn grouped(decimal: &str) -> String {
    let (sign, rest) = match decimal.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", decimal),
    };
    let (whole, frac) = match rest.split_once('.') {
        Some((w, f)) => (w, Some(f)),
        None => (rest, None),
    };
    let group = |s: &str, from_left: bool| -> String {
        if s.len() < 4 {
            return s.to_string();
        }
        let chars: Vec<char> = s.chars().collect();
        let mut out = String::new();
        for (k, c) in chars.iter().enumerate() {
            let boundary = if from_left {
                k > 0 && k % 3 == 0
            } else {
                k > 0 && (chars.len() - k) % 3 == 0
            };
            if boundary {
                out.push('_');
            }
            out.push(*c);
        }
        out
    };
    let mut text = format!("{sign}{}", group(whole, false));
    if let Some(f) = frac {
        text.push('.');
        text.push_str(&group(f, true));
    }
    text
}

/// What a value is written as in Lane (an argument) or shown as (a
/// result in a hole).
fn lane_text(prog: &crate::ir::Program, ty: &Type, unit: &str, den: u64, v: i128) -> String {
    match ty {
        Type::Flag => (v != 0).to_string(),
        Type::Choice(name) => {
            let (_, members) = prog.choices.iter().find(|(n, _)| n.norm == **name).unwrap();
            members[v as usize].text.clone()
        }
        Type::Bits(w) => format!("0x{v:0width$X}", width = usize::from(*w / 4)),
        _ if den > 0 => format!("{}__{unit}", grouped(&crate::fixed::show(v, den))),
        _ => format!("{}__{unit}", grouped(&v.to_string())),
    }
}

fn shown(prog: &crate::ir::Program, ty: &Type, den: u64, v: i128) -> String {
    match ty {
        Type::Flag | Type::Choice(_) => lane_text(prog, ty, "", 0, v),
        Type::Bits(_) => v.to_string(),
        _ if den > 0 => crate::fixed::show(v, den),
        _ => v.to_string(),
    }
}

/// The program that calls the function on each set of arguments and
/// writes each result on a line.
fn caller(c: &Case, prog: &crate::ir::Program, vectors: &[Vec<i128>]) -> String {
    let f = &prog.funcs[prog.func_index[&c.top.to_ascii_lowercase()] as usize];
    let mut body = String::new();
    let mut calls = String::new();
    for (k, args) in vectors.iter().enumerate() {
        let mut names = Vec::new();
        for (j, a) in args.iter().enumerate() {
            let info = &f.locals[j];
            let unit = info.name.text.rsplit("__").next().unwrap().to_string();
            let den = c.dens.get(j).copied().unwrap_or(0);
            match &info.ty {
                Type::Flag | Type::Choice(_) => names.push(lane_text(prog, &info.ty, "", 0, *a)),
                _ => {
                    let name = format!("ARG{k}_{j}__{}", unit.to_ascii_uppercase());
                    let delta = if den > 0 {
                        format!(" delta 1/{}", grouped(&den.to_string()))
                    } else {
                        String::new()
                    };
                    body.push_str(&format!(
                        "    constant {name}{delta} := {};\n",
                        lane_text(prog, &info.ty, &unit, den, *a)
                    ));
                    names.push(name);
                }
            }
        }
        let call = format!("{}({})", c.top, names.join(", "));
        // A bit pattern has no plain form in a hole: its value does.
        // Neither has a flag or a choice: an `if` or an `on` writes it.
        match &f.ty {
            Type::Bits(_) => {
                calls.push_str(&format!("    write_output(\"{{to_count({call})}}\\n\");\n"));
            }
            Type::Flag => calls.push_str(&format!(
                "    start context_r{k} if {call} {{\n        write_output(\"true\\n\");\n        leave context_r{k};\n    }} else {{\n        write_output(\"false\\n\");\n        leave context_r{k};\n    }} end context_r{k};\n"
            )),
            Type::Choice(name) => {
                let (_, members) = prog.choices.iter().find(|(n, _)| n.norm == **name).unwrap();
                calls.push_str(&format!("    start context_r{k} on {call} {{\n"));
                for m in members {
                    calls.push_str(&format!(
                        "        {0} {{\n            write_output(\"{0}\\n\");\n            leave context_r{k};\n        }}\n",
                        m.text
                    ));
                }
                calls.push_str(&format!("    }} end context_r{k};\n"));
            }
            _ => calls.push_str(&format!("    write_output(\"{{{call}}}\\n\");\n")),
        }
    }
    format!(
        "{}\nprocedure check_all(void) {{\n{body}{calls}    return;\n}} end check_all;\n",
        c.src
    )
}

/// The VM's lines for the vectors, or the error code it stopped with.
fn on_vm(
    c: &Case,
    prog: &crate::ir::Program,
    vectors: &[Vec<i128>],
) -> Result<Vec<String>, String> {
    let src = caller(c, prog, vectors);
    let (program, diags) = crate::front_end_with(&src, &recipes(c.recipe));
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "check errors in\n{src}\n{errors:#?}");
    let mut out = Vec::new();
    match crate::run_checked(program, diags, "check_all", std::env::temp_dir(), &mut out) {
        Ok(_) => Ok(String::from_utf8(out)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()),
        Err(d) => Err(d.first().map(|d| d.code.to_string()).unwrap_or_default()),
    }
}

/// Some values of a port: its ends, 0, and others spread between.
fn samples(kind: Kind, seed: &mut u64) -> Vec<i128> {
    let (lo, hi) = kind.bounds();
    let mut v = vec![lo, hi];
    if lo < 0 && hi > 0 {
        v.push(0);
    }
    if hi > lo {
        v.push(lo + 1);
        v.push(hi - 1);
    }
    for _ in 0..4 {
        *seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let span = (hi - lo) as u128 + 1;
        v.push(lo + ((u128::from(*seed >> 11)) % span) as i128);
    }
    v.sort();
    v.dedup();
    v
}

/// Every combination of samples, at most `limit` of them (spread).
fn vectors(d: &Design, limit: usize) -> Vec<Vec<i128>> {
    let mut seed = 0x1a2b_3c4d_u64;
    let per: Vec<Vec<i128>> = d
        .inputs
        .iter()
        .map(|p| samples(p.kind, &mut seed))
        .collect();
    let mut all: Vec<Vec<i128>> = vec![vec![]];
    for vals in &per {
        let mut next = Vec::new();
        for a in &all {
            for v in vals {
                let mut b = a.clone();
                b.push(*v);
                next.push(b);
            }
        }
        all = next;
    }
    if all.len() > limit {
        let step = all.len() as f64 / limit as f64;
        all = (0..limit)
            .map(|k| all[(k as f64 * step) as usize].clone())
            .collect();
    }
    all
}

/// Runs the case on the VM and as gates, on the given vectors, and
/// compares. Gives the number of vectors compared, or `None` without
/// Yosys.
fn compare_on(c: &Case, vecs: &[Vec<i128>]) -> Option<usize> {
    let rs = recipes(c.recipe);
    let program = front(c.src, &rs);
    let lowered = crate::ir::lower(&program);
    let d = synthesize(&lowered, c.top, "test.lane").unwrap_or_else(|r| panic!("{r:?}"));
    let mut sim = netlist(c.name, &d)?;
    let f = &lowered.funcs[lowered.func_index[&c.top.to_ascii_lowercase()] as usize];
    let mut good = Vec::new();
    let mut good_hw = Vec::new();
    for args in vecs {
        let (r, fault, _) = on_hardware(&mut sim, &d, args);
        if fault {
            // The VM must stop on this one too.
            let vm = on_vm(c, &lowered, std::slice::from_ref(args));
            assert!(
                vm.is_err(),
                "`{}`{args:?}: the hardware raised fault__flag but the VM gave {vm:?}\n{}",
                c.top,
                d.verilog()
            );
        } else {
            good.push(args.clone());
            good_hw.push(shown(&lowered, &f.ty, c.result_den, r));
        }
    }
    let vm = on_vm(c, &lowered, &good).unwrap_or_else(|code| {
        // Find the one the hardware let through.
        for args in &good {
            if let Err(code) = on_vm(c, &lowered, std::slice::from_ref(args)) {
                panic!(
                    "`{}`{args:?}: the VM stopped with {code} but the hardware raised no fault\n{}",
                    c.top,
                    d.verilog()
                );
            }
        }
        panic!("the VM stopped with {code}")
    });
    for (k, args) in good.iter().enumerate() {
        assert_eq!(
            vm[k],
            good_hw[k],
            "`{}`{args:?}: the VM gave {} and the hardware {}\n{}",
            c.top,
            vm[k],
            good_hw[k],
            d.verilog()
        );
    }
    Some(vecs.len())
}

fn compare(c: &Case) -> Option<usize> {
    let rs = recipes(c.recipe);
    let program = front(c.src, &rs);
    let lowered = crate::ir::lower(&program);
    let d = synthesize(&lowered, c.top, "test.lane").unwrap_or_else(|r| panic!("{r:?}"));
    let vecs = vectors(&d, 120);
    compare_on(c, &vecs)
}

const UNITS: &str =
    "unit metres;\nunit seconds;\nunit metres_per_second is metres / seconds;\nunit volts;\n";

#[test]
fn a_function_with_no_loop_is_combinational_at_exact_widths() {
    let src = "function mixed__count_i(a__count_i range 0 .. 99__count_i, b__count_i range 1__count_i .. 99__count_i)
        range -1_000__count_i .. 10_000__count_i {
    constant SUM__COUNT_I := a__count_i + b__count_i + 1__count_i;
    return (a__count_i * b__count_i) - SUM__COUNT_I if a__count_i > b__count_i;
    start context_k if a__count_i == 3__count_i {
        return SUM__COUNT_I;
    } else if b__count_i < 10__count_i {
        return (a__count_i / b__count_i).round_toward_zero();
    } else {
        return a__count_i rem b__count_i;
    } end context_k;
} end mixed__count_i;
";
    let d = design(src, None, "mixed__count_i").unwrap();
    assert!(!d.sequential());
    let v = d.verilog();
    // `range 0 .. 99` is 7 bits at the port; the result's range is signed.
    assert!(v.contains("input wire [6:0] a__count_i"), "{v}");
    assert!(
        v.contains("output wire signed [14:0] mixed__count_i"),
        "{v}"
    );
    // Every check is proved away: no fault output.
    assert!(!v.contains("fault__flag"), "{v}");
    compare(&Case {
        name: "mixed",
        src,
        recipe: None,
        top: "mixed__count_i",
        dens: &[],
        result_den: 0,
    });
}

#[test]
fn signed_ranges_rounding_and_built_ins_agree_with_the_vm() {
    let src = "function rounded__count_i(a__count_i range -50__count_i .. 50__count_i, b__count_i range -7__count_i .. 7__count_i,
        m__count_i range 0 .. 4__count_i)
        range -100__count_i .. 100__count_i {
    return 0 if b__count_i == 0;
    start context_m if m__count_i == 0 {
        return (a__count_i / b__count_i).round_toward_negative();
    } else if m__count_i == 1__count_i {
        return (a__count_i / b__count_i).round_nearest_even();
    } else if m__count_i == 2__count_i {
        return a__count_i mod b__count_i;
    } else if m__count_i == 3__count_i {
        return (a__count_i / 4__count_i).round_nearest_even() + (a__count_i / 8__count_i).round_toward_positive();
    } else {
        return maximum(absolute_value(a__count_i) - minimum(b__count_i, 3__count_i), -a__count_i);
    } end context_m;
} end rounded__count_i;
";
    compare(&Case {
        name: "rounding",
        src,
        recipe: None,
        top: "rounded__count_i",
        dens: &[],
        result_den: 0,
    });
    let mut vecs = Vec::new();
    for a in [
        -50, -13, -9, -8, -6, -5, -4, -3, -2, -1, 0, 1, 2, 3, 5, 6, 7, 12, 50,
    ] {
        for b in [-7, -3, -2, -1, 1, 2, 3, 7] {
            for m in 0..5 {
                vecs.push(vec![a, b, m]);
            }
        }
    }
    compare_on(
        &Case {
            name: "rounding_all",
            src,
            recipe: None,
            top: "rounded__count_i",
            dens: &[],
            result_den: 0,
        },
        &vecs,
    );
}

#[test]
fn fixed_point_products_round_once_where_stored() {
    let src = "constant DT__SECONDS_Q delta 0.01 := 0.25__seconds_q;

function stepped__metres_q(at__metres_q range 0.0 .. 1_000.0__metres_q delta 0.01,
        v__metres_per_second_q range -100.0__metres_per_second_q .. 100.0__metres_per_second_q delta 0.001)
        range -100.0__metres_q .. 1_100.0__metres_q delta 0.01 {
    constant MOVED__METRES_Q delta 0.01 := (v__metres_per_second_q * DT__SECONDS_Q).round_nearest_even();
    return at__metres_q + MOVED__METRES_Q;
} end stepped__metres_q;
";
    let c = Case {
        name: "fixed",
        src,
        recipe: Some(UNITS),
        top: "stepped__metres_q",
        dens: &[100, 1000],
        result_den: 100,
    };
    compare(&c);
    // Ties: 0.25 s times 0.002 m/s is 0.0005 m, which rounds to even.
    let mut vecs = Vec::new();
    for at in [0, 1, 99_999, 100_000] {
        for v in [-100_000, -2, -6, 2, 6, 10, 14, 18, 99_999, 100_000] {
            vecs.push(vec![at, v]);
        }
    }
    compare_on(&c, &vecs);
}

#[test]
fn binary_fixed_point_rescales_with_a_shift() {
    let src = "function halved__volts_q(x__volts_q range -8.0__volts_q .. 8.0__volts_q delta 1/256)
        range -8.0__volts_q .. 8.0__volts_q delta 1/16 {
    return x__volts_q.round_nearest_even();
} end halved__volts_q;
";
    let d = design(src, Some(UNITS), "halved__volts_q").unwrap();
    // 1/256 to 1/16 divides by 16: a shift, no divider.
    assert!(!d.verilog().contains(" / "), "{}", d.verilog());
    let c = Case {
        name: "binary_fixed",
        src,
        recipe: Some(UNITS),
        top: "halved__volts_q",
        dens: &[256],
        result_den: 16,
    };
    compare(&c);
    let vecs: Vec<Vec<i128>> = (-40..=40).map(|k| vec![k]).collect();
    compare_on(&c, &vecs);
}

#[test]
fn choices_and_calls_become_multiplexers() {
    let recipe = "ordered choice gear {\n    PARK__GEAR,\n    DRIVE__GEAR,\n    SPORT__GEAR,\n}\n";
    let src = "function limit__count_i(g__gear) range 0 .. 200__count_i {
    start context_g on g__gear {
        PARK__GEAR {
            return 0;
        }
        DRIVE__GEAR {
            return 120__count_i;
        }
        SPORT__GEAR {
            return 200__count_i;
        }
    } end context_g;
} end limit__count_i;

function capped__count_i(speed__count_i range 0 .. 250__count_i, g__gear, boost__flag) range 0 .. 250__count_i {
    constant CAP__COUNT_I := limit__count_i(g__gear);
    return speed__count_i if boost__flag and (g__gear == SPORT__GEAR);
    return minimum(speed__count_i, CAP__COUNT_I);
} end capped__count_i;

function next__gear(g__gear, up__flag) {
    return maximum(g__gear, DRIVE__GEAR) if up__flag;
    return PARK__GEAR;
} end next__gear;
";
    compare(&Case {
        name: "choices",
        src,
        recipe: Some(recipe),
        top: "capped__count_i",
        dens: &[],
        result_den: 0,
    });
    compare(&Case {
        name: "choice_result",
        src,
        recipe: Some(recipe),
        top: "next__gear",
        dens: &[],
        result_den: 0,
    });
}

#[test]
fn a_loop_becomes_a_state_machine_with_a_handshake() {
    let src =
        "function summed__count_i(n__count_i range 0 .. 20__count_i) range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    variable i__count_i range 0 .. 21__count_i := 0;
    start loop_add if i__count_i < n__count_i {
        -- decreases n__count_i - i__count_i;
        total__count_i := total__count_i + i__count_i;
        i__count_i := i__count_i + 1__count_i;
        restart loop_add;
    } end loop_add;
    return total__count_i;
} end summed__count_i;
";
    let d = design(src, None, "summed__count_i").unwrap();
    assert!(d.sequential());
    let v = d.verilog();
    assert!(v.contains("input wire start__flag"), "{v}");
    assert!(v.contains("output reg done__flag"), "{v}");
    let c = Case {
        name: "summed",
        src,
        recipe: None,
        top: "summed__count_i",
        dens: &[],
        result_den: 0,
    };
    let vecs: Vec<Vec<i128>> = (0..=20).map(|k| vec![k]).collect();
    compare_on(&c, &vecs);
    // One clock cycle a pass: n passes and the test that ends the loop.
    if let Some(mut sim) = netlist("summed_cycles", &d) {
        assert_eq!(on_hardware(&mut sim, &d, &[5]).2, 7);
    }
}

#[test]
fn euclid_with_decreases_and_a_called_loop() {
    let src = "function gcd__count_i(a__count_i range 1__count_i .. 63__count_i, b__count_i range 1__count_i .. 63__count_i)
        range 1__count_i .. 63__count_i {
    variable x__count_i range 0 .. 63__count_i := a__count_i;
    variable y__count_i range 0 .. 63__count_i := b__count_i;
    start loop_euclid if y__count_i > 0 {
        -- decreases y__count_i;
        constant R__COUNT_I := x__count_i rem y__count_i;
        x__count_i := y__count_i;
        y__count_i := R__COUNT_I;
        restart loop_euclid;
    } end loop_euclid;
    return maximum(x__count_i, 1__count_i);
} end gcd__count_i;

function lcm_part__count_i(a__count_i range 1__count_i .. 63__count_i, b__count_i range 1__count_i .. 63__count_i)
        range 0 .. 3_969__count_i {
    return 1__count_i + ((a__count_i * b__count_i) / gcd__count_i(a__count_i, b__count_i)).round_toward_zero() - 1__count_i;
} end lcm_part__count_i;
";
    compare(&Case {
        name: "gcd",
        src,
        recipe: None,
        top: "gcd__count_i",
        dens: &[],
        result_den: 0,
    });
    // The call's loop runs in the caller's machine, with the caller's
    // pending values (`1 + a * b`) held in registers meanwhile.
    compare(&Case {
        name: "lcm",
        src,
        recipe: None,
        top: "lcm_part__count_i",
        dens: &[],
        result_den: 0,
    });
}

#[test]
fn counted_and_for_each_loops_over_register_files() {
    let src = "constant WEIGHTS__COUNT_I := {
    3__count_i,
    1__count_i,
    4__count_i,
    1__count_i,
    5__count_i,
};

function weighted__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 10_000__count_i {
    variable total__count_i range 0 .. 10_000__count_i := 0;
    start loop_w for w__count_i in WEIGHTS__COUNT_I {
        total__count_i := total__count_i + (w__count_i * x__count_i);
        restart loop_w;
    } end loop_w;
    return total__count_i;
} end weighted__count_i;

function histogram__count_i(seed__count_i range 0 .. 15__count_i, pick__count_i range 0 .. 3__count_i)
        range 0 .. 8__count_i {
    variable bins__count_i[4__count_i] range 0 .. 8__count_i := { all := 0 };
    variable v__count_i range 0 .. 15__count_i := seed__count_i;
    start loop_fill if loop_fill.restarts() < 8__count_i {
        bins__count_i[first + (v__count_i rem 4__count_i)] := bins__count_i[first + (v__count_i rem 4__count_i)] + 1__count_i;
        v__count_i := ((v__count_i * 5__count_i) + 3__count_i) rem 16__count_i;
        restart loop_fill;
    } end loop_fill;
    return bins__count_i[first + pick__count_i];
} end histogram__count_i;
";
    compare(&Case {
        name: "weighted",
        src,
        recipe: None,
        top: "weighted__count_i",
        dens: &[],
        result_den: 0,
    });
    let c = Case {
        name: "histogram",
        src,
        recipe: None,
        top: "histogram__count_i",
        dens: &[],
        result_den: 0,
    };
    let mut vecs = Vec::new();
    for s in 0..16 {
        for p in 0..4 {
            vecs.push(vec![s, p]);
        }
    }
    compare_on(&c, &vecs);
}

#[test]
fn kept_checks_raise_fault_where_the_vm_stops() {
    let src = "function shared__count_i(total__count_i range 0 .. 1_000__count_i, parts__count_i range 0 .. 10__count_i)
        range 0 .. 100__count_i {
    variable share__count_i range 0 .. 100__count_i := 0;
    share__count_i := (total__count_i / parts__count_i).round_toward_zero();
    return share__count_i;
} end shared__count_i;
";
    let d = design(src, None, "shared__count_i").unwrap();
    // A division by zero and a share above 100 are both possible.
    assert_eq!(d.checks().len(), 2, "{:?}", d.checks());
    assert!(d.verilog().contains("output wire fault__flag"));
    let c = Case {
        name: "faults",
        src,
        recipe: None,
        top: "shared__count_i",
        dens: &[],
        result_den: 0,
    };
    let vecs = vec![
        vec![100, 0],
        vec![100, 1],
        vec![1000, 1],
        vec![1000, 10],
        vec![999, 7],
        vec![0, 0],
        vec![0, 3],
    ];
    compare_on(&c, &vecs);
    if let Some(mut sim) = netlist("faults_direct", &d) {
        assert_eq!(on_hardware(&mut sim, &d, &[100, 0]), (0, true, 0));
        assert_eq!(on_hardware(&mut sim, &d, &[1000, 10]), (100, false, 0));
    }
}

#[test]
fn a_fault_in_a_loop_stops_the_machine() {
    let src = "function stepped__count_i(n__count_i range 0 .. 10__count_i, d__count_i range 0 .. 3__count_i)
        range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_s if loop_s.restarts() < n__count_i {
        total__count_i := total__count_i + (100__count_i / d__count_i).round_toward_zero();
        restart loop_s;
    } end loop_s;
    return total__count_i;
} end stepped__count_i;
";
    let c = Case {
        name: "loop_fault",
        src,
        recipe: None,
        top: "stepped__count_i",
        dens: &[],
        result_den: 0,
    };
    let mut vecs = Vec::new();
    for n in [0, 1, 5, 10] {
        for d in 0..4 {
            vecs.push(vec![n, d]);
        }
    }
    compare_on(&c, &vecs);
}

#[test]
fn bit_patterns_wrap_shift_and_mask() {
    let src = "function mixed__bits8(a__bits8, b__bits8) {
    constant SUM__BITS8 := a__bits8 +% b__bits8;
    constant TURNED__BITS8 := SUM__BITS8 <<% 3__count_i;
    return (TURNED__BITS8 xor (b__bits8 >> 2__count_i)) and (not a__bits8);
} end mixed__bits8;
";
    let c = Case {
        name: "bits",
        src,
        recipe: None,
        top: "mixed__bits8",
        dens: &[],
        result_den: 0,
    };
    let d = design(src, None, "mixed__bits8").unwrap();
    let _ = d;
    let mut vecs = Vec::new();
    for a in [0, 1, 0x0f, 0x80, 0xa5, 0xff] {
        for b in [0, 3, 0x7f, 0x80, 0xfe, 0xff] {
            vecs.push(vec![a, b]);
        }
    }
    compare_on(&c, &vecs);
}

#[test]
fn the_netlist_synthesizes_for_an_fpga() {
    // Yosys's generic synthesis and, where its library is there, iCE40.
    let src =
        "function summed__count_i(n__count_i range 0 .. 20__count_i) range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_add if loop_add.restarts() < n__count_i {
        total__count_i := total__count_i + loop_add.restarts();
        restart loop_add;
    } end loop_add;
    return total__count_i;
} end summed__count_i;
";
    let d = design(src, None, "summed__count_i").unwrap();
    let script = "read_verilog design.v; synth_ice40 -top summed__count_i; tee -o stat.txt stat";
    if let Some((dir, _)) = run_yosys("ice40", &d.verilog(), script) {
        let text = std::fs::read_to_string(dir.0.join("stat.txt")).unwrap();
        assert!(text.contains("SB_LUT4"), "{text}");
        assert!(text.contains("SB_DFF"), "{text}");
    }
}

// Refusals.

fn refusal(src: &str, recipe: Option<&str>, top: &str) -> Refusal {
    match design(src, recipe, top) {
        Ok(_) => panic!("`{top}` was synthesized"),
        Err(r) => r,
    }
}

#[test]
fn a_float_is_refused_l1200() {
    let src = "function half__volts_f(x__volts_f) {
    return x__volts_f * 0.5__count_f;
} end half__volts_f;

function rounded__volts_i(x__volts_q range 0.0 .. 10.0__volts_q delta 0.01) range 0 .. 100__volts_i {
    constant F__VOLTS_F := to_float(x__volts_q);
    return F__VOLTS_F.round_nearest_even();
} end rounded__volts_i;
";
    let r = refusal(src, Some(UNITS), "half__volts_f");
    assert_eq!(r.code, "L1200");
    assert!(r.message.contains("float"), "{}", r.message);
    let r = refusal(src, Some(UNITS), "rounded__volts_i");
    assert_eq!(r.code, "L1200");
    assert!(r.message.contains("float"), "{}", r.message);
    assert_eq!(r.span.line, 6);
}

#[test]
fn text_and_records_are_refused_l1200() {
    let src = "function first_code__count_i(line__text[]) range 0 .. 127__count_i {
    return 0 if line__text.used() == 0;
    return character_code(line__text[first]);
} end first_code__count_i;
";
    let r = refusal(src, None, "first_code__count_i");
    assert_eq!(r.code, "L1200");
    assert!(r.message.contains("text"), "{}", r.message);
}

#[test]
fn a_procedure_is_refused_l1202() {
    let src = "procedure shown(void) {
    write_output(\"x\\n\");
    return;
} end shown;
";
    let r = refusal(src, None, "shown");
    assert_eq!(r.code, "L1202");
    let r = refusal(src, None, "missing__count_i");
    assert_eq!(r.code, "L1202");
}

#[test]
fn recursion_is_refused_l1203() {
    let src = "function depth__count_i(n__count_i range 0 .. 10__count_i) range 0 .. 10__count_i
-- recursion <= 10__count_i;
-- decreases n__count_i;
{
    return 0 if n__count_i == 0;
    return depth__count_i(n__count_i - 1__count_i) + 1__count_i;
} end depth__count_i;
";
    let r = refusal(src, None, "depth__count_i");
    assert_eq!(r.code, "L1203");
}

#[test]
fn an_array_parameter_is_refused_l1201() {
    let src =
        "function total__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 1_000__count_i
-- requires xs__count_i.capacity() <= 100__count_i;
{
    return xs__count_i[first];
} end total__count_i;
";
    let r = refusal(src, None, "total__count_i");
    assert_eq!(r.code, "L1201");
}

#[test]
fn a_value_beyond_128_bits_is_refused_l1204() {
    let src = "function huge__count_i(a__count_i range 0 .. 100_000_000_000_000_000_000_000_000_000__count_i)
        range 0 .. 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i {
    return (a__count_i * a__count_i * a__count_i * a__count_i * a__count_i) - (a__count_i * a__count_i * a__count_i * a__count_i * a__count_i);
} end huge__count_i;
";
    let r = refusal(src, None, "huge__count_i");
    assert_eq!(r.code, "L1204", "{}", r.message);
}

#[test]
fn a_proven_build_with_a_check_left_is_refused_l1205() {
    let ok = "function summed__count_i(a__count_i range 0 .. 99__count_i, b__count_i range 0 .. 99__count_i)
        range 0 .. 198__count_i {
    return a__count_i + b__count_i;
} end summed__count_i;
";
    let d = proven_design(ok, "summed__count_i").unwrap();
    assert!(d.checks().is_empty());
    let src = "function shared__count_i(total__count_i range 0 .. 1_000__count_i, parts__count_i range 0 .. 10__count_i)
        range 0 .. 1_000__count_i {
    return (total__count_i / parts__count_i).round_toward_zero();
} end shared__count_i;
";
    match proven_design(src, "shared__count_i") {
        Err(r) => {
            assert_eq!(r.code, "L1205");
            assert!(r.message.contains("division by zero"), "{}", r.message);
        }
        Ok(_) => panic!("a proven build kept a check"),
    }
}

#[test]
fn every_fpga_code_is_explained() {
    for code in ["L1200", "L1201", "L1202", "L1203", "L1204", "L1205"] {
        let text = crate::diag::explain(code).unwrap_or_else(|| panic!("{code}"));
        assert!(text.contains("FPGA"), "{code}");
    }
}
