//! Direct FPGA synthesis (LN-890, design notes 13.12): `lane fpga
//! <file> --top <function>` writes synthesizable Verilog-2005 for one
//! pure function, straight from the Lane IR, with no C in between.
//!
//! - `exec.rs` runs the IR symbolically: values become nodes of a graph,
//!   paths merge into multiplexers, calls are inlined, and each loop's
//!   start becomes a state of a finite state machine.
//! - `graph.rs` holds the nodes, each with its exact interval, from which
//!   its width comes (5.2: `range 0 .. 120` is 7 bits).
//! - `verilog.rs` writes the module: combinational for a function with no
//!   loop, a state machine with a start/done handshake otherwise.
//!
//! Why the IR and not the typed tree: the IR is the one form every engine
//! reads (LN-322, 13.11), and it already carries every decision the
//! hardware needs: which run-time checks are kept and which are proved
//! away, each conversion's exact factor and rounding, every slot's range,
//! and the loops (a jump back). Its jumps all go forward except a loop's,
//! so a path merge is one pass in instruction order, as an HLS tool
//! works from a control-flow graph (LLVM IR in Vitis HLS) rather than
//! from the syntax tree.

use std::process::ExitCode;

use crate::diag::{self, Diagnostic, Severity};
use crate::ir::Program;
use crate::span::Span;
use crate::types::Type;

mod depth;
mod exec;
pub mod graph;
mod pipeline;
pub mod report;
mod system;
mod system_vhdl;
mod verilog;
mod vhdl;

#[cfg(test)]
mod blif;
#[cfg(test)]
mod tests;

use graph::Kind;

/// Why the FPGA target can't build a function (L1200 to L1205).
#[derive(Debug, Clone)]
pub struct Refusal {
    pub code: &'static str,
    pub span: Span,
    pub message: String,
}

impl Refusal {
    pub fn diagnostic(&self) -> Diagnostic {
        let help = match self.code {
            "L1200" => "the FPGA target holds whole numbers (`_i`), fixed point (`_q`), flags, characters, bit patterns, choices, and arrays of them; see `lane explain L1200`",
            "L1201" => "the FPGA target builds pure functions: see `lane explain L1201` for what it builds today",
            "L1202" => "name a function with `--top`: `lane fpga file.lane --top area__square_metres_i`",
            "L1203" => "write the recursion as a loop with `-- decreases`, which becomes a state machine",
            "L1204" => "give the values narrower ranges",
            "L1206" => "give the array parameter a size: `-- requires xs__count_i.capacity() == 8__count_i;`",
            "L1207" => "start the array from a fill, `{ all := 0 }`, and copy into it an element at a time; or keep it in registers with a higher `--ram-from`",
            "L1208" => "unroll only a loop whose count is known when compiling, or leave it a state machine",
            "L1209" => "see `lane explain L1209` for the tasks the FPGA target builds today",
            _ => "a proven FPGA build has no run-time check: prove it, or build with `--checks needed`",
        };
        Diagnostic::error(self.code, self.span, self.message.clone()).with_help(help)
    }
}

/// A port: its Lane name and what it holds.
#[derive(Debug, Clone)]
pub struct Port {
    pub name: String,
    pub kind: Kind,
}

/// An array at the top function's ports: a memory inside the module,
/// with a memory-style port (design notes 13.12). A parameter is loaded
/// before `start__flag`, an element a clock cycle: `<name>__address`,
/// `<name>__data` and `<name>__write__flag`. A result is read after
/// `done__flag`: `<name>__address` in, `<name>__data` out.
#[derive(Debug, Clone)]
pub struct ArrayPort {
    pub name: String,
    /// Each element's interval.
    pub kind: Kind,
    pub dims: Vec<usize>,
    /// Held in block RAM: a result's element is read a cycle after its
    /// address.
    pub ram: bool,
}

impl ArrayPort {
    pub fn len(&self) -> usize {
        self.dims.iter().product()
    }

    /// The width of the address: the fewest bits that hold the last
    /// element's position.
    pub fn address_width(&self) -> u32 {
        graph::unsigned_width((self.len() as i128 - 1).max(1))
    }
}

/// What a build asks of the FPGA target beyond the function: each is
/// asked for, never decided silently, and the Verilog's header says what
/// it did.
#[derive(Debug, Clone)]
pub struct Options {
    /// An array of this many elements or more is a block RAM (0: none).
    pub ram_from: usize,
    /// The loops to unroll, by context name (`all`: every loop).
    pub unroll: Vec<String>,
    /// Each division by a value not known when compiling is a divider of
    /// one bit a cycle.
    pub serial_divider: bool,
    /// The clock target, in MHz (`--clock 50MHz`, LN-2061).
    pub clock_mhz: Option<f64>,
    /// The part a clock target is estimated for (`--part`).
    pub part: report::Part,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            ram_from: 64,
            unroll: Vec::new(),
            serial_divider: false,
            clock_mhz: None,
            part: report::PARTS[0],
        }
    }
}

/// A synthesized function.
pub struct Design {
    pub file: String,
    pub top: String,
    /// Every single-value input port: each parameter, a record's fields
    /// one by one.
    pub inputs: Vec<Port>,
    /// Each array parameter.
    pub arrays: Vec<ArrayPort>,
    /// Every single-value output port: the result, or a record result's
    /// fields one by one. Empty when the result is an array.
    pub outputs: Vec<Port>,
    /// The result, when it is an array.
    pub result_array: Option<ArrayPort>,
    pub machine: exec::Machine,
    /// The block RAM threshold the build used.
    pub ram_from: usize,
    /// A task's step: the system's connections' names, by index.
    pub conn_names: Vec<String>,
    /// What a clock target did and found, in words (for the header).
    pub timing: Vec<String>,
}

impl Design {
    /// The states besides idle.
    #[cfg(test)]
    pub fn states_count(&self) -> usize {
        self.machine.states.len()
    }

    /// Whether the design is a state machine (it has a loop).
    pub fn sequential(&self) -> bool {
        !self.machine.states.is_empty()
    }

    /// Whether the module has a clock: a state machine, or a memory to
    /// load or read.
    pub fn clocked(&self) -> bool {
        self.sequential() || !self.arrays.is_empty()
    }

    /// The run-time checks the hardware keeps, in words.
    pub fn checks(&self) -> &[String] {
        &self.machine.checks
    }

    /// The estimated logic depth of the deepest clock cycle, and the
    /// state it runs in (LN-2059).
    pub fn depth(&self) -> (u32, Option<String>) {
        depth::deepest(&self.machine)
    }

    /// The depth estimate in words, for the header and the report.
    pub fn estimate(&self) -> String {
        let (levels, at) = self.depth();
        format!(
            "Logic depth, estimated: {levels} level(s) at most, {} (a guide to the clock; nextpnr's report is the real one).",
            match at {
                Some(state) => format!("in {state}"),
                None if self.sequential() => "in the cycle `start__flag` is set".to_string(),
                None => "from the inputs to the result".to_string(),
            }
        )
    }

    pub fn verilog(&self) -> String {
        verilog::write(self)
    }

    /// The same design as VHDL-2008 (LN-1804).
    pub fn vhdl(&self) -> String {
        vhdl::write(self)
    }
}

/// What the typed tree says about the top function's ports that the IR
/// doesn't carry yet (LN-2051): each array parameter's size, from its
/// `-- requires x.capacity() == N;` lines, and each record field's range.
struct PortInfo<'a> {
    ast: &'a crate::ast::Program,
    func: Option<&'a crate::ast::Function>,
}

impl PortInfo<'_> {
    fn fold(&self, e: &crate::ast::Expr) -> Option<i128> {
        let value_of = |n: &crate::ast::Name| {
            self.ast
                .typed
                .sym(n)
                .and_then(|s| s.value)
                .and_then(|v| v.to_i128())
        };
        crate::check::fold_constant(e, &value_of).and_then(|r| r.ok())
    }

    /// The size of dimension `dim` of parameter `param`, from a
    /// `-- requires` line `param.capacity() == N` (or `N == ...`).
    fn size(&self, param: &str, dim: usize) -> Option<usize> {
        use crate::ast::{BinOp, ExprKind};
        let f = self.func?;
        let names = |e: &crate::ast::Expr| -> Option<usize> {
            match &e.kind {
                ExprKind::Length { base, used: false } if dim == 0 => match &base.kind {
                    ExprKind::Name(n) if n.norm == param => Some(0),
                    _ => None,
                },
                ExprKind::DimLength { base, dim: d, .. } if *d == dim + 1 || *d == dim => {
                    match &base.kind {
                        ExprKind::Name(n) if n.norm == param => Some(*d),
                        _ => None,
                    }
                }
                _ => None,
            }
        };
        for r in &f.requires {
            let ExprKind::Binary {
                op: BinOp::Eq,
                lhs,
                rhs,
            } = &r.kind
            else {
                continue;
            };
            for (a, b) in [(lhs, rhs), (rhs, lhs)] {
                if names(a).is_some() {
                    if let Some(v) = self.fold(b) {
                        if v > 0 {
                            return usize::try_from(v).ok();
                        }
                    }
                }
            }
        }
        None
    }

    /// Each field of a record type: its name, type and range.
    fn fields(&self, record: &str) -> Vec<(String, Type, Option<(i128, i128)>)> {
        for item in &self.ast.items {
            let crate::ast::Item::Record(r) = item else {
                continue;
            };
            if r.name.norm != record {
                continue;
            }
            return r
                .fields
                .iter()
                .map(|f| {
                    let ty = self
                        .ast
                        .typed
                        .sym(&f.name)
                        .map_or(Type::Unknown, |s| s.ty.clone());
                    let range = match &f.range {
                        Some(crate::ast::RangeSpec::Bounds { low, high, .. }) => {
                            self.fold(low).zip(self.fold(high))
                        }
                        _ => None,
                    };
                    (f.name.text.clone(), ty, range)
                })
                .collect();
        }
        Vec::new()
    }
}

/// The ports of one value of the top function: single values, a
/// record's fields in order (each `<name>__<field>`), or an array.
#[allow(clippy::too_many_arguments)]
fn port_of(
    prog: &Program,
    info: &PortInfo,
    name: &str,
    ty: &Type,
    range: Option<(i128, i128)>,
    span: Span,
    ports: &mut Vec<Port>,
    arrays: &mut Vec<ArrayPort>,
    nested: bool,
    ram_from: usize,
) -> Result<exec::ParamIn, Refusal> {
    if let Some(what) = exec::unsupported_type(ty) {
        return Err(Refusal {
            code: "L1200",
            span,
            message: format!("`{name}` is {what}, which is not supported on the FPGA target yet"),
        });
    }
    match ty {
        Type::Record(r) => {
            let Some(rt) = prog.record_types.iter().position(|t| t.name.norm == **r) else {
                return Err(Refusal {
                    code: "L1200",
                    span,
                    message: format!("`{name}` has a record type the FPGA target can't find"),
                });
            };
            let mut fields = Vec::new();
            for (fname, fty, frange) in info.fields(r) {
                let full = format!("{name}__{fname}");
                fields.push(port_of(
                    prog, info, &full, &fty, frange, span, ports, arrays, true, ram_from,
                )?);
            }
            Ok(exec::ParamIn::Record(rt as u32, fields))
        }
        Type::Array(elem, dims) => {
            if nested {
                return Err(Refusal {
                    code: "L1206",
                    span,
                    message: format!(
                        "`{name}` is an array inside a record: an array at the FPGA target's ports must be a parameter or the result itself"
                    ),
                });
            }
            let mut sizes = Vec::new();
            for (k, d) in dims.iter().enumerate() {
                let size = match d {
                    crate::types::Dim::Fixed(n) => usize::try_from(*n).ok(),
                    crate::types::Dim::Dynamic => info.size(&name.to_ascii_lowercase(), k),
                };
                let Some(size) = size else {
                    return Err(Refusal {
                        code: "L1206",
                        span,
                        message: format!(
                            "the array parameter `{name}` has no size known when compiling: the FPGA target needs one for its port"
                        ),
                    });
                };
                sizes.push(size);
            }
            let Some(kind) = exec::kind_of(prog, elem, range) else {
                return Err(Refusal {
                    code: "L1200",
                    span,
                    message: format!("`{name}` has a type the FPGA target does not support yet"),
                });
            };
            let n: usize = sizes.iter().product();
            let ram = ram_from > 0 && n >= ram_from;
            arrays.push(ArrayPort {
                name: name.to_string(),
                kind,
                dims: sizes.clone(),
                ram,
            });
            Ok(exec::ParamIn::Array {
                port: arrays.len() as u32 - 1,
                kind,
                dims: sizes,
                ram,
            })
        }
        _ => {
            let Some(kind) = exec::kind_of(prog, ty, range) else {
                return Err(Refusal {
                    code: "L1200",
                    span,
                    message: format!("`{name}` has a type the FPGA target does not support yet"),
                });
            };
            ports.push(Port {
                name: name.to_string(),
                kind,
            });
            Ok(exec::ParamIn::Scalar(ports.len() as u32 - 1, kind))
        }
    }
}

/// Synthesizes the function `top` of a program: `ast` is the checked
/// program, `prog` its IR.
pub fn synthesize(
    ast: &crate::ast::Program,
    prog: &Program,
    top: &str,
    file: &str,
    options: &Options,
) -> Result<Design, Refusal> {
    let norm = top.to_ascii_lowercase();
    for name in &options.unroll {
        let lower = name.to_ascii_lowercase();
        if lower != "all" && !prog.loops.iter().any(|l| l.name.norm == lower) {
            return Err(Refusal {
                code: "L1208",
                span: Span::default(),
                message: format!("`--unroll {name}` names no loop of the program"),
            });
        }
    }
    let Some(&index) = prog.func_index.get(&norm) else {
        return Err(Refusal {
            code: "L1202",
            span: Span::default(),
            message: format!("there is no function `{top}` to synthesize"),
        });
    };
    let func = &prog.funcs[index as usize];
    if func.is_procedure {
        return Err(Refusal {
            code: "L1202",
            span: func.span,
            message: format!(
                "`{}` is a procedure: the FPGA target synthesizes a pure function",
                func.name
            ),
        });
    }
    // Whole numbers up to 128 bits are computed exactly (LN-1403); one
    // the program holds in 256 bits (LN-1940) is wider than any value the
    // target computes in.
    if let Some((span, w)) = prog.wider_than(crate::types::Width::W128) {
        return Err(Refusal {
            code: "L1204",
            span,
            message: format!(
                "a {w}-bit whole number is wider than the 128 bits the FPGA target computes in"
            ),
        });
    }
    let info = PortInfo {
        ast,
        func: ast.items.iter().find_map(|i| match i {
            crate::ast::Item::Function(f) if f.name.norm == norm => Some(f),
            _ => None,
        }),
    };
    let mut inputs = Vec::new();
    let mut arrays = Vec::new();
    let mut params = Vec::new();
    for k in 0..func.params as usize {
        let slot = &func.locals[k];
        params.push(port_of(
            prog,
            &info,
            &slot.name.text,
            &slot.ty,
            slot.range,
            slot.name.span,
            &mut inputs,
            &mut arrays,
            false,
            options.ram_from,
        )?);
    }
    if let Some(what) = exec::unsupported_type(&func.ty) {
        return Err(Refusal {
            code: "L1200",
            span: func.span,
            message: format!(
                "`{}` gives {what}, which is not supported on the FPGA target yet",
                func.name
            ),
        });
    }
    // Every type the reachable code computes with must be one the target
    // holds: a float anywhere is refused where it is.
    check_types(prog, index, false)?;
    let mut ctx = exec::Ctx::new(prog, index, params.clone(), options);
    let mut machine = ctx.machine()?;
    let mut timing = Vec::new();
    if let Some(mhz) = options.clock_mhz {
        let budget = clock_budget(mhz, &options.part);
        let crit = depth::critical(&machine);
        if crit.levels > budget && crit.division && !options.serial_divider {
            // The deepest path is a divider: one bit a cycle instead. A
            // design with no loop gets a clock, `start__flag` and
            // `done__flag`, as an HLS tool gives a function latency.
            let serial = Options {
                serial_divider: true,
                ..options.clone()
            };
            let mut ctx = exec::Ctx::new(prog, index, params, &serial);
            machine = ctx.machine()?;
            timing.push(
                "the divisions are one bit a cycle (as `--divider serial`), the deepest path being a divider"
                    .to_string(),
            );
        }
        // A design with no loop that misses the target becomes one that
        // takes a cycle a split, with `start__flag` and `done__flag`.
        let was_comb = machine.states.is_empty();
        let splits = pipeline::meet(&mut machine, budget);
        if splits > 0 {
            timing.push(format!(
                "{splits} cycle(s) split in two with registers between, each such pass a cycle longer"
            ));
            if was_comb {
                timing.push(
                    "the design has no loop, so the splits give it a clock, `start__flag` and `done__flag`"
                        .to_string(),
                );
            }
        }
        timing.push(clock_verdict(&machine, mhz, &options.part));
    }
    if machine.graph.too_wide {
        return Err(Refusal {
            code: "L1204",
            span: func.span,
            message: format!(
                "a value in `{}` needs more than 128 bits, which the FPGA target does not support",
                func.name
            ),
        });
    }
    let mut outputs = Vec::new();
    let mut result_array = None;
    match &func.ty {
        Type::Array(elem, _) if machine.result_mem.is_some() => {
            let mem = &machine.mems[machine.result_mem.unwrap() as usize];
            let kind = exec::kind_of(prog, elem, func.result_range).unwrap_or(mem.kind);
            result_array = Some(ArrayPort {
                name: func.name.clone(),
                kind,
                dims: mem.dims.clone(),
                ram: true,
            });
        }
        Type::Array(elem, _) => {
            let exec::Shape::Arr(dims, _) = &machine.result_shape else {
                return Err(Refusal {
                    code: "L1206",
                    span: func.span,
                    message: format!(
                        "the array `{}` gives has no size known when compiling",
                        func.name
                    ),
                });
            };
            let Some(kind) = exec::kind_of(prog, elem, func.result_range) else {
                return Err(Refusal {
                    code: "L1200",
                    span: func.span,
                    message: format!(
                        "`{}` gives a type the FPGA target does not support yet",
                        func.name
                    ),
                });
            };
            result_array = Some(ArrayPort {
                name: func.name.clone(),
                kind,
                dims: dims.clone(),
                ram: false,
            });
        }
        ty => {
            let mut no_arrays = Vec::new();
            port_of(
                prog,
                &info,
                &func.name,
                ty,
                func.result_range,
                func.span,
                &mut outputs,
                &mut no_arrays,
                true,
                0,
            )?;
        }
    }
    Ok(Design {
        file: file.to_string(),
        top: func.name.clone(),
        inputs,
        arrays,
        outputs,
        result_array,
        machine,
        ram_from: options.ram_from,
        conn_names: Vec::new(),
        timing,
    })
}

/// The levels a clock period allows on a part, by the estimate's delay a
/// level.
pub fn clock_budget(mhz: f64, part: &report::Part) -> u32 {
    let ns = 1000.0 / mhz - part.overhead_ns;
    (ns / part.ns_per_level).floor().max(1.0) as u32
}

/// Whether the estimate meets a clock target, and if not, where the
/// deepest path is and what takes most of it.
pub fn clock_verdict(m: &exec::Machine, mhz: f64, part: &report::Part) -> String {
    let budget = clock_budget(mhz, part);
    let crit = depth::critical(m);
    let est = 1000.0 / (part.overhead_ns + f64::from(crit.levels) * part.ns_per_level);
    let mut t = format!(
        "Clock target {mhz} MHz on {}: {budget} level(s) allowed at about {} ns a cycle and {} ns a level; the deepest cycle is {} level(s), about {est:.1} MHz, ",
        part.name, part.overhead_ns, part.ns_per_level, crit.levels
    );
    if crit.levels <= budget {
        t.push_str("so the estimate meets it.");
        return t;
    }
    t.push_str(&format!(
        "so the estimate misses it: the deepest path is in {}",
        depth::place(&crit.state, !m.states.is_empty())
    ));
    if let Some((what, k)) = &crit.main {
        t.push_str(&format!(", and {k} of its levels are {what}"));
    }
    let others: Vec<String> = crit
        .through
        .iter()
        .filter(|(w, _)| crit.main.as_ref().is_none_or(|(mw, _)| mw != w))
        .map(|(w, n)| {
            if *n == 1 {
                w.clone()
            } else {
                format!("{w} ({n} of them)")
            }
        })
        .collect();
    if !others.is_empty() {
        t.push_str(&format!(", through {}", others.join(", ")));
    }
    t.push('.');
    t
}

/// R115: a proven build has no run-time check left in the hardware
/// (L1205): neither one the IR keeps nor one the circuit's own widths
/// can't rule out.
pub fn proven_check(prog: &Program, top: &str, design: &Design) -> Result<(), Refusal> {
    if design.checks().is_empty() {
        return Ok(());
    }
    let func = &prog.funcs[prog.func_index[&top.to_ascii_lowercase()] as usize];
    Err(Refusal {
        code: "L1205",
        span: func.span,
        message: format!(
            "a proven FPGA build of `{}` still has {} run-time check(s) in the hardware: {}",
            func.name,
            design.checks().len(),
            design.checks().join("; ")
        ),
    })
}

/// Refuses the first instruction, in the function or one it calls, whose
/// type the FPGA target can't hold.
fn check_types(prog: &Program, top: u32, tasks: bool) -> Result<(), Refusal> {
    let mut seen = vec![false; prog.funcs.len()];
    let mut todo = vec![top];
    while let Some(f) = todo.pop() {
        if std::mem::replace(&mut seen[f as usize], true) {
            continue;
        }
        let info = &prog.funcs[f as usize];
        for pc in info.entry..info.end {
            if let crate::ir::Op::Call(g, _, _) = prog.code[pc as usize] {
                todo.push(g);
            }
            let ty = prog.ty(pc);
            if tasks && matches!(ty, Type::Connection(..)) {
                continue;
            }
            if let Some(what) = exec::unsupported_type(ty) {
                return Err(Refusal {
                    code: "L1200",
                    span: prog.spans[pc as usize],
                    message: format!("{what} is not supported on the FPGA target yet"),
                });
            }
        }
    }
    Ok(())
}

fn usage() -> ExitCode {
    eprintln!("usage: lane fpga <file.lane> [--top <function>] [-o out.v] [--vhdl] [--report] [--clock <50MHz>] [--part <part>] [--checks needed|all|none] [--target <target>] [--ram-from <n>] [--unroll <loop>] [--divider serial]");
    let names: Vec<&str> = report::PARTS.iter().map(|p| p.name).collect();
    eprintln!("parts: {}", names.join(", "));
    ExitCode::from(diag::exit::USAGE)
}

/// `lane fpga <file.lane> --top <function> [-o out.v] [--checks
/// needed|all|none] [--target <target>]`.
pub fn command(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut top = None;
    let mut output = None;
    let mut target = None;
    let mut proven = false;
    let mut vhdl = false;
    let mut want_report = false;
    let mut parts: Vec<report::Part> = Vec::new();
    let mut options = Options::default();
    let mut k = 0;
    while k < args.len() {
        match (args[k].as_str(), args.get(k + 1)) {
            ("--top", Some(t)) => top = Some(t.clone()),
            ("--ram-from", Some(n)) => match n.parse() {
                Ok(n) => options.ram_from = n,
                Err(_) => return usage(),
            },
            ("--unroll", Some(l)) => options.unroll.push(l.clone()),
            ("--divider", Some(d)) if d == "serial" => options.serial_divider = true,
            ("--divider", Some(d)) if d == "combinational" => options.serial_divider = false,
            ("-o", Some(o)) => output = Some(o.clone()),
            ("--target", Some(t)) => target = Some(t.clone()),
            ("--clock", Some(c)) => match report::parse_clock(c) {
                Some(mhz) => options.clock_mhz = Some(mhz),
                None => {
                    eprintln!("error: `--clock {c}` is not a clock rate: write `--clock 50MHz`, `--clock 500kHz` or `--clock 20ns`");
                    return usage();
                }
            },
            ("--part", Some(p)) => match report::part(p) {
                Some(p) => parts.push(p),
                None => {
                    eprintln!("error: `--part {p}` is not a part lane knows");
                    return usage();
                }
            },
            // `--checks none`: hardware with no run-time check; `all`
            // keeps every one (LN-1334).
            ("--checks", _) | ("--proven", _) | ("--keep-checks", _) | ("--audit-checks", _) => {
                match crate::checks_option::read(args, k) {
                    Some(Ok(checks)) => {
                        proven = checks.proven();
                        checks.apply();
                    }
                    Some(Err(message)) => {
                        eprintln!("{message}");
                        return ExitCode::from(crate::diag::exit::USAGE);
                    }
                    None => return usage(),
                }
            }
            ("--vhdl", _) => {
                vhdl = true;
                k += 1;
                continue;
            }
            ("--report", _) => {
                want_report = true;
                k += 1;
                continue;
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
    if let Some(p) = parts.first() {
        options.part = *p;
    }
    if parts.is_empty() {
        parts = vec![report::PARTS[0], report::PARTS[2]];
    }
    let source = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let project_options = crate::project::Options { target, proven };
    let loaded =
        match crate::project::load_with(std::path::Path::new(&file), &source, &project_options) {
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
    let program = if proven {
        crate::native::proven_program(&loaded.program)
    } else {
        loaded.program.clone()
    };
    let lowered = crate::ir::lower(&program);
    let Some(top) = top else {
        // No `--top`: the program's tasks, if its bakery block has any.
        let Some(system) = &loaded.system else {
            eprintln!("lane fpga needs `--top <function>`: the function to synthesize (or a program whose bakery block has tasks)");
            return usage();
        };
        let design = match system::synthesize_system(&program, &lowered, system, &file, &options) {
            Ok(d) => d,
            Err(r) => {
                eprint!("{}", loaded.sources.render(&r.diagnostic()));
                return ExitCode::from(diag::exit::COMPILE);
            }
        };
        let verilog = design.verilog();
        if want_report {
            let estimates: Vec<String> = design
                .steps
                .iter()
                .map(|s| format!("{}: {}", s.task, s.design.estimate()))
                .collect();
            print_report(
                &verilog,
                &design.name,
                &parts,
                &estimates.join("\n  "),
                options.clock_mhz,
            );
        }
        return write_out(output, if vhdl { design.vhdl() } else { verilog });
    };
    let design = match synthesize(&program, &lowered, &top, &file, &options) {
        Ok(d) => d,
        Err(r) => {
            eprint!("{}", loaded.sources.render(&r.diagnostic()));
            return ExitCode::from(diag::exit::COMPILE);
        }
    };
    if proven {
        if let Err(r) = proven_check(&lowered, &top, &design) {
            eprint!("{}", loaded.sources.render(&r.diagnostic()));
            return ExitCode::from(diag::exit::COMPILE);
        }
    }
    for t in &design.timing {
        if t.starts_with("Clock target") && !want_report {
            eprintln!("{t}");
        }
    }
    if want_report {
        let mut estimate = design.estimate();
        for t in &design.timing {
            estimate.push_str("\n  ");
            estimate.push_str(t);
        }
        print_report(
            &design.verilog(),
            &design.top,
            &parts,
            &estimate,
            options.clock_mhz,
        );
    }
    write_out(
        output,
        if vhdl {
            design.vhdl()
        } else {
            design.verilog()
        },
    )
}

/// `--report` (LN-2059): the cells and clock rate for each part, from
/// Yosys and nextpnr when they are installed, and the estimate. Written
/// to standard error, as standard output may hold the design.
fn print_report(
    verilog: &str,
    top: &str,
    parts: &[report::Part],
    estimate: &str,
    clock: Option<f64>,
) {
    let runs = report::run(verilog, top, parts, clock);
    eprint!("{}", report::text(top, runs.as_deref(), estimate, clock));
}

/// Writes the Verilog to `output`, or to standard output.
fn write_out(output: Option<String>, text: String) -> ExitCode {
    match output {
        Some(path) => {
            if let Err(e) = std::fs::write(&path, text) {
                eprintln!("error: cannot write {path}: {e}");
                return ExitCode::from(diag::exit::CANT_CREATE);
            }
        }
        None => print!("{text}"),
    }
    ExitCode::SUCCESS
}
