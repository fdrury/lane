//! Name structure rules (R1, R3, R29, R31, R39).
//!
//! A value name is `description__unit`, plus endings (design notes 4.1):
//! - the words before the single `__` are free description (`indicated`);
//! - everything after it is the unit, in its plural form (R74), e.g.
//!   `metres_per_second`; some units name the type too (`count`, R44), and
//!   a choice or record value carries its type as the unit (`kind__gate`);
//! - a number's name ends with its representation letter (`_i`, `_q`,
//!   `_r`, `_f`, R70), a nullable value with `_n`, always last
//!   (`best__position_i_n`, R82), and a collection with its kind
//!   (`_queue`, `_set`, `_map`).
//!
//! Every value's name has `__` and a unit (L0406, LN-380); only
//! contexts, dimensions, types, and procedures that give nothing are
//! named without one.

use crate::diag::Diagnostic;
use crate::span::Span;

pub const CONTEXT_PREFIX: &str = "context_";

/// A context that loops, one a `restart` names, is named `loop_x`; any
/// other `context_x` (R39, LN-311, LN-1012). Both prefixes are reserved
/// for contexts.
pub const LOOP_PREFIX: &str = "loop_";

/// Check basic shape rules shared by every kind of name.
pub fn check_shape(text: &str, span: Span, diags: &mut Vec<Diagnostic>) -> bool {
    let bad = |msg: &str, diags: &mut Vec<Diagnostic>| {
        diags.push(
            Diagnostic::error("L0403", span, format!("malformed name `{text}`: {msg}"))
                .with_help("use snake_case words, with one `__` before the unit"),
        );
        false
    };
    if text.ends_with('_') {
        return bad("it ends with `_`", diags);
    }
    if text.contains("___") {
        return bad("it contains `___`", diags);
    }
    if text.matches("__").count() > 1 {
        return bad("it contains more than one `__`", diags);
    }
    if let Some((_, unit)) = text.split_once("__") {
        if unit.is_empty() {
            return bad("the unit after `__` is empty", diags);
        }
    }
    true
}

pub fn is_context_name(norm: &str) -> bool {
    norm.starts_with(CONTEXT_PREFIX) && norm.len() > CONTEXT_PREFIX.len()
}

pub fn is_loop_name(norm: &str) -> bool {
    norm.starts_with(LOOP_PREFIX) && norm.len() > LOOP_PREFIX.len()
}

/// The edit distance between two words, a swap of two neighbouring
/// letters counting one (`restrat` is one from `restart`), for "did you
/// mean" (LN-1645).
pub fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut d = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for (i, row) in d.iter_mut().enumerate() {
        row[0] = i;
    }
    for j in 0..=b.len() {
        d[0][j] = j;
    }
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            let mut v = (d[i - 1][j] + 1)
                .min(d[i][j - 1] + 1)
                .min(d[i - 1][j - 1] + cost);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                v = v.min(d[i - 2][j - 2] + 1);
            }
            d[i][j] = v;
        }
    }
    d[a.len()][b.len()]
}

/// The prefix of a name reserved for contexts, `context_` or `loop_`, if
/// it starts with one. A value whose description is the word itself,
/// `loop__count_i`, has `__` there, not the prefix.
pub fn context_prefix(norm: &str) -> Option<&'static str> {
    [CONTEXT_PREFIX, LOOP_PREFIX]
        .into_iter()
        .find(|p| norm.starts_with(p) && !norm[p.len()..].starts_with('_'))
}

/// A type's name is lower case, records, choices, outcomes, and named
/// text types alike (`wheel_state`, R31, LN-1317), as it is where it is a
/// value's unit (`front__wheel_state`). Names ignore case (R28), so a
/// capital is a warning (L0906), whose help gives the lower-case name.
pub fn check_type_case(text: &str, span: Span, diags: &mut Vec<Diagnostic>) {
    if text.chars().any(|c| c.is_ascii_uppercase()) {
        diags.push(
            Diagnostic::warning("L0906", span, format!("type `{text}` should be lower case"))
                .with_help(format!("write `{}`", text.to_ascii_lowercase())),
        );
    }
}

/// Casing style (R31, LN-003): every constant is UPPER, whether known
/// when compiling or worked out while running; every other value is
/// lower, a record value included (`front__wheel_state`, R79), and so is
/// every type (`check_type_case`, LN-1317). Case has
/// no meaning to the compiler; these are warnings until the formatter
/// exists to fix them automatically.
pub fn check_case(text: &str, is_constant: bool, span: Span, diags: &mut Vec<Diagnostic>) {
    let has_lower = text.chars().any(|c| c.is_ascii_lowercase());
    let has_upper = text.chars().any(|c| c.is_ascii_uppercase());
    if is_constant && has_lower {
        diags.push(
            Diagnostic::warning(
                "L0901",
                span,
                format!("constant `{text}` should be UPPER_SNAKE_CASE"),
            )
            .with_help(format!("write `{}`", text.to_ascii_uppercase())),
        );
    } else if !is_constant && has_upper {
        diags.push(
            Diagnostic::warning(
                "L0902",
                span,
                format!("`{text}` should be lower snake_case"),
            )
            .with_help(format!("write `{}`", text.to_ascii_lowercase())),
        );
    }
}

/// Units whose values are not numbers, so they carry no representation
/// letter (R70).
pub const NON_NUMERIC_UNITS: &[&str] = &[
    "flag",
    "character",
    "text",
    "bits8",
    "bits16",
    "bits32",
    "bits64",
    "byte",
];

/// Does the name hold plain text (its unit is `text`, LN-195)? A
/// `__character` array is a plain array.
pub fn is_text_unit(norm: &str) -> bool {
    unit(norm) == Some("text")
}

/// The unit of a value name: everything after `__`.
pub fn unit(norm: &str) -> Option<&str> {
    norm.split_once("__").map(|(_, u)| u)
}

/// Whether a value's name says it holds a position, a whole number in the
/// built-in unit `index` (LN-1013): `at__index_i`, `found__index_i_n`.
pub fn is_index_name(norm: &str) -> bool {
    let Some(u) = unit(norm) else {
        return false;
    };
    collection(u).is_none() && number_unit(u) == Some("index") && letter(u) == Some('i')
}

/// The measurement unit of a number's unit (R3, R96): `metres` in
/// `metres_i`, `metres_q`, or nullable `metres_i_n`. `None` for a unit that
/// isn't a number's (flags, text, bit patterns, records, collections).
pub fn number_unit(unit: &str) -> Option<&str> {
    split_letter(unit).map(|(base, _)| base)
}

/// A unit's representation letter (`i` in `metres_i` and in nullable
/// `metres_i_n`), if it ends like a number's.
pub fn letter(unit: &str) -> Option<char> {
    split_letter(unit).map(|(_, letter)| letter)
}

/// A number's unit split into its measurement unit and its letter:
/// `metres_i_n` is `metres` and `i`. The old nullable spelling
/// (`metres_ni`) splits the same way, so that only L0409 reports it.
fn split_letter(unit: &str) -> Option<(&str, char)> {
    let plain = strip_nullable(unit);
    let (base, ending) = plain.rsplit_once('_')?;
    if base.is_empty() || NON_NUMERIC_UNITS.contains(&base) {
        return None;
    }
    let letter = match ending {
        "i" | "q" | "r" | "f" => ending,
        "ni" | "nq" | "nr" | "nf" if plain.len() == unit.len() => &ending[1..],
        _ => return None,
    };
    letter.chars().next().map(|c| (base, c))
}

/// The three kinds of collection (R92).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CollKind {
    Queue,
    Set,
    Map,
}

impl CollKind {
    pub fn word(self) -> &'static str {
        match self {
            CollKind::Queue => "queue",
            CollKind::Set => "set",
            CollKind::Map => "map",
        }
    }
}

/// A collection's unit names its kind last (R89, R95): `point_queue`,
/// `point_set`, `wire_name_to_count_i_map`. Returns the kind and what comes
/// before it (the element type, or for a map `key_to_value`).
pub fn collection(unit: &str) -> Option<(CollKind, &str)> {
    for (suffix, kind) in [
        ("_queue", CollKind::Queue),
        ("_set", CollKind::Set),
        ("_map", CollKind::Map),
    ] {
        if let Some(inner) = unit.strip_suffix(suffix) {
            if !inner.is_empty() {
                return Some((kind, inner));
            }
        }
    }
    None
}

/// The two kinds of connection between tasks (LN-502).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConnKind {
    /// The latest value, one writer, any readers, seen under logical
    /// execution time (LN-503).
    Shared,
    /// A queue of items, oldest first, one receiver, delivered at once.
    Channel,
    /// A memory-mapped register (LN-561, LN-573), named for the record a
    /// read gives, used only by `read_device` and `write_device`.
    Device,
}

impl ConnKind {
    pub fn word(self) -> &'static str {
        match self {
            ConnKind::Shared => "shared",
            ConnKind::Channel => "channel",
            ConnKind::Device => "device",
        }
    }

    /// What it is called in a message: "shared value" or "channel".
    pub fn noun(self) -> &'static str {
        match self {
            ConnKind::Shared => "shared value",
            ConnKind::Channel => "channel",
            ConnKind::Device => "device",
        }
    }
}

/// A connection's unit names its kind last, after what it carries, as a
/// collection's does (LN-512, R89): `pedal_reading_shared`,
/// `fault_event_channel`, `millimetres_i_shared`. Returns the kind and the
/// item's unit.
pub fn connection(unit: &str) -> Option<(ConnKind, &str)> {
    for (suffix, kind) in [
        ("_shared", ConnKind::Shared),
        ("_channel", ConnKind::Channel),
        ("_device", ConnKind::Device),
    ] {
        if let Some(inner) = unit.strip_suffix(suffix) {
            if !inner.is_empty() {
                return Some((kind, inner));
            }
        }
    }
    None
}

/// The connection a value name names, if any (`faults__fault_event_channel`).
pub fn connection_of(norm: &str) -> Option<(ConnKind, &str)> {
    unit(norm).and_then(connection)
}

/// The collection a value name holds, if any (`seen__point_set`).
pub fn collection_of(norm: &str) -> Option<(CollKind, &str)> {
    unit(norm).and_then(collection)
}

/// A map's key and value types: `wire_name_to_count_i` is keyed by
/// `wire_name` and holds `count_i`. The key is everything before the first
/// `_to_`, so a key type's own name can't contain `_to_`.
pub fn map_parts(inner: &str) -> Option<(&str, &str)> {
    let (key, value) = inner.split_once("_to_")?;
    (!key.is_empty() && !value.is_empty()).then_some((key, value))
}

/// A nullable unit (R82, LN-005): one marker, a final `_n`, after
/// everything else, the representation letter included (`position_i_n`,
/// `flag_n`, `point_n`). Returns the unit without the marker
/// (`position_i`, `flag`). The old spelling with `n` before the letter
/// (`position_ni`) is read the same way, so that its one error (L0409,
/// from `representation_problem`) isn't followed by others.
pub fn nullable_base(unit: &str) -> Option<String> {
    if let Some(base) = unit.strip_suffix("_n").filter(|base| !base.is_empty()) {
        return Some(base.to_string());
    }
    old_nullable_base(unit)
}

/// `position_i` for the old spelling `position_ni` (LN-005).
fn old_nullable_base(unit: &str) -> Option<String> {
    let (base, ending) = unit.rsplit_once('_')?;
    let letter = ending.strip_prefix('n')?;
    (!base.is_empty() && matches!(letter, "i" | "q" | "r" | "f"))
        .then(|| format!("{base}_{letter}"))
}

/// The unit without its final `_n`, if it has one (`position_i` for
/// `position_i_n`, and `count_i` for `count_i`).
pub fn strip_nullable(unit: &str) -> &str {
    unit.strip_suffix("_n")
        .filter(|b| !b.is_empty())
        .unwrap_or(unit)
}

/// The old nullable spelling, `n` before the letter (`_ni`, `_nq`, `_nr`,
/// `_nf`), which LN-005 replaced with a final `_n`: the name with the new
/// ending (`best__position_i_n` for `best__position_ni`), in the case it
/// was written in.
pub fn old_nullable_fix(text: &str) -> Option<String> {
    let (_, unit) = text.split_once("__")?;
    let lower = unit.to_ascii_lowercase();
    let letter = ["i", "q", "r", "f"]
        .into_iter()
        .find(|l| lower.ends_with(&format!("_n{l}")))?;
    let base = lower.strip_suffix(&format!("_n{letter}"))?;
    if base.is_empty() {
        return None;
    }
    let head = &text[..text.len() - 3];
    let upper = text.ends_with(|c: char| c.is_ascii_uppercase());
    let ending = if upper {
        format!("_{}_N", letter.to_ascii_uppercase())
    } else {
        format!("_{letter}_n")
    };
    Some(format!("{head}{ending}"))
}

/// R70: a numeric name ends with a representation letter after its unit:
/// `_i` whole number, `_q` fixed point, `_r` bounded fraction, `_f` float,
/// then `_n` if it is nullable (`_i_n`, R82). Values that aren't numbers
/// (flags, text, records, choices: `is_type` says which units are recipe
/// types) take no letter, only an optional `_n`.
/// Returns an error message, or `None` if the name is fine.
pub fn representation_problem(norm: &str, is_type: &dyn Fn(&str) -> bool) -> Option<String> {
    let (_, full) = norm.split_once("__")?;
    if is_type(full) {
        return None;
    }
    if let Some(fixed) = old_nullable_fix(norm) {
        let (_, new_unit) = fixed.split_once("__")?;
        let base = &full[..full.len() - 3];
        if is_type(base) || NON_NUMERIC_UNITS.contains(&base) {
            return Some(format!(
                "`__{base}` values aren't numbers, so they take no representation letter: a nullable one ends in `_n`, `__{base}_n`"
            ));
        }
        return Some(format!(
            "the nullable marker goes last, after the representation letter: `__{new_unit}`, not `__{full}` (LN-005)"
        ));
    }
    // A connection (LN-512) carries a value whose unit comes before its
    // kind: that unit follows the rules of a value's.
    if let Some((kind, inner)) = connection(full) {
        return representation_problem(&format!("x__{inner}"), is_type)
            .map(|p| format!("what a {} carries is named as a value is: {p}", kind.word()));
    }
    if let Some((kind, _)) = connection(strip_nullable(full)) {
        return Some(format!(
            "a connection is never null, so `__{full}` takes no `_n`: a {} connection always exists",
            kind.word()
        ));
    }
    let nullable = full.ends_with("_n");
    let unit = strip_nullable(full);
    if nullable && nullable_base(unit).is_some() {
        return Some(format!(
            "a name has one nullable marker, at the end: `__{unit}`, not `__{full}`"
        ));
    }
    if nullable && collection(unit).is_some() {
        return Some(format!(
            "a collection is never null, and its items never are (R82), so `__{full}` takes no `_n`; on an array, `_n` marks the elements, but a collection holds none that are null (`first()` and `last()` give null when it is empty)"
        ));
    }
    let (base, letter) = match unit.rsplit_once('_') {
        Some((b, l)) if l.len() == 1 => (b, Some(l)),
        _ => (unit, None),
    };
    if is_type(unit) {
        return None;
    }
    let nullable_hint = if nullable {
        ""
    } else {
        "; a nullable one ends in `_n`"
    };
    if is_type(base) {
        return letter.map(|l| format!(
            "`__{base}` is a type from a recipe (a record, choice, or named text type), not a number, so it takes no representation letter (found `_{l}`{nullable_hint})"
        ));
    }
    let non_numeric = NON_NUMERIC_UNITS.contains(&base) || NON_NUMERIC_UNITS.contains(&unit);
    match (non_numeric, letter) {
        (true, Some(l)) if NON_NUMERIC_UNITS.contains(&base) => Some(format!(
            "`__{base}` values aren't numbers, so they take no representation letter (found `_{l}`{nullable_hint})"
        )),
        (true, _) => None,
        (false, Some("i" | "q" | "r" | "f")) => None,
        (false, Some(l)) => Some(format!(
            "`_{l}` is not a representation letter; use `_i`, `_q`, or `_f` (then `_n` if nullable, `_i_n`)"
        )),
        (false, None) => {
            let marker = if nullable { "_n" } else { "" };
            // No such type is declared (LN-1479): a record, choice,
            // outcome, or text type comes from a recipe or an import.
            Some(format!(
                "no record, choice, outcome, or text type `{unit}` is declared, and a number's name ends with its representation: declare the type in a `.recipe` file or list it in the `use` line of the `.liner` that declares it, or, for a number, write `__{unit}_i{marker}` (whole), `_q` (fixed point), or `_f` (float)"
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nullable_and_type_units() {
        let types = |u: &str| u == "wheel_state" || u == "gate";
        let ok = |n: &str| representation_problem(n, &types).is_none();
        assert!(ok("best__position_i_n"));
        assert!(ok("reading__knots_q_n"));
        assert!(!ok("best__position_ni"));
        assert!(!ok("reading__knots_nq"));
        assert!(!ok("best__count_i_n_n"));
        assert!(ok("found__flag_n"));
        assert!(ok("name__text_n"));
        assert!(ok("front__wheel_state"));
        assert!(ok("start__wheel_state_n"));
        assert!(ok("kind__gate"));
        assert!(!ok("best__position_n"));
        assert!(!ok("front__wheel_state_i"));
        assert!(!ok("found__flag_ni"));
        assert!(!ok("found__flag_i_n"));
        assert_eq!(nullable_base("position_i_n").as_deref(), Some("position_i"));
        // The old spelling is read as nullable, and refused by L0409.
        assert_eq!(nullable_base("position_ni").as_deref(), Some("position_i"));
        assert!(!ok("seen__count_i_set_n"));
        assert_eq!(
            old_nullable_fix("best__position_ni").as_deref(),
            Some("best__position_i_n")
        );
        assert_eq!(
            old_nullable_fix("DASH__COUNT_NI").as_deref(),
            Some("DASH__COUNT_I_N")
        );
        assert_eq!(old_nullable_fix("low__nibble"), None);
        assert_eq!(letter("metres_i_n"), Some('i'));
        assert_eq!(letter("flag_n"), None);
        assert_eq!(nullable_base("flag_n").as_deref(), Some("flag"));
        assert_eq!(nullable_base("count_i"), None);
        let mut diags = Vec::new();
        check_type_case("wheel_state", Span::default(), &mut diags);
        assert!(diags.is_empty());
        for capital in ["Wheel_State", "WHEEL_STATE", "wheel_State"] {
            let mut diags = Vec::new();
            check_type_case(capital, Span::default(), &mut diags);
            assert_eq!(diags.len(), 1);
            assert_eq!(diags[0].help.as_deref(), Some("write `wheel_state`"));
        }
    }

    #[test]
    fn collection_units_name_their_kind_last() {
        assert_eq!(collection("point_queue"), Some((CollKind::Queue, "point")));
        assert_eq!(collection("count_i_set"), Some((CollKind::Set, "count_i")));
        assert_eq!(
            collection_of("signals__wire_name_to_count_i_map"),
            Some((CollKind::Map, "wire_name_to_count_i"))
        );
        assert_eq!(
            map_parts("wire_name_to_count_i"),
            Some(("wire_name", "count_i"))
        );
        assert_eq!(map_parts("count_i"), None);
        assert_eq!(collection("set"), None);
        assert_eq!(collection("count_i"), None);
    }

    #[test]
    fn rejects_double_unit_separator() {
        let mut d = Vec::new();
        assert!(!check_shape("a__b__c", Span::default(), &mut d));
        assert_eq!(d[0].code, "L0403");
    }
}
