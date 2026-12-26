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

mod exec;
pub mod graph;
mod verilog;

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
            _ => "a proven FPGA build has no run-time check: prove it, or build without `--proven`",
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

/// A synthesized function.
pub struct Design {
    pub file: String,
    pub top: String,
    pub inputs: Vec<Port>,
    pub output: Port,
    pub machine: exec::Machine,
}

impl Design {
    /// Whether the design is a state machine (it has a loop).
    pub fn sequential(&self) -> bool {
        !self.machine.states.is_empty()
    }

    /// The run-time checks the hardware keeps, in words.
    pub fn checks(&self) -> &[String] {
        &self.machine.checks
    }

    pub fn verilog(&self) -> String {
        verilog::write(self)
    }
}

/// Synthesizes the function `top` of a lowered program.
pub fn synthesize(prog: &Program, top: &str, file: &str) -> Result<Design, Refusal> {
    let norm = top.to_ascii_lowercase();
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
    let mut inputs = Vec::new();
    for k in 0..func.params as usize {
        let info = &func.locals[k];
        if let Some(what) = exec::unsupported_type(&info.ty) {
            return Err(Refusal {
                code: "L1200",
                span: info.name.span,
                message: format!(
                    "`{}` is {what}, which is not supported on the FPGA target yet",
                    info.name.text
                ),
            });
        }
        if matches!(info.ty, crate::types::Type::Array(..)) {
            return Err(Refusal {
                code: "L1201",
                span: info.name.span,
                message: format!(
                    "`{}` is an array parameter: the top function's parameters are single values on the FPGA target yet",
                    info.name.text
                ),
            });
        }
        let Some(kind) = exec::kind_of(prog, &info.ty, info.range) else {
            return Err(Refusal {
                code: "L1200",
                span: info.name.span,
                message: format!(
                    "`{}` has a type the FPGA target does not support yet",
                    info.name.text
                ),
            });
        };
        inputs.push(Port {
            name: info.name.text.clone(),
            kind,
        });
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
    let Some(out_kind) = exec::kind_of(prog, &func.ty, func.result_range) else {
        return Err(Refusal {
            code: "L1200",
            span: func.span,
            message: format!(
                "`{}` gives a type the FPGA target does not support yet",
                func.name
            ),
        });
    };
    if matches!(func.ty, crate::types::Type::Array(..)) {
        return Err(Refusal {
            code: "L1201",
            span: func.span,
            message: format!(
                "`{}` gives an array: the top function's result is a single value on the FPGA target yet",
                func.name
            ),
        });
    }
    // Every type the reachable code computes with must be one the target
    // holds: a float anywhere is refused where it is.
    check_types(prog, index)?;
    let mut ctx = exec::Ctx::new(prog, index, inputs.iter().map(|p| p.kind).collect());
    let machine = ctx.machine()?;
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
    Ok(Design {
        file: file.to_string(),
        top: func.name.clone(),
        inputs,
        output: Port {
            name: func.name.clone(),
            kind: out_kind,
        },
        machine,
    })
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
fn check_types(prog: &Program, top: u32) -> Result<(), Refusal> {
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
            if let Some(what) = exec::unsupported_type(prog.ty(pc)) {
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
    eprintln!("usage: lane fpga <file.lane> --top <function> [-o out.v] [--proven] [--keep-checks] [--target <target>]");
    ExitCode::from(diag::exit::USAGE)
}

/// `lane fpga <file.lane> --top <function> [-o out.v] [--proven]
/// [--keep-checks] [--target <target>]`.
pub fn command(args: &[String]) -> ExitCode {
    let mut file = None;
    let mut top = None;
    let mut output = None;
    let mut target = None;
    let mut proven = false;
    let mut k = 0;
    while k < args.len() {
        match (args[k].as_str(), args.get(k + 1)) {
            ("--top", Some(t)) => top = Some(t.clone()),
            ("-o", Some(o)) => output = Some(o.clone()),
            ("--target", Some(t)) => target = Some(t.clone()),
            ("--proven", _) => {
                proven = true;
                k += 1;
                continue;
            }
            ("--keep-checks", _) => {
                crate::ranges::set_keep_checks(true);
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
    let Some(top) = top else {
        eprintln!("lane fpga needs `--top <function>`: the function to synthesize");
        return usage();
    };
    let Some(file) = file else {
        return usage();
    };
    let source = match std::fs::read_to_string(&file) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read `{file}`: {e}");
            return ExitCode::from(diag::exit::NO_INPUT);
        }
    };
    let options = crate::project::Options { target, proven };
    let loaded = match crate::project::load_with(std::path::Path::new(&file), &source, &options) {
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
    let design = match synthesize(&lowered, &top, &file) {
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
    let text = design.verilog();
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
