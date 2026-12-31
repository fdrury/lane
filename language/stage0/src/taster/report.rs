//! Taster's reports: a per-file listing of the source as written, with
//! counts and every gap marked, a summary table, and the same content as
//! JSON for tools.

use super::mcdc::{self, Independence, Suggestion, Vector};
use super::{BranchKind, CheckKind, Decision, DecisionKind, Hits, Model};
use crate::span::Span;

/// A source file, numbered as spans number them (`project::Sources`).
#[derive(Debug, Clone)]
pub struct Source {
    pub path: String,
    pub text: String,
}

/// Covered out of total.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Tally {
    pub covered: u64,
    pub total: u64,
}

impl Tally {
    fn add(&mut self, covered: bool) {
        self.total += 1;
        self.covered += covered as u64;
    }

    fn plus(&mut self, other: Tally) {
        self.covered += other.covered;
        self.total += other.total;
    }

    /// `83.3%`, or `-` when there is nothing to cover.
    pub fn percent(self) -> String {
        if self.total == 0 {
            "-".to_string()
        } else {
            format!("{:.1}%", self.covered as f64 * 100.0 / self.total as f64)
        }
    }
}

/// The three measures, for a file or for the program.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Totals {
    pub statements: Tally,
    pub decisions: Tally,
    pub mcdc: Tally,
}

impl Totals {
    fn plus(&mut self, o: Totals) {
        self.statements.plus(o.statements);
        self.decisions.plus(o.decisions);
        self.mcdc.plus(o.mcdc);
    }
}

/// One decision's results.
#[derive(Debug, Clone)]
pub struct DecisionResult {
    /// Distinct vectors, in the order first seen.
    pub vectors: Vec<Vector>,
    pub true_count: u64,
    pub false_count: u64,
    pub conds: Vec<Independence>,
}

/// The model and hits, worked out.
pub struct Analysis<'a> {
    pub model: &'a Model,
    pub hits: &'a Hits,
    pub files: &'a [Source],
    pub decisions: Vec<DecisionResult>,
}

impl<'a> Analysis<'a> {
    pub fn new(model: &'a Model, hits: &'a Hits, files: &'a [Source]) -> Analysis<'a> {
        let decisions = model
            .decisions
            .iter()
            .zip(&hits.vectors)
            .map(|(d, seen)| {
                let n = d.conds.len();
                let vectors: Vec<Vector> = seen
                    .iter()
                    .map(|&(key, count)| {
                        let (values, outcome) = mcdc::unpack(key, n);
                        Vector {
                            values,
                            outcome,
                            count,
                        }
                    })
                    .collect();
                let count = |o: bool| {
                    vectors
                        .iter()
                        .filter(|v| v.outcome == o)
                        .map(|v| v.count)
                        .sum()
                };
                let conds = if n > super::MAX_RECORDED_CONDITIONS {
                    vec![Independence::NotShown(Suggestion::TooMany); n]
                } else {
                    let constants: Vec<Option<bool>> = d.conds.iter().map(|c| c.constant).collect();
                    mcdc::analyse(&d.tree, &constants, &vectors)
                };
                DecisionResult {
                    true_count: count(true),
                    false_count: count(false),
                    vectors,
                    conds,
                }
            })
            .collect();
        Analysis {
            model,
            hits,
            files,
            decisions,
        }
    }

    fn exit_used(&self, k: usize) -> bool {
        let e = &self.model.exits[k];
        match e.guard {
            Some(d) => self.decisions[d].true_count > 0,
            None => self.hits.statements[e.statement] > 0,
        }
    }

    /// Totals per file (indexed by file number) and for the program.
    pub fn totals(&self) -> (Vec<Totals>, Totals) {
        let n = self.files.len().max(1);
        let at = |span: Span| (span.file as usize).min(n - 1);
        let mut files = vec![Totals::default(); n];
        for (s, &h) in self.model.statements.iter().zip(&self.hits.statements) {
            files[at(s.span)].statements.add(h > 0);
        }
        for (e, &h) in self.model.entries.iter().zip(&self.hits.entries) {
            files[at(e.span)].decisions.add(h > 0);
        }
        for k in 0..self.model.exits.len() {
            let span = self.model.statements[self.model.exits[k].statement].span;
            files[at(span)].decisions.add(self.exit_used(k));
        }
        for (d, r) in self.model.decisions.iter().zip(&self.decisions) {
            let f = &mut files[at(d.span)];
            f.decisions.add(r.true_count > 0);
            f.decisions.add(r.false_count > 0);
            for c in &r.conds {
                f.mcdc.add(matches!(c, Independence::Shown { .. }));
            }
        }
        for (b, counts) in self.model.branch_points.iter().zip(&self.hits.outcomes) {
            let f = &mut files[at(b.span)];
            for branch in 0..b.branches() {
                let hit = b
                    .outcomes
                    .iter()
                    .zip(counts)
                    .any(|(o, &c)| o.branch == branch && c > 0);
                f.decisions.add(hit);
            }
            if b.kind == BranchKind::On {
                for &c in counts {
                    f.mcdc.add(c > 0);
                }
            }
        }
        let mut total = Totals::default();
        for f in &files {
            total.plus(*f);
        }
        (files, total)
    }

    /// The text of a span, on its first line.
    pub fn snippet(&self, span: Span) -> String {
        let Some(file) = self.files.get(span.file as usize) else {
            return String::new();
        };
        let Some(line) = file.text.lines().nth(span.line.saturating_sub(1) as usize) else {
            return String::new();
        };
        let start = (span.col.saturating_sub(1) as usize).min(line.len());
        let end = if span.end_line == span.line {
            (span.end_col.saturating_sub(1) as usize).clamp(start, line.len())
        } else {
            line.len()
        };
        let text = line.get(start..end).unwrap_or("").trim();
        if span.end_line != span.line {
            format!("{text} ...")
        } else {
            text.to_string()
        }
    }

    fn path(&self, span: Span) -> &str {
        self.files
            .get(span.file as usize)
            .map_or("?", |f| f.path.as_str())
    }

    /// Lines where a flag stored by decision `d` is used as a condition of
    /// another decision (D6: shown beside the decision).
    fn later_uses(&self, d: &Decision) -> Vec<u32> {
        let DecisionKind::Value {
            target: Some(t), ..
        } = &d.kind
        else {
            return Vec::new();
        };
        let t = t.to_ascii_lowercase();
        let mut lines: Vec<u32> = self
            .model
            .decisions
            .iter()
            .filter(|o| o.span.file == d.span.file && o.span != d.span)
            .flat_map(|o| o.conds.iter())
            .filter(|c| {
                let s = self.snippet(c.span).to_ascii_lowercase();
                let s = s.trim_start_matches('(').trim_end_matches(')');
                s == t || s.strip_prefix("not ").is_some_and(|r| r.trim() == t)
            })
            .map(|c| c.span.line)
            .collect();
        lines.sort();
        lines.dedup();
        lines
    }

    // ---------------------------------------------------------------- text

    /// The text report. `gaps`: list only lines with something uncovered.
    /// `checks`: list the inserted checks on each line.
    pub fn text(&self, program: &str, gaps: bool, checks: bool) -> String {
        let mut out = String::new();
        let runs = self.hits.runs;
        out.push_str(&format!(
            "Taster: structural coverage at source level (VM)\nprogram {program}, {runs} run{}\n",
            if runs == 1 { "" } else { "s" }
        ));
        for (f, file) in self.files.iter().enumerate() {
            self.text_file(&mut out, f as u16, file, gaps, checks);
        }
        out.push('\n');
        out.push_str(&self.text_summary());
        out
    }

    fn text_file(&self, out: &mut String, f: u16, file: &Source, gaps: bool, checks: bool) {
        let m = self.model;
        let on = |s: Span, line: u32| s.file == f && s.line == line;
        let has_items = m.statements.iter().any(|s| s.span.file == f)
            || m.entries.iter().any(|e| e.span.file == f)
            || m.decisions.iter().any(|d| d.span.file == f);
        if !has_items {
            return;
        }
        out.push_str(&format!("\n{}\n", file.path));
        out.push_str("  line     count  source\n");
        for (i, text) in file.text.lines().enumerate() {
            let line = (i + 1) as u32;
            let mut notes: Vec<(bool, String)> = Vec::new();
            // The count: the line's statement (R13), or its function's entry.
            let stmts: Vec<u64> = m
                .statements
                .iter()
                .zip(&self.hits.statements)
                .filter(|(s, _)| on(s.span, line))
                .map(|(_, &h)| h)
                .collect();
            let entries: Vec<(usize, u64)> = m
                .entries
                .iter()
                .zip(&self.hits.entries)
                .enumerate()
                .filter(|(_, (e, _))| on(e.span, line))
                .map(|(k, (_, &h))| (k, h))
                .collect();
            let counts: Vec<u64> = if stmts.is_empty() {
                entries.iter().map(|e| e.1).collect()
            } else {
                stmts.clone()
            };
            let gutter = match counts.iter().min() {
                None => String::new(),
                Some(0) => "#####".to_string(),
                Some(_) => counts[0].to_string(),
            };
            for &(k, h) in &entries {
                if h == 0 {
                    notes.push((true, format!("entry `{}` never called", m.entries[k].name)));
                }
            }
            // A statement never run is marked in the count column.
            let unrun = counts.contains(&0);
            for (k, d) in m.decisions.iter().enumerate() {
                if on(d.span, line) {
                    self.text_decision(&mut notes, d, &self.decisions[k]);
                }
            }
            for (b, counts) in m.branch_points.iter().zip(&self.hits.outcomes) {
                if !on(b.span, line) {
                    continue;
                }
                let listed = b
                    .outcomes
                    .iter()
                    .zip(counts)
                    .map(|(o, c)| format!("{} {c}", o.label))
                    .collect::<Vec<_>>()
                    .join(", ");
                let missing: Vec<&str> = b
                    .outcomes
                    .iter()
                    .zip(counts)
                    .filter(|(_, &c)| c == 0)
                    .map(|(o, _)| o.label.as_str())
                    .collect();
                let what = match b.kind {
                    BranchKind::On => "on",
                    BranchKind::ForEach => "for-each",
                };
                let gap = !missing.is_empty();
                let mut note = format!("{what} {}: {listed}", b.context);
                if gap {
                    let rule = if b.kind == BranchKind::On {
                        "never matched"
                    } else {
                        "never happened"
                    };
                    note.push_str(&format!("; {rule}: {}", missing.join(", ")));
                }
                notes.push((gap, note));
            }
            for (s, c) in m.checks.iter().zip(&self.hits.checks) {
                if on(s.span, line) && c[1] > 0 {
                    notes.push((
                        true,
                        format!(
                            "inserted {} check at column {} failed {} time(s)",
                            s.kind.name(),
                            s.span.col,
                            c[1]
                        ),
                    ));
                }
            }
            if checks {
                let mut kinds: Vec<(CheckKind, u64, u64)> = Vec::new();
                for (s, c) in m.checks.iter().zip(&self.hits.checks) {
                    if on(s.span, line) {
                        match kinds.iter_mut().find(|k| k.0 == s.kind) {
                            Some(k) => {
                                k.1 += 1;
                                k.2 += c[0];
                            }
                            None => kinds.push((s.kind, 1, c[0])),
                        }
                    }
                }
                if !kinds.is_empty() {
                    let list = kinds
                        .iter()
                        .map(|(k, n, x)| format!("{} x{n} (executed {x})", k.name()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    notes.push((false, format!("inserted checks: {list}")));
                }
            }
            if gaps && !unrun && !notes.iter().any(|n| n.0) {
                continue;
            }
            out.push_str(&format!("{line:>6} {gutter:>9}  {text}\n"));
            for (gap, note) in notes {
                let mark = if gap { "!!" } else { "--" };
                out.push_str(&format!("{:18}{mark} {note}\n", ""));
            }
        }
    }

    fn text_decision(&self, notes: &mut Vec<(bool, String)>, d: &Decision, r: &DecisionResult) {
        let both = r.true_count > 0 && r.false_count > 0;
        let shown = r
            .conds
            .iter()
            .filter(|c| matches!(c, Independence::Shown { .. }))
            .count();
        let n = d.conds.len();
        let mut head = format!(
            "decision, {}: true {}, false {}",
            d.kind.describe(),
            r.true_count,
            r.false_count
        );
        if n > 1 {
            head.push_str(&format!("; MC/DC {shown} of {n}"));
        }
        if !both {
            let never: Vec<&str> = [(r.true_count, "true"), (r.false_count, "false")]
                .iter()
                .filter(|(c, _)| *c == 0)
                .map(|(_, w)| *w)
                .collect();
            head.push_str(&format!("; never {}", never.join(" or ")));
        }
        let gap = !both || shown < n;
        notes.push((gap, head));
        if n == 1 {
            if let Some(v) = d.conds[0].constant {
                notes.push((
                    true,
                    format!("  constant condition `{v}`: it can never change the decision"),
                ));
            }
        } else {
            let width = d
                .conds
                .iter()
                .map(|c| self.snippet(c.span).len())
                .max()
                .unwrap_or(0)
                .min(48);
            for (k, (c, ind)) in d.conds.iter().zip(&r.conds).enumerate() {
                let text = self.snippet(c.span);
                let status = match ind {
                    Independence::Shown { a, b, unique_cause } => format!(
                        "shown by #{} and #{}{}",
                        a + 1,
                        b + 1,
                        if *unique_cause { " (unique-cause)" } else { "" }
                    ),
                    Independence::NotShown(s) => format!("NOT SHOWN: {}", suggestion_text(s)),
                };
                let not_shown = matches!(ind, Independence::NotShown(_));
                notes.push((
                    not_shown,
                    format!("  {}  {text:<width$}  {status}", letter(k)),
                ));
            }
            if !r.vectors.is_empty() {
                let list = r
                    .vectors
                    .iter()
                    .enumerate()
                    .map(|(i, v)| format!("#{} {} (x{})", i + 1, v.show(), v.count))
                    .collect::<Vec<_>>()
                    .join("   ");
                notes.push((false, format!("  vectors: {list}")));
            }
        }
        let uses = self.later_uses(d);
        if !uses.is_empty() {
            let list = uses
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            notes.push((
                false,
                format!("  stored flag used as a condition at line(s) {list} (D6)"),
            ));
        }
    }

    fn text_summary(&self) -> String {
        let (per, total) = self.totals();
        let mut out = String::new();
        let width = self
            .files
            .iter()
            .map(|f| f.path.len())
            .max()
            .unwrap_or(5)
            .max(5);
        out.push_str("Summary\n");
        out.push_str(&format!(
            "  {:<width$}  {:>23}  {:>23}  {:>23}\n",
            "file", "statements", "decisions", "MC/DC"
        ));
        let row = |name: &str, t: &Totals| {
            let cell = |t: Tally| {
                format!(
                    "{:>15} {:>7}",
                    format!("{}/{}", t.covered, t.total),
                    t.percent()
                )
            };
            format!(
                "  {name:<width$}  {}  {}  {}\n",
                cell(t.statements),
                cell(t.decisions),
                cell(t.mcdc)
            )
        };
        for (f, t) in per.iter().enumerate() {
            if t.statements.total + t.decisions.total + t.mcdc.total > 0 {
                out.push_str(&row(&self.files[f].path, t));
            }
        }
        out.push_str(&row("total", &total));
        out.push_str(
            "Decisions: both outcomes of every decision, every branch of each `on`, both\n\
             outcomes of each for-each, every entry and every exit. MC/DC: every condition\n\
             shown to change its decision on its own (masking, with `and`/`or` stopping\n\
             early), and every member of each `on` (D5).\n",
        );
        out.push_str(&self.text_coupling());
        // Inserted checks, for information.
        let mut kinds: Vec<(CheckKind, u64, u64, u64)> = Vec::new();
        for (s, c) in self.model.checks.iter().zip(&self.hits.checks) {
            match kinds.iter_mut().find(|k| k.0 == s.kind) {
                Some(k) => {
                    k.1 += 1;
                    k.2 += c[0];
                    k.3 += c[1];
                }
                None => kinds.push((s.kind, 1, c[0], c[1])),
            }
        }
        kinds.sort_by_key(|k| CheckKind::ALL.iter().position(|a| *a == k.0));
        out.push_str(
            "\nInserted checks (for information: not source decisions, certification.md 1.6)\n",
        );
        out.push_str(&format!(
            "  {:<16} {:>8} {:>12} {:>8}\n",
            "kind", "sites", "executed", "failed"
        ));
        for (k, sites, executed, failed) in &kinds {
            out.push_str(&format!(
                "  {:<16} {sites:>8} {executed:>12} {failed:>8}\n",
                k.name()
            ));
        }
        if kinds.is_empty() {
            out.push_str("  none\n");
        }
        for (s, c) in self.model.checks.iter().zip(&self.hits.checks) {
            if c[1] > 0 {
                out.push_str(&format!(
                    "  failed: {}:{}:{} {} check, {} time(s)\n",
                    self.path(s.span),
                    s.span.line,
                    s.span.col,
                    s.kind.name(),
                    c[1]
                ));
            }
        }
        out
    }

    /// A test program's coupling between tasks (LN-2380): each item with
    /// its count, a gap marked `!!` as an MC/DC gap is, and the total.
    fn text_coupling(&self) -> String {
        let items = &self.model.coupling;
        if items.is_empty() {
            return String::new();
        }
        let mut out = String::from(
            "\nCoupling between tasks (concurrency proposal 5.3): each connection written\n\
             and then read by each reader, each task released, each channel sent with room\n\
             and when full, and `received` giving `null`\n",
        );
        let width = items.iter().map(|i| i.what.len()).max().unwrap_or(0);
        let mut covered = 0;
        for (item, &c) in items.iter().zip(&self.hits.coupling) {
            let mark = if c > 0 {
                covered += 1;
                "  "
            } else {
                "!!"
            };
            let count = if c > 0 {
                c.to_string()
            } else {
                "NOT SEEN".to_string()
            };
            out.push_str(&format!("{mark} {:<width$}  {count}\n", item.what));
        }
        let t = Tally {
            covered,
            total: items.len() as u64,
        };
        out.push_str(&format!(
            "  coupling: {}/{} {}\n",
            t.covered,
            t.total,
            t.percent()
        ));
        out
    }

    // ---------------------------------------------------------------- JSON

    pub fn json(&self, program: &str) -> String {
        let m = self.model;
        let mut j = String::new();
        let loc = |s: Span| {
            format!(
                "\"file\":{},\"line\":{},\"column\":{}",
                quote(self.path(s)),
                s.line,
                s.col
            )
        };
        j.push_str(&format!(
            "{{\"tool\":\"lane taste\",\"format\":1,\"engine\":\"vm\",\"program\":{},\"runs\":{},",
            quote(program),
            self.hits.runs
        ));
        let (per, total) = self.totals();
        let totals = |t: &Totals| {
            let one = |t: Tally| format!("{{\"covered\":{},\"total\":{}}}", t.covered, t.total);
            format!(
                "\"statements\":{},\"decisions\":{},\"mcdc\":{}",
                one(t.statements),
                one(t.decisions),
                one(t.mcdc)
            )
        };
        j.push_str(&format!("\"summary\":{{{}}},", totals(&total)));
        if !m.coupling.is_empty() {
            let items: Vec<String> = m
                .coupling
                .iter()
                .zip(&self.hits.coupling)
                .map(|(i, c)| {
                    format!(
                        "{{\"key\":{},\"what\":{},\"count\":{c}}}",
                        quote(&i.key),
                        quote(&i.what)
                    )
                })
                .collect();
            let covered = self.hits.coupling.iter().filter(|&&c| c > 0).count();
            j.push_str(&format!(
                "\"coupling\":{{\"covered\":{covered},\"total\":{},\"items\":[{}]}},",
                items.len(),
                items.join(",")
            ));
        }
        j.push_str("\"files\":[");
        let files: Vec<String> = per
            .iter()
            .enumerate()
            .filter(|(f, _)| *f < self.files.len())
            .map(|(f, t)| {
                format!(
                    "{{\"path\":{},\"hash\":\"{:016x}\",{}}}",
                    quote(&self.files[f].path),
                    super::hash(&self.files[f].text),
                    totals(t)
                )
            })
            .collect();
        j.push_str(&files.join(","));
        j.push_str("],\"statements\":[");
        let items: Vec<String> = m
            .statements
            .iter()
            .zip(&self.hits.statements)
            .map(|(s, h)| format!("{{{},\"kind\":\"{}\",\"count\":{h}}}", loc(s.span), s.what))
            .collect();
        j.push_str(&items.join(","));
        j.push_str("],\"entries\":[");
        let items: Vec<String> = m
            .entries
            .iter()
            .zip(&self.hits.entries)
            .map(|(e, h)| {
                format!(
                    "{{{},\"name\":{},\"count\":{h}}}",
                    loc(e.span),
                    quote(&e.name)
                )
            })
            .collect();
        j.push_str(&items.join(","));
        j.push_str("],\"exits\":[");
        let items: Vec<String> = (0..m.exits.len())
            .map(|k| {
                let s = m.statements[m.exits[k].statement].span;
                format!(
                    "{{{},\"guarded\":{},\"used\":{}}}",
                    loc(s),
                    m.exits[k].guard.is_some(),
                    self.exit_used(k)
                )
            })
            .collect();
        j.push_str(&items.join(","));
        j.push_str("],\"decisions\":[");
        let items: Vec<String> = m
            .decisions
            .iter()
            .zip(&self.decisions)
            .map(|(d, r)| self.json_decision(d, r, &loc))
            .collect();
        j.push_str(&items.join(","));
        j.push_str("],\"branch_points\":[");
        let items: Vec<String> = m
            .branch_points
            .iter()
            .zip(&self.hits.outcomes)
            .map(|(b, counts)| {
                let outs: Vec<String> = b
                    .outcomes
                    .iter()
                    .zip(counts)
                    .map(|(o, c)| {
                        format!(
                            "{{\"label\":{},\"branch\":{},\"count\":{c}}}",
                            quote(&o.label),
                            o.branch
                        )
                    })
                    .collect();
                format!(
                    "{{{},\"kind\":\"{}\",\"context\":{},\"outcomes\":[{}]}}",
                    loc(b.span),
                    if b.kind == BranchKind::On {
                        "on"
                    } else {
                        "for-each"
                    },
                    quote(&b.context),
                    outs.join(",")
                )
            })
            .collect();
        j.push_str(&items.join(","));
        j.push_str("],\"inserted_checks\":[");
        let items: Vec<String> = m
            .checks
            .iter()
            .zip(&self.hits.checks)
            .map(|(s, c)| {
                format!(
                    "{{{},\"kind\":\"{}\",\"executed\":{},\"failed\":{}}}",
                    loc(s.span),
                    s.kind.name(),
                    c[0],
                    c[1]
                )
            })
            .collect();
        j.push_str(&items.join(","));
        j.push_str("]}\n");
        j
    }

    fn json_decision(
        &self,
        d: &Decision,
        r: &DecisionResult,
        loc: &dyn Fn(Span) -> String,
    ) -> String {
        let vec_json = |v: &Vector| {
            format!(
                "{{\"values\":\"{}\",\"outcome\":{},\"count\":{}}}",
                v.values_text(),
                v.outcome,
                v.count
            )
        };
        let conds: Vec<String> = d
            .conds
            .iter()
            .zip(&r.conds)
            .enumerate()
            .map(|(k, (c, ind))| {
                let status = match ind {
                    Independence::Shown { a, b, unique_cause } => format!(
                        "\"shown\":true,\"pair\":[{},{}],\"unique_cause\":{unique_cause}",
                        a + 1,
                        b + 1
                    ),
                    Independence::NotShown(s) => {
                        let needs = match s {
                            Suggestion::Add { vector, with } => format!(
                                "\"needs\":{{\"add\":[{}],\"pairs_with\":{}}}",
                                vec_json(vector),
                                with + 1
                            ),
                            Suggestion::AddTwo(a, b) => {
                                format!("\"needs\":{{\"add\":[{},{}]}}", vec_json(a), vec_json(b))
                            }
                            Suggestion::Impossible => "\"needs\":\"impossible\"".to_string(),
                            Suggestion::TooMany => "\"needs\":\"too many conditions\"".to_string(),
                        };
                        format!("\"shown\":false,{needs}")
                    }
                };
                format!(
                    "{{\"label\":\"{}\",{},\"text\":{},\"constant\":{},{status}}}",
                    letter(k),
                    loc(c.span),
                    quote(&self.snippet(c.span)),
                    c.constant.map_or("null".to_string(), |b| b.to_string())
                )
            })
            .collect();
        let vectors: Vec<String> = r.vectors.iter().map(vec_json).collect();
        let uses: Vec<String> = self.later_uses(d).iter().map(|l| l.to_string()).collect();
        format!(
            "{{{},\"kind\":\"{}\",\"description\":{},\"true\":{},\"false\":{},\"conditions\":[{}],\"vectors\":[{}],\"used_at_lines\":[{}]}}",
            loc(d.span),
            d.kind.tag(),
            quote(&d.kind.describe()),
            r.true_count,
            r.false_count,
            conds.join(","),
            vectors.join(","),
            uses.join(",")
        )
    }
}

/// Condition letters: A..Z, then A1, B1, ...
pub fn letter(k: usize) -> String {
    let c = (b'A' + (k % 26) as u8) as char;
    if k < 26 {
        c.to_string()
    } else {
        format!("{c}{}", k / 26)
    }
}

fn suggestion_text(s: &Suggestion) -> String {
    match s {
        Suggestion::Add { vector, with } => {
            format!("add {}  (pairs with #{})", vector.show(), with + 1)
        }
        Suggestion::AddTwo(a, b) => format!("add {}  and  {}", a.show(), b.show()),
        Suggestion::Impossible => {
            "no pair of vectors can show it (a constant, or masked whenever it is evaluated)"
                .to_string()
        }
        Suggestion::TooMany => "too many conditions to work out the vectors".to_string(),
    }
}

/// A JSON string.
pub fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}
