//! Unit checking and conversions (R3, R4, R25, R44, R96, R101). Checking
//! is compile time only; the one thing that reaches the engines and native
//! code is a conversion (`ExprKind::Convert`), wrapped around a value by
//! `apply` where it is stored.
//!
//! Every unit is declared in a recipe (Lane ships none): `unit metres;` is
//! a base unit, its own dimension, `unit metres_per_second is metres /
//! seconds;` a compound unit, a product and quotient of declared units,
//! `unit feet equals 381/1_250 * metres;` a scaled unit (R25), and
//! `unit celsius is reading of kelvin offset 27_315/100;` a reading scale
//! (R101). `count` is built in and dimensionless. Each unit is a dimension
//! (each base unit's power) and an exact rational scale relative to the
//! base units, so `metres / seconds` is `metres_per_second`, and
//! `kilometres / hours` is `metres / seconds` at a scale of 5/18. A reading
//! also has a zero: where its 0 is, in base units (`celsius` is a reading
//! in kelvin whose 0 is at 273.15). Its difference unit is the unit after
//! `of`.
//!
//! A value stored where a unit of the same dimension but another scale is
//! wanted (an assignment, an initializer, an argument, a result, a record
//! field, a collection item) is converted there: multiplied by the exact
//! factor (a reading: and shifted by the exact offset between the zeros).
//! A conversion the checker proves exact is implicit; one that can round
//! needs its direction written after the value, one of R25's five methods:
//! `x.round_toward_negative()`, `.round_toward_positive()`,
//! `.round_toward_zero()`, `.round_away_from_zero()`, or
//! `.round_nearest_even()` (L0715). A float's conversion is implicit
//! (LN-900): times the binary64 nearest the factor, rounded to nearest
//! even, the one way a float rounds (`floats::convert`). Never into a set
//! item or a map key (two keys could become one), and never inside an
//! operation: `+`, `-`, and comparisons need the same scale.
//!
//! Readings and differences (R101): reading minus reading is a difference,
//! reading plus or minus a difference is a reading, and adding two
//! readings, scaling, multiplying, dividing, or negating a reading, or
//! mixing a reading with a difference in a comparison or a store, is L0716.
//!
//! A value's unit comes from its name (`distance__metres_i`): the part
//! between `__` and the representation letter. Values that aren't numbers
//! (flags, characters, text, bit patterns, records, choices, named text
//! types) have no unit and are not checked here; a collection gives its
//! item's (or a map's value's) unit to what is read from it.
//!
//! The rules:
//! - `+`, `-`, comparisons, `minimum`, and `maximum` need the same
//!   unit on both sides (L0712), except that a reading
//!   moves by a difference and two readings subtract to one (R101);
//! - `*` and `/` multiply and divide dimensions; `count` is dimensionless,
//!   so it only scales; `rem` and `mod` keep the left side's unit, and the
//!   right side has that unit or is `count` (L0712);
//! - a literal, or a number parsed from text (`parse_integer()`), takes
//!   whatever unit its context needs (in `*` and `/` it scales);
//! - negation and `absolute_value` keep the unit (of a difference: a
//!   reading is L0716);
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

/// An exact rational: a unit's scale relative to the base units or a
/// conversion factor (both positive), or a reading's zero or a conversion's
/// offset (either sign). Always in lowest terms, with a positive
/// denominator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ratio {
    pub num: i128,
    pub den: i128,
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

impl Ratio {
    pub const ONE: Ratio = Ratio { num: 1, den: 1 };

    /// `num / den` in lowest terms (`den` positive).
    fn new(num: i128, den: i128) -> Option<Ratio> {
        if den <= 0 {
            return None;
        }
        let g = gcd(num, den).max(1);
        Some(Ratio {
            num: num / g,
            den: den / g,
        })
    }

    /// The product, or `None` if it is too large to keep exactly.
    fn mul(self, o: Ratio) -> Option<Ratio> {
        let (a, d) = (gcd(self.num, o.den).max(1), gcd(o.num, self.den).max(1));
        Ratio::new(
            (self.num / a).checked_mul(o.num / d)?,
            (self.den / d).checked_mul(o.den / a)?,
        )
    }

    fn div(self, o: Ratio) -> Option<Ratio> {
        if o.num == 0 {
            return None;
        }
        self.mul(Ratio {
            num: o.den * o.num.signum(),
            den: o.num.abs(),
        })
    }

    /// The difference, or `None` if it is too large to keep exactly.
    fn sub(self, o: Ratio) -> Option<Ratio> {
        let g = gcd(self.den, o.den).max(1);
        let den = (self.den / g).checked_mul(o.den)?;
        let a = self.num.checked_mul(den / self.den)?;
        let b = o.num.checked_mul(den / o.den)?;
        Ratio::new(a.checked_sub(b)?, den)
    }

    /// `381/1_250`, or `1_000` for a whole number, grouped as R105 writes
    /// a literal (LN-1402).
    pub fn show(self) -> String {
        if self.den == 1 {
            signed_int(self.num)
        } else {
            format!("{}/{}", signed_int(self.num), signed_int(self.den))
        }
    }

    /// `273.15` when the decimal ends (in up to 18 places), else `show`.
    pub fn show_decimal(self) -> String {
        let mut places = 0u32;
        let mut scale: i128 = 1;
        while scale % self.den != 0 {
            if places == 18 {
                return self.show();
            }
            places += 1;
            scale *= 10;
        }
        let Some(digits) = self.num.checked_mul(scale / self.den) else {
            return self.show();
        };
        if places == 0 {
            return signed_int(digits);
        }
        let magnitude = format!(
            "{:0>width$}",
            digits.unsigned_abs(),
            width = places as usize + 1
        );
        let (whole, frac) = magnitude.split_at(magnitude.len() - places as usize);
        let sign = if digits < 0 { "-" } else { "" };
        format!(
            "{sign}{}",
            crate::lexer::show_int(&format!("{whole}.{frac}"))
        )
    }
}

/// A whole number grouped as R105 writes a literal: `-1_250`.
fn signed_int(n: i128) -> String {
    let sign = if n < 0 { "-" } else { "" };
    format!(
        "{sign}{}",
        crate::lexer::show_int(&n.unsigned_abs().to_string())
    )
}

/// The unit of an expression.
#[derive(Debug, Clone)]
enum U {
    /// Not a measurement (a flag, text, a record...), or not known: never
    /// checked.
    Skip,
    /// A literal or a parsed number: it takes the unit its context needs.
    Flex,
    /// A measurement: its dimension, its scale relative to the base units,
    /// for a reading (R101) where its zero is in base units, how its unit
    /// was worked out (`kilometres_per_second × seconds`), for messages,
    /// and whether it may be null (a nullable name, a lookup).
    Dim {
        dim: Dim,
        scale: Ratio,
        zero: Option<Ratio>,
        how: String,
        null: bool,
        /// A fixed-point value's delta is 1/`den` (LN-108); 0 for a whole
        /// number or a float. The value is a stored whole number of steps
        /// of `scale / den`, so a change of delta converts at a
        /// destination as a change of scale does (R25).
        den: u64,
        /// A float's width (LN-620); `Fw::No` for anything else.
        fw: Fw,
    },
}

/// A float's width, as the unit checker follows it (LN-620): from its
/// name's unit (`unit volts float 32;`), or, for `to_float(n)`, from what
/// it meets or where it is stored, as a literal's unit is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fw {
    /// Not a float: a whole number or fixed point.
    No,
    B64,
    B32,
    /// `to_float(n)`: binary32 where it meets or is stored as binary32,
    /// else binary64.
    Any,
}

impl Fw {
    fn width(self) -> Option<crate::floats::Width> {
        match self {
            Fw::B32 => Some(crate::floats::Width::B32),
            Fw::B64 => Some(crate::floats::Width::B64),
            Fw::No | Fw::Any => None,
        }
    }
}

fn count_u() -> U {
    U::Dim {
        dim: Dim::new(),
        scale: Ratio::ONE,
        zero: None,
        how: "count".into(),
        null: false,
        den: 0,
        fw: Fw::No,
    }
}

/// `count`, scaling a value of `x`'s kind: a float's factor is a float
/// (LN-1454).
fn scaling(x: &U) -> U {
    match (count_u(), x) {
        (
            U::Dim {
                dim,
                scale,
                zero,
                how,
                null,
                den,
                ..
            },
            U::Dim { fw, .. },
        ) => U::Dim {
            dim,
            scale,
            zero,
            how,
            null,
            den,
            fw: *fw,
        },
        (c, _) => c,
    }
}

/// Where a position's zero is: `index` is a reading of `count` whose 0 is
/// `first` (LN-1013).
const INDEX_ZERO: Ratio = Ratio { num: 0, den: 1 };

/// `index`, the built-in unit of a position (LN-1013): a reading of
/// `count`, so as R101 says, an index minus an index is a count, an index
/// plus or minus a count is an index, and two indexes never add.
fn index_u() -> U {
    U::Dim {
        dim: Dim::new(),
        scale: Ratio::ONE,
        zero: Some(INDEX_ZERO),
        how: "index".into(),
        null: false,
        den: 0,
        fw: Fw::No,
    }
}

/// A number written with its name, `5__metres_i`, or negated, `-5__metres_i`
/// (LN-1144).
fn named_literal(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(n) | ExprKind::Decimal(n) | ExprKind::Float { digits: n, .. } => {
            n.unit.is_some()
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => named_literal(operand),
        _ => false,
    }
}

/// Whether two units are one: the same dimension, scale, and zero.
fn same_unit(a: &U, b: &U) -> bool {
    match (a, b) {
        (
            U::Dim {
                dim: da,
                scale: sa,
                zero: za,
                ..
            },
            U::Dim {
                dim: db,
                scale: sb,
                zero: zb,
                ..
            },
        ) => da == db && sa == sb && za == zb,
        _ => true,
    }
}

/// Whether `e` holds `first` or `last` anywhere.
fn has_anchor(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::First | ExprKind::Last { .. } => true,
        ExprKind::Binary { lhs, rhs, .. } => has_anchor(lhs) || has_anchor(rhs),
        ExprKind::Unary { operand, .. } => has_anchor(operand),
        _ => false,
    }
}

/// Whether a unit is `index` (LN-1013).
fn is_index(u: &U) -> bool {
    matches!(u, U::Dim { dim, scale, zero: Some(z), den: 0, .. }
        if dim.is_empty() && *scale == Ratio::ONE && *z == INDEX_ZERO)
}

impl U {
    /// Whether this is a reading (R101).
    fn reading(&self) -> bool {
        matches!(self, U::Dim { zero: Some(_), .. })
    }

    /// A fixed-point value's delta's N (LN-108); 0 for anything else.
    fn den(&self) -> u64 {
        match self {
            U::Dim { den, .. } => *den,
            _ => 0,
        }
    }

    /// The same unit at another delta.
    fn with_den(self, den: u64) -> U {
        match self {
            U::Dim {
                dim,
                scale,
                zero,
                how,
                null,
                fw,
                ..
            } => U::Dim {
                dim,
                scale,
                zero,
                how,
                null,
                den,
                fw,
            },
            u => u,
        }
    }

    /// A float's width (LN-620); a literal's is `Any`, as its unit is.
    fn fw(&self) -> Fw {
        match self {
            U::Dim { fw, .. } => *fw,
            U::Flex => Fw::Any,
            U::Skip => Fw::No,
        }
    }

    /// The same unit with another float width.
    fn with_fw(mut self, w: Fw) -> U {
        if let U::Dim { fw, .. } = &mut self {
            *fw = w;
        }
        self
    }
}

/// Where a value is stored, for conversions (R25).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dest {
    /// An assignment, initializer, argument, result, record field, or
    /// queue item: converted if only the scale differs.
    Converts,
    /// A set item or a map key: never converted, since two keys could
    /// become one.
    Key,
    /// A for-each item or a built-in's argument: never converted.
    Fixed,
}

/// A unit declared in a recipe.
#[derive(Debug, Clone)]
struct Declared {
    name: String,
    dim: Dim,
    scale: Ratio,
    /// The definition of a compound or scaled unit, as written
    /// (`metres / seconds`, `381/1_250 metres`).
    definition: Option<String>,
    /// A reading scale (R101): its difference unit and offset as written,
    /// and its zero in base units (`dim` and `scale` are the difference
    /// unit's).
    point: Option<Point>,
    file: Option<String>,
    /// Its floats are binary32 (`float 32`, LN-620).
    single: bool,
}

#[derive(Debug, Clone)]
struct Point {
    of: String,
    offset: Ratio,
    zero: Ratio,
}

/// A deliberate conversion (`to_count`), for `lane units`.
#[derive(Debug, Clone)]
pub struct Conversion {
    pub span: Span,
    pub text: String,
    pub from: String,
}

/// A conversion between fixed point and a float (LN-923), for `lane
/// units` (LN-1346): `to_float(x)` of a fixed-point value, or
/// `to_fixed(y).round_x()` of a float stored at a fixed-point delta.
#[derive(Debug, Clone)]
pub struct FixedFloat {
    pub span: Span,
    /// The call, as written (with its rounding method, for `to_fixed`).
    pub text: String,
    /// The unit, which both sides share (L0262 otherwise).
    pub unit: String,
    /// The N of the fixed-point side's delta 1/N.
    pub den: u64,
    /// `to_fixed`'s rounding method; `None` for `to_float`.
    pub rounding: Option<Rounding>,
    /// `to_fixed`'s destination, where it is known.
    pub dest: Option<String>,
    /// A `to_float` in a binary32 place, which rounds to binary32.
    pub single: bool,
}

/// A conversion (R25): a value stored where a unit of the same dimension
/// but another scale (a reading: or another zero, R101) is wanted.
#[derive(Debug, Clone)]
pub struct Implicit {
    pub span: Span,
    /// The value, as written (without its rounding method).
    pub text: String,
    /// Where it goes ("`total__metres_i`", "parameter `x` of `f`").
    pub dest: String,
    pub from: String,
    pub to: String,
    /// The exact factor: the value is multiplied by it.
    pub factor: Ratio,
    /// Then this is added (a reading's change of zero; else 0).
    pub offset: Ratio,
    /// `Exact` when no fraction can arise, else the direction written; a
    /// float's is `Exact`, and `float` says it rounds to nearest even.
    pub rounding: Rounding,
    /// A float (LN-900): multiplied by the binary64 nearest the factor
    /// (then plus the one nearest the offset), each rounded to nearest
    /// even.
    pub float: bool,
    /// A float's change of width (LN-620), done first: to binary32, rounded
    /// to nearest even as the program wrote, or to binary64, exactly.
    pub width: Option<crate::floats::Width>,
    /// A float converted at binary32: the factor is the binary32 nearest
    /// it, and each step rounds at binary32.
    pub single: bool,
    /// What the engines compute: `(value * num + add) / den`.
    num: i64,
    add: i64,
    den: i64,
    /// The value's node, to wrap in `ExprKind::Convert` (its address); a
    /// rounding method's node is replaced by the conversion of its receiver.
    at: usize,
}

impl Implicit {
    /// `× 381/1_250`, `+ 273.15`, or `× 9/5 + 32`.
    pub fn arithmetic(&self) -> String {
        arithmetic(self.factor, self.offset)
    }
}

/// How a conversion computes: `× 381/1_250`, `+ 273.15`, `× 9/5 + 32`.
fn arithmetic(factor: Ratio, offset: Ratio) -> String {
    let shift = match offset.num.signum() {
        0 => String::new(),
        1 => format!("+ {}", offset.show_decimal()),
        _ => format!(
            "- {}",
            Ratio {
                num: -offset.num,
                den: offset.den
            }
            .show_decimal()
        ),
    };
    match (factor == Ratio::ONE, shift.is_empty()) {
        (true, false) => shift,
        (_, true) => format!("× {}", factor.show()),
        (false, false) => format!("× {} {shift}", factor.show()),
    }
}

/// A rounding method waiting for the conversion it rounds (L0715 if none).
#[derive(Debug, Clone)]
struct Pending {
    at: usize,
    span: Span,
    text: String,
}

/// What `units::check` found, beyond its diagnostics.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Each declared unit: name, dimension in base units (with its scale),
    /// definition, file.
    pub units: Vec<(String, String, Option<String>, Option<String>)>,
    /// The units whose floats are binary32 (LN-620).
    pub single: HashSet<String>,
    pub conversions: Vec<Conversion>,
    pub implicit: Vec<Implicit>,
    /// Each conversion between fixed point and a float (LN-1346).
    pub fixed_float_list: Vec<FixedFloat>,
    /// Each hole whose format converts to a unit (LN-484): the address of
    /// its `HoleFormat`, and `(num, add, den)`.
    pub holes: Vec<(usize, (i64, i64, i64))>,
    /// Fixed point (LN-108), by node address: literals stored as whole
    /// numbers of steps, quotients by fixed-point values computed at their
    /// destination's delta (`(a × P) / (b × Q)`), values shown with their
    /// delta (a hole, or a value written whole), and `to_fixed` calls,
    /// which give their argument.
    literals: Vec<(usize, i128)>,
    fused: Vec<(usize, i64, i64)>,
    shown: Vec<(usize, u64)>,
    written: Vec<(usize, u64)>,
    erased: Vec<usize>,
    /// Each value stored into a fixed-point destination, by address, with
    /// the N of the destination's delta 1/N: its range check, if any,
    /// shows decimals.
    stores: Vec<(usize, u64)>,
    /// Float literals and `to_float` calls in binary32 places (LN-620), by
    /// address: each is read at binary32.
    single_at: Vec<usize>,
    /// LN-923: `to_float(x)` of a fixed-point value, by address, with the
    /// N of its delta 1/N; and `to_fixed(y).round_x()` of a float stored at
    /// a fixed-point destination, by the address of the stored value, with
    /// its rounding and the N of the destination's delta.
    fixed_floats: Vec<(usize, u64)>,
    floats_fixed: Vec<(usize, Rounding, u64)>,
    /// LN-1144: each bare number's named form, as the unit of where it
    /// stands gives it: the recipe it is in (`None` for the program), its
    /// place, and its unit and letter (`metres_i`).
    pub named: Vec<(Option<String>, Span, String)>,
    /// `lane debug`'s expression's unit (empty if it isn't a measurement)
    /// and its delta's N (LN-1591, `Program::evaluated`).
    pub evaluated: Option<(String, u64)>,
}

/// L0311's help (LN-1144): each bare number named in the unit of where it
/// stands, as the unit checker found it, `5` beside metres `5__metres_i`.
pub fn name_bare(diags: &mut [Diagnostic], report: &Report) {
    let named: HashMap<(Option<String>, Span), &str> = report
        .named
        .iter()
        .map(|(f, s, n)| ((f.clone(), *s), n.as_str()))
        .collect();
    for d in diags.iter_mut().filter(|d| d.code == "L0311") {
        let Some(name) = named.get(&(d.file.clone(), d.span)).copied() else {
            continue;
        };
        let shown = d.message.split('`').nth(1).unwrap_or("").to_string();
        let digits = shown.strip_suffix('f').unwrap_or(&shown);
        d.help = Some(format!(
            "write `{digits}__{name}`, the number with the unit and letter of where it stands; only `0` is written bare (LN-1144)"
        ));
    }
}

impl Report {
    /// The values stored into fixed-point destinations (LN-108), by
    /// address, with the N of each destination's delta.
    pub fn fixed_stores(&self) -> HashMap<usize, u64> {
        self.stores.iter().copied().collect()
    }
}

/// A function's or procedure's parameters (normalized and as written),
/// and each fixed-point parameter's delta (LN-108).
struct Signature {
    text: String,
    params: Vec<(String, String)>,
    dens: Vec<Option<u64>>,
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
    implicit: Vec<Implicit>,
    /// Array names and their number of sizes: module-level values and
    /// record fields, then the current function's parameters and locals.
    /// A whole array is never converted.
    arrays: HashMap<String, usize>,
    locals: HashMap<String, usize>,
    /// Functions that return an array.
    array_fns: HashSet<String>,
    /// The target of the assignment being checked, as written: in
    /// `total := total + x`, `x` is the one to convert.
    target: Option<String>,
    /// Rounding methods not yet matched with a conversion.
    pending: Vec<Pending>,
    /// Holes whose format converts (`Report::holes`).
    holes: Vec<(usize, (i64, i64, i64))>,
    /// Fixed point (LN-108): the N of each fixed-point name's delta 1/N,
    /// for module-level values, record fields, and functions' results,
    /// then for the current routine's parameters and locals (names never
    /// shadow, so one map each serves).
    deltas: HashMap<String, u64>,
    local_deltas: HashMap<String, u64>,
    /// In a routine's body (its locals are its own).
    in_routine: bool,
    /// LN-1144: the recipe being checked (`None` for the program), each
    /// bare number's named form (`Report::named`), and each named
    /// fixed-point number by address with its unit: it takes its delta
    /// from where it stands, as a bare decimal does, and its unit must be
    /// the one there (L0313).
    file: Option<String>,
    named: Vec<(Option<String>, Span, String)>,
    named_q: HashMap<usize, U>,
    /// Quotients by fixed-point values not yet stored (L0309), and decimal
    /// literals not yet stored or compared (L0305), by address.
    quotients: HashMap<usize, Quotient>,
    decimals: HashMap<usize, Span>,
    literals: Vec<(usize, i128)>,
    fused: Vec<(usize, i64, i64)>,
    shown: Vec<(usize, u64)>,
    written: Vec<(usize, u64)>,
    erased: Vec<usize>,
    stores: Vec<(usize, u64)>,
    single: Vec<usize>,
    /// LN-923: `to_fixed(y)` calls of a float not yet stored at a
    /// fixed-point destination (L0261), by address; then the conversions
    /// between fixed point and floats (`Report::fixed_floats`,
    /// `Report::floats_fixed`).
    to_fixed_floats: HashMap<usize, (Span, U)>,
    fixed_floats: Vec<(usize, u64)>,
    floats_fixed: Vec<(usize, Rounding, u64)>,
    fixed_float_list: Vec<FixedFloat>,
    /// The bakery's clock unit (LN-509), if it names one.
    clock: Option<String>,
    /// `lane debug`'s expression (`Program::evaluate`), and its unit and
    /// delta once checked (`Report::evaluated`).
    evaluate: Option<Span>,
    evaluated: Option<(String, u64)>,
}

//// The recipes' units, for working out a format's conversion before the
/// units are checked (`formats::resolve`, so a literal's length can count
/// the converted number, LN-484).
pub struct Scales(UnitChecker);

impl Scales {
    pub fn new(program: &Program) -> Scales {
        let mut c = UnitChecker::new();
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
                _ => {}
            }
        }
        c.declare_units(program);
        Scales(c)
    }

    /// `(num, add, den)` converting a whole number of unit `from` to unit
    /// `to` (bare words, `metres` and `feet`), if both are declared, of
    /// one dimension, and both readings or both differences. `units::check`
    /// reports the rest (L0343).
    pub fn conversion(&self, from: &str, to: &str) -> Option<(i64, i64, i64)> {
        let c = &self.0;
        let (
            U::Dim {
                dim: gd,
                scale: gs,
                zero: gz,
                ..
            },
            U::Dim {
                dim: wd,
                scale: ws,
                zero: wz,
                ..
            },
        ) = (
            c.number_u(&format!("{from}_i")),
            c.number_u(&format!("{to}_i")),
        )
        else {
            return None;
        };
        if gd != wd || gz.is_some() != wz.is_some() {
            return None;
        }
        let factor = gs.div(ws)?;
        let offset = match (gz, wz) {
            (Some(a), Some(b)) => a.sub(b).and_then(|d| d.div(ws))?,
            _ => Ratio { num: 0, den: 1 },
        };
        runnable(factor, offset)
    }
}

impl UnitChecker {
    fn new() -> UnitChecker {
        UnitChecker {
            declared: Vec::new(),
            by_name: HashMap::new(),
            types: HashSet::new(),
            signatures: HashMap::new(),
            reported: HashSet::new(),
            result: None,
            diags: Vec::new(),
            conversions: Vec::new(),
            implicit: Vec::new(),
            arrays: HashMap::new(),
            locals: HashMap::new(),
            array_fns: HashSet::new(),
            target: None,
            pending: Vec::new(),
            holes: Vec::new(),
            deltas: HashMap::new(),
            local_deltas: HashMap::new(),
            in_routine: false,
            file: None,
            named: Vec::new(),
            named_q: HashMap::new(),
            quotients: HashMap::new(),
            decimals: HashMap::new(),
            literals: Vec::new(),
            fused: Vec::new(),
            shown: Vec::new(),
            written: Vec::new(),
            erased: Vec::new(),
            stores: Vec::new(),
            single: Vec::new(),
            to_fixed_floats: HashMap::new(),
            fixed_floats: Vec::new(),
            floats_fixed: Vec::new(),
            fixed_float_list: Vec::new(),
            clock: None,
            evaluate: None,
            evaluated: None,
        }
    }
}

/// Check the units of a whole program (recipe items included).
pub fn check(program: &Program) -> (Vec<Diagnostic>, Report) {
    let mut c = UnitChecker::new();
    c.clock.clone_from(&program.clock);
    c.evaluate = program.evaluate;
    c.find_arrays(program);
    // Imported functions and constants (R26) are checked in their module;
    // here only their signatures count.
    let imported = program.imported.iter().map(|i| &i.item);
    for item in program.items.iter().chain(imported) {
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
                        dens: f.params.iter().map(|p| delta_den(&p.delta)).collect(),
                    },
                );
                if let Some(den) = delta_den(&f.result_delta) {
                    c.deltas.insert(f.name.norm.clone(), den);
                }
            }
            // LN-108: the deltas of module-level values and record fields.
            Item::Decl(d) => {
                if let Some(den) = delta_den(&d.delta) {
                    c.deltas.insert(d.name.norm.clone(), den);
                }
            }
            _ => {}
        }
        if let Item::Record(r) = item {
            for f in &r.fields {
                if let Some(den) = delta_den(&f.delta) {
                    c.deltas.insert(f.name.norm.clone(), den);
                }
            }
        }
    }
    c.declare_units(program);
    for item in &program.items {
        match item {
            Item::Record(r) => {
                let start = c.diags.len();
                c.file.clone_from(&r.file);
                for f in &r.fields {
                    c.declared_name(&f.name);
                    c.fixed_decl(&f.name, f.delta.as_ref(), f.range.as_ref());
                    for dim in &f.dims {
                        c.index(dim, "an array size");
                    }
                    c.bounds(&f.name, f.range.as_ref());
                }
                c.file = None;
                for d in &mut c.diags[start..] {
                    d.file.clone_from(&r.file);
                }
            }
            Item::TextType(t) => {
                let start = c.diags.len();
                c.file.clone_from(&t.file);
                c.index(&t.size, "a text type's capacity");
                c.file = None;
                for d in &mut c.diags[start..] {
                    d.file.clone_from(&t.file);
                }
            }
            Item::Decl(d) => c.decl(d),
            Item::Function(f) => c.function(f),
            _ => {}
        }
    }
    // LN-108: a quotient by a fixed-point value no destination took, and a
    // decimal literal that is never fixed point.
    let mut left: Vec<(usize, Quotient)> = c.quotients.drain().collect();
    left.sort_by_key(|(_, q)| (q.span.line, q.span.col));
    for (_, q) in left {
        c.err(
            "L0309",
            q.span,
            "this quotient divides by a fixed-point value, so its delta is its destination's, and it has none here".into(),
            "store the quotient first, as the whole value of a declaration, assignment, argument, or result: `variable rate__metres_per_second_q range ? delta 0.001 := (d__metres_q / t__seconds_q).round_nearest_even();` (LN-108)".into(),
        );
    }
    // LN-923: a float made fixed point where no destination gives the
    // delta.
    let mut unstored: Vec<Span> = c.to_fixed_floats.drain().map(|(_, (s, _))| s).collect();
    unstored.sort_by_key(|s| (s.line, s.col));
    for span in unstored {
        // Its rounding method is reported with it.
        c.pending.retain(|p| {
            !((p.span.line, p.span.col) <= (span.line, span.col)
                && (p.span.end_line, p.span.end_col) >= (span.end_line, span.end_col))
        });
        c.err(
            "L0261",
            span,
            "a float made fixed point takes its delta from where it is stored, and it is stored nowhere here".into(),
            "store it as the whole value of a declaration, assignment, argument, or result with a fixed-point (`_q`) name, with its rounding: `v__volts_q := to_fixed(model__volts_f).round_nearest_even();` (LN-923)".into(),
        );
    }
    let mut decimals: Vec<Span> = c.decimals.drain().map(|(_, s)| s).collect();
    decimals.sort_by_key(|s| (s.line, s.col));
    for span in decimals {
        c.err(
            "L0305",
            span,
            "a decimal number is a fixed-point value, but nothing here gives it a delta".into(),
            "write a decimal number only where a fixed-point (`_q`) value is stored or compared, and a whole number elsewhere (LN-108)".into(),
        );
    }
    // A rounding method no conversion took (R25).
    for p in std::mem::take(&mut c.pending) {
        c.err(
            "L0715",
            p.span,
            format!(
                "`{}` has nothing to round: the value isn't stored where it converts to another unit",
                p.text
            ),
            "a rounding method goes right after a value stored where its unit converts and the conversion can round (`variable d__metres_i range ? := distance__feet_i.round_toward_negative();`); remove it".into(),
        );
    }
    let report = Report {
        units: c
            .declared
            .iter()
            .map(|d| match &d.point {
                Some(p) => {
                    let offset = if p.offset.num == 0 {
                        String::new()
                    } else {
                        format!(" offset {}", p.offset.show_decimal())
                    };
                    let what = format!(
                        "a reading: reading of {}{offset}, so 0 {} is {} {}",
                        p.of,
                        d.name,
                        p.zero.show_decimal(),
                        c.base_formula(&d.dim)
                    );
                    (d.name.clone(), what.clone(), Some(what), d.file.clone())
                }
                None => (
                    d.name.clone(),
                    c.scaled_formula(&d.dim, d.scale),
                    d.definition.clone(),
                    d.file.clone(),
                ),
            })
            .collect(),
        single: c
            .declared
            .iter()
            .filter(|d| d.single)
            .map(|d| d.name.clone())
            .collect(),
        conversions: c.conversions,
        implicit: c.implicit,
        fixed_float_list: c.fixed_float_list,
        holes: c.holes,
        literals: c.literals,
        fused: c.fused,
        shown: c.shown,
        written: c.written,
        erased: c.erased,
        stores: c.stores,
        single_at: c.single,
        fixed_floats: c.fixed_floats,
        floats_fixed: c.floats_fixed,
        named: c.named,
        evaluated: c.evaluated,
    };
    (c.diags, report)
}

/// The N of a well-formed delta 1/N (LN-108); the checker reports any
/// other (L0304).
fn delta_den(d: &Option<Delta>) -> Option<u64> {
    d.as_ref().and_then(|d| crate::fixed::den(d).ok())
}

/// Wrap every value that `report` converts in `ExprKind::Convert`, so the
/// engines and native code convert it where it is stored (R25). Run on the
/// program `check` saw, before anything else changes it.
pub fn apply(program: &mut Program, report: &Report) {
    program.evaluated.clone_from(&report.evaluated);
    if !report.holes.is_empty() {
        let mut h = HoleConversions(report.holes.iter().copied().collect());
        crate::walk::walk_items(&mut h, &mut program.items);
    }
    let at = Rewrites {
        convert: report.implicit.iter().map(|i| (i.at, i)).collect(),
        literals: report.literals.iter().copied().collect(),
        fused: report
            .fused
            .iter()
            .map(|&(at, p, q)| (at, (p, q)))
            .collect(),
        shown: report.shown.iter().copied().collect(),
        written: report.written.iter().copied().collect(),
        erased: report.erased.iter().copied().collect(),
        single: report.single_at.iter().copied().collect(),
        fixed_floats: report.fixed_floats.iter().copied().collect(),
        floats_fixed: report
            .floats_fixed
            .iter()
            .map(|&(at, r, den)| (at, (r, den)))
            .collect(),
    };
    for item in &mut program.items {
        // LN-108: a fixed-point range's bounds are its stored whole numbers
        // (a declaration's in `apply_decl`, with the locals'). An imported
        // signature's are already: its module was checked first.
        match item {
            Item::Function(f) => {
                fixed_bounds(&mut f.result_range, &f.result_delta);
                for p in &mut f.params {
                    fixed_bounds(&mut p.range, &p.delta);
                }
            }
            Item::Record(r) => {
                for f in &mut r.fields {
                    fixed_bounds(&mut f.range, &f.delta);
                }
            }
            _ => {}
        }
    }
    for item in &mut program.items {
        match item {
            Item::Decl(d) => apply_decl(d, &at),
            Item::Function(f) => {
                for e in f
                    .requires
                    .iter_mut()
                    .chain(f.ensures.iter_mut())
                    .chain(f.decreases.iter_mut())
                    .chain(f.recursion.iter_mut())
                {
                    apply_expr(e, &at);
                }
                apply_block(&mut f.body, &at);
            }
            _ => {}
        }
    }
}

/// What `apply` changes, by node address.
struct Rewrites<'r> {
    convert: HashMap<usize, &'r Implicit>,
    literals: HashMap<usize, i128>,
    fused: HashMap<usize, (i64, i64)>,
    shown: HashMap<usize, u64>,
    written: HashMap<usize, u64>,
    erased: HashSet<usize>,
    single: HashSet<usize>,
    fixed_floats: HashMap<usize, u64>,
    floats_fixed: HashMap<usize, (Rounding, u64)>,
}

/// A fixed-point declaration's literal range bounds as its stored whole
/// numbers (LN-108); a bound that isn't a multiple of the delta is
/// reported by the checker (L0305) and left as it is.
fn fixed_bounds(range: &mut Option<RangeSpec>, delta: &Option<Delta>) {
    let (Some(den), Some(RangeSpec::Bounds { low, high, .. })) = (delta_den(delta), range) else {
        return;
    };
    for bound in [low, high] {
        if literal_number(bound) {
            if let Ok(k) = crate::fixed::stored(bound, den) {
                *bound = whole_literal(k, bound.span);
            }
        }
    }
}

/// The whole number `k` as a literal: digits, negated if below zero.
fn whole_literal(k: i128, span: Span) -> Expr {
    let digits = Expr::new(ExprKind::Int(k.unsigned_abs().to_string().into()), span);
    if k < 0 {
        Expr::new(
            ExprKind::Unary {
                op: UnOp::Neg,
                operand: Box::new(digits),
            },
            span,
        )
    } else {
        digits
    }
}

/// Gives each hole whose format converts its conversion (LN-484).
struct HoleConversions(HashMap<usize, (i64, i64, i64)>);

impl crate::walk::VisitMut for HoleConversions {
    fn expr(&mut self, e: &mut Expr) {
        crate::walk::walk_expr(self, e);
        if let ExprKind::Holes { parts, .. } = &mut e.kind {
            for p in parts {
                if let HolePart::Formatted(_, hf) = p {
                    let at = &**hf as *const HoleFormat as usize;
                    if let Some(c) = self.0.get(&at) {
                        hf.convert = Some(*c);
                    }
                }
            }
        }
    }
}

fn apply_init(init: &mut Init, at: &Rewrites) {
    match init {
        Init::Expr(e) | Init::Fill { value: e, .. } => apply_expr(e, at),
        Init::List { items, .. } => items.iter_mut().for_each(|i| apply_init(i, at)),
    }
}

fn apply_decl(d: &mut Decl, at: &Rewrites) {
    fixed_bounds(&mut d.range, &d.delta);
    d.dims.iter_mut().for_each(|e| apply_expr(e, at));
    if let Some(init) = &mut d.init {
        apply_init(init, at);
    }
}

fn apply_block(b: &mut Block, at: &Rewrites) {
    for p in &mut b.proofs {
        apply_expr(&mut p.expr, at);
    }
    for s in &mut b.stmts {
        match &mut s.kind {
            StmtKind::Decl(d) => apply_decl(d, at),
            StmtKind::Assign { target, value } => {
                apply_expr(target, at);
                apply_expr(value, at);
            }
            StmtKind::AssignList { target, init } => {
                apply_expr(target, at);
                apply_init(init, at);
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => apply_expr(e, at),
            StmtKind::Return { value, cond } => {
                if let Some(e) = value {
                    apply_expr(e, at);
                }
                if let Some(c) = cond {
                    apply_expr(c, at);
                }
            }
            StmtKind::Leave { cond, .. } | StmtKind::Restart { cond, .. } => {
                if let Some(c) = cond {
                    apply_expr(c, at);
                }
            }
            StmtKind::Context {
                each,
                arms,
                default,
                ..
            } => {
                if let Some(each) = each {
                    apply_expr(&mut each.array, at);
                }
                for arm in arms {
                    apply_expr(&mut arm.cond, at);
                    apply_block(&mut arm.body, at);
                }
                if let Some(b) = default {
                    apply_block(b, at);
                }
            }
            StmtKind::On {
                value, branches, ..
            } => {
                apply_expr(value, at);
                for b in branches {
                    apply_block(&mut b.body, at);
                }
            }
        }
    }
}

/// Children first, so wrapping a node moves only that node (its children
/// are boxed, so their addresses stay as `check` saw them).
fn apply_expr(e: &mut Expr, at: &Rewrites) {
    match &mut e.kind {
        ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
        ExprKind::Int(_)
        | ExprKind::Bits(_)
        | ExprKind::Bool(_)
        | ExprKind::Decimal(_)
        | ExprKind::Float { .. }
        | ExprKind::Str(_)
        | ExprKind::Name(_)
        | ExprKind::Stop { .. }
        | ExprKind::Null
        | ExprKind::First
        | ExprKind::Restarts(_) => {}
        ExprKind::Holes { parts, .. } => {
            HolePart::values_mut(parts).for_each(|h| apply_expr(h, at));
            // LN-108: a fixed-point hole shows its value at its delta.
            for part in parts.iter_mut() {
                let HolePart::Value(h) = part else { continue };
                if let Some(&den) = at.shown.get(&(h as *const Expr as usize)) {
                    let span = h.span;
                    let h = std::mem::replace(h, Expr::new(ExprKind::Null, span));
                    *part = HolePart::Fixed(h, den);
                }
            }
        }
        ExprKind::Index { indices, .. } => indices.iter_mut().for_each(|i| apply_expr(i, at)),
        ExprKind::Call { args, .. } => args.iter_mut().for_each(|a| apply_expr(a, at)),
        ExprKind::Element { base, indices } => {
            apply_expr(base, at);
            indices.iter_mut().for_each(|i| apply_expr(i, at));
        }
        ExprKind::MethodCall { receiver, args, .. } => {
            apply_expr(receiver, at);
            args.iter_mut().for_each(|a| apply_expr(a, at));
        }
        ExprKind::Length { base, .. }
        | ExprKind::DimLength { base, .. }
        | ExprKind::Transposed { base, .. }
        | ExprKind::Last { length: base }
        | ExprKind::Field { base, .. }
        | ExprKind::Unary { operand: base, .. }
        | ExprKind::IsNull { value: base, .. }
        | ExprKind::Convert { value: base, .. }
        | ExprKind::RangeCheck { value: base, .. } => apply_expr(base, at),
        // A chain from its left end in a loop (LN-758), each node wrapped
        // as it is done.
        ExprKind::Binary { .. } => {
            e.chain_mut(|n, is_base| {
                if is_base {
                    return apply_expr(n, at);
                }
                if let ExprKind::Binary { rhs, .. } = &mut n.kind {
                    apply_expr(rhs, at);
                }
                wrap_conversion(n, at);
            });
            return;
        }
        ExprKind::RecordLit { fields, .. } => {
            fields.iter_mut().for_each(|f| apply_init(&mut f.init, at))
        }
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            apply_expr(base, at);
            apply_expr(start, at);
            if let Some(l) = length {
                apply_expr(l, at);
            }
            for part in rest {
                apply_expr(&mut part.start, at);
                if let Some(Some(l)) = &mut part.length {
                    apply_expr(l, at);
                }
            }
        }
    }
    wrap_conversion(e, at);
}

/// `e` wrapped in the conversion `check` found it needs, if any.
fn wrap_conversion(e: &mut Expr, at: &Rewrites) {
    let addr = e as *const Expr as usize;
    let span = e.span;
    // LN-108: a literal stored at a fixed-point delta, as its whole number
    // of steps.
    if let Some(&k) = at.literals.get(&addr) {
        *e = whole_literal(k, span);
    }
    // LN-620: a literal or `to_float(n)` in a binary32 place rounds once,
    // straight to binary32.
    if at.single.contains(&addr) {
        match &mut e.kind {
            ExprKind::Float { single, .. } => *single = true,
            ExprKind::Call { callee, .. } if callee.norm == "to_float" => {
                callee.norm = crate::floats::TO_FLOAT32.into();
            }
            _ => {}
        }
    }
    // LN-923: `to_float(x)` of a fixed-point value is its stored whole
    // number over N, rounded once to the nearest float (binary32 in a
    // binary32 place); `to_fixed(y).round_x()` of a float is `y` times N,
    // rounded once as written, both worked out exactly by every engine
    // (`floats::fixed_to_float`, `floats::to_fixed`).
    if let Some(&den) = at.fixed_floats.get(&addr) {
        if let ExprKind::Call { callee, args } = &mut e.kind {
            callee.norm = if callee.norm == crate::floats::TO_FLOAT32 {
                crate::floats::FIXED_TO_FLOAT32
            } else {
                crate::floats::FIXED_TO_FLOAT
            }
            .into();
            args.push(whole_literal(i128::from(den), span));
        }
    }
    if let Some(&(rounding, den)) = at.floats_fixed.get(&addr) {
        let mut value = std::mem::replace(e, Expr::new(ExprKind::Null, span));
        let mut call = match std::mem::replace(&mut value.kind, ExprKind::Null) {
            ExprKind::MethodCall { receiver, .. } => *receiver,
            kind => Expr::new(kind, span),
        };
        if let ExprKind::Call { callee, args } = &mut call.kind {
            callee.norm = crate::floats::to_fixed_name(rounding).into();
            args.push(whole_literal(i128::from(den), span));
        }
        call.span = span;
        *e = call;
    }
    // `to_fixed(n)` is `n`: the stored whole number at delta 1.
    if at.erased.contains(&addr) {
        if let ExprKind::Call { args, .. } = &mut e.kind {
            if let Some(arg) = args.pop() {
                *e = arg;
            }
        }
    }
    // A quotient by a fixed-point value, at its destination's delta:
    // `(a × P) / (b × Q)`, rounded once as its division says.
    if let Some(&(p, q)) = at.fused.get(&addr) {
        if let ExprKind::Binary { lhs, rhs, .. } = &mut e.kind {
            for (side, k) in [(lhs, p), (rhs, q)] {
                if k != 1 {
                    let inner = std::mem::replace(&mut **side, Expr::new(ExprKind::Null, span));
                    **side = Expr::new(
                        ExprKind::Binary {
                            op: BinOp::Mul,
                            lhs: Box::new(inner),
                            rhs: Box::new(whole_literal(i128::from(k), span)),
                        },
                        span,
                    );
                }
            }
        }
    }
    // A fixed-point value written whole (`write_output(x)`) is written as
    // a hole shows it.
    if let Some(&den) = at.written.get(&addr) {
        let value = std::mem::replace(e, Expr::new(ExprKind::Null, span));
        *e = Expr::new(
            ExprKind::Holes {
                parts: vec![HolePart::Fixed(value, den)],
                cap: Some(crate::fixed::SHOWN_MAX),
            },
            span,
        );
    }
    if let Some(c) = at.convert.get(&addr) {
        let span = e.span;
        let mut value = std::mem::replace(
            e,
            Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Null,
                span,
            },
        );
        // `x.round_toward_negative()` becomes the conversion of `x`.
        let value = match std::mem::replace(&mut value.kind, ExprKind::Null) {
            ExprKind::MethodCall { receiver, .. } if c.rounding != Rounding::Exact => *receiver,
            kind => Expr {
                id: crate::ast::NodeId::NONE,
                kind,
                span,
            },
        };
        *e = Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Convert {
                value: Box::new(value),
                num: c.num,
                add: c.add,
                den: c.den,
                rounding: c.rounding,
                from: c.from.clone(),
                to: c.to.clone(),
                width: c.width,
            },
            span,
        };
    }
}

/// `lane units`: the declared units, every implicit conversion, and every
/// deliberate conversion.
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
            // LN-620: a unit's floats are binary64 unless it says otherwise.
            let single = if report.single.contains(name) {
                "; its floats are binary32"
            } else {
                ""
            };
            out.push_str(&format!("  {name:<width$}  {what}{single}{from}\n"));
        }
    }
    if report.implicit.is_empty() {
        out.push_str("No conversions.\n");
    } else {
        out.push_str("Conversions (R25), each computed exactly where the value is stored; an exact one is implicit, and one that can round is rounded once, as written:\n");
        let mut implicit: Vec<&Implicit> = report.implicit.iter().collect();
        implicit.sort_by_key(|c| (c.span.line, c.span.col));
        for c in implicit {
            let at = if c.single { "binary32" } else { "binary64" };
            let rounding: String = if c.float && c.num == c.den && c.add == 0 {
                // A change of width alone (LN-620).
                match c.width {
                    Some(crate::floats::Width::B32) => {
                        "a float narrowed to binary32: rounded to nearest even, as `.round_nearest_even()` says".into()
                    }
                    _ => "a float widened to binary64: exact".into(),
                }
            } else if c.float {
                let first = match c.width {
                    Some(crate::floats::Width::B32) => {
                        "narrowed to binary32 first, rounded to nearest even as written, then "
                    }
                    Some(crate::floats::Width::B64) => "widened to binary64 first (exact), then ",
                    None => "",
                };
                format!("a float: {first}times the factor's nearest {at}, rounded to nearest even")
            } else if c.den == 1 && c.rounding != Rounding::Exact {
                // LN-929: leaving fixed point names a method, exact or not.
                format!(
                    "exact; `.{}()` named, as leaving fixed point requires",
                    c.rounding.method()
                )
            } else {
                c.rounding.describe().into()
            };
            out.push_str(&format!(
                "  {file}:{}:{}  {} into {}: {} -> {}, {} ({rounding})\n",
                c.span.line,
                c.span.col,
                c.text,
                c.dest,
                c.from,
                c.to,
                c.arithmetic()
            ));
        }
    }
    if report.fixed_float_list.is_empty() {
        out.push_str("No conversions between fixed point and floats.\n");
    } else {
        out.push_str(
            "Conversions between fixed point and floats (LN-923), each rounded at most once:\n",
        );
        let mut list: Vec<&FixedFloat> = report.fixed_float_list.iter().collect();
        list.sort_by_key(|c| (c.span.line, c.span.col));
        for c in list {
            let delta = crate::fixed::delta_text(c.den);
            let what = match c.rounding {
                None => {
                    let (at, bits) = if c.single {
                        ("binary32", 24)
                    } else {
                        ("binary64", 53)
                    };
                    let how = if c.den.is_power_of_two() {
                        format!("exact while its steps fit {bits} bits, else rounded to the nearest {at}, ties to even")
                    } else {
                        format!("rounded once to the nearest {at}, ties to even (a decimal delta)")
                    };
                    format!("fixed point at delta {delta} -> a {at} float: {how}")
                }
                Some(r) => format!(
                    "a float -> fixed point at delta {delta}{}: {}, once",
                    c.dest
                        .as_ref()
                        .map_or(String::new(), |d| format!(" into {d}")),
                    r.describe()
                ),
            };
            out.push_str(&format!(
                "  {file}:{}:{}  {}  {}, {what}\n",
                c.span.line, c.span.col, c.text, c.unit
            ));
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
                    let definition = match (&u.factor, &u.definition) {
                        (Some(f), Some(d)) => Some(format!("{} {}", show_factor(f), show(d))),
                        (Some(f), None) => Some(show_factor(f)),
                        (None, d) => d.as_ref().map(show),
                    };
                    // LN-620: a float is binary32 or binary64.
                    if let Some((bits, span)) = u.float_bits {
                        if bits != 32 && bits != 64 {
                            self.err(
                                "L0711",
                                span,
                                format!(
                                    "a float is 32 or 64 bits wide, not {bits}: unit `{}`",
                                    u.name.text
                                ),
                                "write `float 32` for IEEE 754 binary32 (single precision), or nothing for binary64, the default (LN-620)".into(),
                            );
                        }
                    }
                    self.declared.push(Declared {
                        name: u.name.norm.clone(),
                        dim: Dim::new(),
                        scale: Ratio::ONE,
                        definition,
                        point: None,
                        file: u.file.clone(),
                        single: matches!(u.float_bits, Some((32, _))),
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
        let mut done: HashMap<String, Option<(Dim, Ratio)>> = HashMap::new();
        for u in &valid {
            let mut path = Vec::new();
            let dim = self.resolve(&u.name.norm, &defs, &mut done, &mut path);
            let k = self.by_name[&u.name.norm];
            let broken = dim.is_none();
            let (dim, scale) = dim.unwrap_or((Dim::new(), Ratio::ONE));
            self.declared[k].dim = dim;
            self.declared[k].scale = scale;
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
        let problem = if norm.contains("__") || names::context_prefix(norm).is_some() {
            Some(format!(
                "`{}` is not a unit name: a unit is lower-case words joined by single `_`",
                name.text
            ))
        } else if norm == "count" || norm == "index" || names::NON_NUMERIC_UNITS.contains(&norm) {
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
        names::check_case(&name.text, false, name.span, &mut self.diags);
        true
    }

    /// A unit's dimension and scale; `None` (reported) if its definition is
    /// broken.
    fn resolve(
        &mut self,
        name: &str,
        defs: &HashMap<String, &UnitDecl>,
        done: &mut HashMap<String, Option<(Dim, Ratio)>>,
        path: &mut Vec<String>,
    ) -> Option<(Dim, Ratio)> {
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
        if let Some(of) = &u.reading_of {
            let start = self.diags.len();
            path.push(name.to_string());
            let dim = self.point(u, of, defs, done, path);
            path.pop();
            for d in &mut self.diags[start..] {
                if d.file.is_none() {
                    d.file.clone_from(&u.file);
                }
            }
            done.insert(name.to_string(), dim.clone());
            return dim;
        }
        let start = self.diags.len();
        // A scaled unit's factor (R25).
        let factor = match &u.factor {
            None => Some(Ratio::ONE),
            Some(f) => self.factor(f, &u.name),
        };
        let Some(def) = &u.definition else {
            if let Some(f) = &u.factor {
                if factor.is_some() {
                    self.err(
                        "L0711",
                        f.span,
                        format!(
                            "unit `{}` needs the units its factor applies to",
                            u.name.text
                        ),
                        format!(
                            "write the factor, then the units: `unit {} equals {} metres;`",
                            u.name.norm,
                            show(f)
                        ),
                    );
                }
                for d in &mut self.diags[start..] {
                    d.file.clone_from(&u.file);
                }
                done.insert(name.to_string(), None);
                return None;
            }
            let mut dim = Dim::new();
            dim.insert(name.to_string(), 1);
            done.insert(name.to_string(), Some((dim.clone(), Ratio::ONE)));
            return Some((dim, Ratio::ONE));
        };
        path.push(name.to_string());
        let dim = match &def.kind {
            ExprKind::Name(n) if factor == Some(Ratio::ONE) => {
                let help = if u.factor.is_some() {
                    "each unit has one spelling (R74): a factor of 1 makes the same unit; use the other unit's name"
                } else {
                    "each unit has one spelling (R74): use the other unit's name, make a compound unit with `*` or `/`, or a scaled one with `equals` and a factor"
                };
                self.err(
                    "L0711",
                    def.span,
                    format!(
                        "unit `{}` would only be another spelling of `{}`",
                        u.name.text, n.text
                    ),
                    help.into(),
                );
                None
            }
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                ..
            } if u.factor.is_some() => {
                self.offset_error(&u.name, def.span);
                None
            }
            _ => self.definition_dim(def, defs, done, path),
        };
        let dim = match (dim, factor) {
            (Some((d, s)), Some(f)) => match s.mul(f) {
                Some(s) => Some((d, s)),
                None => {
                    self.too_fine(&u.name, def.span);
                    None
                }
            },
            _ => None,
        };
        let dim = match dim {
            Some((d, _)) if d.is_empty() => {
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
        done: &mut HashMap<String, Option<(Dim, Ratio)>>,
        path: &mut Vec<String>,
    ) -> Option<(Dim, Ratio)> {
        match &e.kind {
            ExprKind::Name(n) if n.norm == "count" => Some((Dim::new(), Ratio::ONE)),
            ExprKind::Name(n) if n.norm == "index" => {
                self.err(
                    "L0711",
                    n.span,
                    "`index` is a position (LN-1013), a reading, so it can't be part of another unit".to_string(),
                    "build units from `count`, the difference of two positions".into(),
                );
                None
            }
            ExprKind::Name(n) if defs.get(&n.norm).is_some_and(|d| d.reading_of.is_some()) => {
                let of = &defs[&n.norm].reading_of.as_ref().expect("checked").norm;
                self.err(
                    "L0711",
                    n.span,
                    format!(
                        "`{}` is a reading (R101), so it can't be part of another unit",
                        n.text
                    ),
                    format!("build units from its difference unit, `{of}`"),
                );
                None
            }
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
                op: op @ (BinOp::Mul | BinOp::Div(_)),
                lhs,
                rhs,
            } => {
                let l = self.definition_dim(lhs, defs, done, path);
                let r = self.definition_dim(rhs, defs, done, path);
                let ((ld, ls), (rd, rs)) = (l?, r?);
                let mul = *op == BinOp::Mul;
                let scale = if mul { ls.mul(rs) } else { ls.div(rs) };
                let Some(scale) = scale else {
                    self.err(
                        "L0711",
                        e.span,
                        format!("the scale of `{}` is too large to keep exactly", show(e)),
                        "use units closer in size".into(),
                    );
                    return None;
                };
                Some((combine(&ld, &rd, if mul { 1 } else { -1 }), scale))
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

    /// A reading scale (R101), `unit celsius is reading of kelvin offset
    /// 27_315/100;`: the difference unit's dimension and scale, with the
    /// reading's zero recorded. `None` (reported) if it is broken.
    fn point(
        &mut self,
        u: &UnitDecl,
        of: &Name,
        defs: &HashMap<String, &UnitDecl>,
        done: &mut HashMap<String, Option<(Dim, Ratio)>>,
        path: &mut Vec<String>,
    ) -> Option<(Dim, Ratio)> {
        let example = "e.g. `unit celsius is reading of kelvin offset 27_315/100;` or `unit timestamp_seconds is reading of seconds;`";
        let problem = if of.norm == "count" || of.norm == "index" {
            Some(format!(
                "a reading is a point on a measured scale, and `count` has no unit; declare one: `unit {};`",
                u.name.norm
            ))
        } else {
            match defs.get(&of.norm) {
                None => Some(format!(
                    "`{}` is not a declared unit; declare its difference unit first: `unit {};`",
                    of.text, of.norm
                )),
                Some(d) if d.reading_of.is_some() => Some(format!(
                    "`{}` is a reading itself; a reading scale is a reading of a difference unit, such as `{}`",
                    of.text,
                    d.reading_of.as_ref().expect("checked").norm
                )),
                Some(_) => None,
            }
        };
        if let Some(msg) = problem {
            self.err("L0711", of.span, msg, example.into());
            return None;
        }
        let (dim, scale) = self.resolve(&of.norm, defs, done, path)?;
        let offset = match &u.offset {
            None => Ratio { num: 0, den: 1 },
            Some(e) => match exact_number(e) {
                Some(Some(r)) => r,
                Some(None) => {
                    self.err(
                        "L0711",
                        e.span,
                        format!("the offset `{}` is too large to keep exactly", show(e)),
                        "use a difference unit closer in size".into(),
                    );
                    return None;
                }
                None => {
                    self.err(
                        "L0711",
                        e.span,
                        format!(
                            "the offset `{}` is not an exact number; it is where 0 {} is, in {}",
                            show(e),
                            u.name.norm,
                            of.norm
                        ),
                        example.into(),
                    );
                    return None;
                }
            },
        };
        let Some(zero) = offset.mul(scale) else {
            self.too_fine(&u.name, u.span);
            return None;
        };
        let k = self.by_name[&u.name.norm];
        self.declared[k].point = Some(Point {
            of: of.norm.clone(),
            offset,
            zero,
        });
        Some((dim, scale))
    }

    /// The exact positive factor of a scaled unit (R25): `1_000`, `381/1_250`,
    /// or `0.304_8`, read exactly. `None` (reported) otherwise.
    fn factor(&mut self, e: &Expr, unit: &Name) -> Option<Ratio> {
        let bad = |c: &mut Self, msg: String| {
            c.err(
                "L0711",
                e.span,
                msg,
                "a factor is an exact positive number before the units: `unit feet equals 381/1_250 * metres;`, `unit kilometres equals 1_000 * metres;`, or `unit feet equals 0.304_8 * metres;`".into(),
            );
            None
        };
        fn number(e: &Expr) -> Option<Option<Ratio>> {
            match &e.kind {
                ExprKind::Int(s) => Some(
                    s.replace('_', "")
                        .parse::<i128>()
                        .ok()
                        .and_then(|n| Ratio::new(n, 1)),
                ),
                ExprKind::Decimal(s) => {
                    let s = s.replace('_', "");
                    let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
                    let den = 10i128.checked_pow(frac.len() as u32);
                    let num = format!("{whole}{frac}").parse::<i128>().ok();
                    Some(num.zip(den).and_then(|(n, d)| Ratio::new(n, d)))
                }
                _ => None,
            }
        }
        let value = match &e.kind {
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                ..
            } => {
                self.offset_error(unit, e.span);
                return None;
            }
            ExprKind::Unary { op: UnOp::Neg, .. } => {
                return bad(
                    self,
                    format!("the factor `{}` is negative; a factor is positive", show(e)),
                )
            }
            ExprKind::Binary {
                op: BinOp::Div(_),
                lhs,
                rhs,
            } => match (number(lhs), number(rhs)) {
                (Some(a), Some(b)) => match (a, b) {
                    (Some(a), Some(b)) if b.num != 0 => a.div(b),
                    (Some(_), Some(_)) => {
                        return bad(self, format!("the factor `{}` divides by zero", show(e)))
                    }
                    _ => None,
                },
                _ => return bad(self, format!("`{}` is not an exact number", show(e))),
            },
            _ => match number(e) {
                Some(v) => v,
                None => return bad(self, format!("`{}` is not an exact number", show(e))),
            },
        };
        match value {
            None => {
                self.err(
                    "L0711",
                    e.span,
                    format!("the factor `{}` is too large to keep exactly", show(e)),
                    "use a unit closer in size as the reference".into(),
                );
                None
            }
            Some(r) if r.num == 0 => bad(self, "a factor of zero would make every value 0".into()),
            Some(r) => Some(r),
        }
    }

    /// L0711 for an offset in a scaled unit's factor: a scale with an
    /// offset is a reading scale (R101).
    fn offset_error(&mut self, name: &Name, span: Span) {
        self.err(
            "L0711",
            span,
            format!(
                "unit `{}` has an offset, but `equals` takes a factor only",
                name.text
            ),
            format!(
                "a scale with an offset measures readings (R101): declare it as a reading of its difference unit, e.g. `unit {} is reading of kelvin offset 27_315/100;`",
                name.norm
            ),
        );
    }

    fn too_fine(&mut self, name: &Name, span: Span) {
        self.err(
            "L0711",
            span,
            format!(
                "the scale of unit `{}` is too large to keep exactly",
                name.text
            ),
            "use a unit closer in size as the reference".into(),
        );
    }

    // ----- units of names ---------------------------------------------------

    /// The unit of a number unit such as `metres_i` (not a collection).
    /// The unit of a named number, `5__metres_i` (LN-1144): its name's,
    /// which a recipe declares (L0710) and which measures something (a
    /// record or a choice has no numbers, L0313).
    fn named_number(&mut self, e: &Expr, n: &Num) -> U {
        let unit = n.unit.as_deref().unwrap_or("");
        let written = n.written(false);
        let name = Name {
            text: written.clone(),
            norm: written.to_ascii_lowercase(),
            span: e.span,
            id: NodeId::NONE,
        };
        self.declared_name(&name);
        let u = self.number_u(unit);
        let word = names::number_unit(unit).unwrap_or(unit);
        if self.types.contains(word) {
            self.err(
                "L0313",
                e.span,
                format!("`{written}` names `{word}`, a type, not a unit"),
                "a number carries the unit it measures, `5__metres_i`, `1__count_i`; a record, choice, or text type has no numbers (LN-1144)".into(),
            );
            return U::Skip;
        }
        u
    }

    fn number_u(&self, unit: &str) -> U {
        let Some(word) = names::number_unit(unit) else {
            return U::Skip;
        };
        let null = names::nullable_base(unit).is_some();
        // A float's width is its unit's (LN-620).
        let float = names::letter(unit) == Some('f');
        if word == "count" || word == "index" {
            return U::Dim {
                dim: Dim::new(),
                scale: Ratio::ONE,
                zero: (word == "index").then_some(INDEX_ZERO),
                how: word.into(),
                null,
                den: 0,
                fw: if float { Fw::B64 } else { Fw::No },
            };
        }
        match self.by_name.get(word) {
            Some(&k) if !self.types.contains(word) => U::Dim {
                dim: self.declared[k].dim.clone(),
                scale: self.declared[k].scale,
                zero: self.declared[k].point.as_ref().map(|p| p.zero),
                how: word.to_string(),
                null,
                den: 0,
                fw: match (float, self.declared[k].single) {
                    (false, _) => Fw::No,
                    (true, false) => Fw::B64,
                    (true, true) => Fw::B32,
                },
            },
            _ => U::Skip,
        }
    }

    /// A hole whose format names a unit (LN-484): the value converts
    /// there, exactly or by the format's rounding (R25). L0343 if it
    /// can't; L0342 if it can round where the format names no rounding.
    /// A value with no unit (text) is the checker's to report (L0341).
    fn hole_unit(&mut self, value: &Expr, hf: &HoleFormat, got: U) {
        let Some(f) = &hf.format else {
            return;
        };
        let Some(unit) = &f.unit else {
            return;
        };
        let (span, word, name) = (hf.name.span, unit.value.as_str(), &f.name.value);
        let U::Dim {
            dim: gd,
            scale: gs,
            zero: gz,
            how,
            ..
        } = got
        else {
            return;
        };
        let shown = show(value);
        // A float with a `unit` is the checker's L0343.
        if crate::floats::written_float(value) {
            return;
        }
        let want = self.number_u(&format!("{word}_i"));
        let U::Dim {
            dim: wd,
            scale: ws,
            zero: wz,
            ..
        } = want
        else {
            self.err(
                "L0343",
                span,
                format!("format `{name}` converts to `{word}`, which no recipe declares"),
                format!("declare it in a recipe (`unit {word} equals 381/1_250 * metres;`, for example), or name a declared unit in the format's `unit`"),
            );
            return;
        };
        if gd != wd {
            self.err(
                "L0343",
                span,
                format!(
                    "`{shown}` is {}, and format `{name}` shows {word}, of another dimension ({})",
                    self.base_formula(&gd),
                    self.base_formula(&wd)
                ),
                format!("a format's `unit` is a unit of the value's own dimension; `{how}` doesn't convert to `{word}`"),
            );
            return;
        }
        if gz.is_some() != wz.is_some() {
            self.err(
                "L0343",
                span,
                format!("`{shown}` and format `{name}`'s unit {word} are not both readings or both differences (R101)"),
                "a reading converts to a reading, a difference to a difference".into(),
            );
            return;
        }
        let factor = gs.div(ws);
        let offset = match (gz, wz) {
            (Some(a), Some(b)) => a.sub(b).and_then(|d| d.div(ws)),
            _ => Some(Ratio { num: 0, den: 1 }),
        };
        let (Some(factor), Some(offset)) = (factor, offset) else {
            return self.too_large(span, &how, word);
        };
        let Some((num, add, den)) = runnable(factor, offset) else {
            return self.too_large(span, &how, word);
        };
        // Exact at `places` digits when the denominator divides 10^places.
        let places = f.places.unwrap_or(0);
        let exact = (0..places)
            .try_fold(1i128, |p, _| p.checked_mul(10))
            .is_some_and(|p| p % i128::from(den) == 0);
        if !exact && f.rounding.is_none() {
            self.err(
                "L0342",
                span,
                format!(
                    "`{shown}` shown in {word} by format `{name}` can round ({}), and the format names no rounding",
                    arithmetic(factor, offset)
                ),
                "add `rounding: nearest_even,` (or `toward_negative`, `toward_positive`, `toward_zero`, `away_from_zero`) to the format: digits are never cut without a named method (R25)".into(),
            );
            return;
        }
        self.holes
            .push((hf as *const HoleFormat as usize, (num, add, den)));
    }

    fn too_large(&mut self, span: Span, how: &str, word: &str) {
        self.err(
            "L0343",
            span,
            format!("the conversion from {how} to {word} is too large to run"),
            "name a format whose unit is closer in size to the value's".into(),
        );
    }

    /// The unit a value name gives its value. A collection has none; see
    /// `collection`. A fixed-point name's delta is its declaration's
    /// (LN-108): the current routine's parameters and locals first, then
    /// module-level values, record fields, and functions' results.
    fn name_u(&self, norm: &str) -> U {
        let den = self
            .local_deltas
            .get(norm)
            .or_else(|| self.deltas.get(norm));
        self.name_u_at(norm, den.copied())
    }

    /// `name_u`, with a fixed-point name's delta given (a parameter's, at a
    /// call). A fixed-point name with no delta (L0303) isn't checked.
    fn name_u_at(&self, norm: &str, den: Option<u64>) -> U {
        let u = match names::unit(norm) {
            Some(unit) if names::collection(unit).is_none() => self.number_u(unit),
            _ => return U::Skip,
        };
        if !crate::fixed::is_fixed_name(norm) {
            return u;
        }
        match den {
            Some(den) if den > 0 => u.with_den(den),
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
            None => match names::connection(unit) {
                Some((_, inner)) => vec![inner],
                None => vec![unit],
            },
        };
        for part in parts {
            let Some(word) = names::number_unit(part) else {
                continue;
            };
            if word == "count"
                || word == "index"
                || self.by_name.contains_key(word)
                || self.types.contains(word)
                || self.reported.contains(word)
            {
                continue;
            }
            self.reported.insert(word.to_string());
            let help = match suggest_compound(word) {
                // R122: the main procedure gives a status the program declares.
                _ if word == "exit_status" => "there is no built-in exit-status unit (R122): the main procedure gives a status choice the program declares, with an `encoding ... exit_code` in a recipe, `procedure head__head_status(void)` (L0631)".to_string(),
                Some(def) => format!(
                    "declare it in a recipe: `unit {word} is {def};` (with the units it is made of), or `unit {word};` as a unit of its own"
                ),
                // LN-901: a plain number is a `count`, which scales any unit.
                None if matches!(
                    word,
                    "ratio" | "fraction" | "factor" | "scale" | "gain" | "percent" | "number"
                ) =>
                {
                    format!(
                        "a plain number with no unit is a `count`, which scales any unit (`count * metres` is metres): name it `{}`; or declare `unit {word};` in a recipe",
                        renamed(name, "count").unwrap_or_default()
                    )
                }
                None => format!("declare it in a recipe: `unit {word};`"),
            };
            self.err(
                "L0710",
                name.span,
                format!(
                    "unit `{word}` (in `{}`) is not declared: Lane's only built-in units are `count`, `index`, `flag`, `character`, `text`, `byte`, and `bits8` to `bits64`",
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

    /// A dimension and scale in base units, as a recipe would write it
    /// after `equals` (`5/18 metres / seconds`).
    fn scaled_formula(&self, dim: &Dim, scale: Ratio) -> String {
        if scale == Ratio::ONE {
            self.base_formula(dim)
        } else {
            format!("{} {}", scale.show(), self.base_formula(dim))
        }
    }

    /// The declared unit with this dimension and scale (a reading: and
    /// zero), if any.
    fn unit_named(&self, dim: &Dim, scale: Ratio, zero: Option<Ratio>) -> Option<String> {
        if dim.is_empty() && scale == Ratio::ONE && zero.is_none() {
            return Some("count".into());
        }
        if dim.is_empty() && scale == Ratio::ONE && zero == Some(INDEX_ZERO) {
            return Some("index".into());
        }
        self.declared
            .iter()
            .find(|d| d.dim == *dim && d.scale == scale && d.point.as_ref().map(|p| p.zero) == zero)
            .map(|d| d.name.clone())
    }

    fn name_of(&self, dim: &Dim, scale: Ratio, zero: Option<Ratio>) -> String {
        self.unit_named(dim, scale, zero).unwrap_or_else(|| {
            let formula = self.scaled_formula(dim, scale).replace(" * ", " × ");
            match zero {
                Some(z) => format!(
                    "a reading in {formula} whose 0 is {} {}",
                    z.show_decimal(),
                    self.base_formula(dim)
                ),
                None => formula,
            }
        })
    }

    /// The difference unit of a reading's scale (`kelvin` for `celsius`).
    fn difference_of(&self, dim: &Dim, scale: Ratio) -> String {
        self.name_of(dim, scale, None)
    }

    /// "`a * b` is kilometres (kilometres_per_second × seconds)".
    fn describe(
        &self,
        e: &Expr,
        dim: &Dim,
        scale: Ratio,
        zero: Option<Ratio>,
        how: &str,
    ) -> String {
        let Some(name) = self.unit_named(dim, scale, zero) else {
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
    fn mismatch_help(
        &self,
        got: (&Dim, Ratio, Option<Ratio>),
        want: &Dim,
        dest: Option<&Expr>,
    ) -> String {
        if self.unit_named(got.0, got.1, got.2).is_none() {
            return format!(
                "its unit has no name: if that is what you mean, declare one in a recipe (`unit name is {};`) and name the destination after it; otherwise fix a name or the arithmetic",
                self.base_formula(got.0)
            );
        }
        let rename = match dest.and_then(|d| match &d.kind {
            ExprKind::Name(n) => Some(n),
            _ => None,
        }) {
            Some(n) => match renamed(n, &self.name_of(got.0, got.1, got.2)) {
                Some(suggested) => format!(
                    "if it really holds {}, name it `{suggested}`; ",
                    self.name_of(got.0, got.1, got.2)
                ),
                None => String::new(),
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
    /// destination, e.g. "`distance__metres_i`". A unit of the same
    /// dimension but another scale (a reading: or another zero) converts
    /// where `kind` allows it (R25, R101), and the conversion is recorded.
    /// One that can round needs its direction written after the value
    /// (`x.round_toward_negative()`), and a rounding method needs a conversion that
    /// can round (L0715). A reading never goes where a difference is
    /// wanted, nor the other way round (L0716).
    fn store(
        &mut self,
        want: &U,
        got: &U,
        value: &Expr,
        dest: &str,
        target: Option<&Expr>,
        kind: Dest,
    ) {
        // A range check (R22) is around the conversion, once applied.
        if let ExprKind::RangeCheck { value: inner, .. } = &value.kind {
            return self.store(want, got, inner, dest, target, kind);
        }
        // A bare number takes the unit it is stored in (LN-1144).
        if matches!(got, U::Flex) {
            self.settle(value, want);
        }
        // LN-620: a float's width where it is stored.
        let Some(width) = self.store_width(want, got, value, dest, target, kind) else {
            return;
        };
        // `x.round_toward_negative()` (or, once applied, its conversion): `x`, and how
        // to round it.
        let (shown, rounding) = match &value.kind {
            // A float rounded is a whole number, converted as one (LN-202).
            ExprKind::MethodCall { receiver, .. } if crate::floats::written_float(receiver) => {
                (value, None)
            }
            ExprKind::MethodCall {
                receiver, method, ..
            } => match Rounding::from_method(&method.norm) {
                Some(r) => (&**receiver, Some(r)),
                None => (value, None),
            },
            ExprKind::Convert {
                value: inner,
                rounding,
                ..
            } if *rounding != Rounding::Exact => (&**inner, Some(*rounding)),
            _ => (value, None),
        };
        let at = value as *const Expr as usize;
        if rounding.is_some() {
            self.pending.retain(|p| p.at != at);
        }
        if want.den() > 0 {
            self.stores.push((at, want.den()));
        }
        if self.fixed_store(want, got, (value, shown), rounding, dest, kind) {
            return;
        }
        let outcome = self.convert_into(
            want,
            got,
            (shown, at),
            dest,
            target,
            kind,
            (rounding, width),
        );
        let Some(r) = rounding else { return };
        let why = match outcome {
            Stored::Reported | Stored::Rounds => return,
            Stored::Same => format!("it goes into {dest} without converting"),
            Stored::Exact(how) => how,
        };
        self.err(
            "L0715",
            value.span,
            format!(
                "`{}` has nothing to round: {why}",
                rounded_text(shown, r.method())
            ),
            format!(
                "remove `.{}()`: only a conversion that can round says how to round (R25)",
                r.method()
            ),
        );
    }

    /// A float stored where a float is wanted (LN-620): `Some` with the
    /// change of width the store makes (`None` inside: none), or `None`
    /// when the store is done or reported. binary32 and binary64 meet only
    /// here, and only visibly: a binary32 value stored as binary64 widens
    /// exactly, unless it was computed right there (L0899: the arithmetic
    /// was rounded at binary32, which the binary64 name would hide); a
    /// binary64 value stored as binary32 rounds, so the program writes
    /// `.round_nearest_even()` (L0898), binary32's one rounding; a literal
    /// or `to_float(n)` stored as binary32 is read at binary32, rounded
    /// once from its exact value.
    #[allow(clippy::type_complexity)]
    fn store_width(
        &mut self,
        want: &U,
        got: &U,
        value: &Expr,
        dest: &str,
        target: Option<&Expr>,
        kind: Dest,
    ) -> Option<Option<crate::floats::Width>> {
        use crate::floats::Width;
        let Some(ww) = want.fw().width() else {
            return Some(None);
        };
        let gw = got.fw();
        // `x.round_nearest_even()` with `x` a float (or, once applied, its
        // conversion to binary32).
        let narrowing = match &value.kind {
            ExprKind::MethodCall {
                receiver, method, ..
            } if crate::floats::written_float(receiver) => {
                Rounding::from_method(&method.norm).map(|r| (&**receiver, r, method.span))
            }
            ExprKind::Convert {
                value: inner,
                width: Some(Width::B32),
                rounding,
                ..
            } => Some((&**inner, *rounding, value.span)),
            _ => None,
        };
        match (narrowing, ww, gw) {
            (Some((inner, r, at)), Width::B32, Fw::B64) => {
                if r != Rounding::NearestEven {
                    self.err(
                        "L0898",
                        at,
                        format!(
                            "`{}` is binary64 and {dest} binary32, which a float reaches only by rounding to nearest even",
                            show(inner)
                        ),
                        format!(
                            "write `{}`: binary32 has one rounding, to the nearest binary32 value with ties to even (LN-620)",
                            rounded_text(inner, Rounding::NearestEven.method())
                        ),
                    );
                    return None;
                }
                let at = value as *const Expr as usize;
                self.convert_into(
                    want,
                    got,
                    (inner, at),
                    dest,
                    target,
                    kind,
                    (Some(r), Some(Width::B32)),
                );
                None
            }
            (None, Width::B32, Fw::B64) => {
                self.err(
                    "L0898",
                    value.span,
                    format!(
                        "`{}` is binary64, and {dest} is binary32: storing it there rounds",
                        show(value)
                    ),
                    format!(
                        "say so where it is stored: `{}`, rounded to the nearest binary32 value with ties to even, binary32's one rounding (LN-620); `lane units` lists it",
                        rounded_text(value, Rounding::NearestEven.method())
                    ),
                );
                None
            }
            (None, Width::B64, Fw::B32) if computed(value) => {
                self.err(
                    "L0899",
                    value.span,
                    format!(
                        "`{}` is computed in binary32, then stored in {dest}, which is binary64: its rounding at binary32 would not show",
                        show(value)
                    ),
                    "store the result in a binary32 name first, so its rounding is where binary32 is written, then store that name here (widening a stored value is exact); or store the operands in binary64 names first, to compute in binary64 (LN-620)".into(),
                );
                None
            }
            (None, Width::B64, Fw::B32) => Some(Some(Width::B64)),
            (None, Width::B32, Fw::Any) => {
                self.single(value);
                Some(None)
            }
            _ => Some(None),
        }
    }

    /// Float literals and `to_float(n)` calls in `e`, which takes binary32
    /// from what it meets or where it is stored (LN-620): each is read at
    /// binary32 (`Report::single`). One with no binary32 value (beyond
    /// about 3.4 * 10^38, or nearer zero than any binary32) is L0106.
    fn single(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Float { digits, .. } => {
                if crate::floats::literal32(digits).is_none() {
                    self.err(
                        "L0106",
                        e.span,
                        format!(
                            "`{}` has no binary32 value: it is too large, or so near zero that it would become 0",
                            show(e)
                        ),
                        "a binary32 float is at most about 3.4 * 10^38 in size, and the smallest that isn't zero is about 1.4 * 10^-45; name it in a binary64 unit, or write a smaller number (LN-620)".into(),
                    );
                }
                self.single.push(e as *const Expr as usize);
            }
            ExprKind::Call { callee, .. } if callee.norm == "to_float" => {
                self.single.push(e as *const Expr as usize);
            }
            ExprKind::Call { callee, args } if callee.norm == "square_root" => {
                args.iter().for_each(|a| self.single(a));
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.single(operand),
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_),
                ..
            } => {
                for o in e.operands() {
                    self.single(o);
                }
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.single(value)
            }
            _ => {}
        }
    }

    /// Two floats in one operation (LN-620): one width, never binary32
    /// and binary64 together (L0899). A literal or `to_float(n)` takes the
    /// other side's. The width of the result.
    fn meet(
        &mut self,
        what: &str,
        whole: &Expr,
        l: (&Expr, Fw),
        r: (&Expr, Fw),
        report: bool,
    ) -> Fw {
        match (l.1, r.1) {
            // Reported once: the result takes either width.
            (Fw::B32, Fw::B64) | (Fw::B64, Fw::B32) if !report => Fw::Any,
            (Fw::B32, Fw::B64) | (Fw::B64, Fw::B32) => {
                let side = |(e, w): (&Expr, Fw)| {
                    format!(
                        "`{}` is {}",
                        show(e),
                        w.width().map_or("a float", |w| w.text())
                    )
                };
                self.err(
                    "L0899",
                    whole.span,
                    format!(
                        "{what} mixes binary32 and binary64 floats: {}, but {}",
                        side(l),
                        side(r)
                    ),
                    "store one side first in a name of the other's width: a binary32 value widens to binary64 exactly; a binary64 value narrows to binary32 with `.round_nearest_even()` (LN-620)".into(),
                );
                Fw::Any
            }
            (Fw::B32, Fw::Any) => {
                self.single(r.0);
                Fw::B32
            }
            (Fw::Any, Fw::B32) => {
                self.single(l.0);
                Fw::B32
            }
            (Fw::Any, x) => x,
            (x, _) => x,
        }
    }

    /// What a destination does with fixed point (LN-108), before any
    /// conversion: a literal becomes the stored whole number of the
    /// destination's delta (L0305 if it isn't a multiple of it); a quotient
    /// by a fixed-point value is computed at the destination's unit and
    /// delta (L0309 where nothing gives one); a whole number becomes fixed
    /// point only through `to_fixed` (L0308). `true` when the store is
    /// done; otherwise it converts as any value does. `value.1` is the
    /// value without its rounding method.
    fn fixed_store(
        &mut self,
        want: &U,
        got: &U,
        (value, shown): (&Expr, &Expr),
        rounding: Option<Rounding>,
        dest: &str,
        kind: Dest,
    ) -> bool {
        let shown_at = shown as *const Expr as usize;
        let wden = want.den();
        // LN-1346: a lowered `to_fixed` stored here, for `lane units`.
        if let ExprKind::Call { callee, .. } = &shown.kind {
            if crate::floats::to_fixed_rounding(&callee.norm).is_some() {
                if let Some(f) = self
                    .fixed_float_list
                    .iter_mut()
                    .rev()
                    .find(|f| f.span == shown.span)
                {
                    f.dest = Some(dest.to_string());
                }
            }
        }
        // LN-923: a float made fixed point here, at this delta.
        if let Some((_, float)) = self.to_fixed_floats.remove(&shown_at) {
            self.float_to_fixed(want, &float, (value, shown), rounding, dest, kind);
            return true;
        }
        // LN-923: fixed point made a float keeps its unit.
        if self.fixed_floats.iter().any(|(a, _)| *a == shown_at) {
            return self.fixed_to_float_store(want, got, shown, dest);
        }
        if matches!(got, U::Flex) && literal_number(shown) {
            self.forget_decimal(shown);
            if wden > 0 && rounding.is_none() {
                match crate::fixed::stored(shown, wden) {
                    Ok(k) => self.literals.push((shown_at, k)),
                    Err(why) => self.err(
                        "L0305",
                        shown.span,
                        format!(
                            "`{}` can't be stored in {dest} at delta {}: {why}",
                            show(shown),
                            crate::fixed::delta_text(wden)
                        ),
                        "a fixed-point literal is a multiple of its destination's delta (LN-108)"
                            .into(),
                    ),
                }
                return true;
            }
            if matches!(shown.kind, ExprKind::Decimal(_))
                || matches!(&shown.kind, ExprKind::Unary { operand, .. } if matches!(operand.kind, ExprKind::Decimal(_)))
            {
                if matches!(want, U::Dim { .. }) {
                    self.err(
                        "L0305",
                        shown.span,
                        format!(
                            "`{}` is a decimal number, but {dest} holds whole numbers",
                            show(shown)
                        ),
                        "a decimal number is a fixed-point (`_q`) value; name the destination `_q` with its delta, or write a whole number".into(),
                    );
                }
                return true;
            }
            return false;
        }
        if wden > 0 && matches!(got, U::Flex) {
            self.err(
                "L0308",
                shown.span,
                format!(
                    "`{}` is a whole number, but {dest} is fixed point",
                    show(shown)
                ),
                "store it in a whole number (`_i`) first, then make it fixed point with `to_fixed(...)` (LN-108)".into(),
            );
            return true;
        }
        if let Some(q) = self.quotients.remove(&shown_at) {
            return self.fixed_quotient(want, got, shown, q, rounding, dest, kind);
        }
        if let (U::Dim { dim: w, .. }, U::Dim { dim: g, den: 0, .. }) = (want, got) {
            if wden > 0 && w == g {
                self.err(
                    "L0308",
                    value.span,
                    format!(
                        "`{}` is a whole number, but {dest} is fixed point",
                        show(shown)
                    ),
                    format!(
                        "make it fixed point with `to_fixed({})` (exact), as a whole number becomes a float only with `to_float` (LN-108)",
                        show(shown)
                    ),
                );
                return true;
            }
        }
        false
    }

    /// `to_fixed(y).round_x()` of a float stored (LN-923): the destination
    /// is fixed point in `y`'s own unit, the value is the whole value
    /// stored, and the rounding method says how `y` rounds at the
    /// destination's delta (L0715 without one).
    #[allow(clippy::too_many_arguments)]
    fn float_to_fixed(
        &mut self,
        want: &U,
        got: &U,
        (value, shown): (&Expr, &Expr),
        rounding: Option<Rounding>,
        dest: &str,
        kind: Dest,
    ) {
        let wden = want.den();
        if kind != Dest::Converts || wden == 0 {
            let why = if kind != Dest::Converts {
                "a float made fixed point is the whole value stored, where the destination gives its delta"
                    .to_string()
            } else {
                format!("{dest} isn't fixed point")
            };
            self.err(
                "L0261",
                shown.span,
                format!("`{}` makes fixed point, but {why}", show(shown)),
                "store it in a fixed-point (`_q`) name, which gives the delta: `v__volts_q := to_fixed(model__volts_f).round_nearest_even();`; a float becomes a whole number by a rounding method alone, `model__volts_f.round_toward_zero()` (LN-923)".into(),
            );
            return;
        }
        if let (
            U::Dim {
                dim: w,
                scale: ws,
                zero: wz,
                ..
            },
            U::Dim {
                dim: g,
                scale: gs,
                zero: gz,
                ..
            },
        ) = (want, got)
        {
            if w != g || ws != gs || wz != gz {
                let (from, to) = (self.name_of(g, *gs, *gz), self.name_of(w, *ws, *wz));
                self.unit_change(shown, &from, &to, dest);
                return;
            }
        }
        let Some(r) = rounding else {
            let x = show(shown);
            self.err(
                "L0715",
                shown.span,
                format!(
                    "`{x}` rounds a float at {dest}'s delta, {}; say how: `{}`, {}",
                    crate::fixed::delta_text(wden),
                    rounded_text(shown, Rounding::TowardNegative.method()),
                    Rounding::others_text(Rounding::TowardNegative)
                ),
                format!(
                    "a float is almost never a whole number of steps of a delta, so the program names how it rounds, where it is stored: at delta 0.01, 12.345 is 12.34 toward zero and 12.35 away from zero; `{}` rounds to the nearest step, ties to even (LN-923)",
                    rounded_text(shown, Rounding::NearestEven.method())
                ),
            );
            return;
        };
        self.floats_fixed
            .push((value as *const Expr as usize, r, wden));
        let unit = match want {
            U::Dim {
                dim, scale, zero, ..
            } => self.name_of(dim, *scale, *zero),
            _ => String::new(),
        };
        self.fixed_float_list.push(FixedFloat {
            span: value.span,
            text: show(value),
            unit,
            den: wden,
            rounding: Some(r),
            dest: Some(dest.to_string()),
            single: false,
        });
    }

    /// `to_float(x)` of a fixed-point value stored (LN-923): a float of
    /// `x`'s own unit, so a destination in another unit of the dimension
    /// is L0262. `true` when reported.
    fn fixed_to_float_store(&mut self, want: &U, got: &U, shown: &Expr, dest: &str) -> bool {
        if let (
            U::Dim {
                dim: w,
                scale: ws,
                zero: wz,
                ..
            },
            U::Dim {
                dim: g,
                scale: gs,
                zero: gz,
                ..
            },
        ) = (want, got)
        {
            if w == g && (ws != gs || wz != gz) {
                let (from, to) = (self.name_of(g, *gs, *gz), self.name_of(w, *ws, *wz));
                self.unit_change(shown, &from, &to, dest);
                return true;
            }
        }
        false
    }

    /// L0262: a conversion between fixed point and a float that would
    /// change the unit too (LN-923).
    fn unit_change(&mut self, shown: &Expr, from: &str, to: &str, dest: &str) {
        self.err(
            "L0262",
            shown.span,
            format!(
                "`{}` is in {from}, but {dest} is in {to}: fixed point and floats convert in one unit",
                show(shown)
            ),
            format!(
                "convert the unit on its own line first, where it is exact or says how it rounds, then change the kind of number: two conversions on one line would hide which one rounded (LN-923)"
            ),
        );
    }

    /// A quotient by a fixed-point value stored (LN-108): computed as
    /// `(a × P) / (b × Q)`, rounded once as its division says, where P/Q
    /// takes it from the operands' units and deltas to the destination's.
    #[allow(clippy::too_many_arguments)]
    fn fixed_quotient(
        &mut self,
        want: &U,
        got: &U,
        shown: &Expr,
        q: Quotient,
        rounding: Option<Rounding>,
        dest: &str,
        kind: Dest,
    ) -> bool {
        if kind != Dest::Converts {
            self.unstored_quotient(q.span, shown);
            return true;
        }
        let (
            U::Dim {
                dim: w,
                scale: ws,
                zero: None,
                den: wden,
                ..
            },
            U::Dim {
                dim: g, scale: gs, ..
            },
        ) = (want, got)
        else {
            return false;
        };
        if w != g {
            return false;
        }
        if let Some(r) = rounding {
            self.err(
                "L0715",
                shown.span,
                format!(
                    "`{}` has nothing to round: a quotient by a fixed-point value is computed at {dest}'s delta and rounded once, as its division says",
                    rounded_text(shown, r.method())
                ),
                format!("remove `.{}()`", r.method()),
            );
            return true;
        }
        let factor = gs
            .div(*ws)
            .and_then(|f| f.mul(q.extra))
            .and_then(|f| f.mul(Ratio::new(i128::from((*wden).max(1)), 1)?));
        let run =
            factor.and_then(|f| Some((i64::try_from(f.num).ok()?, i64::try_from(f.den).ok()?)));
        match run {
            Some((p, d)) => self.fused.push((shown as *const Expr as usize, p, d)),
            None => self.err(
                "L0713",
                shown.span,
                format!(
                    "`{}` stored in {dest} needs a factor too large to run",
                    show(shown)
                ),
                "divide values whose units and deltas are closer to the destination's".into(),
            ),
        }
        true
    }

    /// L0309: a quotient by a fixed-point value that isn't the whole value
    /// stored.
    fn unstored_quotient(&mut self, span: Span, e: &Expr) {
        self.err(
            "L0309",
            span,
            format!(
                "`{}` divides by a fixed-point value, so its delta is its destination's, and it has none here",
                show(e)
            ),
            "store the quotient first, as the whole value of a declaration, assignment, argument, or result: `variable rate__metres_per_second_q range ? delta 0.001 := (d__metres_q / t__seconds_q).round_nearest_even();` (LN-108)".into(),
        );
    }

    /// A literal or a parsed number meeting a value of unit `x` in `+`,
    /// `-`, or a comparison: it takes the unit, and a fixed-point value's
    /// delta, so a literal becomes the stored whole number of that delta
    /// (LN-108), and a number parsed from text is L0308.
    fn flex_meets(&mut self, flex: &Expr, x: &U, whole: &Expr) {
        let at = flex as *const Expr as usize;
        let den = x.den();
        if !literal_number(flex) {
            if den > 0 {
                self.err(
                    "L0308",
                    flex.span,
                    format!(
                        "`{}` is a whole number, and `{}` mixes it with a fixed-point value",
                        show(flex),
                        show(whole)
                    ),
                    "store it in a whole number (`_i`) first, then make it fixed point with `to_fixed(...)` (LN-108)".into(),
                );
            }
            return;
        }
        if den == 0 {
            return;
        }
        self.forget_decimal(flex);
        match crate::fixed::stored(flex, den) {
            Ok(k) => self.literals.push((at, k)),
            Err(why) => self.err(
                "L0305",
                flex.span,
                format!(
                    "`{}` in `{}` is at delta {}: {why}",
                    show(flex),
                    show(whole),
                    crate::fixed::delta_text(den)
                ),
                "a fixed-point literal is a multiple of the delta of what it meets (LN-108)".into(),
            ),
        }
    }

    /// A decimal literal (maybe negated) that has found its delta.
    fn forget_decimal(&mut self, e: &Expr) {
        self.decimals.remove(&(e as *const Expr as usize));
        if let ExprKind::Unary { operand, .. } = &e.kind {
            self.decimals.remove(&(&**operand as *const Expr as usize));
        }
    }

    /// L0306: an operation on fixed-point values of two deltas, or on a
    /// fixed-point value and a whole number of one unit (LN-108).
    fn mixed_deltas(&mut self, what: &str, whole: &Expr, l: (&Expr, u64), r: (&Expr, u64)) {
        let side = |(e, den): (&Expr, u64)| {
            if den == 0 {
                format!("`{}` is a whole number", show(e))
            } else {
                format!("`{}` steps by {}", show(e), crate::fixed::delta_text(den))
            }
        };
        let help = if l.1 == 0 || r.1 == 0 {
            "make the whole number fixed point first with `to_fixed(...)`, stored where the delta is the other side's (LN-108)".to_string()
        } else {
            "convert one first by storing it where the delta is the other's, with a rounding method if the delta grows: deltas convert only where a value is stored (R25, LN-108)".to_string()
        };
        self.err(
            "L0306",
            whole.span,
            format!(
                "{what} needs one delta on both sides: {}, but {}",
                side(l),
                side(r)
            ),
            help,
        );
    }

    /// The checks and the conversion of `store`, on the value without its
    /// rounding method (`value.1` is the address to convert).
    #[allow(clippy::too_many_arguments)]
    fn convert_into(
        &mut self,
        want: &U,
        got: &U,
        (value, at): (&Expr, usize),
        dest: &str,
        target: Option<&Expr>,
        kind: Dest,
        (rounding, width): (Option<Rounding>, Option<crate::floats::Width>),
    ) -> Stored {
        let (
            U::Dim {
                dim: w,
                scale: ws,
                zero: wz,
                null: wnull,
                den: wden,
                ..
            },
            U::Dim {
                dim: g,
                scale: gs,
                zero: gz,
                how,
                null: gnull,
                den: gden,
                ..
            },
        ) = (want, got)
        else {
            return Stored::Same;
        };
        if w == g && ws == gs && wz == gz && wden == gden && width.is_none() {
            return Stored::Same;
        }
        let (from, to) = (self.name_of(g, *gs, *gz), self.name_of(w, *ws, *wz));
        // LN-620: a float names its width beside its unit where it changes.
        let (from, to) = match width {
            Some(_) => (
                format!("{from} ({})", got.fw().width().map_or("", |w| w.text())),
                format!("{to} ({})", want.fw().width().map_or("", |w| w.text())),
            ),
            None => (from, to),
        };
        // With a fixed-point delta (LN-108), for the conversion's report.
        let (from_at, to_at) = (at_delta(from.clone(), *gden), at_delta(to.clone(), *wden));
        if w != g {
            let msg = format!(
                "{}, but {dest} is {to}",
                self.describe(value, g, *gs, *gz, how)
            );
            let help = self.mismatch_help((g, *gs, *gz), w, target);
            self.err("L0713", value.span, msg, help);
            return Stored::Reported;
        }
        if gz.is_some() != wz.is_some() {
            // A reading where a difference is wanted, or the other way round
            // (R101).
            let positions =
                (from == "index" && to == "count") || (from == "count" && to == "index");
            let (gk, wk) = match (gz.is_some(), positions) {
                (true, true) => ("a position", "how many"),
                (false, true) => ("how many", "a position"),
                (true, false) => ("a reading", "a difference"),
                (false, false) => ("a difference", "a reading"),
            };
            let msg = format!(
                "`{}` is {gk} ({from}), but {dest} is {wk} ({to})",
                show(value)
            );
            // An operation takes parentheses beside another (L0301,
            // LN-1457).
            let grouped = match &value.kind {
                ExprKind::Binary { .. } => format!("({})", show(value)),
                _ => show(value),
            };
            // A chain of `+` and `-` goes on without them (LN-1655).
            let chained = match &value.kind {
                ExprKind::Binary {
                    op: BinOp::Add | BinOp::Sub,
                    ..
                } => show(value),
                _ => grouped.clone(),
            };
            let help = if from == "index" && to == "count" {
                format!(
                    "a position is where, a count how many (LN-1013): its count from the start is `{chained} - first` (also written `to_count({})`), how far it is from another position is `{chained} - other__index_i`, and a destination that holds a position is named `__index_i`",
                    show(value)
                )
            } else if from == "count" && to == "index" {
                format!(
                    "a position is written from an anchor and a count (LN-1013): `first + {chained}`; if the destination holds how many, name it `__count_i`"
                )
            } else if gz.is_some() {
                format!(
                    "a difference is one reading minus another (`{grouped} - start__{from}_i` is {to}); if the destination holds a reading, name it in a reading unit"
                )
            } else {
                format!(
                    "a reading plus a difference is a reading (`start__{to}_i + {grouped}`); if the destination holds a difference, name it in a difference unit"
                )
            };
            self.err("L0716", value.span, msg, help);
            return Stored::Reported;
        }
        let msg = format!(
            "{}, but {dest} is {to}",
            self.describe(value, g, *gs, *gz, how)
        );
        // A float converts too (LN-900, LN-622): times the factor's nearest
        // binary64, rounded to nearest even, the one way a float rounds, so
        // it is implicit and names no method.
        let float = crate::floats::written_float(value);
        // The same dimension at another scale or zero: a conversion (R25,
        // R101). A reading's zero moves too: `w = v * gs/ws + (gz - wz)/ws`.
        // A fixed-point value is a whole number of steps of `scale / den`
        // (LN-108), so its delta is part of its scale.
        let steps = |den: u64| Ratio::new(i128::from(den.max(1)), 1).expect("a positive den");
        let (gstep, wstep) = (steps(*gden), steps(*wden));
        let factor = gs
            .div(*ws)
            .and_then(|f| f.mul(wstep))
            .and_then(|f| f.div(gstep));
        let offset = match (gz, wz) {
            (Some(a), Some(b)) => a
                .sub(*b)
                .and_then(|d| d.div(*ws))
                .and_then(|d| d.mul(wstep)),
            _ => Some(Ratio { num: 0, den: 1 }),
        };
        let run = factor.zip(offset).and_then(|(f, o)| runnable(f, o));
        let problem = match kind {
            Dest::Key => Some((
                format!("{msg}; a key is never converted, because two keys could become one"),
                format!("convert it first by storing it in a variable named in {to}, and use that"),
            )),
            Dest::Fixed => Some((
                format!("{msg}; units convert only where a value is stored (an assignment, a declaration, an argument, a result, a record field, or a queue item)"),
                format!("name it in {from}, or store the value in a variable named in {to} first"),
            )),
            Dest::Converts if self.rank(value) > 0 => Some((
                format!("{msg}; a whole array is never converted"),
                "convert it item by item, in a loop that stores each one".into(),
            )),
            Dest::Converts if *wnull && *gnull => Some((
                format!("{msg}; a value that may be null is never converted"),
                "convert it where it is known to be present (inside `on x { ... not null { ... } }`, or after `leave ... if x is null;`)".into(),
            )),
            Dest::Converts if run.is_none() => Some((
                format!("{msg}; the conversion from {from} to {to} is too large to run"),
                "convert in steps, through units closer in size".into(),
            )),
            Dest::Converts => None,
        };
        if let Some((msg, help)) = problem {
            self.err("L0713", value.span, msg, help);
            return Stored::Reported;
        }
        let (factor, offset) = (
            factor.expect("checked above"),
            offset.expect("checked above"),
        );
        let (num, add, den) = run.expect("checked above");
        let arithmetic = arithmetic(factor, offset);
        // LN-929: leaving fixed point for a whole number always names its
        // rounding, as a float does, even when nothing rounds, so a reader
        // sees where a fraction could have been.
        let leaves_fixed = *gden > 0 && *wden == 0 && !float;
        let rounding = match rounding {
            // binary32 is reached by rounding to nearest even, as written
            // (LN-620).
            _ if float && width == Some(crate::floats::Width::B32) => Rounding::NearestEven,
            _ if float => Rounding::Exact,
            Some(r) if den == 1 && leaves_fixed => r,
            None if den == 1 && leaves_fixed => {
                let x = show(value);
                self.err(
                    "L0715",
                    value.span,
                    format!(
                        "`{x}` leaves fixed point for {to_at}; say how it rounds, though nothing does here ({arithmetic})"
                    ),
                    format!(
                        "a fixed-point value becomes a whole number only by a rounding method, even when the conversion is exact (LN-929): `{}`, or `{}`, `{}`, `{}`, `{}`; each gives the same value here",
                        rounded_text(value, Rounding::TowardZero.method()),
                        Rounding::TowardNegative.method(),
                        Rounding::TowardPositive.method(),
                        Rounding::AwayFromZero.method(),
                        Rounding::NearestEven.method(),
                    ),
                );
                return Stored::Reported;
            }
            _ if den == 1 => {
                if rounding.is_some() {
                    return Stored::Exact(format!(
                        "{from_at} converts to {to_at} exactly ({arithmetic})"
                    ));
                }
                Rounding::Exact
            }
            Some(r) => r,
            None => {
                let x = show(value);
                self.err(
                    "L0715",
                    value.span,
                    format!(
                        "`{x}` converted to {to_at} can round ({arithmetic}); say how: `{}`, {}",
                        rounded_text(value, Rounding::TowardNegative.method()),
                        Rounding::others_text(Rounding::TowardNegative)
                    ),
                    "write the direction after the value, where it is stored: -2.5 becomes -3 toward negative (infinity), -2 toward positive, -2 toward zero, -3 away from zero, and -2 to the nearest whole number with ties to even (3.5 becomes 4); `lane units` lists every conversion".into(),
                );
                return Stored::Reported;
            }
        };
        self.implicit.push(Implicit {
            span: value.span,
            text: format!("`{}`", show(value)),
            dest: dest.to_string(),
            from: from_at,
            to: to_at,
            factor,
            offset,
            rounding,
            float,
            width,
            single: want.fw() == Fw::B32,
            num,
            add,
            den,
            at,
        });
        if rounding == Rounding::Exact {
            Stored::Same
        } else {
            Stored::Rounds
        }
    }

    /// Both sides of `op` need the same unit (L0712); the result's unit.
    /// `whole` is the operation, for messages. Two readings of the same
    /// unit are fine (a comparison, `minimum`, `maximum`); a reading and a
    /// difference are not (L0716).
    fn same(&mut self, what: &str, whole: &Expr, l: (&Expr, U), r: (&Expr, U)) -> U {
        let span = whole.span;
        match (l.1, r.1) {
            (U::Skip, _) | (_, U::Skip) => U::Skip,
            (U::Flex, x) => {
                self.settle(l.0, &x);
                self.flex_meets(l.0, &x, whole);
                x
            }
            (x, U::Flex) => {
                self.settle(r.0, &x);
                self.flex_meets(r.0, &x, whole);
                not_null(x)
            }
            (
                U::Dim {
                    dim: a,
                    scale: sa,
                    zero: za,
                    how: ha,
                    den: da,
                    ..
                },
                U::Dim {
                    dim: b,
                    scale: sb,
                    zero: zb,
                    how: hb,
                    null,
                    den: db,
                    fw,
                },
            ) => {
                if a == b && sa == sb && za == zb && da == db {
                    return U::Dim {
                        dim: a,
                        scale: sa,
                        zero: za,
                        how: ha,
                        null,
                        den: da,
                        fw,
                    };
                }
                if a == b && sa == sb && za == zb {
                    self.mixed_deltas(what, whole, (l.0, da), (r.0, db));
                    return U::Skip;
                }
                if a == b && za.is_some() != zb.is_some() {
                    let (reading, difference) = if za.is_some() {
                        (self.name_of(&a, sa, za), self.name_of(&b, sb, zb))
                    } else {
                        (self.name_of(&b, sb, zb), self.name_of(&a, sa, za))
                    };
                    self.err(
                        "L0716",
                        span,
                        format!(
                            "`{}` mixes a reading ({reading}) and a difference ({difference})",
                            show(whole)
                        ),
                        "compare and combine readings with readings and differences with differences; a reading minus a reading is a difference (R101)".into(),
                    );
                    return U::Skip;
                }
                if a == b {
                    self.mixed_scales(whole, (l.0, &a, sa, za), (r.0, &b, sb, zb));
                    return U::Skip;
                }
                let msg = format!(
                    "{what} needs the same unit on both sides: {}, but {}",
                    self.describe(l.0, &a, sa, za, &ha),
                    self.describe(r.0, &b, sb, zb, &hb)
                );
                let help = if a.is_empty() || b.is_empty() {
                    "`count` only scales other units (with `*` and `/`); fix a name, multiply by a value that carries the unit, or strip the unit deliberately with `to_count(...)`".to_string()
                } else {
                    "fix a name or the arithmetic".to_string()
                };
                self.err("L0712", span, msg, help);
                U::Skip
            }
        }
    }

    /// `+` and `-` (R101): reading minus reading is a difference, reading
    /// plus or minus a difference is a reading, a difference plus a
    /// reading is a reading; adding two readings and taking a reading from
    /// a difference are L0716. Without readings, both sides need the same
    /// unit (`same`).
    fn add_sub(&mut self, op: BinOp, whole: &Expr, l: (&Expr, U), r: (&Expr, U)) -> U {
        let what = format!("`{}`", op.symbol());
        if matches!((&l.1, &r.1), (U::Skip, _) | (_, U::Skip)) || (!l.1.reading() && !r.1.reading())
        {
            return self.same(&what, whole, l, r);
        }
        let add = op == BinOp::Add;
        match (l.1.reading(), r.1.reading()) {
            // `x[first + (first + w)]`: the anchor counted twice is the
            // checker's L0826, reported there.
            (true, true) if add && is_index(&l.1) && has_anchor(r.0) => U::Skip,
            (true, true) if add && is_index(&l.1) => {
                self.err(
                    "L0716",
                    whole.span,
                    format!(
                        "`{}` adds two positions; a position moves by a count, and two positions subtract to one",
                        show(whole)
                    ),
                    "`first`, `last`, and a value named `__index_i` are positions (LN-1013): write `x[at__index_i + k__count_i]`, not `x[first + at__index_i]`; `to_count(at__index_i)` is a position's count from `first`".into(),
                );
                U::Skip
            }
            (true, true) if add => {
                let difference = self.difference_name(&l.1);
                self.err(
                    "L0716",
                    whole.span,
                    format!(
                        "`{}` adds two readings; subtract them for a difference ({difference}), or add a difference to a reading",
                        show(whole)
                    ),
                    "a reading is a point on a scale whose 0 is a choice (R101): only its distance from another reading means something on its own".into(),
                );
                U::Skip
            }
            // A difference, if both are readings of the same unit.
            (true, true) => {
                let how = match &l.1 {
                    U::Dim { how, .. } => format!("{how} - {}", group(how)),
                    _ => String::new(),
                };
                match self.same(&what, whole, l, r) {
                    U::Dim {
                        dim,
                        scale,
                        null,
                        den,
                        fw,
                        ..
                    } => U::Dim {
                        dim,
                        scale,
                        zero: None,
                        how,
                        null,
                        den,
                        fw,
                    },
                    u => u,
                }
            }
            (true, false) => self.shift(whole, l, r),
            (false, true) if add => self.shift(whole, r, l),
            // `100__celsius_i - t__celsius_i`: the literal is a reading too, so this is
            // a difference.
            (false, true) if matches!(l.1, U::Flex) => {
                self.settle(l.0, &r.1);
                self.flex_meets(l.0, &r.1, whole);
                match r.1 {
                    U::Dim {
                        dim,
                        scale,
                        how,
                        null,
                        den,
                        ..
                    } => U::Dim {
                        dim,
                        scale,
                        zero: None,
                        how: format!("{how} - {how}"),
                        null,
                        den,
                        fw: Fw::No,
                    },
                    u => u,
                }
            }
            (false, _) => {
                let reading = self.unit_text(&r.1);
                let difference = self.unit_text(&l.1);
                self.err(
                    "L0716",
                    whole.span,
                    format!(
                        "`{}` subtracts a reading ({reading}) from a difference ({difference})",
                        show(whole)
                    ),
                    "a reading minus a reading is a difference, and a reading plus or minus a difference is a reading (R101)".into(),
                );
                U::Skip
            }
        }
    }

    /// A reading moved by a difference (or a literal): the reading, if the
    /// difference is in the reading's difference unit.
    fn shift(&mut self, whole: &Expr, reading: (&Expr, U), by: (&Expr, U)) -> U {
        let (
            U::Dim {
                dim,
                scale,
                zero,
                how,
                null,
                den,
                ..
            },
            by_u,
        ) = (reading.1, by.1)
        else {
            return U::Skip;
        };
        let (bd, bs, bhow, bnull, bden) = match by_u {
            U::Dim {
                dim,
                scale,
                how,
                null,
                den,
                ..
            } => (dim, scale, how, null, den),
            // A literal is a difference here.
            _ => {
                let difference = U::Dim {
                    dim: dim.clone(),
                    scale,
                    zero: None,
                    how: how.clone(),
                    null: false,
                    den,
                    fw: Fw::No,
                };
                self.settle(by.0, &difference);
                if den > 0 {
                    let at = U::Dim {
                        dim: dim.clone(),
                        scale,
                        zero: None,
                        how: how.clone(),
                        null: false,
                        den,
                        fw: Fw::No,
                    };
                    self.flex_meets(by.0, &at, whole);
                }
                return U::Dim {
                    dim,
                    scale,
                    zero,
                    how,
                    null: false,
                    den,
                    fw: Fw::No,
                };
            }
        };
        if bd == dim && bs == scale && bden == den {
            return U::Dim {
                dim,
                scale,
                zero,
                how,
                null: null || bnull,
                den,
                fw: Fw::No,
            };
        }
        if bd == dim && bs == scale {
            self.mixed_deltas("`+` or `-`", whole, (reading.0, den), (by.0, bden));
            return U::Skip;
        }
        let rname = self.name_of(&dim, scale, zero);
        let difference = self.difference_of(&dim, scale);
        let bname = self.name_of(&bd, bs, None);
        if bd == dim {
            // The difference is in another scale: convert it first.
            let example = match &by.0.kind {
                ExprKind::Name(n) => match renamed(n, &difference) {
                    Some(s) => {
                        let rounding = if self.exact((bs, None), (scale, None)) {
                            ""
                        } else {
                            ".round_nearest_even()"
                        };
                        format!(
                            ", e.g. `variable {} range ? := {}{rounding};`",
                            s.to_ascii_lowercase(),
                            n.text
                        )
                    }
                    None => String::new(),
                },
                _ => String::new(),
            };
            self.err(
                "L0712",
                whole.span,
                format!(
                    "`{}` mixes {rname} and {bname}: a reading in {rname} moves by differences in {difference}; convert the difference first by storing it{example}",
                    show(whole)
                ),
                "units convert only where a value is stored (R25), so each conversion and its rounding happen in one visible place".into(),
            );
            return U::Skip;
        }
        self.err(
            "L0712",
            whole.span,
            format!(
                "`{}` moves a reading in {rname} by {}, but its differences are {difference}",
                show(whole),
                if bhow == bname {
                    bname.clone()
                } else {
                    format!("{bname} ({bhow})")
                }
            ),
            "fix a name or the arithmetic".into(),
        );
        U::Skip
    }

    /// A unit's name, for messages about readings.
    fn unit_text(&self, u: &U) -> String {
        match u {
            U::Dim {
                dim, scale, zero, ..
            } => self.name_of(dim, *scale, *zero),
            _ => "a number".into(),
        }
    }

    /// The difference unit of a reading (`kelvin` for `celsius`).
    fn difference_name(&self, u: &U) -> String {
        match u {
            U::Dim { dim, scale, .. } => self.difference_of(dim, *scale),
            _ => "a number".into(),
        }
    }

    /// L0716 for scaling, multiplying, dividing, or negating a reading
    /// (R101); `doing` is ("multiplies", "multiplied"), ...
    fn reading_operand(&mut self, whole: &Expr, doing: (&str, &str), u: &U) {
        let reading = self.unit_text(u);
        let difference = self.difference_name(u);
        self.err(
            "L0716",
            whole.span,
            format!(
                "`{}` {} a reading ({reading}); only a difference ({difference}) can be {}",
                show(whole),
                doing.0,
                doing.1
            ),
            format!(
                "a reading's 0 is a choice of scale (R101), so this would depend on it; subtract a reading first for a difference in {difference}"
            ),
        );
    }

    /// Whether a value in one scale (and zero) converts exactly into
    /// another.
    fn exact(&self, from: (Ratio, Option<Ratio>), to: (Ratio, Option<Ratio>)) -> bool {
        let factor = from.0.div(to.0);
        let offset = match (from.1, to.1) {
            (Some(a), Some(b)) => a.sub(b).and_then(|d| d.div(to.0)),
            _ => Some(Ratio { num: 0, den: 1 }),
        };
        factor
            .zip(offset)
            .is_some_and(|(f, o)| f.den == 1 && o.den == 1)
    }

    /// L0712 for an operation on the same dimension at two scales (`feet +
    /// metres`, or readings with two zeros): units convert only where a
    /// value is stored (R25).
    fn mixed_scales(
        &mut self,
        whole: &Expr,
        l: (&Expr, &Dim, Ratio, Option<Ratio>),
        r: (&Expr, &Dim, Ratio, Option<Ratio>),
    ) {
        let (lu, ru) = (self.name_of(l.1, l.2, l.3), self.name_of(r.1, r.2, r.3));
        let mut sides = [
            (l.0, self.unit_named(r.1, r.2, r.3), (l.2, l.3), (r.2, r.3)),
            (r.0, self.unit_named(l.1, l.2, l.3), (r.2, r.3), (l.2, l.3)),
        ];
        if self.target.as_deref() == Some(show(l.0).as_str()) {
            // `total := total + x`: convert `x`, not the total.
            sides.swap(0, 1);
        }
        let example = sides
            .into_iter()
            .find_map(|(e, other, from, to)| {
                let ExprKind::Name(n) = &e.kind else {
                    return None;
                };
                let suggested = renamed(n, &other?)?.to_ascii_lowercase();
                let rounding = if self.exact(from, to) {
                    ""
                } else {
                    ".round_nearest_even()"
                };
                Some(format!(
                    "e.g. `variable {suggested} range ? := {}{rounding};`",
                    n.text
                ))
            })
            .unwrap_or_else(|| format!("in a variable named in {ru} or {lu}"));
        let msg = format!(
            "`{}` mixes {lu} and {ru}; convert one first by storing it, {example}",
            show(whole)
        );
        self.err(
            "L0712",
            whole.span,
            msg,
            "units convert only where a value is stored (R25), so each conversion and its rounding happen in one visible place".into(),
        );
    }

    /// A position, an index or a view's start: an `index` (LN-1013),
    /// `first` or `last` plus or minus a count, or a position held in a
    /// value. A count written alone is the checker's L0827 (R99), whose
    /// fix-it writes `first + ` before it, so it isn't reported again here.
    fn position(&mut self, e: &Expr, what: &str) {
        let u = self.expr(e);
        if is_index(&u) {
            return;
        }
        if let U::Dim {
            dim,
            scale,
            zero: None,
            den: 0,
            ..
        } = &u
        {
            if dim.is_empty() && *scale == Ratio::ONE {
                return;
            }
        }
        if let U::Dim {
            dim,
            scale,
            zero,
            how,
            den,
            ..
        } = &u
        {
            if *den > 0 {
                self.err(
                    "L0308",
                    e.span,
                    format!(
                        "{what} is a position, so it is a whole number, but `{}` is fixed point",
                        show(e)
                    ),
                    "round it to a whole number first, stored in a `_i` name: `variable k__count_i range ? := x__count_q.round_toward_zero();` (LN-108)".into(),
                );
                return;
            }
            let msg = format!(
                "{what} is a position, so it is an `index`, but {}",
                self.describe(e, dim, *scale, *zero, how)
            );
            self.err(
                "L0714",
                e.span,
                msg,
                "write it from an anchor and a count, `x[first + k__count_i]`, or hold the position in an `__index_i` name; strip a unit deliberately with `to_count(...)`"
                    .into(),
            );
        }
    }

    /// A view's length, which the parser works out from its two ends
    /// (LN-010): a count. One that runs from `first` to `last - k` is
    /// `last - k` there, `first` being 0, so it is an `index` taken as
    /// its count from `first` (LN-1013).
    fn view_length(&mut self, e: &Expr) {
        fn has_last(e: &Expr) -> bool {
            match &e.kind {
                ExprKind::Last { .. } => true,
                ExprKind::Binary {
                    op: BinOp::Add | BinOp::Sub,
                    lhs,
                    ..
                } => has_last(lhs),
                _ => false,
            }
        }
        let u = self.expr(e);
        if is_index(&u) && has_last(e) {
            return;
        }
        self.index_of_u(e, u, "a view's length");
    }

    /// A size, a capacity, or a view's length: how many, a `count` (L0714).
    fn index(&mut self, e: &Expr, what: &str) {
        let u = self.expr(e);
        self.index_of_u(e, u, what);
    }

    /// A whole number's range bounds (R22) are in its unit (LN-1144): a
    /// bare number there is named in it, and a named number in another
    /// unit is L0313. A bound named by a constant is the constant's.
    fn bounds(&mut self, name: &Name, range: Option<&RangeSpec>) {
        let Some(RangeSpec::Bounds { low, high, .. }) = range else {
            return;
        };
        let unit = names::unit(&name.norm).unwrap_or("");
        // A collection's range is each whole number's in it.
        let item = match names::collection(unit) {
            Some((CollKind::Map, inner)) => names::map_parts(inner).map_or(inner, |(_, v)| v),
            Some((_, inner)) => inner,
            None => unit,
        };
        let want = not_null(self.number_u(item));
        if !matches!(want, U::Dim { .. }) {
            return;
        }
        // A fixed-point range's bounds are read at its delta by
        // `fixed_decl`; here only their names are checked.
        if names::letter(item) == Some('q') {
            let want = want.with_den(1);
            for b in [low, high] {
                let mut lit = b;
                while let ExprKind::Unary { operand, .. } = &lit.kind {
                    lit = operand;
                }
                match &lit.kind {
                    ExprKind::Int(n) | ExprKind::Decimal(n) if n.unit.is_some() => {
                        let got = self.named_number(lit, n);
                        if !same_unit(&got, &want) {
                            let (g, w) = (self.unit_text(&got), self.unit_text(&want));
                            self.err(
                                "L0313",
                                b.span,
                                format!(
                                    "the bound `{}` is in {g}, but `{}` is in {w}",
                                    show(b),
                                    name.text
                                ),
                                "a range's bounds are numbers of the value's own unit (LN-1144): rename the number with the value, or convert it by hand".into(),
                            );
                        }
                    }
                    ExprKind::Int(_) | ExprKind::Decimal(_) => self.settle(lit, &want),
                    _ => {}
                }
            }
            return;
        }
        for b in [low, high] {
            let got = self.expr(b);
            match got {
                U::Flex => self.settle(b, &want),
                U::Dim { .. } if named_literal(b) => {
                    if !same_unit(&got, &want) {
                        let (g, w) = (self.unit_text(&got), self.unit_text(&want));
                        self.err(
                            "L0313",
                            b.span,
                            format!(
                                "the bound `{}` is in {g}, but `{}` is in {w}",
                                show(b),
                                name.text
                            ),
                            "a range's bounds are numbers of the value's own unit (LN-1144): rename the number with the value, or convert it by hand".into(),
                        );
                    }
                }
                _ => {}
            }
        }
    }

    /// LN-1144: a bare number (or `-number`, or numbers joined by operators)
    /// standing where the unit is `u`: each bare number's named form is
    /// recorded for L0311's help, and a named fixed-point number's unit
    /// must be `u` (L0313). In a product one factor takes the unit and the
    /// others are `count`, which scales.
    fn settle(&mut self, e: &Expr, u: &U) {
        match &e.kind {
            ExprKind::Int(n) | ExprKind::Decimal(n) | ExprKind::Float { digits: n, .. } => {
                let float = matches!(e.kind, ExprKind::Float { .. });
                if n.unit.is_none() {
                    if crate::literals::is_zero(n) {
                        return;
                    }
                    // A number beside a float is a float (LN-1454).
                    let beside_float = matches!(u, U::Dim { fw, .. } if *fw != Fw::No);
                    let letter = if float || beside_float {
                        'f'
                    } else if matches!(e.kind, ExprKind::Decimal(_)) || u.den() > 0 {
                        'q'
                    } else {
                        'i'
                    };
                    if let U::Dim {
                        dim, scale, zero, ..
                    } = u
                    {
                        if let Some(word) = self.unit_named(dim, *scale, *zero) {
                            self.named.push((
                                self.file.clone(),
                                e.span,
                                format!("{word}_{letter}"),
                            ));
                        }
                    }
                    return;
                }
                let at = e as *const Expr as usize;
                if let Some(mine) = self.named_q.remove(&at) {
                    if matches!(u, U::Dim { .. }) && !same_unit(&mine, u) {
                        let (g, w) = (self.unit_text(&mine), self.unit_text(u));
                        self.err(
                            "L0313",
                            e.span,
                            format!("`{}` is in {g}, but it stands where {w} is wanted", show(e)),
                            "a named number is in the unit of where it stands (LN-1144); a fixed-point number in a product scales, so it is `count` there: name a constant for a value of another unit".into(),
                        );
                    }
                }
            }
            ExprKind::Unary { operand, .. } => self.settle(operand, u),
            ExprKind::Binary {
                op: BinOp::Mul | BinOp::Div(_),
                lhs,
                rhs,
            } => {
                self.settle(lhs, u);
                self.settle(rhs, &scaling(u));
            }
            ExprKind::Binary { lhs, rhs, .. } => {
                self.settle(lhs, u);
                self.settle(rhs, u);
            }
            _ => {}
        }
    }

    /// LN-1400: a named fixed-point number in a product or a quotient
    /// keeps its unit, with the delta its digits give, as a constant of
    /// its value would: `2.5__volts_q` is volts at delta 0.1, `0.125__count_q`
    /// a count at delta 0.001. It is stored as that many steps (25, 125),
    /// and the product's delta is its factors' together, rounded once where
    /// it is stored (LN-108). `u` is returned as it is for anything else.
    fn named_factor(&mut self, e: &Expr, u: U) -> U {
        if !matches!(u, U::Flex) {
            return u;
        }
        let number = match &e.kind {
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => &**operand,
            _ => e,
        };
        let ExprKind::Decimal(n) = &number.kind else {
            return u;
        };
        let at = number as *const Expr as usize;
        if n.unit.is_none() || !self.named_q.contains_key(&at) {
            return u;
        }
        let digits = n.digits.replace('_', "");
        let places = digits.split_once('.').map_or(0, |(_, f)| f.len());
        let Some(den) = u32::try_from(places)
            .ok()
            .and_then(|p| 10u64.checked_pow(p))
        else {
            return u;
        };
        let Ok(k) = crate::fixed::stored(number, den) else {
            return u;
        };
        let Some(mine) = self.named_q.remove(&at) else {
            return u;
        };
        if !matches!(mine, U::Dim { .. }) {
            return mine;
        }
        self.literals.push((at, k));
        self.forget_decimal(e);
        mine.with_den(den)
    }

    fn index_of_u(&mut self, e: &Expr, u: U, what: &str) {
        if matches!(u, U::Flex) {
            self.settle(e, &count_u());
        }
        if let U::Dim {
            dim,
            scale,
            zero,
            how,
            den,
            ..
        } = &u
        {
            if *den > 0 {
                self.err(
                    "L0308",
                    e.span,
                    format!(
                        "{what} counts, so it is a whole number, but `{}` is fixed point",
                        show(e)
                    ),
                    "round it to a whole number first, stored in a `_i` name: `variable k__count_i range ? := x__count_q.round_toward_zero();` (LN-108)".into(),
                );
                return;
            }
            if !dim.is_empty() || *scale != Ratio::ONE || zero.is_some() {
                let msg = format!(
                    "{what} is how many, so it is a `count`, but {}",
                    self.describe(e, dim, *scale, *zero, how)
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

    fn init(&mut self, init: &Init, want: &U, dest: &str, target: Option<&Expr>, kind: Dest) {
        match init {
            Init::Expr(e) | Init::Fill { value: e, .. } => {
                let got = self.expr(e);
                self.store(want, &got, e, dest, target, kind);
            }
            Init::List { items, .. } => {
                for i in items {
                    self.init(i, want, dest, target, kind);
                }
            }
        }
    }

    /// A declaration's delta (LN-108): a fixed-point name needs one, and
    /// nothing else takes one (L0303); it is 1/N for an N from 2 to 10^18
    /// with no prime factor but 2 and 5 (L0304); a range's bounds are
    /// multiples of it, written as numbers or as fixed-point constants of
    /// the same delta (L0305). Fixed point isn't held in collections yet
    /// (L0310). The N, if the delta is good.
    fn fixed_decl(
        &mut self,
        name: &Name,
        delta: Option<&Delta>,
        range: Option<&RangeSpec>,
    ) -> Option<u64> {
        let unit = names::unit(&name.norm)?;
        if let Some((_, inner)) = names::collection(unit) {
            let parts = names::map_parts(inner).map_or(vec![inner], |(k, v)| vec![k, v]);
            if parts.iter().any(|p| crate::fixed::is_fixed_unit(p)) {
                self.err(
                    "L0310",
                    name.span,
                    format!(
                        "`{}` is a collection of fixed-point values, which stage 0 doesn't hold yet",
                        name.text
                    ),
                    "hold the values in an array, or as whole numbers of steps in a `_i` collection (LN-108)".into(),
                );
                return None;
            }
        }
        if !crate::fixed::is_fixed_unit(unit) {
            if let Some(d) = delta {
                self.err(
                    "L0303",
                    d.span,
                    format!(
                        "`{}` isn't fixed point, so it takes no delta",
                        name.text
                    ),
                    "only a fixed-point (`_q`) value has a delta, the step between its values; remove it, or name the value `_q` (LN-108)".into(),
                );
            }
            return None;
        }
        let Some(d) = delta else {
            self.err(
                "L0303",
                name.span,
                format!(
                    "fixed-point `{}` needs its delta, the step between its values",
                    name.text
                ),
                "write it after the range (a constant's after its name): `range 0.0 .. 120.0__count_q delta 0.01`, or `delta 1/256` for binary steps (LN-108)".into(),
            );
            return None;
        };
        let den = match crate::fixed::den(d) {
            Ok(den) => den,
            Err(why) => {
                self.err(
                    "L0304",
                    d.value.span,
                    format!("`{}` isn't a delta: {why}", show(&d.value)),
                    "write a decimal such as `0.01` or `0.05`, or a fraction such as `1/256` (LN-108)".into(),
                );
                return None;
            }
        };
        if let Some(RangeSpec::Bounds { low, high, .. }) = range {
            for bound in [low, high] {
                self.fixed_bound(bound, den);
            }
        }
        Some(den)
    }

    /// A fixed-point range's bound (L0305): a number that is a multiple of
    /// the delta, or a fixed-point constant (maybe negated) of that delta,
    /// so the bound's stored whole number is known.
    fn fixed_bound(&mut self, bound: &Expr, den: u64) {
        if literal_number(bound) {
            if let Err(why) = crate::fixed::stored(bound, den) {
                self.err(
                    "L0305",
                    bound.span,
                    format!(
                        "the bound `{}` at delta {}: {why}",
                        show(bound),
                        crate::fixed::delta_text(den)
                    ),
                    "a fixed-point range's bounds are multiples of its delta (LN-108)".into(),
                );
            }
            return;
        }
        let named = match &bound.kind {
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => operand,
            _ => bound,
        };
        if let ExprKind::Name(n) = &named.kind {
            let found = self
                .local_deltas
                .get(&n.norm)
                .or_else(|| self.deltas.get(&n.norm));
            if crate::fixed::is_fixed_name(&n.norm) && found == Some(&den) {
                return;
            }
        }
        self.err(
            "L0305",
            bound.span,
            format!(
                "the bound `{}` of a fixed-point range is neither a number nor a fixed-point constant at delta {}",
                show(bound),
                crate::fixed::delta_text(den)
            ),
            "write a number, or name a fixed-point constant with the same delta (LN-108)".into(),
        );
    }

    fn decl(&mut self, d: &Decl) {
        self.declared_name(&d.name);
        if let Some(den) = self.fixed_decl(&d.name, d.delta.as_ref(), d.range.as_ref()) {
            if self.in_routine {
                self.local_deltas.insert(d.name.norm.clone(), den);
            }
        }
        self.bounds(&d.name, d.range.as_ref());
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
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::Name(d.name.clone()),
            span: d.name.span,
        };
        let (dest, kind) = match &collection {
            Some((CollKind::Queue, ..)) => {
                (format!("an item of `{}`", d.name.text), Dest::Converts)
            }
            Some(_) => (format!("a key of `{}`", d.name.text), Dest::Key),
            None => (format!("`{}`", d.name.text), Dest::Converts),
        };
        let target = collection.is_none().then_some(&target);
        if let Some(init) = &d.init {
            self.init(init, &want, &dest, target, kind);
        }
        // Known from here on (the initializer can't see the name).
        if collection.is_none() && !d.dims.is_empty() {
            self.locals.insert(d.name.norm.clone(), d.dims.len());
        }
    }

    fn function(&mut self, f: &Function) {
        if f.result.is_some() {
            self.declared_name(&f.name);
            self.fixed_decl(&f.name, f.result_delta.as_ref(), f.result_range.as_ref());
            self.bounds(&f.name, f.result_range.as_ref());
        } else if let Some(d) = &f.result_delta {
            self.err(
                "L0303",
                d.span,
                format!("`{}` gives no result, so it takes no delta", f.name.text),
                "only a fixed-point (`_q`) value has a delta (LN-108)".into(),
            );
        }
        self.locals.clear();
        self.local_deltas.clear();
        self.in_routine = true;
        for p in &f.params {
            self.declared_name(&p.name);
            if let Some(den) = self.fixed_decl(&p.name, p.delta.as_ref(), p.range.as_ref()) {
                self.local_deltas.insert(p.name.norm.clone(), den);
            }
            self.bounds(&p.name, p.range.as_ref());
            for dim in p.dims.iter().flatten() {
                self.index(dim, "an array size");
            }
            if !p.dims.is_empty() {
                self.locals.insert(p.name.norm.clone(), p.dims.len());
            }
        }
        self.result = f
            .result
            .as_ref()
            .map(|_| (self.name_u(&f.name.norm), f.name.text.clone()));
        for e in f.entry_proofs().chain(&f.ensures) {
            self.expr(e);
        }
        // A recursion's depth is how many calls deep (LN-550).
        if let Some(depth) = &f.recursion {
            self.index(depth, "a recursion's depth");
        }
        self.block(&f.body);
        self.result = None;
        self.locals.clear();
        self.local_deltas.clear();
        self.in_routine = false;
    }

    // ----- arrays, which are never converted whole ---------------------------

    /// Find the module-level arrays, the record fields that are arrays, and
    /// the functions that return arrays (whose `return` gives an array).
    fn find_arrays(&mut self, program: &Program) {
        let all = || {
            program
                .items
                .iter()
                .chain(program.imported.iter().map(|i| &i.item))
        };
        for item in all() {
            match item {
                Item::Decl(d)
                    if !d.dims.is_empty() && names::collection_of(&d.name.norm).is_none() =>
                {
                    self.arrays.insert(d.name.norm.clone(), d.dims.len());
                }
                Item::Record(r) => {
                    for f in r.fields.iter().filter(|f| !f.dims.is_empty()) {
                        let n = self.arrays.entry(f.name.norm.clone()).or_insert(0);
                        *n = (*n).max(f.dims.len());
                    }
                }
                _ => {}
            }
        }
        // A function returning another array function's result returns an
        // array too, so repeat until nothing changes.
        loop {
            let before = self.array_fns.len();
            for item in all() {
                let Item::Function(f) = item else { continue };
                if f.result.is_none() || self.array_fns.contains(&f.name.norm) {
                    continue;
                }
                self.locals.clear();
                for p in f.params.iter().filter(|p| !p.dims.is_empty()) {
                    self.locals.insert(p.name.norm.clone(), p.dims.len());
                }
                let mut returns = Vec::new();
                collect_arrays_and_returns(&f.body, &mut self.locals, &mut returns);
                if returns.iter().any(|e| self.rank(e) > 0) {
                    self.array_fns.insert(f.name.norm.clone());
                }
            }
            if self.array_fns.len() == before {
                break;
            }
        }
        self.locals.clear();
    }

    /// How many array sizes a value has (0 for a single value), as far as
    /// names and calls tell.
    fn rank(&self, e: &Expr) -> usize {
        let of = |norm: &str| {
            self.locals
                .get(norm)
                .or_else(|| self.arrays.get(norm))
                .copied()
                .unwrap_or(0)
        };
        match &e.kind {
            ExprKind::Name(n) => of(&n.norm),
            ExprKind::Index { base, indices } if names::collection_of(&base.norm).is_none() => {
                of(&base.norm).saturating_sub(indices.len())
            }
            ExprKind::Element { base, indices } => self.rank(base).saturating_sub(indices.len()),
            ExprKind::Field { field, .. } => of(&field.norm),
            ExprKind::View { base, rest, .. } => self
                .rank(base)
                .saturating_sub(rest.iter().filter(|p| !p.is_range()).count()),
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                usize::from(self.array_fns.contains(&callee.norm))
            }
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.rank(value)
            }
            _ => 0,
        }
    }

    fn block(&mut self, b: &Block) {
        for p in b.loop_proofs() {
            self.expr(&p.expr);
        }
        for s in &b.stmts {
            self.stmt(s);
            if let StmtKind::Decl(d) = &s.kind {
                for p in b.predicates_of(d) {
                    self.expr(&p.expr);
                }
            }
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        match &s.kind {
            StmtKind::Decl(d) => self.decl(d),
            StmtKind::Assign { target, value } => {
                let want = self.expr(target);
                // `m[key] := value;` stores a map's value, which is
                // nullable only if its name says so.
                let want = match &target.kind {
                    ExprKind::Index { base, .. } => match self.collection(&base.norm) {
                        Some((CollKind::Map, _, value)) => value,
                        _ => want,
                    },
                    _ => want,
                };
                self.target = Some(show(target));
                let got = self.expr(value);
                self.target = None;
                self.store(
                    &want,
                    &got,
                    value,
                    &format!("`{}`", show(target)),
                    Some(target),
                    Dest::Converts,
                );
            }
            StmtKind::AssignList { target, init } => {
                // R113: each item, or the fill value, as a declaration's.
                let want = self.expr(target);
                self.target = Some(show(target));
                let dest = format!("`{}`", show(target));
                self.init(init, &want, &dest, Some(target), Dest::Converts);
                self.target = None;
            }
            StmtKind::Call(e) | StmtKind::Discard(e) => {
                let u = self.expr(e);
                // `lane debug`'s expression (LN-1591): its unit and delta
                // show with its value.
                if self.evaluate == Some(e.span) {
                    let unit = match &u {
                        U::Dim { .. } => self.unit_text(&u),
                        _ => String::new(),
                    };
                    self.evaluated = Some((unit, u.den()));
                }
            }
            StmtKind::Return { value, cond } => {
                if let Some(c) = cond {
                    self.expr(c);
                }
                if let Some(e) = value {
                    let got = self.expr(e);
                    if let Some((want, name)) = self.result.clone() {
                        self.store(
                            &want,
                            &got,
                            e,
                            &format!("the result of `{name}`"),
                            None,
                            Dest::Converts,
                        );
                    }
                }
            }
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
                    // LN-108: a fixed-point item steps by its array's delta.
                    if from.den() > 0 && crate::fixed::is_fixed_name(&each.item.norm) {
                        self.local_deltas.insert(each.item.norm.clone(), from.den());
                    }
                    let want = self.name_u(&each.item.norm);
                    let msg_dest = format!("its item `{}`", each.item.text);
                    let target = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Name(each.item.clone()),
                        span: each.item.span,
                    };
                    self.store(
                        &want,
                        &from,
                        &each.array,
                        &msg_dest,
                        Some(&target),
                        Dest::Fixed,
                    );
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
            ExprKind::Named { .. } => unreachable!("dims::resolve lowers every named index first"),
            ExprKind::Stop { .. } => U::Skip,
            ExprKind::Transposed { base, .. } => self.expr(base),
            // A decimal number is fixed point: it needs a delta from where it
            // is stored or what it meets (LN-108, L0305 if nothing gives one).
            ExprKind::Decimal(n) => {
                // A bare one other than 0 is already L0311 (LN-1454).
                if n.unit.is_some() || crate::literals::is_zero(n) {
                    self.decimals.insert(e as *const Expr as usize, e.span);
                }
                if n.unit.is_some() {
                    // A named fixed-point number takes its delta from
                    // where it stands, and checks its unit there (LN-1144).
                    let u = self.named_number(e, n);
                    self.named_q.insert(e as *const Expr as usize, u);
                }
                U::Flex
            }
            // A named whole number or float is a value of its unit, as a
            // constant of that name is (LN-1144); a float's width is the
            // one it meets, as a bare literal's is.
            ExprKind::Int(n) if n.unit.is_some() => self.named_number(e, n),
            ExprKind::Float { digits: n, .. } if n.unit.is_some() => {
                self.named_number(e, n).with_fw(Fw::Any)
            }
            ExprKind::Int(_) | ExprKind::Float { .. } => U::Flex,
            ExprKind::Bits(_) | ExprKind::Bool(_) | ExprKind::Str(_) | ExprKind::Null => U::Skip,
            // A hole shows its value as it is (LN-253), or converted to
            // the unit its format names (LN-484). A fixed-point value
            // shows its exact decimal at its delta (LN-108), and takes no
            // format yet (L0310).
            ExprKind::Holes { parts, .. } => {
                for p in parts {
                    match p {
                        HolePart::Text(_) => {}
                        HolePart::Value(h) | HolePart::Fixed(h, _) => {
                            let u = self.expr(h);
                            if u.den() > 0 {
                                self.shown.push((h as *const Expr as usize, u.den()));
                            }
                        }
                        HolePart::Formatted(h, hf) => {
                            let got = self.expr(h);
                            if got.den() > 0 {
                                self.err(
                                    "L0310",
                                    hf.name.span,
                                    format!(
                                        "`{}` is fixed point, which takes no format yet",
                                        show(h)
                                    ),
                                    "show it without a format, its exact decimal at its delta, or store it at the delta it should show first (LN-108)".into(),
                                );
                                continue;
                            }
                            self.hole_unit(h, hf, got);
                        }
                    }
                }
                U::Skip
            }
            ExprKind::Name(n) => self.name_u(&n.norm),
            ExprKind::Index { base, indices } => {
                if let Some((CollKind::Map, key, value)) = self.collection(&base.norm) {
                    for i in indices {
                        let got = self.expr(i);
                        // A key written from `first` is L0826 alone
                        // (LN-1519): no position against the key's unit.
                        if starts_from_first(i) {
                            continue;
                        }
                        self.store(
                            &key,
                            &got,
                            i,
                            &format!("a key of `{}`", base.text),
                            None,
                            Dest::Key,
                        );
                    }
                    // A lookup may find nothing.
                    return may_be_null(value);
                }
                for i in indices {
                    self.position(i, "an index");
                }
                self.name_u(&base.norm)
            }
            ExprKind::Element { base, indices } => {
                let b = self.expr(base);
                for i in indices {
                    self.position(i, "an index");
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
            // A float rounded to a whole number (LN-202): its unit.
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if Rounding::from_method(&method.norm).is_some()
                && crate::floats::written_float(receiver) =>
            {
                for a in args {
                    self.expr(a);
                }
                self.expr(receiver)
            }
            // `x.round_toward_negative()`: `x`, rounded where it is stored, which
            // `store` checks (R25).
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if Rounding::from_method(&method.norm).is_some() => {
                for a in args {
                    self.expr(a);
                }
                let u = self.expr(receiver);
                self.pending.push(Pending {
                    at: e as *const Expr as usize,
                    span: e.span,
                    text: rounded_text(receiver, &method.text),
                });
                u
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } if self.array_method(receiver, method, args) => {
                self.reduction_u(e, receiver, method, args)
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => match Method::find(&method.norm) {
                // What a language method gives may be null (an empty
                // collection, text not found).
                Some(m) => may_be_null(self.method(receiver, m, args)),
                None => {
                    let all: Vec<&Expr> = std::iter::once(&**receiver).chain(args.iter()).collect();
                    self.call(method, &all, e)
                }
            },
            ExprKind::Restarts(_) => count_u(),
            ExprKind::Length { base, .. } | ExprKind::DimLength { base, .. } => {
                self.expr(base);
                count_u()
            }
            // R99: a position, counted like `.capacity()`. What is indexed is
            // checked where it is indexed.
            // R99, LN-1013: an anchor is a position, an `index`.
            ExprKind::First | ExprKind::Last { .. } => index_u(),
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => {
                let u = self.expr(operand);
                // `-40__celsius_i` is a number below a reading's zero, not
                // a reading negated (LN-1144).
                if u.reading() && !named_literal(operand) {
                    self.reading_operand(e, ("negates", "negated"), &u);
                    return U::Skip;
                }
                u
            }
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => {
                self.expr(operand);
                U::Skip
            }
            // A chain is read from its left end in a loop (LN-758).
            ExprKind::Binary { .. } => {
                let (base, nodes) = e.chain();
                let mut u = self.expr(base);
                for n in nodes {
                    if let ExprKind::Binary { op, lhs, rhs } = &n.kind {
                        u = self.binary(*op, lhs, rhs, n, u);
                    }
                }
                u
            }
            // Already converted (`apply` ran): the value's own unit, so
            // `lane units` finds the conversion again.
            ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => {
                self.expr(value)
            }
            ExprKind::RecordLit { fields, .. } => {
                for f in fields {
                    let want = self.name_u(&f.name.norm);
                    let target = Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Name(f.name.clone()),
                        span: f.name.span,
                    };
                    self.init(
                        &f.init,
                        &want,
                        &format!("field `{}`", f.name.text),
                        Some(&target),
                        Dest::Converts,
                    );
                }
                U::Skip
            }
            ExprKind::IsNull { value, .. } => {
                self.expr(value);
                U::Skip
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } => {
                // A view holds its array's elements, with their unit.
                let b = self.expr(base);
                self.position(start, "a view's start");
                if let Some(len) = length {
                    self.view_length(len);
                }
                for part in rest {
                    match &part.length {
                        None => self.position(&part.start, "an index"),
                        Some(len) => {
                            self.position(&part.start, "a view's start");
                            if let Some(len) = len {
                                self.view_length(len);
                            }
                        }
                    }
                }
                b
            }
        }
    }

    /// Whether `e` is an array, or an operation on arrays (LN-590).
    fn array_like(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::Binary { op, .. } if crate::arrays::elementwise(*op) => {
                e.operands().into_iter().any(|o| self.array_like(o))
            }
            ExprKind::Unary { operand, .. } => self.array_like(operand),
            ExprKind::MethodCall {
                receiver, method, ..
            } if method.norm == crate::arrays::EACH => self.array_like(receiver),
            _ => self.rank(e) > 0,
        }
    }

    /// Whether `receiver.method(args)` is a reduction or `.each` of an
    /// array (LN-592, LN-599); `minimum` and `maximum` of two numbers are
    /// the built-ins (R85).
    fn array_method(&self, receiver: &Expr, method: &Name, args: &[Expr]) -> bool {
        let named =
            crate::arrays::Reduction::named(&method.norm) || method.norm == crate::arrays::EACH;
        let builtin = matches!(method.norm.as_str(), "minimum" | "maximum") && !args.is_empty();
        named && !builtin && self.array_like(receiver)
    }

    /// The unit of a reduction (LN-592): a sum, a minimum, and a maximum
    /// have the elements' unit (a sum of readings is refused, as adding
    /// two readings is, R101); a count is a `count`; `.all_of` and
    /// `.any_of` give a flag; the value compared with has the elements'
    /// unit. `.each(f, extra...)` gives `f`'s unit, each element stored in
    /// `f`'s first parameter and each extra argument in the next (LN-599).
    fn reduction_u(&mut self, call: &Expr, receiver: &Expr, method: &Name, args: &[Expr]) -> U {
        use crate::arrays::Reduction;
        let elem = self.expr(receiver);
        if method.norm == crate::arrays::EACH {
            let Some(ExprKind::Name(f)) = args.first().map(|a| &a.kind) else {
                return U::Skip;
            };
            let Some(sig) = self.signatures.get(&f.norm) else {
                return U::Skip;
            };
            let params: Vec<(String, String)> = sig.params.clone();
            let name = sig.text.clone();
            if let Some((norm, text)) = params.first() {
                let want = self.name_u(norm);
                self.store(
                    &want,
                    &elem,
                    receiver,
                    &format!("parameter `{text}` of `{name}`, for each element"),
                    None,
                    Dest::Fixed,
                );
            }
            for (a, (norm, text)) in args.iter().skip(1).zip(params.iter().skip(1)) {
                let got = self.expr(a);
                let want = self.name_u(norm);
                self.store(
                    &want,
                    &got,
                    a,
                    &format!("parameter `{text}` of `{name}`"),
                    None,
                    Dest::Converts,
                );
            }
            return self.name_u(&f.norm);
        }
        let Some(r) = Reduction::find(&method.norm, args.len()) else {
            for a in args {
                self.expr(a);
            }
            return U::Skip;
        };
        match r {
            Reduction::Sum if elem.reading() => {
                self.reading_operand(call, ("adds", "added"), &elem);
                U::Skip
            }
            Reduction::Sum | Reduction::Minimum | Reduction::Maximum => elem,
            Reduction::CountOf | Reduction::AllOf | Reduction::AnyOf => {
                let got = self.expr(&args[0]);
                self.store(
                    &elem,
                    &got,
                    &args[0],
                    &format!("an element of `{}`", show(receiver)),
                    None,
                    Dest::Fixed,
                );
                if r == Reduction::CountOf {
                    count_u()
                } else {
                    U::Skip
                }
            }
        }
    }

    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr, whole: &Expr, l: U) -> U {
        let r = self.expr(rhs);
        let what = format!("`{}`", op.symbol());
        // LN-620: two floats of one width, and the result has it.
        if matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_))
            && (l.fw() != Fw::No || r.fw() != Fw::No)
        {
            let (lw, rw) = (l.fw(), r.fw());
            let before = self.diags.len();
            let u = self.binary_unit(op, lhs, rhs, whole, (l, r));
            // Two units that don't match say so first; storing one converts
            // its width too.
            let report = self.diags.len() == before;
            let fw = self.meet(&what, whole, (lhs, lw), (rhs, rw), report);
            return u.with_fw(fw);
        }
        self.binary_unit(op, lhs, rhs, whole, (l, r))
    }

    fn binary_unit(
        &mut self,
        op: BinOp,
        lhs: &Expr,
        rhs: &Expr,
        whole: &Expr,
        (l, r): (U, U),
    ) -> U {
        let span = whole.span;
        let what = format!("`{}`", op.symbol());
        // LN-1400: a named fixed-point number keeps its unit in `*` and
        // `/`, so a reading's is refused below as a reading's value is.
        let (l, r) = if matches!(op, BinOp::Mul | BinOp::Div(_)) {
            (self.named_factor(lhs, l), self.named_factor(rhs, r))
        } else {
            (l, r)
        };
        // A reading only moves by differences and compares (R101).
        if matches!(op, BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod)
            && (l.reading() || r.reading())
        {
            let doing = match op {
                BinOp::Mul => ("multiplies", "multiplied"),
                BinOp::Div(_) => ("divides", "divided"),
                _ => ("takes the remainder of", "divided"),
            };
            let u = if l.reading() { &l } else { &r };
            self.reading_operand(whole, doing, u);
            return U::Skip;
        }
        match op {
            BinOp::Add | BinOp::Sub => self.add_sub(op, whole, (lhs, l), (rhs, r)),
            BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                self.same(&what, whole, (lhs, l), (rhs, r));
                U::Skip
            }
            BinOp::Mul | BinOp::Div(_) => {
                let sign = if op == BinOp::Mul { 1 } else { -1 };
                let symbol = if op == BinOp::Mul { "×" } else { "/" };
                // LN-108: a quotient by a fixed-point value waits for the
                // destination that gives its delta.
                let quotient = |c: &mut Self, dividend: u64, divisor: u64| -> u64 {
                    if sign == -1 && divisor > 0 {
                        let extra = Ratio::new(i128::from(divisor), i128::from(dividend.max(1)))
                            .expect("a positive N");
                        c.quotients.insert(
                            whole as *const Expr as usize,
                            Quotient {
                                span: whole.span,
                                extra,
                            },
                        );
                        return 1;
                    }
                    if sign == 1 && (dividend > 0 || divisor > 0) {
                        return dividend.max(1).saturating_mul(divisor.max(1));
                    }
                    dividend
                };
                match (l, r) {
                    (U::Skip, _) | (_, U::Skip) => U::Skip,
                    (U::Flex, U::Flex) => U::Flex,
                    (x @ U::Dim { .. }, U::Flex) => {
                        self.settle(rhs, &scaling(&x));
                        not_null(x)
                    }
                    (U::Flex, x @ U::Dim { .. }) if sign == 1 => {
                        self.settle(lhs, &scaling(&x));
                        not_null(x)
                    }
                    (
                        U::Flex,
                        U::Dim {
                            dim,
                            scale,
                            how,
                            den,
                            ..
                        },
                    ) => {
                        self.settle(lhs, &count_u());
                        U::Dim {
                            dim: combine(&Dim::new(), &dim, -1),
                            scale: Ratio {
                                num: scale.den,
                                den: scale.num,
                            },
                            zero: None,
                            how: format!("count / {}", group(&how)),
                            null: false,
                            den: quotient(self, 0, den),
                            fw: Fw::No,
                        }
                    }
                    (
                        U::Dim {
                            dim: a,
                            scale: sa,
                            how: ha,
                            den: da,
                            ..
                        },
                        U::Dim {
                            dim: b,
                            scale: sb,
                            how: hb,
                            den: db,
                            ..
                        },
                    ) => {
                        let scale = if sign == 1 { sa.mul(sb) } else { sa.div(sb) };
                        // A scale too large to keep exactly isn't checked.
                        let Some(scale) = scale else {
                            return U::Skip;
                        };
                        let den = quotient(self, da, db);
                        U::Dim {
                            den,
                            dim: combine(&a, &b, sign),
                            scale,
                            zero: None,
                            how: format!(
                                "{} {symbol} {}",
                                if sign == 1 && !ha.contains('/') {
                                    ha
                                } else {
                                    group(&ha)
                                },
                                group(&hb)
                            ),
                            null: false,
                            fw: Fw::No,
                        }
                    }
                }
            }
            BinOp::Rem | BinOp::Mod => match (l, r) {
                (U::Skip, _) | (_, U::Skip) => U::Skip,
                // A literal takes a fixed-point side's delta (LN-108).
                (l, U::Flex) => {
                    self.settle(rhs, &l);
                    self.flex_meets(rhs, &l, whole);
                    l
                }
                (U::Flex, r) => {
                    self.settle(lhs, &r);
                    self.flex_meets(lhs, &r, whole);
                    r
                }
                (
                    U::Dim {
                        dim: a,
                        scale: sa,
                        how: ha,
                        den: da,
                        ..
                    },
                    U::Dim {
                        dim: b,
                        scale: sb,
                        how: hb,
                        den: db,
                        ..
                    },
                ) => {
                    // LN-108: a fixed-point remainder needs one delta on both
                    // sides, since a count would divide the stored steps.
                    if (da > 0 || db > 0) && da != db && (a == b || b.is_empty()) {
                        self.mixed_deltas(&what, whole, (lhs, da), (rhs, db));
                        return U::Skip;
                    }
                    if (b.is_empty() && sb == Ratio::ONE) || (a == b && sa == sb) {
                        return U::Dim {
                            dim: a,
                            scale: sa,
                            zero: None,
                            how: ha,
                            null: false,
                            den: da,
                            fw: Fw::No,
                        };
                    }
                    if a == b {
                        self.mixed_scales(whole, (lhs, &a, sa, None), (rhs, &b, sb, None));
                        return U::Skip;
                    }
                    let msg = format!(
                        "the right side of {what} has the left side's unit or is `count`: {}, but {}",
                        self.describe(lhs, &a, sa, None, &ha),
                        self.describe(rhs, &b, sb, None, &hb)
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
            | BinOp::WrapMul => {
                // A shift or rotation moves by a count of bits (LN-1144).
                let shift = matches!(
                    op,
                    BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
                );
                if shift && matches!(r, U::Flex) {
                    self.settle(rhs, &count_u());
                }
                U::Skip
            }
        }
    }

    /// A call of a function, procedure, or built-in (`receiver.f(args)` is
    /// `f(receiver, args)`, R85). Its unit is its name's (R66).
    fn call(&mut self, callee: &Name, args: &[&Expr], call: &Expr) -> U {
        if let Some(u) = self.lowered_fixed_float(callee, args, call) {
            return u;
        }
        if let Some(b) = builtins::find(&callee.norm) {
            return self.builtin(b.name, args, call);
        }
        let units: Vec<U> = args.iter().map(|a| self.expr(a)).collect();
        if let Some(sig) = self.signatures.get(&callee.norm) {
            let params: Vec<(String, String)> = sig.params.clone();
            let dens = sig.dens.clone();
            let name = sig.text.clone();
            for (k, ((a, got), (norm, text))) in args.iter().zip(&units).zip(&params).enumerate() {
                let want = self.name_u_at(norm, dens.get(k).copied().flatten());
                self.store(
                    &want,
                    got,
                    a,
                    &format!("parameter `{text}` of `{name}`"),
                    None,
                    Dest::Converts,
                );
            }
        }
        self.name_u(&callee.norm)
    }

    /// LN-1346: `lane units` reads the program as lowered, where
    /// `to_float(x)` and `to_fixed(y).round_x()` have names of their own
    /// with the N of the fixed-point delta as a last argument
    /// (`floats::FIXED_TO_FLOAT`, `floats::TO_FIXED`): each is listed as
    /// written. `None` for any other call.
    fn lowered_fixed_float(&mut self, callee: &Name, args: &[&Expr], call: &Expr) -> Option<U> {
        let name = callee.norm.as_str();
        let to_float = matches!(
            name,
            crate::floats::FIXED_TO_FLOAT | crate::floats::FIXED_TO_FLOAT32
        );
        let rounding = crate::floats::to_fixed_rounding(name);
        if !to_float && rounding.is_none() {
            return None;
        }
        let [value, n] = args else {
            return Some(U::Skip);
        };
        let u = self.expr(value);
        let den = crate::fixed::exact(n)
            .and_then(|(k, d)| u64::try_from(k / d).ok())
            .unwrap_or(0);
        let unit = match &u {
            U::Dim {
                dim, scale, zero, ..
            } => self.name_of(dim, *scale, *zero),
            _ => String::new(),
        };
        let text = match rounding {
            Some(r) => format!("to_fixed({}).{}()", show(value), r.method()),
            None => format!("to_float({})", show(value)),
        };
        self.fixed_float_list.push(FixedFloat {
            span: call.span,
            text,
            unit,
            den,
            rounding,
            dest: None,
            single: name == crate::floats::FIXED_TO_FLOAT32,
        });
        Some(match rounding {
            Some(_) => U::Skip,
            None => u.with_den(0).with_fw(Fw::Any),
        })
    }

    fn builtin(&mut self, name: &str, args: &[&Expr], call: &Expr) -> U {
        let units: Vec<U> = args.iter().map(|a| self.expr(a)).collect();
        let arg = |k: usize| units.get(k).cloned().unwrap_or(U::Skip);
        // LN-502: a connection's value has the unit of what it carries;
        // what is published or sent is stored in it.
        if builtins::CONNECTION_BUILTINS.contains(&name) {
            let carried = match args.first().map(|a| &a.kind) {
                Some(ExprKind::Name(n)) => names::connection_of(&n.norm)
                    .map(|(_, inner)| (self.number_u(inner), n.text.clone())),
                _ => None,
            };
            let Some((item, conn)) = carried else {
                return U::Skip;
            };
            return match name {
                "latest" => item,
                "received" => may_be_null(item),
                _ => {
                    if let Some(a) = args.get(1) {
                        self.store(
                            &item,
                            &arg(1),
                            a,
                            &format!("an item of `{conn}`"),
                            None,
                            Dest::Converts,
                        );
                    }
                    U::Skip
                }
            };
        }
        // LN-1265: a scenario runs until a time, a reading of the clock;
        // the others take a connection or a member of `task_part`.
        if name == "run_until" {
            if let (Some(clock), Some(a)) = (self.clock.clone(), args.first()) {
                let want = self.number_u(&format!("{clock}_i"));
                self.store(
                    &want,
                    &arg(0),
                    a,
                    "the time `run_until` runs to",
                    None,
                    Dest::Converts,
                );
            }
            return U::Skip;
        }
        if matches!(name, "raise" | "overrun" | "watch") {
            return U::Skip;
        }
        // LN-509: the time, in the bakery's clock unit.
        if matches!(name, "release_time" | "clock_time") {
            return match &self.clock {
                Some(clock) => self.number_u(&format!("{clock}_i")),
                None => U::Skip,
            };
        }
        // LN-923: fixed point to a float, in its unit, rounded once to
        // nearest even (a float's one rounding, so none is written).
        if name == "to_float" && arg(0).den() > 0 {
            self.fixed_floats
                .push((call as *const Expr as usize, arg(0).den()));
            let unit = match arg(0) {
                U::Dim {
                    dim, scale, zero, ..
                } => self.name_of(&dim, scale, zero),
                _ => String::new(),
            };
            self.fixed_float_list.push(FixedFloat {
                span: call.span,
                text: show(call),
                unit,
                den: arg(0).den(),
                rounding: None,
                dest: None,
                single: false,
            });
            return arg(0).with_den(0).with_fw(Fw::Any);
        }
        // LN-923: a float to fixed point, at its destination's delta, by
        // the rounding method written there (`fixed_store`).
        if name == "to_fixed" && matches!(arg(0), U::Dim { fw, .. } if fw != Fw::No) {
            self.to_fixed_floats
                .insert(call as *const Expr as usize, (call.span, arg(0)));
            // No delta until it is stored, so nothing it meets is checked.
            return U::Skip;
        }
        // LN-108: these take whole numbers, so a fixed-point value would be
        // read as its stored steps.
        let takes_whole = [
            "character_from_code",
            "to_bits8",
            "to_bits16",
            "to_bits32",
            "to_bits64",
            "to_byte",
            "to_count",
            "to_float",
            crate::floats::TO_FLOAT32,
            "to_fixed",
        ];
        if takes_whole.contains(&name) && arg(0).den() > 0 {
            let a = args[0];
            let help = if name == "to_fixed" {
                "it is fixed point already; store it where the delta differs to convert it (LN-108)"
                    .to_string()
            } else {
                format!(
                    "round it to a whole number first, stored in a `_i` name (`x__count_q.round_toward_zero()`), then call `{name}` (LN-108)"
                )
            };
            self.err(
                "L0308",
                a.span,
                format!(
                    "`{name}` takes a whole number, but `{}` is fixed point",
                    show(a)
                ),
                help,
            );
            return U::Skip;
        }
        match name {
            // A whole number as fixed point at delta 1 (LN-108): the call
            // is its argument, converted where it is stored.
            "to_fixed" => {
                self.erased.push(call as *const Expr as usize);
                match arg(0) {
                    u @ U::Dim { .. } => u.with_den(1),
                    U::Flex => {
                        self.err(
                            "L0308",
                            args[0].span,
                            format!(
                                "`{}` takes a whole number or a float with a unit, not a literal",
                                show(call)
                            ),
                            "write the literal as a fixed-point constant: `constant ONE__VOLTS_Q delta 0.01 := 1.0;` (LN-108, LN-923)".into(),
                        );
                        U::Skip
                    }
                    u => u,
                }
            }
            // A fixed-point value written whole shows its decimal.
            "write_output" | "write_error" if arg(0).den() > 0 => {
                self.written
                    .push((args[0] as *const Expr as usize, arg(0).den()));
                U::Skip
            }
            "file_length" | "character_code" | "argument_count" => count_u(),
            // The argument's number is how many come before it.
            "argument" => {
                if let Some(a) = args.first() {
                    self.store(
                        &count_u(),
                        &arg(0),
                        a,
                        "the argument's number",
                        None,
                        Dest::Fixed,
                    );
                }
                U::Skip
            }
            "character_from_code"
            | "to_bits8"
            | "to_bits16"
            | "to_bits32"
            | "to_bits64"
            | "to_byte" => {
                if let Some(a) = args.first() {
                    self.store(
                        &count_u(),
                        &arg(0),
                        a,
                        &format!("the argument of `{name}`"),
                        None,
                        Dest::Fixed,
                    );
                }
                U::Skip
            }
            "minimum" | "maximum" if args.len() == 2 => self.same(
                &format!("`{name}`"),
                call,
                (args[0], arg(0)),
                (args[1], arg(1)),
            ),
            "absolute_value" if arg(0).reading() => {
                self.reading_operand(
                    call,
                    ("takes the absolute value of", "made absolute"),
                    &arg(0),
                );
                U::Skip
            }
            "absolute_value" => arg(0),
            // LN-620: binary32 where it meets or is stored as binary32.
            "to_float" => arg(0).with_fw(Fw::Any),
            crate::floats::TO_FLOAT32 => arg(0).with_fw(Fw::B32),
            "square_root" if arg(0).reading() => {
                self.reading_operand(call, ("takes the square root of", "square-rooted"), &arg(0));
                U::Skip
            }
            "square_root" => {
                let fw = arg(0).fw();
                self.square_root(call, args.first().copied(), arg(0))
                    .with_fw(fw)
            }
            // `on compare(a, b)` (R20): one unit on both sides, as a
            // comparison.
            "compare" if args.len() == 2 => {
                let before = self.diags.len();
                self.same("`compare`", call, (args[0], arg(0)), (args[1], arg(1)));
                if arg(0).fw() != Fw::No || arg(1).fw() != Fw::No {
                    let report = self.diags.len() == before;
                    self.meet(
                        "`compare`",
                        call,
                        (args[0], arg(0).fw()),
                        (args[1], arg(1).fw()),
                        report,
                    );
                }
                U::Skip
            }
            "to_count" => {
                if let U::Dim {
                    dim,
                    scale,
                    zero,
                    how,
                    ..
                } = arg(0)
                {
                    if !dim.is_empty() || scale != Ratio::ONE || zero.is_some() {
                        let name = self.name_of(&dim, scale, zero);
                        let from = if how == name {
                            how
                        } else {
                            format!("{name} ({how})")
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

    /// The unit of `square_root(x)` (LN-906): the square root of `x`'s,
    /// each base unit's power halved and the scale's exact root, so
    /// `square_metres` gives `metres` and `hectares` (10_000 square
    /// metres) gives 100 metres. A unit with an odd power (`metres`), or
    /// whose scale has no exact rational root, has no square root: L0320.
    fn square_root(&mut self, call: &Expr, value: Option<&Expr>, u: U) -> U {
        let U::Dim {
            dim,
            scale,
            zero: None,
            how,
            null,
            ..
        } = u
        else {
            return u;
        };
        let name = self.name_of(&dim, scale, None);
        let shown = value.map_or_else(|| show(call), show);
        let odd: Vec<&str> = dim
            .iter()
            .filter(|(_, p)| *p % 2 != 0)
            .map(|(k, _)| k.as_str())
            .collect();
        let root = match (exact_root(scale.num), exact_root(scale.den)) {
            (Some(num), Some(den)) => Some(Ratio { num, den }),
            _ => None,
        };
        let problem = if !odd.is_empty() {
            Some((
                format!(
                    "`{shown}` is {name} ({}), which has no square root: {} has an odd power",
                    self.base_formula(&dim),
                    odd.join(" and ")
                ),
                "a square root takes a unit that is a square, as `square_metres` (`unit square_metres is metres * metres;`) gives metres; to take the root of a plain number, name it in `count`".to_string(),
            ))
        } else if root.is_none() {
            Some((
                format!(
                    "`{shown}` is {name}, whose scale ({}) has no exact square root, so its root has no unit",
                    self.scaled_formula(&dim, scale)
                ),
                format!(
                    "store it first in a variable named in {} (a float converts, LN-900), and take the root of that",
                    self.name_of(&dim, Ratio::ONE, None)
                ),
            ))
        } else {
            None
        };
        if let Some((msg, help)) = problem {
            self.err("L0320", call.span, msg, help);
            return U::Skip;
        }
        let half: Dim = dim.into_iter().map(|(k, p)| (k, p / 2)).collect();
        U::Dim {
            dim: half,
            scale: root.expect("checked above"),
            zero: None,
            how: format!("square root of {how}"),
            null,
            den: 0,
            fw: Fw::No,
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
                        // Only a queue's new item converts: a set's items
                        // and a map's keys are keys, and a lookup compares.
                        let dest = match (m == Method::Add, kind) {
                            (true, CollKind::Queue) => Dest::Converts,
                            (true, _) => Dest::Key,
                            (false, _) => Dest::Fixed,
                        };
                        self.store(item, &got, a, &what, None, dest);
                    }
                }
                // A position in the set's order (LN-1013).
                if m == Method::IndexOf {
                    index_u()
                } else {
                    U::Skip
                }
            }
            Method::First | Method::Last => match coll {
                Some((CollKind::Map, _, value)) => value,
                Some((_, item, _)) => item,
                None => U::Skip,
            },
            Method::WithoutFirst | Method::WithoutLast => U::Skip,
            // Where the text was found: a position (LN-1013).
            Method::Find | Method::FindLast => {
                args.iter().for_each(|a| {
                    self.expr(a);
                });
                index_u()
            }
            Method::StartsWith => {
                args.iter().for_each(|a| {
                    self.expr(a);
                });
                U::Skip
            }
            // A number read from text takes its unit from where it goes.
            Method::ParseInteger => U::Flex,
            // LN-476: a match, or a backtracking search's outcome; the
            // budget is a count of steps.
            Method::FindBasic
            | Method::FindExtended
            | Method::FindBacktrackingBasic
            | Method::FindBacktrackingExtended
            | Method::MatchesBasic
            | Method::MatchesExtended
            | Method::FindCompiled
            | Method::FindBacktrackingCompiled
            | Method::MatchesCompiled
            | Method::FindCompiledFrom
            | Method::FindBacktrackingCompiledFrom
            | Method::FindCompiledWithin
            | Method::FindBacktrackingCompiledWithin => {
                args.iter().for_each(|a| {
                    self.expr(a);
                });
                U::Skip
            }
            // LN-504: how many items a channel dropped.
            Method::Dropped => count_u(),
        }
    }
}

/// The same unit, as something that may be null (a lookup's result).
/// The whole square root of `n`, if it has an exact one.
fn exact_root(n: i128) -> Option<i128> {
    if n < 2 {
        return (n >= 0).then_some(n);
    }
    let (mut x, mut y) = (n, n / 2 + 1);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    (x * x == n).then_some(x)
}

/// Does a key start from `first`, as an array's position does (L0826)?
fn starts_from_first(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::First => true,
        ExprKind::Binary { lhs, .. } => starts_from_first(lhs),
        _ => false,
    }
}

fn may_be_null(u: U) -> U {
    with_null(u, true)
}

/// The same unit, known not to be null.
fn not_null(u: U) -> U {
    with_null(u, false)
}

fn with_null(u: U, null: bool) -> U {
    match u {
        U::Dim {
            dim,
            scale,
            zero,
            how,
            den,
            fw,
            ..
        } => U::Dim {
            dim,
            scale,
            zero,
            how,
            null,
            den,
            fw,
        },
        u => u,
    }
}

/// Where a conversion stands after the checks (R25).
enum Stored {
    /// No conversion: the same unit, or not a measurement.
    Same,
    /// An exact conversion, described for a rounding method that has
    /// nothing to round.
    Exact(String),
    /// A conversion rounded as written.
    Rounds,
    /// An error was reported.
    Reported,
}

/// What the engines compute for a conversion by `factor` then `offset`:
/// `(value * num + add) / den` (`semantics::convert`, one operation on
/// every engine), over the least common denominator, if each fits 64 bits.
fn runnable(factor: Ratio, offset: Ratio) -> Option<(i64, i64, i64)> {
    let den = (factor.den / gcd(factor.den, offset.den).max(1)).checked_mul(offset.den)?;
    let num = factor.num.checked_mul(den / factor.den)?;
    let add = offset.num.checked_mul(den / offset.den)?;
    Some((
        i64::try_from(num).ok()?,
        i64::try_from(add).ok()?,
        i64::try_from(den).ok()?,
    ))
}

/// Is a conversion's unit text (`from`, `to`) one with a fixed-point delta,
/// as `at_delta` writes it?
pub fn has_delta(text: &str) -> bool {
    text.contains(" at delta ")
}

/// A unit's name with a fixed-point delta (LN-108): `volts at delta 0.01`;
/// the name alone for a whole number or a float.
fn at_delta(name: String, den: u64) -> String {
    if den == 0 {
        name
    } else {
        format!("{name} at delta {}", crate::fixed::delta_text(den))
    }
}

/// A number literal, as written: digits or a decimal, maybe negated.
/// A float computed where it is written (LN-620): arithmetic or a square
/// root, rounded there at its width.
fn computed(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_),
            ..
        } => true,
        ExprKind::Call { callee, .. } => callee.norm == "square_root",
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => computed(operand),
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => computed(value),
        _ => false,
    }
}

fn literal_number(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Decimal(_) => true,
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => matches!(operand.kind, ExprKind::Int(_) | ExprKind::Decimal(_)),
        _ => false,
    }
}

/// A quotient by a fixed-point value, waiting for the destination that
/// gives its delta (LN-108, L0309 if none does). `extra` is what the
/// operands' deltas add to the units' factor: the divisor's N over the
/// dividend's.
#[derive(Debug, Clone, Copy)]
struct Quotient {
    span: Span,
    extra: Ratio,
}

/// `x.round_toward_negative()`, with parentheses around an operation:
/// `(a__feet_i + b__feet_i).round_toward_negative()`. A division already
/// rounded (R104) needs none: `(a / b).round_toward_zero().round_toward_negative()`.
fn rounded_text(x: &Expr, method: &str) -> String {
    match &x.kind {
        ExprKind::Binary {
            op: BinOp::Div(r), ..
        } if *r != Rounding::Exact => format!("{}.{method}()", show(x)),
        ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::IsNull { .. } => {
            format!("({}).{method}()", show(x))
        }
        _ => format!("{}.{method}()", show(x)),
    }
}

/// A number as a recipe writes it: a whole number, a decimal, or `a / b`
/// of those, either sign. `None` if it isn't one; `Some(None)` if it is
/// too large to keep exactly.
fn exact_number(e: &Expr) -> Option<Option<Ratio>> {
    match &e.kind {
        ExprKind::Int(s) => Some(
            s.replace('_', "")
                .parse::<i128>()
                .ok()
                .and_then(|n| Ratio::new(n, 1)),
        ),
        ExprKind::Decimal(s) => {
            let s = s.replace('_', "");
            let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
            let den = 10i128.checked_pow(frac.len() as u32);
            let num = format!("{whole}{frac}").parse::<i128>().ok();
            Some(num.zip(den).and_then(|(n, d)| Ratio::new(n, d)))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => Some(exact_number(operand)?.map(|r| Ratio {
            num: -r.num,
            den: r.den,
        })),
        ExprKind::Binary {
            op: BinOp::Div(_),
            lhs,
            rhs,
        } => {
            let (a, b) = (exact_number(lhs)?, exact_number(rhs)?);
            match (a, b) {
                (Some(_), Some(b)) if b.num == 0 => None,
                (Some(a), Some(b)) => Some(a.div(b)),
                _ => Some(None),
            }
        }
        _ => None,
    }
}

/// `name` with its unit replaced by `unit`, keeping its representation
/// letter (`far__metres_i` to `far__kilometres_i`); `None` if it has no
/// unit.
fn renamed(name: &Name, unit: &str) -> Option<String> {
    let (desc, _) = name.text.split_once("__")?;
    let old = names::unit(&name.norm)?;
    let letter = names::number_unit(old).map_or("", |w| &old[w.len()..]);
    let mut suggested = format!("{desc}__{unit}{letter}");
    if !desc.chars().any(|c| c.is_ascii_lowercase()) {
        // A constant stays UPPER_SNAKE_CASE (R31).
        suggested = suggested.to_ascii_uppercase();
    }
    Some(suggested)
}

/// Note the array declarations in a block (and the blocks inside it), and
/// collect its `return` values.
fn collect_arrays_and_returns<'e>(
    b: &'e Block,
    arrays: &mut HashMap<String, usize>,
    returns: &mut Vec<&'e Expr>,
) {
    for s in &b.stmts {
        match &s.kind {
            StmtKind::Decl(d) => {
                if !d.dims.is_empty() && names::collection_of(&d.name.norm).is_none() {
                    arrays.insert(d.name.norm.clone(), d.dims.len());
                }
            }
            StmtKind::Return { value: Some(e), .. } => returns.push(e),
            StmtKind::Context { arms, default, .. } => {
                for arm in arms {
                    collect_arrays_and_returns(&arm.body, arrays, returns);
                }
                if let Some(d) = default {
                    collect_arrays_and_returns(d, arrays, returns);
                }
            }
            StmtKind::On { branches, .. } => {
                for br in branches {
                    collect_arrays_and_returns(&br.body, arrays, returns);
                }
            }
            _ => {}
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

/// A factor as a recipe writes it: `381/1_250`, `1_000`, `0.304_8`.
fn show_factor(e: &Expr) -> String {
    match &e.kind {
        ExprKind::Binary {
            op: BinOp::Div(_),
            lhs,
            rhs,
        } => format!("{}/{}", show(lhs), show(rhs)),
        _ => show(e),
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
            // The left side of `+` or `-` that is itself `+` or `-`: a
            // chain of the two reads left to right (LN-1655).
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub,
                ..
            } if matches!(parent, Some(BinOp::Add | BinOp::Sub)) => show(x),
            // `(a / b).round_toward_zero()` is already grouped.
            ExprKind::Binary {
                op: BinOp::Div(r), ..
            } if *r != Rounding::Exact => show(x),
            ExprKind::Binary { .. } => format!("({})", show(x)),
            _ => show(x),
        }
    };
    let list = |v: &[Expr]| v.iter().map(show).collect::<Vec<_>>().join(", ");
    let indices = |v: &[Expr]| {
        if let Some(named) = crate::dims::show_named(v.iter().map(|i| (i, None)).collect()) {
            return named;
        }
        v.iter()
            .map(|i| format!("[{}]", show(i)))
            .collect::<String>()
    };
    // A chain of one operator (`a + b + c`) is written in a loop (LN-758).
    if let ExprKind::Binary { op, .. } = &e.kind {
        let (base, nodes) = e.chain();
        if op.is_associative() && nodes.len() > 1 {
            let mut out = operand(base, Some(*op));
            for n in nodes {
                if let ExprKind::Binary { rhs, .. } = &n.kind {
                    out.push_str(&format!(" {} {}", op.symbol(), operand(rhs, None)));
                }
            }
            return out;
        }
    }
    match &e.kind {
        ExprKind::Int(s) | ExprKind::Decimal(s) => s.written(false),
        ExprKind::Float { digits, .. } => digits.written(true),
        ExprKind::Stop { .. } => "stop".into(),
        ExprKind::Convert { value, .. } | ExprKind::RangeCheck { value, .. } => show(value),
        ExprKind::Bits(v) => crate::lexer::show_hex(*v),
        ExprKind::Bool(b) => b.to_string(),
        ExprKind::Str(s) => format!("{s:?}"),
        ExprKind::Holes { parts, .. } => {
            let mut out = String::from("\"");
            for p in parts {
                match p {
                    HolePart::Text(t) => {
                        let quoted = format!("{t:?}");
                        let inner = &quoted[1..quoted.len() - 1];
                        out.push_str(&inner.replace('{', "{{").replace('}', "}}"));
                    }
                    HolePart::Value(v) | HolePart::Fixed(v, _) => {
                        out.push_str(&format!("{{{}}}", show(v)))
                    }
                    HolePart::Formatted(v, f) => {
                        out.push_str(&format!("{{{}:{}}}", show(v), f.name.text))
                    }
                }
            }
            out.push('"');
            out
        }
        ExprKind::Null => "null".into(),
        ExprKind::Name(n) => n.text.clone(),
        ExprKind::Index { base, indices: ix } => format!("{}{}", base.text, indices(ix)),
        ExprKind::Element { base, indices: ix } => format!("{}{}", show(base), indices(ix)),
        ExprKind::Call { callee, args } => format!("{}({})", callee.text, list(args)),
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        } => match receiver.kind {
            ExprKind::Binary { .. } | ExprKind::Unary { .. } => {
                format!("({}).{}({})", show(receiver), method.text, list(args))
            }
            _ => format!("{}.{}({})", show(receiver), method.text, list(args)),
        },
        ExprKind::Restarts(n) => format!("{}.restarts()", n.text),
        ExprKind::DimLength { base, name, .. } => format!("{}.{name}.capacity()", show(base)),
        // One bracket per dimension, in the array's order (LN-2600).
        ExprKind::Transposed {
            base,
            order,
            names,
            from,
        } => {
            let mut pairs: Vec<(usize, String)> = from
                .iter()
                .zip(names)
                .enumerate()
                .map(|(k, (f, t))| {
                    let at = order.get(k).copied().unwrap_or(k);
                    (at, format!("[{} is {}]", f.text, t.text))
                })
                .collect();
            pairs.sort_by_key(|(at, _)| *at);
            let brackets: String = pairs.into_iter().map(|(_, b)| b).collect();
            format!("{}{brackets}", show(base))
        }
        ExprKind::Length { base, used } => {
            format!(
                "{}.{}",
                show(base),
                if *used { "used()" } else { "capacity()" }
            )
        }
        ExprKind::Unary { op, operand: x } => match op {
            UnOp::Neg => format!("-{}", operand(x, None)),
            UnOp::Not => format!("not {}", operand(x, None)),
        },
        // A division and the rounding written after it (R104).
        ExprKind::Binary {
            op: BinOp::Div(r),
            lhs,
            rhs,
        } if *r != Rounding::Exact => format!(
            "({} / {}).{}()",
            operand(lhs, None),
            operand(rhs, None),
            r.method()
        ),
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
        ExprKind::First => "first".into(),
        ExprKind::Last { .. } => "last".into(),
        ExprKind::Named { base, parts } => {
            let parts: Vec<String> = parts.iter().map(crate::dims::show_part).collect();
            format!("{}{}", show(base), crate::dims::one_each(&parts))
        }
        ExprKind::View {
            base,
            start,
            length,
            rest,
        } => {
            // A view of an array whose dimensions are named (R56) shows
            // as written: one bracket, every dimension named.
            let (array, rows): (String, Vec<&Expr>) = match &base.kind {
                ExprKind::Index { base, indices } => (base.text.clone(), indices.iter().collect()),
                ExprKind::Element { base, indices } => (show(base), indices.iter().collect()),
                _ => (show(base), Vec::new()),
            };
            let mut brackets: Vec<(&Expr, Option<Option<&Expr>>)> =
                rows.into_iter().map(|i| (i, None)).collect();
            brackets.push((start, Some(length.as_deref())));
            for part in rest {
                brackets.push((&part.start, part.length.as_ref().map(|l| l.as_ref())));
            }
            if let Some(named) = crate::dims::show_named(brackets) {
                return format!("{array}{named}");
            }
            let range = |start: &Expr, length: Option<&Expr>| {
                format!(
                    "[{} .. {}]",
                    show(start),
                    crate::view_ends::end_text(start, length)
                )
            };
            let mut out = format!("{}{}", show(base), range(start, length.as_deref()));
            for part in rest {
                match &part.length {
                    None => out.push_str(&format!("[{}]", show(&part.start))),
                    Some(l) => out.push_str(&range(&part.start, l.as_ref())),
                }
            }
            out
        }
    }
}
