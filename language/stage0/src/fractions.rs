//! Bounded fractions (`_r`, LN-066, design notes 5.1): a number held as a
//! numerator and a denominator, the denominator at most a declared bound.
//!
//! ```text
//! variable gear__ratio_r range 0 .. 10__ratio_r denominator 1_000 := 1__ratio_r;
//! gear__ratio_r := (gear__ratio_r / 3__count_i).round_nearest_even();
//! write_output("{gear__ratio_r}\n");
//! ```
//!
//! The rules:
//! - A fraction's declaration says its range and its denominator's bound:
//!   `range LOW .. HIGH denominator D` (L1296), D from 1 to 2^31 - 1, so
//!   a sum or product of two has a denominator inside 64 bits. A constant
//!   takes its denominator from its value.
//! - A fraction is written `0.125__ratio_r` or `3__ratio_r` (any decimal is
//!   a fraction exactly), and a third is `1__ratio_r / 3__count_i`.
//! - `+ - * /` are exact. A result is stored as it is when its
//!   denominator surely fits the destination's bound: an operand's bound
//!   is its declared one (1 for a whole number, the literal's own for a
//!   literal), a sum, difference or product multiplies them, and a
//!   quotient multiplies the dividend's by the divisor's largest
//!   numerator. Otherwise the store names its rounding (L1291), one of
//!   the five methods every rounding in Lane names: `.round_nearest_even()`
//!   gives the nearest fraction with a denominator inside the bound,
//!   `.round_toward_negative()` the nearest below, and so on.
//! - A whole number becomes a fraction where it meets one, exactly. A
//!   fraction becomes a whole number only by a rounding (L1292). A
//!   rounding is written only where its value is stored (L1294), as a
//!   whole division's is.
//! - `<`, `<=`, `>`, `>=`, `==` and `!=` compare exactly.
//! - A hole shows a fraction in lowest terms as `numerator/denominator`:
//!   `7/3`, `-1/2`, `4/1`.
//! - Units: `+`, `-`, comparing and storing need one unit; `*` and `/`
//!   need a count on one side (or one unit on both sides of `/`, which
//!   gives a count). Other units, readings, and fixed point or floats
//!   mixed with fractions are not built (L1293, L1290).
//!
//! **How it runs.** This pass runs early, after names and dimensions
//! resolve. It checks the rules above and rewrites every fraction into a
//! `bounded_fraction` record (its numerator and denominator, in lowest
//! terms) and its operators into calls of Lane functions written once,
//! in `fractions.lane`, which every later pass and engine already knows:
//! so the VM and native code agree by construction. A store into a
//! declared range calls a check that stops with L1020 when the value is
//! outside it. Compared: Scheme and Haskell have unbounded rationals,
//! exact but of any size; Ada and SPARK have none (fixed point with a
//! `delta` instead); MATLAB's `rat` finds the nearest fraction with a
//! bounded denominator only as a function. Lane bounds the denominator in
//! the declaration, so the storage is known, and names each rounding.

use std::collections::HashMap;

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::span::Span;

/// The file number of `fractions.lane`'s functions, so a stop inside one
/// says where it is (`project::Sources::file_of`).
pub const FILE: u16 = 0xFFF0;
/// The name `fractions.lane` is shown by.
pub const PATH: &str = "<bounded fractions>";
/// The functions a fraction's operators become.
pub const SOURCE: &str = include_str!("fractions.lane");
/// The record a fraction is held in.
const RECIPE: &str = "record bounded_fraction {
    numerator__count_i range -9_223_372_036_854_775_807__count_i .. 9_223_372_036_854_775_807__count_i;
    denominator__count_i range 1__count_i .. 9_223_372_036_854_775_807__count_i;
}
";
const RECORD: &str = "bounded_fraction";
/// The largest denominator a declaration may bound (2^31 - 1).
pub const MOST_DENOMINATOR: i128 = 2_147_483_647;
/// The five roundings, in the order `fractions.lane` numbers them.
const ROUNDINGS: [&str; 5] = [
    "round_toward_negative",
    "round_toward_positive",
    "round_toward_zero",
    "round_away_from_zero",
    "round_nearest_even",
];
/// The most a bound is tracked to: past it, a bound is unknown.
const MOST: u128 = i64::MAX as u128;

/// A value exactly: numerator and denominator, in lowest terms, the
/// denominator at least 1.
type Q = (i128, i128);

fn gcd(a: i128, b: i128) -> i128 {
    let (mut a, mut b) = (a.abs(), b.abs());
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn reduced(n: i128, d: i128) -> Q {
    let g = gcd(n, d).max(1);
    let (n, d) = (n / g, d / g);
    if d < 0 {
        (-n, -d)
    } else {
        (n, d)
    }
}

/// `a <= b`.
fn at_most(a: Q, b: Q) -> bool {
    a.0 * b.1 <= b.0 * a.1
}

/// A number's unit and letter: `ratio` and `r` in `gear__ratio_r`, or in
/// a literal's unit `ratio_r`. `None` for a nullable number or a name
/// that isn't a number's.
fn split(unit: &str) -> Option<(&str, char)> {
    let (base, letter) = unit.rsplit_once('_')?;
    let letter = match letter {
        "i" => 'i',
        "q" => 'q',
        "r" => 'r',
        "f" => 'f',
        _ => return None,
    };
    (!base.is_empty()).then_some((base, letter))
}

/// The unit and letter of a name: `ratio` and `r` in `gear__ratio_r`.
fn of_name(norm: &str) -> Option<(&str, char)> {
    split(norm.rsplit_once("__")?.1)
}

fn is_fraction_name(norm: &str) -> bool {
    of_name(norm).is_some_and(|(_, l)| l == 'r')
}

/// A fraction name's record name: `gear__ratio_r` is
/// `gear_ratio__bounded_fraction` (`GEAR_RATIO__BOUNDED_FRACTION` for a
/// constant's).
fn mangled(n: &Name) -> Name {
    let (base, tail) = n.text.rsplit_once("__").unwrap_or((&n.text, ""));
    let unit = tail.rsplit_once('_').map_or(tail, |(u, _)| u);
    let upper = base.chars().any(|c| c.is_ascii_uppercase())
        && !base.chars().any(|c| c.is_ascii_lowercase());
    let text = if upper {
        format!(
            "{base}_{}__{}",
            unit.to_ascii_uppercase(),
            RECORD.to_ascii_uppercase()
        )
    } else {
        format!("{base}_{unit}__{RECORD}")
    };
    made_name(&text, n.span)
}

fn made_name(text: &str, span: Span) -> Name {
    Name {
        text: text.to_string(),
        norm: text.to_ascii_lowercase(),
        span,
        id: NodeId::NONE,
    }
}

/// A number's unit for the rules here: a bare number fits any.
#[derive(Clone, Debug, PartialEq)]
enum U {
    Any,
    Named(String),
}

impl U {
    fn count(&self) -> bool {
        match self {
            U::Any => true,
            U::Named(u) => u == "count",
        }
    }

    fn show(&self) -> String {
        match self {
            U::Any => "a bare number".to_string(),
            U::Named(u) => format!("`{u}`"),
        }
    }
}

/// One with the other: the unit two values share, if they do.
fn same(a: &U, b: &U) -> Option<U> {
    match (a, b) {
        (U::Any, x) | (x, U::Any) => Some(x.clone()),
        (U::Named(x), U::Named(y)) if x == y => Some(a.clone()),
        _ => None,
    }
}

/// A fraction's declaration: its unit, its denominator's bound, and its
/// range.
#[derive(Clone, Debug)]
struct Frac {
    unit: U,
    den: i128,
    low: Option<Q>,
    high: Option<Q>,
}

/// How a routine's parameter or result is held, for the rules here.
#[derive(Clone, Debug)]
enum Slot {
    Fraction(Frac),
    Whole(U),
    Other,
}

#[derive(Clone, Debug)]
struct Sig {
    params: Vec<Slot>,
    result: Slot,
}

/// A fraction-valued expression, rewritten: the `bounded_fraction` it is,
/// its unit, the most its denominator can be, and the most its size can
/// be (`None`: unknown).
struct Val {
    e: Expr,
    unit: U,
    den: Option<u128>,
    mag: Option<u128>,
}

fn mul(a: Option<u128>, b: Option<u128>) -> Option<u128> {
    a?.checked_mul(b?).filter(|v| *v <= MOST)
}

fn add(a: Option<u128>, b: Option<u128>) -> Option<u128> {
    a?.checked_add(b?).filter(|v| *v <= MOST)
}

/// Whether the program has a fraction or a `denominator` anywhere.
fn present(program: &Program) -> bool {
    struct Find(bool);
    impl crate::walk::VisitMut for Find {
        fn expr(&mut self, e: &mut Expr) {
            match &e.kind {
                ExprKind::Name(n) | ExprKind::Call { callee: n, .. }
                    if is_fraction_name(&n.norm) =>
                {
                    self.0 = true;
                }
                ExprKind::Int(num) | ExprKind::Decimal(num)
                    if num
                        .unit
                        .as_deref()
                        .and_then(split)
                        .is_some_and(|(_, l)| l == 'r') =>
                {
                    self.0 = true;
                }
                _ => crate::walk::walk_expr(self, e),
            }
        }
        fn decl_name(&mut self, name: &mut Name, _module_level: bool) {
            self.0 |= is_fraction_name(&name.norm);
        }
        fn stmt(&mut self, s: &mut Stmt) {
            if let StmtKind::Decl(d) = &s.kind {
                self.0 |= denominator(&d.range).is_some();
            }
            crate::walk::walk_stmt(self, s);
        }
    }
    let declared = |name: &Name, range: &Option<RangeSpec>| {
        is_fraction_name(&name.norm) || denominator(range).is_some()
    };
    for item in &program.items {
        let found = match item {
            Item::Decl(d) => declared(&d.name, &d.range),
            Item::Function(f) => {
                declared(&f.name, &f.result_range)
                    || f.params.iter().any(|p| declared(&p.name, &p.range))
            }
            Item::Record(r) => r.fields.iter().any(|f| declared(&f.name, &f.range)),
            Item::Outcome(o) => o
                .members
                .iter()
                .any(|m| m.payloads.iter().any(|p| declared(&p.name, &p.range))),
            _ => false,
        };
        if found {
            return true;
        }
    }
    let mut f = Find(false);
    let mut items: Vec<Item> = program
        .items
        .iter()
        .filter(|i| matches!(i, Item::Function(_)))
        .cloned()
        .collect();
    crate::walk::walk_items(&mut f, &mut items);
    f.0
}

/// The `denominator D` of a declared range, if written.
fn denominator(r: &Option<RangeSpec>) -> Option<&Expr> {
    match r {
        Some(RangeSpec::Bounds { denominator, .. }) => denominator.as_deref(),
        _ => None,
    }
}

/// Check every fraction and its uses, rewrite them into
/// `bounded_fraction` records and calls of `fractions.lane`, and add those
/// to the program (see the module comment).
pub fn lower(program: &mut Program) -> Vec<Diagnostic> {
    if !present(program) {
        return Vec::new();
    }
    let readings = program
        .items
        .iter()
        .chain(program.imported.iter().map(|i| &i.item))
        .filter_map(|i| match i {
            Item::Unit(u) if u.reading_of.is_some() => Some(u.name.norm.clone()),
            _ => None,
        })
        .collect();
    let mut p = Pass {
        sigs: HashMap::new(),
        scope: HashMap::new(),
        result: Slot::Other,
        diags: Vec::new(),
        file: None,
        readings,
    };
    p.declarations(program);
    let mut items = std::mem::take(&mut program.items);
    for item in &mut items {
        match item {
            Item::Function(f) => p.function(f),
            Item::Decl(d) if is_fraction_name(&d.name.norm) => {
                p.not_built(d.name.span, "a fraction at file level");
            }
            _ => {}
        }
    }
    program.items = items;
    add_library(program);
    p.diags
}

/// The `bounded_fraction` record and the functions of `fractions.lane`.
fn add_library(program: &mut Program) {
    let mut diags = Vec::new();
    let tokens = crate::lexer::lex_declarations(RECIPE, &mut diags, &mut Vec::new());
    let mut parser = crate::parser::Parser::new(&tokens);
    let mut records = parser.parse_recipe();
    for item in &mut records {
        if let Item::Record(r) = item {
            r.file = Some(PATH.to_string());
        }
    }
    let parsed = crate::parse_file(SOURCE, FILE);
    debug_assert!(diags.is_empty() && parsed.diags.is_empty());
    let mut items = records;
    items.append(&mut program.items);
    items.extend(parsed.program.items);
    program.items = items;
}

struct Pass {
    /// Each routine's parameters and result, by its name.
    sigs: HashMap<String, Sig>,
    /// The fractions in scope in the routine being rewritten, by name.
    scope: HashMap<String, Frac>,
    /// The result of the routine being rewritten.
    result: Slot,
    diags: Vec<Diagnostic>,
    /// The recipe a declaration being checked is in.
    file: Option<String>,
    /// The reading scales (R101), by name.
    readings: std::collections::HashSet<String>,
}

impl Pass {
    fn error(&mut self, code: &'static str, at: Span, msg: String, help: String) {
        let mut d = Diagnostic::error(code, at, msg).with_help(help);
        d.file.clone_from(&self.file);
        self.diags.push(d);
    }

    fn not_built(&mut self, at: Span, what: &str) {
        self.error(
            "L1290",
            at,
            format!("{what} is not built yet (LN-1898)"),
            "a fraction is built as a local, a parameter or a result, one value each: hold the others as whole numbers or fixed point for now".to_string(),
        );
    }

    // ----- declarations ---------------------------------------------------

    fn declarations(&mut self, program: &Program) {
        for item in &program.items {
            match item {
                Item::Function(f) => {
                    let params = f
                        .params
                        .iter()
                        .map(|p| self.slot(&p.name, &p.range, !p.dims.is_empty()))
                        .collect();
                    let result = self.slot(&f.name, &f.result_range, f.result_dims.is_some());
                    self.sigs
                        .insert(f.name.norm.clone(), Sig { params, result });
                }
                Item::Record(r) => {
                    self.file.clone_from(&r.file);
                    for fd in &r.fields {
                        self.nowhere(&fd.name, &fd.range, "a record's field");
                    }
                    self.file = None;
                }
                Item::Outcome(o) => {
                    self.file.clone_from(&o.file);
                    for m in &o.members {
                        for pl in &m.payloads {
                            self.nowhere(&pl.name, &pl.range, "an outcome's payload");
                        }
                    }
                    self.file = None;
                }
                _ => {}
            }
        }
        // An imported routine's fraction is its module's: not built yet.
        for i in &program.imported {
            if let Item::Function(f) = &i.item {
                let all = std::iter::once(&f.name).chain(f.params.iter().map(|p| &p.name));
                if all.into_iter().any(|n| is_fraction_name(&n.norm)) {
                    self.sigs.insert(
                        f.name.norm.clone(),
                        Sig {
                            params: Vec::new(),
                            result: Slot::Other,
                        },
                    );
                }
            }
        }
    }

    /// A fraction where none is built yet, or a `denominator` on a name
    /// that isn't a fraction.
    fn nowhere(&mut self, name: &Name, range: &Option<RangeSpec>, what: &str) {
        if is_fraction_name(&name.norm) {
            self.not_built(name.span, &format!("a fraction as {what}"));
        } else if let Some(d) = denominator(range) {
            let at = d.span;
            self.no_denominator(name, at);
        }
    }

    fn no_denominator(&mut self, name: &Name, at: Span) {
        self.error(
            "L1297",
            at,
            format!("`{}` isn't a fraction, so it has no denominator", name.text),
            "only a bounded fraction, a name ending `_r` (`gear__ratio_r`), declares `denominator D`; a whole number's or fixed point's range has none".to_string(),
        );
    }

    /// A parameter's or result's slot, its fraction's declaration checked.
    fn slot(&mut self, name: &Name, range: &Option<RangeSpec>, array: bool) -> Slot {
        if is_fraction_name(&name.norm) {
            if array {
                self.not_built(name.span, "an array of fractions");
                return Slot::Other;
            }
            return Slot::Fraction(self.frac(name, range));
        }
        if let Some(d) = denominator(range) {
            let at = d.span;
            self.no_denominator(name, at);
        }
        match of_name(&name.norm) {
            Some((u, 'i')) if !array => Slot::Whole(U::Named(u.to_string())),
            _ => Slot::Other,
        }
    }

    /// A fraction's declaration, checked: `range LOW .. HIGH denominator
    /// D`. A bad one is reported and read as a whole number's, so its uses
    /// say nothing more.
    fn frac(&mut self, name: &Name, range: &Option<RangeSpec>) -> Frac {
        let unit = of_name(&name.norm).map_or("count", |(u, _)| u).to_string();
        let mut f = Frac {
            unit: U::Named(unit.clone()),
            den: 1,
            low: None,
            high: None,
        };
        if self.readings.contains(&unit) {
            self.error(
                "L1293",
                name.span,
                format!("`{}` is a fraction of a reading scale, which isn't built yet (LN-1898)", name.text),
                "a fraction is built in a difference unit (`seconds`, not a reading of it, R101): subtract the reading's zero first".to_string(),
            );
        }
        let Some(RangeSpec::Bounds {
            low,
            high,
            denominator: Some(den),
            wrapping,
            span,
        }) = range
        else {
            let at = range.as_ref().map_or(name.span, RangeSpec::span);
            self.error(
                "L1296",
                at,
                format!("`{}` is a fraction: it declares its range and its denominator's bound", name.text),
                format!("write `{} range 0 .. 10__{unit}_r denominator 1_000`: the values it holds, and the largest denominator they have", name.text),
            );
            return f;
        };
        if let Some(w) = wrapping {
            self.error(
                "L1296",
                *w,
                "a fraction's range doesn't wrap".to_string(),
                "a wrapping range holds whole numbers or fixed point (LN-028); drop `wrapping`"
                    .to_string(),
            );
        }
        let bound = |e: &Expr| -> Option<Q> {
            let (q, u) = literal(e)?;
            match u {
                None => Some(q),
                Some((b, 'r' | 'i')) if b == unit => Some(q),
                _ => None,
            }
        };
        match (bound(low), bound(high)) {
            (Some(l), Some(h)) if at_most(l, h) => {
                f.low = Some(l);
                f.high = Some(h);
            }
            (Some(_), Some(_)) => self.error(
                "L1296",
                *span,
                format!("`{}`'s range is empty: its low bound is above its high one", name.text),
                "write the smaller bound first: `range -1__ratio_r .. 1__ratio_r`".to_string(),
            ),
            _ => self.error(
                "L1296",
                *span,
                format!("`{}`'s bounds are numbers written in its unit", name.text),
                format!("write each bound as a number of `{unit}`: `0`, `10__{unit}_r`, `-0.5__{unit}_r`"),
            ),
        }
        match literal(den) {
            Some(((d, 1), None | Some(("count", 'i')))) if (1..=MOST_DENOMINATOR).contains(&d) => {
                f.den = d;
            }
            _ => self.error(
                "L1296",
                den.span,
                "a fraction's denominator bound is a whole number from 1 to 2_147_483_647".to_string(),
                "write it as a number, `denominator 1_000`: the bound keeps a sum or product of two fractions inside 64 bits".to_string(),
            ),
        }
        f
    }

    // ----- routines -------------------------------------------------------

    fn function(&mut self, f: &mut Function) {
        let Some(sig) = self.sigs.get(&f.name.norm).cloned() else {
            return;
        };
        self.scope.clear();
        for (p, slot) in f.params.iter_mut().zip(&sig.params) {
            if let Slot::Fraction(fr) = slot {
                self.scope.insert(p.name.norm.clone(), fr.clone());
                p.name = mangled(&p.name);
                p.range = None;
            }
        }
        if let Slot::Fraction(_) = sig.result {
            f.name = mangled(&f.name);
            if let Some(r) = &mut f.result {
                *r = mangled(r);
            }
            f.result_range = None;
        }
        self.result = sig.result.clone();
        let mut body = std::mem::replace(
            &mut f.body,
            Block {
                stmts: Vec::new(),
                open: f.span,
                close: f.span,
                proofs: Vec::new(),
            },
        );
        crate::walk::walk_block(self, &mut body);
        f.body = body;
        for e in f.requires.iter_mut().chain(f.ensures.iter_mut()) {
            crate::walk::VisitMut::expr(self, e);
        }
    }

    fn decl(&mut self, d: &mut Decl) {
        if !is_fraction_name(&d.name.norm) {
            if let Some(at) = denominator(&d.range).map(|e| e.span) {
                let name = d.name.clone();
                self.no_denominator(&name, at);
            }
            let unit = match of_name(&d.name.norm) {
                Some((u, 'i')) if d.dims.is_empty() => Some(U::Named(u.to_string())),
                _ => None,
            };
            match &mut d.init {
                Some(Init::Expr(e)) if is_frac(e) => match unit {
                    Some(u) => self.store_whole(&u, e),
                    None => self.misplaced(e),
                },
                Some(init) => crate::walk::walk_init(self, init),
                None => {}
            }
            return;
        }
        if !d.dims.is_empty() {
            self.not_built(d.name.span, "an array of fractions");
        }
        let mut f = if d.is_const && d.range.is_none() {
            // A constant's denominator is its value's.
            Frac {
                unit: U::Named(
                    of_name(&d.name.norm)
                        .map_or("count", |(u, _)| u)
                        .to_string(),
                ),
                den: MOST_DENOMINATOR,
                low: None,
                high: None,
            }
        } else {
            let name = d.name.clone();
            self.frac(&name, &d.range)
        };
        match &mut d.init {
            Some(Init::Expr(e)) if d.is_const && d.range.is_none() => {
                let v = self.operand(take(e));
                self.same_unit(&f.unit, &v.unit, v.e.span, "stored");
                f.den = v.den.map_or(MOST_DENOMINATOR, |x| x as i128);
                *e = v.e;
            }
            Some(Init::Expr(e)) => self.store(&f, e),
            Some(init @ (Init::List { .. } | Init::Fill { .. })) => {
                let at = init.span();
                self.not_built(at, "an array of fractions");
            }
            None => {}
        }
        self.scope.insert(d.name.norm.clone(), f);
        d.name = mangled(&d.name);
        d.range = None;
    }

    // ----- stores ---------------------------------------------------------

    /// `e` stored into the fraction `f`: exact if its denominator surely
    /// fits, rounded where the store names it, and checked in `f`'s range.
    fn store(&mut self, f: &Frac, e: &mut Expr) {
        let span = e.span;
        let taken = take(e);
        let (v, rounded) = match rounding(&taken) {
            Some(k) => {
                let v = self.operand(unrounded(taken));
                let out = call(
                    "bounded_fraction_rounded__bounded_fraction",
                    vec![v.e, lit(f.den, span), lit(k as i128, span)],
                    span,
                );
                (
                    Val {
                        e: out,
                        den: Some(f.den as u128),
                        ..v
                    },
                    true,
                )
            }
            None => (self.operand(taken), false),
        };
        self.same_unit(&f.unit, &v.unit, span, "stored");
        if !rounded && v.den.map_or(true, |d| d > f.den as u128) {
            let most = v.den.map_or("more than 64 bits hold".to_string(), |d| {
                show_int(d as i128)
            });
            self.error(
                "L1291",
                span,
                format!(
                    "this fraction's denominator can be up to {most}, more than the {} its place holds",
                    show_int(f.den)
                ),
                "name the rounding where it is stored: `(...).round_nearest_even()` gives the nearest fraction that fits, and `round_toward_negative`, `round_toward_positive`, `round_toward_zero` or `round_away_from_zero` one on that side".to_string(),
            );
        }
        let within = match (f.low, f.high, v.mag) {
            (Some(l), Some(h), Some(m)) => {
                let m = m as i128;
                at_most(l, (-m, 1)) && at_most((m, 1), h)
            }
            _ => false,
        };
        *e = match (f.low, f.high) {
            (Some(l), Some(h)) if !within => call(
                "bounded_fraction_kept__bounded_fraction",
                vec![v.e, record(l, span), record(h, span)],
                span,
            ),
            _ => v.e,
        };
    }

    /// A fraction stored into a whole number of unit `u`: only by a
    /// rounding (L1292).
    fn store_whole(&mut self, u: &U, e: &mut Expr) {
        let span = e.span;
        let taken = take(e);
        let Some(k) = rounding(&taken) else {
            self.error(
                "L1292",
                span,
                "a fraction is stored into a whole number without a rounding".to_string(),
                "name how it rounds: `(...).round_toward_zero()`, or `round_toward_negative`, `round_toward_positive`, `round_away_from_zero`, `round_nearest_even`".to_string(),
            );
            *e = Expr::new(ExprKind::Int("0".into()), span);
            return;
        };
        let v = self.operand(unrounded(taken));
        self.same_unit(u, &v.unit, span, "stored");
        let whole = call(
            "bounded_fraction_whole_rounded__count_i",
            vec![v.e, lit(k as i128, span)],
            span,
        );
        *e = match u {
            U::Named(n) if n != "count" => bin(
                BinOp::Mul,
                whole,
                Expr::new(
                    ExprKind::Int(crate::lexer::Num::named("1", format!("{n}_i"))),
                    span,
                ),
                span,
            ),
            _ => whole,
        };
    }

    fn same_unit(&mut self, want: &U, got: &U, at: Span, how: &str) {
        if same(want, got).is_none() {
            self.error(
                "L1293",
                at,
                format!("a fraction of {} is {how} where one of {} goes", got.show(), want.show()),
                "a fraction keeps its unit: `+`, `-`, comparing and storing need one unit, and `*` or `/` a count on one side".to_string(),
            );
        }
    }

    /// A fraction where no fraction goes (L1295): replaced by 0, so the
    /// checker says nothing more of it.
    fn misplaced(&mut self, e: &mut Expr) {
        let span = e.span;
        self.error(
            "L1295",
            span,
            "a fraction is used where it can't go yet".to_string(),
            "a fraction is stored, passed to a fraction parameter, compared, shown in a hole, or used in `+ - * /` with another; for a built-in or an index, round it to a whole number first: `x__ratio_i := x__ratio_r.round_toward_zero();`".to_string(),
        );
        *e = Expr::new(ExprKind::Int("0".into()), span);
    }

    // ----- expressions ----------------------------------------------------

    /// An operand of a fraction's arithmetic, comparison or store,
    /// rewritten into its `bounded_fraction`. A whole number becomes one.
    fn operand(&mut self, e: Expr) -> Val {
        let span = e.span;
        match &e.kind {
            ExprKind::Name(n) if is_fraction_name(&n.norm) => {
                let Some(f) = self.scope.get(&n.norm).cloned() else {
                    // Not declared here: the checker says so (L0605), or
                    // its file-level declaration was L1290.
                    return Val {
                        unit: U::Named(of_name(&n.norm).map_or("count", |(u, _)| u).to_string()),
                        e,
                        den: Some(1),
                        mag: None,
                    };
                };
                let mag = magnitude(&f);
                return Val {
                    e: Expr::new(ExprKind::Name(mangled(n)), span),
                    unit: f.unit,
                    den: Some(f.den as u128),
                    mag,
                };
            }
            ExprKind::Int(num) | ExprKind::Decimal(num)
                if num
                    .unit
                    .as_deref()
                    .and_then(split)
                    .is_some_and(|(_, l)| l == 'r') =>
            {
                let (q, u) = literal(&e).unwrap_or(((0, 1), None));
                let unit = u.map_or(U::Any, |(b, _)| U::Named(b.to_string()));
                return Val {
                    e: record(q, span),
                    unit,
                    den: Some(q.1 as u128),
                    mag: Some(q.0.unsigned_abs().div_ceil(q.1 as u128)),
                };
            }
            _ if rounding(&e).is_some() && is_frac(&e) => {
                let m = ROUNDINGS[rounding(&e).unwrap_or(0)];
                self.error(
                    "L1294",
                    span,
                    format!("a fraction's `.{m}()` is written only where its value is stored"),
                    "store the rounded value in a name first, then use the name: `x__ratio_r := (a__ratio_r * b__ratio_r).round_nearest_even();`".to_string(),
                );
                return placeholder(span);
            }
            _ => {}
        }
        let mut e = e;
        match into_kind_ref(&mut e) {
            ExprKind::Call { callee, args } if is_fraction_name(&callee.norm) => {
                let sig = self.sigs.get(&callee.norm).cloned();
                let Some(Sig {
                    result: Slot::Fraction(f),
                    ..
                }) = &sig
                else {
                    self.not_built(
                        callee.span,
                        &format!("`{}`, a fraction from another module,", callee.text),
                    );
                    return placeholder(span);
                };
                let mut args = std::mem::take(args);
                self.args(sig.as_ref().unwrap(), &mut args);
                Val {
                    e: Expr::new(
                        ExprKind::Call {
                            callee: mangled(callee),
                            args,
                        },
                        span,
                    ),
                    unit: f.unit.clone(),
                    den: Some(f.den as u128),
                    mag: magnitude(f),
                }
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } if is_frac(operand) => {
                let v = self.operand(take(operand));
                Val {
                    e: call(
                        "bounded_fraction_negated__bounded_fraction",
                        vec![v.e],
                        span,
                    ),
                    ..v
                }
            }
            // A division of whole numbers where a fraction goes is the
            // fraction's: `x__count_i / 3__count_i` is exactly a third of x.
            ExprKind::Binary { op, lhs, rhs }
                if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_))
                    && (is_frac(lhs) || is_frac(rhs) || *op == BinOp::Div(Rounding::Exact)) =>
            {
                let op = *op;
                let a = self.operand(take(lhs));
                let b = self.operand(take(rhs));
                self.arithmetic(op, a, b, span)
            }
            _ => self.whole(e),
        }
    }

    fn arithmetic(&mut self, op: BinOp, a: Val, b: Val, span: Span) -> Val {
        let unit = match op {
            BinOp::Add | BinOp::Sub => same(&a.unit, &b.unit),
            BinOp::Mul if a.unit.count() => Some(b.unit.clone()),
            BinOp::Mul if b.unit.count() => Some(a.unit.clone()),
            BinOp::Div(_) if b.unit.count() => Some(a.unit.clone()),
            BinOp::Div(_) if a.unit == b.unit => Some(U::Named("count".to_string())),
            _ => None,
        };
        let unit = unit.unwrap_or_else(|| {
            self.error(
                "L1293",
                span,
                format!(
                    "`{}` of a fraction of {} and one of {} isn't built",
                    op.symbol(),
                    a.unit.show(),
                    b.unit.show()
                ),
                "`+` and `-` need one unit; `*` and `/` a count on one side, and `/` gives a count of one unit over itself. Other units' products are not built for fractions yet (LN-1898)".to_string(),
            );
            a.unit.clone()
        });
        let (helper, den, mag) = match op {
            BinOp::Add => ("sum", mul(a.den, b.den), add(a.mag, b.mag)),
            BinOp::Sub => ("difference", mul(a.den, b.den), add(a.mag, b.mag)),
            BinOp::Mul => ("product", mul(a.den, b.den), mul(a.mag, b.mag)),
            _ => ("quotient", mul(a.den, mul(b.mag, b.den)), None),
        };
        Val {
            e: call(
                &format!("bounded_fraction_{helper}__bounded_fraction"),
                vec![a.e, b.e],
                span,
            ),
            unit,
            den,
            mag,
        }
    }

    /// A whole number where a fraction goes: the fraction it is exactly.
    fn whole(&mut self, mut e: Expr) -> Val {
        let span = e.span;
        let unit = match whole_unit(&e) {
            Ok(Some(u)) => u,
            Ok(None) => {
                self.error(
                    "L1293",
                    span,
                    "this whole number's unit isn't plain where it meets a fraction".to_string(),
                    "store it in a name of its unit first (`n__metres_i`), then use the name with the fraction".to_string(),
                );
                U::Any
            }
            Err(what) => {
                if what == "fixed point" || what == "a float" {
                    self.not_built(span, &format!("{what} with a fraction"));
                } else {
                    self.error(
                        "L1295",
                        span,
                        format!("{what} is used with a fraction"),
                        "a fraction's arithmetic and comparisons take fractions and whole numbers"
                            .to_string(),
                    );
                }
                return placeholder(span);
            }
        };
        if let U::Named(u) = &unit {
            if self.readings.contains(u) {
                self.error(
                    "L1293",
                    span,
                    format!("`{u}` is a reading scale, and fractions of a reading aren't built yet (LN-1898)"),
                    "subtract the reading's zero first, so it is a difference (R101)".to_string(),
                );
            }
        }
        crate::walk::VisitMut::expr(self, &mut e);
        let mag = match literal(&e) {
            Some(((n, 1), _)) => Some(n.unsigned_abs()),
            _ => None,
        };
        // The count it is: a whole number of another unit, divided by its
        // own 1 (exact), so the record holds a count and the unit is kept
        // here.
        let counted = match &unit {
            U::Named(u) if u != "count" => {
                let one = Expr::new(
                    ExprKind::Int(crate::lexer::Num::named("1", format!("{u}_i"))),
                    span,
                );
                bin(BinOp::Div(Rounding::TowardZero), e, one, span)
            }
            _ => e,
        };
        Val {
            e: call(
                "bounded_fraction_whole__bounded_fraction",
                vec![counted],
                span,
            ),
            unit,
            den: Some(1),
            mag,
        }
    }

    /// A call's arguments, each stored into its parameter.
    fn args(&mut self, sig: &Sig, args: &mut [Expr]) {
        for (i, a) in args.iter_mut().enumerate() {
            match sig.params.get(i) {
                Some(Slot::Fraction(f)) => self.store(f, a),
                Some(Slot::Whole(u)) if is_frac(a) => self.store_whole(u, a),
                _ if is_frac(a) => self.misplaced(a),
                _ => crate::walk::VisitMut::expr(self, a),
            }
        }
    }

    /// A text literal's holes: a fraction shows as `numerator/denominator`.
    fn holes(&mut self, parts: &mut Vec<HolePart>) {
        let old = std::mem::take(parts);
        for part in old {
            match part {
                HolePart::Value(e) if is_frac(&e) => {
                    let span = e.span;
                    let v = self.operand(e);
                    if !matches!(v.e.kind, ExprKind::Name(_)) {
                        parts.push(HolePart::Value(Expr::new(ExprKind::Int("0".into()), span)));
                        continue;
                    }
                    let field = |f: &str| {
                        HolePart::Value(Expr::new(
                            ExprKind::Field {
                                base: Box::new(v.e.clone()),
                                field: made_name(f, span),
                            },
                            span,
                        ))
                    };
                    parts.push(field("numerator__count_i"));
                    parts.push(HolePart::Text("/".to_string()));
                    parts.push(field("denominator__count_i"));
                }
                HolePart::Formatted(mut e, f) if is_frac(&e) => {
                    self.error(
                        "L1295",
                        e.span,
                        "a fraction's hole names no format yet".to_string(),
                        format!(
                            "write `{{{}}}`: a fraction shows as `numerator/denominator`",
                            crate::units::show(&e)
                        ),
                    );
                    e = Expr::new(ExprKind::Int("0".into()), e.span);
                    parts.push(HolePart::Formatted(e, f));
                }
                mut other => {
                    if let HolePart::Value(e) | HolePart::Formatted(e, _) | HolePart::Fixed(e, _) =
                        &mut other
                    {
                        crate::walk::VisitMut::expr(self, e);
                    }
                    parts.push(other);
                }
            }
        }
    }
}

impl crate::walk::VisitMut for Pass {
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let into = match &target.kind {
                    ExprKind::Name(n) => {
                        if is_fraction_name(&n.norm) {
                            self.scope.get(&n.norm).cloned().map(Slot::Fraction)
                        } else {
                            match of_name(&n.norm) {
                                Some((u, 'i')) => Some(Slot::Whole(U::Named(u.to_string()))),
                                _ => None,
                            }
                        }
                    }
                    _ => None,
                };
                match into {
                    Some(Slot::Fraction(f)) => {
                        if let ExprKind::Name(n) = &mut target.kind {
                            *n = mangled(n);
                        }
                        self.store(&f, value);
                    }
                    Some(Slot::Whole(u)) if is_frac(value) => self.store_whole(&u, value),
                    _ => {
                        if let ExprKind::Name(n) = &target.kind {
                            if is_fraction_name(&n.norm) {
                                // Not declared here: the checker says so
                                // (L0605), and nothing more is said of it.
                                let f = Frac {
                                    unit: U::Named(
                                        of_name(&n.norm).map_or("count", |(u, _)| u).to_string(),
                                    ),
                                    den: MOST_DENOMINATOR,
                                    low: None,
                                    high: None,
                                };
                                self.store(&f, value);
                                return;
                            }
                        }
                        crate::walk::VisitMut::expr(self, target);
                        if is_frac(value) {
                            self.misplaced(value);
                        } else {
                            crate::walk::VisitMut::expr(self, value);
                        }
                    }
                }
            }
            StmtKind::Return { value, cond } => {
                if let Some(c) = cond {
                    crate::walk::VisitMut::expr(self, c);
                }
                if let Some(v) = value {
                    match self.result.clone() {
                        Slot::Fraction(f) => self.store(&f, v),
                        Slot::Whole(u) if is_frac(v) => self.store_whole(&u, v),
                        _ if is_frac(v) => self.misplaced(v),
                        _ => crate::walk::VisitMut::expr(self, v),
                    }
                }
            }
            _ => crate::walk::walk_stmt(self, s),
        }
    }

    fn expr(&mut self, e: &mut Expr) {
        let frac = is_frac(e);
        let round = rounding(e).is_some();
        match &mut e.kind {
            ExprKind::Binary { op, lhs, rhs }
                if matches!(
                    op,
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
                ) && (is_frac(lhs) || is_frac(rhs)) =>
            {
                let span = e.span;
                let a = self.operand(take(lhs));
                let b = self.operand(take(rhs));
                self.same_unit(&a.unit, &b.unit, span, "compared");
                *lhs = Box::new(call(
                    "bounded_fraction_compared__count_i",
                    vec![a.e, b.e],
                    span,
                ));
                *rhs = Box::new(Expr::new(ExprKind::Int("0".into()), span));
            }
            ExprKind::Holes { parts, .. } => self.holes(parts),
            ExprKind::Call { callee, args } if !is_fraction_name(&callee.norm) => {
                match self.sigs.get(&callee.norm).cloned() {
                    Some(sig) => self.args(&sig, args),
                    None => {
                        for a in args.iter_mut() {
                            if is_frac(a) {
                                self.misplaced(a);
                            } else {
                                crate::walk::VisitMut::expr(self, a);
                            }
                        }
                    }
                }
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if !round && !frac => {
                if let Some(sig) = self.sigs.get(&method.norm).cloned() {
                    let mut all = vec![take(receiver)];
                    all.append(args);
                    self.args(&sig, &mut all);
                    let mut rest = all.into_iter();
                    *receiver = Box::new(rest.next().unwrap());
                    *args = rest.collect();
                } else {
                    if is_frac(receiver) {
                        self.misplaced(receiver);
                    } else {
                        crate::walk::VisitMut::expr(self, receiver);
                    }
                    for a in args.iter_mut() {
                        if is_frac(a) {
                            self.misplaced(a);
                        } else {
                            crate::walk::VisitMut::expr(self, a);
                        }
                    }
                }
            }
            _ if frac => {
                // A rounding away from a store is L1294; anything else is
                // L1295.
                if round {
                    let span = e.span;
                    let _ = self.operand(take_expr(e, span));
                    *e = Expr::new(ExprKind::Int("0".into()), span);
                } else {
                    self.misplaced(e);
                }
            }
            _ => crate::walk::walk_expr(self, e),
        }
    }
}

// ----- the syntax a fraction is read from ---------------------------------

/// Whether `e` is a fraction, by its names alone: a fraction's name, a
/// call of a fraction-valued routine, a fraction literal, or arithmetic or
/// a rounding with one of those.
fn is_frac(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Call { callee: n, .. } => is_fraction_name(&n.norm),
        ExprKind::Int(num) | ExprKind::Decimal(num) => num
            .unit
            .as_deref()
            .and_then(split)
            .is_some_and(|(_, l)| l == 'r'),
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => is_frac(operand),
        ExprKind::Binary { op, lhs, rhs }
            if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_)) =>
        {
            is_frac(lhs) || is_frac(rhs)
        }
        ExprKind::MethodCall { receiver, .. } if rounding(e).is_some() => is_frac(receiver),
        _ => false,
    }
}

/// `e` without its rounding: the receiver of `x.round_...()`, or the
/// division of `(a / b).round_...()`, which the parser keeps in the `/`.
fn unrounded(e: Expr) -> Expr {
    let span = e.span;
    match into_kind(e) {
        ExprKind::MethodCall { receiver, .. } => *receiver,
        ExprKind::Binary { lhs, rhs, .. } => bin(BinOp::Div(Rounding::Exact), *lhs, *rhs, span),
        kind => Expr::new(kind, span),
    }
}

/// The method number of `e.round_...()`, if `e` is one, as
/// `fractions.lane` numbers them.
fn rounding(e: &Expr) -> Option<usize> {
    match &e.kind {
        ExprKind::Binary {
            op: BinOp::Div(r), ..
        } if *r != Rounding::Exact => Rounding::METHODS.iter().position(|m| m == r),
        ExprKind::MethodCall { method, args, .. } if args.is_empty() => {
            ROUNDINGS.iter().position(|r| *r == method.norm)
        }
        _ => None,
    }
}

/// A whole number's unit: `Ok(Some(u))`, `Ok(None)` when it is whole but
/// its unit isn't plain from its names, or `Err` with what it is when it
/// isn't a whole number.
fn whole_unit(e: &Expr) -> Result<Option<U>, &'static str> {
    let named = |n: &str| match of_name(n) {
        Some((u, 'i')) => Ok(Some(U::Named(u.to_string()))),
        Some((_, 'q')) => Err("fixed point"),
        Some((_, 'f')) => Err("a float"),
        _ => Err("a value that isn't a number"),
    };
    match &e.kind {
        ExprKind::Name(n) | ExprKind::Call { callee: n, .. } | ExprKind::Index { base: n, .. } => {
            named(&n.norm)
        }
        ExprKind::Field { field, .. } => named(&field.norm),
        ExprKind::Int(num) => match num.unit.as_deref().and_then(split) {
            None => Ok(Some(U::Any)),
            Some((u, 'i')) => Ok(Some(U::Named(u.to_string()))),
            _ => Err("a value that isn't a whole number"),
        },
        ExprKind::Decimal(_) => Err("fixed point"),
        ExprKind::Float { .. } => Err("a float"),
        ExprKind::Length { .. } | ExprKind::DimLength { .. } | ExprKind::Restarts(_) => {
            Ok(Some(U::Named("count".to_string())))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => whole_unit(operand),
        ExprKind::Binary {
            op: BinOp::Div(r),
            lhs,
            rhs,
        } if *r != Rounding::Exact => {
            let (a, b) = (whole_unit(lhs)?, whole_unit(rhs)?);
            Ok(match (a, b) {
                (Some(a), Some(b)) if b.count() => Some(a),
                (Some(a), Some(b)) if a == b => Some(U::Named("count".to_string())),
                _ => None,
            })
        }
        ExprKind::Binary { op, lhs, rhs } => {
            let (a, b) = (whole_unit(lhs)?, whole_unit(rhs)?);
            Ok(match (op, a, b) {
                (BinOp::Add | BinOp::Sub, Some(a), Some(b)) => same(&a, &b),
                (BinOp::Mul | BinOp::Rem | BinOp::Mod, Some(a), Some(b)) if a.count() => Some(b),
                (BinOp::Mul | BinOp::Rem | BinOp::Mod, Some(a), Some(b)) if b.count() => Some(a),
                _ => None,
            })
        }
        ExprKind::MethodCall { receiver, .. } if rounding(e).is_some() => match &receiver.kind {
            ExprKind::Binary {
                op: BinOp::Div(_),
                lhs,
                rhs,
            } => {
                let (a, b) = (whole_unit(lhs)?, whole_unit(rhs)?);
                Ok(match (a, b) {
                    (Some(a), Some(b)) if b.count() => Some(a),
                    (Some(a), Some(b)) if a == b => Some(U::Named("count".to_string())),
                    _ => None,
                })
            }
            _ => whole_unit(receiver),
        },
        _ => Err("a value that isn't a number"),
    }
}

/// A number literal's exact value and unit, with a minus sign: `0.125__ratio_r`
/// is 1/8 of `ratio`.
fn literal(e: &Expr) -> Option<(Q, Option<(&str, char)>)> {
    match &e.kind {
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => literal(operand).map(|((n, d), u)| ((-n, d), u)),
        ExprKind::Int(num) | ExprKind::Decimal(num) => {
            let unit = match num.unit.as_deref() {
                Some(u) => Some(split(u)?),
                None => None,
            };
            let digits = num.digits.replace('_', "");
            let (whole, frac) = digits.split_once('.').unwrap_or((&digits, ""));
            if frac.len() > 18 {
                return None;
            }
            let scale = 10i128.checked_pow(frac.len() as u32)?;
            let n = format!("{whole}{frac}").parse::<i128>().ok()?;
            Some((reduced(n, scale), unit))
        }
        _ => None,
    }
}

/// The most a fraction declared `f` can be, in size: `None` without a
/// range.
fn magnitude(f: &Frac) -> Option<u128> {
    let (l, h) = (f.low?, f.high?);
    let up = |q: Q| q.0.unsigned_abs().div_ceil(q.1 as u128);
    Some(up(l).max(up(h)))
}

// ----- building the rewritten syntax --------------------------------------

/// An expression's kind, taken out of it (`Expr` has a `Drop`).
fn into_kind(mut e: Expr) -> ExprKind {
    std::mem::replace(&mut e.kind, ExprKind::Null)
}

fn into_kind_ref(e: &mut Expr) -> &mut ExprKind {
    &mut e.kind
}

fn take(b: &mut Expr) -> Expr {
    let span = b.span;
    std::mem::replace(b, Expr::new(ExprKind::Null, span))
}

fn take_expr(e: &mut Expr, span: Span) -> Expr {
    std::mem::replace(e, Expr::new(ExprKind::Null, span))
}

fn placeholder(span: Span) -> Val {
    Val {
        e: record((0, 1), span),
        unit: U::Any,
        den: Some(1),
        mag: Some(0),
    }
}

fn bin(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    Expr::new(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

fn call(name: &str, args: Vec<Expr>, span: Span) -> Expr {
    Expr::new(
        ExprKind::Call {
            callee: made_name(name, span),
            args,
        },
        span,
    )
}

/// The count `k`, written as a count (0 bare).
fn lit(k: i128, span: Span) -> Expr {
    let num = if k == 0 {
        "0".into()
    } else {
        crate::lexer::Num::named(k.unsigned_abs().to_string(), "count_i")
    };
    let e = Expr::new(ExprKind::Int(num), span);
    if k < 0 {
        Expr::new(
            ExprKind::Unary {
                op: UnOp::Neg,
                operand: Box::new(e),
            },
            span,
        )
    } else {
        e
    }
}

/// The fraction `q` as a `bounded_fraction`. (A record literal would
/// put its fields on one line, which the checker refuses, L0603.)
fn record(q: Q, span: Span) -> Expr {
    call(
        "bounded_fraction_made__bounded_fraction",
        vec![lit(q.0, span), lit(q.1, span)],
        span,
    )
}

fn show_int(k: i128) -> String {
    let digits = k.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('_');
        }
        out.push(c);
    }
    if k < 0 {
        format!("-{out}")
    } else {
        out
    }
}
