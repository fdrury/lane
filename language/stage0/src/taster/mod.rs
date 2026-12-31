//! Taster: structural coverage at source level (R48; certification.md
//! section 1 is the specification, section 7 describes this tool).
//!
//! `lane taste` runs a program on the VM with probes added to its Lane IR
//! (the one IR native code compiles: without the probes it is the same
//! program, `ir::Program::without_probes`) and reports statement coverage,
//! decision coverage (with every branch point, entry and exit), and MC/DC
//! in its masking form with short-circuit `and`/`or`. Coverage from
//! several runs accumulates in `.taste` files.
//!
//! The pieces:
//! - this file: the **model** (what there is to cover: statements,
//!   decisions with their conditions, branch points, entries, exits, and
//!   the compiler-inserted checks, each with its source span) and the
//!   **hits** (what the runs did);
//! - `ir/probes.rs`: builds the model while lowering to the Lane IR and
//!   adds the probe instructions; the VM runs them into `Hits`
//!   (`vm/probes.rs`). A program lowered without coverage has no probes;
//! - `mcdc.rs`: independence pairs and the vectors that would complete
//!   them;
//! - `report.rs`: the text and JSON reports;
//! - `store.rs`: the `.taste` file format, and merging;
//! - `cli.rs`: the `lane taste` command.

mod cli;
pub mod coupling;
pub mod mcdc;
mod native;
pub mod report;
pub mod store;

pub use cli::command;

use crate::ast::BinOp;
use crate::span::Span;

/// The kinds of check the compiler inserts with no source decision
/// (certification.md 4.1). Reported for information only (1.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    Index,
    Division,
    Overflow,
    Shift,
    Range,
    Contract,
    Length,
    BitsRange,
    FullCollection,
    CharacterCode,
    File,
    /// The square root of a float below zero (L1110, LN-906).
    SquareRoot,
}

impl CheckKind {
    pub const ALL: [CheckKind; 12] = [
        CheckKind::Index,
        CheckKind::Division,
        CheckKind::Overflow,
        CheckKind::Shift,
        CheckKind::Range,
        CheckKind::Contract,
        CheckKind::Length,
        CheckKind::BitsRange,
        CheckKind::FullCollection,
        CheckKind::CharacterCode,
        CheckKind::File,
        CheckKind::SquareRoot,
    ];

    pub fn name(self) -> &'static str {
        match self {
            CheckKind::Index => "index",
            CheckKind::Division => "division",
            CheckKind::Overflow => "overflow",
            CheckKind::Shift => "shift",
            CheckKind::Range => "range",
            CheckKind::Contract => "contract",
            CheckKind::Length => "length",
            CheckKind::BitsRange => "bits-range",
            CheckKind::FullCollection => "full-collection",
            CheckKind::CharacterCode => "character-code",
            CheckKind::File => "file",
            CheckKind::SquareRoot => "square-root",
        }
    }

    pub fn from_name(s: &str) -> Option<CheckKind> {
        CheckKind::ALL.into_iter().find(|k| k.name() == s)
    }

    /// The run-time error codes a failure of this check reports.
    pub fn codes(self) -> &'static [&'static str] {
        match self {
            CheckKind::Index => &["L1001"],
            CheckKind::Division => &["L1002", "L1009"],
            CheckKind::Overflow => &["L1009"],
            CheckKind::Shift => &["L1015"],
            CheckKind::Range => &["L1020"],
            CheckKind::Contract => &["L1013", "L1014"],
            CheckKind::Length => &["L1011", "L0620"],
            CheckKind::BitsRange => &["L1017"],
            CheckKind::FullCollection => &["L1018"],
            CheckKind::CharacterCode => &["L1019"],
            CheckKind::File => &["L1008"],
            CheckKind::SquareRoot => &["L1110"],
        }
    }
}

/// The Boolean structure of a decision (1.4): conditions joined by `and`,
/// `or` (both stop early, D1), `not`, and the strict operators `xor`, `==`
/// and `!=` between flags (D2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    /// Condition number `k` of the decision, in source order.
    Leaf(usize),
    Not(Box<Node>),
    And(Box<Node>, Box<Node>),
    Or(Box<Node>, Box<Node>),
    /// `xor`, `==`, `!=` between flags: both sides always evaluated.
    Strict(BinOp, Box<Node>, Box<Node>),
}

/// Where a decision is written (1.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DecisionKind {
    /// An arm of a context: `index` 0 is the `start ... if` arm, later ones
    /// are `else if` arms.
    Arm { context: String, index: usize },
    /// `leave`, `restart` or `return` with `if`.
    Guard {
        verb: &'static str,
        context: Option<String>,
    },
    /// A flag expression with a Boolean operator anywhere else (rule 2):
    /// `place` says where ("initializer", "assignment", ...), `target` the
    /// flag it is stored in, if it is the whole value stored (D6).
    Value {
        place: &'static str,
        target: Option<String>,
    },
}

impl DecisionKind {
    pub fn describe(&self) -> String {
        match self {
            DecisionKind::Arm { context, index: 0 } => format!("arm of {context}"),
            DecisionKind::Arm { context, index } => {
                format!("else-if arm {} of {context}", index + 1)
            }
            DecisionKind::Guard {
                verb,
                context: Some(c),
            } => format!("guard of `{verb} {c}`"),
            DecisionKind::Guard {
                verb,
                context: None,
            } => format!("guard of `{verb}`"),
            DecisionKind::Value {
                place,
                target: Some(t),
            } => format!("flag value ({place} of `{t}`)"),
            DecisionKind::Value {
                place,
                target: None,
            } => format!("flag value ({place})"),
        }
    }

    pub fn tag(&self) -> &'static str {
        match self {
            DecisionKind::Arm { .. } => "arm",
            DecisionKind::Guard { .. } => "guard",
            DecisionKind::Value { .. } => "value",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Condition {
    pub span: Span,
    /// `true` or `false` written as a condition: it can never be shown to
    /// change its decision (1.4).
    pub constant: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct Decision {
    pub span: Span,
    pub kind: DecisionKind,
    pub conds: Vec<Condition>,
    pub tree: Node,
}

/// The most conditions a decision may have for its vectors to be recorded
/// (two bits each, and the outcome, in a `u64`).
pub const MAX_RECORDED_CONDITIONS: usize = 31;

#[derive(Debug, Clone)]
pub struct Statement {
    pub span: Span,
    pub what: &'static str,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub span: Span,
    pub name: String,
}

/// A `return` (1.3): used when its statement runs, or for a guarded one,
/// when its guard is true.
#[derive(Debug, Clone)]
pub struct Exit {
    pub statement: usize,
    pub guard: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BranchKind {
    On,
    ForEach,
}

/// One outcome of a branch point: an `on` label (a member, `null`, or `not
/// null`) in branch `branch`, or a for-each's "next item" (0) and "no
/// items left" (1).
#[derive(Debug, Clone)]
pub struct Outcome {
    pub label: String,
    pub branch: usize,
}

#[derive(Debug, Clone)]
pub struct BranchPoint {
    pub span: Span,
    pub kind: BranchKind,
    pub context: String,
    pub outcomes: Vec<Outcome>,
}

impl BranchPoint {
    pub fn branches(&self) -> usize {
        self.outcomes
            .iter()
            .map(|o| o.branch + 1)
            .max()
            .unwrap_or(0)
    }
}

#[derive(Debug, Clone)]
pub struct CheckSite {
    pub span: Span,
    pub kind: CheckKind,
}

/// Everything a program has to cover, numbered as its probes number it.
#[derive(Debug, Clone, Default)]
pub struct Model {
    pub statements: Vec<Statement>,
    pub entries: Vec<Entry>,
    pub exits: Vec<Exit>,
    pub decisions: Vec<Decision>,
    pub branch_points: Vec<BranchPoint>,
    pub checks: Vec<CheckSite>,
    /// For each `on` branch probe: its branch point, and the outcome
    /// number of the branch's first label.
    pub on_probes: Vec<(u32, u32)>,
    /// For each decision: where its conditions start in the flat list of
    /// every decision's conditions.
    pub cond_base: Vec<u32>,
    pub cond_total: u32,
    /// A test program's coupling between tasks (LN-2380), from its
    /// system, not its code: empty for a program without tasks.
    pub coupling: Vec<coupling::Item>,
}

impl Model {
    pub fn add_statement(&mut self, span: Span, what: &'static str) -> u32 {
        self.statements.push(Statement { span, what });
        (self.statements.len() - 1) as u32
    }

    pub fn add_entry(&mut self, span: Span, name: String) -> u32 {
        self.entries.push(Entry { span, name });
        (self.entries.len() - 1) as u32
    }

    /// Returns the decision's number and where its conditions start.
    pub fn add_decision(&mut self, d: Decision) -> (u32, u32) {
        let base = self.cond_total;
        self.cond_total += d.conds.len() as u32;
        self.cond_base.push(base);
        self.decisions.push(d);
        ((self.decisions.len() - 1) as u32, base)
    }

    pub fn add_branch_point(&mut self, bp: BranchPoint) -> u32 {
        self.branch_points.push(bp);
        (self.branch_points.len() - 1) as u32
    }

    pub fn add_on_probe(&mut self, bp: u32, first_outcome: u32) -> u32 {
        self.on_probes.push((bp, first_outcome));
        (self.on_probes.len() - 1) as u32
    }

    pub fn add_check(&mut self, span: Span, kind: CheckKind) -> u32 {
        self.checks.push(CheckSite { span, kind });
        (self.checks.len() - 1) as u32
    }
}

/// What the runs did: a counter per item, and the distinct condition
/// vectors each decision was evaluated with.
#[derive(Debug, Clone, Default)]
pub struct Hits {
    pub runs: u64,
    pub statements: Vec<u64>,
    pub entries: Vec<u64>,
    /// Per decision: (vector key, times seen). See `mcdc::key`.
    pub vectors: Vec<Vec<(u64, u64)>>,
    /// Per branch point, per outcome.
    pub outcomes: Vec<Vec<u64>>,
    /// Per inserted check: [executed, failed].
    pub checks: Vec<[u64; 2]>,
    /// Per coupling item (LN-2380).
    pub coupling: Vec<u64>,
    /// Per decision: (first condition in `values`, number of conditions).
    layout: Vec<(u32, u32)>,
    on_probes: Vec<(u32, u32)>,
    check_kinds: Vec<CheckKind>,
    /// The values of the conditions of the decisions being evaluated:
    /// `mcdc::NOT_EVALUATED`, `FALSE`, or `TRUE`.
    values: Vec<u8>,
    last_check: Option<u32>,
}

impl Hits {
    /// Zero counts for every item of `model`.
    pub fn new(model: &Model) -> Hits {
        Hits {
            runs: 0,
            statements: vec![0; model.statements.len()],
            entries: vec![0; model.entries.len()],
            vectors: vec![Vec::new(); model.decisions.len()],
            outcomes: model
                .branch_points
                .iter()
                .map(|b| vec![0; b.outcomes.len()])
                .collect(),
            checks: vec![[0, 0]; model.checks.len()],
            coupling: vec![0; model.coupling.len()],
            layout: model
                .decisions
                .iter()
                .zip(&model.cond_base)
                .map(|(d, &b)| (b, d.conds.len() as u32))
                .collect(),
            on_probes: model.on_probes.clone(),
            check_kinds: model.checks.iter().map(|c| c.kind).collect(),
            values: vec![mcdc::NOT_EVALUATED; model.cond_total as usize],
            last_check: None,
        }
    }

    #[inline]
    pub fn statement(&mut self, id: u32) {
        self.statements[id as usize] += 1;
    }

    #[inline]
    pub fn entry(&mut self, id: u32) {
        self.entries[id as usize] += 1;
    }

    /// Condition `flat` (numbered across every decision) evaluated to `b`.
    #[inline]
    pub fn condition(&mut self, flat: u32, b: bool) {
        self.values[flat as usize] = if b { mcdc::TRUE } else { mcdc::FALSE };
    }

    /// Decision `d` finished with `outcome`: record its vector and clear
    /// its conditions for the next evaluation.
    pub fn decide(&mut self, d: u32, outcome: bool) {
        let (base, n) = self.layout[d as usize];
        let values = &mut self.values[base as usize..(base + n) as usize];
        let key = mcdc::key(values, outcome);
        values.fill(mcdc::NOT_EVALUATED);
        add_vector(&mut self.vectors[d as usize], key, 1);
    }

    #[inline]
    pub fn branch(&mut self, bp: u32, outcome: usize) {
        self.outcomes[bp as usize][outcome] += 1;
    }

    /// `on` branch probe `probe` ran with the value matching label `k` of
    /// its branch.
    #[inline]
    pub fn on_label(&mut self, probe: u32, k: usize) {
        let (bp, first) = self.on_probes[probe as usize];
        self.outcomes[bp as usize][first as usize + k] += 1;
    }

    #[inline]
    pub fn check(&mut self, id: u32) {
        self.checks[id as usize][0] += 1;
        self.last_check = Some(id);
    }

    /// The run stopped with error `code`: if it is the failure of the check
    /// that ran last, count it as failed.
    pub fn stopped(&mut self, code: &str) {
        if let Some(id) = self.last_check {
            if self.check_kinds[id as usize].codes().contains(&code) {
                self.checks[id as usize][1] += 1;
            }
        }
    }

    /// Add another set of hits for the same model.
    pub fn merge(&mut self, other: &Hits) {
        self.runs += other.runs;
        add_all(&mut self.statements, &other.statements);
        add_all(&mut self.entries, &other.entries);
        for (mine, theirs) in self.vectors.iter_mut().zip(&other.vectors) {
            for &(key, count) in theirs {
                add_vector(mine, key, count);
            }
        }
        for (mine, theirs) in self.outcomes.iter_mut().zip(&other.outcomes) {
            add_all(mine, theirs);
        }
        for (mine, theirs) in self.checks.iter_mut().zip(&other.checks) {
            mine[0] += theirs[0];
            mine[1] += theirs[1];
        }
        add_all(&mut self.coupling, &other.coupling);
    }
}

fn add_all(mine: &mut [u64], theirs: &[u64]) {
    for (a, b) in mine.iter_mut().zip(theirs) {
        *a += b;
    }
}

fn add_vector(list: &mut Vec<(u64, u64)>, key: u64, count: u64) {
    match list.iter_mut().find(|(k, _)| *k == key) {
        Some(entry) => entry.1 += count,
        None => list.push((key, count)),
    }
}

/// FNV-1a, 64 bits: identifies a source file's text in a `.taste` file.
pub fn hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests;
