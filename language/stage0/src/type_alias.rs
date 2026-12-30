//! A type renamed on a `use` line (LN-1340): `use local common::parsing {
//! text_span as span };`.
//!
//! A type's name is in the name of every value of it (`first__span`),
//! every routine that gives one (`parsed__span`), every member of a choice
//! (`PARK__GEAR` for a choice `gear_state` renamed `gear`), and every
//! collection of it (`spans__span_queue`). So the importing file writes the
//! new name everywhere, and before anything else reads the file, every
//! such name is mapped back to the type's own name, token by token: the
//! file is then checked, and merged into the program, as if it had written
//! the type's own name. The `use` line loses the type's `as`, and an item
//! renamed only by the type's new name in its unit (`parsed__text_span as
//! parsed__span`) loses its `as` too, since it is then its own name.
//!
//! Compared: Rust renames a type freely (`use a::TextSpan as Span;`), and
//! Ada declares a subtype (`subtype Span is Parsing.Text_Span;`); neither
//! carries the type in its values' names, so neither renames anything
//! else. Lane renames the unit everywhere it appears in the file, so a
//! reader of that file sees one name, and the merged program has one.

use crate::lexer::{LexPart, Tok, Token};

/// The types a file renames: (new name, the type's own name), lower case.
pub type Aliases = [(String, String)];

/// `unit` (lower case) with every renamed type in it mapped back: the
/// type itself (`span`), a nullable one (`span_n`), and a queue's or set's
/// item and a map's key and value (`span_queue`, `span_to_count_i_map`).
/// `None` if it names none of them.
pub fn map_unit(unit: &str, aliases: &Aliases) -> Option<String> {
    if let Some((kind, inner)) = crate::names::collection(unit) {
        let suffix = &unit[inner.len()..];
        if kind == crate::names::CollKind::Map {
            let (key, value) = crate::names::map_parts(inner)?;
            let (k, v) = (map_unit(key, aliases), map_unit(value, aliases));
            if k.is_none() && v.is_none() {
                return None;
            }
            return Some(format!(
                "{}_to_{}{suffix}",
                k.as_deref().unwrap_or(key),
                v.as_deref().unwrap_or(value)
            ));
        }
        return map_unit(inner, aliases).map(|i| format!("{i}{suffix}"));
    }
    if let Some(base) = unit.strip_suffix("_n") {
        return map_unit(base, aliases).map(|b| format!("{b}_n"));
    }
    aliases
        .iter()
        .find(|(new, _)| new == unit)
        .map(|(_, own)| own.clone())
}

/// A name as written with every renamed type in it mapped back, in the
/// case it was written in: `first__span` is `first__text_span`,
/// `PARK__GEAR` is `PARK__GEAR_STATE`, and the type's new name alone
/// (`span { ... }`) is its own name. `None` if it names none of them.
pub fn map_name(text: &str, aliases: &Aliases) -> Option<String> {
    let upper = |part: &str| !part.chars().any(|c| c.is_ascii_lowercase());
    let cased = |mapped: String, written: &str| {
        if upper(written) {
            mapped.to_ascii_uppercase()
        } else {
            mapped
        }
    };
    match text.split_once("__") {
        Some((before, unit)) => {
            let mapped = map_unit(&unit.to_ascii_lowercase(), aliases)?;
            Some(format!("{before}__{}", cased(mapped, unit)))
        }
        None => {
            let lower = text.to_ascii_lowercase();
            let (_, own) = aliases.iter().find(|(new, _)| *new == lower)?;
            Some(cased(own.clone(), text))
        }
    }
}

/// Every name in a hole's text (`{x__span(i__count_i)}`) mapped back.
fn map_text(text: &str, aliases: &Aliases) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |word: &mut String, out: &mut String| {
        if !word.is_empty() {
            match map_name(word, aliases) {
                Some(m) => out.push_str(&m),
                None => out.push_str(word),
            }
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_ascii_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Map every name in `tokens` back to the renamed types' own names. On a
/// `use` line only the new names after `as` change: a type's `as` is
/// dropped, and so is an item's whose new name is then its own.
pub fn rewrite(tokens: &mut Vec<Token>, aliases: &Aliases) {
    let mut out: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut in_use = false;
    let mut k = 0;
    while k < tokens.len() {
        let t = &tokens[k];
        match &t.tok {
            Tok::Keyword(crate::lexer::Kw::Use) => in_use = true,
            Tok::Semi if in_use => in_use = false,
            _ => {}
        }
        if in_use {
            // `original as alias`
            if let (Tok::Ident(original), Some(as_kw), Some(alias)) =
                (&t.tok, tokens.get(k + 1), tokens.get(k + 2))
            {
                if let (Tok::Keyword(crate::lexer::Kw::As), Tok::Ident(new)) =
                    (&as_kw.tok, &alias.tok)
                {
                    let lower = original.to_ascii_lowercase();
                    let is_type = aliases.iter().any(|(_, own)| *own == lower)
                        && aliases
                            .iter()
                            .any(|(n, own)| *own == lower && *n == new.to_ascii_lowercase());
                    let mapped = map_name(new, aliases);
                    let same = mapped
                        .as_ref()
                        .is_some_and(|m| m.eq_ignore_ascii_case(original));
                    out.push(t.clone());
                    if !is_type && !same {
                        out.push(as_kw.clone());
                        let mut a = alias.clone();
                        if let Some(m) = mapped {
                            a.tok = Tok::Ident(m);
                        }
                        out.push(a);
                    }
                    k += 3;
                    continue;
                }
            }
            out.push(t.clone());
            k += 1;
            continue;
        }
        let mut t = t.clone();
        match &mut t.tok {
            Tok::Ident(name) => {
                if let Some(m) = map_name(name, aliases) {
                    *name = m;
                }
            }
            Tok::Holes(parts) => {
                for part in parts {
                    match part {
                        LexPart::Text(_) => {}
                        LexPart::Hole(path) | LexPart::Formatted(path, _) => {
                            for (name, _) in path {
                                if let Some(m) = map_name(name, aliases) {
                                    *name = m;
                                }
                            }
                        }
                        LexPart::Expr(text, _, _) => *text = map_text(text, aliases),
                    }
                }
            }
            _ => {}
        }
        out.push(t);
        k += 1;
    }
    *tokens = out;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn aliases() -> Vec<(String, String)> {
        vec![
            ("span".into(), "text_span".into()),
            ("gear".into(), "gear_state".into()),
        ]
    }

    #[test]
    fn names_whose_unit_is_a_renamed_type_map_back() {
        let a = aliases();
        for (written, own) in [
            ("first__span", Some("first__text_span")),
            ("found__span_n", Some("found__text_span_n")),
            ("todo__span_queue", Some("todo__text_span_queue")),
            ("seen__span_set", Some("seen__text_span_set")),
            (
                "ages__span_to_count_i_map",
                Some("ages__text_span_to_count_i_map"),
            ),
            (
                "of__count_i_to_gear_map",
                Some("of__count_i_to_gear_state_map"),
            ),
            ("PARK__GEAR", Some("PARK__GEAR_STATE")),
            ("parsed__span", Some("parsed__text_span")),
            ("span", Some("text_span")),
            ("time__spans_i", None),
            ("x__count_i", None),
            ("spanner__count_i", None),
            ("log", None),
        ] {
            assert_eq!(map_name(written, &a).as_deref(), own, "{written}");
        }
    }

    #[test]
    fn a_use_line_loses_a_types_as() {
        let a = aliases();
        let mut diags = Vec::new();
        let mut toks = crate::lexer::lex(
            "use local p { text_span as span, parsed__text_span as parsed__span, make__text_span as new__span };\nconstant X__SPAN := 0;",
            &mut diags,
            &mut Vec::new(),
        );
        rewrite(&mut toks, &a);
        let words: Vec<String> = toks
            .iter()
            .filter_map(|t| match &t.tok {
                Tok::Ident(s) => Some(s.clone()),
                Tok::Keyword(k) => Some(format!("{k:?}").to_lowercase()),
                _ => None,
            })
            .collect();
        assert_eq!(
            words.join(" "),
            "use local p text_span parsed__text_span make__text_span as new__text_span constant X__TEXT_SPAN"
        );
    }
}
