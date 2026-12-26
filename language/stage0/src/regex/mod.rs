//! Regular expressions (LN-476, design notes 10.6a): POSIX basic (BRE) and
//! extended (ERE) syntax over 7-bit ASCII text, compiled to a small
//! program of instructions whose size is known from the pattern, and run
//! two ways:
//!
//! - [`Program::search`], a Thompson automaton simulated thread by thread
//!   (a Pike machine): it never backtracks, so its time is the text's
//!   length times the program's, and its memory two lists of threads as
//!   long as the program. It gives POSIX's leftmost-longest match.
//! - [`Program::search_backtracking`], for a pattern with back-references,
//!   which no automaton can match: a depth-first search with a budget of
//!   steps, which ends with [`Spent`] when the budget runs out. Its stack
//!   holds at most one entry per step, so the budget bounds its memory too.
//!
//! The VM runs these; the native back end runs the same program, encoded
//! by [`Program::encode`], with routines of its own that follow the same
//! steps (`native/regex_runtime.rs`), so every engine gives the same match.
//!
//! Nothing here recurses deeper than the pattern's groups (at most
//! [`GROUPS`]), and no step allocates beyond the program's size.

pub mod check;
mod compile;
pub mod engine;
mod parse;
mod resolve;
mod run;
#[cfg(test)]
mod tests;

pub use resolve::resolve;
pub use run::Spent;

/// How a pattern is written: POSIX basic (`grep`, `sed`, `expr`) or
/// extended (`grep -E`, `awk`) syntax.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Flavour {
    Basic,
    Extended,
}

impl Flavour {
    pub fn name(self) -> &'static str {
        match self {
            Flavour::Basic => "basic",
            Flavour::Extended => "extended",
        }
    }
}

/// The most groups a pattern holds: back-references name `\1` to `\9`, and
/// a match reports each group (`groups__pattern_span_n[9]`).
pub const GROUPS: usize = 9;

/// Capture slots: the whole match's start and end, then each group's.
pub const SLOTS: usize = 2 * (GROUPS + 1);

/// The most an interval may repeat (POSIX's `RE_DUP_MAX`).
pub const REPEAT_MAX: u32 = 255;

/// The most instructions a pattern known when compiling may take.
pub const INSTRUCTIONS_MAX: usize = 4096;

/// The bytes one encoded instruction takes, and the header before them.
pub const INSTRUCTION_BYTES: usize = 32;

/// Why a pattern is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PatternError {
    /// Where in the pattern, as a byte offset.
    pub at: usize,
    pub kind: ErrorKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorKind {
    /// The pattern isn't valid POSIX syntax of its flavour.
    Syntax(String),
    /// A back-reference, which only the backtracking search matches.
    BackReference,
    /// The program would take more instructions than allowed.
    TooLarge { needed: usize, allowed: usize },
}

impl PatternError {
    pub fn message(&self) -> String {
        match &self.kind {
            ErrorKind::Syntax(m) => m.clone(),
            ErrorKind::BackReference => {
                "a back-reference can't be matched without backtracking".to_string()
            }
            ErrorKind::TooLarge { needed, allowed } => {
                format!("the pattern needs {needed} instructions, more than the {allowed} allowed")
            }
        }
    }
}

/// One instruction of a compiled pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inst {
    /// Match this character.
    Char(u8),
    /// Match any character.
    Any,
    /// Match a character in the set: bit `c` of the 128.
    Set(u128),
    /// Go on at both: the first is tried first (it wins a tie).
    Split(u32, u32),
    /// Go on at this instruction.
    Jump(u32),
    /// Record the position in this capture slot.
    Save(u8),
    /// Only at the text's start.
    Start,
    /// Only at the text's end.
    End,
    /// Record the position in loop register `k` (an empty iteration's guard).
    Mark(u32),
    /// Go on only if the position moved since loop register `k` was marked.
    Moved(u32),
    /// Match what group `n` (1 to 9) matched.
    Back(u8),
    /// A match ends here.
    Match,
}

impl Inst {
    /// Its code in the encoded program.
    fn code(self) -> u8 {
        match self {
            Inst::Char(_) => 1,
            Inst::Any => 2,
            Inst::Set(_) => 3,
            Inst::Split(..) => 4,
            Inst::Jump(_) => 5,
            Inst::Save(_) => 6,
            Inst::Start => 7,
            Inst::End => 8,
            Inst::Mark(_) => 9,
            Inst::Moved(_) => 10,
            Inst::Back(_) => 11,
            Inst::Match => 12,
        }
    }
}

/// The instruction codes, for the native routines.
pub mod code {
    pub const CHAR: u8 = 1;
    pub const ANY: u8 = 2;
    pub const SET: u8 = 3;
    pub const SPLIT: u8 = 4;
    pub const JUMP: u8 = 5;
    pub const SAVE: u8 = 6;
    pub const START: u8 = 7;
    pub const END: u8 = 8;
    pub const MARK: u8 = 9;
    pub const MOVED: u8 = 10;
    pub const BACK: u8 = 11;
    pub const MATCH: u8 = 12;
}

/// A compiled pattern.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub insts: Vec<Inst>,
    /// How many groups the pattern has (0 to 9).
    pub groups: usize,
    /// How many loop registers `Mark` and `Moved` use.
    pub loops: usize,
    /// Whether it holds a back-reference.
    pub backrefs: bool,
}

/// Where a match and its groups are: a start and an end for each slot,
/// `None` for a group that took no part.
pub type Captures = [Option<usize>; SLOTS];

/// Compiles `pattern`. A back-reference is refused unless `backtracking`;
/// a program over `allowed` instructions is refused.
pub fn compile(
    pattern: &[u8],
    flavour: Flavour,
    backtracking: bool,
    allowed: usize,
) -> Result<Program, PatternError> {
    let tree = parse::parse(pattern, flavour)?;
    if !backtracking {
        if let Some(at) = tree.backref_at {
            return Err(PatternError {
                at,
                kind: ErrorKind::BackReference,
            });
        }
    }
    compile::compile(&tree, allowed)
}

impl Program {
    /// The leftmost-longest match in `text`, never backtracking.
    pub fn search(&self, text: &[u8]) -> Option<Captures> {
        run::search(self, text)
    }

    /// The leftmost-longest match in `text`, by backtracking within
    /// `budget` steps.
    pub fn search_backtracking(&self, text: &[u8], budget: u64) -> Result<Option<Captures>, Spent> {
        run::backtrack(self, text, budget)
    }

    /// The program as bytes, as the native routines read it: a header of
    /// [`INSTRUCTION_BYTES`] (the instruction count, the groups, and the
    /// loop registers, each 4 bytes), then each instruction in as many
    /// bytes: its code at 0, its first operand (4 bytes) at 4, its second
    /// at 8, and a set's 128 bits at 16.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![0u8; INSTRUCTION_BYTES * (self.insts.len() + 1)];
        out[0..4].copy_from_slice(&(self.insts.len() as u32).to_le_bytes());
        out[4..8].copy_from_slice(&(self.groups as u32).to_le_bytes());
        out[8..12].copy_from_slice(&(self.loops as u32).to_le_bytes());
        for (k, inst) in self.insts.iter().enumerate() {
            let b = &mut out[INSTRUCTION_BYTES * (k + 1)..INSTRUCTION_BYTES * (k + 2)];
            b[0] = inst.code();
            let (x, y) = match *inst {
                Inst::Char(c) => (u32::from(c), 0),
                Inst::Split(x, y) => (x, y),
                Inst::Jump(x) | Inst::Mark(x) | Inst::Moved(x) => (x, 0),
                Inst::Save(n) | Inst::Back(n) => (u32::from(n), 0),
                _ => (0, 0),
            };
            b[4..8].copy_from_slice(&x.to_le_bytes());
            b[8..12].copy_from_slice(&y.to_le_bytes());
            if let Inst::Set(bits) = *inst {
                b[16..32].copy_from_slice(&bits.to_le_bytes());
            }
        }
        out
    }
}
