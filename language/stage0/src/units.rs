//! Unit checking (R3, R4, R44, R96). Compile time only: nothing here
//! reaches the engines or native code.
//!
//! Every unit is declared in a recipe (Lane ships none): `unit metres;` is
//! a base unit, its own dimension, and `unit metres_per_second is metres /
//! seconds;` a compound unit, a product and quotient of declared units.
//! `count` is built in and dimensionless. Units are compared as dimensions
//! (each base unit's power), so `metres / seconds` is `metres_per_second`.
//! There are no conversion factors yet (R25): `feet` and `metres` are
//! simply different.
//!
//! A value's unit comes from its name (`distance__metres_i`): the part
//! between `__` and the representation letter. Values that aren't numbers
//! (flags, characters, text, bit patterns, records, choices, named text
//! types) have no unit and are not checked here; a collection gives its
//! item's (or a map's value's) unit to what is read from it.
//!
//! The rules:
//! - `+`, `-`, comparisons, `minimum`, `maximum`, `otherwise`, `+=`, and
//!   `-=` need the same unit on both sides (L0712);
//! - `*` and `/` multiply and divide dimensions; `count` is dimensionless,
//!   so it only scales; `rem` and `mod` keep the left side's unit, and the
//!   right side has that unit or is `count` (L0712);
//! - a literal, or a number parsed from text (`parse_integer()`), takes
//!   whatever unit its context needs (in `*` and `/` it scales);
//! - negation and `absolute_value` keep the unit;
//! - stores (assignment, initializers, arguments, results, record fields,
//!   for-each items, collection items) need the destination's unit (L0713);
//! - array indices, sizes, and view bounds are `count` (L0714);
//! - `to_count(x)` deliberately strips a unit; `lane units` lists every
//!   such conversion;
//! - a name whose unit no recipe declares is an error (L0710), and so is a
//!   bad `unit` declaration (L0711).

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ast::*;
use crate::builtins::{self, Method};
use crate::diag::Diagnostic;
use crate::names::{self, CollKind};
use crate::span::Span;

#[cfg(test)]
pub(crate) mod tests;

/// A dimension: the power of each base unit. Empty is dimensionless
/// (`count`).
type Dim = BTreeMap<String, i32>;

fn combine(a: &Dim, b: &Dim, sign: i32) -> Dim {
    let mut out = a.clone();
    for (k, v) in b {
        *out.entry(k.clone()).or_insert(0) += sign * v;
    }
    out.retain(|_, v| *v != 0);
    out
}

/// The unit of an expression.
#[derive(Debug, Clone)]
enum U {
    /// Not a measurement (a flag, text, a record...), or not known: never
    /// checked.
    Skip,
    /// A literal or a parsed number: it takes the unit its context needs.
    Flex,
    /// A measurement, and how its unit was worked out (`kilometres_per_second
    /// × seconds`), for messages.
    Dim { dim: Dim, how: String },
}

fn count_u() -> U {
    U::Dim {
        dim: Dim::new(),
        how: "count".into(),
    }
}

/// A unit declared in a recipe.
#[derive(Debug, Clone)]
struct Declared {
    name: String,
    dim: Dim,
    /// The definition of a compound unit, as written (`metres / seconds`).
    definition: Option<String>,
    file: Option<String>,
}

/// A deliberate conversion (`to_count`), for `lane units`.
#[derive(Debug, Clone)]
pub struct Conversion {
    pub span: Span,
    pub text: String,
    pub from: String,
}

/// What `units::check` found, beyond its diagnostics.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Each declared unit: name, dimension in base units, definition, file.
    pub units: Vec<(String, String, Option<String>, Option<String>)>,
    pub conversions: Vec<Conversion>,
}

/// A function's or procedure's parameters (normalized and as written).
struct Signature {
    text: String,
    params: Vec<(String, String)>,
}

struct UnitChecker {
    declared: Vec<Declared>,
    by_name: HashMap<String, usize>,
    /// Record, choice, and named text type names: units that aren't
    /// measurements.
    types: HashSet<String>,
    signatures: HashMap<String, Signature>,
    /// Undeclared units already reported (each once).
    reported: HashSet<String>,
    /// The current function's result unit and name.
    result: Option<(U, String)>,
    diags: Vec<Diagnostic>,
    conversions: Vec<Conversion>,
}

/// Check the units of a whole program (recipe items included).
pub fn check(program: &Program) -> (Vec<Diagnostic>, Report) {
    let mut c = UnitChecker {
        declared: Vec::new(),
        by_name: HashMap::new(),
        types: HashSet::new(),
        signatures: HashMap::new(),
        reported: HashSet::new(),
        result: None,
        diags: Vec::new(),
        conversions: Vec::new(),
    };
    for item in &program.items {
        match item {
            Item::Record(r) => {
                c.types.insert(r.name.norm.clone());
            }
            Item::Choice(ch) => {
                c.types.insert(ch.name.norm.clone());
            }
            Item::TextType(t) => {
                c.types.insert(t.name.norm.clone());
            }
            Item::Function(f) => {
                c.signatures.insert(
                    f.name.norm.clone(),
                    Signature {
                        text: f.name.text.clone(),
                        params: f
                            .params
                            .iter()
                            .map(|p| (p.name.norm.clone(), p.name.text.clone()))
                            .collect(),
                    },
                );
            }
            _ => {}
        }
    }
    c.declare_units(program);
    for item in &program.items {
        match item {
            Item::Record(r) => {
                let start = c.diags.len();
                for f in &r.fields {
                    c.declared_name(&f.name);
                }
                for d in &mut c.diags[start..] {
                    d.file.clone_from(&r.file);
                }
            }
            Item::Decl(d) => c.decl(d),
            Item::Function(f) => c.function(f),
            _ => {}
        }
    }
    let report = Report {
        units: c
            .declared
            .iter()
            .map(|d| {
                (
                    d.name.clone(),
                    c.base_formula(&d.dim),
                    d.definition.clone(),
                    d.file.clone(),
                )
            })
            .collect(),
        conversions: c.conversions,
    };
    (c.diags, report)
}

/// `lane units`: the declared units and every deliberate conversion.
pub fn listing(program: &Program, file: &str) -> String {
    let (_, report) = check(program);
    let mut out = String::new();
    if report.units.is_empty() {
        out.push_str("No units are declared in the recipes (only `count` is built in).\n");
    } else {
        out.push_str("Units declared in the recipes:\n");
        let width = report.units.iter().map(|u| u.0.len()).max().unwrap_or(0);
        for (name, base, definition, from) in &report.units {
            let what = match definition {
                Some(d) if *d != *base => format!("{d}, which is {base}"),
                Some(d) => d.clone(),
                None => "a base unit".into(),
            };
            let from = from
                .as_deref()
                .map_or(String::new(), |f| format!("  ({f})"));
            out.push_str(&format!("  {name:<width$}  {what}{from}\n"));
        }
    }
    if report.conversions.is_empty() {
        out.push_str("No deliberate conversions (`to_count`).\n");
    } else {
        out.push_str("Deliberate conversions:\n");
        for c in &report.conversions {
            out.push_str(&format!(
                "  {file}:{}:{}  {}  strips {} (to count)\n",
                c.span.line, c.span.col, c.text, c.from
            ));
        }
    }
    out
}

impl UnitChecker {
    fn err(&mut self, code: &'static str, span: Span, msg: String, help: String) {
        self.diags
            .push(Diagnostic::error(code, span, msg).with_help(help));
    }

    // ----- declarations in recipes -------------------------------------------

    fn declare_units(&mut self, program: &Program) {
        let decls: Vec<&UnitDecl> = program
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Unit(u) => Some(u),
                _ => None,
            })
            .collect();
        // Names first, so a compound unit may use units declared after it
        // or in another recipe.
        let mut valid: Vec<&UnitDecl> = Vec::new();
        for u in &decls {
            let start = self.diags.len();
            if self.unit_name_ok(u) {
                if let Some(&k) = self.by_name.get(&u.name.norm) {
                    let at = self.declared[k]
                        .file
                        .as_deref()
                        .map_or(String::new(), |f| format!(" in {f}"));
                    self.err(
                        "L0711",
                        u.name.span,
                        format!(
                            "unit `{}` is already declared{at} (names ignore case)",
                            u.name.text
                        ),
                        "declare each unit once; every recipe in the folder shares it".into(),
                    );
                } else {
                    self.by_name
                        .insert(u.name.norm.clone(), self.declared.len());
                    self.declared.push(Declared {
                        name: u.name.norm.clone(),
                        dim: Dim::new(),
                        definition: u.definition.as_ref().map(show),
                        file: u.file.clone(),
                    });
                    valid.push(u);
                }
            }
            for d in &mut self.diags[start..] {
                d.file.clone_from(&u.file);
            }
        }
        // Then dimensions, following definitions (and catching cycles).
        let defs: HashMap<String, &UnitDecl> =
            valid.iter().map(|u| (u.name.norm.clone(), *u)).collect();
        let mut done: HashMap<String, Option<Dim>> = HashMap::new();
        for u in &valid {
            let mut path = Vec::new();
            let dim = self.resolve(&u.name.norm, &defs, &mut done, &mut path);
            let k = self.by_name[&u.name.norm];
            let broken = dim.is_none();
            self.declared[k].dim = dim.unwrap_or_default();
            if broken {
                // Unusable: forget it, so its uses aren't checked against a
                // wrong dimension (they are still not "undeclared").
                self.reported.insert(u.name.norm.clone());
            }
        }
        let broken: Vec<String> = done
            .iter()
            .filter(|(_, d)| d.is_none())
            .map(|(n, _)| n.clone())
            .collect();
        for name in broken {
            if let Some(k) = self.by_name.remove(&name) {
                self.declared[k].name.clear();
            }
        }
        self.declared.retain(|d| !d.name.is_empty());
        self.by_name = self
            .declared
            .iter()
            .enumerate()
            .map(|(k, d)| (d.name.clone(), k))
            .collect();
    }

    /// Whether a unit's name can be a unit (L0711; casing is L0902).
    fn unit_name_ok(&mut self, u: &UnitDecl) -> bool {
        let name = &u.name;
        if !names::check_shape(&name.text, name.span, &mut self.diags) {
            return false;
        }
        let norm = name.norm.as_str();
        let problem = if norm.contains("__") || norm.starts_with(names::CONTEXT_PREFIX) {
            Some(format!(
                "`{}` is not a unit name: a unit is lower-case words joined by single `_`",
                name.text
            ))
        } else if norm == "count" || names::NON_NUMERIC_UNITS.contains(&norm) {
            Some(format!("`{}` is built in", name.text))
        } else if names::collection(norm).is_some()
            || names::nullable_base(norm).is_some()
            || names::number_unit(norm).is_some()
        {
            Some(format!(
                "`{}` reads as a representation letter or a collection kind, so `x__{}` would be misread",
                name.text, norm
            ))
        } else if self.types.contains(norm) {
            Some(format!(
                "`{}` is already a record, choice, or named text type (names ignore case)",
                name.text
            ))
        } else {
            None
        };
        if let Some(msg) = problem {
            self.err(
                "L0711",
                name.span,
                msg,
                "e.g. `unit metres;` or `unit metres_per_second is metres / seconds;`".into(),
            );
            return false;
        }
        names::check_case(&name.text, false, false, name.span, &mut self.diags);
        true
    }

    /// A unit's dimension; `None` (reported) if its definition is broken.
    fn resolve(
        &mut self,
        name: &str,
        defs: &HashMap<String, &UnitDecl>,
        done: &mut HashMap<String, Option<Dim>>,
        path: &mut Vec<String>,
    ) -> Option<Dim> {
        if let Some(d) = done.get(name) {
            return d.clone();
        }
        let u = defs[name];
        if path.iter().any(|p| p == name) {
            let start = self.diags.len();
            let mut cycle = path.clone();
            cycle.push(name.to_string());
            self.err(
                "L0711",
                u.name.span,
                format!(
                    "unit `{}` is defined in terms of itself ({})",
                    u.name.text,
                    cycle.join(" -> ")
                ),
                "build compound units from base units (`unit metres;`) upwards".into(),
            );
            for d in &mut self.diags[start..] {
                d.file.clone_from(&u.file);
            }
            done.insert(name.to_string(), None);
            return None;
        }
        let Some(def) = &u.definition else {
            let mut dim = Dim::new();
            dim.insert(name.to_string(), 1);
            done.insert(name.to_string(), Some(dim.clone()));
            return Some(dim);
        };
        path.push(name.to_string());
        let start = self.diags.len();
        let dim = if let ExprKind::Name(n) = &def.kind {
            self.err(
                "L0711",
                def.span,
                format!(
                    "unit `{}` would only be another spelling of `{}`",
                    u.name.text, n.text
                ),
                "each unit has one spelling (R74): use the other unit's name, or make a compound unit with `*` or `/`".into(),
            );
            None
        } else {
            self.definition_dim(def, defs, done, path)
        };
        let dim = match dim {
            Some(d) if d.is_empty() => {
                self.err(
                    "L0711",
                    def.span,
                    format!(
                        "unit `{}` has no dimension, so it would be the same as `count`",
                        u.name.text
                    ),
                    "use `count`, or declare a base unit of its own: `unit name;`".into(),
                );
                None
            }
            d => d,
        };
        for d in &mut self.diags[start..] {
            if d.file.is_none() {
                d.file.clone_from(&u.file);
            }
        }
        path.pop();
        // A cycle found deeper already recorded this unit as broken.
        if let Some(None) = done.get(name) {
            return None;
        }
        done.insert(name.to_string(), dim.clone());
        dim
    }

    fn definition_dim(
        &mut self,
        e: &Expr,
        defs: &HashMap<String, &UnitDecl>,
        done: &mut HashMap<String, Option<Dim>>,
        path: &mut Vec<String>,
    ) -> Option<Dim> {
        match &e.kind {
            ExprKind::Name(n) if n.norm == "count" => Some(Dim::new()),
            ExprKind::Name(n) if defs.contains_key(&n.norm) => {
                self.resolve(&n.norm, defs, done, path)
            }
            ExprKind::Name(n) => {
                self.err(
                    "L0711",
                    n.span,
                    format!("`{}` is not a declared unit", n.text),
                    format!("declare it in a recipe first: `unit {};`", n.norm),
                );
                None
            }
            ExprKind::Binary {
                op: op @ (BinOp::Mul | BinOp::Div),
                lhs,
                rhs,
            } => {
                let l = self.definition_dim(lhs, defs, done, path);
                let r = self.definition_dim(rhs, defs, done, path);
                Some(combine(&l?, &r?, if *op == BinOp::Mul { 1 } else { -1 }))
            }
            _ => {
                self.err(
                    "L0711",
                    e.span,
                    format!("`{}` can't be part of a unit", show(e)),
                    "a compound unit is declared units joined by `*` and `/`, with parentheses to group: `unit newton_metres is newtons * metres;`".into(),
                );
                None
            }
        }
    }

    // ----- units of names ---------------------------------------------------

    /// The unit of a number unit such as `metres_i` (not a collection).
    fn number_u(&self, unit: &str) -> U {
        let Some(word) = names::number_unit(unit) else {
            return U::Skip;
        };
        if word == "count" {
            return count_u();
        }
        match self.by_name.get(word) {
            Some(&k) if !self.types.contains(word) => U::Dim {
                dim: self.declared[k].dim.clone(),
                how: word.to_string(),
            },
            _ => U::Skip,
        }
    }

    /// The unit a value name gives its value. A collection has none; see
    /// `collection`.
    fn name_u(&self, norm: &str) -> U {
        match names::unit(norm) {
            Some(unit) if names::collection(unit).is_none() => self.number_u(unit),
            _ => U::Skip,
        }
    }

    /// A collection name's kind, its item's unit (a map: its key's), and a
    /// map's value's unit.
    fn collection(&self, norm: &str) -> Option<(CollKind, U, U)> {
        let (kind, inner) = names::collection_of(norm)?;
        if kind == CollKind::Map {
            let (key, value) = names::map_parts(inner)?;
            return Some((kind, self.number_u(key), self.number_u(value)));
        }
        Some((kind, self.number_u(inner), U::Skip))
    }

    /// The collection an expression names, if it is a plain name.
    fn collection_of(&self, e: &Expr) -> Option<(CollKind, U, U)> {
        match &e.kind {
            ExprKind::Name(n) => self.collection(&n.norm),
            _ => None,
        }
    }

    /// L0710 for each unit of a declared name that no recipe declares,
    /// once per unit.
    fn declared_name(&mut self, name: &Name) {
        let Some(unit) = names::unit(&name.norm) else {
            return;
        };
        if unit.contains("__") {
            // A malformed name (L0403) has no unit to speak of.
            return;
        }
        let parts: Vec<&str> = match names::collection(unit) {
            Some((CollKind::Map, inner)) => match names::map_parts(inner) {
                Some((k, v)) => vec![k, v],
                None => vec![],
            },
            Some((_, inner)) => vec![inner],
            None => vec![unit],
        };
        for part in parts {
            let Some(word) = names::number_unit(part) else {
                continue;
            };
            if word == "count"
                || self.by_name.contains_key(word)
                || self.types.contains(word)
                || self.reported.contains(word)
            {
                continue;
            }
            self.reported.insert(word.to_string());
            let help = match suggest_compound(word) {
                Some(def) => format!(
                    "declare it in a recipe: `unit {word} is {def};` (with the units it is made of), or `unit {word};` as a unit of its own"
                ),
                None => format!("declare it in a recipe: `unit {word};`"),
            };
            self.err(
                "L0710",
                name.span,
                format!(
                    "unit `{word}` (in `{}`) is not declared: Lane has no built-in units except `count`",
                    name.text
                ),
                help,
            );
        }
    }

    // ----- naming dimensions for messages -----------------------------------

    /// A dimension in base units, as Lane would write it
    /// (`metres / (seconds * seconds)`).
    fn base_formula(&self, dim: &Dim) -> String {
        let side = |positive: bool| -> Vec<String> {
            let mut out = Vec::new();
            for (k, v) in dim {
                if (*v > 0) == positive {
                    for _ in 0..v.unsigned_abs() {
                        out.push(k.clone());
                    }
                }
            }
            out
        };
        let (num, den) = (side(true), side(false));
        let group = |v: &[String], paren: bool| {
            let j = v.join(" * ");
            if paren && v.len() > 1 {
                format!("({j})")
            } else {
                j
            }
        };
        match (num.is_empty(), den.is_empty()) {
            (true, true) => "count".into(),
            (false, true) => group(&num, false),
            (true, false) => format!("count / {}", group(&den, true)),
            (false, false) => format!("{} / {}", group(&num, true), group(&den, true)),
        }
    }

    /// The declared unit with this dimension, if any.
    fn unit_named(&self, dim: &Dim) -> Option<String> {
        if dim.is_empty() {
            return Some("count".into());
        }
        self.declared
            .iter()
            .find(|d| d.dim == *dim)
            .map(|d| d.name.clone())
    }

    fn name_of(&self, dim: &Dim) -> String {
        self.unit_named(dim)
            .unwrap_or_else(|| self.base_formula(dim).replace(" * ", " × "))
    }

    /// "`a * b` is kilometres (kilometres_per_second × seconds)".
    fn describe(&self, e: &Expr, dim: &Dim, how: &str) -> String {
        let Some(name) = self.unit_named(dim) else {
            // No declared unit has this dimension: show how it arose.
            return format!("`{}` is {how}", show(e));
        };
        if how == name {
            format!("`{}` is {name}", show(e))
        } else {
            format!("`{}` is {name} ({how})", show(e))
        }
    }

    /// Help for a value whose unit isn't what is wanted.
    fn mismatch_help(&self, got: &Dim, want: &Dim, dest: Option<&Expr>) -> String {
        if self.unit_named(got).is_none() {
            return format!(
                "its unit has no name: if that is what you mean, declare one in a recipe (`unit name is {};`) and name the destination after it; otherwise fix a name or the arithmetic",
                self.base_formula(got)
            );
        }
        let rename = match dest.and_then(|d| match &d.kind {
            ExprKind::Name(n) => Some(n),
            _ => None,
        }) {
            Some(n) => match (n.text.split_once("__"), names::unit(&n.norm)) {
                (Some((desc, _)), Some(unit)) => {
                    let letter = names::number_unit(unit).map_or("", |w| &unit[w.len()..]);
                    let mut suggested = format!("{desc}__{}{letter}", self.name_of(got));
                    if !desc.chars().any(|c| c.is_ascii_lowercase()) {
                        // A constant stays UPPER_SNAKE_CASE (R31).
                        suggested = suggested.to_ascii_uppercase();
                    }
                    format!(
                        "if it really holds {}, name it `{suggested}`; ",
                        self.name_of(got)
                    )
                }
                _ => String::new(),
            },
            None => String::new(),
        };
        let convert = if want.is_empty() {
            ", or strip the unit deliberately with `to_count(...)`"
        } else {
            ""
        };
        format!("{rename}fix the name or the arithmetic, or declare a compound unit in a recipe{convert}")
    }

    // ----- checks -------------------------------------------------------------

    /// A value stored where `want` is expected (L0713). `dest` names the
    /// destination, e.g. "`distance__metres_i`".
    fn store(&mut self, want: &U, got: &U, value: &Expr, dest: &str, target: Option<&Expr>) {
        let (U::Dim { dim: w, .. }, U::Dim { dim: g, how }) = (want, got) else {
            return;
        };
        if w == g {
            return;
        }
        let msg = format!(
            "{}, but {dest} is {}",
            self.describe(value, g, how),
            self.name_of(w)
        );
        let help = self.mismatch_help(g, w, target);
        self.err("L0713", value.span, msg, help);
    }

    /// Both sides of `op` need the same unit (L0712); the result's unit.
    fn same(&mut self, what: &str, span: Span, l: (&Expr, U), r: (&Expr, U)) -> U {
        match (l.1, r.1) {
            (U::Skip, _) | (_, U::Skip) => U::Skip,
            (U::Flex, x) | (x, U::Flex) => x,
            (U::Dim { dim: a, how: ha }, U::Dim { dim: b, how: hb }) => {
                if a == b {
                    return U::Dim { dim: a, how: ha };
                }
                let msg = format!(
                    "{what} needs the same unit on both sides: {}, but {}",
                    self.describe(l.0, &a, &ha),
                    self.describe(r.0, &b, &hb)
                );
                let help = if a.is_empty() || b.is_empty() {
                    "`count` only scales other units (with `*` and `/`); fix a name, multiply by a value that carries the unit, or strip the unit deliberately with `to_count(...)`".to_string()
                } else {
                    "fix a name or the arithmetic; units convert only where a recipe declares how (not yet supported)".to_string()
                };
                self.err("L0712", span, msg, help);
                U::Skip
            }
        }
    }

    /// An index, size, or view bound: `count` (L0714).
    fn index(&mut self, e: &Expr, what: &str) {
        let u = self.expr(e);
        if let U::Dim { dim, how } = &u {
            if !dim.is_empty() {
                let msg = format!(
                    "{what} counts positions, so it is `count`, but {}",
                    self.describe(e, dim, how)
                );
                self.err(
                    "L0714",
                    e.span,
                    msg,
                    "name the value `__count_i`, or strip the unit deliberately with `to_count(...)`"
                        .into(),
                );
            }
        }
    }

    fn init(&mut self, init: &Init, want: &U, dest: &str, target: Option<&Expr>) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => {
                let got = self.expr(e);
                self.store(want, &got, e, dest, target);
            }
            Init::List { items, .. } => {
                for i in items {
                    self.init(i, want, dest, target);
                }
            }
        }
    }

    fn decl(&mut self, d: &Decl) {
        self.declared_name(&d.name);
        let collection = self.collection(&d.name.norm);
        for dim in &d.dims {
            let what = if collection.is_some() {
                "a capacity"
            } else {
                "an array size"
            };
            self.index(dim, what);
        }
        let want = match &collection {
            Some((_, item, _)) => item.clone(),
            None => self.name_u(&d.name.norm),
        };
        let target = Expr {
            kind: ExprKind::Name(d.name.clone()),
            span: d.name.span,
        };
        let dest = match collection {
            Some(_) => format!("an item of `{}`", d.name.text),
            None => format!("`{}`", d.name.text),
        };
        let target = (collection.is_none()).then_some(&target);
        self.init(&d.init, &want, &dest, target);
    }

    fn function(&mut self, f: &Function) {
        if f.result.is_some() {
            self.declared_name(&f.name);
        }
        for p in &f.params {
            self.declared_name(&p.name);
            for dim in p.dims.iter().flatten() {
                self.index(dim, "an array size");
            }
        }
        self.result = f
            .result
            .as_ref()
            .map(|_| (self.name_u(&f.name.norm), f.name.text.clone()));
        for e in f.requires.iter().chain(&f.ensures) {
            self.expr(e);
        }
        self.block(&f.body);
        self.result = None;
    }

    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            self.stmt(s);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let want = self.expr(target);
                let got = self.expr(value);
                self.store(
                    &want,
                    &got,
                    value,
                    &format!("`{}`", show(target)),
                    Some(target),
                );
            }
            StmtKind::Update { target, value } => {
                // `x.f(args);` stores `f`'s result in `x`, whose unit must
                // be the same as written (L0809), so only the call is
                // checked here.
                self.expr(target);
                self.expr(value);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                self.expr(e);
            }
            StmtKind::Return(Some(e)) => {
                let got = self.expr(e);
                if let Some((want, name)) = self.result.clone() {
                    self.store(&want, &got, e, &format!("the result of `{name}`"), None);
                }
            }
            StmtKind::Return(None) => {}
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    self.expr(c);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(each) = each {
                    self.declared_name(&each.item);
                    let from = match self.collection_of(&each.array) {
                        // A map gives its keys; a queue or set its items.
                        Some((_, item, _)) => item,
                        None => self.expr(&each.array),
                    };
                    let want = self.name_u(&each.item.norm);
                    let msg_dest = format!("its item `{}`", each.item.text);
                    let target = Expr {
                        kind: ExprKind::Name(each.item.clone()),
                        span: each.item.span,
                    };
                    self.store(&want, &from, &each.array, &msg_dest, Some(&target));
                }
                for arm in arms {
                    self.expr(&arm.cond);
                    self.block(&arm.body);
                }
                if let Some(b) = default {
                    self.block(b);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                self.expr(value);
                for b in branches {
                    self.block(&b.body);
                }
            }
        }
    }

    /// The unit of an expression, checking everything inside it.
    fn expr(&mut self, e: &Expr) -> U {
        match &e.kind {
            ExprKind::Int(_) | ExprKind::Decimal(_) => U::Flex,
            ExprKind::Bits(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Null => U::Skip,
            ExprKind::Name(n) => self.name_u(&n.norm),
            ExprKind::Index { base, indices } => {
                if let Some((CollKind::Map, key, value)) = self.collection(&base.norm) {
                    for i in indices {
                        let got = self.expr(i);
                        self.store(&key, &got, i, &format!("a key of `{}`", base.text), None);
                    }
                    return value;
                }
                for i in indices {
                    self.index(i, "an index");
                }
                self.name_u(&base.norm)
            }
            ExprKind::Element { base, indices } => {
                let b = self.expr(base);
                for i in indices {
                    self.index(i, "an index");
                }
                b
            }
            ExprKind::Field { base, field } => {
                self.expr(base);
                self.name_u(&field.norm)
            }
            ExprKind::Call { callee, args } => {
                let all: Vec<&Expr> = args.iter().collect();
                self.call(callee, &all, e)
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => match Method::find(&method.norm) {
                Some(m) => self.method(receiver, m, args),
                None => {
                    let all: Vec<&Expr> = std::iter::once(&**receiver).chain(args.iter()).collect();
                    self.call(method, &all, e)
                }
            },
            ExprKind::Restarts(_) => count_u(),
            ExprKind::Length { base, .. } => {
                self.expr(base);
                count_u()
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.expr(operand),
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => {
                self.expr(operand);
                U::Skip
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, lhs, rhs, e.span),
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    let want = self.name_u(&f.name.norm);
                    let target = Expr {
                        kind: ExprKind::Name(f.name.clone()),
                        span: f.name.span,
                    };
                    self.init(
                        &f.init,
                        &want,
                        &format!("field `{}`", f.name.text),
                        Some(&target),
                    );
                }
                U::Skip
            }
            ExprKind::IsNull { value, .. } => {
                self.expr(value);
                U::Skip
            }
            ExprKind::Otherwise { value, default } => {
                let l = self.expr(value);
                let r = self.expr(default);
                self.same("`otherwise`", e.span, (value, l), (default, r))
            }
            ExprKind::View {
                base,
                start,
                length,
            } => {
                let b = self.expr(base);
                self.index(start, "a view's start");
                if let Some(len) = length {
                    self.index(len, "a view's length");
                }
                b
            }
        }
    }

    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, span: Span) -> U {
        let l = self.expr(lhs);
        let r = self.expr(rhs);
        let what = format!("`{}`", op.symbol());
        match op {
            BinOp::Add | BinOp::Sub => self.same(&what, span, (lhs, l), (rhs, r)),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.same(&what, span, (lhs, l), (rhs, r));
                U::Skip
            }
            BinOp::Mul | BinOp::Div => {
                let sign = if op == BinOp::Mul { 1 } else { -1 };
                let symbol = if op == BinOp::Mul { "×" } else { "/" };
                match (l, r) {
                    (U::Skip, _) | (_, U::Skip) => U::Skip,
                    (U::Flex, U::Flex) => U::Flex,
                    (U::Dim { dim, how }, U::Flex) => U::Dim { dim, how },
                    (U::Flex, U::Dim { dim, how }) if sign == 1 => U::Dim { dim, how },
                    (U::Flex, U::Dim { dim, how }) => U::Dim {
                        dim: combine(&Dim::new(), &dim, -1),
                        how: format!("count / {}", group(&how)),
                    },
                    (U::Dim { dim: a, how: ha }, U::Dim { dim: b, how: hb }) => U::Dim {
                        dim: combine(&a, &b, sign),
                        how: format!(
                            "{} {symbol} {}",
                            if sign == 1 && !ha.contains('/') {
                                ha
                            } else {
                                group(&ha)
                            },
                            group(&hb)
                        ),
                    },
                }
            }
            BinOp::Rem | BinOp::Mod => match (l, r) {
                (U::Skip, _) | (_, U::Skip) => U::Skip,
                (l, U::Flex) => l,
                (U::Flex, r) => r,
                (U::Dim { dim: a, how: ha }, U::Dim { dim: b, how: hb }) => {
                    if b.is_empty() || a == b {
                        return U::Dim { dim: a, how: ha };
                    }
                    let msg = format!(
                        "the right side of {what} has the left side's unit or is `count`: {}, but {}",
                        self.describe(lhs, &a, &ha),
                        self.describe(rhs, &b, &hb)
                    );
                    self.err(
                        "L0712",
                        span,
                        msg,
                        "fix a name, or strip the unit deliberately with `to_count(...)`".into(),
                    );
                    U::Skip
                }
            },
            BinOp::And
            | BinOp::Or
            | BinOp::Xor
            | BinOp::ShiftLeft
            | BinOp::ShiftRight
            | BinOp::RotateLeft
            | BinOp::RotateRight
            | BinOp::WrapAdd
            | BinOp::WrapSub
            | BinOp::WrapMul => U::Skip,
        }
    }

    /// A call of a function, procedure, or built-in (`receiver.f(args)` is
    /// `f(receiver, args)`, R85). Its unit is its name's (R66).
    fn call(&mut self, callee: &Name, args: &[&Expr], call: &Expr) -> U {
        if let Some(b) = builtins::find(&callee.norm) {
            return self.builtin(b.name, args, call);
        }
        let units: Vec<U> = args.iter().map(|a| self.expr(a)).collect();
        if let Some(sig) = self.signatures.get(&callee.norm) {
            let params: Vec<(String, String)> = sig.params.clone();
            let name = sig.text.clone();
            for ((a, got), (norm, text)) in args.iter().zip(&units).zip(&params) {
                let want = self.name_u(norm);
                self.store(
                    &want,
                    got,
                    a,
                    &format!("parameter `{text}` of `{name}`"),
                    None,
                );
            }
        }
        self.name_u(&callee.norm)
    }

    fn builtin(&mut self, name: &str, args: &[&Expr], call: &Expr) -> U {
        let units: Vec<U> = args.iter().map(|a| self.expr(a)).collect();
        let arg = |k: usize| units.get(k).cloned().unwrap_or(U::Skip);
        match name {
            "file_length" | "character_code" => count_u(),
            "character_from_code" | "to_bits8" | "to_bits16" | "to_bits32" | "to_bits64" => {
                if let Some(a) = args.first() {
                    self.store(
                        &count_u(),
                        &arg(0),
                        a,
                        &format!("the argument of `{name}`"),
                        None,
                    );
                }
                U::Skip
            }
            "minimum" | "maximum" if args.len() == 2 => self.same(
                &format!("`{name}`"),
                call.span,
                (args[0], arg(0)),
                (args[1], arg(1)),
            ),
            "absolute_value" => arg(0),
            "to_count" => {
                if let U::Dim { dim, how } = arg(0) {
                    if !dim.is_empty() {
                        let from = if how == self.name_of(&dim) {
                            how
                        } else {
                            format!("{} ({how})", self.name_of(&dim))
                        };
                        self.conversions.push(Conversion {
                            span: call.span,
                            text: show(call),
                            from,
                        });
                    }
                }
                count_u()
            }
            _ => U::Skip,
        }
    }

    fn method(&mut self, receiver: &Expr, m: Method, args: &[Expr]) -> U {
        self.expr(receiver);
        let coll = self.collection_of(receiver);
        match m {
            Method::Add | Method::IndexOf | Method::Contains => {
                for a in args {
                    let got = self.expr(a);
                    if let Some((kind, item, _)) = &coll {
                        let what = if *kind == CollKind::Map {
                            format!("a key of `{}`", show(receiver))
                        } else {
                            format!("an item of `{}`", show(receiver))
                        };
                        self.store(item, &got, a, &what, None);
                    }
                }
                if m == Method::IndexOf {
                    count_u()
                } else {
                    U::Skip
                }
            }
            Method::TakeFirst | Method::TakeLast | Method::PeekFirst | Method::PeekLast => {
                match coll {
                    Some((CollKind::Map, _, value)) => value,
                    Some((_, item, _)) => item,
                    None => U::Skip,
                }
            }
            Method::Find | Method::FindLast => {
                args.iter().for_each(|a| {
                    self.expr(a);
                });
                count_u()
            }
            Method::StartsWith => {
                args.iter().for_each(|a| {
                    self.expr(a);
                });
                U::Skip
            }
            // A number read from text takes its unit from where it goes.
            Method::ParseInteger => U::Flex,
        }
    }
}

/// `kilometres / seconds` for `kilometres_per_second`, `feet * feet` for
/// `square_feet`: a likely definition for an undeclared unit's help.
fn suggest_compound(word: &str) -> Option<String> {
    if let Some((a, b)) = word.split_once("_per_") {
        if !a.is_empty() && !b.is_empty() {
            let b = match b {
                "second" => "seconds",
                "hour" => "hours",
                "minute" => "minutes",
                other => other,
            };
            return Some(format!("{a} / {b}"));
        }
    }
    if let Some(a) = word.strip_prefix("square_") {
        return Some(format!("{a} * {a}"));
    }
    if let Some(a) = word.strip_prefix("cubic_") {
        return Some(format!("{a} * {a} * {a}"));
    }
    None
}

/// Parenthesize a derivation that has an operator in it.
fn group(how: &str) -> String {
    if how.contains(' ') {
        format!("({how})")
    } else {
        how.to_string()
    }
}

/// Source-like text of an expression, for messages.
pub fn show(e: &Expr) -> String {
    let operand = |x: &Expr, parent: Option<BinOp>| -> String {
        match &x.kind {
            ExprKind::Binary { op, .. }
                if parent.is_some_and(|p| p == *op && p.is_associative()) =>
            {
                show(x)
            }
            ExprKind::Binary { .. } | ExprKind::Otherwise { .. } => format!("({})", show(x)),
            _ => show(x),
        }
    };
    let list = |v: &[Expr]| v.iter().map(show).collect::<Vec<_>>().join(", ");
    let indices = |v: &[Expr]| {
        v.iter()
            .map(|i| format!("[{}]", show(i)))
            .collect::<String>()
    };
    match &e.kind {
        ExprKind::Int(s) | ExprKind::Decimal(s) => s.clone(),
        ExprKind::Bits(v) => format!("0x{v:x}"),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Str(s) => format!("{s:?}"),
        ExprKind::Null => "null".into(),
        ExprKind::Name(n) => n.text.clone(),
        ExprKind::Index { base, indices: ix } => format!("{}{}", base.text, indices(ix)),
        ExprKind::Element { base, indices: ix } => format!("{}{}", show(base), indices(ix)),
        ExprKind::Call { callee, args } => format!("{}({})", callee.text, list(args)),
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } => format!("{}.{}({})", show(receiver), method.text, list(args)),
        ExprKind::Restarts(n) => format!("{}.restarts()", n.text),
        ExprKind::Length { base, used } => {
            format!("{}.{}", show(base), if *used { "size()" } else { "length" })
        }
        ExprKind::Unary { op, operand: x } => match op {
            UnOp::Neg => format!("-{}", operand(x, None)),
            UnOp::Not => format!("not {}", operand(x, None)),
        },
        ExprKind::Binary { op, lhs, rhs } => format!(
            "{} {} {}",
            operand(lhs, Some(*op)),
            op.symbol(),
            operand(rhs, None)
        ),
        ExprKind::Field { base, field } => format!("{}.{}", show(base), field.text),
        ExprKind::RecordLit { ty, .. } => format!("{} {{ ... }}", ty.text),
        ExprKind::IsNull { value, negated } => format!(
            "{} is {}null",
            operand(value, None),
            if *negated { "not " } else { "" }
        ),
        ExprKind::Otherwise { value, default } => format!(
            "{} otherwise {}",
            operand(value, None),
            operand(default, None)
        ),
        ExprKind::View {
            base,
            start,
            length,
        } => format!(
            "{}[{} for {}]",
            show(base),
            show(start),
            length.as_ref().map_or("all".into(), |l| show(l))
        ),
    }
}
