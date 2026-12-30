//! Links (LN-1360): a connection between two programs of one project, a
//! value one ECU sends another over a bus. A `link` block names both ends
//! and the medium:
//!
//! ```text
//! link demand {
//!     from: ecus::brake::demand__percent_i_shared,
//!     to: ecus::engine::demand__percent_i_shared,
//!     latency: 2__milliseconds_i,
//! }
//! ```
//!
//! Each end is a shared value or channel of its program, declared in the
//! bakery as any other, and the two are named alike, so they agree in kind
//! and in what they carry (L1361); the steps of both programs declare one
//! range, which is checked by compiling the other program too (L1361).
//! The link is the reading end's writer, so the reading program marks
//! nothing `outside`, and the writing end's reader, so the writer's L0857
//! is met. `to: outside,` says the world outside the project reads it, a
//! bus frame to an ECU not written in Lane (LN-2163). A value arrives
//! `latency` after the writer's publication becomes visible at its
//! deadline (LN-503), or after an item is sent.
//!
//! **Running both** (LN-2164): a test program of one end names the other,
//! `with: ecus::brake,`, and its scenario then drives both programs in one
//! logical time, each on a VM of its own, every value crossing its link
//! after the latency (`run.rs`). Without `with`, the scenario plays the
//! other program: it writes the reading end, as it writes a value from
//! outside.
//!
//! How others do it: ARINC 653's configuration joins two partitions'
//! ports in a connection table kept apart from the partitions, and checks
//! that the two ports agree in message size; AUTOSAR's system description
//! maps a sender's and a receiver's data elements to one signal of a
//! frame, and its tools check that their types agree; Simulink's System
//! Composer connects two components' ports in an architecture model.
//! Lane's `link` is the connection table's row, checked against the code
//! of both programs.

use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use super::wiring::{Partner, Route, System, Times};
use crate::ast::Program;
use crate::bakery::{Bakery, Connection, Link, Written};
use crate::diag::Diagnostic;
use crate::names::{self, ConnKind};
use crate::span::Span;

/// The word a link's `to` takes for the world outside the project.
pub const OUTSIDE: &str = "outside";

/// One end of a link, as the bakery writes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// `to: outside,`: the world outside the project (LN-2163).
    Outside,
    /// A connection of a program: `ecus::brake::demand__percent_i_shared`.
    Conn { program: String, conn: String },
    /// A name that is neither.
    Bad,
}

/// What a link's end names.
pub fn end(w: &Written<String>) -> End {
    if w.value == OUTSIDE {
        return End::Outside;
    }
    match w.value.rsplit_once("::") {
        Some((program, conn)) if !program.is_empty() && !conn.is_empty() => End::Conn {
            program: program.to_string(),
            conn: conn.to_string(),
        },
        _ => End::Bad,
    }
}

impl End {
    /// Whether it is the connection `conn` of the program `program`.
    pub fn is(&self, program: &str, conn: &str) -> bool {
        matches!(self, End::Conn { program: p, conn: c } if p == program && c == conn)
    }
}

/// The link whose writing end is the connection `conn` of `program`.
pub fn out_of<'b>(b: &'b Bakery, program: &str, conn: &str) -> Option<&'b Link> {
    b.links.iter().find(|l| end(&l.from).is(program, conn))
}

/// The link whose reading end is the connection `conn` of `program`, and
/// the program that writes it.
pub fn into<'b>(b: &'b Bakery, program: &str, conn: &str) -> Option<(&'b Link, String)> {
    b.links.iter().find_map(|l| {
        if !end(&l.to).is(program, conn) {
            return None;
        }
        match end(&l.from) {
            End::Conn { program, .. } => Some((l, program)),
            _ => None,
        }
    })
}

/// Whether a link joins the programs `a` and `b`, either way.
pub fn joins(bakery: &Bakery, a: &str, b: &str) -> bool {
    bakery.links.iter().any(|l| {
        let ends = [end(&l.from), end(&l.to)];
        let of = |p: &str| {
            ends.iter()
                .any(|e| matches!(e, End::Conn { program, .. } if program == p))
        };
        of(a) && of(b)
    })
}

type Report<'r> = dyn FnMut(&'static str, Span, String, String) + 'r;

/// The connection a link's end names, reported if it names none (L1360).
fn resolve<'b>(
    b: &'b Bakery,
    l: &Link,
    w: &Written<String>,
    key: &str,
    report: &mut Report<'_>,
) -> Option<(String, &'b Connection)> {
    let (program, conn) = match end(w) {
        End::Outside if key == "from" => {
            report(
                "L1360",
                w.span,
                format!("the link `{}` comes `from: outside`", l.name.value),
                "a value the world outside writes is marked `outside: true,` in its reader's `shared` or `channel` block; a link's `from` is a connection a program writes".to_string(),
            );
            return None;
        }
        End::Outside => return None,
        End::Bad => {
            report(
                "L1360",
                w.span,
                format!("`{key}: {}` names no program's connection", w.value),
                "a link's end is a program's path and its connection's name, joined by `::`: `ecus::brake::demand__percent_i_shared`; `to: outside,` names the world outside the project".to_string(),
            );
            return None;
        }
        End::Conn { program, conn } => (program, conn),
    };
    if b.program(&program).is_none_or(|p| p.clock.is_none()) {
        report(
            "L1360",
            w.span,
            format!(
                "the link `{}` names `{program}`, which is no program with tasks",
                l.name.value
            ),
            "a link joins connections of two programs with tasks, each a `program` block with a `clock`".to_string(),
        );
        return None;
    }
    let Some(c) = b
        .connections
        .iter()
        .find(|c| c.program.value == program && c.name.value == conn)
    else {
        report(
            "L1360",
            w.span,
            format!("`{program}` has no shared value or channel `{conn}`"),
            "each end is declared as its program's own `shared` or `channel` block, which its steps use by name, and the link joins two that are".to_string(),
        );
        return None;
    };
    if c.kind == ConnKind::Device {
        report(
            "L1360",
            w.span,
            format!("`{conn}` is a device, a register of `{program}`'s chip"),
            "a link joins shared values or channels; a register is its own program's (LN-561)"
                .to_string(),
        );
        return None;
    }
    if c.outside {
        report(
            "L1362",
            c.name.span,
            format!(
                "`{conn}` of `{program}` is an end of the link `{}`, and is marked `outside`",
                l.name.value
            ),
            "a linked value's other end is the other program, not the world outside: remove `outside: true,`".to_string(),
        );
    }
    Some((program, c))
}

/// The bakery's links on their own (`bakery::parse`): each end a shared
/// value or channel of a program with tasks (L1360), the two named alike
/// in two programs (L1361, L1362), and one link into each reading end
/// (L1362).
pub fn check_bakery(b: &Bakery) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut report = |code: &'static str, span: Span, message: String, help: String| {
        diags.push(Diagnostic::error(code, span, message).with_help(help));
    };
    let mut into: Vec<(String, u32)> = Vec::new();
    for l in &b.links {
        let from = resolve(b, l, &l.from, "from", &mut report);
        let to = resolve(b, l, &l.to, "to", &mut report);
        if let (Some((pf, cf)), Some((pt, ct))) = (&from, &to) {
            if pf == pt {
                report(
                    "L1362",
                    l.to.span,
                    format!("the link `{}` joins `{pf}` to itself", l.name.value),
                    "within one program, steps share a connection by its name alone; a link joins two programs".to_string(),
                );
            } else if cf.name.value != ct.name.value {
                let why = match (
                    names::connection_of(&cf.name.value),
                    names::connection_of(&ct.name.value),
                ) {
                    (Some((kf, _)), Some((kt, _))) if kf != kt => {
                        format!("one is a {} and the other a {}", kf.noun(), kt.noun())
                    }
                    (Some((_, uf)), Some((_, ut))) if uf != ut => {
                        format!("one carries `__{uf}` and the other `__{ut}`")
                    }
                    _ => "their names differ".to_string(),
                };
                report(
                    "L1361",
                    l.to.span,
                    format!(
                        "the link `{}` joins `{}` to `{}`: {why}",
                        l.name.value, cf.name.value, ct.name.value
                    ),
                    "a link's two ends are one value seen from two programs, so they have one name, which says what they carry and whether they are a shared value or a channel: name both alike".to_string(),
                );
            }
        }
        if let Some((pt, ct)) = &to {
            let key = format!("{pt}::{}", ct.name.value);
            match into.iter().find(|(k, _)| *k == key) {
                Some((_, line)) => report(
                    "L1362",
                    l.to.span,
                    format!("`{key}` is the reading end of two links"),
                    format!("a connection has one writer (LN-502), and the link on line {line} is it: one program sends a value, and any number of links may carry it from there"),
                ),
                None => into.push((key, l.to.span.line)),
            }
        }
    }
    diags
}

thread_local! {
    /// Set while the other end's program is loaded, so its own links don't
    /// load this one again.
    static JOINING: Cell<bool> = const { Cell::new(false) };
}

/// Where a project's programs are: the root as shown, and as read.
pub struct Root<'a> {
    pub shown: &'a Path,
    pub canonical: &'a Path,
}

/// The program `name` of the bakery, loaded on its own, without its own
/// links' checks.
fn load_other(b: &Bakery, root: &Root, name: &str) -> Option<crate::project::Loaded> {
    let q = b.program(name)?;
    let path = q
        .path
        .value
        .iter()
        .fold(root.shown.to_path_buf(), |at, part| at.join(part))
        .with_extension("lane");
    let text = std::fs::read_to_string(root.canonical.join(q.file())).ok()?;
    JOINING.with(|j| j.set(true));
    let loaded = crate::project::load(&path, &text).ok();
    JOINING.with(|j| j.set(false));
    loaded
}

/// Check `system`'s links against the programs at their other ends, and
/// for a test program that names one with `with`, join that program's
/// system to it, to run together (LN-1360): each link's latency converts
/// exactly to the clock (L0863), its two ends have one range (L1361), and
/// the program run alongside checks and counts time in the same unit, and
/// writes what the scenario doesn't (L1363). `program` is the checked
/// program; `file` is the bakery's.
pub fn join(
    system: &mut System,
    program: &Program,
    b: &Bakery,
    file: &str,
    root: &Root,
    with: Option<&Written<String>>,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if JOINING.with(Cell::get) {
        return diags;
    }
    let mut report = |code: &'static str, span: Span, message: String, help: String| {
        let mut d = Diagnostic::error(code, span, message).with_help(help);
        d.file = Some(file.to_string());
        diags.push(d);
    };
    let shown = system.program.clone();
    let times = Times::new(program, &system.clock);
    let mut others: Vec<(String, Option<crate::project::Loaded>)> = Vec::new();
    let mut latency: Vec<(usize, i64)> = Vec::new();
    for (n, l) in b.links.iter().enumerate() {
        let (f, t) = (end(&l.from), end(&l.to));
        let (mine, theirs) = match (&f, &t) {
            (End::Conn { program, conn }, other) if *program == shown => (conn.clone(), other),
            (other, End::Conn { program, conn }) if *program == shown => (conn.clone(), other),
            _ => continue,
        };
        if let Some(times) = &times {
            match times.ticks(&l.latency) {
                Ok(ticks) => latency.push((n, ticks)),
                Err(why) => report(
                    "L0863",
                    l.latency.span,
                    why,
                    format!("every time in the bakery converts exactly to the clock's unit, `{}`: write the link's latency in a unit that does (R25)", times.base),
                ),
            }
        }
        let End::Conn {
            program: other,
            conn: theirs,
        } = theirs
        else {
            continue;
        };
        if !others.iter().any(|(p, _)| p == other) {
            others.push((other.clone(), load_other(b, root, other)));
        }
        let Some(os) = others
            .iter()
            .find(|(p, _)| p == other)
            .and_then(|(_, l)| l.as_ref())
            .and_then(|l| l.system.as_ref())
        else {
            continue;
        };
        let range =
            |s: &System, c: &str| s.conns.iter().find(|x| x.name == c).and_then(|x| x.range);
        let (a, z) = (range(system, &mine), range(os, theirs));
        if a != z {
            let shown_range = |r: Option<(i128, i128)>| {
                r.map_or("no range".to_string(), |(lo, hi)| {
                    format!("the range {lo} to {hi}")
                })
            };
            report(
                "L1361",
                l.to.span,
                format!(
                    "the link `{}` joins `{mine}` with {} in `{shown}` to one with {} in `{other}`",
                    l.name.value,
                    shown_range(a),
                    shown_range(z)
                ),
                "the writer proves each value it sends is in its range, and the reader relies on that range: the steps of both programs declare one (L0858, LN-1263)".to_string(),
            );
        }
    }
    // The program run alongside (LN-2164).
    let Some(w) = with else { return diags };
    let partner_name = w.value.clone();
    if !others.iter().any(|(p, _)| *p == partner_name) {
        others.push((partner_name.clone(), load_other(b, root, &partner_name)));
    }
    let Some(loaded) = others
        .iter()
        .find(|(p, _)| *p == partner_name)
        .and_then(|(_, l)| l.as_ref())
    else {
        return diags;
    };
    let Some(theirs) = loaded.system.as_ref() else {
        report(
            "L1363",
            w.span,
            format!("`{partner_name}` has errors, so it can't run with `{shown}`"),
            format!(
                "check it on its own: `lane check {}.lane`",
                partner_name.replace("::", "/")
            ),
        );
        return diags;
    };
    if theirs.base != system.base {
        report(
            "L1363",
            w.span,
            format!(
                "`{partner_name}` counts time in `{}` and `{shown}` in `{}`",
                theirs.base, system.base
            ),
            "two programs run together share one logical time, so their clocks are readings of one unit (two ECUs' clocks that drift apart are LN-2166)".to_string(),
        );
        return diags;
    }
    let side = |p: &str| {
        if p == shown {
            Some(0)
        } else if p == partner_name {
            Some(1)
        } else {
            None
        }
    };
    let mut routes = Vec::new();
    for (n, ticks) in latency {
        let l = &b.links[n];
        let (
            End::Conn {
                program: pf,
                conn: cf,
            },
            End::Conn {
                program: pt,
                conn: ct,
            },
        ) = (end(&l.from), end(&l.to))
        else {
            continue;
        };
        let (Some(sf), Some(st)) = (side(&pf), side(&pt)) else {
            continue;
        };
        let index = |s: usize, c: &str| {
            let sys = if s == 0 { &*system } else { theirs };
            sys.conns.iter().position(|x| x.name == c)
        };
        let (Some(i), Some(j)) = (index(sf, &cf), index(st, &ct)) else {
            continue;
        };
        routes.push(Route {
            link: l.name.value.clone(),
            from: (sf, i),
            to: (st, j),
            latency: ticks,
        });
    }
    system.partners.push(Partner {
        system: theirs.clone(),
        ir: Rc::new(crate::ir::lower(&loaded.program)),
    });
    system.routes = routes;
    // The scenario writes no value the program alongside sends.
    for (name, span) in super::wiring::scenario_writes(program) {
        if let Some((l, writer)) = into(b, &shown, &name) {
            if writer == partner_name {
                let mut d = Diagnostic::error(
                    "L1363",
                    span,
                    format!("`{name}` is sent by `{writer}` over the link `{}`, which runs with this test, so the scenario can't write it", l.name.value),
                )
                .with_help("each connection has one writer (LN-502): with `with`, the other program writes it; without, the scenario plays that program and writes it");
                d.file = None;
                diags.push(d);
            }
        }
    }
    diags
}
