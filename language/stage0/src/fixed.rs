//! What fixed point means (`_q`, R70; LN-108): one definition, used by
//! the unit checker, every engine, and native code.
//!
//! A fixed-point value is a stored whole number times its delta, the step
//! between neighbouring values, which its declaration states:
//! `variable speed__metres_per_second_q range 0.0 .. 60.0__metres_per_second_q delta 0.001 :=
//! 0;`. The delta is 1/N, where N is from 2 to 10^18 and has no prime
//! factor but 2 and 5, so every value has an exact, finite decimal:
//! `delta 0.01` (decimal), `delta 1/256` (binary), `delta 0.05`.
//!
//! Everything after the unit checker sees only the stored whole numbers:
//! the unit checker treats the delta as part of the unit's scale (a value
//! at delta 0.01 in volts is a whole number of centivolts), so a change
//! of delta at a destination is a unit conversion (R25), exact or rounded
//! as written, and `+`, `-` and comparisons need one delta on both sides,
//! as they need one scale. A literal stored where a fixed-point value goes
//! becomes its stored whole number (`stored`). The ranges, the VM, and
//! native code then compute on whole numbers (`semantics.rs`), so overflow
//! is L1009 and the ranges' proofs carry over. Only showing a value needs
//! the delta again (`show`): its exact decimal, with the places the delta
//! needs.
//!
//! How others do it: Ada declares `delta` (and optionally `small`) on each
//! fixed-point type, binary by default and decimal with `digits`; Embedded
//! C (ISO/IEC TR 18037) has binary `_Fract` and `_Accum` of
//! implementation-defined widths, saturating on request; Rust's `fixed`
//! crate has binary types such as `I16F16`; MATLAB's Fixed-Point Designer
//! gives each value a word and a fraction length (binary) and an optional
//! slope and bias; the AUTOSAR fixed-point library (IFX) names its shifts
//! in each function. Lane allows binary and decimal deltas, holds exactly
//! the step written (no hidden power-of-two `small`), and never saturates:
//! an overflow is an error.

use crate::ast::{BinOp, Delta, Expr, ExprKind, UnOp};

/// The largest N of a delta 1/N (10^18): a remainder times 10 then fits
/// 64 bits as each place is worked out (`show`).
pub const MAX_DEN: u64 = 1_000_000_000_000_000_000;

/// The most characters a fixed-point value of any delta shows (a sign,
/// its whole part, a point, and up to 59 places, at delta 2^-59), its
/// stored whole number of up to 128 bits (LN-1573): checked by a test
/// over every delta.
pub const SHOWN_MAX: usize = 82;

/// A fixed-point product converted to where it is stored, `(a__volts_q *
/// b__count_q).round_nearest_even()`: one operation (LN-1746), `(a * b *
/// num + add) / den` exact inside, rounded once, so only its result must
/// fit (64 or 128 bits, as the conversion is typed), as Ada's fixed-point
/// product is a `universal_fixed` converted once. Its two operands, if
/// `e` is one: the conversion of a product whose unit has a delta. Only
/// the product straight inside the conversion: in `(a * b + c * d)` each
/// product is an intermediate, which fits its width (R86).
pub fn fused_product(e: &Expr) -> Option<(&Expr, &Expr)> {
    let ExprKind::Convert {
        value,
        from,
        width: None,
        ..
    } = &e.kind
    else {
        return None;
    };
    let ExprKind::Binary {
        op: BinOp::Mul,
        lhs,
        rhs,
    } = &value.kind
    else {
        return None;
    };
    crate::units::has_delta(from).then_some((&**lhs, &**rhs))
}

/// Does a unit hold fixed-point numbers (`volts_q`, or `volts_q_n` if
/// nullable, R70)?
pub fn is_fixed_unit(unit: &str) -> bool {
    crate::names::letter(unit) == Some('q')
}

/// Does a name hold fixed-point numbers (its unit ends in `_q` or `_q_n`)?
pub fn is_fixed_name(norm: &str) -> bool {
    crate::names::unit(norm).is_some_and(is_fixed_unit)
}

/// A number as written: a whole number, a decimal, or `a / b` of those,
/// either sign, as an exact fraction `(num, den)` with `den` positive.
/// `None` if it isn't one or doesn't fit 128 bits.
pub fn exact(e: &Expr) -> Option<(i128, i128)> {
    match &e.kind {
        ExprKind::Int(s) => Some((s.replace('_', "").parse::<i128>().ok()?, 1)),
        ExprKind::Decimal(s) => {
            let s = s.replace('_', "");
            let (whole, frac) = s.split_once('.').unwrap_or((&s, ""));
            let den = 10i128.checked_pow(u32::try_from(frac.len()).ok()?)?;
            let num = format!("{whole}{frac}").parse::<i128>().ok()?;
            Some((num, den))
        }
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => {
            let (n, d) = exact(operand)?;
            Some((n.checked_neg()?, d))
        }
        ExprKind::Binary {
            op: BinOp::Div(_),
            lhs,
            rhs,
        } => {
            let ((a, b), (c, d)) = (exact(lhs)?, exact(rhs)?);
            if c == 0 {
                return None;
            }
            let (num, den) = (a.checked_mul(d)?, b.checked_mul(c)?);
            Some(if den < 0 {
                (num.checked_neg()?, den.checked_neg()?)
            } else {
                (num, den)
            })
        }
        _ => None,
    }
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

/// The N of a delta 1/N, or why it isn't a delta (L0304).
pub fn den(d: &Delta) -> Result<u64, String> {
    let Some((num, den)) = exact(&d.value) else {
        return Err(
            "a delta is a number written as a decimal (`0.01`) or a fraction (`1/256`)".into(),
        );
    };
    let g = gcd(num, den).max(1);
    let (num, den) = (num / g, den / g);
    if num != 1 || den < 2 {
        return Err("a delta is 1/N for a whole number N of at least 2: a step smaller than 1, such as `0.01`, `0.05`, or `1/256`".into());
    }
    let n = u64::try_from(den)
        .ok()
        .filter(|n| *n <= MAX_DEN)
        .ok_or_else(|| "a delta is at least 1/10^18".to_string())?;
    let mut rest = n;
    for p in [2, 5] {
        while rest % p == 0 {
            rest /= p;
        }
    }
    if rest != 1 {
        return Err(format!(
            "1/{n} has no exact decimal: N may have no prime factor but 2 and 5 (`0.01`, `0.05`, `1/256`), so every value shows exactly"
        ));
    }
    Ok(n)
}

/// The places a value at delta 1/`den` shows: the larger power of 2 or 5
/// in `den`, so that 10^p is a multiple of it.
pub fn places(den: u64) -> u32 {
    let (mut twos, mut fives, mut rest) = (0u32, 0u32, den);
    while rest % 2 == 0 && rest > 1 {
        twos += 1;
        rest /= 2;
    }
    while rest % 5 == 0 && rest > 1 {
        fives += 1;
        rest /= 5;
    }
    twos.max(fives)
}

/// A fixed-point value's exact decimal: its stored whole number `k` at
/// delta 1/`den`, with the places the delta needs: `12.50` at 0.01,
/// `-0.5` at 0.5, `0.00390625` at 1/256. The magnitude's whole part, then
/// each place in turn: the remainder times 10, divided by `den`. Native
/// code's `fmt_fixed` writes the same characters the same way.
pub fn show(k: i128, den: u64) -> String {
    let p = places(den);
    let mag = k.unsigned_abs();
    let den128 = u128::from(den);
    let mut out = format!("{}{}", if k < 0 { "-" } else { "" }, mag / den128);
    if p > 0 {
        out.push('.');
        let mut rest = mag % den128;
        for _ in 0..p {
            rest *= 10;
            out.push(char::from(b'0' + (rest / u128::from(den)) as u8));
            rest %= u128::from(den);
        }
    }
    out
}

/// The stored whole number of a literal at delta 1/`den`: the literal's
/// value divided by the delta, which must be whole and fit 128 bits
/// (LN-1573). `Err` says why not (L0305).
pub fn stored(e: &Expr, den: u64) -> Result<i128, String> {
    let Some((num, d)) = exact(e) else {
        return Err("it isn't a number".into());
    };
    let scaled = num
        .checked_mul(i128::from(den))
        .ok_or_else(|| "it is too large for 128 bits at this delta".to_string())?;
    if scaled % d != 0 {
        let p = places(den);
        return Err(format!(
            "it isn't a multiple of the delta 1/{den}: write it with at most {p} places, a multiple of the step"
        ));
    }
    Ok(scaled / d)
}

/// The delta 1/`den` as a message writes it: `0.01`, `0.05`, or `1/256`
/// when its decimal is long.
pub fn delta_text(den: u64) -> String {
    if places(den) <= 6 {
        show(1, den)
    } else {
        format!("1/{den}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::span::Span;

    fn delta(text: &str) -> Delta {
        let mut diags = Vec::new();
        let tokens = crate::lexer::lex(text, &mut diags, &mut Vec::new());
        let mut p = crate::parser::Parser::new(&tokens);
        let value = p.expr().expect("an expression");
        Delta {
            value,
            span: Span::default(),
        }
    }

    #[test]
    fn deltas_are_one_over_powers_of_two_and_five() {
        assert_eq!(den(&delta("0.01")), Ok(100));
        assert_eq!(den(&delta("0.05")), Ok(20));
        assert_eq!(den(&delta("0.25")), Ok(4));
        assert_eq!(den(&delta("1/256")), Ok(256));
        assert!(den(&delta("0.3")).is_err());
        assert!(den(&delta("1/3")).is_err());
        assert!(den(&delta("1")).is_err());
        assert!(den(&delta("2")).is_err());
    }

    #[test]
    fn values_show_their_exact_decimal() {
        assert_eq!(show(1250, 100), "12.50");
        assert_eq!(show(-50, 100), "-0.50");
        assert_eq!(show(-1, 2), "-0.5");
        assert_eq!(show(1, 256), "0.00390625");
        assert_eq!(show(22, 20), "1.10");
        assert_eq!(show(0, 1000), "0.000");
        assert_eq!(show(i64::MIN.into(), 100), "-92233720368547758.08");
        assert_eq!(show(i64::MAX.into(), MAX_DEN), "9.223372036854775807");
        // A 128-bit stored number (LN-1573).
        assert_eq!(
            show(i128::MIN, 100),
            "-1701411834604692317316873037158841057.28"
        );
        assert_eq!(show(-1, 1 << 59).len(), 62);
        assert_eq!(show(i128::MIN, 1 << 59).len(), SHOWN_MAX);
        assert_eq!(places(256), 8);
        assert_eq!(places(20), 2);
        // Every delta's longest value fits `SHOWN_MAX`.
        let mut twos = 1u64;
        while twos <= MAX_DEN {
            let mut den = twos;
            while den <= MAX_DEN {
                if den >= 2 {
                    let longest = show(i128::MIN, den).len().max(show(i128::MAX, den).len());
                    assert!(longest <= SHOWN_MAX, "1/{den}: {longest}");
                }
                match den.checked_mul(5) {
                    Some(d) => den = d,
                    None => break,
                }
            }
            twos *= 2;
        }
    }

    #[test]
    fn literals_store_as_steps() {
        assert_eq!(stored(&delta("120.5").value, 100), Ok(12_050));
        // Beyond 64 bits of steps too (LN-1573), up to 128.
        assert_eq!(
            stored(&delta("100_000_000_000_000_000_000.25").value, 100),
            Ok(10_000_000_000_000_000_000_025)
        );
        assert!(stored(
            &delta("2_000_000_000_000_000_000_000_000_000_000_000_000.0").value,
            100
        )
        .is_err());
        assert_eq!(stored(&delta("-0.25").value, 4), Ok(-1));
        assert!(stored(&delta("0.125").value, 100).is_err());
        assert_eq!(stored(&delta("3").value, 256), Ok(768));
    }
}
