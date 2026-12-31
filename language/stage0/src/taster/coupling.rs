//! Coverage of coupling between tasks (section 5.3 of the concurrency
//! proposal, LN-2380): over a test program's runs, Taster counts that each
//! connection was written and then read by each of its readers, that each
//! task was released, that each channel was sent to with room and when
//! full, and that `received` gave `null`.
//!
//! The items come from the program's system (the bakery's wiring), not
//! from the code: a test program's run in logical time counts them in
//! `tasks::run::Live`, and Taster reports a zero the way it reports an
//! MC/DC gap. How others do it: VectorCAST and LDRA measure coupling as
//! coverage of calls between units, and Rapita's RVS traces which task
//! read which variable after which write on the target. Lane's coupling is
//! fixed in the bakery and its runs are in logical time, so the items are
//! named before the run and the counts are the same every run.

use std::collections::HashMap;

use crate::bakery::Release;
use crate::names::ConnKind;
use crate::tasks::System;

/// One thing to cover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// What the `.taste` file names it by: `written shared_name`, ...
    pub key: String,
    /// What the report says it is.
    pub what: String,
}

/// The items of a system, and where each event counts.
#[derive(Debug, Clone, Default)]
pub struct Index {
    pub items: Vec<Item>,
    /// Per connection: a write became visible (a shared value) or an item
    /// was sent (a channel).
    written: Vec<Option<usize>>,
    /// (connection, task): the task read a value written since the start,
    /// or received an item.
    read: HashMap<(usize, usize), usize>,
    /// Per channel: sent with room, and sent when full (its oldest dropped).
    room: Vec<Option<usize>>,
    full: Vec<Option<usize>>,
    /// Per channel: `received` gave `null`.
    null: Vec<Option<usize>>,
    /// Per task: released.
    released: Vec<Option<usize>>,
}

impl Index {
    /// The coupling items of `system` (whose bakery is `b`, to name each
    /// task's release).
    pub fn new(system: &System, b: Option<&crate::bakery::Bakery>) -> Index {
        let n = system.conns.len();
        let mut ix = Index {
            written: vec![None; n],
            room: vec![None; n],
            full: vec![None; n],
            null: vec![None; n],
            released: vec![None; system.tasks.len()],
            ..Index::default()
        };
        let add = |items: &mut Vec<Item>, key: String, what: String| -> usize {
            items.push(Item { key, what });
            items.len() - 1
        };
        for (k, t) in system.tasks.iter().enumerate() {
            let how = match b.and_then(|b| b.tasks.get(t.block)).map(|b| &b.release) {
                Some(Release::Every { .. }) => {
                    format!("every {}", t.every.map_or(0, |(p, _)| p))
                }
                Some(Release::On { channel, .. }) => format!("on {}", channel.value),
                Some(Release::Vector { vector, .. }) => format!("interrupt {}", vector.value),
                Some(Release::Faults { .. }) => "on each fault".to_string(),
                None => "released".to_string(),
            };
            ix.released[k] = Some(add(
                &mut ix.items,
                format!("released {}", t.name),
                format!("`{}` released ({how})", t.name),
            ));
        }
        for (c, conn) in system.conns.iter().enumerate() {
            if conn.kind == ConnKind::Device {
                continue;
            }
            let health = Some(c) == system.health;
            let name = if health {
                "the fault channel".to_string()
            } else {
                format!("`{}`", conn.name)
            };
            let key = conn.name.trim_start_matches('#').to_string();
            match conn.kind {
                ConnKind::Shared => {
                    ix.written[c] = Some(add(
                        &mut ix.items,
                        format!("written {key}"),
                        format!("{name} written and visible"),
                    ));
                    for &r in &system.readers[c] {
                        let task = &system.tasks[r].name;
                        let i = add(
                            &mut ix.items,
                            format!("read {key} {task}"),
                            format!("{name} read by `{task}` after a write"),
                        );
                        ix.read.insert((c, r), i);
                    }
                }
                ConnKind::Channel => {
                    ix.written[c] = Some(add(
                        &mut ix.items,
                        format!("sent {key}"),
                        format!("{name} sent an item"),
                    ));
                    ix.room[c] = Some(add(
                        &mut ix.items,
                        format!("room {key}"),
                        format!("{name} sent with room"),
                    ));
                    ix.full[c] = Some(add(
                        &mut ix.items,
                        format!("full {key}"),
                        format!(
                            "{name} sent when full ({} items), dropping its oldest",
                            conn.capacity
                        ),
                    ));
                    for &r in &system.readers[c] {
                        let task = &system.tasks[r].name;
                        let i = add(
                            &mut ix.items,
                            format!("received {key} {task}"),
                            format!("{name} item received by `{task}`"),
                        );
                        ix.read.insert((c, r), i);
                        // An event task is released by an item, so it never
                        // sees `null`; a step that calls `received` may.
                        if system.tasks[r].on != Some(c) && ix.null[c].is_none() {
                            ix.null[c] = Some(add(
                                &mut ix.items,
                                format!("null {key} {task}"),
                                format!("{name} `received` by `{task}` gave `null`"),
                            ));
                        }
                    }
                }
                ConnKind::Device => {}
            }
        }
        ix
    }
}

/// The counts of one run, kept by the running system.
#[derive(Debug, Clone, Default)]
pub struct Counter {
    index: std::rc::Rc<Index>,
    pub counts: Vec<u64>,
}

impl Counter {
    pub fn new(index: Index) -> Counter {
        Counter {
            counts: vec![0; index.items.len()],
            index: std::rc::Rc::new(index),
        }
    }

    fn bump(&mut self, i: Option<usize>) {
        if let Some(i) = i {
            self.counts[i] += 1;
        }
    }

    pub fn written(&mut self, c: usize) {
        let i = self.index.written.get(c).copied().flatten();
        self.bump(i);
    }

    pub fn read(&mut self, c: usize, task: usize) {
        let i = self.index.read.get(&(c, task)).copied();
        self.bump(i);
    }

    /// An item sent on channel `c`: `full` if it dropped the oldest.
    pub fn sent(&mut self, c: usize, full: bool) {
        self.written(c);
        let i = if full {
            self.index.full.get(c).copied().flatten()
        } else {
            self.index.room.get(c).copied().flatten()
        };
        self.bump(i);
    }

    pub fn null(&mut self, c: usize) {
        let i = self.index.null.get(c).copied().flatten();
        self.bump(i);
    }

    pub fn released(&mut self, task: usize) {
        let i = self.index.released.get(task).copied().flatten();
        self.bump(i);
    }
}
