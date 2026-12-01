//! Named formats in text holes (LN-237, LN-484, LN-660): a bakery's
//! `format money { places: 2, rounding: nearest_even, }`, named in a hole
//! as `{total__dollars_f:money}`.
//!
//! - **Finding a format.** `resolve` finds each hole's format among the
//!   formats of the bakery of the file's own project (LN-526): the root
//!   bakery for the program and its `local` modules, a dependency's own
//!   bakery for that dependency's modules. A name no bakery format has is
//!   L0340. The checker (`check.rs`) then checks the format against the
//!   value's kind (L0341, L0342), and the unit checker (`units.rs`) a
//!   format's `unit` against the value's (L0343), and works out the
//!   conversion.
//! - **Showing a value** is two steps, the same on every engine. First the
//!   value's exact digits, its *raw* text: `-` if it is negative, the
//!   digits before the point in its base, and, for a float or a converted
//!   whole number, `.` and the digits after it. A float's raw text is its
//!   exact binary64 value (`floats::show`), every digit; a converted whole
//!   number's is the quotient's digits, `places + 1` digits after the
//!   point, and a final `1` if anything is left over (a sticky digit: it
//!   keeps "exactly half" apart from "more than half"). Then `apply` lays
//!   the raw text out as the format says: rounds it to `places` by the
//!   named method on the decimal digits themselves (so the result is
//!   exactly and correctly rounded, with no binary arithmetic and no
//!   platform `printf`), fills with zeros to `digits`, groups, signs, and
//!   pads to `width`. The VM calls `show`; native code runs the same steps
//!   in its runtime (`native/format_runtime.rs`), from the 16 bytes of
//!   `Spec::bytes`.
//!
//! Fixed point (`_q`, LN-108) is a whole number of its resolution, so it
//! takes the converted path: its raw text is `raw_ratio` of its stored
//! value and its resolution, and `places` and `rounding` mean the same.
//!
//! How others do it: C's `printf("%.2f")` and Python's `format(x, ".2f")`
//! round a float correctly to nearest with ties to even, from its exact
//! value, but name no other method and depend on the C library (glibc's is
//! exact; old Microsoft ones were not). Rust's `format!("{:.2}")` is exact,
//! ties to even. Java's `DecimalFormat` names the method
//! (`RoundingMode.HALF_EVEN`, the default), with a pattern (`#,##0.00`).
//! Ada's `Put (X, Fore => 5, Aft => 2, Exp => 0)` names the widths but not
//! the rounding. Lane names both, in one place, and requires the rounding
//! wherever digits are cut.

use crate::ast::*;
use crate::bakery::{Align, Format, Rounding, Sign};
use crate::diag::Diagnostic;
use crate::value::Value;
use crate::walk::{self, VisitMut};

/// A format as the engines need it: the bakery's keys, and for a whole
/// number its conversion to the format's unit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// The format's name, for `lane ir`.
    pub name: String,
    pub base: u32,
    pub places: Option<u32>,
    pub rounding: Option<Rounding>,
    pub grouped: bool,
    /// What goes between groups (LN-961).
    pub separator: u8,
    pub sign_always: bool,
    pub width: u32,
    pub align: Option<Align>,
    pub digits: u32,
    /// `(value * num + add) / den`, exactly (`units.rs`), when the format
    /// names a unit.
    pub convert: Option<(i64, i64, i64)>,
}

impl Plan {
    pub fn new(f: &Format, convert: Option<(i64, i64, i64)>) -> Plan {
        Plan {
            name: f.name.value.clone(),
            base: f.base.unwrap_or(10),
            places: f.places,
            rounding: f.rounding,
            grouped: f.grouped,
            separator: f.separator,
            sign_always: f.sign == Sign::Always,
            width: f.width.unwrap_or(0),
            align: f.align,
            digits: f.digits,
            convert,
        }
    }

    /// The layout for a value of kind `kind`.
    pub fn spec(&self, kind: Shown) -> Spec {
        let left = match self.align {
            Some(a) => a == Align::Left,
            None => kind == Shown::Text,
        };
        let width = self.width.min(u32::from(u16::MAX)) as u16;
        if kind == Shown::Text {
            return Spec {
                text: true,
                places: None,
                rounding: 0,
                group: 0,
                separator: b'_',
                fraction_group: false,
                sign_always: false,
                left,
                digits: 1,
                width,
            };
        }
        let places = match kind {
            // A converted whole number is rounded to its places (none: 0).
            Shown::Whole if self.convert.is_some() => Some(self.places.unwrap_or(0)),
            Shown::Whole => None,
            _ => self.places,
        };
        let group = match (self.grouped, self.base) {
            (false, _) => 0,
            (true, 2 | 16) => 4,
            (true, _) => 3,
        };
        Spec {
            text: false,
            places: places.map(|p| p as u8),
            rounding: rounding_code(self.rounding.unwrap_or(Rounding::TowardZero)),
            group,
            separator: self.separator,
            // R105 groups the places by threes too; another separator
            // groups only the whole digits, as reports write them.
            fraction_group: group == 3 && self.separator == b'_',
            sign_always: self.sign_always,
            left,
            digits: self.digits.min(u32::from(u16::MAX)) as u16,
            width,
        }
    }
}

/// The kinds a format shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shown {
    Whole,
    Float,
    /// A character or text: only `width` and `align` apply.
    Text,
}

/// How `apply` lays out raw text: what native code reads from 16 bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spec {
    /// Copy the raw text as it is (a character or text), then pad.
    pub text: bool,
    /// Round to this many digits after the point; `None` keeps them all.
    pub places: Option<u8>,
    /// `rounding_code`.
    pub rounding: u8,
    /// Digits in a group (3 or 4), or 0 for none.
    pub group: u8,
    /// The character between groups (LN-961): `_` by default.
    pub separator: u8,
    /// Whether the places are grouped by threes from the point: only
    /// with `_` (R105).
    pub fraction_group: bool,
    pub sign_always: bool,
    /// Pad on the right (the value on the left).
    pub left: bool,
    pub digits: u16,
    pub width: u16,
}

/// `Spec::places` when every digit is kept.
pub const ALL_PLACES: u8 = 0xFF;

impl Spec {
    /// The 16 bytes native code reads: mode, places (or `ALL_PLACES`),
    /// rounding, group, sign, align, then digits and width as 16-bit
    /// little-endian numbers, the separator, the places' group (3 or 0),
    /// then zeros.
    pub fn bytes(&self) -> [u8; 16] {
        let mut b = [0u8; 16];
        b[0] = u8::from(self.text);
        b[1] = self.places.unwrap_or(ALL_PLACES);
        b[2] = self.rounding;
        b[3] = self.group;
        b[4] = u8::from(self.sign_always);
        b[5] = u8::from(self.left);
        b[6..8].copy_from_slice(&self.digits.to_le_bytes());
        b[8..10].copy_from_slice(&self.width.to_le_bytes());
        b[10] = self.separator;
        b[11] = if self.fraction_group { 3 } else { 0 };
        b
    }
}

/// R25's methods as `Spec::rounding` numbers them.
pub fn rounding_code(r: Rounding) -> u8 {
    match r {
        Rounding::TowardNegative => 0,
        Rounding::TowardPositive => 1,
        Rounding::TowardZero => 2,
        Rounding::AwayFromZero => 3,
        Rounding::NearestEven => 4,
    }
}

/// A whole number's digits in `base` (2, 8, 10, or 16, lower-case hex),
/// with `-` if it is negative: -255 in hex is `-ff`, as in Python (C and
/// Rust show the two's complement bits, which is a bit pattern's job).
pub fn radix(n: i64, base: u32) -> Vec<u8> {
    let mut m = n.unsigned_abs();
    let b = u64::from(base);
    let mut digits = Vec::new();
    loop {
        let d = (m % b) as u8;
        digits.push(if d < 10 { b'0' + d } else { b'a' + d - 10 });
        m /= b;
        if m == 0 {
            break;
        }
    }
    if n < 0 {
        digits.push(b'-');
    }
    digits.reverse();
    digits
}

/// The raw text of `(n * num + add) / den` (a whole number converted to
/// another unit, or a fixed-point value of resolution `num / den`): its
/// sign, its whole digits, `.`, `places + 1` digits after the point, and a
/// sticky `1` if anything is left over. `num`, `add`, and `den` are what
/// `units.rs` gives a conversion (`den` positive), so the product fits in
/// 128 bits.
pub fn raw_ratio(n: i64, num: i64, add: i64, den: i64, places: u32) -> Vec<u8> {
    let t = i128::from(n) * i128::from(num) + i128::from(add);
    let m = t.unsigned_abs();
    let d = den.unsigned_abs() as u128;
    let mut out = Vec::new();
    if t < 0 {
        out.push(b'-');
    }
    out.extend_from_slice((m / d).to_string().as_bytes());
    out.push(b'.');
    let mut r = m % d;
    for _ in 0..=places {
        r *= 10;
        out.push(b'0' + (r / d) as u8);
        r %= d;
    }
    if r != 0 {
        out.push(b'1');
    }
    out
}

/// A whole number's raw text, as `plan` shows it.
pub fn raw_whole(n: i64, plan: &Plan) -> Vec<u8> {
    match plan.convert {
        Some((num, add, den)) => raw_ratio(n, num, add, den, plan.places.unwrap_or(0)),
        None => radix(n, plan.base),
    }
}

/// Lay out raw text (`-`, digits, and `.` and digits) as `spec` says:
/// round, fill with zeros, group, sign, pad. A value that rounds to zero
/// shows no `-`.
pub fn apply(raw: &[u8], spec: &Spec) -> Vec<u8> {
    let body = if spec.text {
        raw.to_vec()
    } else {
        number(raw, spec)
    };
    let width = usize::from(spec.width);
    if body.len() >= width {
        return body;
    }
    let pad = vec![b' '; width - body.len()];
    if spec.left {
        [body, pad].concat()
    } else {
        [pad, body].concat()
    }
}

/// The number part of `apply`.
fn number(raw: &[u8], spec: &Spec) -> Vec<u8> {
    let (mut negative, raw) = match raw.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, raw),
    };
    let (whole, fraction, point) = match raw.iter().position(|&c| c == b'.') {
        Some(p) => (&raw[..p], &raw[p + 1..], true),
        None => (raw, &raw[raw.len()..], false),
    };
    // The kept digits, whole then fraction, with room for a carry.
    let mut kept: Vec<u8> = whole.to_vec();
    let (n_fraction, point) = match spec.places {
        None => {
            kept.extend_from_slice(fraction);
            (fraction.len(), point)
        }
        Some(k) => {
            let k = usize::from(k);
            for j in 0..k {
                kept.push(fraction.get(j).copied().unwrap_or(b'0'));
            }
            if fraction.len() > k {
                let next = fraction[k] - b'0';
                let rest = fraction[k + 1..].iter().any(|&c| c != b'0');
                let last_odd = kept.last().is_some_and(|&c| (c - b'0') % 2 == 1);
                let beyond = next > 0 || rest;
                let up = match spec.rounding {
                    0 => negative && beyond,
                    1 => !negative && beyond,
                    2 => false,
                    3 => beyond,
                    _ => next > 5 || (next == 5 && (rest || last_odd)),
                };
                if up {
                    carry(&mut kept);
                }
            }
            (k, k > 0)
        }
    };
    if kept.iter().all(|&c| c == b'0') {
        negative = false;
    }
    let n_whole = kept.len() - n_fraction;
    let mut out = Vec::with_capacity(kept.len() + 8);
    if negative {
        out.push(b'-');
    } else if spec.sign_always {
        out.push(b'+');
    }
    // The whole digits, filled with zeros to `digits`, grouped from the
    // right: only a number of five or more digits is grouped, where R105
    // groups a literal from four (LN-1430).
    let fill = usize::from(spec.digits).saturating_sub(n_whole);
    let shown_whole = n_whole + fill;
    let group = usize::from(spec.group);
    let whole_digits = std::iter::repeat_n(b'0', fill).chain(kept[..n_whole].iter().copied());
    for (k, c) in whole_digits.enumerate() {
        if group > 0 && shown_whole > 4 && k > 0 && (shown_whole - k).is_multiple_of(group) {
            out.push(spec.separator);
        }
        out.push(c);
    }
    if point {
        out.push(b'.');
        // A fraction's digits group by threes from the point (R105),
        // with `_` only.
        let grouped = spec.fraction_group && n_fraction > 4;
        for (k, &c) in kept[n_whole..].iter().enumerate() {
            if grouped && k > 0 && k.is_multiple_of(3) {
                out.push(spec.separator);
            }
            out.push(c);
        }
    }
    out
}

/// Add one to the last of `digits`, carrying; a carry out of the first
/// adds a digit in front.
fn carry(digits: &mut Vec<u8>) {
    for d in digits.iter_mut().rev() {
        if *d == b'9' {
            *d = b'0';
        } else {
            *d += 1;
            return;
        }
    }
    digits.insert(0, b'1');
}

/// A value shown in a hole with `plan` (the VM's semantics, which native
/// code follows).
pub fn show(v: &Value, plan: &Plan) -> Vec<u8> {
    match v {
        Value::Int(n) => apply(&raw_whole(*n, plan), &plan.spec(Shown::Whole)),
        Value::Float(x) => apply(crate::floats::show(*x).as_bytes(), &plan.spec(Shown::Float)),
        // Every binary32 value is a binary64 value (LN-620).
        Value::Float32(x) => apply(
            crate::floats::show(f64::from(*x)).as_bytes(),
            &plan.spec(Shown::Float),
        ),
        Value::Char(c) => apply(&[*c], &plan.spec(Shown::Text)),
        Value::Array(items) => {
            let mut text: Vec<u8> = items
                .iter()
                .map(|v| match v {
                    Value::Char(c) => *c,
                    _ => b' ',
                })
                .collect();
            // Text without its padding (R21).
            while text.last() == Some(&b' ') {
                text.pop();
            }
            apply(&text, &plan.spec(Shown::Text))
        }
        other => apply(other.display().as_bytes(), &plan.spec(Shown::Text)),
    }
}

/// The longest text a format gives a whole number whose plain decimal
/// form is at most `plain` characters (its sign included) and whose size
/// is at most `bound` if known, for a literal's length (`sizes.rs`). A
/// converted one counts the digits of `bound` converted (and one more, for
/// a carry), or 39 (a 128-bit quotient) when its bound or its conversion
/// isn't known (LN-964).
pub fn whole_len(
    f: &Format,
    plain: usize,
    bound: Option<i128>,
    convert: Option<(i64, i64, i64)>,
) -> usize {
    let digits = match (f.unit.is_some(), f.base.unwrap_or(10)) {
        (true, _) => match (bound, convert) {
            (Some(b), Some((num, add, den))) => b
                .checked_mul(i128::from(num))
                .and_then(|p| p.checked_add(i128::from(add).abs()))
                .map_or(39, |p| (p / i128::from(den.max(1)) + 1).to_string().len()),
            _ => 39,
        },
        (false, 10) => plain.max(1),
        (false, 16) => 16,
        (false, 8) => 22,
        (false, _) => 64,
    };
    let places = if f.unit.is_some() {
        f.places.unwrap_or(0) as usize
    } else {
        0
    };
    number_len(f, digits, places, f.base.unwrap_or(10))
}

/// The longest text a format gives a float: at most 309 whole digits, and
/// `places` after the point, or every digit (1074 at most) without them.
pub fn float_len(f: &Format) -> usize {
    let places = f.places.map_or(1074, |p| p as usize);
    number_len(f, 309, places, 10)
}

/// The longest text a format gives text or a character of at most `n`.
pub fn text_len(f: &Format, n: usize) -> usize {
    n.max(f.width.unwrap_or(0) as usize)
}

fn number_len(f: &Format, whole: usize, places: usize, base: u32) -> usize {
    let whole = whole.max(f.digits as usize);
    let group = match (f.grouped, base) {
        (false, _) => 0,
        (true, 2 | 16) => 4,
        (true, _) => 3,
    };
    let mut n = 1 + whole;
    if group > 0 && whole > 4 {
        n += (whole - 1) / group;
    }
    if places > 0 {
        n += 1 + places;
        if group == 3 && f.separator == b'_' && places > 4 {
            n += (places - 1) / 3;
        }
    }
    n.max(f.width.unwrap_or(0) as usize)
}

/// Find each hole's format among `formats`, the bakery formats of the
/// file's own project (LN-526); L0340 for a name none has.
pub fn resolve(program: &mut Program, formats: &[Format]) -> Vec<Diagnostic> {
    // A format's conversion, worked out now from the recipes so that a
    // literal's length counts the converted number (`units.rs` checks it).
    let scales = formats
        .iter()
        .any(|f| f.unit.is_some())
        .then(|| crate::units::Scales::new(program));
    let mut r = Resolver {
        formats,
        scales,
        diags: Vec::new(),
    };
    walk::walk_items(&mut r, &mut program.items);
    r.diags
}

struct Resolver<'a> {
    formats: &'a [Format],
    scales: Option<crate::units::Scales>,
    diags: Vec<Diagnostic>,
}

impl Resolver<'_> {
    /// A whole number's conversion to `f`'s unit, if both units are known.
    fn conversion(&self, value: &Expr, f: &Format) -> Option<(i64, i64, i64)> {
        let to = &f.unit.as_ref()?.value;
        let norm = match &value.kind {
            ExprKind::Name(n) => &n.norm,
            ExprKind::Field { field, .. } => &field.norm,
            _ => return None,
        };
        let unit = crate::names::unit(norm)?;
        if crate::names::letter(unit) != Some('i') {
            return None;
        }
        let from = crate::names::number_unit(unit)?;
        self.scales
            .as_ref()?
            .conversion(from, &to.to_ascii_lowercase())
    }
}

impl VisitMut for Resolver<'_> {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        let ExprKind::Holes { parts, .. } = &mut e.kind else {
            return;
        };
        for p in parts {
            let HolePart::Formatted(value, hf) = p else {
                continue;
            };
            if hf.format.is_some() {
                continue;
            }
            let name = &hf.name;
            match self.formats.iter().find(|f| f.name.value == name.text) {
                Some(f) => {
                    hf.convert = self.conversion(value, f);
                    hf.format = Some(f.clone());
                }
                None => self.diags.push(missing(name, self.formats)),
            }
        }
    }
}

/// L0340: no bakery format named `name`.
fn missing(name: &Name, formats: &[Format]) -> Diagnostic {
    let near = formats
        .iter()
        .map(|f| f.name.value.as_str())
        .filter(|f| f.eq_ignore_ascii_case(&name.text) || edit_distance(f, &name.text) <= 2)
        .min_by_key(|f| edit_distance(f, &name.text));
    let help = match (near, formats.is_empty()) {
        (Some(n), _) => format!("did you mean `{n}`?"),
        (None, true) => format!(
            "formats are declared in the project's `lane.bakery` (LN-237): add `format {} {{` with its keys, one per line (`places: 2,`), then `}}`; `lane explain L0340` lists the keys",
            name.text
        ),
        (None, false) => {
            let all: Vec<String> = formats
                .iter()
                .map(|f| format!("`{}`", f.name.value))
                .collect();
            format!(
                "this project's bakery declares {}; a dependency's formats are its own (LN-526)",
                all.join(", ")
            )
        }
    };
    Diagnostic::error(
        "L0340",
        name.span,
        format!(
            "there is no format `{}` in this project's bakery",
            name.text
        ),
    )
    .with_help(help)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(places: Option<u8>, rounding: Rounding) -> Spec {
        Spec {
            text: false,
            places,
            rounding: rounding_code(rounding),
            group: 0,
            separator: b'_',
            fraction_group: false,
            sign_always: false,
            left: false,
            digits: 1,
            width: 0,
        }
    }

    fn shown(raw: &str, places: u8, r: Rounding) -> String {
        String::from_utf8(apply(raw.as_bytes(), &spec(Some(places), r))).unwrap()
    }

    fn float(x: f64, places: u8, r: Rounding) -> String {
        shown(&crate::floats::show(x), places, r)
    }

    use Rounding::*;

    #[test]
    fn the_five_methods_on_halves_and_near_halves() {
        // R25's table: -2.5 becomes -3, -2, -2, -3, -2.
        let methods = [
            TowardNegative,
            TowardPositive,
            TowardZero,
            AwayFromZero,
            NearestEven,
        ];
        let cases: &[(&str, [&str; 5])] = &[
            ("-2.5", ["-3", "-2", "-2", "-3", "-2"]),
            ("2.5", ["2", "3", "2", "3", "2"]),
            ("3.5", ["3", "4", "3", "4", "4"]),
            ("-3.5", ["-4", "-3", "-3", "-4", "-4"]),
            ("2.4999", ["2", "3", "2", "3", "2"]),
            ("2.5001", ["2", "3", "2", "3", "3"]),
            ("-0.4", ["-1", "0", "0", "-1", "0"]),
            ("0.0", ["0", "0", "0", "0", "0"]),
            ("9.5", ["9", "10", "9", "10", "10"]),
        ];
        for (raw, want) in cases {
            for (m, w) in methods.iter().zip(want) {
                assert_eq!(shown(raw, 0, *m), *w, "{raw} {m:?}");
            }
        }
    }

    #[test]
    fn floats_round_from_their_exact_value() {
        // 0.125 is exact in binary: a true half.
        assert_eq!(float(0.125, 2, NearestEven), "0.12");
        assert_eq!(float(0.375, 2, NearestEven), "0.38");
        assert_eq!(float(0.125, 2, AwayFromZero), "0.13");
        // 2.675 is 2.67499999999999982236431605997495353221893310546875:
        // below the half, so 2.67 even though it reads as a half.
        assert_eq!(float(2.675, 2, NearestEven), "2.67");
        assert_eq!(float(2.675, 2, AwayFromZero), "2.68");
        // 1.005 is just below too; 0.1 just above 0.1.
        assert_eq!(float(1.005, 2, NearestEven), "1.00");
        assert_eq!(float(0.1, 1, TowardPositive), "0.2");
        assert_eq!(float(0.1, 1, TowardZero), "0.1");
        assert_eq!(float(0.1, 18, NearestEven), "0.100000000000000006");
        // Carries through every digit.
        assert_eq!(float(9.999, 2, NearestEven), "10.00");
        assert_eq!(float(-9.999, 2, TowardNegative), "-10.00");
        assert_eq!(float(-9.999, 2, TowardPositive), "-9.99");
        // A value that rounds to zero has no sign.
        assert_eq!(float(-0.001, 2, NearestEven), "0.00");
        assert_eq!(float(-0.001, 2, TowardNegative), "-0.01");
        assert_eq!(float(-0.0, 1, NearestEven), "0.0");
        // Big and tiny exponents.
        assert_eq!(float(1e300, 1, NearestEven), format!("{:.1}", 1e300));
        assert_eq!(float(f64::MAX, 0, NearestEven).len(), 309);
        assert_eq!(float(f64::MAX, 3, NearestEven), format!("{:.3}", f64::MAX));
        assert_eq!(float(5e-324, 18, AwayFromZero), "0.000000000000000001");
        assert_eq!(float(5e-324, 18, NearestEven), "0.000000000000000000");
        assert_eq!(float(1.5e-18, 18, NearestEven), format!("{:.18}", 1.5e-18));
        assert_eq!(float(2.5e-18, 18, NearestEven), format!("{:.18}", 2.5e-18));
        // Halves exact in binary, to nearest even both ways.
        assert_eq!(float(0.5, 0, NearestEven), "0");
        assert_eq!(float(1.5, 0, NearestEven), "2");
        assert_eq!(float(2.5, 0, NearestEven), "2");
        assert_eq!(float(-2.5, 0, NearestEven), "-2");
        assert_eq!(
            float(1e22 + 0.0, 2, NearestEven),
            "10000000000000000000000.00"
        );
        // Below 2^52 a half is exact: 2^51 + 0.5 and 2^51 + 1.5.
        assert_eq!(
            float(2251799813685248.5, 0, NearestEven),
            "2251799813685248"
        );
        assert_eq!(
            float(2251799813685249.5, 0, NearestEven),
            "2251799813685250"
        );
        assert_eq!(
            float(2251799813685248.5, 0, AwayFromZero),
            "2251799813685249"
        );
    }

    #[test]
    fn floats_agree_with_rust_to_nearest_even() {
        // Rust's `{:.N}` is exact with ties to even, as `nearest_even` is.
        let mut x: f64 = 0.000_123_456_789;
        for k in 0..400 {
            for places in [0u8, 1, 2, 3, 7, 12, 18] {
                let want = format!("{:.*}", places as usize, x);
                let want = want.trim_start_matches('-').to_string();
                let got = float(x, places, NearestEven);
                let got = got.trim_start_matches('-').to_string();
                assert_eq!(got, want, "{x} at {places}");
            }
            x = -(x * 1.731 + (k as f64) * 0.37);
        }
    }

    #[test]
    fn whole_numbers_in_each_base() {
        assert_eq!(radix(255, 16), b"ff");
        assert_eq!(radix(-255, 16), b"-ff");
        assert_eq!(radix(5, 2), b"101");
        assert_eq!(radix(8, 8), b"10");
        assert_eq!(radix(0, 2), b"0");
        assert_eq!(radix(i64::MIN, 10), b"-9223372036854775808");
        assert_eq!(radix(i64::MIN, 16), b"-8000000000000000");
    }

    #[test]
    fn conversions_keep_a_sticky_digit() {
        // 1234 cents in dollars, 2 places: exact.
        assert_eq!(raw_ratio(1234, 1, 0, 100, 2), b"12.340");
        // 255 metres in feet (1250/381): 836.6141...
        assert_eq!(raw_ratio(255, 1250, 0, 381, 0), b"836.61");
        // 5 halves: exactly .5, no sticky digit.
        assert_eq!(raw_ratio(5, 1, 0, 2, 0), b"2.5");
        assert_eq!(raw_ratio(-5, 1, 0, 2, 0), b"-2.5");
        // A reading: 0 degrees Celsius in Fahrenheit is 32.
        assert_eq!(raw_ratio(0, 9, 160, 5, 1), b"32.00");
        // Large values stay exact in 128 bits.
        assert_eq!(
            raw_ratio(i64::MAX, 1_000_000, 0, 1, 0),
            b"9223372036854775807000000.0"
        );
    }

    #[test]
    fn layout_fills_groups_signs_and_pads() {
        let mut s = spec(None, TowardZero);
        s.group = 3;
        s.fraction_group = true;
        let at = |raw: &str, s: &Spec| String::from_utf8(apply(raw.as_bytes(), s)).unwrap();
        assert_eq!(at("1234", &s), "1234");
        assert_eq!(at("12345", &s), "12_345");
        assert_eq!(at("-1234567", &s), "-1_234_567");
        assert_eq!(at("12345.678901", &s), "12_345.678_901");
        assert_eq!(at("1.2345", &s), "1.2345");
        s.digits = 6;
        assert_eq!(at("42", &s), "000_042");
        assert_eq!(at("-42", &s), "-000_042");
        // Another separator groups only the whole digits (LN-961).
        let mut c = spec(None, TowardZero);
        c.group = 3;
        c.separator = b',';
        assert_eq!(at("1234567", &c), "1,234,567");
        assert_eq!(at("-12345.678901", &c), "-12,345.678901");
        assert_eq!(at("1234", &c), "1234");
        c.separator = b' ';
        assert_eq!(at("1234567", &c), "1 234 567");
        s.group = 0;
        s.sign_always = true;
        assert_eq!(at("42", &s), "+000042");
        assert_eq!(at("0", &s), "+000000");
        s.digits = 1;
        s.width = 6;
        assert_eq!(at("42", &s), "   +42");
        s.left = true;
        assert_eq!(at("42", &s), "+42   ");
        s.width = 2;
        assert_eq!(at("1234", &s), "+1234");
        // Hex groups by fours.
        let mut h = spec(None, TowardZero);
        h.group = 4;
        h.digits = 8;
        assert_eq!(at("ff", &h), "0000_00ff");
        // Text: only the width.
        let t = Spec {
            text: true,
            places: None,
            rounding: 0,
            group: 0,
            separator: b'_',
            fraction_group: false,
            sign_always: false,
            left: true,
            digits: 1,
            width: 6,
        };
        assert_eq!(at("abc", &t), "abc   ");
        assert_eq!(at("-1.5", &t), "-1.5  ");
    }

    #[test]
    fn spec_bytes_are_fixed() {
        let mut s = spec(Some(2), NearestEven);
        s.width = 300;
        s.digits = 5;
        assert_eq!(
            s.bytes(),
            [0, 2, 4, 0, 0, 0, 5, 0, 44, 1, b'_', 0, 0, 0, 0, 0]
        );
        s.group = 3;
        s.separator = b',';
        assert_eq!(s.bytes()[10..12], [b',', 0]);
        s.separator = b'_';
        s.fraction_group = true;
        assert_eq!(s.bytes()[10..12], [b'_', 3]);
    }
}
