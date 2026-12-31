//! Lexer: ASCII source text to tokens. Newlines are insignificant except
//! that they end `//` comments (R40). Token spans keep line information so
//! layout rules can be checked later.

use crate::diag::Diagnostic;
use crate::span::Span;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kw {
    Constant,
    Variable,
    Function,
    Procedure,
    Void,
    In,
    Return,
    Start,
    End,
    Leave,
    Restart,
    If,
    Else,
    And,
    Or,
    Not,
    Requires,
    Ensures,
    All,
    For,
    Xor,
    Rem,
    Mod,
    True,
    False,
    // Records, choices, and nullable values (R79-R82, R91, R94).
    On,
    Null,
    Is,
    // Anchors of an index (R99): the first and last positions.
    First,
    Last,
    Record,
    Choice,
    // Named text types and collections (R88, R92, R95).
    Type,
    // Units in recipes (R96), and their conversions (R25).
    Unit,
    Equals,
    // A reading scale (R101): `unit celsius is reading of kelvin offset
    // 27_315/100;`.
    Reading,
    Of,
    Offset,
    Queue,
    Set,
    Map,
    // Imports (R26), and an imported item's new name (R119, LN-668).
    Use,
    Local,
    Lib,
    As,
    // Outcomes (R38).
    Outcome,
    Gives,
    // Ranges of whole numbers (R22, R98): `range 0 .. 9__count_i`, `range ?`.
    Range,
    To,
    // A set's sort order (R103): `order (count__count_i descending,
    // letter__character ascending)`.
    Order,
    Ascending,
    Descending,
    // An outside encoding of a choice (R80, R122), the type first (K5):
    // `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, }`.
    Encoding,
    // Bits a record's bit encoding leaves unused (LN-278): `unused :=
    // bits[first + 15 .. last],`, written 0 and ignored when read.
    Unused,
    // Reserved for constructs not yet implemented in stage 0.
    Compare,
    // Proof lines (LN-206, LN-012, LN-543, LN-546, LN-550): `-- decreases
    // e;`, `-- invariant c;`, `-- recursion <= N;`, and `-- derives x
    // from (a, b);`.
    Decreases,
    Invariant,
    Recursion,
    Derives,
    From,
    // Checked narrowing (LN-547, K9): `start context_x on narrow(raw to
    // dest) { FITS__NARROWED { ... } ... } end context_x;`.
    Narrow,
    // A fixed-point value's step (LN-108), after its range: `range 0.0 ..
    // 120.0 delta 0.01`, or after a constant's name: `constant
    // GAIN__RATIO_Q delta 1/256 := 0.5;`.
    Delta,
    // A wrapping range (LN-028), after its bounds: `range 0 ..
    // 359__degrees_i wrapping`.
    Wrapping,
    // A bounded fraction's largest denominator (LN-066), after its
    // range: `range 0 .. 10__ratio_r denominator 1_000`.
    Denominator,
    // A choice whose members are in order (LN-300): `ordered choice Gear
    // { ... }`. A keyword only where types are declared (K11).
    Ordered,
}

impl Kw {
    #[cfg(test)]
    fn from_word(lower: &str) -> Option<Kw> {
        KEYWORDS
            .iter()
            .find(|entry| entry.word == lower)
            .and_then(|entry| entry.token)
    }

    /// The keyword `lower` spells where the lexer is, in a proof line or
    /// not, and in a file that declares types or not: a proof-line word
    /// is a name elsewhere, and a declarations word is a name in a
    /// program (K11).
    fn in_text(lower: &str, proof_line: bool, declarations: bool) -> Option<Kw> {
        KEYWORDS
            .iter()
            .find(|entry| entry.word == lower)
            .filter(|entry| match entry.scope {
                Scope::Proof => proof_line,
                Scope::Declarations => declarations,
                _ => true,
            })
            .and_then(|entry| entry.token)
    }
}

/// What a keyword is for. Editors colour each kind differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeywordKind {
    Declaration,
    Control,
    Operator,
    Contract,
    Literal,
    Other,
    Collection,
}

impl KeywordKind {
    pub fn name(self) -> &'static str {
        match self {
            KeywordKind::Declaration => "declaration",
            KeywordKind::Control => "control",
            KeywordKind::Operator => "operator",
            KeywordKind::Contract => "contract",
            KeywordKind::Literal => "literal",
            KeywordKind::Other => "other",
            KeywordKind::Collection => "collection",
        }
    }
}

/// Where a keyword is reserved (R93, K11): each word is a keyword
/// everywhere in its own kind of text, and an ordinary word elsewhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Source text: every `.lane`, `.liner`, and `.recipe` file, and the
    /// bakery, which Lane's lexer reads too.
    Source,
    /// Proof lines only, from a line's `-- ` to its `;` (LN-206).
    Proof,
    /// The files that declare types only: recipes, and `.liner` specs
    /// (LN-664). In a `.lane` program the word is a name.
    Declarations,
    /// The bakery only (LN-512): its scheduling words.
    Bakery,
    /// Only as the last word of a name, as `channel` ends a connection's
    /// name (LN-512); never a word on its own.
    NameEnd,
}

impl Scope {
    pub fn name(self) -> &'static str {
        match self {
            Scope::Source => "source",
            Scope::Proof => "proof",
            Scope::Declarations => "declarations",
            Scope::Bakery => "bakery",
            Scope::NameEnd => "name-end",
        }
    }
}

/// One entry of the shared keyword list. `token` is the lexer's keyword for
/// a source or proof-line keyword, and `None` for a word of the bakery or
/// a name's last word, which lex as names and get their meaning from
/// their scope's reader. Planned keywords are not reserved yet, so they
/// still lex as names. A current keyword is reserved everywhere in its
/// `scope` (R93, K11): a proof-line word is a name outside proof lines.
pub struct KeywordEntry {
    pub word: &'static str,
    pub kind: KeywordKind,
    pub token: Option<Kw>,
    pub scope: Scope,
    /// Built: reserved in its scope. A word of the bakery or a name's
    /// last word is built with no token of its own (LN-512): the bakery
    /// reader refuses a bakery word as a block's name, and a name that
    /// ends in `_channel` or `_shared` names a connection.
    pub built: bool,
}

impl KeywordEntry {
    pub fn status(&self) -> &'static str {
        if self.token.is_some() || self.built {
            "current"
        } else {
            "planned"
        }
    }
}

const fn current(word: &'static str, kind: KeywordKind, token: Kw) -> KeywordEntry {
    KeywordEntry {
        word,
        kind,
        token: Some(token),
        scope: Scope::Source,
        built: true,
    }
}

/// A keyword of proof lines only (K11).
const fn proof(word: &'static str, token: Kw) -> KeywordEntry {
    KeywordEntry {
        word,
        kind: KeywordKind::Contract,
        token: Some(token),
        scope: Scope::Proof,
        built: true,
    }
}

/// A keyword of the files that declare types only (K11).
const fn declarations(word: &'static str, token: Kw) -> KeywordEntry {
    KeywordEntry {
        word,
        kind: KeywordKind::Declaration,
        token: Some(token),
        scope: Scope::Declarations,
        built: true,
    }
}

/// A word of the bakery, or a name's last word, built (LN-512): the
/// lexer reads it as a name, and its scope's reader gives it its meaning.
const fn scoped(word: &'static str, kind: KeywordKind, scope: Scope) -> KeywordEntry {
    KeywordEntry {
        word,
        kind,
        token: None,
        scope,
        built: true,
    }
}

/// The single source of truth for Lane's keywords (R93). The lexer reads
/// it, `lane keywords` prints it, and `tests/editor_grammars.rs` checks the
/// editor grammars in `editors/` against it.
pub const KEYWORDS: &[KeywordEntry] = &[
    current("constant", KeywordKind::Declaration, Kw::Constant),
    current("variable", KeywordKind::Declaration, Kw::Variable),
    current("function", KeywordKind::Declaration, Kw::Function),
    current("procedure", KeywordKind::Declaration, Kw::Procedure),
    current("void", KeywordKind::Declaration, Kw::Void),
    current("in", KeywordKind::Control, Kw::In),
    current("return", KeywordKind::Control, Kw::Return),
    current("start", KeywordKind::Control, Kw::Start),
    current("end", KeywordKind::Control, Kw::End),
    current("leave", KeywordKind::Control, Kw::Leave),
    current("restart", KeywordKind::Control, Kw::Restart),
    current("if", KeywordKind::Control, Kw::If),
    current("else", KeywordKind::Control, Kw::Else),
    current("and", KeywordKind::Operator, Kw::And),
    current("or", KeywordKind::Operator, Kw::Or),
    current("not", KeywordKind::Operator, Kw::Not),
    // Proof lines (LN-206): each starts with `-- ` and ends with `;`.
    // `requires`, `ensures`, `recursion`, and `derives ... from` after a
    // signature; `decreases` there too (a recursion's measure) and first
    // in a loop's block, with `invariant`, which also follows a
    // declaration (LN-012, LN-543, LN-546, LN-550). They are keywords
    // only inside a proof line (K11).
    proof("requires", Kw::Requires),
    proof("ensures", Kw::Ensures),
    proof("decreases", Kw::Decreases),
    proof("invariant", Kw::Invariant),
    proof("recursion", Kw::Recursion),
    proof("derives", Kw::Derives),
    proof("from", Kw::From),
    current("all", KeywordKind::Other, Kw::All),
    // Anchors of an index or a view's start (R99): `x[first + i]` and
    // `x[last - 1__count_i]`. After `.` they are a collection's methods,
    // `q.first()` and `q.last()` (R92).
    current("first", KeywordKind::Other, Kw::First),
    current("last", KeywordKind::Other, Kw::Last),
    current("for", KeywordKind::Control, Kw::For),
    current("xor", KeywordKind::Operator, Kw::Xor),
    current("rem", KeywordKind::Operator, Kw::Rem),
    current("mod", KeywordKind::Operator, Kw::Mod),
    current("true", KeywordKind::Literal, Kw::True),
    current("false", KeywordKind::Literal, Kw::False),
    // Records, choices, and nullable values (R79-R82, R94). There is no
    // null default (R91): `otherwise` is gone, and the parser explains what
    // to write instead (L0825).
    current("on", KeywordKind::Control, Kw::On),
    // Checked narrowing (LN-547): `on narrow(raw to dest)`; `to` (K9) is
    // its one word, since ranges are written `a .. b` (LN-010).
    current("narrow", KeywordKind::Control, Kw::Narrow),
    current("null", KeywordKind::Literal, Kw::Null),
    current("is", KeywordKind::Operator, Kw::Is),
    current("record", KeywordKind::Declaration, Kw::Record),
    current("choice", KeywordKind::Declaration, Kw::Choice),
    // Named text types in recipes (R95) and the collection kinds (R92).
    // A collection's kind is the last word of its name
    // (`todo__point_queue`), so the kinds never stand alone in code; they
    // are reserved so they keep that one meaning.
    current("type", KeywordKind::Declaration, Kw::Type),
    // Units, declared in recipes (R96): `unit metres;` or
    // `unit metres_per_second is metres / seconds;`.
    current("unit", KeywordKind::Declaration, Kw::Unit),
    // A unit's conversion (R25): `unit feet equals 381/1_250 * metres;`.
    current("equals", KeywordKind::Declaration, Kw::Equals),
    // A reading scale (R101): `unit celsius is reading of kelvin offset
    // 27_315/100;`. Reserved everywhere, like every keyword (R93).
    current("reading", KeywordKind::Declaration, Kw::Reading),
    current("of", KeywordKind::Declaration, Kw::Of),
    current("offset", KeywordKind::Declaration, Kw::Offset),
    current("queue", KeywordKind::Collection, Kw::Queue),
    current("set", KeywordKind::Collection, Kw::Set),
    current("map", KeywordKind::Collection, Kw::Map),
    // Imports (R26): `use local common::parsing { line_length__count_i };`.
    // `lib` names a library pinned by the bakery (R26).
    current("use", KeywordKind::Declaration, Kw::Use),
    current("local", KeywordKind::Declaration, Kw::Local),
    current("lib", KeywordKind::Declaration, Kw::Lib),
    // An imported item renamed on its `use` line (R119, LN-668): `use
    // local common::parsing { line_length__count_i as width__count_i };`.
    // Reserved everywhere in source, as every source word is (K11).
    current("as", KeywordKind::Declaration, Kw::As),
    // Outcomes (R38), declared in recipes: `outcome parsed_line {
    // WIRE__PARSED_LINE gives instruction__instruction, ... }`.
    current("outcome", KeywordKind::Declaration, Kw::Outcome),
    current("gives", KeywordKind::Declaration, Kw::Gives),
    // A whole number's range (R22, R98), after its name and any sizes:
    // `variable floor__count_i range -10_000__count_i .. 10_000__count_i := 0;`, or
    // `range ?` for a local whose range the compiler calculates.
    current("range", KeywordKind::Declaration, Kw::Range),
    current("to", KeywordKind::Declaration, Kw::To),
    // A fixed-point value's step (LN-108): `range 0.0 .. 120.0__count_q delta 0.01`.
    current("delta", KeywordKind::Declaration, Kw::Delta),
    // A wrapping range (LN-028), after its bounds: `variable
    // heading__degrees_i range 0 .. 359__degrees_i wrapping := 0;`, whose
    // arithmetic is written `+%`, `-%` and `*%`.
    current("wrapping", KeywordKind::Declaration, Kw::Wrapping),
    // A bounded fraction's largest denominator (LN-066), after its range:
    // `variable gear__ratio_r range 0 .. 10__ratio_r denominator 1_000 :=
    // 0;`.
    current("denominator", KeywordKind::Declaration, Kw::Denominator),
    // A set's sort order (R103), after its name and capacity:
    // `variable common__letter_count_set[26] order (count__count_i
    // descending, letter__character ascending) := {};`, or `order
    // (descending)` for a set of single values.
    current("order", KeywordKind::Declaration, Kw::Order),
    current("ascending", KeywordKind::Declaration, Kw::Ascending),
    current("descending", KeywordKind::Declaration, Kw::Descending),
    // An outside encoding of a choice, declared in a recipe (R80, R122),
    // the type first (K5): `encoding head_status exit_code {
    // SUCCESS__HEAD_STATUS := 0, FAILED__HEAD_STATUS := 1, }`.
    current("encoding", KeywordKind::Declaration, Kw::Encoding),
    // Unused bits in a record's bit encoding (LN-278): `unused :=
    // bits[first + 15 .. last],`.
    current("unused", KeywordKind::Declaration, Kw::Unused),
    // `start context_x on compare(a, b) { above { ... } overlap { ... }
    // below { ... } } end context_x;` (R20): only that head writes it.
    current("compare", KeywordKind::Control, Kw::Compare),
    // A choice whose members are in order (LN-300), before its `choice`:
    // `ordered choice gear { ... }` gives it `<`, `minimum` and
    // `maximum`. Reserved only where types are declared, in recipes and
    // `.liner` specs (K11).
    declarations("ordered", Kw::Ordered),
    // Concurrency (LN-500 to LN-512, LN-072): `channel` and `shared` end a
    // connection's name, as `queue` ends a collection's; the scheduling
    // words belong to the bakery alone.
    scoped("channel", KeywordKind::Collection, Scope::NameEnd),
    scoped("shared", KeywordKind::Collection, Scope::NameEnd),
    scoped("task", KeywordKind::Other, Scope::Bakery),
    scoped("interrupt", KeywordKind::Other, Scope::Bakery),
    scoped("step", KeywordKind::Other, Scope::Bakery),
    scoped("initial", KeywordKind::Other, Scope::Bakery),
    scoped("every", KeywordKind::Other, Scope::Bakery),
    scoped("separation", KeywordKind::Other, Scope::Bakery),
    scoped("deadline", KeywordKind::Other, Scope::Bakery),
    scoped("budget", KeywordKind::Other, Scope::Bakery),
    scoped("vector", KeywordKind::Other, Scope::Bakery),
    scoped("clock", KeywordKind::Other, Scope::Bakery),
    scoped("core", KeywordKind::Other, Scope::Bakery),
    scoped("health", KeywordKind::Other, Scope::Bakery),
];

/// `lane keywords [--json]`: print the shared keyword list.
pub fn keywords_command(args: &[String]) -> std::process::ExitCode {
    let json = match args {
        [] => false,
        [flag] if flag == "--json" => true,
        _ => {
            eprintln!("usage: lane keywords [--json]");
            return std::process::ExitCode::from(crate::diag::exit::USAGE);
        }
    };
    if json {
        print!("{}", keywords_json());
    } else {
        for entry in KEYWORDS {
            println!(
                "{:<10} {:<12} {:<8} {}",
                entry.word,
                entry.kind.name(),
                entry.status(),
                entry.scope.name()
            );
        }
    }
    std::process::ExitCode::SUCCESS
}

/// The keyword list as JSON. Words are lowercase ASCII letters, so nothing
/// needs escaping.
pub fn keywords_json() -> String {
    let items: Vec<String> = KEYWORDS
        .iter()
        .map(|entry| {
            format!(
                "    {{\"word\": \"{}\", \"kind\": \"{}\", \"status\": \"{}\", \"scope\": \"{}\"}}",
                entry.word,
                entry.kind.name(),
                entry.status(),
                entry.scope.name()
            )
        })
        .collect();
    format!("{{\n  \"keywords\": [\n{}\n  ]\n}}\n", items.join(",\n"))
}

/// A number as the lexer reads it: its digits without `_` (a float's
/// without its `f`), and, for a named number (LN-317, LN-1144), the unit
/// and representation letter written after `__`: `metres_i` in
/// `5__metres_i`, `volts_f` in `2.5__volts_f`. A bare number has none;
/// only `0` is written bare (L0311). It reads as its digits wherever only
/// the value matters.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Num {
    pub digits: String,
    pub unit: Option<String>,
}

impl Num {
    /// A named number: `digits` in `unit` (`metres_i`).
    pub fn named(digits: impl Into<String>, unit: impl Into<String>) -> Num {
        Num {
            digits: digits.into(),
            unit: Some(unit.into()),
        }
    }

    /// The number as written, its name too: `5__metres_i`, `2.5__volts_f`
    /// (a bare float keeps its `f`: `0.5f`).
    pub fn written(&self, float: bool) -> String {
        let shown = show_int(&self.digits);
        match (&self.unit, float) {
            (Some(u), _) => format!("{shown}__{u}"),
            (None, true) => format!("{shown}f"),
            (None, false) => shown,
        }
    }
}

impl From<String> for Num {
    fn from(digits: String) -> Num {
        Num { digits, unit: None }
    }
}

impl From<&str> for Num {
    fn from(digits: &str) -> Num {
        Num::from(digits.to_string())
    }
}

impl std::ops::Deref for Num {
    type Target = String;
    fn deref(&self) -> &String {
        &self.digits
    }
}

impl PartialEq<str> for Num {
    fn eq(&self, other: &str) -> bool {
        self.digits == other
    }
}

impl PartialEq<&str> for Num {
    fn eq(&self, other: &&str) -> bool {
        self.digits == *other
    }
}

impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.digits)
    }
}

/// What may follow `__` in a named number: a number's unit and its letter,
/// `metres_i`, `volts_q`, `count_f`. The letter says the form: `_i` a
/// whole number, `_q` fixed point (with or without a fraction), `_f` a
/// float (its fraction always shown, an exponent allowed). `Err` says what
/// is wrong.
pub fn number_name(name: &str) -> Result<(&str, char), String> {
    let Some((unit, letter)) = name.rsplit_once('_') else {
        return Err(format!(
            "`{name}` is not a number's unit and letter, such as `count_i`"
        ));
    };
    let ok_unit = !unit.is_empty()
        && unit
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        && unit.as_bytes()[0].is_ascii_lowercase()
        && !unit.contains("__")
        && !unit.ends_with('_');
    match letter {
        "i" | "q" | "r" | "f" if ok_unit => Ok((unit, letter.as_bytes()[0] as char)),
        "n" => Err(
            "a number is never null, so its name has no `_n`: `5__metres_i`".to_string(),
        ),
        _ => Err(format!(
            "`{name}` is not a number's unit and letter: a named number ends in its unit and `_i`, `_q`, or `_f`, such as `5__metres_i`"
        )),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Tok {
    Ident(String),
    Keyword(Kw),
    /// A whole number, bare (`0`) or named (`5__metres_i`, LN-317); a
    /// binary or hex one named as a whole number (`0xFFF__kilopascals_i`)
    /// is one too, its digits in decimal.
    Int(Num),
    /// A decimal number: fixed point (`2.5__volts_q`, LN-108).
    Decimal(Num),
    /// A float literal (R59, R60): a decimal number followed by `f`,
    /// `0.5f`, or named, `0.5__count_f`. The text is the digits without
    /// `_` or the `f`.
    Float(Num),
    Str(String),
    /// A text literal with at least one hole (LN-253).
    Holes(Vec<LexPart>),
    Assign, // :=
    /// `:` between a dimension's name and its size or position (R56).
    Colon,
    /// `::`, two colons with no space between them: between the names of
    /// a module path (`common::parsing`, R26) and before the item a
    /// module qualifies (`parsing::f(x)`, LN-006).
    PathSep,
    EqEq,
    NotEq,
    Lt,
    Le,
    Gt,
    Ge,
    Plus,
    Minus,
    PlusPlus,
    MinusMinus,
    PlusAssign,
    MinusAssign,
    Dot,
    /// `..` between a range's or a view's two ends (LN-010).
    DotDot,
    Star,
    Slash,
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Comma,
    Semi,
    /// `?` in `range ?` (R98).
    Question,
    Percent,
    ShiftLeft,
    ShiftRight,
    RotateLeft,
    RotateRight,
    WrapAdd,
    WrapSub,
    WrapMul,
    Bits(u64),
    /// `-- ` first on a line: a proof line starts (LN-206). A proof line
    /// is not a comment; it ends at its `;`, and each line it goes on to
    /// starts with `-- ` too, which the lexer reads as part of it.
    ProofMark,
    /// A character that is not part of Lane (L0101, already reported):
    /// the statement holding it is dropped without further diagnostics,
    /// so one bad character is one error (LN-358).
    Error,
    Eof,
}

impl Tok {
    pub fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("name `{s}`"),
            Tok::Keyword(k) => format!("keyword `{}`", format!("{k:?}").to_lowercase()),
            Tok::Int(s) | Tok::Decimal(s) => format!("number `{s}`"),
            Tok::Float(s) => format!("number `{s}f`"),
            Tok::Str(_) | Tok::Holes(_) => "string".to_string(),
            Tok::Assign => "`:=`".into(),
            Tok::Colon => "`:`".into(),
            Tok::PathSep => "`::`".into(),
            Tok::EqEq => "`==`".into(),
            Tok::NotEq => "`!=`".into(),
            Tok::Lt => "`<`".into(),
            Tok::Le => "`<=`".into(),
            Tok::Gt => "`>`".into(),
            Tok::Ge => "`>=`".into(),
            Tok::Plus => "`+`".into(),
            Tok::Minus => "`-`".into(),
            Tok::PlusPlus => "`++`".into(),
            Tok::PlusAssign => "`+=`".into(),
            Tok::MinusAssign => "`-=`".into(),
            Tok::Dot => "`.`".into(),
            Tok::DotDot => "`..`".into(),
            Tok::MinusMinus => "`--`".into(),
            Tok::Star => "`*`".into(),
            Tok::Slash => "`/`".into(),
            Tok::LParen => "`(`".into(),
            Tok::RParen => "`)`".into(),
            Tok::LBrace => "`{`".into(),
            Tok::RBrace => "`}`".into(),
            Tok::LBracket => "`[`".into(),
            Tok::RBracket => "`]`".into(),
            Tok::Comma => "`,`".into(),
            Tok::Semi => "`;`".into(),
            Tok::Question => "`?`".into(),
            Tok::Percent => "`%`".into(),
            Tok::ShiftLeft => "`<<`".into(),
            Tok::ShiftRight => "`>>`".into(),
            Tok::RotateLeft => "`<<%`".into(),
            Tok::RotateRight => "`>>%`".into(),
            Tok::WrapAdd => "`+%`".into(),
            Tok::WrapSub => "`-%`".into(),
            Tok::WrapMul => "`*%`".into(),
            Tok::Bits(v) => format!("bit pattern `0x{v:x}`"),
            Tok::ProofMark => "a proof line (`-- `)".into(),
            Tok::Error => "an invalid character".into(),
            Tok::Eof => "end of file".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

/// A piece of a text literal with holes (LN-253): characters, or a hole's
/// name or field path, each segment with its span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LexPart {
    Text(String),
    Hole(Vec<(String, Span)>),
    /// `{name:money}` (LN-484): the hole's path and the format's name.
    Formatted(Vec<(String, Span)>, (String, Span)),
    /// `{total__count_i(xs__count_i)}`, `{grid__character[k]}` (LN-1240):
    /// a call, an element, or a field of one, as written, where it starts,
    /// and the format's name after a colon, if any. The parser reads it.
    Expr(String, Span, Option<(String, Span)>),
}

/// A hole's content and its format's name, split at its first colon
/// outside brackets (`{grid__count_i[x: k][y: 0]:money}`).
fn split_format(text: &str) -> (&str, Option<&str>) {
    let mut depth = 0usize;
    for (i, b) in text.bytes().enumerate() {
        match b {
            b'(' | b'[' => depth += 1,
            b')' | b']' if depth > 0 => depth -= 1,
            b':' if depth == 0 => return (&text[..i], Some(&text[i + 1..])),
            _ => {}
        }
    }
    (text, None)
}

/// Is `text` a hole's call, element, or field of one (LN-1240): a name,
/// then calls `(...)`, indices `[...]`, and fields or methods `.name`, in
/// any order, with no operator outside the brackets? Inside them anything
/// a hole can hold goes (an index's `first + k`); the parser reads it, and
/// reports a `(` closed by `]`. The stage 1 lexer's
/// `hole_expression__flag` is the same rule.
fn expr_hole(text: &str) -> bool {
    let bytes = text.as_bytes();
    if !bytes.first().is_some_and(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut depth = 0usize;
    let mut brackets = false;
    // At the top: what came before, a word's byte, a closing bracket, or
    // a dot.
    let mut prev = b'a';
    for &b in bytes {
        let open = b == b'(' || b == b'[';
        let close = b == b')' || b == b']';
        if depth > 0 {
            if open {
                depth += 1;
            } else if close {
                depth -= 1;
                if depth == 0 {
                    prev = b;
                }
            }
            continue;
        }
        let after_value = word(prev) || prev == b')' || prev == b']';
        let ok = if open || b == b'.' {
            after_value
        } else {
            word(b) && (word(prev) || prev == b'.')
        };
        if !ok {
            return false;
        }
        if open {
            depth = 1;
            brackets = true;
        }
        prev = b;
    }
    depth == 0 && brackets && prev != b'.'
}

/// Is `text` a hole's content: one name, or a field path (`car.speed__count_i`)?
fn hole_segments(text: &str) -> bool {
    text.split('.').all(format_name)
}

/// Is `text` one word: a letter, then letters, digits, and `_`?
fn format_name(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
    line: u32,
    col: u32,
}

impl<'a> Cursor<'a> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }
    fn peek2(&self) -> Option<u8> {
        self.bytes.get(self.pos + 1).copied()
    }
    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }
}

/// `digits` with `_` between groups of `by` from the right, when there
/// are more digits than one group (R105, LN-1402): `1000` is `1_000` and
/// `4294967295` is `4_294_967_295` by threes, and `FFFFFFFF` is
/// `FFFF_FFFF` by fours. One group's digits or fewer have no `_`.
pub fn grouped(digits: &str, by: usize) -> String {
    if digits.len() <= by {
        return digits.to_string();
    }
    let mut out = String::with_capacity(digits.len() + digits.len() / by);
    for (k, ch) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(by) {
            out.push('_');
        }
        out.push(ch);
    }
    out
}

/// A whole-number literal's digits as R105 writes them (`4_294_967_295`).
/// A float's exponent (LN-621, `6.022e+23`) is kept as it is, after its
/// grouped digits.
pub fn show_int(digits: &str) -> String {
    if let Some(at) = digits.find('e') {
        return format!("{}{}", show_int(&digits[..at]), &digits[at..]);
    }
    match digits.split_once('.') {
        Some((whole, fraction)) => {
            let rev: String = fraction.chars().rev().collect();
            let fraction: String = grouped(&rev, 3).chars().rev().collect();
            format!("{}.{fraction}", grouped(whole, 3))
        }
        None => grouped(digits, 3),
    }
}

/// A bit pattern as R105 writes it in hex (`0xFFFF_FFFF`).
pub fn show_hex(v: u64) -> String {
    format!("0x{}", grouped(&format!("{v:x}"), 4))
}

/// L0107: a number grouped other than R105 says, with the form to write.
fn grouping(span: Span, written: &str, wanted: &str, rule: &str) -> Diagnostic {
    Diagnostic::error(
        "L0107",
        span,
        format!("`{written}` is grouped wrongly: write `{wanted}`"),
    )
    .with_help(rule)
}

/// Is the byte at `pos` the first on its line, but for spaces and tabs?
fn first_on_line(bytes: &[u8], pos: usize) -> bool {
    bytes[..pos]
        .iter()
        .rev()
        .take_while(|&&b| b != b'\n')
        .all(|&b| b == b' ' || b == b'\t' || b == b'\r')
}

/// Tokenize `source`. Line numbers of `//` comments are appended to
/// `comment_lines` (used to require explanations in empty `else` arms).
pub fn lex(source: &str, diags: &mut Vec<Diagnostic>, comment_lines: &mut Vec<u32>) -> Vec<Token> {
    lex_in(source, diags, comment_lines, false)
}

/// `lex` for a file that declares types, a recipe or a `.liner` spec,
/// where the declarations words are keywords too (K11).
pub fn lex_declarations(
    source: &str,
    diags: &mut Vec<Diagnostic>,
    comment_lines: &mut Vec<u32>,
) -> Vec<Token> {
    lex_in(source, diags, comment_lines, true)
}

fn lex_in(
    source: &str,
    diags: &mut Vec<Diagnostic>,
    comment_lines: &mut Vec<u32>,
    declarations: bool,
) -> Vec<Token> {
    let mut c = Cursor {
        bytes: source.as_bytes(),
        pos: 0,
        line: 1,
        col: 1,
    };
    let mut out = Vec::new();

    // Report non-ASCII characters once per occurrence, with char-accurate columns.
    for (lineno, text) in source.lines().enumerate() {
        for (col, ch) in (1u32..).zip(text.chars()) {
            let bad = !ch.is_ascii() || (ch.is_ascii_control() && ch != '\t' && ch != '\r');
            if bad {
                let span = Span {
                    line: lineno as u32 + 1,
                    col,
                    end_line: lineno as u32 + 1,
                    end_col: col + 1,
                    file: 0,
                };
                diags.push(
                    Diagnostic::error("L0101", span, format!("invalid character {ch:?}"))
                        .with_help("Lane source is 7-bit ASCII"),
                );
            }
        }
    }

    // A proof line is open from its `-- ` to its `;` (LN-206): whether
    // it is open, and the line of its last `-- `.
    let mut proof_open = false;
    let mut proof_line = 0u32;
    // The line of the last token, to see where a line starts.
    let mut last_line = 0u32;
    // The second character of `&&` or `||`, reported with the first.
    let mut paired = false;
    loop {
        // Skip whitespace and comments.
        loop {
            match c.peek() {
                Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n') => {
                    c.bump();
                }
                // A proof line that goes on: `-- ` first on the next line
                // is part of it, not a token.
                Some(b'-')
                    if proof_open
                        && c.peek2() == Some(b'-')
                        && c.bytes.get(c.pos + 2) == Some(&b' ')
                        && first_on_line(c.bytes, c.pos)
                        && c.line > proof_line =>
                {
                    proof_line = c.line;
                    c.bump();
                    c.bump();
                }
                Some(b'/') if c.peek2() == Some(b'/') => {
                    comment_lines.push(c.line);
                    while let Some(b) = c.peek() {
                        if b == b'\n' {
                            break;
                        }
                        c.bump();
                    }
                }
                _ => break,
            }
        }

        let (line, col) = (c.line, c.col);
        let Some(b) = c.peek() else {
            out.push(Token {
                tok: Tok::Eof,
                span: Span {
                    line,
                    col,
                    end_line: line,
                    end_col: col,
                    file: 0,
                },
            });
            return out;
        };

        // A proof line goes on over several lines only if each starts
        // with `-- ` (LN-206), so proof material reads apart from code.
        if proof_open && line > proof_line {
            proof_open = false;
            diags.push(
                Diagnostic::error(
                    "L0112",
                    Span {
                        line,
                        col,
                        end_line: line,
                        end_col: col + 1,
                        file: 0,
                    },
                    "a proof line goes on to this line, which doesn't start with `-- `",
                )
                .with_help(
                    "start each line a proof line goes on to with `-- `, or end the proof line with `;`",
                ),
            );
        }
        let new_line = line > last_line;
        last_line = line;

        let make = |c: &Cursor, tok: Tok| Token {
            tok,
            span: Span {
                line,
                col,
                end_line: c.line,
                end_col: c.col,
                file: 0,
            },
        };

        if b.is_ascii_alphabetic() {
            let start = c.pos;
            while let Some(b) = c.peek() {
                if b.is_ascii_alphanumeric() || b == b'_' {
                    c.bump();
                } else {
                    break;
                }
            }
            let text = &source[start..c.pos];
            let lower = text.to_ascii_lowercase();
            let tok = match Kw::in_text(&lower, proof_open, declarations) {
                Some(k) => Tok::Keyword(k),
                None => Tok::Ident(text.to_string()),
            };
            let token = make(&c, tok);
            // A keyword ignores case (R28) but is written in lower case
            // (R93), as a name's case is warned of (L0901, L0902, L0906):
            // `True` is `true`, with a warning (LN-1481).
            if matches!(token.tok, Tok::Keyword(_)) && text != lower {
                diags.push(
                    Diagnostic::warning(
                        "L1380",
                        token.span,
                        format!("keyword `{text}` should be lower case"),
                    )
                    .with_help(format!("write `{lower}`")),
                );
            }
            out.push(token);
            continue;
        }

        if b == b'0' && matches!(c.peek2(), Some(b'x') | Some(b'b')) {
            let hex = c.peek2() == Some(b'x');
            let begin = c.pos;
            c.bump();
            c.bump();
            let start = c.pos;
            // `__` and a letter after the digits start a name (LN-1144).
            let name_at = |c: &Cursor| {
                c.peek() == Some(b'_')
                    && c.peek2() == Some(b'_')
                    && source
                        .as_bytes()
                        .get(c.pos + 2)
                        .is_some_and(|b| b.is_ascii_alphabetic())
            };
            while c
                .peek()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && !name_at(&c)
            {
                c.bump();
            }
            let written = &source[start..c.pos];
            let digits = written.replace('_', "");
            let radix = if hex { 16 } else { 2 };
            // A whole number written in binary or hex carries its name
            // (`0b1111_1111_1111__kilopascals_i`, LN-994, LN-1144): a raw
            // code, a whole number of its unit. A bare one is a bit
            // pattern.
            if name_at(&c) {
                c.bump();
                c.bump();
                let from = c.pos;
                while c
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    c.bump();
                }
                let name = source[from..c.pos].to_ascii_lowercase();
                let t = make(&c, Tok::Int("0".into()));
                // Up to the largest whole number (2^255 - 1), as a decimal
                // one (LN-1576, LN-1940).
                let value = radix_to_decimal(&digits, radix);
                let wanted = grouped(&digits, 4);
                if value.is_some() && written != wanted {
                    let prefix = &source[begin..start];
                    diags.push(grouping(
                        t.span,
                        &format!("{prefix}{written}"),
                        &format!("{prefix}{wanted}"),
                        "a hex or binary number of more than four digits groups them by fours from the right, with `_` between (R105)",
                    ));
                }
                let tok = match (number_name(&name), value) {
                    (Ok((_, 'i')), Some(v)) => Tok::Int(Num::named(v.clone(), name)),
                    (Ok((_, 'i')), None) => {
                        diags.push(
                            Diagnostic::error(
                                "L0106",
                                t.span,
                                format!("`{}` is beyond the largest whole number", &source[begin..c.pos]),
                            )
                            .with_help("a whole number written in binary or hex is at most 2^255 - 1 (`0x7FFF` and 60 more `F`s, 256 bits), as one in decimal is (LN-1343, LN-1576, LN-1940)"),
                        );
                        Tok::Int("0".into())
                    }
                    (Ok(_), _) => {
                        diags.push(
                            Diagnostic::error(
                                "L0312",
                                t.span,
                                format!("`{}` is written in binary or hex, so it is a whole number: `__{}`", &source[begin..c.pos], name.rsplit_once('_').map_or(name.as_str(), |(u, _)| u).to_string() + "_i"),
                            )
                            .with_help("a raw code in binary or hex is a whole number of its unit (LN-994): `0b1111_1111_1111__kilopascals_i`"),
                        );
                        Tok::Int("0".into())
                    }
                    (Err(why), _) => {
                        diags.push(
                            Diagnostic::error(
                                "L0312",
                                t.span,
                                format!("`{}` is not a named number: {why}", &source[begin..c.pos]),
                            )
                            .with_help("a raw code in binary or hex is a whole number of its unit (LN-994): `0b1111_1111_1111__kilopascals_i`"),
                        );
                        Tok::Int("0".into())
                    }
                };
                out.push(make(&c, tok));
                continue;
            }
            let valid = !written.starts_with('_')
                && !written.ends_with('_')
                && !written.contains("__")
                && u64::from_str_radix(&digits, radix).is_ok();
            if valid {
                let wanted = grouped(&digits, 4);
                if written != wanted {
                    let t = make(&c, Tok::Bits(0));
                    let prefix = &source[begin..start];
                    let rule = if digits.len() <= 4 {
                        "a hex or binary number of four or fewer digits has no `_` (R105)"
                    } else {
                        "a hex or binary number of more than four digits groups them by fours from the right, with `_` between (R105)"
                    };
                    diags.push(grouping(
                        t.span,
                        &format!("{prefix}{written}"),
                        &format!("{prefix}{wanted}"),
                        rule,
                    ));
                }
            }
            let tok = match u64::from_str_radix(&digits, radix) {
                Ok(v) if valid && !digits.is_empty() => Tok::Bits(v),
                _ => {
                    let t = make(&c, Tok::Bits(0));
                    diags.push(
                        Diagnostic::error(
                            "L0106",
                            t.span,
                            format!(
                                "invalid {} literal (at most 64 bits)",
                                if hex { "hex" } else { "binary" }
                            ),
                        )
                        .with_help("write hex as `0x1f` and binary as `0b1011`"),
                    );
                    Tok::Bits(0)
                }
            };
            out.push(make(&c, tok));
            continue;
        }

        if b.is_ascii_digit() {
            let start = c.pos;
            // Digits, and `_` between digits (R105).
            let digits = |c: &mut Cursor| {
                while c.peek().is_some_and(|b| b.is_ascii_digit())
                    || (c.peek() == Some(b'_') && c.peek2().is_some_and(|b| b.is_ascii_digit()))
                {
                    c.bump();
                }
            };
            digits(&mut c);
            let mut is_decimal = false;
            // A `.` followed by `.` ends the number: `1..5` is `1`, `..`,
            // `5` (LN-010, LN-1127).
            if c.peek() == Some(b'.') && c.peek2() != Some(b'.') {
                is_decimal = true;
                c.bump();
                if !c.peek().is_some_and(|b| b.is_ascii_digit()) {
                    let t = make(&c, Tok::Int("0".into()));
                    diags.push(Diagnostic::error(
                        "L0106",
                        t.span,
                        "a decimal point must be followed by digits",
                    ));
                }
                digits(&mut c);
            }
            let mantissa_end = c.pos;
            // An exponent (LN-621): `e`, its sign, always written, and
            // digits, `6.022e+23f`, `1.0e-300f`. A missing sign is an
            // error, so a lost `-` (`1.0e300f` for `1.0e-300f`) shows.
            let byte_at = |k: usize| source.as_bytes().get(k).copied();
            let signed = matches!(c.peek2(), Some(b'+' | b'-'))
                && byte_at(c.pos + 2).is_some_and(|b| b.is_ascii_digit());
            let unsigned = c.peek2().is_some_and(|b| b.is_ascii_digit());
            let mut exponent: Option<String> = None;
            if c.peek() == Some(b'e') && (signed || unsigned) {
                c.bump();
                let sign = if signed {
                    c.bump().map(char::from)
                } else {
                    None
                };
                let from = c.pos;
                digits(&mut c);
                let written_exp = source[from..c.pos].to_string();
                if sign.is_none() {
                    let t = make(&c, Tok::Int("0".into()));
                    // What follows the digits: `f`, or the number's name.
                    let rest = &source[c.pos..];
                    let tail = if rest.starts_with('f') {
                        "f"
                    } else if rest.starts_with("__") {
                        let n = rest[2..]
                            .find(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
                            .map_or(rest.len(), |k| k + 2);
                        &rest[..n]
                    } else {
                        ""
                    };
                    let mantissa = &source[start..mantissa_end];
                    diags.push(
                        Diagnostic::error(
                            "L0106",
                            t.span,
                            format!(
                                "an exponent always shows its sign: `{mantissa}e+{written_exp}{tail}` (LN-621)"
                            ),
                        )
                        .with_help(format!(
                            "write `{mantissa}e+{written_exp}{tail}` for a large number, or `{mantissa}e-{written_exp}{tail}` for a small one; a sign that is always written shows when a `-` is lost"
                        )),
                    );
                }
                exponent = Some(format!("e{}{written_exp}", sign.unwrap_or('+')));
            }
            // A float literal (R59, R60): a decimal number and `f`, with
            // its fractional part always shown (`1.0f`, never `1f`).
            let float_end = c.pos + 1;
            let is_float = c.peek() == Some(b'f')
                && !source
                    .as_bytes()
                    .get(float_end)
                    .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_');
            // A named number (LN-317, LN-1144): the number, `__`, and its
            // unit and letter, `5__metres_i`, `2.5__volts_q`,
            // `6.022e+23__count_f`. The letter says the form (L0312).
            let number_end = c.pos;
            let named = !is_float
                && c.peek() == Some(b'_')
                && c.peek2() == Some(b'_')
                && byte_at(c.pos + 2).is_some_and(|b| b.is_ascii_alphabetic());
            let mut unit: Option<String> = None;
            let mut letter = ' ';
            if named {
                c.bump();
                c.bump();
                let from = c.pos;
                while c
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    c.bump();
                }
                let name = &source[from..c.pos];
                let number = &source[start..number_end];
                let t = make(&c, Tok::Int("0".into()));
                match number_name(&name.to_ascii_lowercase()) {
                    Ok((_, l)) => {
                        let problem = match l {
                            'i' if is_decimal || exponent.is_some() => Some(format!(
                                "`{number}__{name}` is a whole number (`_i`), so it has no fraction or exponent"
                            )),
                            'q' if exponent.is_some() => Some(format!(
                                "`{number}__{name}` is fixed point (`_q`), which writes every digit: no exponent"
                            )),
                            'r' if exponent.is_some() => Some(format!(
                                "`{number}__{name}` is a fraction (`_r`), which writes every digit: no exponent"
                            )),
                            'f' if !is_decimal => Some(format!(
                                "`{number}__{name}` is a float (`_f`), which shows its fractional part: `{}.0{}__{name}` (R60)",
                                &source[start..mantissa_end],
                                exponent.as_deref().unwrap_or("")
                            )),
                            _ => None,
                        };
                        match problem {
                            Some(msg) => {
                                diags.push(
                                    Diagnostic::error("L0312", t.span, msg).with_help(
                                        "the letter after the unit says the form: `5__metres_i` a whole number, `2.5__volts_q` or `5__volts_q` fixed point, `0.5__count_f` or `6.022e+23__count_f` a float (LN-1144)",
                                    ),
                                )
                            }
                            None => {
                                unit = Some(name.to_ascii_lowercase());
                                letter = l;
                            }
                        }
                    }
                    Err(why) => diags.push(
                        Diagnostic::error(
                            "L0312",
                            t.span,
                            format!("`{number}__{name}` is not a named number: {why}"),
                        )
                        .with_help(
                            "a named number is the number, `__`, its unit, and the letter of its form: `5__metres_i`, `2.5__volts_q`, `0.5__count_f` (LN-1144)",
                        ),
                    ),
                }
            }
            if let (Some(e), false, false) = (&exponent, is_float, letter == 'f') {
                if !named || unit.is_some() {
                    let t = make(&c, Tok::Int("0".into()));
                    let mantissa = &source[start..mantissa_end];
                    // The float of the same unit: `1.0e+3__metres_f`.
                    let float = match &unit {
                        Some(u) => format!("__{}f", &u[..u.len() - 1]),
                        None => "__count_f".to_string(),
                    };
                    diags.push(
                        Diagnostic::error(
                            "L0106",
                            t.span,
                            format!("only a float literal has an exponent: `{mantissa}{e}{float}` (LN-621)"),
                        )
                        .with_help("an exponent is written on a float, after its fraction and before its name: `6.022e+23__count_f`; a whole number or a fixed-point value writes every digit"),
                    );
                }
            }
            if is_float && !is_decimal {
                c.bump();
                let t = make(&c, Tok::Int("0".into()));
                let whole = &source[start..mantissa_end];
                let e = exponent.as_deref().unwrap_or("");
                diags.push(
                    Diagnostic::error(
                        "L0106",
                        t.span,
                        format!("a float literal shows its fractional part: `{whole}.0{e}f` (R60)"),
                    )
                    .with_help("a float is written with digits on both sides of the point and `f`: `1.0f`, `0.5f`, `6.0e+23f`"),
                );
            }
            let suffix_f = (is_float && is_decimal) || letter == 'f';
            if is_float && is_decimal {
                c.bump();
            }
            // Letters or underscores glued to a number are an error (no
            // suffixes), and nothing more is said of its digits.
            let glued = !is_float
                && !named
                && c.peek()
                    .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
            if !is_float
                && !named
                && c.peek()
                    .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
            {
                while c
                    .peek()
                    .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    c.bump();
                }
                let t = make(&c, Tok::Int("0".into()));
                diags.push(Diagnostic::error(
                    "L0106",
                    t.span,
                    "numbers cannot have suffixes; names must start with a letter",
                ));
            }
            let written = if named {
                &source[start..number_end]
            } else {
                &source[start..c.pos - usize::from(suffix_f)]
            };
            // R105: four or more digits are grouped by threes from the
            // right (and a fraction's four or more from the point); three
            // or fewer have no `_` (LN-1402).
            let wanted = show_int(&written.replace('_', ""));
            let suffix = c
                .peek()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_');
            if written != wanted && !suffix && !glued {
                let t = make(&c, Tok::Int("0".into()));
                let rule = if wanted.contains('_') {
                    "a number of four or more digits groups them by threes from the right, with `_` between (`1_000`, `4_294_967_295`); a fraction's digits, four or more, group by threes from the point (`0.000_5`) (R105)"
                } else {
                    "a number of three or fewer digits has no `_`, nor does a fraction of three or fewer (R105)"
                };
                diags.push(grouping(t.span, written, &wanted, rule));
            }
            let mut text = written.replace('_', "");
            if let Some(at) = text.find('e') {
                // Reported above: only a float has an exponent, and it has
                // a sign.
                if suffix_f {
                    if !matches!(text.as_bytes().get(at + 1), Some(b'+' | b'-')) {
                        text.insert(at + 1, '+');
                    }
                } else {
                    text.truncate(at);
                }
            }
            let num = Num { digits: text, unit };
            // A named fixed-point number is a decimal, its point or not.
            let tok = if suffix_f {
                Tok::Float(num)
            } else if is_decimal || letter == 'q' {
                Tok::Decimal(num)
            } else {
                Tok::Int(num)
            };
            out.push(make(&c, tok));
            continue;
        }

        if b == b'"' {
            c.bump();
            let mut value = String::new();
            let mut parts: Vec<LexPart> = Vec::new();
            let mut closed = false;
            let at = |line: u32, col: u32, end_col: u32| Span {
                line,
                col,
                end_line: line,
                end_col,
                file: 0,
            };
            while let Some(b) = c.peek() {
                if b == b'\n' {
                    break;
                }
                c.bump();
                if b == b'"' {
                    closed = true;
                    break;
                }
                // LN-253: `{name}` is a hole; `{{` and `}}` write a brace.
                if b == b'{' && c.peek() == Some(b'{') {
                    c.bump();
                    value.push('{');
                    continue;
                }
                if b == b'}' {
                    if c.peek() == Some(b'}') {
                        c.bump();
                    } else {
                        diags.push(
                            Diagnostic::error(
                                "L0115",
                                at(c.line, c.col - 1, c.col),
                                "a lone `}` in text",
                            )
                            .with_help(
                                "a brace in text is written twice: `}}` for `}`, `{{` for `{`",
                            ),
                        );
                    }
                    value.push('}');
                    continue;
                }
                if b == b'{' {
                    let (open_line, open_col) = (c.line, c.col - 1);
                    let start = c.pos;
                    let mut ended = false;
                    while let Some(h) = c.peek() {
                        if h == b'}' {
                            ended = true;
                            break;
                        }
                        if h == b'"' || h == b'\n' {
                            break;
                        }
                        c.bump();
                    }
                    let inner = &source[start..c.pos];
                    let span = at(open_line, open_col, c.col + u32::from(ended));
                    if !ended {
                        diags.push(
                            Diagnostic::error(
                                "L0115",
                                span,
                                "a hole in text needs its closing `}`",
                            )
                            .with_help(
                                "a hole is `{name}`; a brace in text is written twice, `{{`",
                            ),
                        );
                        value.push('{');
                        // Byte by byte, as the rest of the text (LN-1128).
                        value.extend(inner.bytes().map(char::from));
                        continue;
                    }
                    c.bump();
                    // `{name:money}` names a bakery format (LN-484).
                    let (path, format) = split_format(inner);
                    let is_path = hole_segments(path);
                    let is_expr = !is_path && expr_hole(path);
                    if !(is_path || is_expr) || format.is_some_and(|f| !format_name(f)) {
                        let message = if inner.is_empty() {
                            "an empty hole `{}`".to_string()
                        } else if format.is_some() && (is_path || is_expr) {
                            format!("`{{{inner}}}` names no format after its `:`")
                        } else {
                            format!("`{{{inner}}}` is not a name, a field, an element, or a call")
                        };
                        diags.push(Diagnostic::error("L0115", span, message).with_help(
                            "a hole holds a name, a field, an element, or a call (LN-1240): `{distance__kilometres_i}`, `{car.speed__count_i}`, `{grid__character[k]}`, `{total__count_i(xs__count_i)}`, and no operator outside its brackets: compute such a value into a constant first. A format from the bakery follows a colon with no spaces, `{total__dollars_f:money}`. A brace is written twice, `{{`",
                        ));
                        continue;
                    }
                    if !value.is_empty() {
                        parts.push(LexPart::Text(std::mem::take(&mut value)));
                    }
                    if is_expr {
                        let start = open_col + 1;
                        let len = path.len() as u32;
                        let named = format.map(|f| {
                            let at_col = start + len + 1;
                            (
                                f.to_string(),
                                at(open_line, at_col, at_col + f.len() as u32),
                            )
                        });
                        parts.push(LexPart::Expr(
                            path.to_string(),
                            at(open_line, start, start + len),
                            named,
                        ));
                        continue;
                    }
                    let mut col = open_col + 1;
                    let segments = path
                        .split('.')
                        .map(|seg| {
                            let len = seg.len() as u32;
                            let s = (seg.to_string(), at(open_line, col, col + len));
                            col += len + 1;
                            s
                        })
                        .collect();
                    match format {
                        Some(f) => {
                            let len = f.len() as u32;
                            let name = (f.to_string(), at(open_line, col, col + len));
                            parts.push(LexPart::Formatted(segments, name));
                        }
                        None => parts.push(LexPart::Hole(segments)),
                    }
                    continue;
                }
                if b == b'\\' {
                    let esc_line = c.line;
                    let esc_col = c.col - 1;
                    match c.bump() {
                        Some(b'\\') => value.push('\\'),
                        Some(b'"') => value.push('"'),
                        Some(b'n') => value.push('\n'),
                        Some(b't') => value.push('\t'),
                        Some(b'r') => value.push('\r'),
                        // LN-211: the control characters C and the GNU
                        // tools name; `\e` (escape) is GCC's and Bash's.
                        Some(b'a') => value.push('\u{7}'),
                        Some(b'b') => value.push('\u{8}'),
                        Some(b'e') => value.push('\u{1b}'),
                        Some(b'f') => value.push('\u{c}'),
                        Some(b'v') => value.push('\u{b}'),
                        other => {
                            let span = Span {
                                line: esc_line,
                                col: esc_col,
                                end_line: esc_line,
                                end_col: esc_col + 2,
                                file: 0,
                            };
                            let shown = other.map(|o| (o as char).to_string()).unwrap_or_default();
                            diags.push(Diagnostic::error(
                                "L0103",
                                span,
                                format!("invalid escape sequence `\\{shown}`"),
                            ));
                        }
                    }
                    continue;
                }
                value.push(b as char);
            }
            let t = if parts.is_empty() {
                make(&c, Tok::Str(value))
            } else {
                if !value.is_empty() {
                    parts.push(LexPart::Text(value));
                }
                make(&c, Tok::Holes(parts))
            };
            if !closed {
                diags.push(Diagnostic::error("L0102", t.span, "unterminated string"));
            }
            out.push(t);
            continue;
        }

        c.bump();
        let tok = match b {
            b':' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Assign
                } else if c.peek() == Some(b':') {
                    // A module path's `::` (R26, LN-006); with a space
                    // inside, it is two colons, which L0300 reports.
                    c.bump();
                    Tok::PathSep
                } else {
                    // A dimension's name and its position (R56); anywhere
                    // else the parser reports L0109.
                    Tok::Colon
                }
            }
            b'=' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::EqEq
                } else {
                    let t = make(&c, Tok::EqEq);
                    diags.push(
                        Diagnostic::error("L0104", t.span, "a lone `=` is not an operator")
                            .with_help("use `:=` to assign or `==` to compare"),
                    );
                    Tok::Assign
                }
            }
            b'!' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::NotEq
                } else {
                    let t = make(&c, Tok::NotEq);
                    diags.push(
                        Diagnostic::error("L0105", t.span, "a lone `!` is not an operator")
                            .with_help("logical negation is written `not`"),
                    );
                    Tok::Keyword(Kw::Not)
                }
            }
            b'<' if c.peek() == Some(b'<') => {
                c.bump();
                if c.peek() == Some(b'%') {
                    c.bump();
                    Tok::RotateLeft
                } else {
                    Tok::ShiftLeft
                }
            }
            b'>' if c.peek() == Some(b'>') => {
                c.bump();
                if c.peek() == Some(b'%') {
                    c.bump();
                    Tok::RotateRight
                } else {
                    Tok::ShiftRight
                }
            }
            b'<' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Le
                } else {
                    Tok::Lt
                }
            }
            b'>' => {
                if c.peek() == Some(b'=') {
                    c.bump();
                    Tok::Ge
                } else {
                    Tok::Gt
                }
            }
            b'%' => {
                let t = make(&c, Tok::Percent);
                diags.push(
                    Diagnostic::error("L0116", t.span, "Lane has no `%` operator")
                        .with_help("write `a mod b` (sign of b) or `a rem b` (sign of a)"),
                );
                Tok::Percent
            }
            b'/' => {
                if c.peek() == Some(b'*') {
                    c.bump();
                    let t = make(&c, Tok::Slash);
                    diags.push(
                        Diagnostic::error("L0108", t.span, "block comments are not supported")
                            .with_help("start every comment line with `//`"),
                    );
                    // Skip to end of line to limit the damage.
                    while c.peek().is_some_and(|b| b != b'\n') {
                        c.bump();
                    }
                    continue;
                }
                if c.peek() == Some(b'=') {
                    c.bump();
                    let t = make(&c, Tok::NotEq);
                    diags.push(
                        Diagnostic::error("L0110", t.span, "Lane has no `/=` operator").with_help(
                            "write `x := x / value;` (not-equal is `!=`, not Ada's `/=`)",
                        ),
                    );
                    Tok::Assign
                } else {
                    Tok::Slash
                }
            }
            b'+' if c.peek() == Some(b'=') => {
                c.bump();
                Tok::PlusAssign
            }
            b'-' if c.peek() == Some(b'=') => {
                c.bump();
                Tok::MinusAssign
            }
            b'*' if c.peek() == Some(b'=') => {
                c.bump();
                let t = make(&c, Tok::Assign);
                let op = b as char;
                diags.push(
                    Diagnostic::error("L0110", t.span, format!("Lane has no `{op}=` operator"))
                        .with_help(format!("write `x := x {op} value;`")),
                );
                Tok::Assign
            }
            b'+' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapAdd
            }
            b'-' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapSub
            }
            b'*' if c.peek() == Some(b'%') => {
                c.bump();
                Tok::WrapMul
            }
            b'+' if c.peek() == Some(b'+') => {
                c.bump();
                Tok::PlusPlus
            }
            // `-- ` first on a line starts a proof line (LN-206).
            b'-' if c.peek() == Some(b'-')
                && c.peek2() == Some(b' ')
                && new_line
                && first_on_line(c.bytes, c.pos - 1) =>
            {
                c.bump();
                proof_open = true;
                proof_line = line;
                Tok::ProofMark
            }
            b'-' if c.peek() == Some(b'-') => {
                c.bump();
                Tok::MinusMinus
            }
            b'+' => Tok::Plus,
            b'-' => Tok::Minus,
            b'*' => Tok::Star,
            b'(' => Tok::LParen,
            b')' => Tok::RParen,
            b'{' => Tok::LBrace,
            b'}' => Tok::RBrace,
            b'[' => Tok::LBracket,
            b']' => Tok::RBracket,
            b',' => Tok::Comma,
            // `..` (LN-010), and `.` before a field or a method.
            b'.' if c.peek() == Some(b'.') => {
                c.bump();
                Tok::DotDot
            }
            b'.' => Tok::Dot,
            b';' => {
                proof_open = false;
                Tok::Semi
            }
            b'?' => Tok::Question,
            _ => {
                // Non-ASCII characters and control characters were
                // reported above; each becomes one error token (its
                // continuation bytes add none), which poisons its
                // statement in the parser.
                if b.is_ascii() && !b.is_ascii_control() {
                    let t = make(&c, Tok::Error);
                    // C's operators get Lane's word (LN-1480); `&&` and
                    // `||` are reported once, at their first character.
                    let second = std::mem::take(&mut paired);
                    let pair = matches!(b, b'&' | b'|') && c.peek() == Some(b);
                    paired = pair;
                    let word = match b {
                        b'&' => Some(("and", "`(a > 0) and p__flag`; `and` stops early, as `&&` does, and is bitwise on bit patterns")),
                        b'|' => Some(("or", "`(a > 0) or p__flag`; `or` stops early, as `||` does, and is bitwise on bit patterns")),
                        b'^' => Some(("xor", "`a__flag xor b__flag`, or bitwise on bit patterns; there is no power operator: multiply")),
                        b'~' => Some(("not", "`not p__flag`, or bitwise on bit patterns")),
                        _ => None,
                    };
                    if !second {
                        let shown = if pair {
                            format!("{0}{0}", b as char)
                        } else {
                            (b as char).to_string()
                        };
                        diags.push(match word {
                            Some((w, example)) => Diagnostic::error(
                                "L0101",
                                t.span,
                                format!(
                                    "unexpected character `{}`: Lane writes `{w}`, not `{shown}`",
                                    b as char
                                ),
                            )
                            .with_help(format!("write `{w}`: {example}")),
                            None => Diagnostic::error(
                                "L0101",
                                t.span,
                                format!("unexpected character `{}`", b as char),
                            ),
                        });
                    }
                    out.push(t);
                } else if !(0x80..0xC0).contains(&b) {
                    out.push(make(&c, Tok::Error));
                }
                continue;
            }
        };
        out.push(make(&c, tok));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every `Kw` variant. The exhaustive match in `position` stops this list
    /// from silently missing a new variant: adding one fails to compile until
    /// it is placed here too.
    const ALL_KW: [Kw; 65] = [
        Kw::Constant,
        Kw::Variable,
        Kw::Function,
        Kw::Procedure,
        Kw::Void,
        Kw::In,
        Kw::Return,
        Kw::Start,
        Kw::End,
        Kw::Leave,
        Kw::Restart,
        Kw::If,
        Kw::Else,
        Kw::And,
        Kw::Or,
        Kw::Not,
        Kw::Requires,
        Kw::Ensures,
        Kw::All,
        Kw::For,
        Kw::Xor,
        Kw::Rem,
        Kw::Mod,
        Kw::True,
        Kw::False,
        Kw::On,
        Kw::Null,
        Kw::Is,
        Kw::Last,
        Kw::Record,
        Kw::Choice,
        Kw::Type,
        Kw::Unit,
        Kw::Equals,
        Kw::Queue,
        Kw::Set,
        Kw::Map,
        Kw::Compare,
        Kw::Use,
        Kw::First,
        Kw::Local,
        Kw::Lib,
        Kw::Outcome,
        Kw::Gives,
        Kw::Range,
        Kw::To,
        Kw::Order,
        Kw::Ascending,
        Kw::Descending,
        Kw::Reading,
        Kw::Of,
        Kw::Offset,
        Kw::Encoding,
        Kw::Unused,
        Kw::Decreases,
        Kw::Invariant,
        Kw::Recursion,
        Kw::Derives,
        Kw::From,
        Kw::Narrow,
        Kw::Delta,
        Kw::Ordered,
        Kw::As,
        Kw::Wrapping,
        Kw::Denominator,
    ];

    fn position(k: Kw) -> usize {
        match k {
            Kw::Constant => 0,
            Kw::Variable => 1,
            Kw::Function => 2,
            Kw::Procedure => 3,
            Kw::Void => 4,
            Kw::In => 5,
            Kw::Return => 6,
            Kw::Start => 7,
            Kw::End => 8,
            Kw::Leave => 9,
            Kw::Restart => 10,
            Kw::If => 11,
            Kw::Else => 12,
            Kw::And => 13,
            Kw::Or => 14,
            Kw::Not => 15,
            Kw::Requires => 16,
            Kw::Ensures => 17,
            Kw::All => 18,
            Kw::For => 19,
            Kw::Xor => 20,
            Kw::Rem => 21,
            Kw::Mod => 22,
            Kw::True => 23,
            Kw::False => 24,
            Kw::On => 25,
            Kw::Null => 26,
            Kw::Is => 27,
            Kw::Last => 28,
            Kw::Record => 29,
            Kw::Choice => 30,
            Kw::Type => 31,
            Kw::Unit => 32,
            Kw::Equals => 33,
            Kw::Queue => 34,
            Kw::Set => 35,
            Kw::Map => 36,
            Kw::Compare => 37,
            Kw::Use => 38,
            Kw::First => 39,
            Kw::Local => 40,
            Kw::Lib => 41,
            Kw::Outcome => 42,
            Kw::Gives => 43,
            Kw::Range => 44,
            Kw::To => 45,
            Kw::Order => 46,
            Kw::Ascending => 47,
            Kw::Descending => 48,
            Kw::Reading => 49,
            Kw::Of => 50,
            Kw::Offset => 51,
            Kw::Encoding => 52,
            Kw::Unused => 53,
            Kw::Decreases => 54,
            Kw::Invariant => 55,
            Kw::Recursion => 56,
            Kw::Derives => 57,
            Kw::From => 58,
            Kw::Narrow => 59,
            Kw::Delta => 60,
            Kw::Ordered => 61,
            Kw::As => 62,
            Kw::Wrapping => 63,
            Kw::Denominator => 64,
        }
    }

    #[test]
    fn lexer_keywords_match_shared_list() {
        for (i, &k) in ALL_KW.iter().enumerate() {
            assert_eq!(position(k), i, "ALL_KW is out of order at {k:?}");
            // The spelling the diagnostics use (`Tok::describe`).
            let word = format!("{k:?}").to_lowercase();
            let listed: Vec<&KeywordEntry> =
                KEYWORDS.iter().filter(|e| e.token == Some(k)).collect();
            assert_eq!(
                listed.len(),
                1,
                "{k:?} must be listed once in KEYWORDS as current"
            );
            assert_eq!(listed[0].word, word, "KEYWORDS spells {k:?} differently");
            assert_eq!(Kw::from_word(&word), Some(k));
        }
        let current = KEYWORDS.iter().filter(|e| e.token.is_some()).count();
        assert_eq!(current, ALL_KW.len(), "KEYWORDS and the lexer disagree");
    }

    #[test]
    fn shared_list_is_well_formed() {
        for (i, entry) in KEYWORDS.iter().enumerate() {
            assert!(
                !entry.word.is_empty() && entry.word.bytes().all(|b| b.is_ascii_lowercase()),
                "keyword `{}` must be lowercase letters (R93)",
                entry.word
            );
            assert!(
                KEYWORDS[..i].iter().all(|e| e.word != entry.word),
                "keyword `{}` is listed twice",
                entry.word
            );
        }
    }

    #[test]
    fn scoped_keywords_still_lex_as_names() {
        for entry in KEYWORDS.iter().filter(|e| e.token.is_none()) {
            let mut diags = Vec::new();
            let tokens = lex(entry.word, &mut diags, &mut Vec::new());
            assert!(diags.is_empty());
            assert_eq!(tokens[0].tok, Tok::Ident(entry.word.to_string()));
        }
    }

    /// K11: a proof-line word is a keyword inside a proof line and a name
    /// everywhere else, so `invariant` may name a type.
    #[test]
    fn proof_words_are_keywords_only_in_proof_lines() {
        for entry in KEYWORDS.iter().filter(|e| e.scope == Scope::Proof) {
            let mut diags = Vec::new();
            let alone = lex(entry.word, &mut diags, &mut Vec::new());
            assert_eq!(alone[0].tok, Tok::Ident(entry.word.to_string()));
            let source = format!("-- {} x;\n{}", entry.word, entry.word);
            let tokens = lex(&source, &mut diags, &mut Vec::new());
            assert!(diags.is_empty(), "{diags:?}");
            assert_eq!(tokens[0].tok, Tok::ProofMark);
            assert_eq!(tokens[1].tok, Tok::Keyword(entry.token.unwrap()));
            assert_eq!(tokens[4].tok, Tok::Ident(entry.word.to_string()));
        }
    }

    /// K11: `ordered` is a keyword in a recipe or a spec and a name in a
    /// program.
    #[test]
    fn declarations_words_are_keywords_only_where_types_are_declared() {
        for entry in KEYWORDS.iter().filter(|e| e.scope == Scope::Declarations) {
            let mut diags = Vec::new();
            let program = lex(entry.word, &mut diags, &mut Vec::new());
            assert_eq!(program[0].tok, Tok::Ident(entry.word.to_string()));
            let recipe = lex_declarations(entry.word, &mut diags, &mut Vec::new());
            assert_eq!(recipe[0].tok, Tok::Keyword(entry.token.unwrap()));
            assert!(diags.is_empty(), "{diags:?}");
        }
    }

    #[test]
    fn keywords_lex_case_insensitively() {
        let mut diags = Vec::new();
        let tokens = lex("If END", &mut diags, &mut Vec::new());
        assert_eq!(tokens[0].tok, Tok::Keyword(Kw::If));
        assert_eq!(tokens[1].tok, Tok::Keyword(Kw::End));
    }

    #[test]
    fn a_keyword_not_in_lower_case_is_a_warning() {
        let mut diags = Vec::new();
        lex("x := True and y", &mut diags, &mut Vec::new());
        assert_eq!(diags.len(), 1, "{diags:?}");
        assert_eq!(diags[0].code, "L1380");
        assert!(diags[0].message.contains("`True`"), "{diags:?}");
        let mut diags = Vec::new();
        lex("x := true and True_thing", &mut diags, &mut Vec::new());
        assert!(diags.is_empty(), "a name is not a keyword: {diags:?}");
    }

    #[test]
    fn keywords_json_lists_every_entry() {
        let json = keywords_json();
        for entry in KEYWORDS {
            let item = format!(
                "{{\"word\": \"{}\", \"kind\": \"{}\", \"status\": \"{}\", \"scope\": \"{}\"}}",
                entry.word,
                entry.kind.name(),
                entry.status(),
                entry.scope.name()
            );
            assert!(json.contains(&item), "missing {item}");
        }
    }

    #[test]
    fn an_unclosed_hole_keeps_its_bytes_as_the_rest_of_the_text() {
        // LN-1128: each source byte is one character of the value, in a
        // hole with no `}` as everywhere else in the literal.
        let mut diags = Vec::new();
        let tokens = lex("\"caf\u{e9} {caf\u{e9}\"", &mut diags, &mut Vec::new());
        let bytes = "caf\u{c3}\u{a9} {caf\u{c3}\u{a9}".to_string();
        assert_eq!(tokens[0].tok, Tok::Str(bytes));
        assert!(diags.iter().any(|d| d.code == "L0115"), "{diags:?}");
    }
}

/// Binary or hex digits (radix 2 or 16) as decimal digits, if they are a
/// whole number at most 2^255 - 1, the largest (LN-1576, LN-1940). The
/// lexer stands alone (the grammar tests build it by itself), so the
/// digits are worked here, nine decimal digits to a limb.
fn radix_to_decimal(digits: &str, radix: u32) -> Option<String> {
    let first = digits.trim_start_matches('0');
    let per = if radix == 16 { 4 } else { 1 };
    let top = first
        .chars()
        .next()
        .map_or(Some(0), |c| c.to_digit(radix))?;
    let bits = if first.is_empty() {
        0
    } else {
        per * (first.len() - 1) + (32 - top.leading_zeros()) as usize
    };
    if digits.is_empty() || bits > 255 {
        return None;
    }
    // Limbs of nine decimal digits, least significant first.
    let mut limbs: Vec<u64> = vec![0];
    for c in digits.chars() {
        let mut carry = u64::from(c.to_digit(radix)?);
        for limb in limbs.iter_mut() {
            let t = *limb * u64::from(radix) + carry;
            *limb = t % 1_000_000_000;
            carry = t / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    let mut text = limbs.pop().unwrap_or(0).to_string();
    for limb in limbs.iter().rev() {
        text.push_str(&format!("{limb:09}"));
    }
    Some(text)
}
