//! The Lane text of a command's main procedure (LN-198): it reads the
//! arguments as GNU's `getopt_long` does, fills the command's record, and
//! calls the program's own procedure with it. `mod.rs` parses the text,
//! every token at the main procedure's name.
//!
//! Two passes over the arguments, as `head` did by hand. The first reads
//! the options in order: each option's value is checked and stored, and a
//! usage error, `--help`, or `--version` ends the program at once, so
//! errors come in the order GNU gives them. Positional words are only
//! counted. Between the passes the count decides which positional fields
//! are filled: the required ones, then the optional ones from the left,
//! then the repeated words take what is left. The second pass reads the
//! same words again, skipping the options, and stores each positional word
//! in its field.

use super::{Checked, Default, Kind, ListRecord, NumberList, Options, WordRecord};
use crate::ast::Function;

/// One thing an option does: set a field, choose a member, or write help
/// or the version.
#[derive(Debug, Clone)]
enum Act {
    Field(usize),
    Member(usize, String),
    /// An option that adds a word of its own to field `.0`'s list: its
    /// `adds` block `.1` (LN-2155).
    Adds(usize, usize),
    /// A member of an outcome option, given with its word (LN-2146).
    Outcome(usize, String),
    /// A GNU option that isn't built yet: refused when given (LN-2123).
    Unsupported,
    Help,
    Version,
}

#[derive(Debug, Clone)]
struct Action {
    act: Act,
    shorts: Vec<char>,
    longs: Vec<String>,
    takes: bool,
    /// Whether its value may be left off (`bare`).
    optional: bool,
}

/// A whole number written as Lane writes it (R105): four digits or more
/// grouped by threes.
pub fn grouped(v: i128) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k) % 3 == 0 && digits.len() > 3 {
            out.push('_');
        }
        out.push(c);
    }
    if v < 0 {
        format!("-{out}")
    } else {
        out
    }
}

/// A number with its unit, `10__count_i`; `0` is bare.
fn number(v: i128, unit: &str) -> String {
    if v == 0 {
        "0".to_string()
    } else {
        format!("{}__{unit}", grouped(v))
    }
}

/// Text as a Lane literal: quotes, backslashes, and braces escaped.
pub fn literal(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            // The other escapes the lexer reads (LN-211), so a control
            // character in a default or `bare` value is written as one.
            '\r' => out.push_str("\\r"),
            '\u{7}' => out.push_str("\\a"),
            '\u{8}' => out.push_str("\\b"),
            '\u{1b}' => out.push_str("\\e"),
            '\u{c}' => out.push_str("\\f"),
            '\u{b}' => out.push_str("\\v"),
            '{' => out.push_str("{{"),
            '}' => out.push_str("}}"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn actions(c: &Checked) -> Vec<Action> {
    let mut out = Vec::new();
    for (k, f) in c.command.fields.iter().enumerate() {
        if f.positional {
            continue;
        }
        match &c.kinds[k] {
            Kind::Choice(..) => {
                // A value that names a member (LN-2154).
                if !f.names.shorts.is_empty() || !f.names.longs.is_empty() {
                    out.push(Action {
                        act: Act::Field(k),
                        shorts: f.names.shorts.iter().map(|(s, _)| *s).collect(),
                        longs: f.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                        takes: true,
                        optional: f.bare.is_some(),
                    });
                }
                for m in &f.members {
                    if m.names.shorts.is_empty() && m.names.longs.is_empty() {
                        continue;
                    }
                    out.push(Action {
                        act: Act::Member(k, m.name.text.clone()),
                        shorts: m.names.shorts.iter().map(|(s, _)| *s).collect(),
                        longs: m.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                        takes: false,
                        optional: false,
                    });
                }
            }
            // Each member is an option of its own, below.
            Kind::Outcome { .. } => {}
            kind => out.push(Action {
                act: Act::Field(k),
                shorts: f.names.shorts.iter().map(|(s, _)| *s).collect(),
                longs: f.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                takes: kind.takes_value(),
                optional: f.bare.is_some(),
            }),
        }
        if let Kind::Outcome { .. } = &c.kinds[k] {
            for m in &f.members {
                out.push(Action {
                    act: Act::Outcome(k, m.name.text.clone()),
                    shorts: m.names.shorts.iter().map(|(s, _)| *s).collect(),
                    longs: m.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                    takes: true,
                    optional: false,
                });
            }
        }
        for (j, a) in f.adds.iter().enumerate() {
            out.push(Action {
                act: Act::Adds(k, j),
                shorts: a.names.shorts.iter().map(|(s, _)| *s).collect(),
                longs: a.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                takes: false,
                optional: false,
            });
        }
    }
    for (names, _) in &c.command.unsupported {
        out.push(Action {
            act: Act::Unsupported,
            shorts: names.shorts.iter().map(|(s, _)| *s).collect(),
            longs: names.longs.iter().map(|(l, _)| l.clone()).collect(),
            takes: false,
            optional: false,
        });
    }
    // Every command reads `--help` and `--version`, unless it reads no
    // options at all (LN-2124).
    if c.command.options != Options::None {
        out.push(Action {
            act: Act::Help,
            shorts: Vec::new(),
            longs: vec!["help".into()],
            takes: false,
            optional: false,
        });
        out.push(Action {
            act: Act::Version,
            shorts: Vec::new(),
            longs: vec!["version".into()],
            takes: false,
            optional: false,
        });
    }
    out
}

/// The routine that writes a usage error with no word to quote: with
/// GNU's "Try '... --help'" line, or without it for a command that has no
/// `--help` (`options none;`).
fn usage_writer(c: &Checked) -> &'static str {
    if c.command.options == Options::None {
        "command_write_usage_only"
    } else {
        "command_write_usage"
    }
}

/// `write_usage_error(message)`, for a usage error the program finds
/// itself: "PROGRAM: MESSAGE", then GNU's "Try" line when the command has
/// `--help` (LN-1854).
pub fn usage_error_routine(program: &str, help: bool) -> String {
    let mut out = String::from(
        "// Writes a usage error the program finds itself, as GNU's tools do.\nprocedure write_usage_error(command_message__text[]) {\n",
    );
    out.push_str(&format!(
        "    write_error({});\n",
        literal(&format!("{program}: "))
    ));
    out.push_str("    write_error(command_message__text);\n    write_error(\"\\n\");\n");
    if help {
        out.push_str(&format!(
            "    write_error({});\n",
            literal(&format!("Try '{program} --help' for more information.\n"))
        ));
    }
    out.push_str("    return;\n} end write_usage_error;\n");
    out
}

/// How a field is named in messages: its first long option, its letter,
/// or its placeholder.
fn shown(c: &Checked, k: usize) -> String {
    let f = &c.command.fields[k];
    if let Some((l, _)) = f.names.longs.first() {
        format!("--{l}")
    } else if let Some((s, _)) = f.names.shorts.first() {
        format!("-{s}")
    } else {
        placeholder(c, k)
    }
}

/// How an outcome member's option is named in messages: its first long
/// option, else its letter.
fn outcome_shown(c: &Checked, k: usize, member: &str) -> String {
    let m = c.command.fields[k]
        .members
        .iter()
        .find(|x| x.name.text == member);
    match m {
        Some(m) => match (m.names.longs.first(), m.names.shorts.first()) {
            (Some((l, _)), _) => format!("--{l}"),
            (None, Some((s, _))) => format!("-{s}"),
            _ => placeholder(c, k),
        },
        None => placeholder(c, k),
    }
}

/// The choice field that has the member a `chooses` names, and the
/// member as the choice declares it.
fn chosen(c: &Checked, member: &str) -> Option<(usize, String)> {
    c.command.fields.iter().enumerate().find_map(|(j, f)| {
        if f.positional {
            return None;
        }
        match &c.kinds[j] {
            Kind::Choice(_, members) => members
                .iter()
                .find(|x| x.eq_ignore_ascii_case(member))
                .map(|x| (j, x.clone())),
            _ => None,
        }
    })
}

/// How a field is named in `--help`'s "same as" line: its letter, else
/// its first long option.
fn shown_short(c: &Checked, k: usize) -> String {
    let f = &c.command.fields[k];
    match f.names.shorts.first() {
        Some((s, _)) => format!("-{s}"),
        None => shown(c, k),
    }
}

/// A field's placeholder, or its name before `__` in capitals.
fn placeholder(c: &Checked, k: usize) -> String {
    let f = &c.command.fields[k];
    f.placeholder.clone().unwrap_or_else(|| {
        f.name
            .text
            .split("__")
            .next()
            .unwrap_or("")
            .to_ascii_uppercase()
    })
}

/// The `--help` text, line by line.
pub fn help_lines(c: &Checked, program: &str) -> Vec<String> {
    let acts = actions(c);
    let mut usage = format!("Usage: {program}");
    if !acts.is_empty() {
        usage.push_str(" [OPTION]...");
    }
    for (k, f) in c.command.fields.iter().enumerate() {
        if !f.positional {
            continue;
        }
        if f.hidden.is_some() {
            continue;
        }
        let p = placeholder(c, k);
        match &c.kinds[k] {
            Kind::Words(_) | Kind::Numbers(_) => usage.push_str(&format!(" [{p}]...")),
            kind if kind.single() && !kind.nullable() && f.default.is_none() => {
                usage.push_str(&format!(" {p}"))
            }
            _ => usage.push_str(&format!(" [{p}]")),
        }
    }
    let mut lines = vec![usage];
    lines.extend(c.command.summary.iter().cloned());
    let positional_help: Vec<String> = c
        .command
        .fields
        .iter()
        .filter(|f| f.positional)
        .filter_map(|f| f.names.help.clone())
        .collect();
    if !positional_help.is_empty() {
        lines.push(String::new());
        lines.extend(positional_help);
    }
    if !acts.is_empty() {
        lines.push(String::new());
        if acts
            .iter()
            .any(|a| a.takes && !a.shorts.is_empty() && !a.longs.is_empty())
        {
            lines.push(
                "Mandatory arguments to long options are mandatory for short options too.".into(),
            );
        }
        for a in &acts {
            let (value, help) = match &a.act {
                Act::Field(k) => (
                    a.takes.then(|| placeholder(c, *k)),
                    c.command.fields[*k].names.help.clone(),
                ),
                Act::Member(k, m) => (
                    None,
                    c.command.fields[*k]
                        .members
                        .iter()
                        .find(|x| &x.name.text == m)
                        .and_then(|x| x.names.help.clone()),
                ),
                Act::Outcome(k, m) => {
                    let member = c.command.fields[*k]
                        .members
                        .iter()
                        .find(|x| &x.name.text == m);
                    (
                        Some(
                            member
                                .and_then(|x| x.placeholder.clone())
                                .unwrap_or_else(|| placeholder(c, *k)),
                        ),
                        member.and_then(|x| x.names.help.clone()),
                    )
                }
                Act::Adds(k, j) => {
                    let a = &c.command.fields[*k].adds[*j];
                    (
                        None,
                        Some(a.names.help.clone().unwrap_or_else(|| {
                            format!("same as {} {}", shown_short(c, *k), a.word)
                        })),
                    )
                }
                Act::Unsupported => continue,
                Act::Help => (None, Some("display this help and exit".into())),
                Act::Version => (None, Some("output version information and exit".into())),
            };
            let mut names: Vec<String> = a.shorts.iter().map(|s| format!("-{s}")).collect();
            let longs: Vec<String> = a.longs.iter().map(|l| format!("--{l}")).collect();
            names.extend(longs);
            let mut left = if a.shorts.is_empty() {
                format!("      {}", names.join(", "))
            } else {
                format!("  {}", names.join(", "))
            };
            // An option with only `obsolete`: GNU's `-WIDTH`.
            let value = match value {
                Some(v) if names.is_empty() => {
                    left = format!("  -{v}");
                    None
                }
                v => v,
            };
            if let Some(v) = value {
                match (a.longs.is_empty(), a.optional) {
                    (true, false) => left.push_str(&format!(" {v}")),
                    (false, false) => left.push_str(&format!("={v}")),
                    // GNU's `-w[BYTES]` and `--width[=BYTES]`.
                    (true, true) => left.push_str(&format!("[{v}]")),
                    (false, true) => left.push_str(&format!("[={v}]")),
                }
            }
            let line = match help {
                Some(h) if left.len() + 2 <= 27 => format!("{left:<27}{h}"),
                Some(h) => format!("{left}  {h}"),
                None => left,
            };
            lines.push(line);
        }
    }
    if !c.command.notes.is_empty() {
        lines.push(String::new());
        lines.extend(c.command.notes.iter().cloned());
    }
    lines
}

struct Writer {
    text: String,
}

impl Writer {
    fn line(&mut self, s: &str) {
        self.text.push_str(s);
        self.text.push('\n');
    }
}

/// The word copied from a view of an argument into the word record `w`.
fn word_routines(w: &WordRecord) -> String {
    let r = &w.record;
    format!(
        "function command_word_of_{r}__{r}(command_word__byte[]) {{
    variable command_made__{r} := {r} {{
        {bytes} := {{ all := 0x00 }},
        {size} := command_word__byte.capacity(),
    }};
    start loop_copy for command_byte__byte in command_word__byte {{
        command_made__{r}.{bytes}[first + loop_copy.restarts()] := command_byte__byte;
        restart loop_copy;
    }} end loop_copy;
    return command_made__{r};
}} end command_word_of_{r}__{r};

function command_text_word_of_{r}__{r}(command_word__text[]) {{
    variable command_made__{r} := {r} {{
        {bytes} := {{ all := 0x00 }},
        {size} := command_word__text.used(),
    }};
    start loop_copy for command_symbol__character in command_word__text {{
        command_made__{r}.{bytes}[first + loop_copy.restarts()] := to_byte(command_symbol__character);
        restart loop_copy;
    }} end loop_copy;
    return command_made__{r};
}} end command_text_word_of_{r}__{r};
",
        bytes = w.bytes,
        size = w.size,
    )
}

/// The text of a named text type made from a word's bytes, which the
/// caller has checked are ASCII and no more than its capacity.
fn text_routine(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    format!(
        "function command_text_of_{n}__{n}(command_word__byte[]) {{
    variable command_made__{n} := \"\";
    start loop_copy for command_byte__byte in command_word__byte {{
        constant COMMAND_SYMBOL__CHARACTER := character_from_code(to_count(command_byte__byte));
        command_made__{n} := \"{{command_made__{n}}}{{COMMAND_SYMBOL__CHARACTER}}\";
        restart loop_copy;
    }} end loop_copy;
    return command_made__{n};
}} end command_text_of_{n}__{n};
"
    )
}

/// An empty word record, as a literal.
fn empty_word(w: &WordRecord) -> String {
    format!(
        "{r} {{ {bytes} := {{ all := 0x00 }}, {size} := 0, }}",
        r = w.record,
        bytes = w.bytes,
        size = w.size
    )
}

/// The starting value of a field: its default, null, or (for a field that
/// is always given, a required positional one) its lowest value.
fn initial(c: &Checked, k: usize) -> String {
    let f = &c.command.fields[k];
    match &c.kinds[k] {
        Kind::Flag => "false".into(),
        // Never read so: the option must be given (`missing`).
        Kind::Outcome { members, .. } => match members.first() {
            Some((m, r)) => format!("{m}({})", empty_word(r)),
            None => String::new(),
        },
        Kind::Choice(_, members) => match &f.default {
            Some(Default::Member(m)) => members
                .iter()
                .find(|x| x.eq_ignore_ascii_case(&m.text))
                .cloned()
                .unwrap_or_else(|| m.text.clone()),
            _ => members.first().cloned().unwrap_or_default(),
        },
        Kind::Whole {
            unit,
            low,
            nullable,
            ..
        } => match (&f.default, nullable) {
            (_, true) => "null".into(),
            (Some(Default::Number(v, _)), _) => number(*v, unit),
            _ => number(*low, unit),
        },
        Kind::Word(w, nullable) => match (&f.default, nullable) {
            (_, true) => "null".into(),
            (Some(Default::Text(s, _)), _) => {
                format!(
                    "command_text_word_of_{r}__{r}({})",
                    literal(s),
                    r = w.record
                )
            }
            _ => empty_word(w),
        },
        Kind::Words(l) => format!(
            "{r} {{ {items} := {{ all := {empty} }}, {count} := 0, }}",
            r = l.record,
            items = l.items,
            count = l.count,
            empty = empty_word(&l.word)
        ),
        Kind::Numbers(l) => format!(
            "{r} {{ {items} := {{ all := {low} }}, {count} := 0, }}",
            r = l.record,
            items = l.items,
            count = l.count,
            low = number(if l.low <= 0 && l.high >= 0 { 0 } else { l.low }, &l.unit)
        ),
        Kind::Character(nullable) => match (&f.default, nullable) {
            (_, true) => "null".into(),
            (Some(Default::Text(s, _)), _) => literal(s),
            _ => "\" \"".into(),
        },
        Kind::Text { nullable, .. } => match (&f.default, nullable) {
            (_, true) => "null".into(),
            (Some(Default::Text(s, _)), _) => literal(s),
            _ => "\"\"".into(),
        },
    }
}

/// Reads a whole number from `word` into `assign` (`{}` stands for the
/// value), or reports it and ends with the usage status.
#[allow(clippy::too_many_arguments)]
fn store_number(
    w: &mut Writer,
    tag: &str,
    word: &str,
    message: &str,
    low: i128,
    high: i128,
    unit: &str,
    assign: &dyn Fn(&str) -> String,
    usage: &str,
) {
    let value = format!("COMMAND_VALUE_{}__COUNT_I_N", tag.to_ascii_uppercase());
    w.line(&format!("start context_command_whole_{tag} {{"));
    w.line(&format!(
        "constant {value} := command_number__count_i_n({word});"
    ));
    w.line(&format!("start context_command_read_{tag} on {value} {{"));
    w.line("null {");
    w.line(&format!(
        "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
        literal(message)
    ));
    w.line(&format!("return {usage};"));
    w.line("}");
    w.line("not null {");
    w.line(&format!(
        "start context_command_range_{tag} if ({value} < {}) or ({value} > {}) {{",
        number(low, "count_i"),
        number(high, "count_i")
    ));
    w.line(&format!(
        "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
        literal(message)
    ));
    w.line(&format!("return {usage};"));
    w.line(&format!("}} end context_command_range_{tag};"));
    if unit == "count_i" {
        w.line(&assign(&value));
    } else {
        w.line(&assign(&format!("{value} * 1__{unit}")));
    }
    w.line(&format!("leave context_command_read_{tag};"));
    w.line("}");
    w.line(&format!("}} end context_command_read_{tag};"));
    w.line(&format!("leave context_command_whole_{tag};"));
    w.line(&format!("}} end context_command_whole_{tag};"));
}

/// Reads the member a value names, as GNU's `argmatch` reads it: the
/// word itself, else the start of one member's words; else GNU's report
/// of an invalid or ambiguous argument, with the valid words, and the
/// usage status (LN-2154).
#[allow(clippy::too_many_arguments)]
fn store_member(
    w: &mut Writer,
    c: &Checked,
    k: usize,
    field: &str,
    word: &str,
    length: &str,
    usage: &str,
    tag: &str,
    members: &[String],
) {
    let f = &c.command.fields[k];
    let member = |text: &str| {
        members
            .iter()
            .find(|x| x.eq_ignore_ascii_case(text))
            .cloned()
            .unwrap_or_else(|| text.to_string())
    };
    // Each value, its member's number (from 1), and the member.
    let mut values = Vec::new();
    let mut valid = String::new();
    for (n, m) in f
        .members
        .iter()
        .filter(|m| !m.values.is_empty())
        .enumerate()
    {
        for (j, (v, _)) in m.values.iter().enumerate() {
            values.push((v.clone(), n + 1, member(&m.name.text)));
            valid.push_str(if j == 0 { "\n  - " } else { ", " });
            valid.push_str(&format!("'{v}'"));
        }
    }
    let chosen = values.iter().map(|v| v.1).max().unwrap_or(0);
    let found = format!("command_found_{tag}__count_i");
    let ambiguous = format!("command_ambiguous_{tag}__flag");
    w.line(&format!("start context_command_value_{tag} {{"));
    w.line(&format!(
        "variable {found} range 0 .. {} := 0;",
        number(chosen as i128, "count_i")
    ));
    w.line(&format!("variable {ambiguous} := false;"));
    for (i, (v, _, m)) in values.iter().enumerate() {
        w.line(&format!(
            "start context_command_exact_{tag}_{i} if (({length}) == {}) and command_starts_value__flag({word}, {}) {{",
            number(v.len() as i128, "count_i"),
            literal(v)
        ));
        w.line(&format!("{field} := {m};"));
        w.line(&format!("leave context_command_value_{tag};"));
        w.line(&format!("}} end context_command_exact_{tag}_{i};"));
    }
    for (i, (v, n, _)) in values.iter().enumerate() {
        let n = number(*n as i128, "count_i");
        w.line(&format!(
            "start context_command_prefix_{tag}_{i} if command_starts_value__flag({word}, {}) {{",
            literal(v)
        ));
        w.line(&format!(
            "{ambiguous} := {ambiguous} or (({found} != 0) and ({found} != {n}));"
        ));
        w.line(&format!("{found} := {n};"));
        w.line(&format!("leave context_command_prefix_{tag}_{i};"));
        w.line(&format!("}} end context_command_prefix_{tag}_{i};"));
    }
    w.line(&format!(
        "start context_command_bad_{tag} if {ambiguous} or ({found} == 0) {{"
    ));
    w.line(&format!(
        "command_write_bad_argument(COMMAND_PROGRAM__TEXT, {ambiguous}, {word}, {}, {});",
        literal(&shown(c, k)),
        literal(&valid)
    ));
    w.line(&format!("return {usage};"));
    w.line(&format!("}} end context_command_bad_{tag};"));
    let mut done = Vec::new();
    for (_, n, m) in &values {
        if done.contains(n) {
            continue;
        }
        done.push(*n);
        w.line(&format!(
            "start context_command_chosen_{tag}_{n} if {found} == {} {{",
            number(*n as i128, "count_i")
        ));
        w.line(&format!("{field} := {m};"));
        w.line(&format!("leave context_command_value_{tag};"));
        w.line(&format!("}} end context_command_chosen_{tag}_{n};"));
    }
    w.line(&format!("leave context_command_value_{tag};"));
    w.line(&format!("}} end context_command_value_{tag};"));
}

/// The literal of a bare value, as the field's kind holds it.
fn bare_value(c: &Checked, k: usize, d: &Default) -> String {
    match (&c.kinds[k], d) {
        (Kind::Whole { unit, .. }, Default::Number(v, _))
        | (Kind::Numbers(NumberList { unit, .. }), Default::Number(v, _)) => number(*v, unit),
        (Kind::Word(w, _), Default::Text(s, _))
        | (Kind::Words(ListRecord { word: w, .. }), Default::Text(s, _)) => format!(
            "command_text_word_of_{r}__{r}({})",
            literal(s),
            r = w.record
        ),
        (_, Default::Text(s, _)) => literal(s),
        (_, Default::Number(v, _)) => grouped(*v),
        (_, Default::Member(m)) => m.text.clone(),
    }
}

/// Stores the value in `word` (a view of an argument) in field `k` of
/// `target`, or reports it and ends with the usage status. `at` and `from`
/// say where the view is, for the length check.
#[allow(clippy::too_many_arguments)]
fn store(
    w: &mut Writer,
    c: &Checked,
    k: usize,
    target: &str,
    word: &str,
    length: &str,
    usage: &str,
    tag: &str,
) {
    let f = &c.command.fields[k];
    let field = format!("{target}.{}", f.name.text);
    let message = f
        .invalid
        .clone()
        .unwrap_or_else(|| "invalid argument".into());
    let too_long = |w: &mut Writer, record: &WordRecord| {
        w.line(&format!(
            "start context_command_long_{tag} if ({length}) > {} {{",
            number(record.capacity, "count_i")
        ));
        w.line(&format!(
            "{}(COMMAND_PROGRAM__TEXT, {});",
            usage_writer(c),
            literal(&format!(
                "argument longer than {} bytes for {}",
                record.capacity,
                shown(c, k)
            ))
        ));
        w.line(&format!("return {usage};"));
        w.line(&format!("}} end context_command_long_{tag};"));
    };
    match &c.kinds[k] {
        Kind::Flag => w.line(&format!("{field} := true;")),
        // Each member is stored where its option is read.
        Kind::Outcome { .. } => {}
        Kind::Choice(_, members) => {
            store_member(w, c, k, &field, word, length, usage, tag, members)
        }
        Kind::Whole {
            unit, low, high, ..
        } => {
            let assign = |v: &str| format!("{field} := {v};");
            store_number(w, tag, word, &message, *low, *high, unit, &assign, usage);
        }
        Kind::Numbers(l) => {
            w.line(&format!(
                "start context_command_full_{tag} if {field}.{} >= {} {{",
                l.count,
                number(l.capacity, "count_i")
            ));
            let what = if f.positional {
                format!("more than {} {} arguments", l.capacity, placeholder(c, k))
            } else {
                format!("{} given more than {} times", shown(c, k), l.capacity)
            };
            w.line(&format!(
                "{}(COMMAND_PROGRAM__TEXT, {});",
                usage_writer(c),
                literal(&what)
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_full_{tag};"));
            let items = l.items.clone();
            let count = l.count.clone();
            let assign = |v: &str| {
                format!(
                    "{field}.{items}[first + {field}.{count}] := {v};\n{field}.{count} := {field}.{count} + 1__count_i;"
                )
            };
            store_number(
                w, tag, word, &message, l.low, l.high, &l.unit, &assign, usage,
            );
        }
        Kind::Character(_) => {
            w.line(&format!(
                "start context_command_character_{tag} if (({length}) != 1__count_i) or (not command_ascii__flag({word})) {{"
            ));
            w.line(&format!(
                "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
                literal(&message)
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_character_{tag};"));
            w.line(&format!(
                "{field} := character_from_code(command_first_code__count_i({word}));"
            ));
        }
        Kind::Text { name, capacity, .. } => {
            w.line(&format!(
                "start context_command_long_{tag} if ({length}) > {} {{",
                number(*capacity, "count_i")
            ));
            w.line(&format!(
                "{}(COMMAND_PROGRAM__TEXT, {});",
                usage_writer(c),
                literal(&format!(
                    "argument longer than {capacity} characters for {}",
                    shown(c, k)
                ))
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_long_{tag};"));
            w.line(&format!(
                "start context_command_ascii_{tag} if not command_ascii__flag({word}) {{"
            ));
            w.line(&format!(
                "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
                literal(&message)
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_ascii_{tag};"));
            let n = name.to_ascii_lowercase();
            w.line(&format!("{field} := command_text_of_{n}__{n}({word});"));
        }
        Kind::Word(record, _) => {
            too_long(w, record);
            w.line(&format!(
                "{field} := command_word_of_{r}__{r}({word});",
                r = record.record
            ));
        }
        Kind::Words(ListRecord {
            items,
            count,
            capacity,
            word: record,
            ..
        }) => {
            w.line(&format!(
                "start context_command_full_{tag} if {field}.{count} >= {} {{",
                number(*capacity, "count_i")
            ));
            let what = if f.positional {
                format!("more than {capacity} {} arguments", placeholder(c, k))
            } else {
                format!("{} given more than {capacity} times", shown(c, k))
            };
            w.line(&format!(
                "{}(COMMAND_PROGRAM__TEXT, {});",
                usage_writer(c),
                literal(&what)
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_full_{tag};"));
            too_long(w, record);
            w.line(&format!(
                "{field}.{items}[first + {field}.{count}] := command_word_of_{r}__{r}({word});",
                r = record.record
            ));
            w.line(&format!("{field}.{count} := {field}.{count} + 1__count_i;"));
        }
    }
}

/// The text of the main procedure written in `f`'s place, and of the
/// routines only it uses.
pub fn main_procedure(
    c: &Checked,
    f: &Function,
    renamed: &str,
    program: &str,
    version: &str,
    usage: &str,
    success: &str,
) -> String {
    let cmd = &c.command;
    let name = &f.name.text;
    let record = &cmd.name.text;
    let target = format!("arguments__{}", record.to_ascii_lowercase());
    let acts = actions(c);
    let raw = cmd.options == Options::None;
    let usage_write = usage_writer(c);
    let extra_write = if raw {
        "command_write_extra_only"
    } else {
        "command_write_extra"
    };
    let unsupported: String = acts
        .iter()
        .map(|a| {
            if matches!(a.act, Act::Unsupported) {
                '1'
            } else {
                '0'
            }
        })
        .collect();
    let any_unsupported = unsupported.contains('1');
    let obsolete_action = acts.iter().position(|a| match a.act {
        Act::Field(k) => cmd.fields[k].obsolete.is_some(),
        _ => false,
    });
    let mut w = Writer {
        text: String::new(),
    };
    // The word records the fields use, each copied by one routine.
    let mut words: Vec<WordRecord> = Vec::new();
    for kind in &c.kinds {
        let rs: Vec<&WordRecord> = match kind {
            Kind::Word(r, _) => vec![r],
            Kind::Words(l) => vec![&l.word],
            Kind::Outcome { members, .. } => members.iter().map(|(_, r)| r).collect(),
            _ => continue,
        };
        for r in rs {
            if !words.iter().any(|x| x.record == r.record) {
                words.push(r.clone());
            }
        }
    }
    for r in &words {
        w.text.push_str(&word_routines(r));
    }
    let mut texts: Vec<String> = Vec::new();
    for kind in &c.kinds {
        if let Kind::Text { name, .. } = kind {
            if !texts.contains(name) {
                texts.push(name.clone());
                w.text.push_str(&text_routine(name));
            }
        }
    }
    w.line(&format!("procedure {name}(void) {{"));
    w.line(&format!(
        "constant COMMAND_PROGRAM__TEXT := {};",
        literal(program)
    ));
    w.line("constant COMMAND_COUNT__COUNT_I := argument_count();");
    let mut longs = String::new();
    let mut long_actions = Vec::new();
    let mut shorts = String::new();
    let mut short_actions = Vec::new();
    for (k, a) in acts.iter().enumerate() {
        for l in &a.longs {
            longs.push_str(l);
            longs.push(' ');
            long_actions.push(k);
        }
        for s in &a.shorts {
            shorts.push(*s);
            short_actions.push(k);
        }
    }
    // Each action is a character, `0` for the first (`command_action_at__count_i`).
    let table =
        |xs: &[usize]| -> String { xs.iter().map(|x| char::from(b'0' + *x as u8)).collect() };
    if !raw {
        w.line(&format!(
            "constant COMMAND_LONG_NAMES__TEXT := {};",
            literal(&longs)
        ));
        w.line(&format!(
            "constant COMMAND_LONG_ACTIONS__TEXT := {};",
            literal(&table(&long_actions))
        ));
        if !short_actions.is_empty() {
            w.line(&format!(
                "constant COMMAND_SHORT_LETTERS__TEXT := {};",
                literal(&shorts)
            ));
            w.line(&format!(
                "constant COMMAND_SHORT_ACTIONS__TEXT := {};",
                literal(&table(&short_actions))
            ));
        }
        let takes: String = acts
            .iter()
            .map(|a| match (a.takes, a.optional) {
                (false, _) => '0',
                (true, false) => '1',
                (true, true) => '2',
            })
            .collect();
        w.line(&format!(
            "constant COMMAND_TAKES__TEXT := {};",
            literal(&takes)
        ));
        if any_unsupported {
            w.line(&format!(
                "constant COMMAND_UNSUPPORTED__TEXT := {};",
                literal(&unsupported)
            ));
        }
    }
    // The record, with each field's starting value.
    w.line(&format!("variable {target} := {record} {{"));
    for (k, field) in cmd.fields.iter().enumerate() {
        w.line(&format!("{} := {},", field.name.text, initial(c, k)));
    }
    w.line("};");
    // The positional fields.
    let positional: Vec<usize> = (0..cmd.fields.len())
        .filter(|k| cmd.fields[*k].positional)
        .collect();
    let must =
        |k: usize| cmd.fields[k].default.is_none() && c.kinds[k].single() && !c.kinds[k].nullable();
    let required = positional.iter().filter(|k| must(**k)).count();
    let optional: Vec<usize> = positional
        .iter()
        .copied()
        .filter(|k| c.kinds[*k].single() && !must(*k))
        .collect();
    // Options that must be given (`missing`).
    let demanded: Vec<usize> = (0..cmd.fields.len())
        .filter(|k| !cmd.fields[*k].positional && cmd.fields[*k].missing.is_some())
        .collect();
    let obsolete = cmd.fields.iter().any(|fd| fd.obsolete.is_some());
    let negative = !obsolete && !shorts.chars().any(|s| s.is_ascii_digit());
    w.line("variable command_pass__count_i range 1__count_i .. 3__count_i := 1__count_i;");
    w.line("variable command_k__count_i range 0 .. 2_147_483_647__count_i := 0;");
    w.line("variable command_j__count_i range 0 .. 65_536__count_i := 0;");
    w.line(&format!(
        "variable command_ended__flag := {};",
        if raw { "true" } else { "false" }
    ));
    w.line("variable command_found__count_i range 0 .. 2_147_483_647__count_i := 0;");
    w.line("variable command_spare__count_i range 0 .. 2_147_483_647__count_i := 0;");
    w.line("variable command_listed__count_i range 0 .. 2_147_483_647__count_i := 0;");
    w.line("variable command_slot__count_i range 0 .. 1_000__count_i := 0;");
    for k in &optional {
        w.line(&format!("variable command_fill_{k}__flag := false;"));
    }
    for k in &demanded {
        w.line(&format!("variable command_given_{k}__flag := false;"));
    }
    w.line("start loop_command_passes if command_pass__count_i < 3__count_i {");
    w.line("-- decreases 3__count_i - command_pass__count_i;");
    w.line("start loop_command_words if command_k__count_i < COMMAND_COUNT__COUNT_I {");
    w.line("-- decreases ((COMMAND_COUNT__COUNT_I - command_k__count_i) * 65_537__count_i) - command_j__count_i;");
    w.line("variable command_action__count_i range -1__count_i .. 255__count_i := -1__count_i;");
    w.line("variable command_at__count_i range 0 .. 2_147_483_647__count_i := command_k__count_i;");
    w.line("variable command_from__count_i range 0 .. 65_536__count_i := 0;");
    // Whether an option whose value may be left off (`bare`) was.
    w.line("variable command_bare__flag := false;");
    // In a cluster of option letters.
    w.line("start context_command_word if command_j__count_i > 0 {");
    if short_actions.is_empty() {
        // No option has a letter: the first letter is refused.
        w.line("command_write_invalid_option(COMMAND_PROGRAM__TEXT, argument(command_k__count_i)[first + command_j__count_i]);");
        w.line(&format!("return {usage};"));
    } else {
        w.line("constant COMMAND_LETTER__BYTE := argument(command_k__count_i)[first + command_j__count_i];");
        w.line("constant COMMAND_SHORT__COUNT_I := command_short_action__count_i(COMMAND_LETTER__BYTE, COMMAND_SHORT_LETTERS__TEXT, COMMAND_SHORT_ACTIONS__TEXT);");
        if let Some(a) = obsolete_action {
            // A digit in a cluster that no option is named by starts the
            // older form's number, which takes the rest of the word, as
            // GNU's `fold -s12` is `-s -12` (LN-2125).
            w.line("start context_command_digit if (COMMAND_SHORT__COUNT_I < 0) and command_digit__flag(COMMAND_LETTER__BYTE) {");
            w.line(&format!(
                "command_action__count_i := {};",
                number(a as i128, "count_i")
            ));
            w.line("command_from__count_i := command_j__count_i;");
            w.line("command_j__count_i := 0;");
            w.line("command_k__count_i := command_k__count_i + 1__count_i;");
            w.line("leave context_command_word;");
            w.line("} end context_command_digit;");
        }
        w.line("start context_command_known if COMMAND_SHORT__COUNT_I < 0 {");
        w.line("command_write_invalid_option(COMMAND_PROGRAM__TEXT, COMMAND_LETTER__BYTE);");
        w.line(&format!("return {usage};"));
        w.line("} end context_command_known;");
        if any_unsupported {
            w.line("start context_command_unsupported if COMMAND_UNSUPPORTED__TEXT[first + COMMAND_SHORT__COUNT_I] == \"1\" {");
            w.line(
                "command_write_unsupported_letter(COMMAND_PROGRAM__TEXT, COMMAND_LETTER__BYTE);",
            );
            w.line(&format!("return {usage};"));
            w.line("} end context_command_unsupported;");
        }
        w.line("command_action__count_i := COMMAND_SHORT__COUNT_I;");
        w.line("start context_command_value if COMMAND_TAKES__TEXT[first + COMMAND_SHORT__COUNT_I] == \"0\" {");
        w.line("command_j__count_i := command_j__count_i + 1__count_i;");
        w.line("start context_command_cluster if command_j__count_i == argument(command_k__count_i).capacity() {");
        w.line("command_j__count_i := 0;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_cluster;");
        w.line("} end context_command_cluster;");
        w.line("leave context_command_value;");
        w.line("} else if (command_j__count_i + 1__count_i) < argument(command_k__count_i).capacity() {");
        w.line("command_from__count_i := command_j__count_i + 1__count_i;");
        w.line("command_j__count_i := 0;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_value;");
        // A value that may be left off is never the next word.
        w.line("} else if COMMAND_TAKES__TEXT[first + COMMAND_SHORT__COUNT_I] == \"2\" {");
        w.line("command_bare__flag := true;");
        w.line("command_j__count_i := 0;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_value;");
        w.line("} else if (command_k__count_i + 1__count_i) < COMMAND_COUNT__COUNT_I {");
        w.line("command_at__count_i := command_k__count_i + 1__count_i;");
        w.line("command_j__count_i := 0;");
        w.line("command_k__count_i := command_k__count_i + 2__count_i;");
        w.line("leave context_command_value;");
        w.line("} else {");
        w.line("command_write_missing_letter(COMMAND_PROGRAM__TEXT, COMMAND_LETTER__BYTE);");
        w.line(&format!("return {usage};"));
        w.line("}");
        w.line("end context_command_value;");
        w.line("leave context_command_word;");
    }
    w.line("} else {");
    w.line(&format!(
        "constant COMMAND_KIND__COUNT_I := command_word_kind__count_i(argument(command_k__count_i), command_ended__flag, {obsolete}, {negative});"
    ));
    w.line("start context_command_kind if COMMAND_KIND__COUNT_I == 0 {");
    // A positional word: counted, then stored.
    if cmd.options == Options::BeforeOperands {
        // The first positional word ends the options, as `--` does
        // (LN-2121).
        w.line("command_ended__flag := true;");
    }
    w.line("start context_command_positional if command_pass__count_i == 1__count_i {");
    w.line("command_found__count_i := command_found__count_i + 1__count_i;");
    w.line("leave context_command_positional;");
    w.line("} end context_command_positional;");
    w.line("start context_command_store if command_pass__count_i == 2__count_i {");
    if positional.is_empty() {
        w.line(&format!(
            "{extra_write}(COMMAND_PROGRAM__TEXT, argument(command_k__count_i));"
        ));
        w.line(&format!("return {usage};"));
    } else {
        // A loop when a field may be skipped, else a context (L0307).
        let loops = positional.iter().any(|k| {
            optional.contains(k) || matches!(c.kinds[*k], Kind::Words(_) | Kind::Numbers(_))
        });
        let slot = if loops {
            w.line("start loop_command_slot if command_slot__count_i < 1_000__count_i {");
            w.line("-- decreases 1_000__count_i - command_slot__count_i;");
            "loop_command_slot"
        } else {
            w.line("start context_command_slot {");
            "context_command_slot"
        };
        for (n, k) in positional.iter().enumerate() {
            let tag = format!("p{k}");
            w.line(&format!(
                "start context_command_slot_{k} if command_slot__count_i == {} {{",
                number(n as i128, "count_i")
            ));
            if optional.contains(k) {
                w.line(&format!(
                    "start context_command_skip_{k} if not command_fill_{k}__flag {{"
                ));
                w.line("command_slot__count_i := command_slot__count_i + 1__count_i;");
                w.line(&format!("restart {slot};"));
                w.line(&format!("}} end context_command_skip_{k};"));
            }
            let is_list = matches!(c.kinds[*k], Kind::Words(_) | Kind::Numbers(_));
            if is_list {
                w.line(&format!(
                "start context_command_done_{k} if command_listed__count_i >= command_spare__count_i {{"
            ));
                w.line("command_slot__count_i := command_slot__count_i + 1__count_i;");
                w.line(&format!("restart {slot};"));
                w.line(&format!("}} end context_command_done_{k};"));
            }
            store(
                &mut w,
                c,
                *k,
                &target,
                "argument(command_k__count_i)",
                "argument(command_k__count_i).capacity()",
                usage,
                &tag,
            );
            if is_list {
                w.line("command_listed__count_i := command_listed__count_i + 1__count_i;");
            } else {
                w.line("command_slot__count_i := command_slot__count_i + 1__count_i;");
            }
            w.line(&format!("leave {slot};"));
            w.line(&format!("}} end context_command_slot_{k};"));
        }
        w.line(&format!(
            "{extra_write}(COMMAND_PROGRAM__TEXT, argument(command_k__count_i));"
        ));
        w.line(&format!("return {usage};"));
        w.line(&format!("}} end {slot};"));
        w.line("leave context_command_store;");
    }
    w.line("} end context_command_store;");
    w.line("command_k__count_i := command_k__count_i + 1__count_i;");
    w.line("restart loop_command_words;");
    w.line("} else if COMMAND_KIND__COUNT_I == 1__count_i {");
    w.line("command_j__count_i := 1__count_i;");
    w.line("restart loop_command_words;");
    w.line("} else if COMMAND_KIND__COUNT_I == 2__count_i {");
    w.line("command_ended__flag := true;");
    w.line("command_k__count_i := command_k__count_i + 1__count_i;");
    w.line("restart loop_command_words;");
    w.line("} else if COMMAND_KIND__COUNT_I == 4__count_i {");
    match obsolete_action {
        Some(a) => w.line(&format!(
            "command_action__count_i := {};",
            number(a as i128, "count_i")
        )),
        None => w.line("command_action__count_i := -1__count_i;"),
    }
    w.line("command_from__count_i := 1__count_i;");
    w.line("command_k__count_i := command_k__count_i + 1__count_i;");
    w.line("leave context_command_kind;");
    w.line("} else {");
    if raw {
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_kind;");
    } else {
        w.line("constant COMMAND_END__COUNT_I := command_name_end__count_i(argument(command_k__count_i));");
        w.line("constant COMMAND_LONG__COUNT_I := command_long_match__count_i(argument(command_k__count_i), COMMAND_LONG_NAMES__TEXT, COMMAND_LONG_ACTIONS__TEXT);");
        w.line("start context_command_long if COMMAND_LONG__COUNT_I == -1__count_i {");
        w.line("command_write_unrecognized(COMMAND_PROGRAM__TEXT, argument(command_k__count_i));");
        w.line(&format!("return {usage};"));
        w.line("} else if COMMAND_LONG__COUNT_I == -2__count_i {");
        w.line("command_write_ambiguous(COMMAND_PROGRAM__TEXT, argument(command_k__count_i), COMMAND_LONG_NAMES__TEXT);");
        w.line(&format!("return {usage};"));
        w.line("} else {");
        w.line("command_action__count_i := command_action_at__count_i(COMMAND_LONG_ACTIONS__TEXT, COMMAND_LONG__COUNT_I);");
        if any_unsupported {
            w.line("start context_command_unsupported_long if COMMAND_UNSUPPORTED__TEXT[first + command_action__count_i] == \"1\" {");
            w.line("command_write_unsupported_long(COMMAND_PROGRAM__TEXT, COMMAND_LONG_NAMES__TEXT, COMMAND_LONG__COUNT_I);");
            w.line(&format!("return {usage};"));
            w.line("} end context_command_unsupported_long;");
        }
        w.line("start context_command_long_value if COMMAND_TAKES__TEXT[first + command_action__count_i] == \"0\" {");
        w.line("start context_command_no_value if COMMAND_END__COUNT_I < argument(command_k__count_i).capacity() {");
        w.line("command_write_long_problem(COMMAND_PROGRAM__TEXT, COMMAND_LONG_NAMES__TEXT, COMMAND_LONG__COUNT_I, \"doesn't allow an argument\");");
        w.line(&format!("return {usage};"));
        w.line("} end context_command_no_value;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_long_value;");
        w.line("} else if COMMAND_END__COUNT_I < argument(command_k__count_i).capacity() {");
        w.line("command_from__count_i := COMMAND_END__COUNT_I + 1__count_i;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_long_value;");
        w.line("} else if COMMAND_TAKES__TEXT[first + command_action__count_i] == \"2\" {");
        w.line("command_bare__flag := true;");
        w.line("command_k__count_i := command_k__count_i + 1__count_i;");
        w.line("leave context_command_long_value;");
        w.line("} else if (command_k__count_i + 1__count_i) < COMMAND_COUNT__COUNT_I {");
        w.line("command_at__count_i := command_k__count_i + 1__count_i;");
        w.line("command_k__count_i := command_k__count_i + 2__count_i;");
        w.line("leave context_command_long_value;");
        w.line("} else {");
        w.line("command_write_long_problem(COMMAND_PROGRAM__TEXT, COMMAND_LONG_NAMES__TEXT, COMMAND_LONG__COUNT_I, \"requires an argument\");");
        w.line(&format!("return {usage};"));
        w.line("}");
        w.line("end context_command_long_value;");
        w.line("leave context_command_long;");
        w.line("}");
        w.line("end context_command_long;");
        w.line("leave context_command_kind;");
    }
    w.line("}");
    w.line("end context_command_kind;");
    w.line("leave context_command_word;");
    w.line("}");
    w.line("end context_command_word;");
    // What the option does, in the first pass.
    let view = "argument(command_at__count_i)[first + command_from__count_i .. last]".to_string();
    let length = "argument(command_at__count_i).capacity() - command_from__count_i".to_string();
    for (a, act) in acts.iter().enumerate() {
        w.line(&format!(
            "start context_command_act_{a} if (command_pass__count_i == 1__count_i) and (command_action__count_i == {}) {{",
            number(a as i128, "count_i")
        ));
        match &act.act {
            Act::Field(k) => {
                if demanded.contains(k) {
                    w.line(&format!("command_given_{k}__flag := true;"));
                }
                if let Some(m) = &cmd.fields[*k].chooses {
                    if let Some((j, member)) = chosen(c, &m.text) {
                        w.line(&format!(
                            "{target}.{} := {member};",
                            cmd.fields[j].name.text
                        ));
                    }
                }
                if let Some(b) = &cmd.fields[*k].bare {
                    let field = format!("{target}.{}", cmd.fields[*k].name.text);
                    w.line(&format!(
                        "start context_command_bare_{a} if command_bare__flag {{"
                    ));
                    let value = bare_value(c, *k, b);
                    match &c.kinds[*k] {
                        Kind::Words(ListRecord {
                            items,
                            count,
                            capacity,
                            ..
                        })
                        | Kind::Numbers(NumberList {
                            items,
                            count,
                            capacity,
                            ..
                        }) => {
                            w.line(&format!(
                                "start context_command_bare_full_{a} if {field}.{count} >= {} {{",
                                number(*capacity, "count_i")
                            ));
                            w.line(&format!(
                                "{}(COMMAND_PROGRAM__TEXT, {});",
                                usage_writer(c),
                                literal(&format!(
                                    "{} given more than {capacity} times",
                                    shown(c, *k)
                                ))
                            ));
                            w.line(&format!("return {usage};"));
                            w.line(&format!("}} end context_command_bare_full_{a};"));
                            w.line(&format!(
                                "{field}.{items}[first + {field}.{count}] := {value};"
                            ));
                            w.line(&format!("{field}.{count} := {field}.{count} + 1__count_i;"));
                        }
                        _ => w.line(&format!("{field} := {value};")),
                    }
                    w.line(&format!("leave context_command_act_{a};"));
                    w.line(&format!("}} end context_command_bare_{a};"));
                }
                store(
                    &mut w,
                    c,
                    *k,
                    &target,
                    &view,
                    &length,
                    usage,
                    &format!("a{a}"),
                )
            }
            Act::Member(k, m) => {
                w.line(&format!("{target}.{} := {m};", cmd.fields[*k].name.text));
            }
            Act::Outcome(k, m) => {
                let field = format!("{target}.{}", cmd.fields[*k].name.text);
                if let Some((conflict, _)) = &cmd.fields[*k].conflict {
                    w.line(&format!(
                        "start context_command_conflict_{a} if command_given_{k}__flag {{"
                    ));
                    w.line(&format!(
                        "{}(COMMAND_PROGRAM__TEXT, {});",
                        usage_writer(c),
                        literal(conflict)
                    ));
                    w.line(&format!("return {usage};"));
                    w.line(&format!("}} end context_command_conflict_{a};"));
                }
                if demanded.contains(k) {
                    w.line(&format!("command_given_{k}__flag := true;"));
                }
                if let Kind::Outcome { members, .. } = &c.kinds[*k] {
                    if let Some((member, record)) =
                        members.iter().find(|(x, _)| x.eq_ignore_ascii_case(m))
                    {
                        w.line(&format!(
                            "start context_command_long_a{a} if ({length}) > {} {{",
                            number(record.capacity, "count_i")
                        ));
                        w.line(&format!(
                            "{}(COMMAND_PROGRAM__TEXT, {});",
                            usage_writer(c),
                            literal(&format!(
                                "argument longer than {} bytes for {}",
                                record.capacity,
                                outcome_shown(c, *k, m)
                            ))
                        ));
                        w.line(&format!("return {usage};"));
                        w.line(&format!("}} end context_command_long_a{a};"));
                        w.line(&format!(
                            "{field} := {member}(command_word_of_{r}__{r}({view}));",
                            r = record.record
                        ));
                    }
                }
            }
            Act::Adds(k, j) => {
                let field = format!("{target}.{}", cmd.fields[*k].name.text);
                if let Kind::Words(ListRecord {
                    items,
                    count,
                    capacity,
                    word: record,
                    ..
                }) = &c.kinds[*k]
                {
                    w.line(&format!(
                        "start context_command_adds_full_{a} if {field}.{count} >= {} {{",
                        number(*capacity, "count_i")
                    ));
                    w.line(&format!(
                        "{}(COMMAND_PROGRAM__TEXT, {});",
                        usage_writer(c),
                        literal(&format!(
                            "{} given more than {capacity} times",
                            shown(c, *k)
                        ))
                    ));
                    w.line(&format!("return {usage};"));
                    w.line(&format!("}} end context_command_adds_full_{a};"));
                    w.line(&format!(
                        "{field}.{items}[first + {field}.{count}] := command_text_word_of_{r}__{r}({});",
                        literal(&cmd.fields[*k].adds[*j].word),
                        r = record.record
                    ));
                    w.line(&format!("{field}.{count} := {field}.{count} + 1__count_i;"));
                }
            }
            // Refused where its name is read.
            Act::Unsupported => {}
            Act::Help => {
                for line in help_lines(c, program) {
                    w.line(&format!("write_output({});", literal(&format!("{line}\n"))));
                }
                w.line(&format!("return {success};"));
            }
            Act::Version => {
                w.line(&format!(
                    "write_output({});",
                    literal(&format!("{version}\n"))
                ));
                w.line(&format!("return {success};"));
            }
        }
        if !matches!(act.act, Act::Help | Act::Version) {
            w.line(&format!("leave context_command_act_{a};"));
        }
        w.line(&format!("}} end context_command_act_{a};"));
    }
    w.line("restart loop_command_words;");
    w.line("} end loop_command_words;");
    // Between the passes: which positional fields the words fill.
    w.line("start context_command_between if command_pass__count_i == 1__count_i {");
    for k in &demanded {
        let (message, _) = cmd.fields[*k].missing.clone().unwrap_or_default();
        w.line(&format!(
            "start context_command_given_{k} if not command_given_{k}__flag {{"
        ));
        w.line(&format!(
            "{usage_write}(COMMAND_PROGRAM__TEXT, {});",
            literal(&message)
        ));
        w.line(&format!("return {usage};"));
        w.line(&format!("}} end context_command_given_{k};"));
    }
    w.line(&format!(
        "start context_command_missing if command_found__count_i < {} {{",
        number(required as i128, "count_i")
    ));
    w.line(&format!(
        "{usage_write}(COMMAND_PROGRAM__TEXT, \"missing operand\");"
    ));
    w.line(&format!("return {usage};"));
    w.line("} end context_command_missing;");
    w.line(&format!(
        "command_spare__count_i := command_found__count_i - {};",
        number(required as i128, "count_i")
    ));
    for k in &optional {
        w.line(&format!(
            "command_fill_{k}__flag := command_spare__count_i > 0;"
        ));
        w.line(&format!(
            "start context_command_fill_{k} if command_fill_{k}__flag {{"
        ));
        w.line("command_spare__count_i := command_spare__count_i - 1__count_i;");
        w.line(&format!("leave context_command_fill_{k};"));
        w.line(&format!("}} end context_command_fill_{k};"));
    }
    w.line("leave context_command_between;");
    w.line("} end context_command_between;");
    w.line("command_pass__count_i := command_pass__count_i + 1__count_i;");
    w.line("command_k__count_i := 0;");
    w.line("command_j__count_i := 0;");
    w.line(&format!(
        "command_ended__flag := {};",
        if raw { "true" } else { "false" }
    ));
    w.line("restart loop_command_passes;");
    w.line("} end loop_command_passes;");
    // Repeated words that none filled take their default.
    for k in &positional {
        if let (Kind::Words(l), Some(Default::Text(s, _))) = (&c.kinds[*k], &cmd.fields[*k].default)
        {
            let field = format!("{target}.{}", cmd.fields[*k].name.text);
            w.line(&format!(
                "start context_command_default_{k} if {field}.{} == 0 {{",
                l.count
            ));
            w.line(&format!(
                "{field}.{}[first] := command_text_word_of_{r}__{r}({});",
                l.items,
                literal(s),
                r = l.word.record
            ));
            w.line(&format!("{field}.{} := 1__count_i;", l.count));
            w.line(&format!("leave context_command_default_{k};"));
            w.line(&format!("}} end context_command_default_{k};"));
        }
    }
    w.line(&format!("return {renamed}({target});"));
    w.line(&format!("}} end {name};"));
    w.text
}
