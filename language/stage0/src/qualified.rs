//! Names qualified by their module in an expression (LN-006):
//! `parsing::line_length__count_i(x)`, after `use local common::parsing {
//! line_length__count_i };`.
//!
//! The parser reads the path and keeps the item in the tree by its own
//! name, so a qualified name means exactly what the name alone means; here
//! the path is checked against the file's `use` lines. Every item is still
//! listed on its `use` line (R26): the path says where a name comes from,
//! and imports nothing more.
//!
//! - The path is the end of one imported module's path: `parsing::f` or
//!   `common::parsing::f` for `use local common::parsing`, and for a
//!   library, `distance::f` or `geodesy::distance::f`. A path no `use`
//!   line ends in is L1381; one that two end in is L1382, and the longer
//!   path tells them apart.
//! - The item is in that line's list, by its name in this file: its new
//!   name if `as` renamed it (LN-668), since that is its only name here.
//!   Otherwise L1383.
//!
//! Compared: Rust's `use common::parsing;` then `parsing::f()` imports the
//! module and lets any public item be named through it; Ada's `with
//! Parsing;` then `Parsing.F (X)` does the same, and `use Parsing;` drops
//! the prefix. Lane keeps its list of items and makes the prefix optional,
//! a reminder at the call of where the routine lives, so no name enters a
//! file unlisted.

use crate::ast::{Name, Use};
use crate::diag::Diagnostic;

fn joined(names: &[Name]) -> String {
    names
        .iter()
        .map(|n| n.text.as_str())
        .collect::<Vec<_>>()
        .join("::")
}

/// Does module path `module` end with `path` (names ignore case)?
fn ends_with(module: &[Name], path: &[Name]) -> bool {
    path.len() <= module.len()
        && module[module.len() - path.len()..]
            .iter()
            .zip(path)
            .all(|(m, p)| m.norm == p.norm)
}

/// L1381 to L1383 for each qualified name of a file, against its `use`
/// lines.
pub fn check(uses: &[Use], qualified: &[(Vec<Name>, Name)]) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for (path, item) in qualified {
        let Some(first) = path.first() else {
            continue;
        };
        let at = first.span.to(item.span);
        let written = format!("{}::{}", joined(path), item.text);
        let lines: Vec<&Use> = uses.iter().filter(|u| ends_with(&u.path, path)).collect();
        match lines.as_slice() {
            [] => {
                let help = if uses.is_empty() {
                    format!(
                        "a name is qualified by the module it is imported from: import it first, `use local common::{} {{ {} }};`, then write `{written}` or `{}`",
                        path.last().map_or("", |n| n.text.as_str()),
                        item.text,
                        item.text
                    )
                } else {
                    let ends: Vec<String> = uses
                        .iter()
                        .filter_map(|u| u.path.last())
                        .map(|n| format!("`{}::`", n.text))
                        .collect();
                    format!(
                        "a name is qualified by the end of a module path this file's `use` lines import: {}",
                        ends.join(", ")
                    )
                };
                diags.push(
                    Diagnostic::error(
                        "L1381",
                        at,
                        format!(
                            "`{written}`: this file imports no module `{}`",
                            joined(path)
                        ),
                    )
                    .with_help(help),
                );
            }
            [line] => {
                let local = line
                    .items
                    .iter()
                    .zip(&line.aliases)
                    .map(|(original, alias)| (original, alias.as_ref().unwrap_or(original)));
                let mut renamed = None;
                let mut listed = false;
                for (original, local) in local {
                    if local.norm == item.norm {
                        listed = true;
                    } else if original.norm == item.norm {
                        renamed = Some(local);
                    }
                }
                if listed {
                    continue;
                }
                let module = joined(&line.path);
                let (message, help) = match renamed {
                    Some(local) => (
                        format!(
                            "`{written}`: `{module}`'s `{}` is imported as `{}`",
                            item.text, local.text
                        ),
                        format!(
                            "write `{}::{}`: a new name given with `as` is the item's only name in this file (LN-668)",
                            joined(path),
                            local.text
                        ),
                    ),
                    None => (
                        format!(
                            "`{written}`: the `use` line for `{module}` doesn't list `{}`",
                            item.text
                        ),
                        format!(
                            "add it to the line's list, `{{ ..., {} }}`: every imported item is listed (R26), qualified or not",
                            item.text
                        ),
                    ),
                };
                diags.push(Diagnostic::error("L1383", at, message).with_help(help));
            }
            [a, b, ..] => {
                diags.push(
                    Diagnostic::error(
                        "L1382",
                        at,
                        format!(
                            "`{written}`: `{}` could be `{}` or `{}`",
                            joined(path),
                            joined(&a.path),
                            joined(&b.path)
                        ),
                    )
                    .with_help(format!(
                        "write more of the module's path, `{}::{}`",
                        joined(&a.path),
                        item.text
                    )),
                );
            }
        }
    }
    diags
}
