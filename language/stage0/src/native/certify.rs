//! `--proven` (R115): a proven build refuses to build while any
//! run-time check remains unproven, and lists each one.
//!
//! "Unproven" is what the listing's catalogue counts as kept: every
//! failure path the back end left in the code (a range, bounds,
//! overflow, division, conversion, length, contract, or file check), and
//! every statement that stops the program each time it runs. The checks
//! the back end left out (R100) are proven and don't count. A development
//! build is unchanged, and a proven build that passes writes the same
//! executable as a development build (R110: proofs change no code).
//!
//! Each unproven check becomes an error, L0853, with its file, line, kind,
//! and why it couldn't be proven, so `--format json` gives them as JSON
//! diagnostics like every other error.
//!
//! A failure that comes from the world outside the program (a file that
//! can't be opened, read, or written) is not a check: a built-in that
//! gives an outcome (`open_file`, `read_chunk`, `write_file`) hands it to
//! the program, which handles it, so it doesn't count (R100: validation
//! where a value enters is live code). A built-in that stops the program
//! on such a failure instead (`read_file` on a missing file) can't be
//! proven not to: a proven build doesn't allow it (L0872), and the error
//! names the built-in that gives an outcome instead (LN-223). SPARK
//! likewise keeps input validation as ordinary code with its own proof
//! obligations, and DO-178C asks for robustness to abnormal inputs, not
//! for a run-time stop.

use super::listing::Trace;
use crate::ast::{Block, Expr, ExprKind, Function, Item, Program, Proof, ProofKind, StmtKind};
use crate::diag::Diagnostic;
use crate::ranges::{CheckEntry, ContractKind, Iv, Obligation, Report};
use crate::span::Span;

/// One check a proven build can't accept.
#[derive(Debug, Clone)]
pub struct Unproven {
    pub code: &'static str,
    pub span: Span,
    /// A statement that stops every time it runs, rather than a check.
    pub stop: bool,
}

impl Unproven {
    /// The kind of check, in a word or two.
    pub fn kind(&self) -> &'static str {
        if self.stop {
            return "stop";
        }
        kind(self.code)
    }
}

/// The kind of a check, by its diagnostic code (the listing's
/// `CHK-...` names, in words).
pub fn kind(code: &str) -> &'static str {
    match code {
        "L0620" => "text fits",
        "L1001" => "bounds",
        "L1002" => "division",
        "L1008" => "file",
        "L1009" => "overflow",
        "L1011" => "length",
        "L1013" => "precondition",
        "L1014" => "postcondition",
        "L1015" => "shift",
        "L1017" => "bit width",
        "L1018" => "full collection",
        "L1019" => "character code",
        "L1020" => "range",
        "L1110" => "square root",
        _ => "other",
    }
}

/// The built-ins that stop the program when the outside world fails them
/// (LN-223): the name, the code of that stop, and what to use instead.
const STOPPING: &[(&str, &str, &str)] = &[
    (
        "read_file",
        "L1008",
        "read the file with `open_file` and `read_chunk`, whose outcomes (`FAILED__OPEN_RESULT`, `FAILED__READ_RESULT`) the program handles",
    ),
    (
        "file_length",
        "L1008",
        "open the file with `open_file` and add up the sizes `read_chunk` gives, handling their outcomes",
    ),
    (
        "argument",
        "L1011",
        "no built-in gives an argument longer than 65,536 bytes as an outcome yet (LN-360)",
    ),
];

/// A call of a built-in a proven build doesn't allow (L0872).
#[derive(Debug, Clone)]
pub struct NotAllowed {
    pub builtin: &'static str,
    pub span: Span,
}

/// Every call of a built-in in `STOPPING`, by position.
pub fn stopping_calls(program: &Program) -> Vec<NotAllowed> {
    struct Find(Vec<NotAllowed>);
    impl crate::walk::VisitMut for Find {
        fn expr(&mut self, e: &mut Expr) {
            if let ExprKind::Call { callee, .. } = &e.kind {
                if let Some((name, _, _)) = STOPPING.iter().find(|s| s.0 == callee.norm) {
                    self.0.push(NotAllowed {
                        builtin: name,
                        span: e.span,
                    });
                }
            }
            crate::walk::walk_expr(self, e);
        }
    }
    let mut find = Find(Vec::new());
    crate::walk::walk_items(&mut find, &mut program.items.clone());
    find.0
}

/// Every check kept in the code, in the order the code holds them, and
/// every stop decided when compiling; and apart, the calls of built-ins
/// that stop on an outside failure (each once), whose stops these are.
pub fn unproven(trace: &Trace, calls: &[NotAllowed]) -> (Vec<Unproven>, Vec<NotAllowed>) {
    let mut refused: Vec<NotAllowed> = Vec::new();
    let mut out: Vec<Unproven> = Vec::new();
    for &(_, code, span) in &trace.stubs {
        let call = calls
            .iter()
            .find(|c| c.span == span && STOPPING.iter().any(|s| s.0 == c.builtin && s.1 == code));
        match call {
            Some(c) => {
                if !refused.iter().any(|r| r.span == c.span) {
                    refused.push(c.clone());
                }
            }
            None => out.push(Unproven {
                code,
                span,
                stop: false,
            }),
        }
    }
    refused.sort_by_key(|r| (r.span.file, r.span.line, r.span.col));
    out.extend(trace.stops.iter().map(|&(code, span)| Unproven {
        code,
        span,
        stop: true,
    }));
    out.sort_by_key(|u| (u.span.file, u.span.line, u.span.col, u.code));
    (out, refused)
}

/// The calls a proven build doesn't allow, as errors (L0872).
pub fn refusals(list: &[NotAllowed]) -> Vec<Diagnostic> {
    list.iter()
        .map(|r| {
            let (_, code, instead) = STOPPING
                .iter()
                .find(|s| s.0 == r.builtin)
                .expect("a stopping built-in");
            Diagnostic::error(
                "L0872",
                r.span,
                format!(
                    "`{}` stops the program ({code}) when the world outside fails it, so a proven build doesn't allow it",
                    r.builtin
                ),
            )
            .with_help(format!("{instead} (LN-223)"))
        })
        .collect()
}

/// Why the check couldn't be proven: for a range check, the stored
/// value's interval against the range (`lane ranges`); for the others,
/// what stage 0 can prove of that kind and this check is not.
pub fn why(u: &Unproven, ranges: &Report) -> String {
    if u.stop {
        return format!(
            "this statement stops the program with {} every time it runs (known when compiling)",
            u.code
        );
    }
    let what = match u.code {
        "L1009" => Some(Obligation::Fits),
        "L1002" => Some(Obligation::Divisor),
        "L1001" => Some(Obligation::Index),
        "L1110" => Some(Obligation::Root),
        _ => None,
    };
    if let Some(p) = what.and_then(|w| ranges.proof_entry(u.span, w)) {
        if p.proof.is_none() && !p.why.is_empty() {
            return p.why.clone();
        }
    }
    // A bounds check is at the whole indexing expression: the first index
    // of it not proved.
    if u.code == "L1001" {
        if let Some(p) = ranges
            .proofs
            .iter()
            .find(|p| p.outer == Some(u.span) && p.proof.is_none() && !p.why.is_empty())
        {
            return p.why.clone();
        }
        if let Some(p) = ranges.proof_entry(u.span, Obligation::Argument) {
            if p.proof.is_none() {
                return p.why.clone();
            }
        }
        if let Some(w) = ranges.view_whys.get(&u.span) {
            return w.clone();
        }
    }
    match u.code {
        "L1020" => match ranges
            .checks
            .iter()
            .chain(&ranges.module_checks)
            .find(|c| c.kept && c.span == u.span)
        {
            Some(c) if !c.hint.is_empty() => format!("{}; {}", range_why(c), c.hint),
            Some(c) => range_why(c),
            None => "the stored value's range isn't known to lie inside the declared range".into(),
        },
        "L1001" => "the index or the view's bounds aren't proved inside the array: the ranges (`lane ranges`) don't bound them by its size".into(),
        "L1002" => "the divisor's range (`lane ranges`) may include zero".into(),
        "L1008" => "`read_file` stops the program when the file can't be read; that failure comes from outside the program, so only a file read that gives an outcome (`open_file`) can be handled".into(),
        "L1009" => "the operands' ranges (`lane ranges`) don't prove the result fits 64 bits".into(),
        "L1011" => "two lengths are compared when the program runs (an array stored or passed whole, or a view's length)".into(),
        "L1013" | "L1014" => "contracts are checked when the program runs; stage 0 has no prover for them (LN-150)".into(),
        "L1015" => "the shift amount may be negative".into(),
        "L1017" => "the value may not fit the bit pattern's width".into(),
        "L1018" => "the collection may be full when an item is added (LN-032)".into(),
        "L1019" => "the character code may be outside 0..127".into(),
        "L1110" => "the operand may be below zero: floats have no ranges yet (LN-623)".into(),
        "L0620" => "the text may be longer than the array it is stored in".into(),
        _ => "stage 0 can't prove this check never fails".into(),
    }
}

fn range_why(c: &CheckEntry) -> String {
    match c.interval {
        Some(iv) if iv == Iv::full() => format!(
            "the range of `{}` isn't known, and {} holds {}",
            c.value,
            c.dest,
            c.range.show()
        ),
        Some(iv) => format!(
            "`{}` may be {}, but {} holds {}",
            c.value,
            iv.show(),
            c.dest,
            c.range.show()
        ),
        None => format!("`{}` stored into {}", c.value, c.dest),
    }
}

/// The help for each kind: what would make the check provable.
fn fix(u: &Unproven) -> &'static str {
    if u.stop {
        return "remove the statement, or the value that makes it stop";
    }
    match u.code {
        "L1020" => "declare ranges that prove the value fits (on the values it is computed from), or check it where it enters the program (R100)",
        "L1001" => "bound the index by the array's size: a declared range, a condition or guard before it (`if i < SIZE`, `leave ... if i >= SIZE`), or a for-each over the array",
        "L1009" => "declare ranges on the values it is computed from, narrow them with a condition or guard, or bound the loop that changes them (R86)",
        "L1002" => "divide by a constant, or by a value whose range excludes zero (a declared range, or a condition such as `if d > 0`)",
        "L1008" => "read the file with `open_file` and `read_chunk` and handle their outcomes (LN-223)",
        "L1110" => "take the square root of a value never below zero: a square (`x * x`), a sum, product or quotient of such values, a constant at least zero, or another square root",
        _ => "make the check provable, or build with `--checks needed` while developing",
    }
}

/// The routines a build compiles: the main procedure, and every routine it calls,
/// directly or not.
pub fn reached<'p>(program: &'p Program, entry: &str) -> Vec<&'p Function> {
    let funcs: std::collections::HashMap<&str, &Function> = program
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Function(f) => Some((f.name.norm.as_str(), f)),
            _ => None,
        })
        .collect();
    struct Calls(Vec<String>);
    impl crate::walk::VisitMut for Calls {
        fn expr(&mut self, e: &mut Expr) {
            match &e.kind {
                ExprKind::Call { callee, .. } => self.0.push(callee.norm.clone()),
                ExprKind::MethodCall { method, .. } => self.0.push(method.norm.clone()),
                _ => {}
            }
            crate::walk::walk_expr(self, e);
        }
    }
    let mut seen: Vec<&Function> = Vec::new();
    let mut todo = vec![entry.to_ascii_lowercase()];
    while let Some(name) = todo.pop() {
        let Some(&f) = funcs.get(name.as_str()) else {
            continue;
        };
        if seen.iter().any(|s| std::ptr::eq(*s, f)) {
            continue;
        }
        seen.push(f);
        let mut calls = Calls(Vec::new());
        crate::walk::walk_function(&mut calls, &mut f.clone());
        todo.extend(calls.0);
    }
    seen
}

/// The proof lines a proven build must prove and stage 0 can't yet, as
/// errors (LN-552): each `-- ensures` not shown at every `return`, and
/// every loop's and
/// variable's line (L0917); and each public routine of a module with no
/// `-- derives` line (L0916, LN-544). Only for the routines the build
/// compiles.
pub fn proof_lines(program: &Program, entry: &str) -> Vec<Diagnostic> {
    let reached = reached(program, entry);
    let inside = |s: Span| {
        reached.iter().any(|f| {
            f.span.file == s.file
                && (f.span.line, f.span.col) <= (s.line, s.col)
                && (s.line, s.col) <= (f.span.end_line, f.span.end_col)
        })
    };
    let mut out = Vec::new();
    for c in &program.ranges.contracts {
        if c.proof.is_some() || !inside(c.span) {
            continue;
        }
        out.push(match c.kind {
            // An error in every build already (L0909, LN-601).
            ContractKind::Requires => continue,
            // A loop's lines and predicates: below, with the loop's other
            // lines.
            ContractKind::Decreases | ContractKind::Invariant | ContractKind::Predicate => {
                continue
            }
            ContractKind::Ensures => Diagnostic::error(
                "L0917",
                c.span,
                format!(
                    "the postcondition `{}` of `{}` isn't proved: {}",
                    c.text, c.function, c.why
                ),
            )
            .with_help("a postcondition is proved where the ranges or the decision procedure show it at every `return` (`lane ranges` says why not); write what the function needs as its `-- requires`, or narrow a range, so the facts at each `return` imply it"),
            ContractKind::Measure => Diagnostic::error(
                "L0917",
                c.span,
                format!("the recursion measure of `{}` isn't proved: {}", c.function, c.why),
            )
            .with_help("the ranges show a measure at least 0 from its parameters' declared ranges and its `-- requires`, and smaller at a recursive call when the difference is a sum the ranges bound above 0 (`n__count_i - 1` against `n__count_i`); narrow a range, or write the measure as such a sum (R5, LN-065)"),
            ContractKind::Depth => Diagnostic::error(
                "L0917",
                c.span,
                format!("the recursion depth `{}` isn't proved: {}", c.text, c.why),
            )
            .with_help("the depth must be at least the largest value a measure of the cycle can start at, from its parameters' declared ranges; raise the depth, or narrow the parameters (R5, LN-065)"),
        });
    }
    for f in &reached {
        let mut lines = Vec::new();
        proofs_in(&f.body, &mut lines);
        for p in lines {
            let kind = match (p.kind, &p.of) {
                (ProofKind::Decreases, _) => ContractKind::Decreases,
                (ProofKind::Invariant, None) => ContractKind::Invariant,
                (ProofKind::Invariant, Some(_)) => ContractKind::Predicate,
            };
            // Proved where every entry shows it (a predicate's every store).
            let mut entries = program
                .ranges
                .contracts
                .iter()
                .filter(|c| c.kind == kind && c.span == p.span)
                .peekable();
            let proved = entries.peek().is_some() && entries.all(|c| c.proof.is_some());
            if proved {
                continue;
            }
            let what = match (p.kind, &p.of) {
                (ProofKind::Decreases, _) => "loop measure",
                (ProofKind::Invariant, None) => "loop invariant",
                (ProofKind::Invariant, Some(_)) => "predicate",
            };
            out.push(
                Diagnostic::error(
                    "L0917",
                    p.span,
                    format!("this {what} isn't proved in a proven build yet"),
                )
                .with_help("a loop measure is proved when it is a sum of variables each stepped toward 0, one on every pass; a loop invariant where a loop of one block starts and after each `restart`, and a predicate after every store, by the ranges or the decision procedure (`lane ranges` says why not); a development build checks them when it runs"),
            );
        }
        for u in &program.ranges.unbounded {
            if !inside_routine(f, u.span) {
                continue;
            }
            out.push(
                Diagnostic::error(
                    "L0955",
                    u.span,
                    format!(
                        "`{}` isn't bounded by construction, so a proven build needs its measure: `-- decreases ...;` first in its block",
                        u.name
                    ),
                )
                .with_help("write a whole number that is at least 0 on each pass and smaller at each `restart` (LN-548), or bound the loop: a for-each, `restarts() < N`, or a counter compared with a limit"),
            );
        }
        if program.public_routines.contains(&f.name.norm) && f.derives.is_empty() {
            out.push(
                Diagnostic::error(
                    "L0916",
                    f.name.span,
                    format!(
                        "`{}` is public, so a proven build needs its flow written: `-- derives ... from (...);`",
                        f.name.text
                    ),
                )
                .with_help("`lane flow` prints what each result is derived from; write it after the signature, in the body and the `.liner` (LN-544)"),
            );
        }
    }
    out
}

/// Is `s` inside routine `f`?
fn inside_routine(f: &Function, s: Span) -> bool {
    f.span.file == s.file
        && (f.span.line, f.span.col) <= (s.line, s.col)
        && (s.line, s.col) <= (f.span.end_line, f.span.end_col)
}

/// Every proof line of the blocks in `b`.
fn proofs_in<'a>(b: &'a Block, out: &mut Vec<&'a Proof>) {
    out.extend(b.proofs.iter());
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Context { arms, default, .. } => {
                for a in arms {
                    proofs_in(&a.body, out);
                }
                if let Some(d) = default {
                    proofs_in(d, out);
                }
            }
            StmtKind::On { branches, .. } => {
                for br in branches {
                    proofs_in(&br.body, out);
                }
            }
            _ => {}
        }
    }
}

/// The unproven checks as errors (L0853).
pub fn diagnostics(list: &[Unproven], ranges: &Report) -> Vec<Diagnostic> {
    list.iter()
        .map(|u| {
            Diagnostic::error(
                "L0853",
                u.span,
                format!(
                    "unproven {} check ({}) in a proven build: {}",
                    u.kind(),
                    u.code,
                    why(u, ranges)
                ),
            )
            .with_help(format!(
                "{}; a proven build keeps no run-time check (R115)",
                fix(u)
            ))
        })
        .collect()
}

/// `N run-time check(s) remain unproven (overflow 12, bounds 3, ...)`,
/// and the calls not allowed (`read_file` 1, ...).
pub fn summary(list: &[Unproven], refused: &[NotAllowed]) -> String {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for r in refused {
        match counts.iter_mut().find(|c| c.0 == r.builtin) {
            Some(c) => c.1 += 1,
            None => counts.push((r.builtin, 1)),
        }
    }
    let parts: Vec<String> = counts.iter().map(|(k, n)| format!("`{k}` {n}")).collect();
    let checks = checks_summary(list);
    match (refused.is_empty(), list.is_empty()) {
        (true, _) => checks,
        (false, true) => format!(
            "{} call(s) of built-ins that stop on an outside failure ({})",
            refused.len(),
            parts.join(", ")
        ),
        (false, false) => format!(
            "{checks}; {} call(s) of built-ins that stop on an outside failure ({})",
            refused.len(),
            parts.join(", ")
        ),
    }
}

fn checks_summary(list: &[Unproven]) -> String {
    let mut counts: Vec<(&'static str, usize)> = Vec::new();
    for u in list {
        match counts.iter_mut().find(|c| c.0 == u.kind()) {
            Some(c) => c.1 += 1,
            None => counts.push((u.kind(), 1)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    let parts: Vec<String> = counts.iter().map(|(k, n)| format!("{k} {n}")).collect();
    format!(
        "{} run-time check(s) remain unproven ({})",
        list.len(),
        parts.join(", ")
    )
}
