//! The operators on values: comparison, arithmetic, bit patterns, unit
//! conversions, and range checks, as the VM runs them. Their typing rules
//! (what each gives, and the type errors) are `types.rs`, checked against
//! these by its tests. Whole-number arithmetic itself is `semantics.rs`.

use crate::ast::{BinOp, Rounding};
use crate::span::Span;
use crate::value::{mask, rt, Value, R};

/// `a < b`, on whole numbers, characters, or members of an ordered choice.
/// Floats are compared only with
/// `compare` (R17).
pub(crate) fn less(a: &Value, b: &Value, span: Span) -> R<bool> {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => Ok(x < y),
        // A 128-bit whole number on either side (LN-1403).
        (
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
        ) => Ok(a.whole() < b.whole()),
        (Value::Char(x), Value::Char(y)) => Ok(x < y),
        // Members of an ordered choice, by position (LN-300).
        (Value::Choice { index: x, .. }, Value::Choice { index: y, .. }) => Ok(x < y),
        (Value::Float(_) | Value::Float32(_), _) | (_, Value::Float(_) | Value::Float32(_)) => {
            Err(fault(crate::types::float_order(), span))
        }
        _ => Err(rt(
            "L1010",
            span,
            format!("cannot order a {} and a {}", a.kind(), b.kind()),
        )),
    }
}

/// `a == b`: records field by field, arrays item by item (text of the
/// same length), bit patterns of the same width.
pub(crate) fn equal(a: &Value, b: &Value, span: Span) -> R<bool> {
    match (a, b) {
        // Inside records, a nullable field may be null on one side.
        (Value::Null, Value::Null) => Ok(true),
        (Value::Null, _) | (_, Value::Null) => Ok(false),
        (Value::Float(_) | Value::Float32(_), _) | (_, Value::Float(_) | Value::Float32(_)) => {
            Err(fault(crate::types::float_order(), span))
        }
        // A 64-bit and a 128-bit whole number (LN-1403).
        (
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
        ) => Ok(a.whole() == b.whole()),
        (Value::Record(x), Value::Record(y)) => {
            if x.info.name != y.info.name {
                return Err(rt(
                    "L1010",
                    span,
                    format!(
                        "cannot compare a `{}` record and a `{}` record",
                        x.info.name, y.info.name
                    ),
                ));
            }
            // Field by field (R79).
            for (p, q) in x.fields.iter().zip(&y.fields) {
                if !equal(p, q, span)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        // Text compares by its characters in use (LN-233): different
        // lengths are unequal, whatever the capacities.
        (Value::Array(x), Value::Array(y)) if x.is_text() && y.is_text() && x.len() != y.len() => {
            Ok(false)
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Err(rt(
                    "L1011",
                    span,
                    format!(
                        "cannot compare arrays of different lengths ({} and {})",
                        x.len(),
                        y.len()
                    ),
                )
                .with_help("an array compares only with one of its length; text compares with characters through a window as long as the text (LN-233)"));
            }
            for (p, q) in x.iter().zip(y.iter()) {
                if !equal(p, q, span)? {
                    return Ok(false);
                }
            }
            Ok(true)
        }
        (
            Value::Bits {
                value: x,
                width: wx,
            },
            Value::Bits {
                value: y,
                width: wy,
            },
        ) => {
            if *wx != 0 && *wy != 0 && wx != wy {
                return Err(rt(
                    "L1017",
                    span,
                    format!("cannot compare {wx}-bit and {wy}-bit patterns"),
                ));
            }
            Ok(x == y)
        }
        _ if std::mem::discriminant(a) == std::mem::discriminant(b) => Ok(a == b),
        _ => Err(rt(
            "L1010",
            span,
            format!("cannot compare a {} and a {}", a.kind(), b.kind()),
        )),
    }
}

/// A typing rule's fault, as the VM reports it.
fn fault(f: crate::types::Fault, span: Span) -> crate::diag::Diagnostic {
    let d = rt(f.code, span, f.message);
    match f.help {
        Some(h) => d.with_help(h),
        None => d,
    }
}

/// `compare(a, b)` (R20): the member of `compare_outcome` it gives, by
/// position: above, overlap, below. With no declared error band (R12),
/// overlap means equal.
pub(crate) fn compare(a: &Value, b: &Value, span: Span) -> R<u32> {
    match (a, b) {
        (
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
            Value::Int(_) | Value::Wide(_) | Value::Huge(_),
        ) => Ok(match a.whole().cmp(&b.whole()) {
            std::cmp::Ordering::Greater => 0,
            std::cmp::Ordering::Equal => 1,
            std::cmp::Ordering::Less => 2,
        }),
        (Value::Float(x), Value::Float(y)) => Ok(crate::floats::compare(*x, *y)),
        // Every binary32 value is a binary64 value (LN-620).
        (Value::Float32(x), Value::Float32(y)) => {
            Ok(crate::floats::compare(f64::from(*x), f64::from(*y)))
        }
        (Value::Float(_) | Value::Float32(_), Value::Float(_) | Value::Float32(_)) => {
            Err(fault(crate::types::widths(operand(a), operand(b)), span))
        }
        (Value::Int(_) | Value::Wide(_) | Value::Huge(_), Value::Float(_) | Value::Float32(_))
        | (Value::Float(_) | Value::Float32(_), Value::Int(_) | Value::Wide(_) | Value::Huge(_)) => {
            Err(fault(crate::types::mixed(operand(a), operand(b)), span))
        }
        _ => Err(rt(
            "L1010",
            span,
            format!(
                "`compare` needs two numbers, found a {} and a {}",
                a.kind(),
                b.kind()
            ),
        )),
    }
}

/// Operations on bit patterns (R63): per-bit logic, shifts and rotations
/// (`<<%`/`>>%`), and wrapping arithmetic (`+%`, `-%`, `*%`).
/// `a` of `wa` bits (not 0) shifted or rotated by `n` (not below 0),
/// defined for every amount (R63): shifting by the width or more gives 0
/// (every bit falls off); rotating by n is rotating by n mod width.
#[inline]
pub(crate) fn shifted(op: BinOp, a: u64, wa: u8, n: i64) -> u64 {
    let m = mask(wa);
    if n >= i64::from(wa) && matches!(op, BinOp::ShiftLeft | BinOp::ShiftRight) {
        return 0;
    }
    let n = (n % i64::from(wa)) as u32;
    match op {
        BinOp::ShiftLeft => (a << n) & m,
        BinOp::ShiftRight => a >> n,
        BinOp::RotateLeft if n == 0 => a,
        BinOp::RotateRight if n == 0 => a,
        BinOp::RotateLeft => ((a << n) | (a >> (u32::from(wa) - n))) & m,
        _ => ((a >> n) | (a << (u32::from(wa) - n))) & m,
    }
}

pub(crate) fn bits_op(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
    let Value::Bits {
        value: a,
        width: wa,
    } = l
    else {
        return Err(rt(
            "L1010",
            span,
            format!("`{}` needs bit patterns", op.symbol()),
        ));
    };
    if matches!(
        op,
        BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
    ) {
        let Value::Int(n) = r else {
            return Err(rt(
                "L1010",
                span,
                "a shift or rotation amount is a number of bits",
            ));
        };
        if wa == 0 {
            return Err(rt(
                "L1017",
                span,
                "store the literal in a `__bitsN` value before shifting it",
            ));
        }
        if n < 0 {
            return Err(rt("L1015", span, format!("shift amount {n} is negative")));
        }
        return Ok(Value::Bits {
            value: shifted(op, a, wa, n),
            width: wa,
        });
    }
    let Value::Bits {
        value: b,
        width: wb,
    } = r
    else {
        return Err(rt(
            "L1010",
            span,
            format!(
                "`{}` needs two bit patterns, found a {}",
                op.symbol(),
                r.kind()
            ),
        )
        .with_help("convert numbers with `to_bits32(n)`; write literals as `0x...`"));
    };
    let width = match (wa, wb) {
        (0, w) | (w, 0) => w,
        (x, y) if x == y => x,
        (x, y) => {
            return Err(rt(
                "L1017",
                span,
                format!("cannot combine {x}-bit and {y}-bit patterns"),
            ))
        }
    };
    if width == 0 {
        return Err(rt(
            "L1017",
            span,
            "store a literal in a `__bitsN` value first",
        ));
    }
    let m = mask(width);
    if a > m || b > m {
        return Err(rt(
            "L1017",
            span,
            format!("a literal does not fit in {width} bits"),
        ));
    }
    let value = match op {
        BinOp::And => a & b,
        BinOp::Or => a | b,
        BinOp::Xor => a ^ b,
        BinOp::WrapAdd => a.wrapping_add(b) & m,
        BinOp::WrapSub => a.wrapping_sub(b) & m,
        BinOp::WrapMul => a.wrapping_mul(b) & m,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => {
            return Err(rt(
                "L1010",
                span,
                format!("`{}` is not defined on bit patterns", op.symbol()),
            )
            .with_help("bit patterns wrap: use `+%`, `-%`, `*%`"))
        }
        _ => {
            return Err(rt(
                "L1010",
                span,
                format!("`{}` is not defined on bit patterns", op.symbol()),
            ))
        }
    };
    Ok(Value::Bits { value, width })
}

/// A range check (R22, R98): a whole number
/// stored into `dest`, whose range is `low..=high`, must lie in it
/// (L1020). `null` passes. A 128-bit whole number checked against a range
/// of 64 bits comes out as 64 bits, which it then fits (LN-1403).
#[inline]
pub(crate) fn range_check(
    v: Value,
    (low, high, den): (crate::semantics::Huge, crate::semantics::Huge, u64),
    dest: &str,
    span: Span,
) -> R<Value> {
    // The common case first: a 64-bit number inside its range.
    if let (Value::Int(n), Some(lo), Some(hi)) = (&v, low.to_i64(), high.to_i64()) {
        if (lo..=hi).contains(n) {
            return Ok(v);
        }
    }
    if let Some(n) = v.whole() {
        if n < low || n > high {
            // A fixed-point value and its bounds show as decimals (LN-108),
            // within 128 bits (LN-1573).
            let show = |k: crate::semantics::Huge| match k.to_i128() {
                Some(k) if den > 0 => crate::fixed::show(k, den),
                _ => k.to_string(),
            };
            return Err(rt(
                "L1020",
                span,
                format!(
                    "{} is outside the range {} to {} of {dest}",
                    show(n),
                    show(low),
                    show(high)
                ),
            ));
        }
        // Held in the narrowest form: one checked against a narrower
        // range comes out as wide as it (LN-1403, LN-1940).
        return Ok(v.narrowed());
    }
    Ok(v)
}

/// The operand a number is, for a typing rule's message.
fn operand(v: &Value) -> crate::types::Operand {
    match v {
        Value::Int(_) => crate::types::Operand::Whole,
        Value::Wide(_) => crate::types::Operand::Wide(crate::types::Width::W128),
        Value::Huge(_) => crate::types::Operand::Wide(crate::types::Width::MAX),
        Value::Float32(_) => crate::types::Operand::Float32,
        _ => crate::types::Operand::Float,
    }
}

/// A unit conversion (R25, R101):
/// `(v * num + add) / den`, computed exactly and rounded once in the
/// direction the program wrote (down, up, or nearest with ties to even).
/// `null` stays `null`. A float changes `width` first (LN-620): to
/// binary64 exactly, to binary32 rounded to nearest even (L1009 beyond its
/// largest); then it converts at its width.
#[allow(clippy::too_many_arguments)]
pub(crate) fn convert(
    v: Value,
    num: i64,
    add: i64,
    den: i64,
    rounding: Rounding,
    width: Option<crate::floats::Width>,
    from: &str,
    to: &str,
    span: Span,
) -> R<Value> {
    use crate::floats::Width;
    let fail = |f: crate::semantics::Fault| {
        rt(
            f.code(),
            span,
            format!("{} converting {from} to {to}", f.message()),
        )
    };
    let x = match v {
        Value::Int(x) => x,
        // Beyond 128 bits (LN-1940): exact inside, the result within the
        // widest; the VM's `HugeConvert` gives the width.
        Value::Huge(x) => {
            return crate::semantics::huge::convert(
                *x,
                num,
                add,
                den,
                rounding,
                crate::semantics::MAX_BITS,
            )
            .map(Value::of_whole)
            .map_err(fail)
        }
        // A 128-bit whole number (LN-1403): exact inside (LN-1574).
        Value::Wide(x) => {
            return crate::semantics::wide::convert(x, num, add, den, rounding)
                .map(Value::Wide)
                .map_err(fail)
        }
        Value::Null => return Ok(Value::Null),
        // A float: times the factor's nearest binary64 (LN-900), or
        // binary32's (LN-620).
        Value::Float(x) if width == Some(Width::B32) => {
            return crate::floats::narrow(x)
                .and_then(|x| crate::floats::convert32(x, num, add, den))
                .map(Value::Float32)
                .map_err(fail)
        }
        Value::Float32(x) if width != Some(Width::B64) => {
            return crate::floats::convert32(x, num, add, den)
                .map(Value::Float32)
                .map_err(fail)
        }
        Value::Float32(x) => {
            return crate::floats::convert(f64::from(x), num, add, den)
                .map(Value::Float)
                .map_err(fail)
        }
        Value::Float(x) => {
            return crate::floats::convert(x, num, add, den)
                .map(Value::Float)
                .map_err(fail)
        }
        v => {
            return Err(rt(
                "L1010",
                span,
                format!("only numbers convert, found a {}", v.kind()),
            ))
        }
    };
    crate::semantics::convert(x, num, add, den, rounding)
        .map(Value::Int)
        .map_err(fail)
}

/// A fixed-point product converted to where it is stored, one operation
/// (LN-1746): `(l * r * num + add) / den`, exact inside, rounded once
/// (`semantics::product_convert`); the result must fit 128 bits if `wide`
/// (the instruction's type), else 64. Values that aren't whole numbers
/// are refused as `*` refuses them.
pub(crate) fn product_convert(
    l: Value,
    r: Value,
    conversion: &crate::ir::Conversion,
    wide: bool,
    span: Span,
) -> R<Value> {
    let (num, add, den, rounding, from, to, _) = conversion;
    let whole = |v: &Value| match v {
        Value::Int(x) => Some(i128::from(*x)),
        Value::Wide(x) => Some(*x),
        _ => None,
    };
    let (Some(a), Some(b)) = (whole(&l), whole(&r)) else {
        let p = binary(BinOp::Mul, l, r, span)?;
        return convert(p, *num, *add, *den, *rounding, None, from, to, span);
    };
    let fail = |f: crate::semantics::Fault| {
        rt(
            f.code(),
            span,
            format!("{} converting {from} to {to}", f.message()),
        )
    };
    let v = crate::semantics::product_convert(a, b, *num, *add, *den, *rounding).map_err(fail)?;
    if wide {
        return Ok(Value::Wide(v));
    }
    crate::semantics::narrow(v).map(Value::Int).map_err(fail)
}

/// Every binary operator except the short-circuiting `and`/`or` on
/// conditions.
pub(crate) fn binary(op: BinOp, l: Value, r: Value, span: Span) -> R<Value> {
    let op = &op;
    if let Value::Bits { .. } = l {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return bits_op(*op, l, r, span);
        }
    }
    match &op {
        BinOp::Eq => Ok(Value::Bool(equal(&l, &r, span)?)),
        BinOp::Ne => Ok(Value::Bool(!equal(&l, &r, span)?)),
        BinOp::Lt => Ok(Value::Bool(less(&l, &r, span)?)),
        BinOp::Ge => Ok(Value::Bool(!less(&l, &r, span)?)),
        BinOp::Gt => Ok(Value::Bool(less(&r, &l, span)?)),
        BinOp::Le => Ok(Value::Bool(!less(&r, &l, span)?)),
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => {
            if let (Value::Float(a), Value::Float(b)) = (&l, &r) {
                return float_arithmetic(*op, *a, *b, span);
            }
            if let (Value::Float32(a), Value::Float32(b)) = (&l, &r) {
                return float32_arithmetic(*op, *a, *b, span);
            }
            if matches!(
                (&l, &r),
                (Value::Float(_), Value::Float32(_)) | (Value::Float32(_), Value::Float(_))
            ) {
                return Err(fault(crate::types::widths(operand(&l), operand(&r)), span));
            }
            if matches!(
                (&l, &r),
                (
                    Value::Int(_) | Value::Wide(_) | Value::Huge(_),
                    Value::Float(_) | Value::Float32(_)
                ) | (
                    Value::Float(_) | Value::Float32(_),
                    Value::Int(_) | Value::Wide(_) | Value::Huge(_)
                )
            ) {
                return Err(fault(crate::types::mixed(operand(&l), operand(&r)), span));
            }
            if let Some(v) = wider_arithmetic(*op, &l, &r, span) {
                return v;
            }
            let (Value::Int(a), Value::Int(b)) = (&l, &r) else {
                return Err(rt(
                    "L1010",
                    span,
                    format!(
                        "arithmetic needs numbers, found a {} and a {}",
                        l.kind(),
                        r.kind()
                    ),
                ));
            };
            // Whole-number division rounds as written after it (R104);
            // with no method, the checker proved it exact.
            arithmetic(*op, *a, *b, span)
        }
        BinOp::Rem | BinOp::Mod => {
            if let Some(v) = wider_arithmetic(*op, &l, &r, span) {
                return v;
            }
            let (Value::Int(a), Value::Int(b)) = (&l, &r) else {
                return Err(rt(
                    "L1010",
                    span,
                    format!("`{}` needs whole numbers", op.symbol()),
                ));
            };
            arithmetic(*op, *a, *b, span)
        }
        // `xor` of two flags (LN-144), as `types::binary` says.
        BinOp::Xor if matches!(l, Value::Bool(_)) => match r {
            Value::Bool(b) => Ok(Value::Bool(matches!(l, Value::Bool(a) if a != b))),
            _ => Err(rt(
                "L1010",
                span,
                format!("expected a condition, found a {}", r.kind()),
            )),
        },
        BinOp::Xor
        | BinOp::ShiftLeft
        | BinOp::ShiftRight
        | BinOp::RotateLeft
        | BinOp::RotateRight
        | BinOp::WrapAdd
        | BinOp::WrapSub
        | BinOp::WrapMul => Err(rt(
            "L1010",
            span,
            format!("`{}` needs bit patterns, found a {}", op.symbol(), l.kind()),
        )
        .with_help("bit operations work on `__bits8/16/32/64` values")),
        BinOp::And | BinOp::Or => unreachable!(),
    }
}

/// A whole-number operator on two whole numbers, by the one definition of
/// arithmetic every engine shares (`semantics`, LN-350).
pub(crate) fn arithmetic(op: BinOp, a: i64, b: i64, span: Span) -> R<Value> {
    match crate::semantics::binary(op, a, b) {
        Some(Ok(v)) => Ok(Value::Int(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not whole-number arithmetic", op.symbol()),
        )),
    }
}

/// Is either whole number a 128-bit one (LN-1403)? Then the operation is
/// done in 128 bits; with one beyond 128 bits, in the widest (LN-1940).
/// `None` if both are 64-bit numbers (or aren't whole numbers).
fn wider_arithmetic(op: BinOp, l: &Value, r: &Value, span: Span) -> Option<R<Value>> {
    if matches!(l, Value::Huge(_)) || matches!(r, Value::Huge(_)) {
        let (a, b) = (l.whole()?, r.whole()?);
        return Some(huge_arithmetic(op, a, b, crate::semantics::MAX_BITS, span));
    }
    if matches!(l, Value::Wide(_)) || matches!(r, Value::Wide(_)) {
        let (a, b) = (l.wide()?, r.wide()?);
        return Some(wide_arithmetic(op, a, b, span));
    }
    None
}

/// A whole-number operator in `bits` bits, beyond 128 (`semantics::huge`,
/// LN-1940): the result in the narrowest form that holds it.
pub(crate) fn huge_arithmetic(
    op: BinOp,
    a: crate::semantics::Huge,
    b: crate::semantics::Huge,
    bits: u32,
    span: Span,
) -> R<Value> {
    match crate::semantics::huge::binary(op, a, b, bits) {
        Some(Ok(v)) => Ok(Value::of_whole(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not whole-number arithmetic", op.symbol()),
        )),
    }
}

/// `-a` in `bits` bits, beyond 128 (LN-1940).
pub(crate) fn negate_huge(a: crate::semantics::Huge, bits: u32, span: Span) -> R<Value> {
    crate::semantics::huge::negate(a, bits)
        .map(Value::of_whole)
        .map_err(|f| rt(f.code(), span, f.message()))
}

/// A whole-number operator in 128 bits (`semantics::wide`, LN-1403).
pub(crate) fn wide_arithmetic(op: BinOp, a: i128, b: i128, span: Span) -> R<Value> {
    match crate::semantics::wide::binary(op, a, b) {
        Some(Ok(v)) => Ok(Value::Wide(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not whole-number arithmetic", op.symbol()),
        )),
    }
}

/// `-a` on a 128-bit whole number (LN-1403).
pub(crate) fn negate_wide(a: i128, span: Span) -> R<Value> {
    crate::semantics::wide::negate(a)
        .map(Value::Wide)
        .map_err(|f| rt(f.code(), span, f.message()))
}

/// A float operator on two binary32 floats (`floats::binary32`, LN-620).
pub(crate) fn float32_arithmetic(op: BinOp, a: f32, b: f32, span: Span) -> R<Value> {
    match crate::floats::binary32(op, a, b) {
        Some(Ok(v)) => Ok(Value::Float32(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not float arithmetic", op.symbol()),
        )),
    }
}

/// A float operator on two floats (`floats::binary`).
pub(crate) fn float_arithmetic(op: BinOp, a: f64, b: f64, span: Span) -> R<Value> {
    match crate::floats::binary(op, a, b) {
        Some(Ok(v)) => Ok(Value::Float(v)),
        Some(Err(f)) => Err(rt(f.code(), span, f.message())),
        None => Err(rt(
            "L1010",
            span,
            format!("`{}` is not float arithmetic", op.symbol()),
        )),
    }
}

/// `-a` on a whole number (`semantics::negate`).
pub(crate) fn negate(a: i64, span: Span) -> R<Value> {
    crate::semantics::negate(a)
        .map(Value::Int)
        .map_err(|f| rt(f.code(), span, f.message()))
}
