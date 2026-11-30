//! A view is written `x[start .. end]` (LN-010): two positions, both
//! counted from an anchor (R99), the end included. Everything after the
//! parser reads a view as its start and its length (`ExprKind::View`), so
//! the parser turns the end into a length here: `end - start + 1`, worked
//! out on the terms of both sums, so that what is written twice cancels.
//! `x[first + i .. first + i + (n - 1__count_i)]` has the length `n` itself, the
//! same tree as before LN-010, and so the same checks, ranges, and code.
//! `x[s .. last]` runs to the end, as a view with no length.
//!
//! The same sums give the end a view of `start` and `count` has, for the
//! help of L0231 (the `for` form before LN-010).

use crate::ast::{BinOp, Expr, ExprKind, NodeId, UnOp};
use crate::span::Span;

/// The anchor of a position: `first`, `last` (with the `Last` node it was
/// written as), a position held in a value (`at__index_i`, LN-1013), or
/// none (`x.used()` is a term like any other).
#[derive(Clone)]
enum Anchor {
    First,
    Last(Expr),
    Value(Expr),
}

/// A sum: an anchor, terms with their signs, and a whole number.
#[derive(Clone, Default)]
struct Sum {
    anchor: Option<Anchor>,
    anchors: usize,
    /// `(negative, term)`, in the order written.
    terms: Vec<(bool, Expr)>,
    konst: i128,
    /// An anchor subtracted: no position.
    bad: bool,
}

/// How a term is compared with another: as it is shown, in lower case.
fn key(e: &Expr) -> String {
    crate::units::show(e)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase()
}

impl Sum {
    fn add_term(&mut self, negative: bool, e: &Expr) {
        let k = key(e);
        if let Some(at) = self
            .terms
            .iter()
            .position(|(n, t)| *n != negative && key(t) == k)
        {
            self.terms.remove(at);
        } else {
            self.terms.push((negative, e.clone()));
        }
    }

    fn read(&mut self, e: &Expr, negative: bool) {
        match &e.kind {
            ExprKind::Binary {
                op: BinOp::Add,
                lhs,
                rhs,
            } => {
                self.read(lhs, negative);
                self.read(rhs, negative);
            }
            ExprKind::Binary {
                op: BinOp::Sub,
                lhs,
                rhs,
            } => {
                self.read(lhs, negative);
                self.read(rhs, !negative);
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } => self.read(operand, !negative),
            ExprKind::Int(s) => match s.replace('_', "").parse::<i128>() {
                Ok(v) if negative => self.konst -= v,
                Ok(v) => self.konst += v,
                Err(_) => self.add_term(negative, e),
            },
            ExprKind::First => {
                self.anchors += 1;
                self.bad |= negative;
                self.anchor = Some(Anchor::First);
            }
            ExprKind::Last { .. } => {
                self.anchors += 1;
                self.bad |= negative;
                self.anchor = Some(Anchor::Last(e.clone()));
            }
            _ if e.is_index_value() => {
                self.anchors += 1;
                self.bad |= negative;
                self.anchor = Some(Anchor::Value(e.clone()));
            }
            _ => self.add_term(negative, e),
        }
    }

    fn of(e: &Expr) -> Sum {
        let mut s = Sum::default();
        s.read(e, false);
        s
    }

    /// `self - other`, term by term.
    fn minus(mut self, other: &Sum) -> Sum {
        for (negative, t) in &other.terms {
            self.add_term(!negative, t);
        }
        self.konst -= other.konst;
        self
    }
}

fn node(kind: ExprKind, span: Span) -> Expr {
    Expr {
        id: NodeId::NONE,
        kind,
        span,
    }
}

fn int(v: i128, span: Span) -> Expr {
    node(ExprKind::Int(v.to_string().into()), span)
}

fn binary(op: BinOp, lhs: Expr, rhs: Expr, span: Span) -> Expr {
    node(
        ExprKind::Binary {
            op,
            lhs: Box::new(lhs),
            rhs: Box::new(rhs),
        },
        span,
    )
}

/// The expression for the terms and number of `s`, no anchor: the added
/// terms in order, then the subtracted ones, then the number.
fn build(s: &Sum, span: Span) -> Expr {
    let mut out: Option<Expr> = None;
    for (_, t) in s.terms.iter().filter(|(n, _)| !n) {
        out = Some(match out {
            None => t.clone(),
            Some(l) => binary(BinOp::Add, l, t.clone(), span),
        });
    }
    for (_, t) in s.terms.iter().filter(|(n, _)| *n) {
        let l = out.unwrap_or_else(|| int(0, span));
        out = Some(binary(BinOp::Sub, l, t.clone(), span));
    }
    match out {
        None => int(s.konst, span),
        Some(e) if s.konst > 0 => binary(BinOp::Add, e, int(s.konst, span), span),
        Some(e) if s.konst < 0 => binary(BinOp::Sub, e, int(-s.konst, span), span),
        Some(e) => e,
    }
}

/// What is wrong with a view's end, for the parser to report.
pub enum EndError {
    /// The end is not one anchor plus or minus counts (R99, L0827).
    Unanchored,
    /// An anchor inside the counts after it, or subtracted (L0826).
    Twice,
    /// The end is before the start, by a number of positions (L0232).
    BeforeStart(i128),
}

/// The length of the view `[start .. end]`: `None` to the end (`end` is
/// `last` alone). Both are positions as the parser read them, `last`
/// already holding the length of what is viewed.
pub fn length(start: &Expr, end: &Expr) -> Result<Option<Expr>, EndError> {
    if matches!(end.kind, ExprKind::Last { .. }) {
        return Ok(None);
    }
    let e = Sum::of(end);
    if e.bad || e.anchors > 1 {
        return Err(EndError::Twice);
    }
    if e.anchors == 0 && !anchored_by_size(end) {
        return Err(EndError::Unanchored);
    }
    let s = Sum::of(start);
    let mut diff = e.clone().minus(&s);
    diff.konst += 1;
    // `first` is 0. Two `last`s of one array cancel; any other `last`
    // stays a term (its length minus one), so `dims.rs` still fills in a
    // named dimension's length.
    let same = matches!((&e.anchor, &s.anchor),
        (Some(Anchor::Last(a)), Some(Anchor::Last(b)))
            | (Some(Anchor::Value(a)), Some(Anchor::Value(b))) if key(a) == key(b));
    if !same {
        // A position held in a value (LN-1013) is an `index`, so the
        // other end's anchor is subtracted as written, `first` too, and
        // the length is an index minus an index: a count.
        let value = matches!(e.anchor, Some(Anchor::Value(_)))
            || matches!(s.anchor, Some(Anchor::Value(_)));
        match &e.anchor {
            Some(Anchor::Last(a) | Anchor::Value(a)) => diff.add_term(false, a),
            Some(Anchor::First) if value => {
                diff.add_term(false, &node(ExprKind::First, end.span));
            }
            _ => {}
        }
        match &s.anchor {
            Some(Anchor::Last(b) | Anchor::Value(b)) => diff.add_term(true, b),
            Some(Anchor::First) if value => {
                diff.add_term(true, &node(ExprKind::First, start.span));
            }
            _ => {}
        }
    }
    if diff.terms.is_empty() && diff.konst < 0 {
        return Err(EndError::BeforeStart(-diff.konst));
    }
    Ok(Some(build(&diff, end.span)))
}

/// Whether a position with no `first` or `last` starts with `x.used()`
/// (R99's third anchor).
fn anchored_by_size(e: &Expr) -> bool {
    match &e.kind {
        ExprKind::Length { used: true, .. } => true,
        ExprKind::Binary {
            op: BinOp::Add | BinOp::Sub,
            lhs,
            ..
        } => anchored_by_size(lhs),
        _ => false,
    }
}

/// The end the view `[start for count]` has, as it is written after
/// LN-010 (`None` for `for all`: `last`), for L0231's help.
pub fn end_text(start: &Expr, count: Option<&Expr>) -> String {
    let Some(count) = count else {
        return "last".to_string();
    };
    let s = Sum::of(start);
    let mut sum = s.clone();
    sum.anchor = None;
    let n = Sum::of(count);
    for (negative, t) in &n.terms {
        sum.add_term(*negative, t);
    }
    sum.konst += n.konst - 1;
    let anchor = match &s.anchor {
        Some(Anchor::First) => "first".to_string(),
        Some(Anchor::Last(_)) => "last".to_string(),
        Some(Anchor::Value(v)) => crate::units::show(v),
        None => {
            // `x.used() - 3` and the like: the first term is the anchor.
            match sum.terms.first() {
                Some((false, t)) => {
                    let shown = crate::units::show(t);
                    sum.terms.remove(0);
                    shown
                }
                _ => {
                    return format!(
                        "{} + {} - 1__count_i",
                        crate::units::show(start),
                        crate::units::show(count)
                    )
                }
            }
        }
    };
    let shown = |e: &Expr| match &e.kind {
        ExprKind::Binary { .. } => format!("({})", crate::units::show(e)),
        _ => crate::units::show(e),
    };
    let mut pos: Vec<String> = sum
        .terms
        .iter()
        .filter(|(n, _)| !n)
        .map(|(_, t)| shown(t))
        .collect();
    let mut neg: Vec<String> = sum
        .terms
        .iter()
        .filter(|(n, _)| *n)
        .map(|(_, t)| shown(t))
        .collect();
    if sum.konst > 0 {
        pos.push(format!("{}__count_i", sum.konst));
    } else if sum.konst < 0 {
        neg.push(format!("{}__count_i", -sum.konst));
    }
    match (pos.is_empty(), neg.is_empty()) {
        (true, true) => anchor,
        (false, true) => format!("{anchor} + {}", pos.join(" + ")),
        (true, false) if neg.len() == 1 => format!("{anchor} - {}", neg[0]),
        (true, false) => format!("{anchor} - ({})", neg.join(" + ")),
        (false, false) => {
            let last = pos.pop().unwrap_or_default();
            let mut inner = last;
            for (k, n) in neg.iter().enumerate() {
                inner = if k == 0 {
                    format!("{inner} - {n}")
                } else {
                    format!("({inner}) - {n}")
                };
            }
            let head: String = pos.iter().map(|p| format!(" + {p}")).collect();
            format!("{anchor}{head} + ({inner})")
        }
    }
}
