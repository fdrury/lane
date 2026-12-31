//! The decision procedure at a proof line (prover phase 3; design notes
//! 5.2a, prover proposal 3.2). The fixed rules of the ranges (intervals,
//! then the bounded relational search) come first; what they leave open
//! at a callee's `-- requires`, an `-- ensures` at a `return`, a loop's
//! written `-- invariant`, or a variable's predicate is put to
//! `decide.rs`: the facts known at the point and the line denied, over
//! atoms. A proof shows the line; it never changes the code a development
//! build makes (R110, LN-542), and goes into the certificate.
//!
//! **Atoms.** A value the procedure can't take apart is an atom, named by
//! its text with each callee's parameter replaced by its argument: a
//! variable, `a.capacity()`, `t.used()`, a call of a pure function (R37), a
//! record's field, an element, a product or quotient of two values, a
//! character (its code, 0 to 255), a flag (0 or 1). Equal text is the same
//! value: a store ends every fact that reads what it stores, so two
//! occurrences in the facts of one point name one value. Only locals,
//! constants, choices, and pure calls may appear in an atom; a module-level
//! variable or a call with effects can't, and a line or fact that needs
//! one isn't used. Each atom gets its interval from the ranges (`eval`);
//! two calls of one function get Ackermann's clause; a call of a function
//! with an `-- ensures` gets that line with its arguments and result put
//! in (sound as LN-600 is: a development build checks it at the callee's
//! `return`, a proven build proves it there); `minimum`, `maximum`, and
//! `absolute_value` get their definitions.
//!
//! **Facts.** Every fact of the point: bounds (`x < n`), relations
//! (`Σ c·t + k <= 0`), and the conditions the relations can't hold
//! (`Bound::Cond`: `or`, `!=`, flags, calls, fields), each as written.

use std::collections::HashMap;

use super::relations::Term;
use super::{Bound, Fa, Fact, Iv, Rel, Subject, ARGUMENTS, INF};
use crate::ast::*;
use crate::decide::{self, Atom, Formula, Hyp, Lin, Proof, Src};
use crate::names;

/// The most atoms one problem may name, and how deep `-- ensures` lines
/// are put in at calls inside them (R110: counts).
const ATOMS: usize = 64;
const INSTANCES: u32 = 2;
/// The most clauses a formula may become (`decide::cnf`).
const CLAUSES: usize = 32;
/// The most pairs of calls given Ackermann's clause.
const PAIRS: usize = 24;

/// Pure built-ins: the same arguments give the same result.
const PURE: &[&str] = &[
    "minimum",
    "maximum",
    "absolute_value",
    "character_code",
    "argument_count",
    "argument",
    "to_count",
];

/// What a name stands for in a line read with arguments put in.
#[derive(Clone)]
struct Val<'a> {
    /// Its text, for atoms' names.
    key: String,
    /// Its value, when it is a whole number, a character, or a flag.
    lin: Option<Lin>,
    /// The caller's expression, when it has one, for its interval.
    expr: Option<&'a Expr>,
}

/// The names put in, and whether the line belongs to another routine
/// (a callee's), whose other names can't be the caller's locals.
#[derive(Clone, Default)]
struct Env<'a> {
    vals: HashMap<String, Val<'a>>,
    callee: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Whole,
    Char,
    Flag,
    /// A choice's value: its member's position.
    Choice,
}

struct Tr<'a, 'p, 'g> {
    fa: &'a Fa<'p, 'g>,
    facts: &'a [Fact<'p>],
    keys: Vec<String>,
    /// Each atom's interval, where known.
    ivs: Vec<Option<Iv>>,
    index: HashMap<String, Atom>,
    /// Each call atom: its function and its arguments' values.
    calls: Vec<(Atom, String, Vec<Option<Lin>>)>,
    /// Each element atom: its array's text and its positions' values
    /// (LN-861).
    elements: Vec<(Atom, String, Vec<Option<Lin>>)>,
    /// What the atoms bring: intervals, definitions, `-- ensures`.
    side: Vec<(Formula, String)>,
    instances: u32,
}

fn unit_of(norm: &str) -> &str {
    names::unit(norm).unwrap_or("")
}

impl<'a, 'p, 'g> Tr<'a, 'p, 'g> {
    fn new(fa: &'a Fa<'p, 'g>, facts: &'a [Fact<'p>]) -> Self {
        Tr {
            fa,
            facts,
            keys: Vec::new(),
            ivs: Vec::new(),
            index: HashMap::new(),
            calls: Vec::new(),
            elements: Vec::new(),
            side: Vec::new(),
            instances: 0,
        }
    }

    /// The value of a constant name, folded.
    fn konst(&self, n: &Name, env: &Env) -> Option<i128> {
        if env.vals.contains_key(&n.norm) {
            return None;
        }
        if env.callee && self.fa.var_of(n).is_some() {
            return None;
        }
        self.fa
            .const_of(n)
            .or_else(|| self.fa.g.consts.get(&n.norm).copied())
            .and_then(|k| k.to_i128())
    }

    /// The text that names `e`'s value, or `None` if it reads something
    /// that may change unseen (a module-level variable), calls something
    /// with effects, or isn't a value the procedure can name.
    fn key(&self, e: &Expr, env: &Env, d: u32) -> Option<String> {
        if d > 48 {
            return None;
        }
        let k = |x: &Expr| self.key(x, env, d + 1);
        Some(match &e.kind {
            ExprKind::Int(s) => s.parse::<i128>().ok()?.to_string(),
            ExprKind::Bits(b) => format!("bits:{b:#x}"),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Str(s) => format!("{s:?}"),
            ExprKind::Name(n) => self.name_key(n, env)?,
            ExprKind::Restarts(n) => format!("{}.restarts()", n.norm),
            ExprKind::Length { base, used } => {
                format!(
                    "{}.{}",
                    k(base)?,
                    if *used { "used()" } else { "capacity()" }
                )
            }
            ExprKind::Index { base, indices } => {
                let ix: Option<Vec<String>> = indices.iter().map(k).collect();
                format!("{}[{}]", self.name_key(base, env)?, ix?.join("]["))
            }
            ExprKind::Element { base, indices } => {
                let ix: Option<Vec<String>> = indices.iter().map(k).collect();
                format!("{}[{}]", k(base)?, ix?.join("]["))
            }
            ExprKind::Field { base, field } => format!("{}.{}", k(base)?, field.norm),
            ExprKind::Call { callee, args } => {
                if !self.pure(&callee.norm, env) {
                    return None;
                }
                let a: Option<Vec<String>> = args.iter().map(k).collect();
                format!("{}({})", callee.norm, a?.join(", "))
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                if !self.pure(&method.norm, env) {
                    return None;
                }
                let mut a = vec![k(receiver)?];
                for x in args {
                    a.push(k(x)?);
                }
                format!("{}({})", method.norm, a.join(", "))
            }
            ExprKind::Unary { op, operand } => format!("{op:?}({})", k(operand)?),
            ExprKind::Binary { op, lhs, rhs } => {
                format!("({} {} {})", k(lhs)?, op.symbol(), k(rhs)?)
            }
            ExprKind::IsNull { value, negated } => {
                format!(
                    "{} is {}null",
                    k(value)?,
                    if *negated { "not " } else { "" }
                )
            }
            ExprKind::View {
                base,
                start,
                length,
                rest,
            } if rest.is_empty() => format!(
                "{}[{} for {}]",
                k(base)?,
                k(start)?,
                match length {
                    Some(l) => k(l)?,
                    None => "all".into(),
                }
            ),
            ExprKind::First => "first".into(),
            ExprKind::Last { length } => format!("last({})", k(length)?),
            ExprKind::RangeCheck { value, .. } => k(value)?,
            _ => return None,
        })
    }

    fn name_key(&self, n: &Name, env: &Env) -> Option<String> {
        if let Some(v) = env.vals.get(&n.norm) {
            return Some(v.key.clone());
        }
        if let Some(k) = self.konst(n, env) {
            return Some(k.to_string());
        }
        match self.fa.var_of(n) {
            // A callee's line can't name the caller's locals.
            Some(_) if env.callee => None,
            Some(_) => Some(n.norm.clone()),
            None if self.fa.g.mutable(&n.norm) => None,
            // A constant, a choice: the same everywhere.
            None => Some(format!("const:{}", n.norm)),
        }
    }

    /// Does `callee` give the same result for the same arguments: one of
    /// the program's functions (R37), or a pure built-in? In a callee's
    /// line, any routine that isn't a built-in: a line names functions
    /// only, never a procedure (L0908), and may name its module's own.
    fn pure(&self, callee: &str, env: &Env) -> bool {
        PURE.contains(&callee)
            || self.fa.g.fns.contains_key(callee)
            || env.callee && crate::builtins::find(callee).is_none()
    }

    /// The number of members of the choice a name's unit is, if it is one.
    fn choice(&self, norm: &str) -> Option<usize> {
        self.fa.g.choices.get(unit_of(norm)).map(Vec::len)
    }

    /// A choice member's position.
    fn member(&self, n: &Name, env: &Env) -> Option<i128> {
        if env.vals.contains_key(&n.norm) || self.fa.var_of(n).is_some() {
            return None;
        }
        let members = self.fa.g.choices.get(unit_of(&n.norm))?;
        members.iter().position(|m| *m == n.norm).map(|k| k as i128)
    }

    /// The unit of the value `e` is, by its name.
    fn unit_name<'e>(e: &'e Expr) -> Option<&'e str> {
        match &e.kind {
            ExprKind::Name(n) => Some(&n.norm),
            ExprKind::Field { field, .. } => Some(&field.norm),
            ExprKind::Call { callee, .. } => Some(&callee.norm),
            ExprKind::MethodCall { method, .. } => Some(&method.norm),
            ExprKind::RangeCheck { value, .. } => Self::unit_name(value),
            _ => None,
        }
    }

    /// Is `e` a value of this kind, by the unit its name carries?
    fn typed(&self, e: &Expr, env: &Env, kind: Kind) -> bool {
        let by_name = |norm: &str| match kind {
            Kind::Whole => super::holds_whole(norm),
            Kind::Char => unit_of(norm) == "character",
            Kind::Flag => unit_of(norm) == "flag",
            Kind::Choice => self.choice(norm).is_some(),
        };
        let element = |norm: &str| match kind {
            Kind::Whole => super::holds_whole(norm),
            Kind::Char => {
                let u = unit_of(norm);
                u == "text" || u == "character" || self.fa.g.text_sizes.contains_key(u)
            }
            Kind::Flag => unit_of(norm) == "flag",
            Kind::Choice => self.choice(norm).is_some(),
        };
        match &e.kind {
            ExprKind::Name(n) => by_name(&n.norm),
            ExprKind::Field { field, .. } => by_name(&field.norm),
            ExprKind::Call { callee, .. } => match callee.norm.as_str() {
                "character_code" | "argument_count" | "to_count" => kind == Kind::Whole,
                c => by_name(c),
            },
            ExprKind::MethodCall { method, .. } => by_name(&method.norm),
            ExprKind::Index { base, .. } => element(&base.norm),
            ExprKind::Element { base, .. } => match &base.kind {
                ExprKind::Field { field, .. } => element(&field.norm),
                ExprKind::Name(n) => element(&n.norm),
                _ => false,
            },
            ExprKind::Length { .. } | ExprKind::Restarts(_) => kind == Kind::Whole,
            ExprKind::Binary {
                op: BinOp::Mul | BinOp::Div(_) | BinOp::Rem | BinOp::Mod,
                ..
            } => kind == Kind::Whole,
            ExprKind::IsNull { .. } => kind == Kind::Flag,
            ExprKind::RangeCheck { value, .. } => self.typed(value, env, kind),
            _ => false,
        }
    }

    /// Does `e` read a name put in?
    fn mentions_env(&self, e: &Expr, env: &Env) -> bool {
        let mut found = false;
        self.fa
            .each_name(e, &mut |n: &Name| found |= env.vals.contains_key(&n.norm));
        found
    }

    /// The interval the ranges give `e`.
    fn interval(&self, e: &Expr, env: &Env, kind: Kind) -> Option<Iv> {
        let default = match kind {
            Kind::Whole => None,
            Kind::Char => Some(Iv::new(0, 255)),
            Kind::Flag => Some(Iv::new(0, 1)),
            Kind::Choice => Self::unit_name(e)
                .and_then(|u| self.choice(u))
                .map(|n| Iv::new(0, n as i128 - 1)),
        };
        let found = if kind != Kind::Whole {
            None
        } else if !self.mentions_env(e, env) {
            if env.callee {
                None
            } else {
                self.fa.eval(e, self.facts)
            }
        } else {
            let mut sub: HashMap<String, &Expr> = HashMap::new();
            let mut all = true;
            self.fa.each_name(e, &mut |n: &Name| {
                if let Some(v) = env.vals.get(&n.norm) {
                    match v.expr {
                        Some(x) => {
                            sub.insert(n.norm.clone(), x);
                        }
                        None => all = false,
                    }
                }
            });
            if all {
                self.fa.eval_sub(e, &sub, self.facts)
            } else {
                None
            }
        };
        let found = found.or_else(|| match &e.kind {
            ExprKind::Call { callee, .. } | ExprKind::MethodCall { method: callee, .. } => {
                self.fa.g.fns.get(&callee.norm).and_then(|f| f.result)
            }
            _ => None,
        });
        match (found, default) {
            (Some(a), Some(b)) => a.meet(b).or(Some(b)),
            (a, b) => a.or(b),
        }
    }

    /// The atom named `key`, with its interval as a fact.
    fn keyed(&mut self, key: String, iv: Option<Iv>) -> Option<Atom> {
        if let Some(&a) = self.index.get(&key) {
            return Some(a);
        }
        if self.keys.len() >= ATOMS {
            return None;
        }
        let a = self.keys.len() as Atom;
        self.index.insert(key.clone(), a);
        self.keys.push(key.clone());
        self.ivs.push(iv);
        if let Some(iv) = iv {
            let x = Lin::atom(a);
            let mut parts = Vec::new();
            // A bound beyond 128 bits is no bound the decision uses.
            if let (true, Some(lo)) = (iv.lo > -INF, iv.lo.to_i128()) {
                parts.push(Formula::le(Lin::konst(lo).plus(&x, -1)?));
            }
            if let (true, Some(hi)) = (iv.hi < INF, iv.hi.to_i128()) {
                parts.push(Formula::le(x.plus(&Lin::konst(hi.checked_neg()?), 1)?));
            }
            if !parts.is_empty() {
                self.side.push((
                    Formula::And(parts),
                    format!("`{}` is in {}", key, super::show_iv(iv)),
                ));
            }
        }
        Some(a)
    }

    /// `e` as an atom: its interval, and for a call, its arguments for
    /// Ackermann's clause and its `-- ensures` put in.
    fn atom(&mut self, e: &'a Expr, env: &Env<'a>, kind: Kind) -> Option<Lin> {
        if !self.typed(e, env, kind) {
            return None;
        }
        let key = self.key(e, env, 0)?;
        if let Some(&a) = self.index.get(&key) {
            return Some(Lin::atom(a));
        }
        let iv = self.interval(e, env, kind);
        let a = self.keyed(key, iv)?;
        let call: Option<(&Name, Vec<&'a Expr>)> = match &e.kind {
            ExprKind::Call { callee, args } => Some((callee, args.iter().collect())),
            ExprKind::MethodCall {
                receiver,
                method,
                args,
            } => {
                let mut all = vec![&**receiver];
                all.extend(args.iter());
                Some((method, all))
            }
            _ => None,
        };
        if let Some((callee, args)) = call {
            let lins: Vec<Option<Lin>> = args.iter().map(|x| self.value(x, env)).collect();
            self.calls.push((a, callee.norm.clone(), lins.clone()));
            self.instantiate(&callee.norm, &args, &lins, env, a);
        }
        let element: Option<(Option<String>, &'a [Expr])> = match &e.kind {
            ExprKind::Index { base, indices } => Some((self.name_key(base, env), indices)),
            ExprKind::Element { base, indices } if matches!(base.kind, ExprKind::Name(_)) => {
                Some((self.key(base, env, 0), indices))
            }
            _ => None,
        };
        if let Some((Some(array), indices)) = element {
            let lins = indices
                .iter()
                .map(|x| self.tr(x, env, Kind::Whole, 0))
                .collect();
            self.elements.push((a, array, lins));
        }
        Some(Lin::atom(a))
    }

    /// An argument's value, whatever its kind.
    fn value(&mut self, e: &'a Expr, env: &Env<'a>) -> Option<Lin> {
        [Kind::Whole, Kind::Char, Kind::Flag, Kind::Choice]
            .into_iter()
            .find_map(|k| match k {
                Kind::Flag => self.flag(e, env),
                _ => self.tr(e, env, k, 0),
            })
    }

    /// A callee's `-- ensures` lines at its call `a`, its parameters
    /// standing for the arguments and its result for `a`.
    fn instantiate(
        &mut self,
        callee: &str,
        args: &[&'a Expr],
        lins: &[Option<Lin>],
        env: &Env<'a>,
        a: Atom,
    ) {
        if self.instances >= INSTANCES {
            return;
        }
        let g = self.fa.g;
        let Some((params, result, lines)) = g.ensures.get(callee) else {
            return;
        };
        if params.len() != args.len() {
            return;
        }
        let mut inner = Env {
            vals: HashMap::new(),
            callee: true,
        };
        for ((p, arg), lin) in params.iter().zip(args).zip(lins) {
            let Some(key) = self.key(arg, env, 0) else {
                return;
            };
            let expr = if !self.mentions_env(arg, env) && !env.callee {
                Some(*arg)
            } else {
                match &arg.kind {
                    ExprKind::Name(n) => env.vals.get(&n.norm).and_then(|v| v.expr),
                    _ => None,
                }
            };
            inner.vals.insert(
                p.clone(),
                Val {
                    key,
                    lin: lin.clone(),
                    expr,
                },
            );
        }
        if let Some(r) = result {
            inner.vals.insert(
                r.clone(),
                Val {
                    key: self.keys[a as usize].clone(),
                    lin: Some(Lin::atom(a)),
                    expr: None,
                },
            );
        }
        self.instances += 1;
        for line in lines {
            if let Some(f) = self.fm(line, &inner, true, true, 0) {
                self.side
                    .push((f, format!("the `-- ensures` of `{callee}` at its call")));
            }
        }
        self.instances -= 1;
    }

    /// A whole number or a character as a linear form over atoms.
    fn tr(&mut self, e: &'a Expr, env: &Env<'a>, kind: Kind, d: u32) -> Option<Lin> {
        if d > 48 || kind == Kind::Flag {
            return None;
        }
        let whole = kind == Kind::Whole;
        // A constant expression folds (`32 rem 2`).
        if whole
            && matches!(e.kind, ExprKind::Binary { .. } | ExprKind::Unary { .. })
            && !self.mentions_env(e, env)
        {
            if let Some(k) = self.fa.fold(e) {
                return Some(Lin::konst(k));
            }
        }
        match &e.kind {
            ExprKind::Int(s) if whole => s.parse::<i128>().ok().map(Lin::konst),
            ExprKind::Str(s) if kind == Kind::Char && s.len() == 1 => {
                Some(Lin::konst(i128::from(s.as_bytes()[0])))
            }
            ExprKind::Name(n) => {
                if let Some(v) = env.vals.get(&n.norm) {
                    return v.lin.clone();
                }
                if kind == Kind::Choice {
                    if let Some(k) = self.member(n, env) {
                        return Some(Lin::konst(k));
                    }
                }
                if whole {
                    if let Some(k) = self.konst(n, env) {
                        return Some(Lin::konst(k));
                    }
                }
                self.atom(e, env, kind)
            }
            ExprKind::First if whole => Some(Lin::konst(0)),
            ExprKind::Last { length } if whole => {
                self.tr(length, env, kind, d + 1)?.plus(&Lin::konst(-1), 1)
            }
            // A value checked into a range (or carrying a callee's
            // declared range, `fold_signatures`) is in it.
            ExprKind::RangeCheck {
                value, low, high, ..
            } => {
                let x = self.tr(value, env, kind, d + 1)?;
                let lo = Lin::konst(low.to_i128()?).plus(&x, -1)?;
                let hi = x.plus(&Lin::konst(high.to_i128()?), -1)?;
                self.side.push((
                    Formula::And(vec![Formula::le(lo), Formula::le(hi)]),
                    format!("`{}` is in {low} to {high}", super::shown(value)),
                ));
                Some(x)
            }
            ExprKind::Binary {
                op: op @ (BinOp::Add | BinOp::Sub),
                lhs,
                rhs,
            } if whole => {
                let a = self.tr(lhs, env, kind, d + 1)?;
                let b = self.tr(rhs, env, kind, d + 1)?;
                a.plus(&b, if *op == BinOp::Add { 1 } else { -1 })
            }
            ExprKind::Binary {
                op: BinOp::Mul,
                lhs,
                rhs,
            } if whole => {
                let a = self.tr(lhs, env, kind, d + 1);
                let b = self.tr(rhs, env, kind, d + 1);
                match (a, b) {
                    (Some(a), Some(b)) if a.terms.is_empty() => b.scaled(a.k.to_i128()?),
                    (Some(a), Some(b)) if b.terms.is_empty() => a.scaled(b.k.to_i128()?),
                    _ => self.atom(e, env, kind),
                }
            }
            ExprKind::Unary {
                op: UnOp::Neg,
                operand,
            } if whole => self.tr(operand, env, kind, d + 1)?.scaled(-1),
            // A quotient or remainder by a constant above 0, of a value at
            // least 0: exact, as Presburger arithmetic's division by a
            // constant is: `k·q <= a <= k·q + k - 1` (rounded down; up:
            // `k·q - k + 1 <= a <= k·q`), and `a rem k = a - k·q`.
            ExprKind::Binary {
                op: op @ (BinOp::Div(_) | BinOp::Rem | BinOp::Mod),
                lhs,
                rhs,
            } if whole => match self.divided(*op, lhs, rhs, env, d) {
                Some(l) => Some(l),
                None => self.atom(e, env, kind),
            },
            ExprKind::Length { base, used } if whole => {
                let (b, benv) = resolve(base, env);
                match (&b.kind, used) {
                    (
                        ExprKind::View {
                            length: Some(l),
                            rest,
                            ..
                        },
                        false,
                    ) if rest.is_empty() => self.tr(l, &benv, kind, d + 1),
                    (ExprKind::Str(s), true) if s.is_ascii() => {
                        Some(Lin::konst(s.trim_end_matches(' ').len() as i128))
                    }
                    _ => self.atom(e, env, kind),
                }
            }
            ExprKind::Call { callee, args }
                if whole
                    && args.len() == 2
                    && matches!(callee.norm.as_str(), "minimum" | "maximum") =>
            {
                let x = self.tr(&args[0], env, kind, d + 1)?;
                let y = self.tr(&args[1], env, kind, d + 1)?;
                let key = self.key(e, env, 0)?;
                let m = Lin::atom(self.keyed(key.clone(), None)?);
                // minimum: m <= x, m <= y, and m is one of them.
                let s = if callee.norm == "minimum" { 1 } else { -1 };
                let below = |o: &Lin| m.plus(o, -1).and_then(|l| l.scaled(s));
                let (bx, by) = (below(&x)?, below(&y)?);
                self.side.push((
                    Formula::And(vec![
                        Formula::le(bx.clone()),
                        Formula::le(by.clone()),
                        Formula::Or(vec![
                            Formula::le(bx.scaled(-1)?),
                            Formula::le(by.scaled(-1)?),
                        ]),
                    ]),
                    format!("what `{}` is", callee.norm),
                ));
                Some(m)
            }
            ExprKind::Call { callee, args }
                if whole && args.len() == 1 && callee.norm == "absolute_value" =>
            {
                let x = self.tr(&args[0], env, kind, d + 1)?;
                let key = self.key(e, env, 0)?;
                let m = Lin::atom(self.keyed(key, None)?);
                let up = x.plus(&m, -1)?;
                let down = x.scaled(-1)?.plus(&m, -1)?;
                self.side.push((
                    Formula::And(vec![
                        Formula::le(up.clone()),
                        Formula::le(down.clone()),
                        Formula::Or(vec![
                            Formula::le(up.scaled(-1)?),
                            Formula::le(down.scaled(-1)?),
                        ]),
                    ]),
                    "what `absolute_value` is".into(),
                ));
                Some(m)
            }
            ExprKind::Call { callee, args }
                if whole && args.len() == 1 && callee.norm == "character_code" =>
            {
                self.tr(&args[0], env, Kind::Char, d + 1)
            }
            _ => self.atom(e, env, kind),
        }
    }

    /// `lhs / k`, `lhs rem k`, or `lhs mod k`, with `k` a constant above 0
    /// and `lhs` at least 0 by its interval.
    fn divided(
        &mut self,
        op: BinOp,
        lhs: &'a Expr,
        rhs: &'a Expr,
        env: &Env<'a>,
        d: u32,
    ) -> Option<Lin> {
        let k = self.tr(rhs, env, Kind::Whole, d + 1)?;
        if !k.terms.is_empty() || k.k.signum() <= 0 {
            return None;
        }
        let k = k.k.to_i128()?;
        let a = self.tr(lhs, env, Kind::Whole, d + 1)?;
        // At least 0: by the atoms' intervals.
        let mut lo = a.k.to_i128()?;
        for (t, c) in &a.terms {
            let c = c.to_i128()?;
            let iv = self.ivs[*t as usize]?;
            let b = if c > 0 { iv.lo } else { iv.hi };
            if b.abs() >= INF {
                return None;
            }
            lo = lo.checked_add(c.checked_mul(b.to_i128()?)?)?;
        }
        if lo < 0 {
            return None;
        }
        let up = matches!(
            op,
            BinOp::Div(Rounding::TowardPositive | Rounding::AwayFromZero)
        );
        if matches!(op, BinOp::Div(Rounding::NearestEven)) {
            return None;
        }
        let key = format!(
            "{}#quotient{k}{}",
            self.key(lhs, env, 0)?,
            if up { "up" } else { "" }
        );
        let q = Lin::atom(self.keyed(key, None)?);
        let kq = q.scaled(k)?;
        // Rounded down: k·q <= a <= k·q + k - 1; up: k·q - k + 1 <= a <= k·q.
        let (lo, hi) = if up {
            (kq.plus(&Lin::konst(1 - k), 1)?, kq.clone())
        } else {
            (kq.clone(), kq.plus(&Lin::konst(k - 1), 1)?)
        };
        self.side.push((
            Formula::And(vec![
                Formula::le(lo.plus(&a, -1)?),
                Formula::le(a.plus(&hi, -1)?),
            ]),
            format!("what `{}` divided by {k} is", super::shown(lhs)),
        ));
        match op {
            BinOp::Div(_) => Some(q),
            _ if up => None,
            _ => a.plus(&kq, -1),
        }
    }

    /// A flag as 0 or 1.
    fn flag(&mut self, e: &'a Expr, env: &Env<'a>) -> Option<Lin> {
        match &e.kind {
            ExprKind::Bool(b) => Some(Lin::konst(i128::from(*b))),
            ExprKind::Name(n) if env.vals.contains_key(&n.norm) => {
                if unit_of(&n.norm) != "flag" {
                    return None;
                }
                env.vals[&n.norm].lin.clone()
            }
            _ => self.atom(e, env, Kind::Flag),
        }
    }

    fn is_kind(&self, e: &Expr, env: &Env, kind: Kind) -> bool {
        match &e.kind {
            ExprKind::Bool(_) => kind == Kind::Flag,
            ExprKind::Name(n) if env.vals.contains_key(&n.norm) => match kind {
                Kind::Flag => unit_of(&n.norm) == "flag",
                Kind::Char => unit_of(&n.norm) == "character",
                Kind::Whole => super::holds_whole(&n.norm),
                Kind::Choice => self.choice(&n.norm).is_some(),
            },
            _ => self.typed(e, env, kind),
        }
    }

    /// A condition as a formula, `pos` or denied. `weaken`: the formula
    /// may say less than the condition (a fact: a part that can't be read
    /// is left out where that only weakens it).
    fn fm(
        &mut self,
        e: &'a Expr,
        env: &Env<'a>,
        pos: bool,
        weaken: bool,
        d: u32,
    ) -> Option<Formula> {
        if d > 48 {
            return None;
        }
        match &e.kind {
            ExprKind::Bool(b) => Some(if *b == pos {
                Formula::True
            } else {
                Formula::False
            }),
            ExprKind::Binary {
                op: op @ (BinOp::And | BinOp::Or),
                ..
            } => {
                let conj = (*op == BinOp::And) == pos;
                let mut parts = Vec::new();
                for o in e.operands() {
                    match self.fm(o, env, pos, weaken, d + 1) {
                        Some(f) => parts.push(f),
                        None if conj && weaken => {}
                        None => return None,
                    }
                }
                Some(if conj {
                    Formula::And(parts)
                } else {
                    Formula::Or(parts)
                })
            }
            ExprKind::Unary {
                op: UnOp::Not,
                operand,
            } => self.fm(operand, env, !pos, weaken, d + 1),
            ExprKind::Binary { op, lhs, rhs }
                if matches!(
                    op,
                    BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge | BinOp::Eq | BinOp::Ne
                ) =>
            {
                let f = self.compare(*op, lhs, rhs, env, d)?;
                if pos {
                    Some(f)
                } else {
                    f.not()
                }
            }
            // A flag put in for a condition (a result returned as `a < b`):
            // that condition, where the caller wrote it.
            ExprKind::Name(n)
                if env
                    .vals
                    .get(&n.norm)
                    .is_some_and(|v| v.lin.is_none() && v.expr.is_some())
                    && unit_of(&n.norm) == "flag" =>
            {
                let x = env.vals[&n.norm].expr?;
                self.fm(x, &Env::default(), pos, weaken, d + 1)
            }
            _ => {
                let b = self.flag(e, env)?;
                Some(if pos {
                    Formula::le(Lin::konst(1).plus(&b, -1)?)
                } else {
                    Formula::le(b)
                })
            }
        }
    }

    fn compare(
        &mut self,
        op: BinOp,
        lhs: &'a Expr,
        rhs: &'a Expr,
        env: &Env<'a>,
        d: u32,
    ) -> Option<Formula> {
        let (l, r) = if self.is_kind(lhs, env, Kind::Flag) || self.is_kind(rhs, env, Kind::Flag) {
            if !matches!(op, BinOp::Eq | BinOp::Ne) {
                return None;
            }
            (self.flag(lhs, env)?, self.flag(rhs, env)?)
        } else if self.is_kind(lhs, env, Kind::Choice) || self.is_kind(rhs, env, Kind::Choice) {
            if !matches!(op, BinOp::Eq | BinOp::Ne) {
                return None;
            }
            (
                self.tr(lhs, env, Kind::Choice, d + 1)?,
                self.tr(rhs, env, Kind::Choice, d + 1)?,
            )
        } else if self.is_kind(lhs, env, Kind::Char) || self.is_kind(rhs, env, Kind::Char) {
            (
                self.tr(lhs, env, Kind::Char, d + 1)?,
                self.tr(rhs, env, Kind::Char, d + 1)?,
            )
        } else {
            (
                self.tr(lhs, env, Kind::Whole, d + 1)?,
                self.tr(rhs, env, Kind::Whole, d + 1)?,
            )
        };
        let diff = l.plus(&r, -1)?;
        let one = Lin::konst(1);
        Some(match op {
            BinOp::Lt => Formula::le(diff.plus(&one, 1)?),
            BinOp::Le => Formula::le(diff),
            BinOp::Gt => Formula::le(diff.scaled(-1)?.plus(&one, 1)?),
            BinOp::Ge => Formula::le(diff.scaled(-1)?),
            BinOp::Eq => Formula::eq(diff)?,
            _ => Formula::ne(diff)?,
        })
    }

    /// A relation's term as an atom.
    fn term(&mut self, t: Term) -> Option<Atom> {
        let fa = self.fa;
        let key = match t {
            Term::Var(v) => fa.vars[v].name.norm.clone(),
            Term::Restarts(c) => format!("{}.restarts()", fa.ctxs[c].name.norm),
            Term::Len(ARGUMENTS) => "argument_count()".into(),
            Term::Len(v) if fa.is_text_name(&fa.vars[v].name.norm) => {
                format!("{}.used()", fa.vars[v].name.norm)
            }
            Term::Len(v) => format!("{}.capacity()", fa.vars[v].name.norm),
            Term::Size(v) => format!("{}.used()", fa.vars[v].name.norm),
            Term::ArgLen(v) => format!("argument({}).capacity()", fa.vars[v].name.norm),
        };
        let iv = fa.term_iv(t, self.facts);
        self.keyed(key, Some(iv))
    }

    /// `x := e`, read as `x == e`.
    fn def(&mut self, v: usize, e: &'a Expr) -> Option<(Formula, String)> {
        let here = Env::default();
        let var = &self.fa.vars[v];
        let name = var.name.norm.clone();
        let why = format!("`{} = {}`", var.name.text, super::shown(e));
        let unit = unit_of(&name);
        let kind = if super::holds_whole(&name) {
            Kind::Whole
        } else if unit == "character" {
            Kind::Char
        } else if unit == "flag" {
            Kind::Flag
        } else if self.choice(&name).is_some() {
            Kind::Choice
        } else {
            return None;
        };
        let iv = match kind {
            Kind::Whole if self.fa.term_var(v) => Some(self.fa.term_iv(Term::Var(v), self.facts)),
            Kind::Whole => None,
            Kind::Char => Some(Iv::new(0, 255)),
            Kind::Flag => Some(Iv::new(0, 1)),
            Kind::Choice => self.choice(&name).map(|n| Iv::new(0, n as i128 - 1)),
        };
        let x = Lin::atom(self.keyed(name, iv)?);
        if kind == Kind::Flag {
            let yes = self.fm(e, &here, true, false, 0)?;
            let no = self.fm(e, &here, false, false, 0)?;
            let one = Lin::konst(1).plus(&x, -1)?;
            return Some((
                Formula::Or(vec![
                    Formula::And(vec![Formula::le(one), yes]),
                    Formula::And(vec![Formula::le(x), no]),
                ]),
                why,
            ));
        }
        let value = self.tr(e, &here, kind, 0)?;
        Some((Formula::eq(x.plus(&value, -1)?)?, why))
    }

    /// A fact as a formula, with where it comes from.
    fn fact(&mut self, f: &'a Fact<'p>) -> Option<(Formula, String)> {
        if f.stale {
            return None;
        }
        let here = Env::default();
        let subject = match (&f.subject, &f.bound) {
            (Subject::Rel, Bound::Lin(r) | Bound::Moved(r)) => {
                let mut lin = Lin::konst(r.lin.k);
                for &(t, c) in &r.lin.terms {
                    lin = lin.plus(&Lin::atom(self.term(t)?), c)?;
                }
                return Some((Formula::le(lin), r.why.clone()));
            }
            (Subject::Rel, Bound::Cond(e, pos, _)) => {
                let f = self.fm(e, &here, *pos, true, 0)?;
                let why = if *pos {
                    format!("`{}`", super::shown(e))
                } else {
                    format!("not `{}`", super::shown(e))
                };
                return Some((f, why));
            }
            (Subject::Rel, Bound::OneOf(value, members, _)) => {
                let x = self.tr(value, &here, Kind::Choice, 0)?;
                let mut parts = Vec::new();
                for m in members.iter() {
                    let all = self.fa.g.choices.get(unit_of(m))?;
                    let k = all.iter().position(|a| a == m)? as i128;
                    parts.push(Formula::eq(x.plus(&Lin::konst(k), -1)?)?);
                }
                let why = format!("`{}` is {}", super::shown(value), members.join(" or "));
                return Some((Formula::Or(parts), why));
            }
            (Subject::Var(v), Bound::Def(e)) => return self.def(*v, e),
            // Read with the elements it bears on (`stores`).
            (Subject::Rel, Bound::Store(..)) => return None,
            (Subject::Var(v), _) if self.fa.term_var(*v) => Term::Var(*v),
            (Subject::Restarts(c), _) => Term::Restarts(*c),
            _ => return None,
        };
        let (b, shift): (&'a Expr, i128) = match &f.bound {
            Bound::Expr(b) => (*b, 0),
            Bound::Shifted(b, k) => (*b, *k),
            _ => return None,
        };
        let s = Lin::atom(self.term(subject)?);
        let bl = self
            .tr(b, &here, Kind::Whole, 0)?
            .plus(&Lin::konst(shift), 1)?;
        let diff = s.plus(&bl, -1)?;
        let one = Lin::konst(1);
        let (form, word) = match f.rel {
            Rel::Lt => (Formula::le(diff.plus(&one, 1)?), "<"),
            Rel::Le => (Formula::le(diff), "<="),
            Rel::Gt => (Formula::le(diff.scaled(-1)?.plus(&one, 1)?), ">"),
            Rel::Ge => (Formula::le(diff.scaled(-1)?), ">="),
            Rel::Eq => (Formula::eq(diff)?, "=="),
        };
        let name = &self.keys[s.terms[0].0 as usize];
        let off = match shift {
            0 => String::new(),
            k if k > 0 => format!(" + {k}"),
            k => format!(" - {}", -k),
        };
        Some((form, format!("`{name} {word} {}{off}`", super::shown(b))))
    }
}

impl<'a, 'p, 'g> Tr<'a, 'p, 'g> {
    /// The read-over-write rules of the store `f` is, if it is one, for
    /// each element atom of its array named so far: the element is the
    /// value stored where every position is the store's, and the element
    /// before the store (a new atom) where one differs; that one, in turn,
    /// is read over the store before it in the chain (LN-2272), and the
    /// last is an atom known only to be in the array's declared range.
    /// Sound because each
    /// link is a store into the array with nothing stored into it between
    /// (any other store into the array ends the chain), and nothing its
    /// position or value reads stored since (the ranges end it then).
    fn stores(&mut self, f: &'a Fact<'p>) -> Option<Vec<(Formula, String)>> {
        let (Subject::Rel, Bound::Store(target, ..)) = (&f.subject, &f.bound) else {
            return None;
        };
        let ExprKind::Index { base, .. } = &target.kind else {
            return None;
        };
        let here = Env::default();
        let array = self.name_key(base, &here)?;
        // An element before a store is in the array's declared range, as
        // every element is (each store into it is checked or proved).
        let declared = self
            .fa
            .var_of(base)
            .and_then(|v| match self.fa.vars[v].kind {
                super::VarKind::Declared(iv) => iv,
                _ => None,
            });
        // The chain, the last store first: each store's positions, value,
        // and why.
        let mut chain: Vec<(Vec<Lin>, Lin, String)> = Vec::new();
        let mut link = Some(f);
        while let Some(Fact {
            bound: Bound::Store(target, value, _, next),
            ..
        }) = link
        {
            let ExprKind::Index { indices, .. } = &target.kind else {
                break;
            };
            let at: Option<Vec<Lin>> = indices
                .iter()
                .map(|x| self.tr(x, &here, Kind::Whole, 0))
                .collect();
            let (Some(at), Some(v)) = (at, self.value(value, &here)) else {
                break;
            };
            let why = format!(
                "`{}` was stored at `{}`{}",
                super::shown(value),
                super::shown(target),
                if chain.is_empty() {
                    String::new()
                } else {
                    format!(", {} store(s) before the last", chain.len())
                }
            );
            chain.push((at, v, why));
            link = next.as_deref();
        }
        let mut out = Vec::new();
        let reads: Vec<(Atom, Vec<Option<Lin>>)> = self
            .elements
            .iter()
            .filter(|(_, a, _)| *a == array)
            .map(|(r, _, xs)| (*r, xs.clone()))
            .collect();
        for (r, xs) in reads {
            let Some(xs) = xs.into_iter().collect::<Option<Vec<Lin>>>() else {
                continue;
            };
            // The element after each store, then before it: a new atom,
            // which the store before that one bears on in turn.
            let mut now = r;
            for (depth, (at, v, why)) in chain.iter().enumerate() {
                if at.len() != xs.len() {
                    break;
                }
                let old = format!("{}@before{}", self.keys[r as usize], depth + 1);
                let Some(old) = self.keyed(old, declared) else {
                    break;
                };
                match decide::read_over_write(now, &xs, at, v, old) {
                    Some(rule) => out.push((rule, why.clone())),
                    None => break,
                }
                now = old;
            }
        }
        Some(out)
    }
}

/// A name put in for its caller's expression, read as that expression
/// in the caller's scope; anything else as it is.
fn resolve<'a>(e: &'a Expr, env: &Env<'a>) -> (&'a Expr, Env<'a>) {
    if let ExprKind::Name(n) = &e.kind {
        if let Some(Val { expr: Some(x), .. }) = env.vals.get(&n.norm) {
            return (x, Env::default());
        }
    }
    (e, env.clone())
}

impl<'p> Fa<'p, '_> {
    /// Show `c` by the decision procedure, each name in `sub` standing
    /// for its expression (`callee`: the line is another routine's, a
    /// callee's `-- requires`). `Ok` with the reason and the certificate's
    /// block, or `Err` with why not.
    pub(super) fn decide_line(
        &self,
        c: &Expr,
        sub: &HashMap<String, &Expr>,
        facts: &[Fact<'p>],
        callee: bool,
    ) -> Result<(String, String), String> {
        let mut t = Tr::new(self, facts);
        let mut env = Env {
            vals: HashMap::new(),
            callee,
        };
        let mut names: Vec<&String> = sub.keys().collect();
        names.sort();
        for name in names {
            let arg = sub[name];
            let here = Env::default();
            let key = t.key(arg, &here, 0).unwrap_or_else(|| format!("?{name}"));
            let lin = t.value(arg, &here);
            env.vals.insert(
                name.clone(),
                Val {
                    key,
                    lin,
                    expr: Some(arg),
                },
            );
        }
        let goal = t
            .fm(c, &env, true, false, 0)
            .ok_or_else(|| "the decision procedure can't read it".to_string())?;
        let mut forms: Vec<(Formula, String)> = Vec::new();
        for f in facts {
            if let Some(x) = t.fact(f) {
                forms.push(x);
            }
        }
        // McCarthy's read-over-write rules (LN-861): each element of an
        // array the last store into it (a fact, while nothing it reads is
        // stored again) bears on, at the same position the value stored,
        // elsewhere the element before the store.
        for f in facts {
            if let Some(x) = t.stores(f) {
                forms.extend(x);
            }
        }
        // Ackermann's clause for each pair of calls of one function.
        let mut pairs = 0;
        let calls = t.calls.clone();
        for (i, (a, f, xs)) in calls.iter().enumerate() {
            for (b, g, ys) in &calls[i + 1..] {
                if f != g || xs.len() != ys.len() || pairs >= PAIRS {
                    continue;
                }
                let args: Option<Vec<(Lin, Lin)>> = xs
                    .iter()
                    .zip(ys)
                    .map(|(x, y)| Some((x.clone()?, y.clone()?)))
                    .collect();
                if let Some(cl) = args.and_then(|args| decide::congruence(*a, *b, &args)) {
                    pairs += 1;
                    for clause in cl {
                        forms.push((
                            Formula::Or(clause.into_iter().map(Formula::le).collect()),
                            format!("`{f}` gives equal results for equal arguments"),
                        ));
                    }
                }
            }
        }
        forms.append(&mut t.side);
        let mut hyps: Vec<Hyp> = Vec::new();
        for (f, why) in forms {
            let Some(clauses) = decide::cnf(&f, CLAUSES) else {
                continue;
            };
            for clause in clauses {
                hyps.push(Hyp {
                    clause,
                    why: why.clone(),
                    goal: false,
                });
            }
        }
        let denied = goal
            .not()
            .and_then(|n| decide::cnf(&n, CLAUSES))
            .ok_or_else(|| "the line is too large for the decision procedure".to_string())?;
        for clause in denied {
            hyps.push(Hyp {
                clause,
                why: "the line, denied".into(),
                goal: true,
            });
        }
        let proof = decide::refute(&hyps, &decide::LIMITS)?;
        Ok(certificate(&t.keys, &hyps, &proof))
    }
}

/// The reason for the report, and the certificate's block: only the
/// hypotheses the proof uses, renumbered, with the atoms they name.
fn certificate(keys: &[String], hyps: &[Hyp], proof: &Proof) -> (String, String) {
    fn used(p: &Proof, out: &mut Vec<usize>) {
        match p {
            Proof::Split { hyp, cases } => {
                out.push(*hyp);
                for c in cases {
                    used(c, out);
                }
            }
            Proof::Branch { cases, .. } => {
                for c in cases {
                    used(c, out);
                }
            }
            Proof::Leaf { steps, last } => {
                let mut src = |s: &Src| match s {
                    Src::Hyp(i) | Src::Case(i, _) => out.push(*i),
                    Src::Branch(..) | Src::Step(_) => {}
                };
                src(last);
                for s in steps {
                    match s {
                        decide::Step::Sum(parts) => parts.iter().for_each(|(s, _)| src(s)),
                        decide::Step::Cut(s, _) => src(s),
                    }
                }
            }
        }
    }
    let mut ids = Vec::new();
    used(proof, &mut ids);
    ids.sort_unstable();
    ids.dedup();
    let new_of = |i: usize| ids.binary_search(&i).unwrap_or(0);
    fn remap(p: &Proof, f: &dyn Fn(usize) -> usize) -> Proof {
        let src = |s: Src| match s {
            Src::Hyp(i) => Src::Hyp(f(i)),
            Src::Case(i, j) => Src::Case(f(i), j),
            other => other,
        };
        match p {
            Proof::Split { hyp, cases } => Proof::Split {
                hyp: f(*hyp),
                cases: cases.iter().map(|c| remap(c, f)).collect(),
            },
            Proof::Branch { id, lin, cases } => Proof::Branch {
                id: *id,
                lin: lin.clone(),
                cases: cases.iter().map(|c| remap(c, f)).collect(),
            },
            Proof::Leaf { steps, last } => Proof::Leaf {
                steps: steps
                    .iter()
                    .map(|s| match s {
                        decide::Step::Sum(parts) => decide::Step::Sum(
                            parts.iter().map(|(s, m)| (src(*s), m.clone())).collect(),
                        ),
                        decide::Step::Cut(s, d) => decide::Step::Cut(src(*s), d.clone()),
                    })
                    .collect(),
                last: src(*last),
            },
        }
    }
    let proof = remap(proof, &new_of);
    let mut atoms: Vec<Atom> = ids
        .iter()
        .flat_map(|&i| {
            hyps[i]
                .clause
                .iter()
                .flat_map(|l| l.terms.iter().map(|(a, _)| *a))
        })
        .collect();
    atoms.sort_unstable();
    atoms.dedup();
    let mut block = String::new();
    for a in &atoms {
        block.push_str(&format!("  atom a{a} {}\n", keys[*a as usize]));
    }
    let mut whys: Vec<&str> = Vec::new();
    for (n, &i) in ids.iter().enumerate() {
        let h = &hyps[i];
        let clause: Vec<String> = h.clause.iter().map(Lin::show).collect();
        let clause = if clause.is_empty() {
            "false".to_string()
        } else {
            clause.join(" or ")
        };
        block.push_str(&format!(
            "  {} h{} {clause}  ; {}\n",
            if h.goal { "goal" } else { "hyp" },
            n + 1,
            h.why
        ));
        if !h.goal && !whys.contains(&h.why.as_str()) {
            whys.push(&h.why);
        }
    }
    decide::write_proof(&proof, "  ", &mut block);
    let (leaves, steps) = decide::size(&proof);
    let from = match whys.len() {
        0 => "arithmetic alone".to_string(),
        1..=4 => whys.join(", "),
        n => format!("{}, and {} more", whys[..4].join(", "), n - 4),
    };
    let reason = format!(
        "by the decision procedure ({leaves} case{}, {steps} step{}), from {from}",
        if leaves == 1 { "" } else { "s" },
        if steps == 1 { "" } else { "s" },
    );
    (reason, block)
}

impl<'p> Fa<'p, '_> {
    /// Show `c` where `facts` are known: the fixed rules first, then the
    /// decision procedure. The reason and, for the latter, the
    /// certificate's block.
    fn show_line(
        &self,
        c: &Expr,
        sub: &HashMap<String, &Expr>,
        facts: &[Fact<'p>],
    ) -> Result<(String, Option<String>), String> {
        match self.holds(c, sub, facts) {
            Ok(p) => Ok((p, None)),
            Err(w) => match self.decide_line(c, sub, facts, false) {
                Ok((p, cert)) => Ok((p, Some(cert))),
                Err(v) => Err(format!("{w}; {v}")),
            },
        }
    }

    /// Written loop invariants (LN-807) and variables' predicates
    /// (LN-546), proved (prover phase 3). A loop's invariant where its one
    /// block first starts (what is known before the loop, and its arm's
    /// condition) and where it starts again after each `restart` (what is
    /// known there, and the condition again): by induction it holds at
    /// every start. A predicate after every store into its variable, the
    /// variable standing for the value stored. A development build checks
    /// both when it runs either way (L1023, L1025; R110).
    pub(super) fn decide_invariants(&self, report: &mut super::Report) {
        let fname = self
            .title
            .split_once(' ')
            .map_or(self.title.clone(), |(_, n)| n.to_string());
        let none: HashMap<String, &Expr> = HashMap::new();
        for ctx in &self.ctxs {
            let [block] = ctx.blocks.as_slice() else {
                continue;
            };
            let lines: Vec<&crate::ast::Proof> = block
                .loop_proofs()
                .filter(|p| p.kind == ProofKind::Invariant)
                .collect();
            for p in lines {
                let verdict = match &ctx.first {
                    None => Err("the loop isn't of one block entered by one arm".to_string()),
                    Some((first, cond)) => {
                        let mut places: Vec<Vec<Fact<'p>>> = vec![first.clone()];
                        for at in &ctx.restarts {
                            let mut f = at.clone();
                            if let Some(c) = cond {
                                let mut new = Vec::new();
                                self.facts_of(c, true, &mut new);
                                self.add_facts(new, &mut f);
                            }
                            places.push(f);
                        }
                        let mut whys = Vec::new();
                        let mut certs = Vec::new();
                        let mut bad = None;
                        for (k, f) in places.iter().enumerate() {
                            match self.show_line(&p.expr, &none, f) {
                                Ok((why, cert)) => {
                                    if !whys.contains(&why) {
                                        whys.push(why);
                                    }
                                    certs.extend(cert);
                                }
                                Err(w) => {
                                    let place = if k == 0 {
                                        "where the loop starts".to_string()
                                    } else {
                                        format!("after `restart` number {k}")
                                    };
                                    bad = Some(format!("{place}: {w}"));
                                    break;
                                }
                            }
                        }
                        match bad {
                            Some(w) => Err(w),
                            None => Ok((
                                format!(
                                    "where the loop starts and after each `restart`: {}",
                                    whys.join("; ")
                                ),
                                certs,
                            )),
                        }
                    }
                };
                let (proof, why, certificate) = match verdict {
                    Ok((p, certs)) => (
                        Some(p),
                        String::new(),
                        (!certs.is_empty()).then(|| certs.join(super::NEXT)),
                    ),
                    Err(w) => (None, w, None),
                };
                report.contracts.push(super::ContractEntry {
                    span: p.span,
                    kind: super::ContractKind::Invariant,
                    function: fname.clone(),
                    text: super::shown(&p.expr),
                    proof,
                    why,
                    certificate,
                });
            }
        }
        for &(v, p) in &self.predicates {
            let var = &self.vars[v];
            let mut verdict: Result<(Vec<String>, Vec<String>), String> =
                Ok((Vec::new(), Vec::new()));
            if var.sites.is_empty() {
                verdict = Err("no store into it is followed (a whole number's stores are)".into());
            }
            for &s in &var.sites {
                let site = &self.sites[s];
                let mut sub: HashMap<String, &Expr> = HashMap::new();
                sub.insert(var.name.norm.clone(), site.value);
                verdict = match (verdict, self.show_line(&p.expr, &sub, &site.facts)) {
                    (Ok((mut whys, mut certs)), Ok((why, cert))) => {
                        if !whys.contains(&why) {
                            whys.push(why);
                        }
                        certs.extend(cert);
                        Ok((whys, certs))
                    }
                    (Err(w), _) | (_, Err(w)) => Err(w),
                };
            }
            let (proof, why, certificate) = match verdict {
                Ok((whys, certs)) => (
                    Some(format!("after every store: {}", whys.join("; "))),
                    String::new(),
                    (!certs.is_empty()).then(|| certs.join(super::NEXT)),
                ),
                Err(w) => (None, w, None),
            };
            report.contracts.push(super::ContractEntry {
                span: p.span,
                kind: super::ContractKind::Predicate,
                function: var.name.text.clone(),
                text: super::shown(&p.expr),
                proof,
                why,
                certificate,
            });
        }
    }
}
