//! Declared command lines (LN-198, LN-240 to LN-243): a `command` in a
//! recipe says which options and positional words a program takes, and its
//! main procedure takes them as one record, already read and checked.
//!
//! ```text
//! command head_command {
//!     summary "Print the first 10 lines of each FILE to standard output.";
//!     usage_status FAILED__HEAD_STATUS;
//!     option lines__count_i range 0 .. 999_999_999_999_999_999__count_i {
//!         short "-n";
//!         long "--lines";
//!         default 10__count_i;
//!         help "print the first NUM lines instead of the first 10";
//!     }
//!     positional files__file_names {
//!         placeholder "FILE";
//!         default "-";
//!     }
//! }
//! ```
//!
//! **What runs.** Nothing new reaches the engines. Before anything checks
//! the program (`main.rs`, `check_parsed_in`), `extract` takes each
//! `command` out of its recipe (the text is blanked, so lines and columns
//! stay), and `expand`:
//! - declares the command's record from its fields' lines, with their
//!   own tokens, so a field is checked where it is written;
//! - for each procedure whose one parameter is a command and that nothing
//!   calls (a main procedure, LN-1330), writes a main procedure of the
//!   same name with no parameters, in Lane, from text: it reads the
//!   arguments as GNU's `getopt_long` does, fills the record, and calls the
//!   program's own procedure, renamed `<name>_with_arguments`. A usage
//!   error, `--help` and `--version` end the program there.
//!
//! So the checker, the ranges, the VM, and native code all see ordinary
//! Lane, and the engines agree by construction, as for bit encodings
//! (`bitpack.rs`). The written code reads the arguments with the
//! provisional `argument_count()` and `argument(k)` (13.10).
//!
//! **Values.** Lane has no `bytes` type yet and a record can't hold a
//! collection (L0820), so a word is a record of a byte array and how many
//! of its bytes are used, and repeated words are a record of an array of
//! words and how many are used, as a read's `DATA` is (13.10):
//! `record file_name { bytes__byte[4_096__count_i]; size__count_i range 0
//! .. 4_096__count_i; }` (LN-1852).

pub mod generate;

#[cfg(test)]
mod tests;

use crate::ast::{FieldDecl, Function, Item, Name, NodeId, Program, RangeSpec, RecordDecl};
use crate::diag::Diagnostic;
use crate::lexer::{Kw, Tok, Token};
use crate::span::Span;
use crate::Recipe;

/// One `command` declaration, as written.
#[derive(Debug, Clone)]
pub struct Command {
    pub name: Name,
    /// The recipe it is in, as shown.
    pub file: String,
    pub span: Span,
    /// `summary "..."` lines, in order.
    pub summary: Vec<String>,
    /// `usage_status MEMBER;`: the status a usage error ends with.
    pub usage_status: Option<Name>,
    /// The lines of `notes { "..."; }`, written after the options in
    /// `--help`.
    pub notes: Vec<String>,
    pub fields: Vec<Field>,
    /// `options none;`, `options before operands;`, or (the default)
    /// `options anywhere;`: where options are read (LN-2121, LN-2124).
    pub options: Options,
    /// `unsupported { short "-z"; long "--zero-terminated"; }`: GNU's names
    /// that aren't built yet, each refused as "not supported yet" (LN-2123).
    pub unsupported: Vec<(Names, Span)>,
    /// The closing brace.
    pub close: Span,
    /// Whether it didn't read (L1240): its record is declared, but no main
    /// procedure is written for it.
    pub broken: bool,
}

/// Where a command reads options.
#[derive(Debug, Clone, Copy, PartialEq, Eq, std::default::Default)]
pub enum Options {
    /// Anywhere before `--`, as GNU's `getopt_long` reads them.
    #[default]
    Anywhere,
    /// Only before the first positional word, as GNU's `tr` reads them.
    BeforeOperands,
    /// None at all: every word is a positional word, `--help` too, as GNU's
    /// `echo` reads them.
    None,
}

/// An `option` or a `positional`: a field of the command's record and how
/// the command line fills it.
#[derive(Debug, Clone)]
pub struct Field {
    pub positional: bool,
    pub name: Name,
    /// The field's line in the record: its name, sizes, and range, as
    /// written.
    pub head: Vec<Token>,
    pub span: Span,
    pub names: Names,
    pub placeholder: Option<String>,
    pub invalid: Option<String>,
    /// `obsolete "-NUM"`: a word `-` and digits is this option's value.
    pub obsolete: Option<Span>,
    pub default: Option<Default>,
    /// A choice option's members, each with the options that choose it.
    pub members: Vec<Member>,
    /// `hidden;` on a positional field: left out of `--help`'s usage line.
    pub hidden: Option<Span>,
    /// `missing "...";` on an option: it must be given, and this is GNU's
    /// usage error when it isn't (LN-1854).
    pub missing: Option<(String, Span)>,
    /// `bare VALUE;` on an option with a value: the value may be left off,
    /// `--color` for `--color=always`, as getopt's optional arguments.
    pub bare: Option<Default>,
    /// `adds "x2" { short "-x"; }` on a list of words: other options that
    /// each add a word of their own to the list, in order with the
    /// option's own values, as GNU's `od -x` adds `-t x2` (LN-2155).
    pub adds: Vec<Adds>,
    /// `chooses MEMBER;`: giving the option also sets the choice field
    /// that has this member, so the last of several such options wins, as
    /// GNU's `tail -n`/`-c` and `md5sum --tag`/`-t` (LN-2157).
    pub chooses: Option<Name>,
    /// `conflict "...";` on an outcome option: GNU's words when a second
    /// of its options is given (`cut -b 1 -f 2`, LN-2146).
    pub conflict: Option<(String, Span)>,
}

/// One `adds` block: the word, and the options that add it.
#[derive(Debug, Clone)]
pub struct Adds {
    pub word: String,
    pub span: Span,
    pub names: Names,
}

/// The names and the help of an option, or of one member of a choice
/// option.
#[derive(Debug, Clone, Default)]
pub struct Names {
    /// `short "-n"`: the letter, and where it is written.
    pub shorts: Vec<(char, Span)>,
    /// `long "--lines"`: the name without `--`.
    pub longs: Vec<(String, Span)>,
    pub help: Option<String>,
}

/// One member of a choice option: `NEVER__HEADER_MODE { short "-q"; }`.
#[derive(Debug, Clone)]
pub struct Member {
    pub name: Name,
    pub names: Names,
    /// `value "si";`: the words the option's own value may be to choose
    /// it, as GNU's `numfmt --to=si` (LN-2154).
    pub values: Vec<(String, Span)>,
    /// `placeholder "LIST";`: the value's name in `--help`, for a member
    /// of an outcome option.
    pub placeholder: Option<String>,
}

/// What a field holds when the command line doesn't give it.
#[derive(Debug, Clone)]
pub enum Default {
    Number(i128, Span),
    Member(Name),
    Text(String, Span),
}

fn err(code: &'static str, span: Span, file: &str, message: String, help: String) -> Diagnostic {
    let mut d = Diagnostic::error(code, span, message).with_help(help);
    d.file = Some(file.to_string());
    d
}

/// The recipes with every `command` taken out (blanked to spaces, so the
/// rest keeps its lines and columns), the commands, and what is wrong
/// with how they are written (L1240).
pub fn extract(recipes: &[Recipe]) -> (Vec<Recipe>, Vec<Command>, Vec<Diagnostic>) {
    let mut out = Vec::new();
    let mut commands = Vec::new();
    let mut diags = Vec::new();
    for r in recipes {
        let (source, mut found, mut d) = extract_one(&r.source, &r.file);
        out.push(Recipe {
            file: r.file.clone(),
            source,
        });
        commands.append(&mut found);
        diags.append(&mut d);
    }
    (out, commands, diags)
}

/// A recipe's text with its commands blanked, for readers that want only
/// its types.
pub fn blank(source: &str) -> String {
    extract_one(source, "").0
}

fn extract_one(source: &str, file: &str) -> (String, Vec<Command>, Vec<Diagnostic>) {
    if !source.contains("command") {
        return (source.to_string(), Vec::new(), Vec::new());
    }
    let mut lex_diags = Vec::new();
    let tokens = crate::lexer::lex_declarations(source, &mut lex_diags, &mut Vec::new());
    let mut commands = Vec::new();
    let mut diags = Vec::new();
    let mut blanks: Vec<(Span, Span)> = Vec::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < tokens.len() {
        match &tokens[i].tok {
            Tok::LBrace => depth += 1,
            Tok::RBrace => depth -= 1,
            // A declaration starts the recipe or follows another's end,
            // so `record command {` is a record.
            Tok::Ident(w)
                if depth == 0
                    && w == "command"
                    && (i == 0 || matches!(tokens[i - 1].tok, Tok::RBrace | Tok::Semi))
                    && matches!(tokens.get(i + 1).map(|t| &t.tok), Some(Tok::Ident(_))) =>
            {
                let start = tokens[i].span;
                let mut p = Reader {
                    tokens: &tokens,
                    at: i + 1,
                    file,
                    diags: Vec::new(),
                };
                let mut parsed = p.command(start);
                if let Some(c) = &mut parsed {
                    c.broken = !p.diags.is_empty();
                }
                let end = p.at.min(tokens.len() - 1);
                let last = if end > i { tokens[end - 1].span } else { start };
                blanks.push((start, last));
                diags.append(&mut p.diags);
                if let Some(c) = parsed {
                    commands.push(c);
                }
                i = end;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    // A text the lexer refuses inside a command (`"\0"`, an escape it
    // doesn't read) is reported here, since the command's text is blanked
    // before the recipe is read (LN-2151).
    for mut d in lex_diags {
        let inside = blanks
            .iter()
            .any(|(from, to)| d.span.line >= from.line && d.span.line <= to.end_line.max(to.line));
        if inside {
            d.file = Some(file.to_string());
            diags.push(d);
        }
    }
    (blank_spans(source, &blanks), commands, diags)
}

/// `source` with each run from a span's start to another's end blanked,
/// line ends kept.
fn blank_spans(source: &str, runs: &[(Span, Span)]) -> String {
    let mut lines: Vec<Vec<u8>> = source.split('\n').map(|l| l.as_bytes().to_vec()).collect();
    for (from, to) in runs {
        let (l0, c0) = (from.line as usize, from.col as usize);
        let (l1, c1) = (to.end_line.max(to.line) as usize, to.end_col as usize);
        for (n, line) in lines.iter_mut().enumerate() {
            let ln = n + 1;
            if ln < l0 || ln > l1 {
                continue;
            }
            let a = if ln == l0 { c0.saturating_sub(1) } else { 0 };
            let b = if ln == l1 {
                c1.saturating_sub(1).min(line.len())
            } else {
                line.len()
            };
            for byte in line.iter_mut().take(b).skip(a) {
                if *byte != b'\r' {
                    *byte = b' ';
                }
            }
        }
    }
    let joined: Vec<String> = lines
        .into_iter()
        .map(|l| String::from_utf8(l).unwrap_or_default())
        .collect();
    joined.join("\n")
}

/// Reads one command declaration from its tokens.
struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    file: &'a str,
    diags: Vec<Diagnostic>,
}

const OPTIONS_HELP: &str = "`options anywhere;` (the default) reads options anywhere before `--`, as GNU's `getopt_long` does; `options before operands;` stops at the first positional word, as GNU's `tr` does; `options none;` reads no options, `--help` included, as GNU's `echo` does (LN-2121, LN-2124)";

const UNSUPPORTED_HELP: &str = "`unsupported { short \"-z\"; long \"--zero-terminated\"; }` names GNU options that aren't built yet: the command knows the names, so a prefix is ambiguous as in GNU, and each is refused with \"option -z is not supported yet\" (LN-2123)";

const SYNTAX_HELP: &str = "a command is `command name {`, then its clauses, each on its own line: `summary \"...\";`, `usage_status MEMBER__STATUS;`, `notes { \"...\"; }`, and its fields, `option name__unit { ... }` and `positional name__unit { ... }`, then `}` (LN-198)";

impl Reader<'_> {
    fn peek(&self) -> &Tok {
        self.tokens
            .get(self.at)
            .map(|t| &t.tok)
            .unwrap_or(&Tok::Eof)
    }

    fn span(&self) -> Span {
        self.tokens
            .get(self.at)
            .or(self.tokens.last())
            .map(|t| t.span)
            .unwrap_or_default()
    }

    fn bump(&mut self) -> Token {
        let t = self.tokens.get(self.at).cloned().unwrap_or(Token {
            tok: Tok::Eof,
            span: self.span(),
        });
        if self.at < self.tokens.len() {
            self.at += 1;
        }
        t
    }

    fn fail(&mut self, message: String) {
        let span = self.span();
        self.diags
            .push(err("L1240", span, self.file, message, SYNTAX_HELP.into()));
    }

    fn expect(&mut self, want: &Tok, what: &str) -> bool {
        if self.peek() == want {
            self.bump();
            true
        } else {
            let found = self.peek().describe();
            self.fail(format!("expected {what} in a command, found {found}"));
            false
        }
    }

    fn name(&mut self, what: &str) -> Option<Name> {
        match self.peek().clone() {
            Tok::Ident(text) => {
                let span = self.bump().span;
                Some(Name {
                    norm: text.to_ascii_lowercase(),
                    text,
                    span,
                    id: NodeId::NONE,
                })
            }
            other => {
                self.fail(format!(
                    "expected {what} in a command, found {}",
                    other.describe()
                ));
                None
            }
        }
    }

    fn text(&mut self) -> Option<(String, Span)> {
        match self.peek().clone() {
            Tok::Str(s) => {
                let span = self.bump().span;
                Some((s, span))
            }
            Tok::Holes(_) => {
                self.fail("a command's text has no holes: write a brace twice, `{{`".into());
                self.bump();
                None
            }
            other => {
                self.fail(format!(
                    "expected a text in quotes in a command, found {}",
                    other.describe()
                ));
                None
            }
        }
    }

    /// Skips to just past the next `;` or the `}` closing the block at
    /// this depth, after an error.
    fn recover(&mut self) {
        let mut depth = 0;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Semi if depth == 0 => {
                    self.bump();
                    return;
                }
                Tok::LBrace => depth += 1,
                Tok::RBrace => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        return;
                    }
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn command(&mut self, span: Span) -> Option<Command> {
        let name = self.name("the command's name")?;
        if !self.expect(&Tok::LBrace, "`{` after the command's name") {
            self.recover();
            return None;
        }
        let mut c = Command {
            name,
            file: self.file.to_string(),
            span,
            summary: Vec::new(),
            usage_status: None,
            notes: Vec::new(),
            fields: Vec::new(),
            options: Options::Anywhere,
            unsupported: Vec::new(),
            close: span,
            broken: false,
        };
        let mut options_at: Option<Span> = None;
        loop {
            match self.peek().clone() {
                Tok::RBrace => {
                    c.close = self.bump().span;
                    return Some(c);
                }
                Tok::Eof => {
                    self.fail(format!("the command `{}` has no closing `}}`", c.name.text));
                    return Some(c);
                }
                Tok::Ident(w) => {
                    let word = w.to_ascii_lowercase();
                    match word.as_str() {
                        "summary" => {
                            self.bump();
                            if let Some((s, _)) = self.text() {
                                c.summary.push(s);
                            }
                            if !self.expect(&Tok::Semi, "`;`") {
                                self.recover();
                            }
                        }
                        "usage_status" => {
                            self.bump();
                            let at = self.span();
                            if let Some(n) = self.name("a status member") {
                                if c.usage_status.is_some() {
                                    self.diags.push(err(
                                        "L1240",
                                        at,
                                        self.file,
                                        "a command has one `usage_status`".into(),
                                        SYNTAX_HELP.into(),
                                    ));
                                }
                                c.usage_status = Some(n);
                            }
                            if !self.expect(&Tok::Semi, "`;`") {
                                self.recover();
                            }
                        }
                        "notes" => {
                            self.bump();
                            if !self.expect(&Tok::LBrace, "`{` after `notes`") {
                                self.recover();
                                continue;
                            }
                            while !matches!(self.peek(), Tok::RBrace | Tok::Eof) {
                                match self.text() {
                                    Some((s, _)) => c.notes.push(s),
                                    None => {
                                        self.recover();
                                        continue;
                                    }
                                }
                                if !self.expect(&Tok::Semi, "`;` after a line of notes") {
                                    self.recover();
                                }
                            }
                            self.expect(&Tok::RBrace, "`}`");
                        }
                        "options" => {
                            let at = self.bump().span;
                            let mut words = Vec::new();
                            while let Tok::Ident(w) = self.peek().clone() {
                                self.bump();
                                words.push(w.to_ascii_lowercase());
                            }
                            let mode = match words.join(" ").as_str() {
                                "anywhere" => Some(Options::Anywhere),
                                "before operands" => Some(Options::BeforeOperands),
                                "none" => Some(Options::None),
                                _ => None,
                            };
                            match mode {
                                Some(m) => {
                                    if options_at.is_some() {
                                        self.diags.push(err(
                                            "L1247",
                                            at,
                                            self.file,
                                            "a command has one `options` clause".into(),
                                            OPTIONS_HELP.into(),
                                        ));
                                    }
                                    options_at = Some(at);
                                    c.options = m;
                                }
                                None => self.diags.push(err(
                                    "L1247",
                                    at,
                                    self.file,
                                    format!(
                                        "`options {}` says nothing a command knows",
                                        words.join(" ")
                                    ),
                                    OPTIONS_HELP.into(),
                                )),
                            }
                            if !self.expect(&Tok::Semi, "`;`") {
                                self.recover();
                            }
                        }
                        "unsupported" => {
                            let at = self.bump().span;
                            if !self.expect(&Tok::LBrace, "`{` after `unsupported`") {
                                self.recover();
                                continue;
                            }
                            let mut names = Names::default();
                            loop {
                                match self.peek().clone() {
                                    Tok::RBrace => {
                                        self.bump();
                                        break;
                                    }
                                    Tok::Eof => break,
                                    Tok::Ident(w) => {
                                        let word = w.to_ascii_lowercase();
                                        if word == "help" || !self.names_clause(&word, &mut names) {
                                            self.diags.push(err(
                                                "L1248",
                                                self.span(),
                                                self.file,
                                                format!("`{w}` is not a clause of `unsupported`: it lists names, `short` and `long`"),
                                                UNSUPPORTED_HELP.into(),
                                            ));
                                            self.bump();
                                            self.recover();
                                        }
                                    }
                                    other => {
                                        self.fail(format!(
                                            "expected `short` or `long`, found {}",
                                            other.describe()
                                        ));
                                        self.bump();
                                        self.recover();
                                    }
                                }
                            }
                            c.unsupported.push((names, at));
                        }
                        "option" | "positional" => {
                            self.bump();
                            if let Some(f) = self.field(word == "positional") {
                                c.fields.push(f);
                            }
                        }
                        _ => {
                            self.fail(format!("`{w}` is not a clause of a command"));
                            self.bump();
                            self.recover();
                        }
                    }
                }
                other => {
                    self.fail(format!(
                        "expected a clause of a command, found {}",
                        other.describe()
                    ));
                    self.bump();
                    self.recover();
                }
            }
        }
    }

    fn field(&mut self, positional: bool) -> Option<Field> {
        let start = self.at;
        let name = self.name("a field's name, `lines__count_i`")?;
        // Its sizes and range, as a record's field line has them.
        while !matches!(
            self.peek(),
            Tok::LBrace | Tok::Eof | Tok::Semi | Tok::RBrace
        ) {
            self.bump();
        }
        let head = self.tokens[start..self.at].to_vec();
        if !self.expect(&Tok::LBrace, "`{` after the field") {
            self.recover();
            return None;
        }
        let mut f = Field {
            positional,
            span: name.span,
            name,
            head,
            names: Names::default(),
            placeholder: None,
            invalid: None,
            obsolete: None,
            default: None,
            members: Vec::new(),
            hidden: None,
            missing: None,
            bare: None,
            adds: Vec::new(),
            chooses: None,
            conflict: None,
        };
        loop {
            match self.peek().clone() {
                Tok::RBrace => {
                    self.bump();
                    return Some(f);
                }
                Tok::Eof => {
                    self.fail(format!("the field `{}` has no closing `}}`", f.name.text));
                    return Some(f);
                }
                Tok::Ident(w) if w.contains("__") && w.chars().all(|c| !c.is_ascii_lowercase()) => {
                    // A member of a choice option, with its own names.
                    let name = self.name("a member")?;
                    if !self.expect(&Tok::LBrace, "`{` after the member") {
                        self.recover();
                        continue;
                    }
                    let mut names = Names::default();
                    let mut values = Vec::new();
                    let mut placeholder = None;
                    loop {
                        match self.peek().clone() {
                            Tok::RBrace => {
                                self.bump();
                                break;
                            }
                            Tok::Eof => break,
                            Tok::Ident(w) if w.eq_ignore_ascii_case("placeholder") => {
                                self.bump();
                                if let Some((p, _)) = self.text() {
                                    placeholder = Some(p);
                                }
                                if !self.expect(&Tok::Semi, "`;`") {
                                    self.recover();
                                }
                            }
                            Tok::Ident(w) if w.eq_ignore_ascii_case("value") => {
                                self.bump();
                                if let Some(v) = self.text() {
                                    values.push(v);
                                }
                                if !self.expect(&Tok::Semi, "`;`") {
                                    self.recover();
                                }
                            }
                            Tok::Ident(w) => {
                                let word = w.to_ascii_lowercase();
                                if !self.names_clause(&word, &mut names) {
                                    self.fail(format!(
                                        "`{w}` is not a clause of a choice member in a command: a member has `short`, `long`, `value`, and `help`"
                                    ));
                                    self.bump();
                                    self.recover();
                                }
                            }
                            other => {
                                self.fail(format!(
                                    "expected `short`, `long`, `value`, or `help`, found {}",
                                    other.describe()
                                ));
                                self.bump();
                                self.recover();
                            }
                        }
                    }
                    f.members.push(Member {
                        name,
                        names,
                        values,
                        placeholder,
                    });
                }
                Tok::Ident(w) => {
                    let word = w.to_ascii_lowercase();
                    if self.names_clause(&word, &mut f.names) {
                        continue;
                    }
                    match word.as_str() {
                        "placeholder" | "invalid" | "obsolete" | "missing" | "conflict" => {
                            self.bump();
                            if let Some((s, span)) = self.text() {
                                match word.as_str() {
                                    "placeholder" => f.placeholder = Some(s),
                                    "invalid" => f.invalid = Some(s),
                                    "missing" => f.missing = Some((s, span)),
                                    "conflict" => f.conflict = Some((s, span)),
                                    _ => f.obsolete = Some(span),
                                }
                            }
                            if !self.expect(&Tok::Semi, "`;`") {
                                self.recover();
                            }
                        }
                        "hidden" => {
                            f.hidden = Some(self.bump().span);
                            if !self.expect(&Tok::Semi, "`;` after `hidden`") {
                                self.recover();
                            }
                        }
                        "default" => {
                            self.bump();
                            f.default = self.default_value();
                            if !self.expect(&Tok::Semi, "`;` after the default") {
                                self.recover();
                            }
                        }
                        "bare" => {
                            self.bump();
                            f.bare = self.default_value();
                            if !self.expect(&Tok::Semi, "`;` after `bare`'s value") {
                                self.recover();
                            }
                        }
                        "chooses" => {
                            let at = self.bump().span;
                            if f.chooses.is_some() {
                                self.diags.push(err(
                                    "L1255",
                                    at,
                                    self.file,
                                    format!("`{}` chooses twice", f.name.text),
                                    CHOOSES_HELP.into(),
                                ));
                            }
                            f.chooses = self.name("a member of a choice field");
                            if !self.expect(&Tok::Semi, "`;` after the member") {
                                self.recover();
                            }
                        }
                        "adds" => {
                            self.bump();
                            let Some((word, span)) = self.text() else {
                                self.recover();
                                continue;
                            };
                            if !self.expect(&Tok::LBrace, "`{` after the word `adds` adds") {
                                self.recover();
                                continue;
                            }
                            let mut names = Names::default();
                            loop {
                                match self.peek().clone() {
                                    Tok::RBrace => {
                                        self.bump();
                                        break;
                                    }
                                    Tok::Eof => break,
                                    Tok::Ident(w) => {
                                        let word = w.to_ascii_lowercase();
                                        if !self.names_clause(&word, &mut names) {
                                            self.fail(format!(
                                                "`{w}` is not a clause of `adds`: it has `short`, `long`, and `help`"
                                            ));
                                            self.bump();
                                            self.recover();
                                        }
                                    }
                                    other => {
                                        self.fail(format!(
                                            "expected `short`, `long`, or `help`, found {}",
                                            other.describe()
                                        ));
                                        self.bump();
                                        self.recover();
                                    }
                                }
                            }
                            f.adds.push(Adds { word, span, names });
                        }
                        _ => {
                            self.fail(format!("`{w}` is not a clause of a command's field"));
                            self.bump();
                            self.recover();
                        }
                    }
                }
                other => {
                    self.fail(format!(
                        "expected a clause of a command's field, found {}",
                        other.describe()
                    ));
                    self.bump();
                    self.recover();
                }
            }
        }
    }

    /// `short`, `long`, or `help`, into `names`; false (nothing read) for
    /// another word.
    fn names_clause(&mut self, word: &str, names: &mut Names) -> bool {
        if !matches!(word, "short" | "long" | "help") {
            return false;
        }
        self.bump();
        if let Some((s, span)) = self.text() {
            match word {
                "short" => {
                    let mut chars = s.chars();
                    match (chars.next(), chars.next(), chars.next()) {
                        (Some('-'), Some(c), None) if c.is_ascii_alphanumeric() => {
                            names.shorts.push((c, span))
                        }
                        _ => self.diags.push(err(
                            "L1242",
                            span,
                            self.file,
                            format!(
                                "`\"{s}\"` is not a short option: a dash and one letter or digit"
                            ),
                            "write `short \"-n\";`".into(),
                        )),
                    }
                }
                "long" => {
                    let good = s
                        .strip_prefix("--")
                        .filter(|n| {
                            !n.is_empty()
                                && n.bytes().all(|b| {
                                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
                                })
                                && !n.starts_with('-')
                        })
                        .map(str::to_string);
                    match good {
                        Some(n) => names.longs.push((n, span)),
                        None => self.diags.push(err(
                            "L1242",
                            span,
                            self.file,
                            format!("`\"{s}\"` is not a long option: two dashes, then lower-case letters, digits, and dashes"),
                            "write `long \"--lines\";`".into(),
                        )),
                    }
                }
                _ => names.help = Some(s),
            }
        }
        if !self.expect(&Tok::Semi, "`;`") {
            self.recover();
        }
        true
    }

    fn default_value(&mut self) -> Option<Default> {
        let span = self.span();
        match self.peek().clone() {
            Tok::Minus => {
                self.bump();
                match self.peek().clone() {
                    Tok::Int(n) => {
                        let s = self.bump().span;
                        number(&n.digits).map(|v| Default::Number(-v, span.to(s)))
                    }
                    other => {
                        self.fail(format!(
                            "expected a number after `-`, found {}",
                            other.describe()
                        ));
                        None
                    }
                }
            }
            Tok::Int(n) => {
                self.bump();
                number(&n.digits).map(|v| Default::Number(v, span))
            }
            Tok::Str(s) => {
                self.bump();
                Some(Default::Text(s, span))
            }
            Tok::Ident(_) => self.name("a member").map(Default::Member),
            other => {
                self.fail(format!(
                    "expected a default (a number, a member, or a text), found {}",
                    other.describe()
                ));
                None
            }
        }
    }
}

/// A whole number's digits, without `_`.
fn number(digits: &str) -> Option<i128> {
    digits.replace('_', "").parse().ok()
}

/// The value of a whole-number literal expression, if it is one.
fn literal(e: &crate::ast::Expr) -> Option<i128> {
    match &e.kind {
        crate::ast::ExprKind::Int(n) => number(&n.digits),
        crate::ast::ExprKind::Unary {
            op: crate::ast::UnOp::Neg,
            operand,
        } => literal(operand).map(|v| -v),
        _ => None,
    }
}

/// A record that holds a word: a byte array and how many of its bytes are
/// used, `record file_name { bytes__byte[4_096__count_i]; size__count_i
/// range 0 .. 4_096__count_i; }`.
#[derive(Debug, Clone)]
pub struct WordRecord {
    pub record: String,
    pub bytes: String,
    pub size: String,
    pub capacity: i128,
}

/// A record that holds repeated words: an array of word records and how
/// many are used, `record file_names { names__file_name[1_024__count_i];
/// count__count_i range 0 .. 1_024__count_i; }`.
#[derive(Debug, Clone)]
pub struct ListRecord {
    pub record: String,
    pub items: String,
    pub count: String,
    pub capacity: i128,
    pub word: WordRecord,
}

/// What a field holds, from its name's unit.
#[derive(Debug, Clone)]
pub enum Kind {
    Flag,
    /// A choice, and its members in order.
    Choice(String, Vec<String>),
    /// A whole number: its unit (`count_i`), its declared range, and
    /// whether it is nullable.
    Whole {
        unit: String,
        low: i128,
        high: i128,
        nullable: bool,
    },
    Word(WordRecord, bool),
    Words(ListRecord),
    /// Repeated whole numbers: a record of an array of numbers, each with
    /// its range, and how many are used.
    Numbers(NumberList),
    /// A character (`__character`): a word of one ASCII byte; and whether
    /// it is nullable.
    Character(bool),
    /// An outcome whose members each give one word: each member is an
    /// option with a value, and one must be given (LN-2146).
    Outcome {
        name: String,
        /// Each member, and the word record of its one payload.
        members: Vec<(String, WordRecord)>,
    },
    /// A named text type (`type label is text[64__count_i];`): a word of ASCII
    /// bytes no longer than its capacity; and whether it is nullable.
    Text {
        name: String,
        capacity: i128,
        nullable: bool,
    },
}

/// A record that holds repeated whole numbers: `record tab_stops {
/// stops__count_i[64__count_i] range 1__count_i .. 999__count_i;
/// count__count_i range 0 .. 64__count_i; }`.
#[derive(Debug, Clone)]
pub struct NumberList {
    pub record: String,
    pub items: String,
    pub count: String,
    pub capacity: i128,
    pub unit: String,
    pub low: i128,
    pub high: i128,
}

impl Kind {
    /// Whether an option of this kind takes a value.
    pub fn takes_value(&self) -> bool {
        !matches!(self, Kind::Flag | Kind::Choice(..) | Kind::Outcome { .. })
    }

    /// Whether the field may be null.
    pub fn nullable(&self) -> bool {
        match self {
            Kind::Whole { nullable, .. } | Kind::Text { nullable, .. } => *nullable,
            Kind::Word(_, nullable) | Kind::Character(nullable) => *nullable,
            _ => false,
        }
    }

    /// Whether the field holds one value read from a word (not a flag, a
    /// choice, or a list).
    pub fn single(&self) -> bool {
        matches!(
            self,
            Kind::Whole { .. } | Kind::Word(..) | Kind::Character(_) | Kind::Text { .. }
        )
    }
}

/// The two fields of a record, if it is an array and how many of it are
/// used: the array's field, its item's unit, its size, and the count's
/// field.
fn filled_array(r: &RecordDecl) -> Option<(&FieldDecl, String, i128, &FieldDecl)> {
    let [items, count] = r.fields.as_slice() else {
        return None;
    };
    let [size] = items.dims.as_slice() else {
        return None;
    };
    let size = literal(size)?;
    let item_unit = crate::names::unit(&items.name.norm)?.to_string();
    if crate::names::unit(&count.name.norm) != Some("count_i") {
        return None;
    }
    let Some(RangeSpec::Bounds { low, high, .. }) = &count.range else {
        return None;
    };
    if literal(low)? != 0 || literal(high)? != size || !count.dims.is_empty() {
        return None;
    }
    Some((items, item_unit, size, count))
}

fn word_record(items: &[Item], unit: &str) -> Option<WordRecord> {
    let r = records(items).find(|r| r.name.norm == unit)?;
    let (bytes, item, capacity, size) = filled_array(r)?;
    (item == "byte").then(|| WordRecord {
        record: r.name.norm.clone(),
        bytes: bytes.name.text.clone(),
        size: size.name.text.clone(),
        capacity,
    })
}

fn list_record(items: &[Item], unit: &str) -> Option<ListRecord> {
    let r = records(items).find(|r| r.name.norm == unit)?;
    let (list, item, capacity, count) = filled_array(r)?;
    let word = word_record(items, &item)?;
    Some(ListRecord {
        record: r.name.norm.clone(),
        items: list.name.text.clone(),
        count: count.name.text.clone(),
        capacity,
        word,
    })
}

fn number_list(items: &[Item], unit: &str) -> Option<NumberList> {
    let r = records(items).find(|r| r.name.norm == unit)?;
    let (list, item, capacity, count) = filled_array(r)?;
    if crate::names::letter(&item) != Some('i') || crate::names::collection(&item).is_some() {
        return None;
    }
    let Some(RangeSpec::Bounds { low, high, .. }) = &list.range else {
        return None;
    };
    Some(NumberList {
        record: r.name.norm.clone(),
        items: list.name.text.clone(),
        count: count.name.text.clone(),
        capacity,
        unit: item,
        low: literal(low)?,
        high: literal(high)?,
    })
}

fn records(items: &[Item]) -> impl Iterator<Item = &RecordDecl> {
    items.iter().filter_map(|i| match i {
        Item::Record(r) => Some(r),
        _ => None,
    })
}

/// The range in a field's line, `range LOW .. HIGH`, if its bounds are
/// whole numbers.
fn head_range(head: &[Token]) -> Option<(i128, i128)> {
    let at = head.iter().position(|t| t.tok == Tok::Keyword(Kw::Range))?;
    let mut nums = Vec::new();
    let mut negative = false;
    for t in &head[at + 1..] {
        match &t.tok {
            Tok::Minus => negative = true,
            Tok::Int(n) => {
                let v = number(&n.digits)?;
                nums.push(if negative { -v } else { v });
                negative = false;
            }
            Tok::DotDot => {}
            _ => return None,
        }
    }
    match nums.as_slice() {
        [low, high] => Some((*low, *high)),
        _ => None,
    }
}

/// The largest magnitude a whole-number field may have: the parser reads
/// 18 digits.
pub const NUMBER_LIMIT: i128 = 999_999_999_999_999_999;

/// A field's kind, or why a command can't fill it (L1241): none when the
/// record's own check says why (a whole number with no range, L0720).
fn kind_of(f: &Field, items: &[Item], file: &str) -> Result<Kind, Option<Diagnostic>> {
    let unit = crate::names::unit(&f.name.norm).unwrap_or("");
    let nullable = unit.ends_with("_n");
    let base = crate::names::strip_nullable(unit);
    let refuse = |why: String| {
        Some(err(
            "L1241",
            f.name.span,
            file,
            format!("a command can't fill `{}`: {why}", f.name.text),
            "a command's field is a flag (`__flag`), a choice, an outcome whose members each give a word, a whole number with a range (`__count_i range 0 .. 9__count_i`), a character (`__character`), a named text type (`type label is text[64__count_i];`), a word (a record of a byte array and its size), words (a record of an array of words and their count), or numbers (a record of an array of whole numbers with a range, and their count) (LN-198, LN-1852)".into(),
        ))
    };
    if base == "flag" && !nullable {
        return Ok(Kind::Flag);
    }
    if let Some(c) = items.iter().find_map(|i| match i {
        Item::Choice(c) if c.name.norm == base => Some(c),
        _ => None,
    }) {
        if nullable {
            return Err(refuse("a choice option has a default, not null".into()));
        }
        return Ok(Kind::Choice(
            c.name.text.clone(),
            c.members.iter().map(|m| m.text.clone()).collect(),
        ));
    }
    if let Some(o) = items.iter().find_map(|i| match i {
        Item::Outcome(o) if o.name.norm == base => Some(o),
        _ => None,
    }) {
        if nullable {
            return Err(refuse(
                "an outcome option is never null: one of its options must be given (`missing`)"
                    .into(),
            ));
        }
        let mut members = Vec::new();
        for m in &o.members {
            let word = match m.payloads.as_slice() {
                [p] => crate::names::unit(&p.name.norm).and_then(|u| word_record(items, u)),
                _ => None,
            };
            let Some(word) = word else {
                return Err(refuse(format!(
                    "each member of an outcome option gives one word (a record of a byte array and its size), and `{}` doesn't",
                    m.name.text
                )));
            };
            members.push((m.name.text.clone(), word));
        }
        return Ok(Kind::Outcome {
            name: o.name.text.clone(),
            members,
        });
    }
    if crate::names::letter(base) == Some('i') && crate::names::collection(base).is_none() {
        if !f.head.iter().any(|t| t.tok == Tok::Keyword(Kw::Range)) {
            return Err(None);
        }
        let Some((low, high)) = head_range(&f.head) else {
            return Err(refuse(
                "a whole number declares its range, with numbers: `range 0 .. 99__count_i`".into(),
            ));
        };
        if low < -NUMBER_LIMIT || high > NUMBER_LIMIT {
            return Err(refuse(format!(
                "its range goes beyond 18 digits, which the command line's numbers don't (at most {NUMBER_LIMIT})"
            )));
        }
        return Ok(Kind::Whole {
            unit: base.to_string(),
            low,
            high,
            nullable,
        });
    }
    if base == "character" {
        return Ok(Kind::Character(nullable));
    }
    if let Some(t) = items.iter().find_map(|i| match i {
        Item::TextType(t) if t.name.norm == base => Some(t),
        _ => None,
    }) {
        let Some(capacity) = literal(&t.size) else {
            return Err(refuse(format!(
                "the capacity of the text type `{}` is not written as a number",
                t.name.text
            )));
        };
        return Ok(Kind::Text {
            name: t.name.text.clone(),
            capacity,
            nullable,
        });
    }
    if let Some(w) = word_record(items, base) {
        return Ok(Kind::Word(w, nullable));
    }
    if let Some(l) = number_list(items, base) {
        if nullable {
            return Err(refuse(
                "repeated numbers are never null: none is a count of 0".into(),
            ));
        }
        if l.low < -NUMBER_LIMIT || l.high > NUMBER_LIMIT {
            return Err(refuse(format!(
                "its numbers' range goes beyond 18 digits, which the command line's numbers don't (at most {NUMBER_LIMIT})"
            )));
        }
        return Ok(Kind::Numbers(l));
    }
    if let Some(l) = list_record(items, base) {
        if nullable {
            return Err(refuse(
                "repeated words are never null: none is a count of 0".into(),
            ));
        }
        return Ok(Kind::Words(l));
    }
    if records(items).any(|r| r.name.norm == base) {
        return Err(refuse(format!(
            "the record `{base}` is not a word (a `__byte` array and a `__count_i` field ranging from 0 to its size), repeated words (an array of words and a `__count_i` field ranging from 0 to its size), or repeated numbers (an array of whole numbers with a range, and the same count)"
        )));
    }
    Err(refuse(format!(
        "its type `{unit}` is not one a command fills"
    )))
}

/// A command, checked against the program's types: each field's kind.
#[derive(Debug, Clone)]
pub struct Checked {
    pub command: Command,
    pub kinds: Vec<Kind>,
}

/// L1241 to L1244: each field's kind, its names, its default, and the
/// positional fields' order.
fn check_command(c: &Command, items: &[Item], diags: &mut Vec<Diagnostic>) -> Option<Checked> {
    let file = c.file.as_str();
    let before = diags.len();
    let mut kinds = Vec::new();
    let mut shorts: Vec<(char, Span)> = Vec::new();
    let mut longs: Vec<(String, Span)> = Vec::new();
    let mut obsolete = 0;
    let mut lists = 0;
    let mut names_of = |names: &Names, diags: &mut Vec<Diagnostic>| {
        for (s, span) in &names.shorts {
            if shorts.iter().any(|(t, _)| t == s) {
                diags.push(err(
                    "L1242",
                    *span,
                    file,
                    format!("two options of `{}` are `-{s}`", c.name.text),
                    "give each option its own letter".into(),
                ));
            }
            shorts.push((*s, *span));
        }
        for (l, span) in &names.longs {
            if l == "help" || l == "version" {
                diags.push(err(
                    "L1242",
                    *span,
                    file,
                    format!("`--{l}` is written by the command itself"),
                    "every command with options has `--help` and `--version`, from its declaration and the bakery (LN-243): name this option otherwise".into(),
                ));
            } else if longs.iter().any(|(m, _)| m == l) {
                diags.push(err(
                    "L1242",
                    *span,
                    file,
                    format!("two options of `{}` are `--{l}`", c.name.text),
                    "give each option its own long name".into(),
                ));
            }
            longs.push((l.clone(), *span));
        }
    };
    for f in &c.fields {
        let kind = match kind_of(f, items, file) {
            Ok(k) => k,
            Err(d) => {
                diags.extend(d);
                continue;
            }
        };
        let named = !f.names.shorts.is_empty() || !f.names.longs.is_empty();
        if f.positional {
            if named || !f.members.is_empty() || f.obsolete.is_some() || !f.adds.is_empty() {
                diags.push(err(
                    "L1242",
                    f.span,
                    file,
                    format!("the positional field `{}` has option names", f.name.text),
                    "a positional field is filled by position: it has `placeholder`, `default`, `invalid`, and `help`, and no `short`, `long`, `obsolete`, `adds`, or members".into(),
                ));
            }
            if matches!(kind, Kind::Flag | Kind::Choice(..) | Kind::Outcome { .. }) {
                diags.push(err(
                    "L1241",
                    f.span,
                    file,
                    format!(
                        "the positional field `{}` is a flag or a choice, which only options are",
                        f.name.text
                    ),
                    "make it an `option`, or a word the program reads".into(),
                ));
            }
            if matches!(kind, Kind::Words(_) | Kind::Numbers(_)) {
                lists += 1;
                if lists == 2 {
                    diags.push(err(
                        "L1244",
                        f.span,
                        file,
                        format!("`{}` is a second positional field of repeated words", f.name.text),
                        "only one positional field takes the words left over; the others take one word each".into(),
                    ));
                }
            }
        } else {
            match &kind {
                Kind::Choice(choice, members) => {
                    let valued = f.members.iter().any(|m| !m.values.is_empty());
                    if named && !valued {
                        diags.push(err(
                            "L1253",
                            f.span,
                            file,
                            format!("the choice option `{}` has names of its own, and no member has a `value`", f.name.text),
                            VALUE_HELP.into(),
                        ));
                    }
                    if valued && !named && !c.broken {
                        diags.push(err(
                            "L1253",
                            f.span,
                            file,
                            format!(
                                "members of `{}` have values, and no option takes them",
                                f.name.text
                            ),
                            VALUE_HELP.into(),
                        ));
                    }
                    let mut words: Vec<&str> = Vec::new();
                    for m in &f.members {
                        for (v, span) in &m.values {
                            let why = if v.is_empty() {
                                Some("a value is a word, not empty".to_string())
                            } else if !v.bytes().all(|b| b.is_ascii_graphic()) {
                                Some(
                                    "a value is ASCII letters, digits, and signs, with no blanks"
                                        .to_string(),
                                )
                            } else if words.contains(&v.as_str()) {
                                Some(format!("`{v}` is the value of two members"))
                            } else {
                                None
                            };
                            if let Some(why) = why {
                                diags.push(err(
                                    "L1253",
                                    *span,
                                    file,
                                    format!(
                                        "the value \"{v}\" of `{}` doesn't read: {why}",
                                        m.name.text
                                    ),
                                    VALUE_HELP.into(),
                                ));
                            }
                            words.push(v);
                        }
                    }
                    let chosen_by_another = c.fields.iter().any(|g| {
                        g.chooses.as_ref().is_some_and(|m| {
                            members.iter().any(|x| x.eq_ignore_ascii_case(&m.text))
                        })
                    });
                    if f.members.is_empty() && !named && !chosen_by_another {
                        diags.push(err(
                            "L1242",
                            f.span,
                            file,
                            format!("no option chooses a member of `{}`", f.name.text),
                            "list the members options choose, each with its names: `NEVER__HEADER_MODE { short \"-q\"; }`".into(),
                        ));
                    }
                    for m in &f.members {
                        if !members.iter().any(|x| x.eq_ignore_ascii_case(&m.name.text)) {
                            diags.push(err(
                                "L1242",
                                m.name.span,
                                file,
                                format!("`{}` is not a member of `{choice}`", m.name.text),
                                format!("its members are {}", members.join(", ")),
                            ));
                        }
                        if m.names.shorts.is_empty()
                            && m.names.longs.is_empty()
                            && m.values.is_empty()
                        {
                            diags.push(err(
                                "L1242",
                                m.name.span,
                                file,
                                format!("no option chooses `{}`", m.name.text),
                                "give it `short \"-x\";`, `long \"--name\";`, or a `value \"word\";` of the option's own".into(),
                            ));
                        }
                        names_of(&m.names, diags);
                    }
                    names_of(&f.names, diags);
                }
                Kind::Outcome { name, members } => {
                    if named {
                        diags.push(err(
                            "L1242",
                            f.span,
                            file,
                            format!("the outcome option `{}` has names of its own", f.name.text),
                            "each member is an option with a value, and names it: `BYTES__CUT_SELECTION { short \"-b\"; }`".into(),
                        ));
                    }
                    if f.members.is_empty() {
                        diags.push(err(
                            "L1242",
                            f.span,
                            file,
                            format!("no option gives a member of `{}`", f.name.text),
                            "list the members, each with its names: `BYTES__CUT_SELECTION { short \"-b\"; long \"--bytes\"; }`".into(),
                        ));
                    }
                    for m in &f.members {
                        if !members
                            .iter()
                            .any(|(x, _)| x.eq_ignore_ascii_case(&m.name.text))
                        {
                            diags.push(err(
                                "L1242",
                                m.name.span,
                                file,
                                format!("`{}` is not a member of `{name}`", m.name.text),
                                format!(
                                    "its members are {}",
                                    members
                                        .iter()
                                        .map(|(x, _)| x.as_str())
                                        .collect::<Vec<_>>()
                                        .join(", ")
                                ),
                            ));
                        }
                        if m.names.shorts.is_empty() && m.names.longs.is_empty() {
                            diags.push(err(
                                "L1242",
                                m.name.span,
                                file,
                                format!("no option gives `{}`", m.name.text),
                                "give it `short \"-x\";` or `long \"--name\";`".into(),
                            ));
                        }
                        if !m.values.is_empty() {
                            diags.push(err(
                                "L1253",
                                m.name.span,
                                file,
                                format!(
                                    "`{}` is a member of an outcome, which has no `value` words",
                                    m.name.text
                                ),
                                VALUE_HELP.into(),
                            ));
                        }
                        names_of(&m.names, diags);
                    }
                    if f.missing.is_none() && !c.broken {
                        diags.push(err(
                            "L1256",
                            f.span,
                            file,
                            format!("the outcome option `{}` has no `missing`", f.name.text),
                            OUTCOME_HELP.into(),
                        ));
                    }
                }
                _ => {
                    if !f.members.is_empty() {
                        diags.push(err(
                            "L1242",
                            f.span,
                            file,
                            format!("`{}` is not a choice, so it has no members", f.name.text),
                            "members are listed in a choice option".into(),
                        ));
                    }
                    // A clause that didn't read may have been its name. An
                    // option with only `obsolete` is read only as `-5`.
                    if !named && f.obsolete.is_none() && !c.broken {
                        diags.push(err(
                            "L1242",
                            f.span,
                            file,
                            format!("the option `{}` has no name", f.name.text),
                            "give it `short \"-n\";`, `long \"--lines\";`, or both".into(),
                        ));
                    }
                    names_of(&f.names, diags);
                }
            }
            // `adds`: options that add a word of their own to a list.
            for a in &f.adds {
                let why = match &kind {
                    Kind::Words(l) if a.word.len() as i128 > l.word.capacity => Some(format!(
                        "the word is longer than a `{}` holds, {} bytes",
                        l.word.record, l.word.capacity
                    )),
                    Kind::Words(_) if a.names.shorts.is_empty() && a.names.longs.is_empty() => {
                        Some(
                            "no option adds it: give it `short \"-x\";` or `long \"--name\";`"
                                .to_string(),
                        )
                    }
                    Kind::Words(_) => None,
                    _ => Some(format!("`{}` is not a list of words", f.name.text)),
                };
                if let Some(why) = why {
                    diags.push(err(
                        "L1254",
                        a.span,
                        file,
                        format!("`adds \"{}\"` doesn't fit `{}`: {why}", a.word, f.name.text),
                        ADDS_HELP.into(),
                    ));
                }
                names_of(&a.names, diags);
            }
            if let Some(span) = f.obsolete {
                obsolete += 1;
                if !matches!(
                    kind,
                    Kind::Whole { .. } | Kind::Word(..) | Kind::Words(_) | Kind::Numbers(_)
                ) {
                    diags.push(err(
                        "L1243",
                        span,
                        file,
                        format!("`obsolete` is for an option with a number or a word, and `{}` is neither", f.name.text),
                        "`obsolete \"-NUM\";` reads `-5` as this option with 5, as GNU's `head -5` does; on a word or a list of words, `-2,5` gives the word `2,5`, as GNU's `expand -2,5` does".into(),
                    ));
                } else if obsolete == 2 {
                    diags.push(err(
                        "L1243",
                        span,
                        file,
                        "a command has one `obsolete` option".into(),
                        "`-5` can mean only one option".into(),
                    ));
                }
            }
        }
        // The default.
        match (&kind, &f.default) {
            (Kind::Flag, Some(d)) => diags.push(default_err(f, d, file, "a flag is false unless given; it has no default")),
            (Kind::Choice(_, members), Some(Default::Member(m))) => {
                if !members.iter().any(|x| x.eq_ignore_ascii_case(&m.text)) {
                    diags.push(err(
                        "L1243",
                        m.span,
                        file,
                        format!("`{}` is not a member of `{}`'s choice", m.text, f.name.text),
                        format!("its members are {}", members.join(", ")),
                    ));
                }
            }
            (Kind::Choice(..), None) if !f.positional => diags.push(err(
                "L1243",
                f.span,
                file,
                format!("the choice option `{}` has no default", f.name.text),
                "write `default MEMBER;`: the member when no option chooses one".into(),
            )),
            (Kind::Choice(..), Some(d)) => diags.push(default_err(f, d, file, "a choice's default is one of its members")),
            (Kind::Whole { low, high, nullable, .. }, Some(Default::Number(v, span))) => {
                if *nullable {
                    diags.push(default_err(f, &Default::Number(*v, *span), file, "a nullable field is null unless given; it has no default"));
                } else if v < low || v > high {
                    diags.push(err(
                        "L1243",
                        *span,
                        file,
                        format!("the default {v} is outside `{}`'s range, {low} to {high}", f.name.text),
                        "give a default inside the range".into(),
                    ));
                }
            }
            (Kind::Whole { nullable: false, .. }, None) if !f.positional && f.missing.is_none() => diags.push(err(
                "L1243",
                f.span,
                file,
                format!("the option `{}` has no default and isn't nullable", f.name.text),
                "write `default 10__count_i;`, or make it nullable (`__count_i_n`): null when the option isn't given".into(),
            )),
            (Kind::Whole { .. }, Some(d)) => diags.push(default_err(f, d, file, "a whole number's default is a number")),
            (Kind::Word(_, true), Some(d)) => diags.push(default_err(f, d, file, "a nullable field is null unless given; it has no default")),
            (Kind::Word(w, false), Some(Default::Text(s, span)))
            | (Kind::Words(ListRecord { word: w, .. }), Some(Default::Text(s, span))) => {
                if s.len() as i128 > w.capacity {
                    diags.push(err(
                        "L1243",
                        *span,
                        file,
                        format!("the default is longer than a `{}` holds, {} bytes", w.record, w.capacity),
                        "shorten it, or give the word record a larger array".into(),
                    ));
                }
            }
            (Kind::Word(_, false), None) if !f.positional && f.missing.is_none() => diags.push(err(
                "L1243",
                f.span,
                file,
                format!("the option `{}` has no default and isn't nullable", f.name.text),
                "write `default \"...\";`, or make it nullable (`_n`): null when the option isn't given".into(),
            )),
            (Kind::Word(..) | Kind::Words(_), Some(d)) => diags.push(default_err(f, d, file, "a word's default is a text in quotes")),
            (Kind::Numbers(_), Some(d)) => diags.push(default_err(f, d, file, "repeated numbers start with none given")),
            (Kind::Character(true) | Kind::Text { nullable: true, .. }, Some(d)) => diags.push(default_err(f, d, file, "a nullable field is null unless given; it has no default")),
            (Kind::Character(false) | Kind::Text { nullable: false, .. }, Some(d)) => {
                if let Err(why) = fits(&kind, d) {
                    diags.push(default_err(f, d, file, &why));
                }
            }
            (Kind::Character(false) | Kind::Text { nullable: false, .. }, None) if !f.positional && f.missing.is_none() => diags.push(err(
                "L1243",
                f.span,
                file,
                format!("the option `{}` has no default and isn't nullable", f.name.text),
                "write `default \"...\";`, make it nullable (`_n`), or say it must be given with `missing \"...\";`".into(),
            )),
            _ => {}
        }
        // `missing`: an option that must be given.
        if let Some((_, span)) = &f.missing {
            let why = if f.positional {
                Some("a positional field with no default is already required: its usage error is \"missing operand\"".to_string())
            } else if !kind.single() && !matches!(kind, Kind::Outcome { .. }) {
                Some("only an option with one value (a number, a word, a character, or a text), or an outcome option, is required; a flag, a choice, and a list may be left out".to_string())
            } else if kind.nullable() || f.default.is_some() {
                Some("it has a default or is nullable, so it may be left out".to_string())
            } else {
                None
            };
            if let Some(why) = why {
                diags.push(err(
                    "L1250",
                    *span,
                    file,
                    format!("`missing` doesn't fit `{}`: {why}", f.name.text),
                    MISSING_HELP.into(),
                ));
            }
        }
        // `conflict`: only an outcome option has it.
        if let Some((_, span)) = &f.conflict {
            if !matches!(kind, Kind::Outcome { .. }) {
                diags.push(err(
                    "L1256",
                    *span,
                    file,
                    format!(
                        "`conflict` is for an outcome option, and `{}` isn't one",
                        f.name.text
                    ),
                    OUTCOME_HELP.into(),
                ));
            }
        }
        if let (Kind::Outcome { .. }, Some(d)) = (&kind, &f.default) {
            diags.push(default_err(f, d, file, "an outcome option has no default: one of its options must be given, `missing \"...\"`"));
        }
        // `bare`: the value of an option written without one.
        if let Some(b) = &f.bare {
            let span = match b {
                Default::Number(_, s) | Default::Text(_, s) => *s,
                Default::Member(n) => n.span,
            };
            let why = if f.positional {
                Some("a positional field has no option to write bare".to_string())
            } else if !kind.takes_value()
                && !(matches!(kind, Kind::Choice(..))
                    && (!f.names.shorts.is_empty() || !f.names.longs.is_empty()))
            {
                Some("the option takes no value to leave off".to_string())
            } else {
                fits(&kind, b).err()
            };
            if let Some(why) = why {
                diags.push(err(
                    "L1252",
                    span,
                    file,
                    format!("`bare` doesn't fit `{}`: {why}", f.name.text),
                    BARE_HELP.into(),
                ));
            }
        }
        // `chooses`: a member of one choice option of this command.
        if let Some(m) = &f.chooses {
            let owners: Vec<usize> = c
                .fields
                .iter()
                .enumerate()
                .filter(|(_, g)| !g.positional)
                .filter(|(_, g)| {
                    let unit = crate::names::unit(&g.name.norm).unwrap_or("");
                    items.iter().any(|i| match i {
                        Item::Choice(ch) => {
                            ch.name.norm == unit && ch.members.iter().any(|x| x.norm == m.norm)
                        }
                        _ => false,
                    })
                })
                .map(|(j, _)| j)
                .collect();
            let why = if f.positional {
                Some("a positional field is no option to choose with".to_string())
            } else if matches!(kind, Kind::Choice(..)) {
                Some("a choice option already chooses its own members".to_string())
            } else if owners.is_empty() {
                Some(format!(
                    "no choice option of `{}` has the member `{}`",
                    c.name.text, m.text
                ))
            } else if owners.len() > 1 {
                Some(format!(
                    "two choice options of `{}` have the member `{}`",
                    c.name.text, m.text
                ))
            } else {
                None
            };
            if let Some(why) = why {
                diags.push(err(
                    "L1255",
                    m.span,
                    file,
                    format!("`chooses` doesn't fit `{}`: {why}", f.name.text),
                    CHOOSES_HELP.into(),
                ));
            }
        }
        if let Some(span) = f.hidden {
            if !f.positional {
                diags.push(err(
                    "L1249",
                    span,
                    file,
                    format!("`hidden` is for a positional field, and `{}` is an option", f.name.text),
                    "`hidden;` leaves a positional field out of `--help`'s usage line, as `pwd` ignores its operands; an option not built yet is listed in `unsupported { ... }` instead".into(),
                ));
            }
        }
        kinds.push(kind);
    }
    for (names, span) in &c.unsupported {
        if names.shorts.is_empty() && names.longs.is_empty() && !c.broken {
            diags.push(err(
                "L1248",
                *span,
                file,
                "an `unsupported` block names no option".into(),
                UNSUPPORTED_HELP.into(),
            ));
        }
        names_of(names, diags);
    }
    if c.options == Options::None && !c.broken {
        let option = c.fields.iter().find(|f| !f.positional).map(|f| f.span);
        let unsupported = c.unsupported.first().map(|(_, s)| *s);
        if let Some(at) = option.or(unsupported) {
            diags.push(err(
                "L1247",
                at,
                file,
                format!(
                    "the command `{}` says `options none;`, and declares an option",
                    c.name.text
                ),
                OPTIONS_HELP.into(),
            ));
        }
    }
    if c.fields.is_empty() && !c.broken {
        diags.push(err(
            "L1240",
            c.name.span,
            file,
            format!("the command `{}` has no fields", c.name.text),
            "a command declares at least one `option` or `positional` field, as a record has at least one field".into(),
        ));
    }
    if c.usage_status.is_none() {
        diags.push(err(
            "L1245",
            c.name.span,
            file,
            format!("the command `{}` has no `usage_status`", c.name.text),
            "write `usage_status FAILED__HEAD_STATUS;`: the member of the main procedure's status a usage error ends with, which its encoding gives an exit code (R122)".into(),
        ));
    }
    if c.broken || diags.len() > before || kinds.len() != c.fields.len() {
        return None;
    }
    Some(Checked {
        command: c.clone(),
        kinds,
    })
}

const VALUE_HELP: &str = "a choice option may take a value that names a member, as GNU's `numfmt --to=si`: give the option its own names and each member the words that choose it, `option to__scale { long \"--to\"; placeholder \"UNIT\"; NONE__SCALE { value \"none\"; } SI__SCALE { value \"si\"; } default NONE__SCALE; }`. A value is read as GNU's `argmatch` reads it: the word itself, or the start of one member's words; anything else is GNU's \"invalid argument\" or \"ambiguous argument\" with the valid words (LN-2154)";

const OUTCOME_HELP: &str = "an outcome option (`option selection__cut_selection { ... }`, an outcome whose members each give one word) takes exactly one of its members' options, as GNU's `cut -b | -c | -f`: `missing \"you must specify a list of bytes, characters, or fields\";` is GNU's words when none is given, and `conflict \"only one type of list may be specified\";` its words when a second is, else the last one given wins (LN-2146)";

const CHOOSES_HELP: &str = "`chooses BYTES__TAIL_UNIT;` on an option sets the command's choice option that has the member `BYTES__TAIL_UNIT` whenever the option is given, so of `-n 5` and `-c 3` the last one given says which value counts, as GNU's `tail` reads them. The member belongs to one choice option of the command, which then needs no options of its own (LN-2157)";

const ADDS_HELP: &str = "`adds \"x2\" { short \"-x\"; }` on a list of words makes `-x` add the word `x2` to the list, in order with the option's own values, as GNU's `od -x` is `od -t x2`; the word fits the list's word record, and an option adds it (LN-2155)";

const MISSING_HELP: &str = "`missing \"you must specify a list of bytes, characters, or fields\";` makes an option one that must be given: an option with one value and no default, not nullable; leaving it out is a usage error with these words, after every option is read (LN-1854)";

const BARE_HELP: &str = "`bare 32__count_i;` lets an option's value be left off: `-w` alone takes 32, `-w8` takes 8, and `--width` alone takes 32, `--width=8` takes 8; a value is never the next word, as getopt reads an optional argument. The value fits the field: a number in its range, a text no longer than its word, one character";

/// Whether a default or a bare value fits a field of the kind, or why not.
fn fits(kind: &Kind, d: &Default) -> Result<(), String> {
    match (kind, d) {
        (Kind::Whole { low, high, .. }, Default::Number(v, _))
        | (Kind::Numbers(NumberList { low, high, .. }), Default::Number(v, _)) => {
            if v < low || v > high {
                Err(format!("{v} is outside the range, {low} to {high}"))
            } else {
                Ok(())
            }
        }
        (Kind::Word(w, _), Default::Text(t, _))
        | (Kind::Words(ListRecord { word: w, .. }), Default::Text(t, _)) => {
            if t.len() as i128 > w.capacity {
                Err(format!(
                    "the text is longer than a `{}` holds, {} bytes",
                    w.record, w.capacity
                ))
            } else {
                Ok(())
            }
        }
        (Kind::Character(_), Default::Text(t, _)) => {
            if t.len() == 1 && t.is_ascii() {
                Ok(())
            } else {
                Err("a character is one ASCII character in quotes, `\"x\"`".into())
            }
        }
        (Kind::Text { name, capacity, .. }, Default::Text(t, _)) => {
            if !t.is_ascii() {
                Err("a text read from the command line is ASCII".into())
            } else if t.len() as i128 > *capacity {
                Err(format!(
                    "the text is longer than a `{name}` holds, {capacity} characters"
                ))
            } else {
                Ok(())
            }
        }
        (Kind::Choice(_, members), Default::Member(m)) => {
            if members.iter().any(|x| x.eq_ignore_ascii_case(&m.text)) {
                Ok(())
            } else {
                Err(format!(
                    "`{}` is not a member; its members are {}",
                    m.text,
                    members.join(", ")
                ))
            }
        }
        (Kind::Choice(..), _) => Err("its value is a member".into()),
        (Kind::Whole { .. } | Kind::Numbers(_), _) => Err("its value is a number".into()),
        _ => Err("its value is a text in quotes".into()),
    }
}

fn default_err(f: &Field, d: &Default, file: &str, why: &str) -> Diagnostic {
    let span = match d {
        Default::Number(_, s) | Default::Text(_, s) => *s,
        Default::Member(n) => n.span,
    };
    err(
        "L1243",
        span,
        file,
        format!("the default of `{}` doesn't fit it: {why}", f.name.text),
        "a flag has none; a choice's is a member; a whole number's a number in its range; a word's a text; a nullable field has none".into(),
    )
}

/// The record a command declares: its fields' lines, with their own
/// tokens.
fn record_of(c: &Command) -> Option<Item> {
    let mut tokens = vec![
        Token {
            tok: Tok::Keyword(Kw::Record),
            span: c.span,
        },
        Token {
            tok: Tok::Ident(c.name.text.clone()),
            span: c.name.span,
        },
        Token {
            tok: Tok::LBrace,
            span: c.name.span,
        },
    ];
    for f in &c.fields {
        tokens.extend(f.head.iter().cloned());
        let end = f.head.last().map(|t| t.span).unwrap_or(f.span);
        tokens.push(Token {
            tok: Tok::Semi,
            span: end,
        });
    }
    tokens.push(Token {
        tok: Tok::RBrace,
        span: c.close,
    });
    tokens.push(Token {
        tok: Tok::Eof,
        span: c.close,
    });
    let mut p = crate::parser::Parser::new(&tokens);
    let mut items = p.parse_recipe();
    let mut item = items.pop()?;
    if let Item::Record(r) = &mut item {
        r.file = Some(c.file.clone());
    }
    Some(item)
}

/// What the program's build says about it: its name (the bakery's
/// `program` block, or the main procedure's name before `__`), and its
/// project's name and version, for messages, `--help`, and `--version`.
#[derive(Debug, Clone, std::default::Default)]
pub struct About {
    pub name: Option<String>,
    pub package: Option<String>,
    pub version: Option<String>,
}

impl About {
    /// What `--version` writes, as GNU's tools do: `head (coreutils)
    /// 0.0.1`; without a version, only the program's name.
    pub fn version_line(&self, program: &str) -> String {
        match (&self.package, &self.version) {
            (Some(p), Some(v)) => format!("{program} ({p}) {v}"),
            (None, Some(v)) => format!("{program} {v}"),
            _ => program.to_string(),
        }
    }
}

/// Declares each command's record, and writes a main procedure for each
/// procedure that takes a command and that nothing calls (see the module's
/// comment). Gives what is wrong.
pub fn expand(program: &mut Program, commands: &[Command]) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    if commands.is_empty() {
        return diags;
    }
    let mut checked = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for c in commands {
        let clash = program.items.iter().find_map(|i| match i {
            Item::Record(r) if r.name.norm == c.name.norm => Some(r.name.span),
            Item::Choice(r) if r.name.norm == c.name.norm => Some(r.name.span),
            Item::Outcome(r) if r.name.norm == c.name.norm => Some(r.name.span),
            Item::TextType(r) if r.name.norm == c.name.norm => Some(r.name.span),
            _ => None,
        });
        if let Some(at) = clash {
            diags.push(err(
                "L1240",
                c.name.span,
                &c.file,
                format!("`{}` is declared twice: as a command, and as a type", c.name.text),
                format!("a command declares a record of its name; rename the command or the type (line {})", at.line),
            ));
            continue;
        }
        if !seen.insert(c.name.norm.clone()) {
            diags.push(err(
                "L1240",
                c.name.span,
                &c.file,
                format!("the command `{}` is declared twice", c.name.text),
                "give each command its own name".into(),
            ));
            continue;
        }
        if let Some(record) = record_of(c).filter(|_| !c.fields.is_empty()) {
            program.items.push(record);
        }
        if let Some(k) = check_command(c, &program.items, &mut diags) {
            checked.push(k);
        }
    }
    let about = program.command_program.clone().unwrap_or_default();
    // Each procedure that takes a command and that nothing calls.
    let mut starts = Vec::new();
    for (k, item) in program.items.iter().enumerate() {
        let Item::Function(f) = item else { continue };
        let [param] = f.params.as_slice() else {
            continue;
        };
        let unit = crate::names::unit(&param.name.norm).unwrap_or("");
        let Some(c) = commands.iter().find(|c| c.name.norm == unit) else {
            continue;
        };
        if !crate::start::calls_to(program, &f.name.norm).is_empty() {
            continue;
        }
        starts.push((k, c.name.norm.clone()));
    }
    let mut made = Vec::new();
    let mut library = false;
    // `write_usage_error`, written once, with the first main procedure's
    // program name.
    let mut usage_error: Option<String> = None;
    for (k, command) in starts {
        let Item::Function(f) = &program.items[k] else {
            continue;
        };
        let f = f.clone();
        let Some(c) = checked.iter().find(|c| c.command.name.norm == command) else {
            // The command has its own errors; the program's calls of
            // `write_usage_error` still find it, so they add none.
            if usage_error.is_none() {
                let name = about
                    .name
                    .clone()
                    .unwrap_or_else(|| f.name.text.split("__").next().unwrap_or("").to_string());
                usage_error = Some(generate::usage_error_routine(&name, true));
            }
            continue;
        };
        match start_problem(program, &f, c) {
            Err(d) => diags.push(d),
            Ok((usage, success)) => {
                let renamed = renamed(program, &f);
                let program_name = about
                    .name
                    .clone()
                    .unwrap_or_else(|| f.name.text.split("__").next().unwrap_or("").to_string());
                let text = generate::main_procedure(
                    c,
                    &f,
                    &renamed,
                    &program_name,
                    &about.version_line(&program_name),
                    &usage,
                    &success,
                );
                match parse_written(&text, f.name.span) {
                    Ok(mut items) => {
                        for item in &mut items {
                            if let Item::Function(g) = item {
                                g.generated =
                                    Some(format!("the command line of `{}`", c.command.name.text));
                            }
                        }
                        if let Item::Function(g) = &mut program.items[k] {
                            g.name.text.clone_from(&renamed);
                            g.name.norm = renamed.to_ascii_lowercase();
                            if let Some(r) = &mut g.result {
                                r.text.clone_from(&renamed);
                                r.norm = renamed.to_ascii_lowercase();
                            }
                        }
                        made.append(&mut items);
                        library = true;
                        if usage_error.is_none() {
                            usage_error = Some(generate::usage_error_routine(
                                &program_name,
                                c.command.options != Options::None,
                            ));
                        }
                    }
                    Err(problems) => diags.push(internal(f.name.span, &problems, &text)),
                }
            }
        }
    }
    if library || usage_error.is_some() {
        let text = format!(
            "{}\n{}",
            include_str!("library.lane"),
            usage_error.unwrap_or_default()
        );
        let text = text.as_str();
        let span = made
            .iter()
            .find_map(|i| match i {
                Item::Function(f) => Some(f.name.span),
                _ => None,
            })
            .unwrap_or_default();
        match parse_written(text, span) {
            Ok(mut items) => {
                for item in &mut items {
                    if let Item::Function(g) = item {
                        g.generated = Some("the command line".into());
                    }
                }
                made.append(&mut items);
            }
            Err(problems) => diags.push(internal(span, &problems, text)),
        }
    }
    program.items.append(&mut made);
    diags
}

fn internal(span: Span, problems: &str, text: &str) -> Diagnostic {
    Diagnostic::error(
        "L1259",
        span,
        format!("internal error: the code written for this command line doesn't parse: {problems}"),
    )
    .with_help(format!(
        "please report it, with the command; the text was:\n{text}"
    ))
}

/// The usage status and the status `--help` ends with, or why the main
/// procedure `f` can't take the command (L1245, L1246).
fn start_problem(
    program: &Program,
    f: &Function,
    c: &Checked,
) -> Result<(String, String), Diagnostic> {
    let at = |message: String, help: &str| {
        Diagnostic::error("L1246", f.name.span, message).with_help(help)
    };
    if !f.is_procedure {
        return Err(at(
            format!(
                "`{}` is a function, and a main procedure that takes a command is a procedure",
                f.name.text
            ),
            "a function is pure (R37); write `procedure`",
        ));
    }
    if f.result.is_none() {
        return Err(at(
            format!("`{}` takes a command but gives no status", f.name.text),
            "a usage error ends the program with the command's `usage_status`, a member of the main procedure's status: write `procedure head__head_status(arguments__head_command)` (R122)",
        ));
    }
    let p = &f.params[0];
    if !p.dims.is_empty() || p.range.is_some() {
        return Err(at(
            format!("the command parameter of `{}` is one record", f.name.text),
            "write the parameter as its name alone: `arguments__head_command`",
        ));
    }
    let codes = crate::start::exit_codes_of(program, f)?;
    let unit = crate::names::unit(&f.name.norm).unwrap_or("");
    let choice = program
        .items
        .iter()
        .find_map(|i| match i {
            Item::Choice(ch) if ch.name.norm == unit => Some(ch),
            _ => None,
        })
        .ok_or_else(|| at(format!("`{unit}` is not a choice"), "R122"))?;
    let usage = c.command.usage_status.as_ref().expect("checked");
    if !choice.members.iter().any(|m| m.norm == usage.norm) {
        let mut d = Diagnostic::error(
            "L1245",
            usage.span,
            format!(
                "`{}` is not a member of `{}`, the status of `{}`",
                usage.text, choice.name.text, f.name.text
            ),
        )
        .with_help(format!(
            "a usage error ends the program with a member of its main procedure's status: one of {}",
            choice
                .members
                .iter()
                .map(|m| m.text.clone())
                .collect::<Vec<_>>()
                .join(", ")
        ));
        d.file = Some(c.command.file.clone());
        return Err(d);
    }
    let success = choice
        .members
        .iter()
        .zip(&codes)
        .find(|(_, code)| **code == 0)
        .map(|(m, _)| m.text.clone())
        .ok_or_else(|| {
            Diagnostic::error(
                "L1245",
                f.name.span,
                format!(
                    "no member of `{}` has the exit code 0, which `--help` and `--version` end with",
                    choice.name.text
                ),
            )
            .with_help("give the status a member for success, encoded as 0 (R122)")
        })?;
    let usage_text = choice
        .members
        .iter()
        .find(|m| m.norm == usage.norm)
        .map(|m| m.text.clone())
        .unwrap_or_default();
    Ok((usage_text, success))
}

/// The name the program's own procedure takes once a main procedure is
/// written in its place: `head_with_arguments__head_status`.
fn renamed(program: &Program, f: &Function) -> String {
    let (stem, unit) = f.name.text.split_once("__").unwrap_or((&f.name.text, ""));
    let mut n = 0;
    loop {
        let suffix = if n == 0 {
            String::new()
        } else {
            format!("_{n}")
        };
        let name = format!("{stem}_with_arguments{suffix}__{unit}");
        let norm = name.to_ascii_lowercase();
        if !program
            .items
            .iter()
            .any(|i| matches!(i, Item::Function(g) if g.name.norm == norm))
        {
            return name;
        }
        n += 1;
    }
}

/// The items of written text, every token at `span`.
fn parse_written(text: &str, span: Span) -> Result<Vec<Item>, String> {
    let mut diags = Vec::new();
    let mut tokens = crate::lexer::lex(text, &mut diags, &mut Vec::new());
    for t in &mut tokens {
        t.span = span;
    }
    let mut p = crate::parser::Parser::new(&tokens);
    let program = p.parse_program();
    diags.extend(p.diags.into_iter().filter(|d| d.code != "L0904"));
    if diags.is_empty() {
        Ok(program.items)
    } else {
        Err(diags
            .iter()
            .map(|d| format!("{} {}", d.code, d.message))
            .collect::<Vec<_>>()
            .join("; "))
    }
}
