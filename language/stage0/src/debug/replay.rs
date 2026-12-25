//! Stepping backwards (LN-1585): a run on the VM is exact to replay, so
//! the debugger goes back by putting the VM back to a state it kept and
//! running forward from there, silently, to the statement it wants.
//!
//! - **A position** in the run is how many statements have started
//!   before it (`count`): the statement it stops at is the next.
//! - **The world outside** is read and changed only through the built-ins
//!   `vm::touches_outside` names (a file opened, read, created, written,
//!   a file's text or length, the current folder). The first time the
//!   run comes to one, it runs and its result is recorded ([`Tape`]); a
//!   replay gets the recorded result and touches nothing, so a file is
//!   written once and standard input read once. The arguments are the
//!   run's own. Standard output and error are written each time, and the
//!   editor is sent only the bytes past those it has shown ([`Outputs`]).
//! - **Snapshots** of the VM ([`Snapshots`]) are taken every so many
//!   statements while the run goes further than before, and kept within
//!   a memory budget: over it, every other one is dropped and they are
//!   taken half as often.
//! - **A stretch** of the run is a part of it the VM can be put back
//!   into while it runs: the module values' code, and the main
//!   procedure. In a program with tasks (LN-1590) each job is a stretch,
//!   and so is the scenario between two jobs, because a job runs inside
//!   the scenario's `run_until` (`tasks::run`), on the Rust stack as well
//!   as the VM's, and only the VM's is in a snapshot. A snapshot keeps
//!   the system's state too (`tasks::run::Live`: the tasks' states, the
//!   connections, what is published and not yet seen, the time), and one
//!   is taken at the start of each stretch, the latest only kept
//!   (`Snapshots::take`). Going back to a snapshot in the stretch the run
//!   is in puts the VM and the system back; going back to one in an
//!   earlier stretch starts the run again, runs it silently to that
//!   stretch's start, and puts them back there (LN-1741). Logical time is
//!   the run's own, so the run comes there the same way.
//!
//! Compared: rr and WinDbg's Time Travel Debugging record a native
//! program's system calls and its instructions' effects, at several
//! times the run's cost, because native code can read the world anywhere;
//! gdb's `record full` keeps every instruction's changes, which is slower
//! still and bounded by a buffer. A Lane program reads the world only
//! through its process built-ins, so recording their results and keeping
//! snapshots is enough, and a run that is not stepped back costs only the
//! snapshots.

use std::collections::HashSet;
use std::rc::Rc;

use crate::ir::Builtin;
use crate::tasks::run::Live;
use crate::value::{Value, R};
use crate::vm::VmState;

/// The statements between snapshots at first.
pub const INTERVAL: u64 = 10_000;

/// The memory snapshots and the recorded inputs may hold unless the
/// launch's `stepBackMemory` says otherwise (LN-1603): estimated as the
/// values the snapshots keep that the others don't share, at the size of
/// a VM value each, and the bytes recorded. It is an estimate, not the
/// memory allocated: a record's or an array's own header, a vector's
/// spare capacity and the frames aren't counted.
pub const BUDGET: usize = 256 << 20;

/// The most `stepBackMemory` may give, in MiB: 64 GiB.
pub const MAX_BUDGET_MEBIBYTES: i64 = 65_536;

/// Each built-in result that came from outside, in the order the run
/// came to them, and how far a replay has got.
#[derive(Default)]
pub struct Tape {
    results: Vec<Recorded>,
    pub at: usize,
    bytes: usize,
}

/// A result as recorded: the bytes of a read kept as bytes, not as VM
/// values (a chunk is 65,536 of them).
enum Recorded {
    Result(R<Option<Value>>),
    /// `read_file`'s text.
    Text(Vec<u8>),
    /// A `read_result` record whose field `field` held `len` bytes, the
    /// first of them `bytes` and the rest 0; that field is null here.
    Chunk {
        record: Value,
        field: usize,
        bytes: Vec<u8>,
        len: usize,
    },
}

impl Tape {
    /// The next recorded result, on a replay; `None` once the replay has
    /// come to where the run first went.
    pub fn replayed(&mut self) -> Option<R<Option<Value>>> {
        let r = self.results.get(self.at)?;
        self.at += 1;
        Some(match r {
            Recorded::Result(r) => r.clone(),
            Recorded::Text(bytes) => Ok(Some(Value::text_of(bytes))),
            Recorded::Chunk {
                record,
                field,
                bytes,
                len,
            } => {
                let Value::Record(r) = record else {
                    unreachable!("a chunk is recorded from a record")
                };
                let mut items: Vec<Value> = bytes
                    .iter()
                    .map(|b| Value::Bits {
                        value: u64::from(*b),
                        width: 8,
                    })
                    .collect();
                items.resize(*len, Value::Bits { value: 0, width: 8 });
                let mut r = (**r).clone();
                r.fields[*field] = Value::array(items);
                Ok(Some(Value::Record(Rc::new(r))))
            }
        })
    }

    /// Record a result the run got from outside for the first time.
    pub fn record(&mut self, b: Builtin, result: &R<Option<Value>>) {
        let recorded = match (b, result) {
            (Builtin::ReadFile, Ok(Some(Value::Array(a)))) => {
                let bytes = a
                    .iter()
                    .map(|c| match c {
                        Value::Char(c) => *c,
                        _ => 0,
                    })
                    .collect();
                Recorded::Text(bytes)
            }
            (Builtin::Process(_), Ok(Some(Value::Record(r)))) => match chunk_of(r) {
                Some((field, bytes, len)) => {
                    let mut record = (**r).clone();
                    record.fields[field] = Value::Null;
                    Recorded::Chunk {
                        record: Value::Record(Rc::new(record)),
                        field,
                        bytes,
                        len,
                    }
                }
                None => Recorded::Result(result.clone()),
            },
            _ => Recorded::Result(result.clone()),
        };
        self.bytes += match &recorded {
            Recorded::Text(b) | Recorded::Chunk { bytes: b, .. } => b.len(),
            Recorded::Result(_) => 0,
        } + std::mem::size_of::<Recorded>();
        self.results.push(recorded);
        self.at = self.results.len();
    }

    /// About how much memory the recorded results take.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

/// A record field that holds an array of bytes (`read_chunk`'s data):
/// its position, its bytes up to the last that isn't 0, and its length.
fn chunk_of(r: &crate::value::RecordValue) -> Option<(usize, Vec<u8>, usize)> {
    r.fields.iter().enumerate().find_map(|(k, f)| {
        let Value::Array(a) = f else {
            return None;
        };
        if a.len() < 256 {
            return None;
        }
        let mut bytes = Vec::with_capacity(a.len());
        for item in a.iter() {
            match item {
                Value::Bits { value, width: 8 } => bytes.push(*value as u8),
                _ => return None,
            }
        }
        let used = bytes.iter().rposition(|b| *b != 0).map_or(0, |k| k + 1);
        bytes.truncate(used);
        Some((k, bytes, a.len()))
    })
}

/// How much of standard output (0) and standard error (1) this run has
/// written, and how much the editor has been shown: a replay writes the
/// same bytes again, and only those past what was shown are sent.
#[derive(Default)]
pub struct Outputs {
    pub written: [usize; 2],
    pub shown: [usize; 2],
}

impl Outputs {
    /// `n` more bytes written to stream `which`: how many of them, at the
    /// end, are new to the editor.
    pub fn write(&mut self, which: usize, n: usize) -> usize {
        let from = self.written[which];
        let to = from + n;
        self.written[which] = to;
        let new = to.saturating_sub(self.shown[which].max(from));
        self.shown[which] = self.shown[which].max(to);
        new
    }
}

/// The VM as it was when a statement was about to start.
pub struct Snapshot {
    /// How many statements had started before it.
    pub pos: u64,
    /// The statement's first instruction.
    pub pc: usize,
    pub state: VmState,
    /// How far the run had got along the tape and the outputs.
    pub tape_at: usize,
    pub written: [usize; 2],
    /// The statement each frame was last at (`Session::starts`).
    pub starts: Vec<u32>,
    /// The last statement started at each depth or shallower
    /// (`Session::latest`), before this one.
    pub latest: Vec<Option<u64>>,
    /// The stretch of the run it is in (`Session::stretch`).
    pub stretch: u64,
    /// A program with tasks' system as it was (LN-1590).
    pub live: Option<Box<Live>>,
    /// The values it keeps that the snapshots before it don't share.
    cells: usize,
    /// It was taken only because a stretch began (`Snapshots::take`).
    extra: bool,
}

impl Snapshot {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        pos: u64,
        pc: usize,
        state: VmState,
        tape_at: usize,
        written: [usize; 2],
        starts: Vec<u32>,
        latest: Vec<Option<u64>>,
        stretch: u64,
        live: Option<Box<Live>>,
    ) -> Snapshot {
        Snapshot {
            pos,
            pc,
            state,
            tape_at,
            written,
            starts,
            latest,
            stretch,
            live,
            cells: 0,
            extra: false,
        }
    }
}

/// The snapshots kept, oldest first, and when the next is due.
pub struct Snapshots {
    list: Vec<Snapshot>,
    /// Where each array, record and collection a snapshot keeps is held,
    /// so one shared by several is counted once.
    seen: HashSet<usize>,
    cells: usize,
    interval: u64,
    next: u64,
    /// The memory they and the recorded inputs may hold ([`BUDGET`]).
    budget: usize,
}

impl Default for Snapshots {
    fn default() -> Snapshots {
        Snapshots {
            list: Vec::new(),
            seen: HashSet::new(),
            cells: 0,
            interval: INTERVAL,
            next: 0,
            budget: BUDGET,
        }
    }
}

impl Snapshots {
    /// Keep them and the recorded inputs within `bytes` (the launch's
    /// `stepBackMemory`).
    pub fn set_budget(&mut self, bytes: usize) {
        self.budget = bytes;
    }

    /// The memory they may hold.
    #[cfg(test)]
    pub fn budget(&self) -> usize {
        self.budget
    }

    /// Is a snapshot due at position `pos`, in stretch `stretch`? One is
    /// taken at the first statement, at the first of each stretch after
    /// (the main procedure's first; each job's, and the scenario's first
    /// after a job), and every so often after the last.
    pub fn due(&self, pos: u64, stretch: u64) -> bool {
        match self.list.last() {
            None => true,
            Some(last) if pos <= last.pos => false,
            Some(last) => pos >= self.next || last.stretch != stretch,
        }
    }

    /// Keep `snapshot`, then thin them out while they and the `tape`
    /// bytes recorded beside them are over the budget. The next is due
    /// after as many statements as the interval, or as values this one
    /// kept of its own, so a program whose state changes a lot spends no
    /// more time on snapshots than on running.
    ///
    /// One taken only because a stretch began (a job, or the scenario
    /// after one, LN-1590) is there so that going back in that stretch
    /// needn't start the run again; going back to an earlier stretch
    /// starts it again whatever is kept. So only the latest such is kept:
    /// a new one replaces it, and it doesn't put the next one off, so a
    /// program with many short jobs keeps as many snapshots as one
    /// without.
    pub fn take(&mut self, mut snapshot: Snapshot, tape: usize) {
        snapshot.extra = self.list.last().is_some_and(|last| {
            snapshot.pos < self.next
                && last.state.in_module_values() == snapshot.state.in_module_values()
        });
        if snapshot.extra && self.list.last().is_some_and(|last| last.extra) {
            if let Some(last) = self.list.pop() {
                self.cells -= last.cells;
            }
        }
        // A snapshot that may be replaced is counted whole, its values
        // shared or not, and leaves no mark in `seen`: the values only it
        // kept go when it goes, and their places may be used again.
        snapshot.cells = match snapshot.extra {
            true => measure(&snapshot, &mut HashSet::new()),
            false => measure(&snapshot, &mut self.seen),
        };
        self.cells += snapshot.cells;
        if !snapshot.extra {
            self.next = snapshot.pos + self.interval.max(snapshot.cells as u64);
        }
        self.list.push(snapshot);
        while self.bytes() + tape > self.budget && self.thin() {}
    }

    /// Drop every other snapshot but the first of each part of the run
    /// (module values, main procedure) and the newest, and take them half
    /// as often: whether any was dropped.
    fn thin(&mut self) -> bool {
        let before = self.list.len();
        let last = before - 1;
        let mut k = 0;
        let mut kept_one = false;
        let mut previous_part = None;
        self.list.retain(|s| {
            let part = s.state.in_module_values();
            let first_of_part = previous_part != Some(part);
            previous_part = Some(part);
            let keep = first_of_part || k == last || {
                kept_one = !kept_one;
                !kept_one
            };
            k += 1;
            keep
        });
        self.interval *= 2;
        self.seen.clear();
        self.cells = 0;
        for s in &mut self.list {
            s.cells = measure(s, &mut self.seen);
            self.cells += s.cells;
        }
        self.list.len() < before
    }

    /// The newest snapshot at or before position `pos`.
    pub fn before(&self, pos: u64) -> &Snapshot {
        let k = self.list.partition_point(|s| s.pos <= pos);
        &self.list[k.saturating_sub(1)]
    }

    /// About how much memory the snapshots keep.
    pub fn bytes(&self) -> usize {
        self.cells * std::mem::size_of::<Value>()
    }

    pub fn len(&self) -> usize {
        self.list.len()
    }
}

/// The values a snapshot keeps that aren't in `seen`, counted as VM
/// values: the VM's, and the system's in a program with tasks.
fn measure(snapshot: &Snapshot, seen: &mut HashSet<usize>) -> usize {
    let live = snapshot.live.iter().flat_map(|l| l.values());
    snapshot
        .state
        .values()
        .chain(live)
        .map(|v| 1 + cells(v, seen))
        .sum()
}

fn cells(v: &Value, seen: &mut HashSet<usize>) -> usize {
    match v {
        Value::Array(a) => {
            let (at, all) = a.storage();
            if !seen.insert(at as usize) {
                return 0;
            }
            all.len() + all.iter().map(|x| cells(x, seen)).sum::<usize>()
        }
        Value::Record(r) => {
            if !seen.insert(Rc::as_ptr(r) as usize) {
                return 0;
            }
            r.fields.len() + r.fields.iter().map(|x| cells(x, seen)).sum::<usize>()
        }
        // A queue's ring, or a set's or a map's items and values.
        Value::Collection(c) => {
            if !seen.insert(Rc::as_ptr(c) as usize) {
                return 0;
            }
            2 * c.capacity
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outputs_send_only_what_was_not_shown() {
        let mut o = Outputs::default();
        assert_eq!(o.write(0, 5), 5);
        // A replay from the start writes the same bytes again.
        o.written = [0, 0];
        assert_eq!(o.write(0, 3), 0);
        assert_eq!(o.write(0, 4), 2);
        assert_eq!(o.write(0, 1), 1);
        assert_eq!(o.shown, [8, 0]);
    }
}
