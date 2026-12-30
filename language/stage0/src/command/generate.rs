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

use super::{Checked, Default, Kind, ListRecord, WordRecord};
use crate::ast::Function;

/// One thing an option does: set a field, choose a member, or write help
/// or the version.
#[derive(Debug, Clone)]
enum Act {
    Field(usize),
    Member(usize, String),
    Help,
    Version,
}

#[derive(Debug, Clone)]
struct Action {
    act: Act,
    shorts: Vec<char>,
    longs: Vec<String>,
    takes: bool,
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
                for m in &f.members {
                    out.push(Action {
                        act: Act::Member(k, m.name.text.clone()),
                        shorts: m.names.shorts.iter().map(|(s, _)| *s).collect(),
                        longs: m.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                        takes: false,
                    });
                }
            }
            kind => out.push(Action {
                act: Act::Field(k),
                shorts: f.names.shorts.iter().map(|(s, _)| *s).collect(),
                longs: f.names.longs.iter().map(|(l, _)| l.clone()).collect(),
                takes: kind.takes_value(),
            }),
        }
    }
    if !out.is_empty() {
        out.push(Action {
            act: Act::Help,
            shorts: Vec::new(),
            longs: vec!["help".into()],
            takes: false,
        });
        out.push(Action {
            act: Act::Version,
            shorts: Vec::new(),
            longs: vec!["version".into()],
            takes: false,
        });
    }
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
        let p = placeholder(c, k);
        match &c.kinds[k] {
            Kind::Words(_) => usage.push_str(&format!(" [{p}]...")),
            Kind::Whole {
                nullable: false, ..
            }
            | Kind::Word(_, false)
                if f.default.is_none() =>
            {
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
            if let Some(v) = value {
                if a.longs.is_empty() {
                    left.push_str(&format!(" {v}"));
                } else {
                    left.push_str(&format!("={v}"));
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
        "function command_word_of_{r}__{r}(word__byte[]) {{
    variable made__{r} := {r} {{
        {bytes} := {{ all := 0x00 }},
        {size} := word__byte.capacity(),
    }};
    start loop_copy for byte__byte in word__byte {{
        made__{r}.{bytes}[first + loop_copy.restarts()] := byte__byte;
        restart loop_copy;
    }} end loop_copy;
    return made__{r};
}} end command_word_of_{r}__{r};

function command_text_word_of_{r}__{r}(word__text[]) {{
    variable made__{r} := {r} {{
        {bytes} := {{ all := 0x00 }},
        {size} := word__text.used(),
    }};
    start loop_copy for symbol__character in word__text {{
        made__{r}.{bytes}[first + loop_copy.restarts()] := to_byte(symbol__character);
        restart loop_copy;
    }} end loop_copy;
    return made__{r};
}} end command_text_word_of_{r}__{r};
",
        bytes = w.bytes,
        size = w.size,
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
            "command_write_usage(COMMAND_PROGRAM__TEXT, {});",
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
        Kind::Choice(..) => {}
        Kind::Whole {
            unit, low, high, ..
        } => {
            let value = format!("COMMAND_VALUE_{}__COUNT_I_N", tag.to_ascii_uppercase());
            w.line(&format!("start context_command_whole_{tag} {{"));
            w.line(&format!(
                "constant {value} := command_number__count_i_n({word});"
            ));
            w.line(&format!("start context_command_read_{tag} on {value} {{"));
            w.line("null {");
            w.line(&format!(
                "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
                literal(&message)
            ));
            w.line(&format!("return {usage};"));
            w.line("}");
            w.line("not null {");
            w.line(&format!(
                "start context_command_range_{tag} if ({value} < {}) or ({value} > {}) {{",
                number(*low, "count_i"),
                number(*high, "count_i")
            ));
            w.line(&format!(
                "command_write_invalid_value(COMMAND_PROGRAM__TEXT, {}, {word});",
                literal(&message)
            ));
            w.line(&format!("return {usage};"));
            w.line(&format!("}} end context_command_range_{tag};"));
            if unit == "count_i" {
                w.line(&format!("{field} := {value};"));
            } else {
                w.line(&format!("{field} := {value} * 1__{unit};"));
            }
            w.line(&format!("leave context_command_read_{tag};"));
            w.line("}");
            w.line(&format!("}} end context_command_read_{tag};"));
            w.line(&format!("leave context_command_whole_{tag};"));
            w.line(&format!("}} end context_command_whole_{tag};"));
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
                "command_write_usage(COMMAND_PROGRAM__TEXT, {});",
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
    let raw = acts.is_empty();
    let mut w = Writer {
        text: String::new(),
    };
    // The word records the fields use, each copied by one routine.
    let mut words: Vec<WordRecord> = Vec::new();
    for kind in &c.kinds {
        let r = match kind {
            Kind::Word(r, _) => r,
            Kind::Words(l) => &l.word,
            _ => continue,
        };
        if !words.iter().any(|x| x.record == r.record) {
            words.push(r.clone());
        }
    }
    for r in &words {
        w.text.push_str(&word_routines(r));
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
            .map(|a| if a.takes { '1' } else { '0' })
            .collect();
        w.line(&format!(
            "constant COMMAND_TAKES__TEXT := {};",
            literal(&takes)
        ));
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
    let required = positional
        .iter()
        .filter(|k| {
            let fd = &cmd.fields[**k];
            fd.default.is_none()
                && matches!(
                    c.kinds[**k],
                    Kind::Whole {
                        nullable: false,
                        ..
                    } | Kind::Word(_, false)
                )
        })
        .count();
    let optional: Vec<usize> = positional
        .iter()
        .copied()
        .filter(|k| {
            let fd = &cmd.fields[*k];
            !matches!(c.kinds[*k], Kind::Words(_))
                && !(fd.default.is_none()
                    && matches!(
                        c.kinds[*k],
                        Kind::Whole {
                            nullable: false,
                            ..
                        } | Kind::Word(_, false)
                    ))
        })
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
    w.line("start loop_command_passes if command_pass__count_i < 3__count_i {");
    w.line("-- decreases 3__count_i - command_pass__count_i;");
    w.line("start loop_command_words if command_k__count_i < COMMAND_COUNT__COUNT_I {");
    w.line("-- decreases ((COMMAND_COUNT__COUNT_I - command_k__count_i) * 65_537__count_i) - command_j__count_i;");
    w.line("variable command_action__count_i range -1__count_i .. 255__count_i := -1__count_i;");
    w.line("variable command_at__count_i range 0 .. 2_147_483_647__count_i := command_k__count_i;");
    w.line("variable command_from__count_i range 0 .. 65_536__count_i := 0;");
    // In a cluster of option letters.
    w.line("start context_command_word if command_j__count_i > 0 {");
    if short_actions.is_empty() {
        // No option has a letter: the first letter is refused.
        w.line("command_write_invalid_option(COMMAND_PROGRAM__TEXT, argument(command_k__count_i)[first + command_j__count_i]);");
        w.line(&format!("return {usage};"));
    } else {
        w.line("constant COMMAND_LETTER__BYTE := argument(command_k__count_i)[first + command_j__count_i];");
        w.line("constant COMMAND_SHORT__COUNT_I := command_short_action__count_i(COMMAND_LETTER__BYTE, COMMAND_SHORT_LETTERS__TEXT, COMMAND_SHORT_ACTIONS__TEXT);");
        w.line("start context_command_known if COMMAND_SHORT__COUNT_I < 0 {");
        w.line("command_write_invalid_option(COMMAND_PROGRAM__TEXT, COMMAND_LETTER__BYTE);");
        w.line(&format!("return {usage};"));
        w.line("} end context_command_known;");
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
    w.line("start context_command_positional if command_pass__count_i == 1__count_i {");
    w.line("command_found__count_i := command_found__count_i + 1__count_i;");
    w.line("leave context_command_positional;");
    w.line("} end context_command_positional;");
    w.line("start context_command_store if command_pass__count_i == 2__count_i {");
    if positional.is_empty() {
        w.line("command_write_extra(COMMAND_PROGRAM__TEXT, argument(command_k__count_i));");
        w.line(&format!("return {usage};"));
    } else {
        w.line("start loop_command_slot if command_slot__count_i < 1_000__count_i {");
        w.line("-- decreases 1_000__count_i - command_slot__count_i;");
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
                w.line("restart loop_command_slot;");
                w.line(&format!("}} end context_command_skip_{k};"));
            }
            let is_list = matches!(c.kinds[*k], Kind::Words(_));
            if is_list {
                w.line(&format!(
                "start context_command_done_{k} if command_listed__count_i >= command_spare__count_i {{"
            ));
                w.line("command_slot__count_i := command_slot__count_i + 1__count_i;");
                w.line("restart loop_command_slot;");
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
            w.line("leave loop_command_slot;");
            w.line(&format!("}} end context_command_slot_{k};"));
        }
        w.line("command_write_extra(COMMAND_PROGRAM__TEXT, argument(command_k__count_i));");
        w.line(&format!("return {usage};"));
        w.line("} end loop_command_slot;");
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
    let obsolete_action = acts.iter().position(|a| match a.act {
        Act::Field(k) => cmd.fields[k].obsolete.is_some(),
        _ => false,
    });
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
            Act::Field(k) => store(
                &mut w,
                c,
                *k,
                &target,
                &view,
                &length,
                usage,
                &format!("a{a}"),
            ),
            Act::Member(k, m) => {
                w.line(&format!("{target}.{} := {m};", cmd.fields[*k].name.text));
            }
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
    w.line(&format!(
        "start context_command_missing if command_found__count_i < {} {{",
        number(required as i128, "count_i")
    ));
    w.line("command_write_usage(COMMAND_PROGRAM__TEXT, \"missing operand\");");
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
