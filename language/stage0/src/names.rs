//! Name structure rules (R1, R3, R29, R31, R39).
//!
//! A value name is `description_words_type__unit`:
//! - everything after the single `__` is the unit (e.g. `metre_per_second`);
//! - the last word before `__` is the recipe type (e.g. `airspeed`);
//! - earlier words are free description.
//!
//! Names without `__` have no unit (non-numeric types; still provisional).

use crate::diag::Diagnostic;
use crate::span::Span;

pub const CONTEXT_PREFIX: &str = "context_";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameParts {
    pub description: Vec<String>,
    pub type_word: String,
    pub unit: Option<String>,
}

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

/// Split a (shape-valid) value name into description, type, and unit.
pub fn parts(norm: &str) -> NameParts {
    let (left, unit) = match norm.split_once("__") {
        Some((l, u)) => (l, Some(u.to_string())),
        None => (norm, None),
    };
    let mut words: Vec<String> = left.split('_').map(str::to_string).collect();
    let type_word = words.pop().unwrap_or_default();
    NameParts {
        description: words,
        type_word,
        unit,
    }
}

pub fn is_context_name(norm: &str) -> bool {
    norm.starts_with(CONTEXT_PREFIX) && norm.len() > CONTEXT_PREFIX.len()
}

/// `Wheel_State`, `Front__Wheel_State`: every word starts with a capital
/// and has no other capitals (R79).
pub fn is_capitalized_words(text: &str) -> bool {
    text.split('_').filter(|w| !w.is_empty()).all(|w| {
        let mut chars = w.chars();
        let first = chars.next().unwrap_or('A');
        !first.is_ascii_lowercase() && chars.all(|c| !c.is_ascii_uppercase())
    })
}

/// Casing style (R31). Case has no meaning to the compiler; these are
/// warnings until the formatter exists to fix them automatically. A value
/// holding a record (`record`) may also be written in capitalized words,
/// `Front__Wheel_State` (R79).
pub fn check_case(
    text: &str,
    is_constant: bool,
    record: bool,
    span: Span,
    diags: &mut Vec<Diagnostic>,
) {
    let has_lower = text.chars().any(|c| c.is_ascii_lowercase());
    let has_upper = text.chars().any(|c| c.is_ascii_uppercase());
    if !is_constant && record && is_capitalized_words(text) {
        return;
    }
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

/// The unit of a value name: everything after `__`.
/// Does the name hold text (its unit is `text` or `character`)? Declared
/// text is padded with spaces, from any text (R21).
pub fn is_text_unit(norm: &str) -> bool {
    matches!(unit(norm), Some("text" | "character"))
}

pub fn unit(norm: &str) -> Option<&str> {
    norm.split_once("__").map(|(_, u)| u)
}

/// The measurement unit of a number's unit (R3, R96): `metres` in
/// `metres_i`, `metres_q`, or nullable `metres_ni`. `None` for a unit that
/// isn't a number's (flags, text, bit patterns, records, collections).
pub fn number_unit(unit: &str) -> Option<&str> {
    let (base, letter) = unit.rsplit_once('_')?;
    if base.is_empty() || NON_NUMERIC_UNITS.contains(&base) {
        return None;
    }
    matches!(letter, "i" | "q" | "r" | "f" | "ni" | "nq" | "nr" | "nf").then_some(base)
}

/// The three kinds of collection (R92).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

/// A nullable unit (R82): `n` before a number's representation letter
/// (`position_ni`), or a final `_n` on anything else (`flag_n`, `point_n`).
/// Returns the unit without the nullable mark (`position_i`, `flag`).
pub fn nullable_base(unit: &str) -> Option<String> {
    if let Some(base) = unit.strip_suffix("_n") {
        return Some(base.to_string());
    }
    for letter in ["i", "q", "r", "f"] {
        if let Some(base) = unit.strip_suffix(&format!("_n{letter}")) {
            return Some(format!("{base}_{letter}"));
        }
    }
    None
}

/// R70: a numeric name ends with a representation letter after its unit:
/// `_i` whole number, `_q` fixed point, `_r` bounded fraction, `_f` float,
/// with `n` before the letter if it is nullable (`_ni`, R82). Values that
/// aren't numbers (flags, text, records, choices: `is_type` says which
/// units are recipe types) take no letter, only an optional `_n`.
/// Returns an error message, or `None` if the name is fine.
pub fn representation_problem(norm: &str, is_type: &dyn Fn(&str) -> bool) -> Option<String> {
    let (_, unit) = norm.split_once("__")?;
    if is_type(unit) {
        return None;
    }
    let (base, letter) = match unit.rsplit_once('_') {
        Some((b, l)) if l.len() == 1 || (l.len() == 2 && l.starts_with('n')) => (b, Some(l)),
        _ => (unit, None),
    };
    if is_type(base) {
        return match letter {
            Some("n") | None => None,
            Some(l) => Some(format!(
                "`__{base}` is a type from a recipe (a record, choice, or named text type), not a number, so it takes no representation letter (found `_{l}`; a nullable one ends in `_n`)"
            )),
        };
    }
    let non_numeric = NON_NUMERIC_UNITS.contains(&base) || NON_NUMERIC_UNITS.contains(&unit);
    match (non_numeric, letter) {
        (true, Some("n")) if NON_NUMERIC_UNITS.contains(&base) => None,
        (true, Some(l)) if NON_NUMERIC_UNITS.contains(&base) => Some(format!(
            "`__{base}` values aren't numbers, so they take no representation letter (found `_{l}`; a nullable one ends in `_n`)"
        )),
        (true, _) => None,
        (false, Some("i" | "q" | "r" | "f" | "ni" | "nq" | "nr" | "nf")) => None,
        (false, Some("n")) => Some(format!(
            "a nullable number puts `n` before its representation letter: `__{base}_ni` (or `_nq`, `_nr`, `_nf`)"
        )),
        (false, Some(l)) => Some(format!(
            "`_{l}` is not a representation letter; use `_i`, `_q`, `_r`, or `_f` (`_ni` and so on if nullable)"
        )),
        (false, None) => Some(format!(
            "a number's name ends with its representation: `__{unit}_i` (whole), `_q` (fixed point), `_r` (fraction), or `_f` (float); records and choices come from a `.recipe` file"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_description_type_and_unit() {
        let p = parts("left_wheel_speed__metre_per_second");
        assert_eq!(p.description, vec!["left", "wheel"]);
        assert_eq!(p.type_word, "speed");
        assert_eq!(p.unit.as_deref(), Some("metre_per_second"));
    }

    #[test]
    fn name_without_unit() {
        let p = parts("main_engine_state");
        assert_eq!(p.type_word, "state");
        assert_eq!(p.unit, None);
    }

    #[test]
    fn nullable_and_type_units() {
        let types = |u: &str| u == "wheel_state" || u == "gate";
        let ok = |n: &str| representation_problem(n, &types).is_none();
        assert!(ok("best__position_ni"));
        assert!(ok("reading__knots_nq"));
        assert!(ok("found__flag_n"));
        assert!(ok("name__text_n"));
        assert!(ok("front__wheel_state"));
        assert!(ok("start__wheel_state_n"));
        assert!(ok("kind__gate"));
        assert!(!ok("best__position_n"));
        assert!(!ok("front__wheel_state_i"));
        assert!(!ok("found__flag_ni"));
        assert_eq!(nullable_base("position_ni").as_deref(), Some("position_i"));
        assert_eq!(nullable_base("flag_n").as_deref(), Some("flag"));
        assert_eq!(nullable_base("count_i"), None);
        assert!(is_capitalized_words("Front__Wheel_State"));
        assert!(!is_capitalized_words("front__Wheel_State"));
        assert!(!is_capitalized_words("WHEEL_STATE"));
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
