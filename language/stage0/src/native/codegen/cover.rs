//! Coverage in native code: `lane taste --native` (LN-2390).
//!
//! The program is lowered with Taster's probes (`ir::lower_covered`), and
//! each probe becomes a few instructions that count into a block of
//! static memory, the **counts block**, which the executable writes to a
//! file `lane taste` names when it builds it, as the process ends: at the
//! end of the main procedure (with or without an exit status) and when a
//! run-time check stops it (`Runtime::emit_covered`). `lane taste` reads
//! the block back into a `Hits` (`Layout::hits`), exactly what the VM
//! counts for the same run (`vm/probes.rs`), so `.taste` files from either
//! engine merge.
//!
//! Where a probe's code goes. The IR is stack code, and native code is
//! generated a tree at a time, so a probe (an instruction with no
//! operands and no result) is placed by what it reads:
//! - a statement's, an entry's and an `on` branch's probes stand between
//!   trees, where the walk over the instructions meets them;
//! - a condition's and a decision's probes read the flag on top of the
//!   stack: they run right after the tree that gives that flag, whose
//!   value is then in rax (`expr`); such a tree is never a leaf read in
//!   place, and a condition is not fused into a compare and jump, so its
//!   value is always in rax once;
//! - a for-each's probe counts its test's two ways (`each_test`);
//! - an inserted check's probe counts once the code of the instruction
//!   that carries the check is done (`expr`, `arr`, `obj`, `coll`, a
//!   root): the check passed. A check that fails is counted from the
//!   failure record `fail` is given: each record is made while one
//!   instruction's tree is compiled, the innermost, so the record names
//!   the check that failed. The VM counts the check before it runs, so
//!   both count a check whose operands stopped the program as not run,
//!   and a check that failed as run and failed (as `Hits::stopped`: if
//!   the error is one its kind reports). A failure no check's record
//!   names is charged, as on the VM, to the last check that ran, if the
//!   error is one of its kind's.
//!   The checks of instructions a template compiles in place (a chain of
//!   `+`, a list's items) count at the end of the tree that holds them
//!   (LN-2391), and before it jumps away; when the run stops inside that
//!   tree, its failure stub counts those that ran before the failing
//!   check (`cover_stub`), and before a call of one of the program's
//!   routines, which may stop the run itself, the ones before the call
//!   count (`cover_before_call`). The tree's operands run in the order of
//!   the instructions, as on the VM (both stop at the same check).
//!
//! The counters: one word per statement, entry, branch-point outcome and
//! inserted check (run and passed); the last inserted check that passed
//! (its number plus 1); the failure record `fail` was given (0 if the
//! program didn't stop); and per decision a dense table of `2 * 3^n`
//! pairs of words, one per vector: each condition's value (0 not
//! evaluated, 1 false, 2 true, as `mcdc`) is kept in a byte while the
//! decision is evaluated, and the decision's probe adds `outcome + 2 *
//! sum(value_k * 3^k)` as the index of the vector to count, and clears
//! the bytes; each vector's first sight is numbered too, so the vectors
//! read back in the order the VM saw them. No hashing, and a fixed number
//! of instructions per probe. A decision of more than `MAX_CONDITIONS`
//! conditions is refused (L1455): measure it on the VM.

use std::collections::{HashMap, HashSet};

use super::super::pe::StaticPlace;
use super::super::runtime::CovHook;
use super::*;
use crate::ast::OnLabel;
use crate::taster::{mcdc, Hits, Model};

/// The most conditions a decision may have for `lane taste --native` to
/// record its vectors: its table is `2 * 3^n` pairs of words (1.8 MiB at
/// 10).
pub const MAX_CONDITIONS: usize = 10;

/// The largest counts block a build may have.
const MAX_BLOCK: u64 = 0x1000_0000;

/// "LANECOV1", the counts block's first word.
const MAGIC: i64 = 0x3156_4f43_454e_414c;

/// The counts block's header: the magic word, the address of `anchor`
/// (so a record's address can be read as an offset from it), the
/// failure record's address, the last inserted check executed, and how
/// many distinct vectors have been seen (each vector's first sight is
/// numbered, so they read back in the order the VM lists them).
const W_ANCHOR: i32 = 8;
const W_RECORD: i32 = 16;
const W_LAST: i32 = 24;
const W_SEEN: i32 = 32;
const HEADER: u32 = 40;

/// What `lane taste --native` asks of a build: the coverage model of the
/// program lowered with probes, and where the executable writes its
/// counts (a path the executable's system can open).
pub struct CoverSpec<'m> {
    pub model: &'m Model,
    pub counts_path: String,
    /// Count each conditional jump of the executable too (`--object`,
    /// LN-2392).
    pub object: bool,
}

/// The most conditional jumps `--object` counts (1 MiB of counters).
const MAX_BRANCHES: u32 = 1 << 16;

/// One conditional jump of the executable (`--object`, LN-2392).
#[derive(Clone, Debug)]
pub struct ObjectBranch {
    /// The source position its code traces to (line 0: none).
    pub span: Span,
    /// The listing's catalogue entry of the inserted code it belongs to
    /// (`CHK-INDEX`, `RUNTIME`, ...), or `None` for a source operation's
    /// template.
    pub inserted: Option<String>,
    /// The routine it is in, as the listing names it.
    pub routine: String,
}

/// Where each counter is in the counts block, to read it back.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub size: u32,
    statements: u32,
    entries: u32,
    outcomes: Vec<u32>,
    checks: u32,
    tables: Vec<u32>,
    conds: Vec<u32>,
    /// Each failure record, by its offset from the anchor, with its code
    /// and the inserted check whose failure it reports, if one does.
    records: Vec<(i64, &'static str, Option<u32>)>,
    /// The probes of the routines compiled that no code counts (an
    /// instruction after one that always stops, never run): their
    /// instructions in the IR.
    pub unplaced: Vec<u32>,
    /// With `--object`: where the branch counters start, and each
    /// conditional jump counted, in order.
    branch_base: u32,
    pub branches: Vec<ObjectBranch>,
}

/// What a native run counted.
pub struct NativeRun {
    pub hits: Hits,
    /// The run stopped at a failed run-time check: its error code, if the
    /// record is known.
    pub stopped: Option<Option<&'static str>>,
    /// With `--object`: how often each conditional jump was taken, and
    /// not taken (`Layout::branches`).
    pub branches: Vec<[u64; 2]>,
}

impl Layout {
    fn new(model: &Model, ir: &Ir) -> Result<Layout, Diagnostic> {
        let mut off = u64::from(HEADER);
        let mut take = |words: u64| {
            let at = off;
            off += 8 * words;
            at as u32
        };
        let statements = take(model.statements.len() as u64);
        let entries = take(model.entries.len() as u64);
        let outcomes = model
            .branch_points
            .iter()
            .map(|b| take(b.outcomes.len() as u64))
            .collect();
        let checks = take(model.checks.len() as u64);
        let mut tables = Vec::new();
        let mut conds = Vec::new();
        for d in &model.decisions {
            let n = d.conds.len();
            if n > MAX_CONDITIONS {
                return Err(Diagnostic::error(
                    "L1455",
                    d.span,
                    format!(
                        "this decision has {n} conditions, and `lane taste --native` records the vectors of decisions of at most {MAX_CONDITIONS}"
                    ),
                )
                .with_help("measure this program on the VM: `lane taste` without `--native`"));
            }
            conds.push(n as u32);
            tables.push(take(4 * 3u64.pow(n as u32)));
        }
        if off > MAX_BLOCK {
            let span = ir.spans.first().copied().unwrap_or_default();
            return Err(Diagnostic::error(
                "L1455",
                span,
                format!(
                    "the coverage counters of this program take {} MiB, more than `lane taste --native` gives them ({} MiB)",
                    off.div_ceil(1 << 20),
                    MAX_BLOCK >> 20
                ),
            )
            .with_help("measure this program on the VM: `lane taste` without `--native`"));
        }
        Ok(Layout {
            size: off as u32,
            statements,
            entries,
            outcomes,
            checks,
            tables,
            conds,
            records: Vec::new(),
            unplaced: Vec::new(),
            branch_base: off as u32,
            branches: Vec::new(),
        })
    }

    /// The counts an executable wrote (`bytes`), as Taster's hits for one
    /// run of the program `model` describes.
    pub fn hits(&self, model: &Model, bytes: &[u8]) -> Result<NativeRun, String> {
        if bytes.len() != self.size as usize {
            return Err(format!(
                "the counts file has {} bytes, and this build writes {}",
                bytes.len(),
                self.size
            ));
        }
        let word = |at: u32| {
            let at = at as usize;
            u64::from_le_bytes(bytes[at..at + 8].try_into().expect("8 bytes"))
        };
        if word(0) != MAGIC as u64 {
            return Err("the counts file doesn't start as this build writes it".into());
        }
        let words = |at: u32, n: usize| (0..n).map(|k| word(at + 8 * k as u32)).collect::<Vec<_>>();
        let mut hits = Hits::new(model);
        hits.runs = 1;
        hits.statements = words(self.statements, model.statements.len());
        hits.entries = words(self.entries, model.entries.len());
        for (k, b) in model.branch_points.iter().enumerate() {
            hits.outcomes[k] = words(self.outcomes[k], b.outcomes.len());
        }
        for (k, c) in words(self.checks, model.checks.len())
            .into_iter()
            .enumerate()
        {
            hits.checks[k][0] = c;
        }
        for (d, (&at, &n)) in self.tables.iter().zip(&self.conds).enumerate() {
            let len = 2 * 3usize.pow(n);
            let mut seen = Vec::new();
            for index in 0..len {
                let count = word(at + 16 * index as u32);
                if count == 0 {
                    continue;
                }
                let first = word(at + 16 * index as u32 + 8);
                let mut rest = index >> 1;
                let values: Vec<u8> = (0..n)
                    .map(|_| {
                        let v = (rest % 3) as u8;
                        rest /= 3;
                        v
                    })
                    .collect();
                let key = mcdc::key(&values, index & 1 == 1);
                seen.push((first, key, count));
            }
            seen.sort_unstable();
            hits.vectors[d] = seen.into_iter().map(|(_, k, c)| (k, c)).collect();
        }
        let record = word(W_RECORD as u32);
        let found = (record != 0).then(|| {
            let offset = record.wrapping_sub(word(W_ANCHOR as u32)) as i64;
            self.records
                .iter()
                .find(|(o, ..)| *o == offset)
                .map(|&(_, code, site)| (code, site))
        });
        // As `Hits::stopped`: the check that ran last (the one that
        // failed, run but not counted as passed, or else the last that
        // passed) failed, if the error is one of its kind's.
        if let Some(Some((code, site))) = found {
            let last = match site {
                Some(id) => {
                    hits.checks[id as usize][0] += 1;
                    Some(id as usize)
                }
                None => word(W_LAST as u32).checked_sub(1).map(|id| id as usize),
            };
            if let Some(id) = last {
                if model.checks[id].kind.codes().contains(&code) {
                    hits.checks[id][1] += 1;
                }
            }
        }
        let stopped = found.map(|f| f.map(|(code, _)| code));
        let branches = (0..self.branches.len() as u32)
            .map(|k| {
                let at = self.branch_base + 16 * k;
                [word(at), word(at + 8)]
            })
            .collect();
        Ok(NativeRun {
            hits,
            stopped,
            branches,
        })
    }
}

/// The coverage state of a build.
pub(super) struct Cover {
    block: Symbol,
    /// The conditions' value bytes, then three words to save registers in.
    scratch: Symbol,
    save: i32,
    anchor: Symbol,
    path: Symbol,
    dump: Label,
    layout: Layout,
    cond_base: Vec<u32>,
    on_probes: Vec<(u32, u32)>,
    /// The probes of the checks each instruction carries, and those that
    /// read the value it gives, by instruction.
    sites: HashMap<u32, Vec<u32>>,
    /// Where each instruction's tree starts (`Attached::lo`).
    lo: HashMap<u32, u32>,
    /// Every inserted check's probe, by instruction.
    site_probes: std::collections::BTreeSet<u32>,
    /// Each inserted check's position and kind.
    check_info: Vec<(Span, crate::taster::CheckKind)>,
    post: HashMap<u32, Vec<u32>>,
    /// The probes compiled into code.
    fired: HashSet<u32>,
    records: Vec<(Symbol, &'static str, Option<u32>)>,
    /// The instructions whose trees are being compiled, innermost last,
    /// each with the number of its compilation (`opened`).
    open: Vec<(u32, u32)>,
    opened: u32,
    /// The compilation whose code counts a check's probe: the tree's,
    /// whose code ends with it (0 for none).
    firing: u32,
    fired_by: HashMap<u32, u32>,
}

/// What a failure stub counts before it reports (LN-2391): the checks of
/// the trees being compiled when the stub was asked for that had run
/// before the failing one, compiled in place and counted at their tree's
/// end, which the failure keeps the program from reaching.
pub(super) struct StubCover {
    probes: Vec<u32>,
    /// The compilations open then.
    open: Vec<u32>,
}

impl Cover {
    pub(super) fn new(
        ir: &Ir,
        spec: &CoverSpec,
        a: &mut Asm,
        img: &mut Image,
    ) -> Result<Cover, Diagnostic> {
        let model = spec.model;
        let layout = Layout::new(model, ir)?;
        let extra = if spec.object { 16 * MAX_BRANCHES } else { 0 };
        let block = img.bss(layout.size + extra, 16);
        if spec.object {
            // From the runtime routines on, every conditional jump.
            a.count_branches(block, layout.size as i32, MAX_BRANCHES);
        }
        let save = model.cond_total.next_multiple_of(8) as i32;
        let scratch = img.bss(save as u32 + 24, 16);
        let anchor = img.rdata(&[0; 8], 8);
        let mut path = spec.counts_path.as_bytes().to_vec();
        path.push(0);
        let path = img.rdata(&path, 1);
        let Attached { lo, checks, post } = attach(ir);
        let site_probes = (0..ir.code.len() as u32)
            .filter(|&p| matches!(ir.code[p as usize], Op::CovSite(_)))
            .collect();
        Ok(Cover {
            block,
            scratch,
            save,
            anchor,
            path,
            dump: a.new_label(),
            layout,
            cond_base: model.cond_base.clone(),
            on_probes: model.on_probes.clone(),
            lo,
            sites: checks,
            site_probes,
            check_info: model.checks.iter().map(|c| (c.span, c.kind)).collect(),
            post,
            fired: HashSet::new(),
            records: Vec::new(),
            open: Vec::new(),
            opened: 0,
            firing: 0,
            fired_by: HashMap::new(),
        })
    }

    pub(super) fn hook(&self) -> CovHook {
        CovHook {
            dump: self.dump,
            record: Mem::Symbol(self.block, W_RECORD),
        }
    }

    /// Is `x` read by a probe after it (it is never a leaf read in place)?
    pub(super) fn read_after(&self, x: X) -> bool {
        self.post.contains_key(&x)
    }
}

/// Where each probe's code goes (see the top of this file): the probes of
/// the checks an instruction carries, and the ones that read the value an
/// instruction gives, by instruction. The statement, entry and
/// `on` probes are met by the walk over the instructions.
fn attach(ir: &Ir) -> Attached {
    let mut lo: HashMap<u32, u32> = HashMap::new();
    let mut checks: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut post: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut ranges = vec![(ir.init_entry, ir.init_end)];
    ranges.extend(ir.funcs.iter().map(|f| (f.entry, f.end)));
    // A range check the ranges proved and `--audit-checks` audits isn't
    // compiled natively (`Cg::peel`): its operand's tree stands for it.
    let mut first_operand: HashMap<u32, u32> = HashMap::new();
    let peel = |mut x: u32, first: &HashMap<u32, u32>| {
        while let Op::RangeCheck(id) = ir.code[x as usize] {
            match first.get(&x) {
                Some(&o) if ir.ranges[id as usize].3.is_some() => x = o,
                _ => break,
            }
        }
        x
    };
    let mut sites = Vec::new();
    for (start, end) in ranges {
        let mut stack: Vec<u32> = Vec::new();
        for at in start..end {
            let op = &ir.code[at as usize];
            if op.is_probe() {
                match op {
                    Op::CovCond(_) | Op::CovDecide(_) | Op::CovForEach(_) => {
                        if let Some(&top) = stack.last() {
                            post.entry(top).or_default().push(at);
                        }
                    }
                    Op::CovSite(_) => {
                        if let Some(x) = (at + 1..end).find(|&k| !ir.code[k as usize].is_probe()) {
                            sites.push((at, x));
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let (pops, pushes) = ir.effect(at);
            let from = stack.len().saturating_sub(pops);
            let operands = stack.split_off(from);
            if let Some(&o) = operands.first() {
                first_operand.insert(at, o);
                lo.insert(at, lo.get(&o).copied().unwrap_or(o));
            } else {
                // With the probes just before it (its check's).
                let mut first = at;
                while first > start && ir.code[first as usize - 1].is_probe() {
                    first -= 1;
                }
                lo.insert(at, first);
            }
            if pushes {
                stack.push(at);
            }
        }
    }
    for (at, x) in sites {
        checks.entry(peel(x, &first_operand)).or_default().push(at);
    }
    let post = post
        .into_iter()
        .map(|(x, probes)| (peel(x, &first_operand), probes))
        .collect();
    Attached { lo, checks, post }
}

/// `attach`'s result.
struct Attached {
    /// Where each instruction's tree starts: its first operand's tree's
    /// start, or for one with no operands, the probes just before it.
    lo: HashMap<u32, u32>,
    checks: HashMap<u32, Vec<u32>>,
    post: HashMap<u32, Vec<u32>>,
}

impl Cg<'_> {
    /// Instruction `x`'s tree starts compiling.
    pub(super) fn cover_enter(&mut self, x: X) {
        if let Some(c) = &mut self.cover {
            c.opened += 1;
            c.open.push((x, c.opened));
        }
    }

    /// Instruction `x`'s tree is compiled, giving a `sc` (`None` if it
    /// gives no single value, or failed to compile): the probes of the
    /// checks it carries (they passed), then those reading the flag it
    /// gave, now in rax.
    pub(super) fn cover_exit(&mut self, x: X, sc: Option<Sc>) {
        let Some(c) = &mut self.cover else { return };
        let (_, id) = c.open.pop().unwrap_or((x, 0));
        c.firing = id;
        // The checks of the tree's instructions compiled in place, inside
        // this one's template (a chain of `+`, a list's items), and its own.
        let lo = c.lo.get(&x).copied().unwrap_or(x);
        let mut probes: Vec<u32> = c
            .site_probes
            .range(lo..x)
            .filter(|p| !c.fired.contains(p))
            .copied()
            .collect();
        if sc == Some(Sc::Bool) {
            probes.extend(c.post.get(&x).into_iter().flatten());
        }
        for p in probes {
            self.cover_probe(p);
        }
    }

    /// Before the instruction being compiled jumps away (a `return`, an
    /// arm's condition): the probes of the checks of its tree compiled so
    /// far in place, which passed. Keeps every register and the stack.
    pub(super) fn cover_flush(&mut self) {
        let Some(c) = &mut self.cover else { return };
        let Some(&(x, id)) = c.open.last() else {
            return;
        };
        c.firing = id;
        let lo = c.lo.get(&x).copied().unwrap_or(x);
        let probes: Vec<u32> = c
            .site_probes
            .range(lo..x)
            .filter(|p| !c.fired.contains(p))
            .copied()
            .collect();
        for p in probes {
            self.cover_probe(p);
        }
    }

    /// Before a call of a routine of the program, which can stop the run
    /// itself: the probes of the checks compiled in place in the trees
    /// being compiled that ran before it (before the call's instruction),
    /// as `cover_flush`. Keeps every register and the stack.
    pub(super) fn cover_before_call(&mut self) {
        let Some(c) = &mut self.cover else { return };
        let Some(&(x, id)) = c.open.last() else {
            return;
        };
        c.firing = id;
        let mut probes: Vec<u32> = Vec::new();
        for &(y, _) in &c.open {
            let lo = c.lo.get(&y).copied().unwrap_or(y);
            let end = x.min(y);
            if lo < end {
                probes.extend(
                    c.site_probes
                        .range(lo..end)
                        .filter(|p| !c.fired.contains(p)),
                );
            }
        }
        probes.sort_unstable();
        probes.dedup();
        for p in probes {
            self.cover_probe(p);
        }
    }

    /// A probe the walk over the instructions meets: a statement's, an
    /// entry's, an `on` branch's.
    pub(super) fn cover_between(&mut self, at: X) {
        if let Some(c) = &mut self.cover {
            c.firing = 0;
        }
        if self.cover.is_some()
            && matches!(
                self.op(at),
                Op::CovStmt(_) | Op::CovEntry(_) | Op::CovOn(..)
            )
        {
            self.cover_probe(at);
        }
    }

    /// The for-each probe reading the test `x` (`EachTest`), if there is
    /// one: its counters for "next item" and "no items left".
    pub(super) fn cover_each(&mut self, x: X) -> Option<(Mem, Mem)> {
        let c = self.cover.as_mut()?;
        let p = *c.post.get(&x)?.first()?;
        let Op::CovForEach(bp) = self.ir.code[p as usize] else {
            return None;
        };
        c.fired.insert(p);
        let at = c.layout.outcomes[bp as usize] as i32;
        Some((Mem::Symbol(c.block, at), Mem::Symbol(c.block, at + 8)))
    }

    /// A failure record made, for reading the counts back: its code, and
    /// the inserted check whose failure it reports. That is a check of the
    /// tree of the innermost instruction being compiled: the one at the
    /// record's position whose kind reports its code, or else the
    /// instruction's own.
    pub(super) fn cover_record(&mut self, s: Symbol, code: &'static str, span: Span) {
        let ir = self.ir;
        let Some(c) = &mut self.cover else { return };
        let Some(&(x, _)) = c.open.last() else {
            c.records.push((s, code, None));
            return;
        };
        let id_of = |p: u32| match ir.code[p as usize] {
            Op::CovSite(id) => Some(id),
            _ => None,
        };
        let lo = c.lo.get(&x).copied().unwrap_or(x);
        let at = c
            .site_probes
            .range(lo..x)
            .filter_map(|&p| id_of(p))
            .find(|&id| {
                let (at, kind) = c.check_info[id as usize];
                at == span && kind.codes().contains(&code)
            });
        let own = || c.sites.get(&x)?.first().and_then(|&p| id_of(p));
        let site = at.or_else(own);
        c.records.push((s, code, site));
    }

    /// A failure stub asked for (`Cg::stub`): the probes of the checks of
    /// the trees being compiled that run before the failing one (at the
    /// stub's position whose kind reports `code`, or the innermost
    /// instruction's own), not yet counted. Those whose counting code
    /// another tree's end gives, one compiled after, run before the stub
    /// and are dropped when the stub is placed (`cover_stub_counts`).
    pub(super) fn cover_stub(&self, code: &'static str, span: Span) -> Option<StubCover> {
        let c = self.cover.as_ref()?;
        let &(x, _) = c.open.last()?;
        let lo = c.lo.get(&x).copied().unwrap_or(x);
        let matches = |p: u32| match self.ir.code[p as usize] {
            Op::CovSite(id) => {
                let (at, kind) = c.check_info[id as usize];
                at == span && kind.codes().contains(&code)
            }
            _ => false,
        };
        let failing = c
            .site_probes
            .range(lo..x)
            .copied()
            .find(|&p| matches(p))
            .or_else(|| c.sites.get(&x)?.first().copied())?;
        let mut probes: Vec<u32> = Vec::new();
        for &(y, _) in &c.open {
            let lo = c.lo.get(&y).copied().unwrap_or(y);
            let end = failing.min(y);
            if lo < end {
                probes.extend(
                    c.site_probes
                        .range(lo..end)
                        .filter(|p| !c.fired.contains(p)),
                );
            }
        }
        probes.sort_unstable();
        probes.dedup();
        Some(StubCover {
            probes,
            open: c.open.iter().map(|&(_, id)| id).collect(),
        })
    }

    /// In a failure stub (`cover_stub`): count the checks that ran before
    /// the failing one and whose counting code comes after it, at the end
    /// of a tree open when the stub was asked for.
    pub(super) fn cover_stub_counts(&mut self, sc: &StubCover) {
        let Some(c) = &self.cover else { return };
        let at = c.layout.checks;
        let counters: Vec<Mem> = sc
            .probes
            .iter()
            .filter(|p| c.fired_by.get(p).is_some_and(|by| sc.open.contains(by)))
            .filter_map(|&p| match self.ir.code[p as usize] {
                Op::CovSite(id) => Some(Mem::Symbol(c.block, (at + 8 * id) as i32)),
                _ => None,
            })
            .collect();
        for m in counters {
            self.a.add_mem_imm8(W64, m, 1);
        }
    }

    /// The code of probe `p`, once.
    fn cover_probe(&mut self, p: u32) {
        let c = self.cover.as_mut().expect("coverage");
        if !c.fired.insert(p) {
            return;
        }
        c.fired_by.insert(p, c.firing);
        let (block, scratch, save) = (c.block, c.scratch, c.save);
        let counter = |at: u32, k: u32| Mem::Symbol(block, (at + 8 * k) as i32);
        match self.ir.code[p as usize] {
            Op::CovStmt(id) => {
                let at = c.layout.statements;
                self.a.add_mem_imm8(W64, counter(at, id), 1);
            }
            Op::CovEntry(id) => {
                let at = c.layout.entries;
                self.a.add_mem_imm8(W64, counter(at, id), 1);
            }
            Op::CovSite(id) => {
                let at = c.layout.checks;
                self.a.add_mem_imm8(W64, counter(at, id), 1);
                self.a
                    .store_imm(W64, Mem::Symbol(block, W_LAST), id as i32 + 1);
            }
            Op::CovCond(flat) => {
                // The condition's byte: 2 if the flag in al is true, else 1.
                self.a.store(W64, Mem::Symbol(scratch, save), Rcx);
                self.a.test_ri(W32, Rax, 0xFF);
                self.a.setcc(Cond::Ne, Rcx);
                self.a.alu_ri(Alu::Add, W32, Rcx, 1);
                self.a.store8(Mem::Symbol(scratch, flat as i32), Rcx);
                self.a.load(W64, Rcx, Mem::Symbol(scratch, save));
            }
            Op::CovDecide(d) => {
                let was = self.a.pause_branches(true);
                let base = c.cond_base[d as usize] as i32;
                let n = c.layout.conds[d as usize];
                let table = c.layout.tables[d as usize] as i32;
                let s = |k: i32| Mem::Symbol(scratch, save + 8 * k);
                self.a.store(W64, s(0), Rcx);
                self.a.store(W64, s(1), Rdx);
                self.a.store(W64, s(2), R8);
                // rcx = the outcome, then plus 2 * value_k * 3^k for each
                // condition, whose byte is cleared for the next evaluation.
                self.a.test_ri(W32, Rax, 0xFF);
                self.a.setcc(Cond::Ne, Rcx);
                self.a.movzx_r8(W32, Rcx, Rcx);
                for k in 0..n as i32 {
                    let byte = Mem::Symbol(scratch, base + k);
                    self.a.load_u8(Rdx, byte);
                    self.a.imul_rri(W32, Rdx, Rdx, 2 * 3i32.pow(k as u32));
                    self.a.alu_rr(Alu::Add, W32, Rcx, Rdx);
                    self.a.alu_rr(Alu::Xor, W32, Rdx, Rdx);
                    self.a.store8(byte, Rdx);
                }
                // The vector's pair of words: its count, and when it was
                // first seen.
                self.a.lea(Rdx, Mem::Symbol(block, table));
                self.a.alu_rr(Alu::Add, W64, Rcx, Rcx);
                self.a.load(W64, R8, Mem::Index(Rdx, Rcx, 8, 0));
                let seen = self.a.new_label();
                self.a.test_rr(W64, R8, R8);
                self.a.jcc(Cond::Ne, seen);
                self.a.load(W64, R8, Mem::Symbol(block, W_SEEN));
                self.a.alu_ri(Alu::Add, W64, R8, 1);
                self.a.store(W64, Mem::Symbol(block, W_SEEN), R8);
                self.a.store(W64, Mem::Index(Rdx, Rcx, 8, 8), R8);
                self.a.alu_rr(Alu::Xor, W32, R8, R8);
                self.a.bind(seen);
                self.a.alu_ri(Alu::Add, W64, R8, 1);
                self.a.store(W64, Mem::Index(Rdx, Rcx, 8, 0), R8);
                self.a.load(W64, R8, s(2));
                self.a.load(W64, Rdx, s(1));
                self.a.load(W64, Rcx, s(0));
                self.a.pause_branches(was);
            }
            Op::CovOn(probe, set, slot) => {
                // Which label of the branch the value matched, compared as
                // `OnTest` compares (the first that matches counts).
                let (bp, first) = c.on_probes[probe as usize];
                let at = c.layout.outcomes[bp as usize];
                let Some(VarInfo {
                    var: Var::Scalar(_, t),
                    ..
                }) = self.var_of(Slot::Local(slot)).cloned()
                else {
                    return;
                };
                let done = self.a.new_label();
                let was = self.a.pause_branches(true);
                self.a.load(W64, Rax, t.mem(0));
                for (j, label) in self.ir.label_sets[set as usize].iter().enumerate() {
                    let next = self.a.new_label();
                    match label {
                        OnLabel::Member(m) => {
                            let k = self.members[&m.norm].1;
                            self.a.cmp_ri(W64, Rax, k as i32);
                            self.a.jcc(Cond::Ne, next);
                        }
                        OnLabel::Null(_) => {
                            self.a.test_rr(W32, Rax, Rax);
                            self.a.jcc(Cond::Ne, next);
                        }
                        OnLabel::NotNull(_) => {
                            self.a.test_rr(W32, Rax, Rax);
                            self.a.jcc(Cond::E, next);
                        }
                    }
                    self.a.add_mem_imm8(W64, counter(at, first + j as u32), 1);
                    self.a.jmp(done);
                    self.a.bind(next);
                }
                self.a.bind(done);
                self.a.pause_branches(was);
            }
            Op::CovForEach(_) => {}
            _ => unreachable!("a probe"),
        }
    }

    /// The routine that writes the counts block out (`CovHook::dump`).
    pub(super) fn cover_emit_dump(&mut self) {
        // The last code: every branch counted is before it.
        self.a.pause_branches(true);
        let counted = self.a.branches_counted() as u32;
        let Some(c) = &mut self.cover else { return };
        if counted > 0 {
            c.layout.size = c.layout.branch_base + 16 * counted;
        }
        let (dump, block, anchor, path, size) = (c.dump, c.block, c.anchor, c.path, c.layout.size);
        self.section = self.tracer.section("runtime routines (coverage)".into());
        self.tag(What::Inserted(Ins::Runtime), Span::default());
        let os = self.a.new_label();
        self.a.bind(dump);
        self.a.name_label(dump, "coverage_dump");
        self.a.mov_ri64(Rax, MAGIC);
        self.a.store(W64, Mem::Symbol(block, 0), Rax);
        self.a.lea(Rax, Mem::Symbol(anchor, 0));
        self.a.store(W64, Mem::Symbol(block, W_ANCHOR), Rax);
        self.a.jmp(os);
        self.rt.emit_cov_dump(&mut self.a, os, path, block, size);
    }

    /// Once the program is compiled: the layout `lane taste` reads the
    /// counts by, with each record's place and the probes no code counts.
    pub(super) fn cover_layout(
        &mut self,
        code: &super::super::x86::Assembled,
        branches: Option<super::super::x86::Branches>,
    ) -> Option<Layout> {
        let c = self.cover.take()?;
        let mut layout = c.layout;
        if let Some(b) = branches {
            let mut names: Vec<(usize, &str)> =
                code.names.iter().map(|(o, n)| (*o, n.as_str())).collect();
            names.sort_by_key(|n| n.0);
            layout.branches = b
                .sites
                .iter()
                .map(|&(tag, label)| {
                    let at = code.label_offset(label);
                    let t = &self.tracer.trace.tags[tag as usize];
                    let routine = names
                        .partition_point(|n| n.0 <= at)
                        .checked_sub(1)
                        .map_or("", |k| names[k].1);
                    ObjectBranch {
                        span: t.span,
                        inserted: match t.what {
                            What::Source => None,
                            What::Inserted(item) => Some(item.id()),
                        },
                        routine: routine.to_string(),
                    }
                })
                .collect();
        }
        let place = |s: Symbol| match self.img.static_place(s) {
            Some(StaticPlace::Rdata(o)) => Some(i64::from(o)),
            _ => None,
        };
        if let Some(anchor) = place(c.anchor) {
            layout.records = c
                .records
                .iter()
                .filter_map(|&(s, code, site)| place(s).map(|o| (o - anchor, code, site)))
                .collect();
        }
        let mut ranges = vec![(self.ir.init_entry, self.ir.init_end)];
        ranges.extend(
            self.funcs
                .iter()
                .filter(|f| f.status == Status::Done)
                .map(|f| (f.info.entry, f.info.end)),
        );
        for (start, end) in ranges {
            for at in start..end {
                if self.ir.code[at as usize].is_probe() && !c.fired.contains(&at) {
                    layout.unplaced.push(at);
                }
            }
        }
        Some(layout)
    }
}
