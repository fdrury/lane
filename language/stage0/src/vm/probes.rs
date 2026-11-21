//! Coverage probes for Taster (`taster/mod.rs`), while running: the
//! lowering adds them to the Lane IR (`ir/probes.rs`), and the VM counts
//! them into `Hits`.
//!
//! The probes only read: each one counts, or looks at the value on top of
//! the stack, and none changes the stack, a variable, or where control
//! goes, so a program runs the same with them as without them.

use super::{Op, Vm};
use crate::taster::Hits;
use crate::value::{label_matches, Value, R};

impl Vm<'_> {
    /// Count the probes of a program compiled with coverage into `hits`.
    pub fn set_coverage(&mut self, hits: Hits) {
        self.cov = Some(Box::new(hits));
    }

    pub fn take_coverage(&mut self) -> Option<Hits> {
        self.cov.take().map(|h| *h)
    }

    /// `run_entry`, counting the run, and the inserted check that stopped
    /// it, if one did.
    pub fn run_entry_covered(&mut self, entry: &str) -> R<()> {
        let result = self.run_entry(entry);
        if let Some(h) = self.cov.as_deref_mut() {
            h.runs += 1;
            if let Err(e) = &result {
                h.stopped(e.code);
            }
        }
        result
    }

    /// Run a probe instruction.
    pub(super) fn probe(&mut self, op: &Op) {
        let top = match self.stack.last() {
            Some(Value::Bool(b)) => Some(*b),
            _ => None,
        };
        if let Op::CovOn(probe, set, slot) = op {
            let v = self.slot_ref(crate::ir::Slot::Local(*slot));
            let k = self.ir.label_sets[*set as usize]
                .iter()
                .position(|l| label_matches(l, v));
            if let (Some(h), Some(k)) = (self.cov.as_deref_mut(), k) {
                h.on_label(*probe, k);
            }
            return;
        }
        let Some(h) = self.cov.as_deref_mut() else {
            return;
        };
        match op {
            Op::CovStmt(id) => h.statement(*id),
            Op::CovEntry(id) => h.entry(*id),
            Op::CovSite(id) => h.check(*id),
            Op::CovCond(flat) => {
                if let Some(b) = top {
                    h.condition(*flat, b);
                }
            }
            Op::CovDecide(id) => {
                if let Some(b) = top {
                    h.decide(*id, b);
                }
            }
            Op::CovForEach(bp) => {
                if let Some(b) = top {
                    h.branch(*bp, if b { 0 } else { 1 });
                }
            }
            _ => {}
        }
    }
}
