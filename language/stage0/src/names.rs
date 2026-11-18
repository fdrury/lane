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

/// Casing style (R31). Case has no meaning to the compiler; these are
/// warnings until the formatter exists to fix them automatically.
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
    fn rejects_double_unit_separator() {
        let mut d = Vec::new();
        assert!(!check_shape("a__b__c", Span::default(), &mut d));
        assert_eq!(d[0].code, "L0403");
    }
}
