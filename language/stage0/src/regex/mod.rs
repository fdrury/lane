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
pub mod library;
#[cfg(test)]
mod library_tests;
mod parse;
mod resolve;
mod run;
#[cfg(test)]
mod tests;

pub use resolve::resolve;
#[cfg(test)]
pub(crate) use run::steps as search_steps;
pub use run::Spent;

/// The most steps the VM's searches may take for `(a*)*b`, never
/// backtracking, on `n` characters, `runs` times (`run::steps`): a bound
/// linear in `n`, for the tests that a pathological pattern costs no
/// more (LN-2171).
#[cfg(test)]
pub(crate) fn pathological_bound(n: u64, runs: u64) -> u64 {
    let p = compile(b"(a*)*b", Flavour::Extended, false, INSTRUCTIONS_MAX).unwrap();
    runs * 2 * p.insts.len() as u64 * (n + 1)
}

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
    /// The pattern isn't valid POSIX syntax of its flavour: why, and the
    /// message.
    Syntax(Reason, String),
    /// A back-reference, which only the backtracking search matches.
    BackReference,
    /// The program would take more instructions than allowed.
    TooLarge { needed: usize, allowed: usize },
}

impl PatternError {
    /// Why, as a pattern compiled while running reports it.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn reason(&self) -> Reason {
        match &self.kind {
            ErrorKind::Syntax(r, _) => *r,
            ErrorKind::BackReference => Reason::BackReference,
            ErrorKind::TooLarge { .. } => Reason::TooLarge,
        }
    }

    pub fn message(&self) -> String {
        match &self.kind {
            ErrorKind::Syntax(_, m) => m.clone(),
            ErrorKind::BackReference => {
                "a back-reference can't be matched without backtracking".to_string()
            }
            ErrorKind::TooLarge { needed, allowed } => {
                format!("the pattern needs {needed} instructions, more than the {allowed} allowed")
            }
        }
    }
}

/// Why a pattern is refused, as a pattern compiled while running reports
/// it (LN-1836): the members of the language's `pattern_error`, in order,
/// named after POSIX's `REG_` codes where one fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum Reason {
    /// A repetition with nothing to repeat: first, after an anchor, or
    /// after another repetition (`REG_BADRPT`).
    BadRepetition,
    /// `\` before a character it gives no meaning (`\w`).
    BadEscape,
    /// `\` at the end (`REG_EESCAPE`).
    TrailingBackslash,
    /// `\n` before group `n` is closed (`REG_ESUBREG`).
    BadBackReference,
    /// A `[`, `[:`, `[=` or `[.` never closed (`REG_EBRACK`).
    UnclosedBracket,
    /// A group never closed (`REG_EPAREN`).
    UnclosedGroup,
    /// A basic `\)` with no group open (`REG_ERPAREN`).
    UnopenedGroup,
    /// An interval never closed, or a basic `\}` alone (`REG_EBRACE`).
    UnmatchedBrace,
    /// An interval with no number, over 255, or backwards (`REG_BADBR`).
    BadInterval,
    /// A range that runs backwards, or starts or ends with a class, or a
    /// `-` after a range (`REG_ERANGE`).
    BadRange,
    /// `[:name:]` that isn't a class (`REG_ECTYPE`).
    BadClass,
    /// `[=ab=]` or `[.ab.]`, not one character (`REG_ECOLLATE`).
    BadCollating,
    /// An empty alternative (`a|`), which POSIX leaves undefined.
    EmptyAlternative,
    /// A byte outside 7-bit ASCII.
    NotAscii,
    /// More than 9 groups.
    TooManyGroups,
    /// A back-reference, where the search never backtracks.
    BackReference,
    /// More instructions than allowed (`REG_ESIZE`).
    TooLarge,
}

#[cfg_attr(not(test), allow(dead_code))]
impl Reason {
    /// Every reason, in the order of the language's `pattern_error`.
    pub const ALL: [Reason; 17] = [
        Reason::BadRepetition,
        Reason::BadEscape,
        Reason::TrailingBackslash,
        Reason::BadBackReference,
        Reason::UnclosedBracket,
        Reason::UnclosedGroup,
        Reason::UnopenedGroup,
        Reason::UnmatchedBrace,
        Reason::BadInterval,
        Reason::BadRange,
        Reason::BadClass,
        Reason::BadCollating,
        Reason::EmptyAlternative,
        Reason::NotAscii,
        Reason::TooManyGroups,
        Reason::BackReference,
        Reason::TooLarge,
    ];

    /// Its member of the language's `pattern_error`.
    pub fn member(self) -> &'static str {
        PATTERN_ERRORS[Reason::ALL.iter().position(|&r| r == self).unwrap_or(0)]
    }
}

/// The members of the language's `pattern_error`, in order.
#[cfg_attr(not(test), allow(dead_code))]
pub const PATTERN_ERRORS: [&str; 17] = [
    "BAD_REPETITION__PATTERN_ERROR",
    "BAD_ESCAPE__PATTERN_ERROR",
    "TRAILING_BACKSLASH__PATTERN_ERROR",
    "BAD_BACK_REFERENCE__PATTERN_ERROR",
    "UNCLOSED_BRACKET__PATTERN_ERROR",
    "UNCLOSED_GROUP__PATTERN_ERROR",
    "UNOPENED_GROUP__PATTERN_ERROR",
    "UNMATCHED_BRACE__PATTERN_ERROR",
    "BAD_INTERVAL__PATTERN_ERROR",
    "BAD_RANGE__PATTERN_ERROR",
    "BAD_CLASS__PATTERN_ERROR",
    "BAD_COLLATING__PATTERN_ERROR",
    "EMPTY_ALTERNATIVE__PATTERN_ERROR",
    "NOT_ASCII__PATTERN_ERROR",
    "TOO_MANY_GROUPS__PATTERN_ERROR",
    "BACK_REFERENCE__PATTERN_ERROR",
    "TOO_LARGE__PATTERN_ERROR",
];

/// One instruction of a compiled pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inst {
    /// Match this character.
    Char(u8),
    /// Match any character.
    Any,
    /// Match a character in the set: bit `c` of the 128, and every byte
    /// from 128 up if the flag is set (a negated bracket expression, as
    /// `[^a]`, as in the C locale). Encoded with the flag as operand x.
    Set(u128, bool),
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
    /// Match what group `n` (1 to 9) matched; with the flag, a letter
    /// matches either case of it (a pattern compiled ignoring case,
    /// LN-1838). Encoded with the flag as operand y.
    Back(u8, bool),
    /// A match ends here.
    Match,
}

impl Inst {
    /// Its code in the encoded program.
    fn code(self) -> u8 {
        match self {
            Inst::Char(_) => 1,
            Inst::Any => 2,
            Inst::Set(..) => 3,
            Inst::Split(..) => 4,
            Inst::Jump(_) => 5,
            Inst::Save(_) => 6,
            Inst::Start => 7,
            Inst::End => 8,
            Inst::Mark(_) => 9,
            Inst::Moved(_) => 10,
            Inst::Back(..) => 11,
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

/// The letters A to Z, as bits of a set.
#[cfg(test)]
const UPPER_LETTERS: u128 = 0x7FF_FFFE << 64;

impl Program {
    /// The program ignoring case, as a pattern compiled by
    /// `compile_basic_ignoring_case` and the others is (LN-1838, POSIX's
    /// `REG_ICASE` in the C locale): a letter matches either case, a set
    /// takes the other case of each letter it holds, a negated set keeps a
    /// letter out unless it held both cases (`[^a]` matches neither `a`
    /// nor `A`), and a back-reference matches its group in either case.
    /// The run-time compiler folds the same way; the tests compare them.
    #[cfg(test)]
    pub fn folded(mut self) -> Program {
        let other = |bits: u128| ((bits >> 32) & UPPER_LETTERS) | ((bits & UPPER_LETTERS) << 32);
        let letters = UPPER_LETTERS | (UPPER_LETTERS << 32);
        for inst in &mut self.insts {
            *inst = match *inst {
                Inst::Char(c) if c.is_ascii_alphabetic() => {
                    let bits = 1u128 << c;
                    Inst::Set(bits | other(bits), false)
                }
                Inst::Set(bits, true) => Inst::Set(bits & (other(bits) | !letters), true),
                Inst::Set(bits, false) => Inst::Set(bits | other(bits), false),
                Inst::Back(g, _) => Inst::Back(g, true),
                i => i,
            };
        }
        self
    }

    /// The leftmost-longest match in `text`, never backtracking.
    #[cfg(test)]
    pub fn search(&self, text: &[u8]) -> Option<Captures> {
        self.search_from(text, 0)
    }

    /// The leftmost-longest match starting at or after `from`, never
    /// backtracking (LN-1838). Positions stay the whole text's, so `^`
    /// matches only at 0 and `$` only at the end. `from` is at most the
    /// text's length.
    #[cfg(test)]
    pub fn search_from(&self, text: &[u8], from: usize) -> Option<Captures> {
        run::search_with(self, text, from, false, true)
    }

    /// The leftmost-longest match from `from` up to `end`, never
    /// backtracking (LN-2084): the text is cut at `end`, but `$` still
    /// matches only at the text's own end. `from <= end <= text.len()`.
    pub fn search_within(&self, text: &[u8], from: usize, end: usize) -> Option<Captures> {
        run::search_with(self, &text[..end], from, false, end == text.len())
    }

    /// Whether the pattern matches anywhere in `text`, never backtracking,
    /// stopping at the first match found (LN-1837).
    pub fn matches(&self, text: &[u8]) -> bool {
        run::search_with(self, text, 0, true, true).is_some()
    }

    /// The program [`Program::encode`] encoded, as a pattern compiled while
    /// running holds it (LN-1836), checked instruction by instruction: an
    /// operand out of its range is refused, so a search never reads past
    /// the program or its captures.
    pub fn decode(bytes: &[u8]) -> Result<Program, String> {
        let word = |at: usize| -> Result<u32, String> {
            bytes
                .get(at..at + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
                .ok_or_else(|| "the program is cut short".to_string())
        };
        let count = word(0)? as usize;
        let groups = word(4)? as usize;
        let loops = word(8)? as usize;
        if count == 0 || count > INSTRUCTIONS_MAX || groups > GROUPS || loops > count {
            return Err(format!(
                "its header says {count} instructions, {groups} groups and {loops} loop registers"
            ));
        }
        let mut insts = Vec::with_capacity(count);
        let mut backrefs = false;
        for k in 0..count {
            let at = INSTRUCTION_BYTES * (k + 1);
            let c = *bytes.get(at).ok_or("the program is cut short")?;
            let (x, y) = (word(at + 4)?, word(at + 8)?);
            let target = |t: u32| (t as usize) < count;
            let inst = match c {
                code::CHAR if x < 128 => Inst::Char(x as u8),
                code::ANY => Inst::Any,
                code::SET if x <= 1 => {
                    let b = bytes
                        .get(at + 16..at + 32)
                        .ok_or("the program is cut short")?;
                    let mut bits = [0u8; 16];
                    bits.copy_from_slice(b);
                    Inst::Set(u128::from_le_bytes(bits), x == 1)
                }
                code::SPLIT if target(x) && target(y) => Inst::Split(x, y),
                code::JUMP if target(x) => Inst::Jump(x),
                code::SAVE if (x as usize) < SLOTS => Inst::Save(x as u8),
                code::START => Inst::Start,
                code::END => Inst::End,
                code::MARK if (x as usize) < loops => Inst::Mark(x),
                code::MOVED if (x as usize) < loops => Inst::Moved(x),
                code::BACK if (1..=GROUPS as u32).contains(&x) && y <= 1 => {
                    backrefs = true;
                    Inst::Back(x as u8, y == 1)
                }
                code::MATCH => Inst::Match,
                _ => {
                    return Err(format!(
                        "instruction {k} (code {c}) has an operand out of range"
                    ))
                }
            };
            insts.push(inst);
        }
        Ok(Program {
            insts,
            groups,
            loops,
            backrefs,
        })
    }

    /// The leftmost-longest match in `text`, by backtracking within
    /// `budget` steps.
    #[cfg(test)]
    pub fn search_backtracking(&self, text: &[u8], budget: u64) -> Result<Option<Captures>, Spent> {
        self.search_backtracking_from(text, 0, budget)
    }

    /// [`Program::search_backtracking`] starting at or after `from`
    /// (LN-1838), as [`Program::search_from`] does.
    #[cfg(test)]
    pub fn search_backtracking_from(
        &self,
        text: &[u8],
        from: usize,
        budget: u64,
    ) -> Result<Option<Captures>, Spent> {
        run::backtrack(self, text, from, budget, true)
    }

    /// [`Program::search_backtracking_from`] up to `end` (LN-2084), as
    /// [`Program::search_within`] does.
    pub fn search_backtracking_within(
        &self,
        text: &[u8],
        from: usize,
        end: usize,
        budget: u64,
    ) -> Result<Option<Captures>, Spent> {
        run::backtrack(self, &text[..end], from, budget, end == text.len())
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
                Inst::Save(n) => (u32::from(n), 0),
                Inst::Back(n, folded) => (u32::from(n), u32::from(folded)),
                Inst::Set(_, high) => (u32::from(high), 0),
                _ => (0, 0),
            };
            b[4..8].copy_from_slice(&x.to_le_bytes());
            b[8..12].copy_from_slice(&y.to_le_bytes());
            if let Inst::Set(bits, _) = *inst {
                b[16..32].copy_from_slice(&bits.to_le_bytes());
            }
        }
        out
    }
}
