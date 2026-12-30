//! A pattern's tree into instructions, by Thompson's construction. The
//! size is worked out first, without building anything, so a pattern too
//! large (`(a{255}){255}`) is refused before any memory is taken. An
//! interval is written out: `e{2,4}` is `e e (e (e)?)?`, the optional
//! copies each a split to the end. A repetition whose body can match
//! nothing guards each iteration (`Mark`, then `Moved`), so it never takes
//! an iteration that matches nothing and the backtracking search ends.

use super::parse::{Node, Tree};
use super::{ErrorKind, Inst, PatternError, Program};

/// Whether `n` can match the empty text.
fn nullable(n: &Node) -> bool {
    match n {
        Node::Empty | Node::Start | Node::End | Node::Back(_) => true,
        Node::Char(_) | Node::Any | Node::Set(..) => false,
        Node::Group(_, e) => nullable(e),
        Node::Concat(v) => v.iter().all(nullable),
        Node::Alt(v) => v.iter().any(nullable),
        Node::Repeat(e, min, _) => *min == 0 || nullable(e),
    }
}

/// How many instructions `n` compiles to, saturating.
fn size(n: &Node) -> usize {
    match n {
        Node::Empty => 0,
        Node::Char(_) | Node::Any | Node::Set(..) | Node::Start | Node::End | Node::Back(_) => 1,
        Node::Group(_, e) => size(e).saturating_add(2),
        Node::Concat(v) => v.iter().fold(0usize, |s, e| s.saturating_add(size(e))),
        // A split before every alternative but the last, and a jump after.
        Node::Alt(v) => v
            .iter()
            .fold(0usize, |s, e| s.saturating_add(size(e)))
            .saturating_add(2 * (v.len() - 1)),
        Node::Repeat(e, min, max) => {
            let one = size(e);
            let fixed = one.saturating_mul(*min as usize);
            let rest = match max {
                None => one.saturating_add(if nullable(e) { 4 } else { 2 }),
                Some(max) => one.saturating_add(1).saturating_mul((max - min) as usize),
            };
            fixed.saturating_add(rest)
        }
    }
}

pub(super) fn compile(tree: &Tree, allowed: usize) -> Result<Program, PatternError> {
    // Save 0, the pattern, Save 1, Match.
    let needed = size(&tree.node).saturating_add(3);
    if needed > allowed {
        return Err(PatternError {
            at: 0,
            kind: ErrorKind::TooLarge { needed, allowed },
        });
    }
    let mut c = Compiler {
        insts: Vec::with_capacity(needed),
        loops: 0,
        backrefs: false,
    };
    c.emit(Inst::Save(0));
    c.node(&tree.node);
    c.emit(Inst::Save(1));
    c.emit(Inst::Match);
    debug_assert_eq!(c.insts.len(), needed);
    Ok(Program {
        insts: c.insts,
        groups: tree.groups,
        loops: c.loops,
        backrefs: c.backrefs,
    })
}

struct Compiler {
    insts: Vec<Inst>,
    loops: usize,
    backrefs: bool,
}

impl Compiler {
    fn emit(&mut self, i: Inst) -> u32 {
        self.insts.push(i);
        (self.insts.len() - 1) as u32
    }

    fn here(&self) -> u32 {
        self.insts.len() as u32
    }

    fn patch(&mut self, at: u32, to: Inst) {
        self.insts[at as usize] = to;
    }

    fn node(&mut self, n: &Node) {
        match n {
            Node::Empty => {}
            Node::Char(c) => {
                self.emit(Inst::Char(*c));
            }
            Node::Any => {
                self.emit(Inst::Any);
            }
            Node::Set(s, high) => {
                self.emit(Inst::Set(*s, *high));
            }
            Node::Start => {
                self.emit(Inst::Start);
            }
            Node::End => {
                self.emit(Inst::End);
            }
            Node::Back(k) => {
                self.backrefs = true;
                self.emit(Inst::Back(*k, false));
            }
            Node::Group(k, e) => {
                self.emit(Inst::Save(2 * k));
                self.node(e);
                self.emit(Inst::Save(2 * k + 1));
            }
            Node::Concat(v) => {
                for e in v {
                    self.node(e);
                }
            }
            Node::Alt(v) => {
                let mut jumps = Vec::new();
                for (k, e) in v.iter().enumerate() {
                    if k + 1 < v.len() {
                        let split = self.emit(Inst::Split(0, 0));
                        self.node(e);
                        jumps.push(self.emit(Inst::Jump(0)));
                        let next = self.here();
                        self.patch(split, Inst::Split(split + 1, next));
                    } else {
                        self.node(e);
                    }
                }
                let end = self.here();
                for j in jumps {
                    self.patch(j, Inst::Jump(end));
                }
            }
            Node::Repeat(e, min, max) => {
                for _ in 0..*min {
                    self.node(e);
                }
                match max {
                    None => {
                        let guard = nullable(e);
                        let top = self.emit(Inst::Split(0, 0));
                        let k = self.loops as u32;
                        if guard {
                            self.loops += 1;
                            self.emit(Inst::Mark(k));
                        }
                        self.node(e);
                        if guard {
                            self.emit(Inst::Moved(k));
                        }
                        self.emit(Inst::Jump(top));
                        let end = self.here();
                        self.patch(top, Inst::Split(top + 1, end));
                    }
                    Some(max) => {
                        let mut splits = Vec::new();
                        for _ in *min..*max {
                            splits.push(self.emit(Inst::Split(0, 0)));
                            self.node(e);
                        }
                        let end = self.here();
                        for s in splits {
                            self.patch(s, Inst::Split(s + 1, end));
                        }
                    }
                }
            }
        }
    }
}
