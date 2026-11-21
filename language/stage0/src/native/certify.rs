//! `--certified` (R115): a certified build refuses to build while any
//! run-time check remains unproven, and lists each one.
//!
//! "Unproven" is what the listing's catalogue counts as kept: every
//! failure path the back end left in the code (a range, bounds,
//! overflow, division, conversion, length, contract, or file check), and
//! every statement that stops the program each time it runs. The checks
//! the back end left out (R100) are proven and don't count. A development
//! build is unchanged, and a certified build that passes writes the same
//! executable as a development build (R110: proofs change no code).
//!
//! Each unproven check becomes an error, L0853, with its file, line, kind,
//! and why it couldn't be proven, so `--format json` gives them as JSON
//! diagnostics like every other error.

use super::listing::Trace;
use crate::diag::Diagnostic;
use crate::ranges::{CheckEntry, Iv, Obligation, Report};
use crate::span::Span;

/// One check a certified build can't accept.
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
        _ => "other",
    }
}

/// Every check kept in the code, in the order the code holds them, and
/// every stop decided when compiling.
pub fn unproven(trace: &Trace) -> Vec<Unproven> {
    let mut out: Vec<Unproven> = trace
        .stubs
        .iter()
        .map(|&(_, code, span)| Unproven {
            code,
            span,
            stop: false,
        })
        .collect();
    out.extend(trace.stops.iter().map(|&(code, span)| Unproven {
        code,
        span,
        stop: true,
    }));
    out.sort_by_key(|u| (u.span.file, u.span.line, u.span.col, u.code));
    out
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
        "L1008" => "read the file with `open_file` and handle its outcome (LN-223)",
        _ => "make the check provable, or build without `--certified` while developing",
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
                    "unproven {} check ({}) in a certified build: {}",
                    u.kind(),
                    u.code,
                    why(u, ranges)
                ),
            )
            .with_help(format!(
                "{}; a certified build keeps no run-time check (R115)",
                fix(u)
            ))
        })
        .collect()
}

/// `N run-time check(s) remain unproven (overflow 12, bounds 3, ...)`.
pub fn summary(list: &[Unproven]) -> String {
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
