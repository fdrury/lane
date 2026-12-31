//! The `.taste` file: coverage counts from one or more runs, so runs can
//! be combined (`lane taste ... --save`, `--load`, `lane taste merge`).
//!
//! A plain text file, one item per line, fields separated by single
//! spaces (a path is always last, so it may hold spaces):
//!
//! ```text
//! lane-taste 1
//! program <the program's path, as given>
//! at <the program's absolute path>
//! source <file number> <FNV-1a 64 hash of its text, 16 hex digits> <path>
//! runs <number of runs>
//! statement <n> <file>:<line>:<column> <count>
//! entry <n> <file>:<line>:<column> <count>
//! decision <n> <file>:<line>:<column> <conditions>
//! vector <decision n> <values, one of T F - per condition> <T|F outcome> <count>
//! branch <n> <file>:<line>:<column> <outcome number> <count>
//! check <n> <file>:<line>:<column> <kind> <executed> <failed>
//! coupling <n> <what> <its connection or task> [<its reader>] <count>
//! ```
//!
//! A `coupling` line (LN-2380) is an item of a test program's coupling
//! between tasks (`coupling.rs`): `written x_shared`, `read x_shared
//! task`, `sent c_channel`, `room c_channel`, `full c_channel`,
//! `received c_channel task`, `null c_channel task`, `released task`. It
//! is named, not placed, since it comes from the bakery's wiring.
//!
//! Items are numbered as the compiler numbers them for the program's
//! sources; a file is only read back against the same sources (every
//! `source` hash must match), and every item's location is checked.

use super::mcdc::{self, Vector};
use super::report::Source;
use super::{hash, CheckKind, Hits, Model};
use crate::span::Span;

pub const MAGIC: &str = "lane-taste 1";

fn loc(s: Span) -> String {
    format!("{}:{}:{}", s.file, s.line, s.col)
}

/// The `.taste` text for `hits`.
pub fn save(model: &Model, hits: &Hits, files: &[Source], program: &str, at: &str) -> String {
    let mut out = String::new();
    out.push_str(MAGIC);
    out.push('\n');
    out.push_str(&format!("program {program}\nat {at}\n"));
    for (k, f) in files.iter().enumerate() {
        out.push_str(&format!("source {k} {:016x} {}\n", hash(&f.text), f.path));
    }
    out.push_str(&format!("runs {}\n", hits.runs));
    for (k, (s, h)) in model.statements.iter().zip(&hits.statements).enumerate() {
        out.push_str(&format!("statement {k} {} {h}\n", loc(s.span)));
    }
    for (k, (e, h)) in model.entries.iter().zip(&hits.entries).enumerate() {
        out.push_str(&format!("entry {k} {} {h}\n", loc(e.span)));
    }
    for (k, (d, seen)) in model.decisions.iter().zip(&hits.vectors).enumerate() {
        let n = d.conds.len();
        out.push_str(&format!("decision {k} {} {n}\n", loc(d.span)));
        for &(key, count) in seen {
            let (values, outcome) = mcdc::unpack(key, n);
            let v = Vector {
                values,
                outcome,
                count,
            };
            out.push_str(&format!(
                "vector {k} {} {} {count}\n",
                v.values_text(),
                if outcome { 'T' } else { 'F' }
            ));
        }
    }
    for (k, (b, counts)) in model.branch_points.iter().zip(&hits.outcomes).enumerate() {
        for (o, c) in counts.iter().enumerate() {
            out.push_str(&format!("branch {k} {} {o} {c}\n", loc(b.span)));
        }
    }
    for (k, (s, c)) in model.checks.iter().zip(&hits.checks).enumerate() {
        out.push_str(&format!(
            "check {k} {} {} {} {}\n",
            loc(s.span),
            s.kind.name(),
            c[0],
            c[1]
        ));
    }
    for (k, (item, c)) in model.coupling.iter().zip(&hits.coupling).enumerate() {
        out.push_str(&format!("coupling {k} {} {c}\n", item.key));
    }
    out
}

/// The program a `.taste` file was written for: (path as given, absolute
/// path).
pub fn program_of(text: &str) -> Result<(String, String), String> {
    let mut lines = text.lines();
    if lines.next() != Some(MAGIC) {
        return Err(format!("not a `.taste` file (it must start `{MAGIC}`)"));
    }
    let program = lines
        .next()
        .and_then(|l| l.strip_prefix("program "))
        .ok_or("the second line must be `program <path>`")?;
    let at = lines
        .next()
        .and_then(|l| l.strip_prefix("at "))
        .ok_or("the third line must be `at <path>`")?;
    Ok((program.to_string(), at.to_string()))
}

/// Read a `.taste` file written for `model` and `files`.
pub fn load(text: &str, model: &Model, files: &[Source]) -> Result<Hits, String> {
    program_of(text)?;
    let mut hits = Hits::new(model);
    let mut sources = 0;
    for (i, line) in text.lines().enumerate().skip(3) {
        let at = i + 1;
        let bad = |why: &str| format!("line {at}: {why}: `{line}`");
        let fields: Vec<&str> = line.split(' ').collect();
        let num = |k: usize| -> Result<u64, String> {
            fields
                .get(k)
                .and_then(|f| f.parse::<u64>().ok())
                .ok_or_else(|| bad("expected a number"))
        };
        // The item number `fields[1]` (below `len`), whose location
        // `fields[2]` must be `span`'s.
        let item = |len: usize, span: &dyn Fn(usize) -> Span| -> Result<usize, String> {
            let k = num(1)? as usize;
            if k >= len {
                return Err(bad("no such item in this program"));
            }
            if fields.get(2) != Some(&loc(span(k)).as_str()) {
                return Err(bad(
                    "the item is somewhere else in this program (was it compiled by another version of lane?)",
                ));
            }
            Ok(k)
        };
        match fields[0] {
            "" => {}
            "source" => {
                let k = num(1)? as usize;
                let Some(f) = files.get(k) else {
                    return Err(bad("the program has fewer source files"));
                };
                let want = format!("{:016x}", hash(&f.text));
                if fields.get(2) != Some(&want.as_str()) {
                    return Err(format!(
                        "`{}` has changed since this coverage was recorded",
                        f.path
                    ));
                }
                sources += 1;
            }
            "runs" => hits.runs += num(1)?,
            "statement" => {
                let k = item(model.statements.len(), &|k| model.statements[k].span)?;
                hits.statements[k] += num(3)?;
            }
            "entry" => {
                let k = item(model.entries.len(), &|k| model.entries[k].span)?;
                hits.entries[k] += num(3)?;
            }
            "decision" => {
                let k = item(model.decisions.len(), &|k| model.decisions[k].span)?;
                if num(3)? as usize != model.decisions[k].conds.len() {
                    return Err(bad("the decision has another number of conditions"));
                }
            }
            "vector" => {
                let k = num(1)? as usize;
                let Some(d) = model.decisions.get(k) else {
                    return Err(bad("no such decision"));
                };
                let values: Option<Vec<u8>> = fields
                    .get(2)
                    .unwrap_or(&"")
                    .chars()
                    .map(|c| match c {
                        'T' => Some(mcdc::TRUE),
                        'F' => Some(mcdc::FALSE),
                        '-' => Some(mcdc::NOT_EVALUATED),
                        _ => None,
                    })
                    .collect();
                let outcome = match fields.get(3) {
                    Some(&"T") => true,
                    Some(&"F") => false,
                    _ => return Err(bad("the outcome must be T or F")),
                };
                match values {
                    Some(v) if v.len() == d.conds.len().min(super::MAX_RECORDED_CONDITIONS) => {
                        let key = mcdc::key(&v, outcome);
                        let count = num(4)?;
                        let list = &mut hits.vectors[k];
                        match list.iter_mut().find(|(x, _)| *x == key) {
                            Some(e) => e.1 += count,
                            None => list.push((key, count)),
                        }
                    }
                    _ => return Err(bad("expected one of T, F or - per condition")),
                }
            }
            "branch" => {
                let k = item(model.branch_points.len(), &|k| model.branch_points[k].span)?;
                let o = num(3)? as usize;
                let Some(c) = hits.outcomes[k].get_mut(o) else {
                    return Err(bad("no such outcome"));
                };
                *c += num(4)?;
            }
            "check" => {
                let k = item(model.checks.len(), &|k| model.checks[k].span)?;
                if CheckKind::from_name(fields.get(3).unwrap_or(&"")) != Some(model.checks[k].kind)
                {
                    return Err(bad("another kind of check"));
                }
                hits.checks[k][0] += num(4)?;
                hits.checks[k][1] += num(5)?;
            }
            "coupling" => {
                let k = num(1)? as usize;
                let Some(item) = model.coupling.get(k) else {
                    return Err(bad("no such coupling item in this program's system"));
                };
                let key = fields[2..fields.len() - 1].join(" ");
                if key != item.key {
                    return Err(bad(
                        "the system's coupling is another (has the bakery changed?)",
                    ));
                }
                hits.coupling[k] += num(fields.len() - 1)?;
            }
            _ => return Err(bad("unknown line")),
        }
    }
    if sources != files.len() {
        return Err(format!(
            "the coverage was recorded for {sources} source file(s); the program now has {}",
            files.len()
        ));
    }
    Ok(hits)
}
