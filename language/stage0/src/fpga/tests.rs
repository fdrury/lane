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
    design_with(src, recipe, top, &Options::default())
}

fn design_with(
    src: &str,
    recipe: Option<&str>,
    top: &str,
    options: &Options,
) -> Result<Design, Refusal> {
    let program = front(src, &recipes(recipe));
    let lowered = crate::ir::lower(&program);
    synthesize(&program, &lowered, top, "test.lane", options)
}

fn proven_design(src: &str, top: &str) -> Result<Design, Refusal> {
    let program = crate::native::proven_program(&front(src, &[]));
    let lowered = crate::ir::lower(&program);
    let d = synthesize(&program, &lowered, top, "test.lane", &Options::default())?;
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

/// GHDL, if it can be found and runs: `$LANE_GHDL`, or `ghdl` on the
/// path. Without it the VHDL is written but not simulated.
fn ghdl() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            if let Ok(p) = std::env::var("LANE_GHDL") {
                candidates.push(PathBuf::from(p));
            }
            candidates.push(PathBuf::from("ghdl"));
            let found = candidates.into_iter().find(|c| {
                std::process::Command::new(c)
                    .arg("--version")
                    .output()
                    .is_ok_and(|o| o.status.success())
            });
            if found.is_none() {
                eprintln!(
                    "note: GHDL is not available (set LANE_GHDL), so the VHDL designs are generated but not simulated"
                );
            }
            found
        })
        .clone()
}

/// A port's type in the VHDL test bench.
fn vhdl_type(kind: Kind) -> String {
    match port_width(kind) {
        (_, _) if kind == Kind::Flag => "std_logic".to_string(),
        (w, true) => format!("signed({} downto 0)", w - 1),
        (w, false) => format!("unsigned({} downto 0)", w - 1),
    }
}

/// A value for a port of the test bench.
fn vhdl_value(kind: Kind, v: i128) -> String {
    if kind == Kind::Flag {
        return format!("'{}'", v & 1);
    }
    let (w, _) = port_width(kind);
    let mut s = String::from("\"");
    for k in (0..w).rev() {
        s.push(if (v >> k.min(127)) & 1 == 1 { '1' } else { '0' });
    }
    s.push('"');
    s
}

/// The VHDL test bench that runs each set of arguments through the module
/// as `on_hardware_general` does on the gates, and writes a line for each:
/// `R`, each result value's bits, the fault flag and the cycles.
fn vhdl_bench(d: &Design, vectors: &[Vec<Arg>]) -> String {
    use super::vhdl::id;
    let seq = d.sequential();
    let has_fault = !d.checks().is_empty();
    let mut signals: Vec<(String, String)> = Vec::new();
    if d.clocked() {
        signals.push(("clock".to_string(), "std_logic".to_string()));
    }
    if seq {
        for f in ["reset__flag", "start__flag"] {
            signals.push((id(f), "std_logic".to_string()));
        }
    }
    for p in &d.inputs {
        signals.push((id(&p.name), vhdl_type(p.kind)));
    }
    let addr = |a: &ArrayPort| format!("unsigned({} downto 0)", a.address_width() - 1);
    for a in &d.arrays {
        signals.push((id(&format!("{}__address", a.name)), addr(a)));
        signals.push((id(&format!("{}__data", a.name)), vhdl_type(a.kind)));
        signals.push((
            id(&format!("{}__write__flag", a.name)),
            "std_logic".to_string(),
        ));
    }
    if let Some(a) = &d.result_array {
        signals.push((id(&format!("{}__address", a.name)), addr(a)));
        signals.push((id(&format!("{}__data", a.name)), vhdl_type(a.kind)));
    }
    for o in &d.outputs {
        signals.push((id(&o.name), vhdl_type(o.kind)));
    }
    if seq {
        for f in ["busy__flag", "done__flag"] {
            signals.push((id(f), "std_logic".to_string()));
        }
    }
    if has_fault {
        signals.push((id("fault__flag"), "std_logic".to_string()));
    }
    let mut v = String::new();
    v.push_str("library ieee;\nuse ieee.std_logic_1164.all;\nuse ieee.numeric_std.all;\nuse std.textio.all;\n");
    v.push_str("entity bench is\nend entity;\narchitecture sim of bench is\n");
    for (name, ty) in &signals {
        let init = if ty == "std_logic" {
            "'0'"
        } else {
            "(others => '0')"
        };
        v.push_str(&format!("    signal {name} : {ty} := {init};\n"));
    }
    if !d.clocked() {
        // The bench's clock, which a combinational module has no port for.
        v.push_str("    signal clock : std_logic := '0';\n");
    }
    v.push_str("begin\n");
    let map: Vec<String> = signals
        .iter()
        .map(|(n, _)| format!("        {n} => {n}"))
        .collect();
    v.push_str(&format!(
        "    dut: entity work.{} port map (\n{}\n    );\n",
        id(&d.top),
        map.join(",\n")
    ));
    v.push_str("    process\n        variable l : line;\n        variable cycles : natural;\n");
    v.push_str("        procedure tick is\n        begin\n            wait for 1 ns;\n            clock <= '1';\n            wait for 1 ns;\n            clock <= '0';\n            wait for 1 ns;\n        end procedure;\n    begin\n");
    let set = |v: &mut String, name: &str, kind: Kind, value: i128| {
        v.push_str(&format!(
            "        {} <= {};\n",
            id(name),
            vhdl_value(kind, value)
        ));
    };
    let addr_kind = |a: &ArrayPort| Kind::Num(0, (1i128 << a.address_width()) - 1);
    for args in vectors {
        let mut scalars = Vec::new();
        let mut arrays = Vec::new();
        for a in args {
            match a {
                Arg::N(x) => scalars.push(*x),
                Arg::R(fs) => scalars.extend(fs),
                Arg::A(e) => arrays.push(e.clone()),
            }
        }
        if seq {
            v.push_str(&format!("        {} <= '1';\n", id("reset__flag")));
            v.push_str(&format!("        {} <= '0';\n", id("start__flag")));
            v.push_str("        tick;\n");
            v.push_str(&format!("        {} <= '0';\n", id("reset__flag")));
        }
        for (a, values) in d.arrays.iter().zip(&arrays) {
            for (k, x) in values.iter().enumerate() {
                set(
                    &mut v,
                    &format!("{}__address", a.name),
                    addr_kind(a),
                    k as i128,
                );
                set(&mut v, &format!("{}__data", a.name), a.kind, *x);
                set(&mut v, &format!("{}__write__flag", a.name), Kind::Flag, 1);
                v.push_str("        tick;\n");
            }
            set(&mut v, &format!("{}__write__flag", a.name), Kind::Flag, 0);
            set(&mut v, &format!("{}__data", a.name), a.kind, 0);
        }
        for (p, x) in d.inputs.iter().zip(&scalars) {
            set(&mut v, &p.name, p.kind, *x);
        }
        v.push_str("        cycles := 0;\n");
        if seq {
            v.push_str(&format!("        {} <= '1';\n", id("start__flag")));
            v.push_str("        tick;\n");
            v.push_str(&format!("        {} <= '0';\n", id("start__flag")));
            for p in &d.inputs {
                set(&mut v, &p.name, p.kind, 0);
            }
            v.push_str("        cycles := 1;\n");
            v.push_str(&format!(
                "        while {} /= '1' loop\n            assert cycles < 200000 report \"never finished\" severity failure;\n            tick;\n            cycles := cycles + 1;\n        end loop;\n",
                id("done__flag")
            ));
        } else {
            v.push_str("        wait for 1 ns;\n");
        }
        v.push_str("        write(l, string'(\"R\"));\n");
        match &d.result_array {
            Some(a) => {
                for k in 0..a.len() {
                    set(
                        &mut v,
                        &format!("{}__address", a.name),
                        addr_kind(a),
                        k as i128,
                    );
                    v.push_str(if a.ram {
                        "        tick;\n"
                    } else {
                        "        wait for 1 ns;\n"
                    });
                    v.push_str(&format!(
                        "        write(l, string'(\" \") & to_string({}));\n",
                        id(&format!("{}__data", a.name))
                    ));
                }
            }
            None => {
                for o in &d.outputs {
                    v.push_str(&format!(
                        "        write(l, string'(\" \") & to_string({}));\n",
                        id(&o.name)
                    ));
                }
            }
        }
        if has_fault {
            v.push_str(&format!(
                "        write(l, string'(\" F\") & to_string({}));\n",
                id("fault__flag")
            ));
        }
        v.push_str("        write(l, string'(\" C\") & integer'image(cycles));\n");
        v.push_str("        writeline(output, l);\n");
    }
    v.push_str("        wait;\n    end process;\nend architecture;\n");
    v
}

/// The VHDL module simulated by GHDL on each set of arguments: every
/// result value, the fault and the cycles, as `on_hardware_general`
/// gives them. `None` without GHDL.
fn vhdl_on_hardware(
    name: &str,
    d: &Design,
    vectors: &[Vec<Arg>],
) -> Option<Vec<(Vec<i128>, bool, u32)>> {
    // Written even without GHDL, so every test at least writes it.
    let design = d.vhdl();
    let g = ghdl()?;
    let dir = Dir::new(&format!("vhdl-{name}"));
    std::fs::write(dir.0.join("design.vhd"), &design).unwrap();
    std::fs::write(dir.0.join("bench.vhd"), vhdl_bench(d, vectors)).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(&g)
            .args(args)
            .current_dir(&dir.0)
            .output()
            .expect("ghdl runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "ghdl {args:?} failed on:\n{design}\n{text}"
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    run(&["-a", "--std=08", "design.vhd", "bench.vhd"]);
    let text = run(&["--elab-run", "--std=08", "bench", "--ieee-asserts=disable"]);
    let kinds: Vec<Kind> = match &d.result_array {
        Some(a) => vec![a.kind; a.len()],
        None => d.outputs.iter().map(|o| o.kind).collect(),
    };
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with('R')).collect();
    assert_eq!(lines.len(), vectors.len(), "{text}\n{design}");
    let parse = |bits: &str, kind: Kind| -> i128 {
        let bits = bits.trim_matches(|c| c == '\'' || c == '"');
        let (_, signed) = port_width(kind);
        let mut v: i128 = 0;
        for c in bits.chars() {
            assert!(c == '0' || c == '1', "`{bits}` is not a value\n{text}");
            v = (v << 1) | i128::from(c == '1');
        }
        let w = bits.len() as u32;
        if signed && w < 128 && (v >> (w - 1)) & 1 == 1 {
            v -= 1i128 << w;
        }
        v
    };
    let mut out = Vec::new();
    for l in lines {
        let words: Vec<&str> = l.split_whitespace().skip(1).collect();
        let mut values = Vec::new();
        let mut fault = false;
        let mut cycles = 0;
        for (k, w) in words.iter().enumerate() {
            if let Some(f) = w.strip_prefix('F') {
                fault = f.trim_matches('\'') == "1";
            } else if let Some(c) = w.strip_prefix('C') {
                cycles = c.parse().unwrap();
            } else {
                values.push(parse(w, kinds[k]));
            }
        }
        out.push((values, fault, cycles));
    }
    Some(out)
}

/// The circuit's answer for one set of inputs: (result, fault, cycles).
fn on_hardware(sim: &mut Sim, d: &Design, args: &[i128]) -> (i128, bool, u32) {
    let (w, signed) = port_width(d.outputs[0].kind);
    let fault = |sim: &Sim| sim.has("fault__flag") && sim.get("fault__flag", 1, false) == 1;
    if !d.sequential() {
        for (p, a) in d.inputs.iter().zip(args) {
            sim.set(&p.name, port_width(p.kind).0, *a);
        }
        sim.eval();
        return (sim.get(&d.outputs[0].name, w, signed), fault(sim), 0);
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
    (sim.get(&d.outputs[0].name, w, signed), fault(sim), cycles)
}

/// An argument of a general test: a single value, an array, or a
/// record's fields in declaration order.
#[derive(Clone, Debug)]
enum Arg {
    N(i128),
    A(Vec<i128>),
    R(Vec<i128>),
}

/// The circuit's answer with arrays and records at its ports: every
/// result value in order (an array result's elements, a record's
/// fields), the fault, and the cycles from `start__flag`.
fn on_hardware_general(sim: &mut Sim, d: &Design, args: &[Arg]) -> (Vec<i128>, bool, u32) {
    let mut scalars = Vec::new();
    let mut arrays = Vec::new();
    for a in args {
        match a {
            Arg::N(v) => scalars.push(*v),
            Arg::R(fs) => scalars.extend(fs),
            Arg::A(e) => arrays.push(e.clone()),
        }
    }
    assert_eq!(scalars.len(), d.inputs.len(), "the inputs of `{}`", d.top);
    assert_eq!(arrays.len(), d.arrays.len(), "the arrays of `{}`", d.top);
    let fault = |sim: &Sim| sim.has("fault__flag") && sim.get("fault__flag", 1, false) == 1;
    if d.sequential() {
        sim.set("reset__flag", 1, 1);
        sim.set("start__flag", 1, 0);
        sim.clock();
        sim.set("reset__flag", 1, 0);
    }
    for (a, values) in d.arrays.iter().zip(&arrays) {
        assert_eq!(values.len(), a.len());
        let (w, _) = port_width(a.kind);
        for (k, v) in values.iter().enumerate() {
            sim.set(
                &format!("{}__address", a.name),
                a.address_width(),
                k as i128,
            );
            sim.set(&format!("{}__data", a.name), w, *v);
            sim.set(&format!("{}__write__flag", a.name), 1, 1);
            sim.clock();
        }
        sim.set(&format!("{}__write__flag", a.name), 1, 0);
        // Writes while busy are ignored: change the port now.
        sim.set(&format!("{}__data", a.name), w, 0);
    }
    for (p, a) in d.inputs.iter().zip(&scalars) {
        sim.set(&p.name, port_width(p.kind).0, *a);
    }
    let mut cycles = 0;
    if d.sequential() {
        sim.set("start__flag", 1, 1);
        sim.clock();
        sim.set("start__flag", 1, 0);
        for p in &d.inputs {
            sim.set(&p.name, port_width(p.kind).0, 0);
        }
        cycles = 1;
        while sim.get("done__flag", 1, false) == 0 {
            assert!(cycles < 200_000, "`{}` never finished", d.top);
            sim.clock();
            cycles += 1;
        }
    } else {
        sim.eval();
    }
    let mut out = Vec::new();
    let done_fault = fault(sim);
    match &d.result_array {
        Some(a) => {
            let (w, signed) = port_width(a.kind);
            for k in 0..a.len() {
                sim.set(
                    &format!("{}__address", a.name),
                    a.address_width(),
                    k as i128,
                );
                if a.ram {
                    // A block RAM gives the element a cycle after its address.
                    sim.clock();
                } else {
                    sim.eval();
                }
                out.push(sim.get(&format!("{}__data", a.name), w, signed));
            }
        }
        None => {
            for o in &d.outputs {
                let (w, signed) = port_width(o.kind);
                out.push(sim.get(&o.name, w, signed));
            }
        }
    }
    (out, done_fault, cycles)
}

/// A whole number written in Lane, in the unit of a name.
fn whole(name: &str, v: i128) -> String {
    let unit = name.rsplit("__").next().unwrap();
    format!("{}__{unit}", grouped(&v.to_string()))
}

/// The program that calls the function on each set of general arguments
/// and writes each result value on a line (whole numbers only).
fn general_caller(
    src: &str,
    ast: &crate::ast::Program,
    prog: &crate::ir::Program,
    top: &str,
    vectors: &[Vec<Arg>],
) -> String {
    let f = &prog.funcs[prog.func_index[&top.to_ascii_lowercase()] as usize];
    let fields_of = |record: &str| -> Vec<String> {
        ast.items
            .iter()
            .find_map(|i| match i {
                crate::ast::Item::Record(r) if r.name.norm == record => {
                    Some(r.fields.iter().map(|f| f.name.text.clone()).collect())
                }
                _ => None,
            })
            .unwrap()
    };
    let mut body = String::new();
    let mut calls = String::new();
    for (k, args) in vectors.iter().enumerate() {
        let mut names = Vec::new();
        for (j, a) in args.iter().enumerate() {
            let info = &f.locals[j];
            let unit = info.name.text.rsplit("__").next().unwrap().to_string();
            let name = format!("ARG{k}_{j}__{}", unit.to_ascii_uppercase());
            match a {
                Arg::N(v) => body.push_str(&format!(
                    "    constant {name} := {};\n",
                    whole(&info.name.text, *v)
                )),
                Arg::A(e) => {
                    body.push_str(&format!("    constant {name} := {{\n"));
                    for v in e {
                        body.push_str(&format!("        {},\n", whole(&info.name.text, *v)));
                    }
                    body.push_str("    };\n");
                }
                Arg::R(fs) => {
                    let Type::Record(r) = &info.ty else {
                        panic!("not a record")
                    };
                    body.push_str(&format!("    constant {name} := {r} {{\n"));
                    for (field, v) in fields_of(r).iter().zip(fs) {
                        body.push_str(&format!("        {field} := {},\n", whole(field, *v)));
                    }
                    body.push_str("    };\n");
                }
            }
            names.push(name);
        }
        let call = format!("{top}({})", names.join(", "));
        let unit = f.name.rsplit("__").next().unwrap().to_ascii_uppercase();
        let result = format!("RESULT{k}__{unit}");
        body.push_str(&format!("    constant {result} := {call};\n"));
        match &f.ty {
            Type::Array(..) => {
                let n = match vectors[k].iter().find_map(|a| match a {
                    Arg::A(e) => Some(e.len()),
                    _ => None,
                }) {
                    Some(n) => n,
                    None => 1,
                };
                let _ = n;
                calls.push_str(&format!(
                    "    start loop_out{k} for item__{} in {result} {{\n        write_output(\"{{item__{}}}\\n\");\n        restart loop_out{k};\n    }} end loop_out{k};\n",
                    unit.to_ascii_lowercase(),
                    unit.to_ascii_lowercase()
                ));
            }
            Type::Record(r) => {
                for field in fields_of(r) {
                    calls.push_str(&format!("    write_output(\"{{{result}.{field}}}\\n\");\n"));
                }
            }
            _ => calls.push_str(&format!("    write_output(\"{{{result}}}\\n\");\n")),
        }
    }
    format!("{src}\nprocedure check_all(void) {{\n{body}{calls}    return;\n}} end check_all;\n")
}

/// Runs the function on the VM and as gates for each set of general
/// arguments and compares every result value; the VM must stop where
/// the hardware raises `fault__flag`. `None` without Yosys.
fn compare_general(
    name: &str,
    src: &str,
    recipe: Option<&str>,
    top: &str,
    options: &Options,
    vectors: &[Vec<Arg>],
) -> Option<Vec<u32>> {
    let rs = recipes(recipe);
    let program = front(src, &rs);
    let lowered = crate::ir::lower(&program);
    let d = synthesize(&program, &lowered, top, "test.lane", options)
        .unwrap_or_else(|r| panic!("{r:?}"));
    // The VHDL, simulated by GHDL, must give what the gates give.
    let vhdl = vhdl_on_hardware(name, &d, vectors);
    let mut sim = netlist(name, &d);
    if sim.is_none() && vhdl.is_none() {
        return None;
    }
    let mut cycles = Vec::new();
    for (i, args) in vectors.iter().enumerate() {
        let (hw, fault, c) = match (&mut sim, &vhdl) {
            (Some(sim), v) => {
                let gates = on_hardware_general(sim, &d, args);
                if let Some(v) = v {
                    assert_eq!(
                        v[i],
                        gates,
                        "`{top}`{args:?}: the VHDL and the gates differ\n{}",
                        d.vhdl()
                    );
                }
                gates
            }
            (None, Some(v)) => v[i].clone(),
            (None, None) => unreachable!(),
        };
        cycles.push(c);
        let src2 = general_caller(src, &program, &lowered, top, std::slice::from_ref(args));
        let (p2, diags) = crate::front_end_with(&src2, &rs);
        let errors: Vec<_> = diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "check errors in\n{src2}\n{errors:#?}");
        let mut out = Vec::new();
        let vm = crate::run_checked(p2, diags, "check_all", std::env::temp_dir(), &mut out);
        if fault {
            assert!(
                vm.is_err(),
                "`{top}`{args:?}: the hardware raised fault__flag but the VM ran\n{}",
                d.verilog()
            );
            continue;
        }
        assert!(
            vm.is_ok(),
            "`{top}`{args:?}: the VM stopped but the hardware raised no fault\n{}",
            d.verilog()
        );
        let lines: Vec<String> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect();
        let hw: Vec<String> = hw.iter().map(|v| v.to_string()).collect();
        assert_eq!(lines, hw, "`{top}`{args:?}\n{}", d.verilog());
    }
    Some(cycles)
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
    let d = synthesize(&program, &lowered, c.top, "test.lane", &Options::default())
        .unwrap_or_else(|r| panic!("{r:?}"));
    let general: Vec<Vec<Arg>> = vecs
        .iter()
        .map(|v| v.iter().map(|x| Arg::N(*x)).collect())
        .collect();
    // The VHDL, simulated by GHDL, must give what the gates give.
    let vhdl = vhdl_on_hardware(c.name, &d, &general);
    let mut sim = netlist(c.name, &d);
    if sim.is_none() && vhdl.is_none() {
        return None;
    }
    let f = &lowered.funcs[lowered.func_index[&c.top.to_ascii_lowercase()] as usize];
    let mut good = Vec::new();
    let mut good_hw = Vec::new();
    for (i, args) in vecs.iter().enumerate() {
        let (r, fault, cycles) = match (&mut sim, &vhdl) {
            (Some(sim), v) => {
                let gates = on_hardware(sim, &d, args);
                if let Some(v) = v {
                    assert_eq!(
                        (v[i].0[0], v[i].1, v[i].2),
                        gates,
                        "`{}`{args:?}: the VHDL and the gates differ\n{}",
                        c.top,
                        d.vhdl()
                    );
                }
                gates
            }
            (None, Some(v)) => (v[i].0[0], v[i].1, v[i].2),
            (None, None) => unreachable!(),
        };
        let _ = cycles;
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
    let d = synthesize(&program, &lowered, c.top, "test.lane", &Options::default())
        .unwrap_or_else(|r| panic!("{r:?}"));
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

const RAMS: &str = "function histogram__count_i(seed__count_i range 0 .. 255__count_i, pick__count_i range 0 .. 99__count_i)
        range 0 .. 300__count_i {
    variable bins__count_i[100__count_i] range 0 .. 300__count_i := { all := 0 };
    variable v__count_i range 0 .. 255__count_i := seed__count_i;
    start loop_fill if loop_fill.restarts() < 300__count_i {
        bins__count_i[first + (v__count_i rem 100__count_i)] := bins__count_i[first + (v__count_i rem 100__count_i)] + 1__count_i;
        v__count_i := ((v__count_i * 37__count_i) + 11__count_i) rem 256__count_i;
        restart loop_fill;
    } end loop_fill;
    return bins__count_i[first + pick__count_i];
} end histogram__count_i;

function summed__count_i(xs__count_i[] range 0 .. 1_000__count_i) range 0 .. 100_000__count_i
-- requires xs__count_i.capacity() == 80__count_i;
{
    return xs__count_i.sum();
} end summed__count_i;

function filled__count_i(k__count_i range 0 .. 9__count_i, n__count_i range 0 .. 64__count_i)
        range 0 .. 10_000__count_i {
    variable out__count_i[64__count_i] range 0 .. 10_000__count_i := { all := k__count_i };
    start loop_q if loop_q.restarts() < n__count_i {
        out__count_i[first + loop_q.restarts()] := (loop_q.restarts() * loop_q.restarts()) + k__count_i;
        restart loop_q;
    } end loop_q;
    return out__count_i;
} end filled__count_i;
";

#[test]
fn large_arrays_are_block_ram_with_a_cycle_to_read() {
    let d = design(RAMS, None, "histogram__count_i").unwrap();
    assert_eq!(d.machine.mems.len(), 1);
    let v = d.verilog();
    assert!(
        v.contains("// Block RAM `ram_bins__count_i`: 100 element(s)"),
        "{v}"
    );
    // The fill is a state of its own; reads end a cycle's pass.
    assert!(v.contains("_FILL"), "{v}");
    let c = Case {
        name: "ram_histogram",
        src: RAMS,
        recipe: None,
        top: "histogram__count_i",
        dens: &[],
        result_den: 0,
    };
    let mut vecs = Vec::new();
    for (s, p) in [(0, 0), (7, 18), (255, 99), (100, 11), (13, 50)] {
        vecs.push(vec![s, p]);
    }
    compare_on(&c, &vecs);
    // Below the threshold, the same array is a register file.
    let small = Options {
        ram_from: 200,
        ..Options::default()
    };
    let d = design_with(RAMS, None, "histogram__count_i", &small).unwrap();
    assert!(d.machine.mems.is_empty());
    // An array parameter of 80 elements is loaded into block RAM.
    let d = design(RAMS, None, "summed__count_i").unwrap();
    assert!(d.arrays[0].ram);
    let xs: Vec<i128> = (0..80).map(|k| (k * 37) % 1001).collect();
    let vecs = vec![vec![Arg::A(xs)], vec![Arg::A(vec![1_000; 80])]];
    compare_general(
        "ram_summed",
        RAMS,
        None,
        "summed__count_i",
        &Options::default(),
        &vecs,
    );
    // An array result in block RAM, read a cycle after its address.
    let d = design(RAMS, None, "filled__count_i").unwrap();
    assert!(d.result_array.as_ref().unwrap().ram);
    let vecs = vec![
        vec![Arg::N(3), Arg::N(64)],
        vec![Arg::N(9), Arg::N(10)],
        vec![Arg::N(0), Arg::N(0)],
    ];
    compare_general(
        "ram_filled",
        RAMS,
        None,
        "filled__count_i",
        &Options::default(),
        &vecs,
    );
}

#[test]
fn block_ram_synthesizes_as_block_ram() {
    let d = design(RAMS, None, "histogram__count_i").unwrap();
    let script = "read_verilog design.v; synth_ice40 -top histogram__count_i; tee -o stat.txt stat";
    if let Some((dir, _)) = run_yosys("ice40_ram", &d.verilog(), script) {
        let text = std::fs::read_to_string(dir.0.join("stat.txt")).unwrap();
        assert!(text.contains("SB_RAM40_4K"), "{text}");
    }
    // ECP5 holds 100 elements in its LUTs' distributed RAM, and 1,024 in
    // a block RAM (EBR).
    let script = "read_verilog design.v; synth_ecp5 -top histogram__count_i; tee -o stat.txt stat";
    if let Some((dir, _)) = run_yosys("ecp5_ram", &d.verilog(), script) {
        let text = std::fs::read_to_string(dir.0.join("stat.txt")).unwrap();
        assert!(text.contains("TRELLIS_DPR16X4"), "{text}");
    }
    let big = RAMS
        .replace("[100__count_i]", "[1_024__count_i]")
        .replace("rem 100__count_i", "rem 1_024__count_i")
        .replace(
            "pick__count_i range 0 .. 99__count_i",
            "pick__count_i range 0 .. 1_023__count_i",
        );
    let d = design(&big, None, "histogram__count_i").unwrap();
    let script = "read_verilog design.v; synth_ecp5 -top histogram__count_i; tee -o stat.txt stat";
    if let Some((dir, _)) = run_yosys("ecp5_ebr", &d.verilog(), script) {
        let text = std::fs::read_to_string(dir.0.join("stat.txt")).unwrap();
        assert!(text.contains("DP16KD"), "{text}");
    }
}

#[test]
fn a_block_ram_from_a_list_is_refused_l1207() {
    let src = "function copied__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i
-- requires xs__count_i.capacity() == 4__count_i;
{
    variable ys__count_i[4__count_i] range 0 .. 9__count_i := xs__count_i;
    ys__count_i[first] := 1__count_i;
    return ys__count_i[first + 1__count_i];
} end copied__count_i;
";
    let tiny = Options {
        ram_from: 2,
        ..Options::default()
    };
    match design_with(src, None, "copied__count_i", &tiny) {
        Err(r) => assert_eq!(r.code, "L1207", "{}", r.message),
        Ok(_) => panic!("a block RAM was copied"),
    }
}

const UNROLLED: &str = "constant WEIGHTS__COUNT_I := {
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

function summed__count_i(n__count_i range 0 .. 20__count_i) range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_add if loop_add.restarts() < n__count_i {
        total__count_i := total__count_i + loop_add.restarts();
        restart loop_add;
    } end loop_add;
    return total__count_i;
} end summed__count_i;

function gcd__count_i(a__count_i range 1__count_i .. 63__count_i, b__count_i range 1__count_i .. 63__count_i)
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

function counted_down__count_i(n__count_i range 0 .. 100_000__count_i) range 0 .. 100_000__count_i {
    variable m__count_i range 0 .. 100_000__count_i := n__count_i;
    start loop_down if m__count_i > 0 {
        -- decreases m__count_i;
        m__count_i := m__count_i - 1__count_i;
        restart loop_down;
    } end loop_down;
    return m__count_i;
} end counted_down__count_i;
";

#[test]
fn an_unrolled_loop_is_logic_with_no_state() {
    let unroll = |l: &str| Options {
        unroll: vec![l.to_string()],
        ..Options::default()
    };
    // As asked: without `--unroll`, the loop is a state machine.
    let d = design(UNROLLED, None, "weighted__count_i").unwrap();
    assert!(d.sequential());
    let d = design_with(UNROLLED, None, "weighted__count_i", &unroll("loop_w")).unwrap();
    assert!(!d.sequential());
    let v = d.verilog();
    assert!(
        v.contains("// Unrolled (asked with --unroll): `loop_w`"),
        "{v}"
    );
    let vecs: Vec<Vec<Arg>> = [0, 1, 7, 99, 100]
        .iter()
        .map(|x| vec![Arg::N(*x)])
        .collect();
    compare_general(
        "unrolled_weighted",
        UNROLLED,
        None,
        "weighted__count_i",
        &unroll("loop_w"),
        &vecs,
    );
    // A count known only within a bound unrolls to the bound: each pass
    // is chosen by the count.
    let d = design_with(UNROLLED, None, "summed__count_i", &unroll("all")).unwrap();
    assert!(!d.sequential());
    let vecs: Vec<Vec<Arg>> = (0..=20).map(|n| vec![Arg::N(n)]).collect();
    compare_general(
        "unrolled_summed",
        UNROLLED,
        None,
        "summed__count_i",
        &unroll("all"),
        &vecs,
    );
}

fn clocked(mhz: f64) -> Options {
    Options {
        clock_mhz: Some(mhz),
        ..Options::default()
    }
}

#[test]
fn a_clock_target_splits_the_deepest_cycle_and_keeps_the_answers() {
    // `weighted` is 13 levels a pass; 100 MHz on an iCE40 UP5K allows 3.
    let plain = design(UNROLLED, None, "weighted__count_i").unwrap();
    let d = design_with(UNROLLED, None, "weighted__count_i", &clocked(100.0)).unwrap();
    assert!(d.states_count() > plain.states_count());
    let v = d.verilog();
    assert!(v.contains("split in two with registers between"), "{v}");
    assert!(v.contains("// Clock target 100 MHz on ice40-up5k"), "{v}");
    assert!(d.depth().0 < plain.depth().0, "{v}");
    let vecs: Vec<Vec<Arg>> = [0, 1, 7, 99, 100]
        .iter()
        .map(|x| vec![Arg::N(*x)])
        .collect();
    let before = compare_general(
        "clock_plain",
        UNROLLED,
        None,
        "weighted__count_i",
        &Options::default(),
        &vecs,
    );
    let after = compare_general(
        "clock_split",
        UNROLLED,
        None,
        "weighted__count_i",
        &clocked(100.0),
        &vecs,
    );
    if let (Some(b), Some(a)) = (before, after) {
        // The same answers, each pass taking more cycles.
        assert!(a[0] > b[0], "{b:?} {a:?}");
    }
    // A loose target changes nothing.
    let d = design_with(UNROLLED, None, "weighted__count_i", &clocked(1.0)).unwrap();
    assert_eq!(d.states_count(), plain.states_count());
    assert!(
        d.timing[0].contains("so the estimate meets it"),
        "{:?}",
        d.timing
    );
}

#[test]
fn a_clock_target_makes_a_deep_divider_serial_and_names_what_misses() {
    let d = design_with(UNROLLED, None, "gcd__count_i", &clocked(40.0)).unwrap();
    let v = d.verilog();
    assert!(v.contains("one bit a cycle (as `--divider serial`)"), "{v}");
    let mut vecs = Vec::new();
    for (a, b) in [(1, 1), (63, 1), (48, 18), (17, 63), (60, 45)] {
        vecs.push(vec![Arg::N(a), Arg::N(b)]);
    }
    compare_general(
        "clock_gcd",
        UNROLLED,
        None,
        "gcd__count_i",
        &clocked(40.0),
        &vecs,
    );
    // A design with no loop gets a clock for its serial divider; a
    // miss names where it is and what takes it.
    let src = "function ratio__count_i(a__count_i range 0 .. 60_000__count_i, b__count_i range 1__count_i .. 250__count_i)
        range 0 .. 60_000__count_i {
    return (a__count_i / b__count_i).round_toward_zero();
} end ratio__count_i;
";
    let plain = design(src, None, "ratio__count_i").unwrap();
    assert!(!plain.sequential());
    let d = design_with(src, None, "ratio__count_i", &clocked(50.0)).unwrap();
    assert!(d.sequential());
    let v = d.verilog();
    assert!(v.contains("one bit a cycle (as `--divider serial`)"), "{v}");
    let mut vecs = Vec::new();
    for (a, b) in [(0, 1), (60_000, 1), (59_999, 250), (1_234, 7)] {
        vecs.push(vec![Arg::N(a), Arg::N(b)]);
    }
    compare_general(
        "clock_ratio",
        src,
        None,
        "ratio__count_i",
        &clocked(50.0),
        &vecs,
    );
    let d = design_with(src, None, "ratio__count_i", &clocked(500.0)).unwrap();
    let t = d.timing.last().unwrap();
    assert!(t.contains("so the estimate misses it"), "{t}");
}

#[test]
fn a_clock_target_gives_a_design_with_no_loop_a_clock() {
    // About a dozen levels: a product, a sum, a comparison and a
    // subtraction; 60 MHz on an iCE40 UP5K allows 2.
    let src = "function graded__count_i(x__count_i range 0 .. 255__count_i, y__count_i range 0 .. 255__count_i)
        range 0 .. 2_000__count_i {
    constant SUM__COUNT_I := (x__count_i * 7__count_i) + y__count_i;
    start context_big if SUM__COUNT_I > 1_000__count_i {
        return SUM__COUNT_I - 1_000__count_i;
    } end context_big;
    return SUM__COUNT_I;
} end graded__count_i;
";
    let plain = design(src, None, "graded__count_i").unwrap();
    assert!(!plain.sequential());
    let d = design_with(src, None, "graded__count_i", &clocked(60.0)).unwrap();
    let v = d.verilog();
    assert!(d.sequential(), "{v}");
    assert!(v.contains("the splits give it a clock"), "{v}");
    let t = d.timing.last().unwrap();
    assert!(
        t.contains("so the estimate meets it")
            || t.contains("a part split off the cycle `start__flag` is set"),
        "{t}"
    );
    assert!(d.depth().0 < plain.depth().0, "{v}");
    let mut vecs = Vec::new();
    for (x, y) in [(0, 0), (255, 255), (143, 0), (142, 9), (100, 255)] {
        vecs.push(vec![Arg::N(x), Arg::N(y)]);
    }
    if let Some(c) = compare_general(
        "clock_comb",
        src,
        None,
        "graded__count_i",
        &clocked(60.0),
        &vecs,
    ) {
        assert!(c[0] >= 2, "{c:?}");
    }
}

#[test]
fn the_report_gives_cells_and_a_clock_rate_when_the_tools_are_there() {
    let d = design(UNROLLED, None, "gcd__count_i").unwrap();
    let parts = [report::PARTS[0]];
    let Some(runs) = report::run(&d.verilog(), "gcd__count_i", &parts, Some(10.0)) else {
        return;
    };
    let cells = runs[0].cells.clone().expect("cells");
    assert!(cells.luts > 0 && cells.ffs > 0, "{cells:?}");
    let text = report::text("gcd__count_i", Some(&runs), &d.estimate(), Some(10.0));
    assert!(text.contains("ice40-up5k:"), "{text}");
    assert!(text.contains("Logic depth, estimated"), "{text}");
    if runs[0].problem.is_none() {
        assert!(
            matches!(runs[0].timing, report::Timing::Mhz(m) if m > 1.0),
            "{text}"
        );
        assert!(text.contains("(meets the target)"), "{text}");
    }
}

#[test]
fn a_loop_that_cant_be_unrolled_is_refused_l1208() {
    let unroll = |l: &str| Options {
        unroll: vec![l.to_string()],
        ..Options::default()
    };
    // Up to 100,000 passes: far beyond the limit of 4,096.
    match design_with(
        UNROLLED,
        None,
        "counted_down__count_i",
        &unroll("loop_down"),
    ) {
        Err(r) => {
            assert_eq!(r.code, "L1208", "{}", r.message);
            assert!(r.message.contains("loop_down"), "{}", r.message);
        }
        Ok(_) => panic!("a loop of 100,000 passes was unrolled"),
    }
    match design_with(UNROLLED, None, "gcd__count_i", &unroll("loop_nowhere")) {
        Err(r) => assert_eq!(r.code, "L1208", "{}", r.message),
        Ok(_) => panic!("a missing loop was unrolled"),
    }
}

#[test]
fn a_serial_divider_takes_a_cycle_a_bit() {
    let serial = Options {
        serial_divider: true,
        ..Options::default()
    };
    let src = "function rounded__count_i(a__count_i range -50__count_i .. 50__count_i, b__count_i range -7__count_i .. 7__count_i,
        m__count_i range 0 .. 3__count_i)
        range -100__count_i .. 100__count_i {
    return 0 if b__count_i == 0;
    start context_m if m__count_i == 0 {
        return (a__count_i / b__count_i).round_toward_negative();
    } else if m__count_i == 1__count_i {
        return (a__count_i / b__count_i).round_nearest_even();
    } else if m__count_i == 2__count_i {
        return a__count_i mod b__count_i;
    } else {
        return a__count_i rem b__count_i;
    } end context_m;
} end rounded__count_i;

function shared__count_i(total__count_i range 0 .. 1_000__count_i, parts__count_i range 0 .. 10__count_i)
        range 0 .. 1_000__count_i {
    return (total__count_i / parts__count_i).round_away_from_zero();
} end shared__count_i;
";
    let d = design_with(src, None, "rounded__count_i", &serial).unwrap();
    assert!(d.sequential());
    let v = d.verilog();
    assert!(v.contains("// Divider of one bit a cycle"), "{v}");
    assert!(!v.contains(" / ") && !v.contains(" % "), "{v}");
    let mut vecs = Vec::new();
    for a in [-50, -13, -9, -7, -4, -3, -1, 0, 1, 3, 4, 7, 12, 50] {
        for b in [-7, -3, -2, -1, 1, 2, 3, 7] {
            for m in 0..4 {
                vecs.push(vec![Arg::N(a), Arg::N(b), Arg::N(m)]);
            }
        }
    }
    let cycles = compare_general(
        "serial_rounded",
        src,
        None,
        "rounded__count_i",
        &serial,
        &vecs,
    );
    if let Some(c) = cycles {
        // |a| up to 50 is 6 bits: the entry, 6 steps, then the result.
        assert_eq!(c[0], 8, "{c:?}");
    }
    // A division by zero still raises `fault__flag` where it is reached.
    let vecs = vec![
        vec![Arg::N(100), Arg::N(0)],
        vec![Arg::N(999), Arg::N(7)],
        vec![Arg::N(1_000), Arg::N(3)],
        vec![Arg::N(0), Arg::N(10)],
    ];
    compare_general(
        "serial_shared",
        src,
        None,
        "shared__count_i",
        &serial,
        &vecs,
    );
    // Euclid's `rem` in a loop.
    let mut vecs = Vec::new();
    for (a, b) in [(1, 1), (63, 1), (48, 18), (17, 63), (60, 45)] {
        vecs.push(vec![Arg::N(a), Arg::N(b)]);
    }
    compare_general("serial_gcd", UNROLLED, None, "gcd__count_i", &serial, &vecs);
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
fn an_array_parameter_with_no_size_is_refused_l1206() {
    let src =
        "function total__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 1_000__count_i
-- requires xs__count_i.capacity() <= 100__count_i;
{
    return xs__count_i[first];
} end total__count_i;
";
    let r = refusal(src, None, "total__count_i");
    assert_eq!(r.code, "L1206");
    assert!(r.message.contains("xs__count_i"), "{}", r.message);
}

const POINT: &str = "record point {
    x__count_i range 0 .. 99__count_i;
    y__count_i range -50__count_i .. 50__count_i;
}
";

#[test]
fn records_at_the_ports_are_a_port_per_field() {
    let src = "function moved__point(p__point, by__count_i range 0 .. 9__count_i) {
    variable q__point := p__point;
    q__point.x__count_i := minimum(p__point.x__count_i + by__count_i, 99__count_i);
    return q__point;
} end moved__point;

function spread__count_i(a__point, b__point) range 0 .. 300__count_i {
    constant DX__COUNT_I := absolute_value(a__point.x__count_i - b__point.x__count_i);
    constant DY__COUNT_I := absolute_value(a__point.y__count_i - b__point.y__count_i);
    return DX__COUNT_I + DY__COUNT_I;
} end spread__count_i;
";
    let d = design(src, Some(POINT), "moved__point").unwrap();
    let v = d.verilog();
    assert!(v.contains("input wire [6:0] p__point__x__count_i"), "{v}");
    assert!(
        v.contains("input wire signed [6:0] p__point__y__count_i"),
        "{v}"
    );
    assert!(
        v.contains("output wire [6:0] moved__point__x__count_i"),
        "{v}"
    );
    let mut vecs = Vec::new();
    for (x, y, by) in [(0, -50, 0), (3, 4, 5), (95, 50, 9), (99, 0, 9), (50, -7, 1)] {
        vecs.push(vec![Arg::R(vec![x, y]), Arg::N(by)]);
    }
    compare_general(
        "moved",
        src,
        Some(POINT),
        "moved__point",
        &Options::default(),
        &vecs,
    );
    let mut vecs = Vec::new();
    for (a, b) in [((0, -50), (99, 50)), ((3, 4), (3, 4)), ((10, 20), (5, -20))] {
        vecs.push(vec![Arg::R(vec![a.0, a.1]), Arg::R(vec![b.0, b.1])]);
    }
    compare_general(
        "spread",
        src,
        Some(POINT),
        "spread__count_i",
        &Options::default(),
        &vecs,
    );
}

const ARRAYS: &str = "function doubled__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 18__count_i
-- requires xs__count_i.capacity() == 4__count_i;
{
    variable out__count_i[4__count_i] range 0 .. 18__count_i := { all := 0 };
    start loop_d for x__count_i in xs__count_i {
        out__count_i[first + loop_d.restarts()] := x__count_i * 2__count_i;
        restart loop_d;
    } end loop_d;
    return out__count_i;
} end doubled__count_i;

function picked__count_i(xs__count_i[] range -9__count_i .. 9__count_i, at__count_i range 0 .. 5__count_i)
        range -9__count_i .. 9__count_i
-- requires xs__count_i.capacity() == 5__count_i;
{
    return 0 if at__count_i > 4__count_i;
    return xs__count_i[first + at__count_i];
} end picked__count_i;

function reversed__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 9__count_i
-- requires xs__count_i.capacity() == 3__count_i;
{
    variable out__count_i[3__count_i] range 0 .. 9__count_i := { all := 0 };
    out__count_i[first] := xs__count_i[first + 2__count_i];
    out__count_i[first + 1__count_i] := xs__count_i[first + 1__count_i];
    out__count_i[first + 2__count_i] := xs__count_i[first];
    return out__count_i;
} end reversed__count_i;
";

#[test]
fn arrays_at_the_ports_are_memories_loaded_and_read_through_a_port() {
    let d = design(ARRAYS, None, "doubled__count_i").unwrap();
    let v = d.verilog();
    assert!(v.contains("input wire [1:0] xs__count_i__address"), "{v}");
    assert!(v.contains("input wire [3:0] xs__count_i__data"), "{v}");
    assert!(v.contains("input wire xs__count_i__write__flag"), "{v}");
    assert!(v.contains("output reg [4:0] doubled__count_i__data"), "{v}");
    // The loaded array needs no copy in registers while the loop runs.
    assert!(!v.contains("reg_xs__count_i"), "{v}");
    let vecs = vec![
        vec![Arg::A(vec![1, 2, 3, 4])],
        vec![Arg::A(vec![9, 0, 9, 0])],
        vec![Arg::A(vec![0, 0, 0, 0])],
    ];
    let cycles = compare_general(
        "doubled",
        ARRAYS,
        None,
        "doubled__count_i",
        &Options::default(),
        &vecs,
    );
    if let Some(c) = cycles {
        // One pass a cycle: the entry runs the first, then three more and
        // the test that ends the loop.
        assert_eq!(c[0], 5);
    }
    // Combinational: the loaded array in, the element out.
    let d = design(ARRAYS, None, "picked__count_i").unwrap();
    assert!(!d.sequential());
    let mut vecs = Vec::new();
    for at in 0..6 {
        vecs.push(vec![Arg::A(vec![-9, 3, 0, 9, -1]), Arg::N(at)]);
    }
    compare_general(
        "picked",
        ARRAYS,
        None,
        "picked__count_i",
        &Options::default(),
        &vecs,
    );
    // Combinational with an array result.
    let vecs = vec![vec![Arg::A(vec![1, 2, 3])], vec![Arg::A(vec![9, 0, 5])]];
    compare_general(
        "reversed",
        ARRAYS,
        None,
        "reversed__count_i",
        &Options::default(),
        &vecs,
    );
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
fn vhdl_keeps_lane_names_as_extended_identifiers() {
    use super::vhdl::id;
    assert_eq!(id("speed__metres_i"), "\\speed__metres_i\\");
    assert_eq!(id("n12"), "n12");
    assert_eq!(id("STATE_LINE7_AT40"), "STATE_LINE7_AT40");
    assert_eq!(id("signal"), "\\signal\\");
    assert_eq!(id("ends_"), "\\ends_\\");
    let d = design(UNROLLED, None, "gcd__count_i").unwrap();
    let text = d.vhdl();
    assert!(text.contains("entity \\gcd__count_i\\ is"), "{text}");
    assert!(
        text.contains("\\a__count_i\\ : in unsigned(5 downto 0)"),
        "{text}"
    );
    assert!(text.contains("type state_type is (STATE_IDLE"), "{text}");
}

#[test]
fn every_fpga_code_is_explained() {
    for code in [
        "L1200", "L1201", "L1202", "L1203", "L1204", "L1205", "L1206", "L1207", "L1208", "L1209",
        "L1210",
    ] {
        let text = crate::diag::explain(code).unwrap_or_else(|| panic!("{code}"));
        assert!(text.contains("FPGA"), "{code}");
    }
}

// Tasks as processes (design notes 11.1 and 13.12): a program's tasks
// run on the VM by a test program's scenario, and as the circuit, with
// the scenario's outside values set on the ports at the same instants;
// what the watched shared values become, and when, must match.

const TASK_RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;
";

/// A project of its own: the bakery, the recipe, `sys.lane`, and the
/// test program `test.lane` whose scenario is `scenario`.
fn task_project(name: &str, bakery: &str, source: &str, test: &str) -> Dir {
    let dir = Dir::new(name);
    let programs = "program sys {\n    clock: release_microseconds,\n}\n\nprogram test {\n    tests: sys,\n    main: scenario,\n}\n";
    std::fs::write(dir.0.join("lane.bakery"), format!("{programs}\n{bakery}")).unwrap();
    std::fs::write(dir.0.join("sys.recipe"), TASK_RECIPE).unwrap();
    std::fs::write(dir.0.join("sys.lane"), source).unwrap();
    std::fs::write(dir.0.join("test.lane"), test).unwrap();
    dir
}

fn loaded_ok(path: &std::path::Path) -> crate::project::Loaded {
    let text = std::fs::read_to_string(path).unwrap();
    let l = crate::project::load(path, &text).unwrap();
    assert!(
        !l.diags
            .iter()
            .any(|d| d.severity == crate::diag::Severity::Error),
        "{:#?}",
        l.diags
    );
    l
}

/// What the scenario writes on the VM.
fn scenario_on_vm(dir: &Dir) -> String {
    let l = loaded_ok(&dir.0.join("test.lane"));
    let system = l.system.as_ref().unwrap();
    // LN-511: Oven, the native kernel, writes what the VM does.
    crate::native::kernel::tests::agree(&l, "scenario");
    let mut out = Vec::new();
    let process = crate::process::Process::new(
        Vec::new(),
        Box::new(std::io::empty()),
        Box::new(std::io::sink()),
    );
    crate::tasks::run::run_scenario(
        &l.program,
        system,
        "scenario",
        std::env::temp_dir(),
        &mut out,
        process,
    )
    .unwrap();
    String::from_utf8(out).unwrap()
}

fn system_design(dir: &Dir) -> Result<system::SystemDesign, Refusal> {
    let l = loaded_ok(&dir.0.join("sys.lane"));
    let ir = crate::ir::lower(&l.program);
    system::synthesize_system(
        &l.program,
        &ir,
        l.system.as_ref().unwrap(),
        "sys.lane",
        &Options::default(),
    )
}

/// The system on the circuit: reset, then `end` ticks of
/// `cycles_per_tick` clock cycles each, with `outside` values (time,
/// connection, value) set before their instant. Gives the lines the VM
/// writes for the watched shared values: `T microseconds: name := V`.
fn system_on_hardware(
    name: &str,
    sd: &system::SystemDesign,
    outside: &[(i64, &str, i128)],
    end: i64,
    cycles_per_tick: usize,
) -> Option<(String, Sim)> {
    let v = sd.verilog();
    let script = format!(
        "read_verilog design.v; hierarchy -check -top {top}; synth -flatten -noabc -top {top}; dffunmap; opt_clean; write_blif design.blif",
        top = sd.name
    );
    let (dir, _) = run_yosys(name, &v, &script)?;
    let text = std::fs::read_to_string(dir.0.join("design.blif")).unwrap();
    let mut sim = Sim::parse(&text).unwrap_or_else(|e| panic!("{e}\n{v}"));
    let mut lines = String::new();
    sim.set("reset__flag", 1, 1);
    sim.set("tick__flag", 1, 0);
    sim.clock();
    sim.set("reset__flag", 1, 0);
    for t in 0..end {
        // A flag (an interrupt's `raise`) is set for the tick's cycle.
        let mut pulses = Vec::new();
        for (at, conn, value) in outside {
            if *at == t {
                if conn.ends_with("__flag") {
                    sim.set(conn, 1, *value);
                    pulses.push(*conn);
                    continue;
                }
                let c = sd.conns.iter().find(|c| c.name == *conn).unwrap();
                sim.set(conn, port_width(c.kind).0, *value);
            }
        }
        sim.set("tick__flag", 1, 1);
        sim.clock();
        sim.set("tick__flag", 1, 0);
        for p in pulses {
            sim.set(p, 1, 0);
        }
        for c in sd.conns.iter().filter(|c| !c.channel && !c.outside) {
            if sim.get(&format!("{}__new__flag", c.name), 1, false) == 1 {
                let (w, signed) = port_width(c.kind);
                let value = sim.get(&c.name, w, signed);
                lines.push_str(&format!("{t} {}: {} := {value}\n", sd.base, c.name));
            }
        }
        for _ in 1..cycles_per_tick {
            sim.clock();
        }
        assert_eq!(
            sim.get("fault__flag", 1, false),
            0,
            "a step's check failed at {t}"
        );
    }
    let lines = fold_records(sd, &lines);
    // The VHDL, simulated by GHDL on the same schedule, must give the
    // same lines and end with the same flags.
    if let Some((vlines, flags)) = system_in_vhdl(name, sd, outside, end, cycles_per_tick) {
        assert_eq!(
            vlines,
            lines,
            "the VHDL and the gates differ\n{}",
            sd.vhdl()
        );
        for (flag, value) in flags {
            assert_eq!(
                value,
                sim.get(&flag, 1, false),
                "`{flag}` at the end: the VHDL and the gates differ"
            );
        }
    }
    Some((lines, sim))
}

/// The task system's VHDL simulated by GHDL as `system_on_hardware`
/// runs the gates: the watched lines, and each task's overran and late
/// flags and the fault flag at the end. `None` without GHDL.
fn system_in_vhdl(
    name: &str,
    sd: &system::SystemDesign,
    outside: &[(i64, &str, i128)],
    end: i64,
    cycles_per_tick: usize,
) -> Option<(String, Vec<(String, i128)>)> {
    use super::vhdl::id;
    let design = sd.vhdl();
    let g = ghdl()?;
    let mut signals: Vec<(String, String)> = vec![
        ("clock".to_string(), "std_logic".to_string()),
        (id("reset__flag"), "std_logic".to_string()),
        (id("tick__flag"), "std_logic".to_string()),
    ];
    let mut flags: Vec<String> = Vec::new();
    for c in &sd.conns {
        let ty = vhdl_type(c.kind);
        match (c.channel, c.outside) {
            (false, true) => signals.push((id(&c.name), ty)),
            (false, false) => {
                signals.push((id(&c.name), ty));
                signals.push((
                    id(&format!("{}__new__flag", c.name)),
                    "std_logic".to_string(),
                ));
            }
            (true, true) => {
                signals.push((id(&format!("{}__data", c.name)), ty));
                signals.push((
                    id(&format!("{}__push__flag", c.name)),
                    "std_logic".to_string(),
                ));
            }
            (true, false) => {}
        }
    }
    for s in sd.steps.iter().filter(|s| s.interrupt) {
        signals.push((
            id(&format!("{}__raise__flag", s.task)),
            "std_logic".to_string(),
        ));
    }
    for s in &sd.steps {
        for f in ["overran", "late"] {
            let n = format!("{}__{f}__flag", s.task);
            signals.push((id(&n), "std_logic".to_string()));
            flags.push(n);
        }
    }
    signals.push((id("fault__flag"), "std_logic".to_string()));
    flags.push("fault__flag".to_string());
    let mut b = String::new();
    b.push_str("library ieee;\nuse ieee.std_logic_1164.all;\nuse ieee.numeric_std.all;\nuse std.textio.all;\n");
    b.push_str("entity bench is\nend entity;\narchitecture sim of bench is\n");
    for (n, ty) in &signals {
        let init = if ty == "std_logic" {
            "'0'"
        } else {
            "(others => '0')"
        };
        b.push_str(&format!("    signal {n} : {ty} := {init};\n"));
    }
    b.push_str("begin\n");
    let map: Vec<String> = signals
        .iter()
        .map(|(n, _)| format!("        {n} => {n}"))
        .collect();
    b.push_str(&format!(
        "    dut: entity work.{} port map (\n{}\n    );\n",
        id(&sd.name),
        map.join(",\n")
    ));
    b.push_str("    process\n        variable l : line;\n");
    b.push_str("        procedure tick is\n        begin\n            wait for 1 ns;\n            clock <= '1';\n            wait for 1 ns;\n            clock <= '0';\n            wait for 1 ns;\n        end procedure;\n    begin\n");
    b.push_str(&format!(
        "        {} <= '1';\n        tick;\n        {} <= '0';\n",
        id("reset__flag"),
        id("reset__flag")
    ));
    b.push_str(&format!("        for t in 0 to {} loop\n", end - 1));
    for (at, conn, value) in outside {
        if conn.ends_with("__flag") {
            b.push_str(&format!(
                "            if t = {at} then {} <= '{}'; end if;\n",
                id(conn),
                value & 1
            ));
        } else {
            let c = sd.conns.iter().find(|c| c.name == *conn).unwrap();
            b.push_str(&format!(
                "            if t = {at} then {} <= {}; end if;\n",
                id(conn),
                vhdl_value(c.kind, *value)
            ));
        }
    }
    b.push_str(&format!(
        "            {} <= '1';\n            tick;\n            {} <= '0';\n",
        id("tick__flag"),
        id("tick__flag")
    ));
    for (_, conn, _) in outside.iter().filter(|(_, c, _)| c.ends_with("__flag")) {
        b.push_str(&format!("            {} <= '0';\n", id(conn)));
    }
    for c in sd.conns.iter().filter(|c| !c.channel && !c.outside) {
        b.push_str(&format!(
            "            if {} = '1' then write(l, string'(\"N \") & integer'image(t) & string'(\" {} \") & to_string({})); writeline(output, l); end if;\n",
            id(&format!("{}__new__flag", c.name)),
            c.name,
            id(&c.name)
        ));
    }
    if cycles_per_tick > 1 {
        b.push_str(&format!(
            "            for k in 2 to {cycles_per_tick} loop tick; end loop;\n"
        ));
    }
    b.push_str("        end loop;\n");
    for f in &flags {
        b.push_str(&format!(
            "        write(l, string'(\"F {f} \") & to_string({})); writeline(output, l);\n",
            id(f)
        ));
    }
    b.push_str("        wait;\n    end process;\nend architecture;\n");
    let dir = Dir::new(&format!("vhdl-{name}"));
    std::fs::write(dir.0.join("design.vhd"), &design).unwrap();
    std::fs::write(dir.0.join("bench.vhd"), &b).unwrap();
    let run = |args: &[&str]| {
        let out = std::process::Command::new(&g)
            .args(args)
            .current_dir(&dir.0)
            .output()
            .expect("ghdl runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string()
            + &String::from_utf8_lossy(&out.stderr);
        assert!(
            out.status.success(),
            "ghdl {args:?} failed on:\n{design}\n{text}"
        );
        String::from_utf8_lossy(&out.stdout).to_string()
    };
    run(&["-a", "--std=08", "design.vhd", "bench.vhd"]);
    let text = run(&["--elab-run", "--std=08", "bench", "--ieee-asserts=disable"]);
    let mut lines = String::new();
    let mut out_flags = Vec::new();
    for l in text.lines() {
        let words: Vec<&str> = l.split_whitespace().collect();
        match words.as_slice() {
            ["N", t, conn, value] => {
                let c = sd.conns.iter().find(|c| c.name == *conn).unwrap();
                let (_, signed) = port_width(c.kind);
                let mut v: i128 = 0;
                for ch in value.chars() {
                    v = (v << 1) | i128::from(ch == '1');
                }
                let w = value.len() as u32;
                if signed && (v >> (w - 1)) & 1 == 1 {
                    v -= 1i128 << w;
                }
                lines.push_str(&format!("{t} {}: {conn} := {v}\n", sd.base));
            }
            ["F", flag, value] => out_flags.push((flag.to_string(), i128::from(*value == "1"))),
            _ => {}
        }
    }
    Some((fold_records(sd, &lines), out_flags))
}

/// The lines of a record shared value's fields, seen together, as the
/// VM writes the record: `pos__spot_shared := spot { x__count_i := 1,
/// y__count_i := 2 }`.
fn fold_records(sd: &system::SystemDesign, lines: &str) -> String {
    let parsed: Vec<(String, String, String)> = lines
        .lines()
        .map(|l| {
            let (head, value) = l.split_once(" := ").unwrap();
            let (at, name) = head.split_once(": ").unwrap();
            (at.to_string(), name.to_string(), value.to_string())
        })
        .collect();
    let mut out = String::new();
    for (at, name, value) in &parsed {
        let group = sd
            .records
            .iter()
            .find(|r| r.conns.iter().any(|&i| sd.conns[i].name == *name));
        let Some(r) = group else {
            out.push_str(&format!("{at}: {name} := {value}\n"));
            continue;
        };
        if sd.conns[r.conns[0]].name != *name {
            continue;
        }
        let parts: Vec<String> = r
            .conns
            .iter()
            .zip(&r.fields)
            .map(|(&i, f)| {
                let v = parsed
                    .iter()
                    .find(|(a, n, _)| a == at && *n == sd.conns[i].name)
                    .map_or("?", |p| p.2.as_str());
                format!("{f} := {v}")
            })
            .collect();
        out.push_str(&format!(
            "{at}: {} := {} {{ {} }}\n",
            r.name,
            r.ty,
            parts.join(", ")
        ));
    }
    out
}

/// The VM's lines for the watched shared values, in order.
fn watch_lines(vm: &str) -> String {
    vm.lines()
        .filter(|l| l.contains(" := "))
        .map(|l| format!("{l}\n"))
        .collect()
}

const TWO_TASKS_BAKERY: &str = "shared raw__rpm_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared speed__rpm_i_shared {
    program: sys,
    initial: 0,
}

shared fast__count_i_shared {
    program: sys,
    initial: 0,
}

task sensor {
    program: sys,
    step: sensed,
    every: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}

task control {
    program: sys,
    step: controlled__count_i,
    initial: 0,
    every: 200__microseconds_i,
    deadline: 150__microseconds_i,
    budget: 10__microseconds_i,
}
";

const TWO_TASKS: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure sensed(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        fast__count_i_shared range 0 .. 1_000__count_i) {
    start context_limit if latest(fast__count_i_shared) >= 3__count_i {
        publish(speed__rpm_i_shared, 0__rpm_i);
        return;
    } end context_limit;
    publish(speed__rpm_i_shared, latest(raw__rpm_i_shared));
    return;
} end sensed;

procedure controlled__count_i(old__count_i range 0 .. 1_000__count_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        fast__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    variable seen__count_i range 0 .. 1_000__count_i := 0;
    start context_fast if SPEED__RPM_I > 800__rpm_i {
        seen__count_i := old__count_i;
        leave context_fast;
    } end context_fast;
    publish(fast__count_i_shared, seen__count_i);
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end controlled__count_i;
";

const TWO_TASKS_SCENARIO: &str = "constant LOW__RPM_I := 700__rpm_i;
constant HIGH__RPM_I := 900__rpm_i;
constant CHANGE__RELEASE_MICROSECONDS_I := 250__release_microseconds_i;
constant BACK__RELEASE_MICROSECONDS_I := 650__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 1_000__release_microseconds_i;

procedure scenario(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        fast__count_i_shared range 0 .. 1_000__count_i) {
    watch(speed__rpm_i_shared);
    watch(fast__count_i_shared);
    publish(raw__rpm_i_shared, LOW__RPM_I);
    run_until(CHANGE__RELEASE_MICROSECONDS_I);
    publish(raw__rpm_i_shared, HIGH__RPM_I);
    run_until(BACK__RELEASE_MICROSECONDS_I);
    publish(raw__rpm_i_shared, LOW__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn two_tasks_run_as_processes_and_match_the_vm() {
    let dir = task_project("two-tasks", TWO_TASKS_BAKERY, TWO_TASKS, TWO_TASKS_SCENARIO);
    let vm = watch_lines(&scenario_on_vm(&dir));
    // The sensor's job at 0 reads 700 and publishes it, seen at its
    // deadline, 100; the control job at 200 sees what was published at
    // 100, and publishes 0 (not fast), seen at 350.
    assert!(
        vm.starts_with("100 microseconds: speed__rpm_i_shared := 700\n"),
        "{vm}"
    );
    assert!(
        vm.contains("350 microseconds: fast__count_i_shared := 0\n"),
        "{vm}"
    );
    // At 400 and 600 the speed is 900: the job publishes its count of
    // jobs before it. The sensor's job at 800 sees the 3 published at
    // 750, and holds the speed at 0.
    assert!(
        vm.contains("550 microseconds: fast__count_i_shared := 2\n"),
        "{vm}"
    );
    assert!(
        vm.contains("750 microseconds: fast__count_i_shared := 3\n"),
        "{vm}"
    );
    assert!(
        vm.contains("900 microseconds: speed__rpm_i_shared := 0\n"),
        "{vm}"
    );
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("module sensor__step ("), "{v}");
    assert!(v.contains("module control__step ("), "{v}");
    assert!(v.contains("module sys ("), "{v}");
    assert!(v.contains("input wire tick__flag"), "{v}");
    assert!(v.contains("output reg [9:0] fast__count_i_shared"), "{v}");
    let outside = [
        (0, "raw__rpm_i_shared", 700),
        (250, "raw__rpm_i_shared", 900),
        (650, "raw__rpm_i_shared", 700),
    ];
    if let Some((hw, _)) = system_on_hardware("two-tasks", &sd, &outside, 1_000, 3) {
        assert_eq!(hw, vm);
    }
}

const RAM_TASK_BAKERY: &str = "shared raw__count_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared peak__count_i_shared {
    program: sys,
    initial: 0,
}

shared seen__count_i_shared {
    program: sys,
    initial: 0,
}

task binner {
    program: sys,
    step: binned,
    every: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 50__microseconds_i,
}

task watcher {
    program: sys,
    step: noted,
    every: 100__microseconds_i,
    deadline: 50__microseconds_i,
    budget: 10__microseconds_i,
}
";

const RAM_TASK: &str = "procedure binned(raw__count_i_shared range 0 .. 255__count_i,
        seen__count_i_shared range 0 .. 64__count_i,
        peak__count_i_shared range 0 .. 64__count_i) {
    variable bins__count_i[64__count_i] range 0 .. 64__count_i := { all := 0 };
    constant START__COUNT_I := (latest(raw__count_i_shared) + latest(seen__count_i_shared)) rem 256__count_i;
    variable v__count_i range 0 .. 255__count_i := START__COUNT_I;
    start loop_fill if loop_fill.restarts() < 64__count_i {
        bins__count_i[first + (v__count_i rem 64__count_i)] :=
            minimum(bins__count_i[first + (v__count_i rem 64__count_i)] + 1__count_i, 64__count_i);
        v__count_i := ((v__count_i * 37__count_i) + 11__count_i) rem 256__count_i;
        restart loop_fill;
    } end loop_fill;
    publish(peak__count_i_shared, bins__count_i[first + (START__COUNT_I rem 64__count_i)]);
    return;
} end binned;

procedure noted(peak__count_i_shared range 0 .. 64__count_i,
        seen__count_i_shared range 0 .. 64__count_i) {
    publish(seen__count_i_shared, latest(peak__count_i_shared));
    return;
} end noted;
";

const RAM_TASK_SCENARIO: &str =
    "constant CHANGE__RELEASE_MICROSECONDS_I := 150__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 400__release_microseconds_i;

procedure scenario(raw__count_i_shared range 0 .. 255__count_i,
        peak__count_i_shared range 0 .. 64__count_i,
        seen__count_i_shared range 0 .. 64__count_i) {
    watch(peak__count_i_shared);
    watch(seen__count_i_shared);
    publish(raw__count_i_shared, 5__count_i);
    run_until(CHANGE__RELEASE_MICROSECONDS_I);
    publish(raw__count_i_shared, 200__count_i);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn a_step_holds_a_block_ram() {
    let dir = task_project("ram-task", RAM_TASK_BAKERY, RAM_TASK, RAM_TASK_SCENARIO);
    let vm = watch_lines(&scenario_on_vm(&dir));
    assert!(vm.contains("peak__count_i_shared := "), "{vm}");
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("// Block RAM: 64 element(s)"), "{v}");
    let outside = [
        (0, "raw__count_i_shared", 5),
        (150, "raw__count_i_shared", 200),
    ];
    // A job of some 140 cycles ends within its tick at 200 cycles a tick.
    if let Some((hw, sim)) = system_on_hardware("ram-task", &sd, &outside, 400, 200) {
        assert_eq!(hw, vm);
        assert_eq!(sim.get("binner__late__flag", 1, false), 0);
    }
}

const RECORD_TASK_BAKERY: &str = "shared raw__count_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared rises__count_i_shared {
    program: sys,
    initial: 0,
}

shared echoed__count_i_shared {
    program: sys,
    initial: 0,
}

task echo {
    program: sys,
    step: echoed,
    every: 100__microseconds_i,
    deadline: 50__microseconds_i,
    budget: 10__microseconds_i,
}

task smoother {
    program: sys,
    step: smoothed__trend,
    initial: START__TREND,
    every: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}
";

const TREND: &str = "record trend {
    last__count_i range 0 .. 255__count_i;
    rises__count_i range 0 .. 100__count_i;
}
";

const RECORD_TASK: &str = "constant START__TREND := trend {
    last__count_i := 10__count_i,
    rises__count_i := 0__count_i,
};

procedure smoothed__trend(old__trend,
        raw__count_i_shared range 0 .. 255__count_i,
        echoed__count_i_shared range 0 .. 100__count_i,
        rises__count_i_shared range 0 .. 100__count_i) {
    constant NOW__COUNT_I := latest(raw__count_i_shared);
    variable next__trend := old__trend;
    next__trend.last__count_i := NOW__COUNT_I;
    start context_rise if (NOW__COUNT_I > old__trend.last__count_i) and (latest(echoed__count_i_shared) < 100__count_i) {
        next__trend.rises__count_i := minimum(old__trend.rises__count_i + 1__count_i, 100__count_i);
        leave context_rise;
    } end context_rise;
    publish(rises__count_i_shared, next__trend.rises__count_i);
    return next__trend;
} end smoothed__trend;

procedure echoed(rises__count_i_shared range 0 .. 100__count_i,
        echoed__count_i_shared range 0 .. 100__count_i) {
    publish(echoed__count_i_shared, latest(rises__count_i_shared));
    return;
} end echoed;
";

const RECORD_TASK_SCENARIO: &str =
    "constant END__RELEASE_MICROSECONDS_I := 800__release_microseconds_i;

procedure scenario(raw__count_i_shared range 0 .. 255__count_i,
        rises__count_i_shared range 0 .. 100__count_i,
        echoed__count_i_shared range 0 .. 100__count_i) {
    watch(rises__count_i_shared);
    watch(echoed__count_i_shared);
    publish(raw__count_i_shared, 5__count_i);
    run_until(150__release_microseconds_i);
    publish(raw__count_i_shared, 50__count_i);
    run_until(350__release_microseconds_i);
    publish(raw__count_i_shared, 30__count_i);
    run_until(550__release_microseconds_i);
    publish(raw__count_i_shared, 90__count_i);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn a_task_keeps_a_record_as_its_state() {
    let dir = task_project(
        "record-task",
        RECORD_TASK_BAKERY,
        RECORD_TASK,
        RECORD_TASK_SCENARIO,
    );
    let recipe = dir.0.join("sys.recipe");
    let text = std::fs::read_to_string(&recipe).unwrap();
    std::fs::write(&recipe, format!("{text}\n{TREND}")).unwrap();
    let vm = watch_lines(&scenario_on_vm(&dir));
    // 5 is no rise from the starting 10; 50 at 200 is, and 90 at 600.
    assert!(
        vm.contains("300 microseconds: rises__count_i_shared := 1\n"),
        "{vm}"
    );
    assert!(
        vm.contains("700 microseconds: rises__count_i_shared := 2\n"),
        "{vm}"
    );
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("smoother__state_0 <= 8'ha;"), "{v}");
    assert!(
        v.contains("smoother__state_1 <= smoother__result_1;"),
        "{v}"
    );
    let outside = [
        (0, "raw__count_i_shared", 5),
        (150, "raw__count_i_shared", 50),
        (350, "raw__count_i_shared", 30),
        (550, "raw__count_i_shared", 90),
    ];
    if let Some((hw, _)) = system_on_hardware("record-task", &sd, &outside, 800, 3) {
        assert_eq!(hw, vm);
    }
}

const SPOT: &str = "record spot {
    x__count_i range 0 .. 99__count_i;
    y__count_i range -50__count_i .. 50__count_i;
}
";

const RECORD_SHARED_BAKERY: &str = "shared raw__count_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared spot__spot_shared {
    program: sys,
    initial: HOME__SPOT,
}

shared echoed__count_i_shared {
    program: sys,
    initial: 0,
}

task mover {
    program: sys,
    step: moved,
    every: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}

task echo {
    program: sys,
    step: echoed,
    every: 100__microseconds_i,
    deadline: 50__microseconds_i,
    budget: 10__microseconds_i,
}
";

const RECORD_SHARED: &str = "constant HOME__SPOT := spot {
    x__count_i := 1__count_i,
    y__count_i := -2__count_i,
};

procedure moved(raw__count_i_shared range 0 .. 255__count_i,
        echoed__count_i_shared range 0 .. 3__count_i,
        spot__spot_shared) {
    constant RAW__COUNT_I := latest(raw__count_i_shared);
    variable next__spot := HOME__SPOT;
    next__spot.x__count_i := RAW__COUNT_I rem 100__count_i;
    next__spot.y__count_i := (RAW__COUNT_I rem 50__count_i) - latest(echoed__count_i_shared);
    publish(spot__spot_shared, next__spot);
    return;
} end moved;

procedure echoed(spot__spot_shared,
        echoed__count_i_shared range 0 .. 3__count_i) {
    constant NOW__SPOT := latest(spot__spot_shared);
    publish(echoed__count_i_shared, NOW__SPOT.x__count_i rem 4__count_i);
    return;
} end echoed;
";

const RECORD_SHARED_SCENARIO: &str =
    "constant END__RELEASE_MICROSECONDS_I := 600__release_microseconds_i;

procedure scenario(raw__count_i_shared range 0 .. 255__count_i,
        spot__spot_shared,
        echoed__count_i_shared range 0 .. 3__count_i) {
    watch(spot__spot_shared);
    watch(echoed__count_i_shared);
    publish(raw__count_i_shared, 5__count_i);
    run_until(150__release_microseconds_i);
    publish(raw__count_i_shared, 123__count_i);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn a_shared_value_holds_a_record_a_register_a_field() {
    let dir = task_project(
        "record-shared",
        RECORD_SHARED_BAKERY,
        RECORD_SHARED,
        RECORD_SHARED_SCENARIO,
    );
    let recipe = dir.0.join("sys.recipe");
    let text = std::fs::read_to_string(&recipe).unwrap();
    std::fs::write(&recipe, format!("{text}\n{SPOT}")).unwrap();
    let vm = watch_lines(&scenario_on_vm(&dir));
    assert!(
        vm.contains(
            "100 microseconds: spot__spot_shared := spot { x__count_i := 5, y__count_i := 5 }\n"
        ),
        "{vm}"
    );
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("spot__spot_shared__y__count_i"), "{v}");
    let outside = [
        (0, "raw__count_i_shared", 5),
        (150, "raw__count_i_shared", 123),
    ];
    if let Some((hw, _)) = system_on_hardware("record-shared", &sd, &outside, 600, 3) {
        assert_eq!(hw, vm);
    }
}

const RECORD_CHANNEL_BAKERY: &str = "channel spots__spot_channel {
    program: sys,
    capacity: 2,
}

shared sum__count_i_shared {
    program: sys,
    initial: 0,
}

task producer {
    program: sys,
    step: produced__count_i,
    initial: 0,
    every: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
    above: consumer,
}

task consumer {
    program: sys,
    step: consumed__count_i,
    initial: 0,
    on: spots__spot_channel,
    separation: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}
";

const RECORD_CHANNEL: &str = "procedure produced__count_i(n__count_i range 0 .. 9__count_i,
        spots__spot_channel,
        sum__count_i_shared range 0 .. 999__count_i) range 0 .. 9__count_i {
    variable item__spot := spot {
        x__count_i := n__count_i,
        y__count_i := 0__count_i - n__count_i,
    };
    send(spots__spot_channel, item__spot);
    start context_extra if ((n__count_i rem 3__count_i) == 0) or (latest(sum__count_i_shared) > 990__count_i) {
        item__spot.y__count_i := 7__count_i;
        send(spots__spot_channel, item__spot);
        leave context_extra;
    } end context_extra;
    return (n__count_i + 1__count_i) rem 10__count_i;
} end produced__count_i;

procedure consumed__count_i(total__count_i range 0 .. 999__count_i,
        item__spot,
        sum__count_i_shared range 0 .. 999__count_i) range 0 .. 999__count_i {
    constant T__COUNT_I := (total__count_i + item__spot.x__count_i + (item__spot.y__count_i + 50__count_i)) rem 1_000__count_i;
    publish(sum__count_i_shared, T__COUNT_I);
    return T__COUNT_I;
} end consumed__count_i;
";

#[test]
fn a_channel_carries_a_record_a_register_a_field() {
    let dir = task_project(
        "record-channel",
        RECORD_CHANNEL_BAKERY,
        RECORD_CHANNEL,
        CHANNEL_SCENARIO,
    );
    let recipe = dir.0.join("sys.recipe");
    let text = std::fs::read_to_string(&recipe).unwrap();
    std::fs::write(&recipe, format!("{text}\n{SPOT}")).unwrap();
    let out = scenario_on_vm(&dir);
    assert!(
        out.contains("was full and dropped its oldest item"),
        "{out}"
    );
    let vm = watch_lines(&out);
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("spots__spot_channel__q1_f1"), "{v}");
    if let Some((hw, _)) = system_on_hardware("record-channel", &sd, &[], 300, 4) {
        assert_eq!(hw, vm);
    }
}

const CHANNEL_BAKERY: &str = "channel items__count_i_channel {
    program: sys,
    capacity: 2,
}

shared sum__count_i_shared {
    program: sys,
    initial: 0,
}

task producer {
    program: sys,
    step: produced__count_i,
    initial: 0,
    every: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
    above: consumer,
}

task consumer {
    program: sys,
    step: consumed__count_i,
    initial: 0,
    on: items__count_i_channel,
    separation: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}
";

const CHANNEL: &str = "procedure produced__count_i(n__count_i range 0 .. 9__count_i,
        items__count_i_channel range 0 .. 10__count_i,
        sum__count_i_shared range 0 .. 999__count_i) range 0 .. 9__count_i {
    constant SUM__COUNT_I := latest(sum__count_i_shared);
    send(items__count_i_channel, n__count_i);
    start context_extra if ((n__count_i rem 3__count_i) == 0) or (SUM__COUNT_I > 990__count_i) {
        send(items__count_i_channel, n__count_i + 1__count_i);
        leave context_extra;
    } end context_extra;
    return (n__count_i + 1__count_i) rem 10__count_i;
} end produced__count_i;

procedure consumed__count_i(total__count_i range 0 .. 999__count_i,
        item__count_i range 0 .. 10__count_i,
        sum__count_i_shared range 0 .. 999__count_i) range 0 .. 999__count_i {
    variable t__count_i range 0 .. 999__count_i := total__count_i;
    start loop_add if loop_add.restarts() < item__count_i {
        t__count_i := (t__count_i + 1__count_i) rem 1_000__count_i;
        restart loop_add;
    } end loop_add;
    publish(sum__count_i_shared, t__count_i);
    return t__count_i;
} end consumed__count_i;
";

const CHANNEL_SCENARIO: &str =
    "constant END__RELEASE_MICROSECONDS_I := 300__release_microseconds_i;

procedure scenario(sum__count_i_shared range 0 .. 999__count_i) {
    watch(sum__count_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn a_channel_is_a_fifo_that_drops_its_oldest_item() {
    let dir = task_project("channel", CHANNEL_BAKERY, CHANNEL, CHANNEL_SCENARIO);
    let out = scenario_on_vm(&dir);
    // Every third job sends two items to a FIFO of two, and the consumer
    // takes one every 10 microseconds: the FIFO fills and drops.
    assert!(
        out.contains("was full and dropped its oldest item"),
        "{out}"
    );
    let vm = watch_lines(&out);
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(
        v.contains("// Channel `items__count_i_channel`: a FIFO of 2 item(s)."),
        "{v}"
    );
    // The consumer loops: a state machine of its own.
    assert!(sd.steps[1].design.sequential());
    if let Some((hw, sim)) = system_on_hardware("channel", &sd, &[], 300, 16) {
        assert_eq!(hw, vm);
        assert_eq!(sim.get("consumer__overran__flag", 1, false), 0);
        assert_eq!(sim.get("consumer__late__flag", 1, false), 0);
    }
    // With a tick every 2 cycles, a job of up to 10 passes runs past its
    // budget of 5 ticks: it is stopped, and what it would publish never
    // becomes visible.
    if let Some((hw, sim)) = system_on_hardware("channel-late", &sd, &[], 300, 2) {
        assert_eq!(sim.get("consumer__overran__flag", 1, false), 1);
        assert_eq!(sim.get("consumer__late__flag", 1, false), 1);
        assert_ne!(hw, vm);
    }
}

#[test]
fn a_channel_with_two_writers_is_refused_l1209() {
    let bakery = CHANNEL_BAKERY.replace(
        "task consumer {",
        "task producer_too {
    program: sys,
    step: produced__count_i,
    initial: 0,
    every: 20__microseconds_i,
    deadline: 20__microseconds_i,
    budget: 5__microseconds_i,
}

task consumer {",
    );
    let dir = task_project("two-writers", &bakery, CHANNEL, CHANNEL_SCENARIO);
    match system_design(&dir) {
        Err(r) => {
            assert_eq!(r.code, "L1209", "{}", r.message);
            assert!(r.message.contains("2 tasks"), "{}", r.message);
        }
        Ok(_) => panic!("two writers of one channel were built"),
    }
}

/// A time table of partitions (LN-2253): the circuit has no windows, so
/// the program is refused rather than built as if it had none.
#[test]
fn a_time_table_is_refused_l1209() {
    let bakery = format!(
        "schedule frame {{
    program: sys,
    major_frame: 20__microseconds_i,
}}

window control_window {{
    program: sys,
    partition: control,
    offset: 0__microseconds_i,
    duration: 20__microseconds_i,
}}

{}",
        CHANNEL_BAKERY.replace(
            "    budget: 5__microseconds_i,\n",
            "    budget: 5__microseconds_i,\n    partition: control,\n",
        )
    );
    let dir = task_project("time-table", &bakery, CHANNEL, CHANNEL_SCENARIO);
    match system_design(&dir) {
        Err(r) => {
            assert_eq!(r.code, "L1209", "{}", r.message);
            assert!(
                r.message.contains("the time table `frame`"),
                "{}",
                r.message
            );
        }
        Ok(_) => panic!("a time table was built as a circuit"),
    }
}

const HEALTH_BAKERY: &str = "channel items__count_i_channel {
    program: sys,
    capacity: 1,
}

shared told__count_i_shared {
    program: sys,
    initial: 0,
}

task producer {
    program: sys,
    step: produced,
    above: consumer,
    every: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}

task consumer {
    program: sys,
    step: consumed,
    above: monitor,
    on: items__count_i_channel,
    separation: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}

health monitor {
    program: sys,
    step: handled__count_i,
    initial: 0,
    capacity: 4,
    separation: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}
";

const HEALTH: &str = "procedure produced(items__count_i_channel range 0 .. 100__count_i,
        told__count_i_shared range 0 .. 100__count_i) {
    constant TOLD__COUNT_I := latest(told__count_i_shared);
    send(items__count_i_channel, TOLD__COUNT_I);
    send(items__count_i_channel, minimum(TOLD__COUNT_I + 1__count_i, 100__count_i));
    return;
} end produced;

procedure consumed(item__count_i range 0 .. 100__count_i) {
    return;
} end consumed;

procedure handled__count_i(old__count_i range 0 .. 100__count_i, fault__task_fault,
        told__count_i_shared range 0 .. 100__count_i) range 0 .. 100__count_i {
    variable new__count_i range 0 .. 100__count_i := minimum(old__count_i + 1__count_i, 100__count_i);
    start context_source on fault__task_fault.source__task_part {
        ITEMS__TASK_PART {
            new__count_i := minimum(new__count_i + 10__count_i, 100__count_i);
            leave context_source;
        }
        CONSUMER__TASK_PART {
            leave context_source;
        }
        MONITOR__TASK_PART {
            leave context_source;
        }
        PRODUCER__TASK_PART {
            leave context_source;
        }
    } end context_source;
    publish(told__count_i_shared, new__count_i);
    return new__count_i;
} end handled__count_i;
";

const HEALTH_SCENARIO: &str = "constant END__RELEASE_MICROSECONDS_I := 100__release_microseconds_i;

procedure scenario(told__count_i_shared range 0 .. 100__count_i) {
    watch(told__count_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn the_health_step_is_told_of_a_first_drop() {
    let dir = task_project("health", HEALTH_BAKERY, HEALTH, HEALTH_SCENARIO);
    let out = scenario_on_vm(&dir);
    // Two items sent to a channel of one at 0: the first drop goes to
    // the health step as a `task_fault`, which publishes 11, seen at 10.
    assert!(
        out.contains("was full and dropped its oldest item"),
        "{out}"
    );
    let vm = watch_lines(&out);
    assert!(
        vm.starts_with("10 microseconds: told__count_i_shared := 11\n"),
        "{vm}"
    );
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(
        v.contains("// Channel `health__task_fault_channel`: a FIFO of 4 item(s)."),
        "{v}"
    );
    if let Some((hw, _)) = system_on_hardware("health", &sd, &[], 100, 6) {
        assert_eq!(hw, vm);
    }
}

#[test]
fn the_header_estimates_the_logic_depth() {
    // nextpnr on an iCE40 UP5K: 12.8 MHz for Euclid with a combinational
    // divider, 50.3 MHz with the serial one; the estimate must say so.
    let serial = Options {
        serial_divider: true,
        ..Options::default()
    };
    let comb = design(UNROLLED, None, "gcd__count_i").unwrap();
    let ser = design_with(UNROLLED, None, "gcd__count_i", &serial).unwrap();
    let (a, at) = comb.depth();
    let (b, _) = ser.depth();
    // The estimate is coarse: it halves, where the clock quadruples.
    assert!(b * 3 < a * 2, "combinational {a}, serial {b}");
    assert!(at.is_some(), "{at:?}");
    let v = comb.verilog();
    assert!(
        v.contains(&format!(
            "// Logic depth, estimated: {a} level(s) at most, in STATE_"
        )),
        "{v}"
    );
    let flat = design(UNROLLED, None, "weighted__count_i").unwrap();
    assert!(flat.verilog().contains("// Logic depth, estimated: "));
}

const INTERRUPT_BAKERY: &str = "channel edges__count_i_channel {
    program: sys,
    capacity: 8,
}

shared total__count_i_shared {
    program: sys,
    initial: 0,
}

interrupt edge {
    program: sys,
    step: counted,
    vector: exti3,
    separation: 50__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 2__microseconds_i,
}

task logger {
    program: sys,
    step: logged__count_i,
    initial: 0,
    on: edges__count_i_channel,
    separation: 10__microseconds_i,
    deadline: 10__microseconds_i,
    budget: 5__microseconds_i,
}
";

const INTERRUPT: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure counted(edges__count_i_channel range 0 .. 1_000__count_i,
        total__count_i_shared range 0 .. 1_000__count_i) {
    send(edges__count_i_channel, minimum(latest(total__count_i_shared) + 1__count_i, MOST__COUNT_I));
    return;
} end counted;

procedure logged__count_i(old__count_i range 0 .. 1_000__count_i, edge__count_i range 0 .. 1_000__count_i,
        total__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant NEW__COUNT_I := minimum(old__count_i + edge__count_i, MOST__COUNT_I);
    publish(total__count_i_shared, NEW__COUNT_I);
    return NEW__COUNT_I;
} end logged__count_i;
";

const INTERRUPT_SCENARIO: &str =
    "constant FIRST__RELEASE_MICROSECONDS_I := 10__release_microseconds_i;
constant SECOND__RELEASE_MICROSECONDS_I := 20__release_microseconds_i;
constant THIRD__RELEASE_MICROSECONDS_I := 30__release_microseconds_i;
constant FOURTH__RELEASE_MICROSECONDS_I := 150__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 300__release_microseconds_i;

procedure scenario(total__count_i_shared range 0 .. 1_000__count_i) {
    watch(total__count_i_shared);
    run_until(FIRST__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(SECOND__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(THIRD__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(FOURTH__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

#[test]
fn an_interrupt_is_raised_by_its_flag_and_keeps_its_separation() {
    let dir = task_project("interrupt", INTERRUPT_BAKERY, INTERRUPT, INTERRUPT_SCENARIO);
    let out = scenario_on_vm(&dir);
    // Raised at 10, it runs at once; raised at 20 and again at 30, inside
    // its separation, the two are handled once, at 60.
    assert!(
        out.contains("was raised again while one was waiting"),
        "{out}"
    );
    let vm = watch_lines(&out);
    assert!(
        vm.starts_with("20 microseconds: total__count_i_shared := 1\n"),
        "{vm}"
    );
    assert!(
        vm.contains("70 microseconds: total__count_i_shared := 3\n"),
        "{vm}"
    );
    let sd = system_design(&dir).unwrap();
    let v = sd.verilog();
    assert!(v.contains("input wire edge__raise__flag"), "{v}");
    let raises = [
        (10, "edge__raise__flag", 1),
        (20, "edge__raise__flag", 1),
        (30, "edge__raise__flag", 1),
        (150, "edge__raise__flag", 1),
    ];
    if let Some((hw, _)) = system_on_hardware("interrupt", &sd, &raises, 300, 4) {
        assert_eq!(hw, vm);
    }
}

/// A 256-bit whole number (LN-1940) is refused with L1204, naming its
/// width (LN-2453).
#[test]
fn a_256_bit_whole_number_is_refused_l1204() {
    let src = "function next__count_i(a__count_i range 0 .. 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i)
        range 0 .. 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i {
    return a__count_i;
} end next__count_i;
";
    let r = refusal(src, None, "next__count_i");
    assert_eq!(r.code, "L1204", "{}", r.message);
    assert!(r.message.contains("256-bit"), "{}", r.message);
}
