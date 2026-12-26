//! A pattern named by a constant (`line__text.find_basic(WORD__TEXT)`)
//! becomes the constant's literal before checking, so the checker, the
//! engines and native code each see the pattern itself, known when
//! compiling (LN-476). The literal keeps its own place in the source, so
//! an error in the pattern points into the constant's value. A constant
//! is followed through others (`constant A__TEXT := B__TEXT;`), within
//! its function and the module's constants; a name given two different
//! values there is left alone, and the checker says the pattern isn't
//! known (L1223).

use std::collections::HashMap;

use crate::ast::*;
use crate::builtins::Method;
use crate::walk::{self, VisitMut};

/// What a constant is: a literal, or another name.
#[derive(Clone)]
enum Value {
    Literal(String, crate::span::Span),
    Name(String),
    /// Two different values under one name.
    Ambiguous,
}

#[derive(Default, Clone)]
struct Constants(HashMap<String, Value>);

impl Constants {
    fn add(&mut self, d: &Decl) {
        if !d.is_const {
            return;
        }
        let value = match &d.init {
            Some(Init::Expr(Expr {
                kind: ExprKind::Str(s),
                span,
                ..
            })) => Value::Literal(s.clone(), *span),
            Some(Init::Expr(Expr {
                kind: ExprKind::Name(n),
                ..
            })) => Value::Name(n.norm.clone()),
            _ => return,
        };
        let entry = self.0.entry(d.name.norm.clone()).or_insert(value.clone());
        let same = match (&*entry, &value) {
            (Value::Literal(a, _), Value::Literal(b, _)) => a == b,
            (Value::Name(a), Value::Name(b)) => a == b,
            _ => false,
        };
        if !same {
            *entry = Value::Ambiguous;
        }
    }

    /// The literal `norm` names, following names at most as many times as
    /// there are constants.
    fn literal(&self, norm: &str) -> Option<(String, crate::span::Span)> {
        let mut at = norm.to_string();
        for _ in 0..=self.0.len() {
            match self.0.get(&at)? {
                Value::Literal(s, span) => return Some((s.clone(), *span)),
                Value::Name(n) => at.clone_from(n),
                Value::Ambiguous => return None,
            }
        }
        None
    }
}

/// Collects the constants declared in a function's blocks.
struct Collect<'c>(&'c mut Constants);

impl VisitMut for Collect<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        if let StmtKind::Decl(d) = &s.kind {
            self.0.add(d);
        }
        walk::walk_stmt(self, s);
    }
}

/// Puts each pattern's literal in place of the constant naming it.
struct Replace<'c>(&'c Constants);

impl VisitMut for Replace<'_> {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        let ExprKind::MethodCall { method, args, .. } = &mut e.kind else {
            return;
        };
        if Method::find(&method.norm)
            .and_then(Method::pattern)
            .is_none()
        {
            return;
        }
        let Some(arg) = args.first_mut() else {
            return;
        };
        let ExprKind::Name(n) = &arg.kind else {
            return;
        };
        if let Some((text, span)) = self.0.literal(&n.norm) {
            arg.kind = ExprKind::Str(text);
            arg.span = span;
        }
    }
}

pub fn resolve(program: &mut Program) {
    let mut module = Constants::default();
    for item in &program.items {
        if let Item::Decl(d) = item {
            module.add(d);
        }
    }
    for item in &mut program.items {
        if let Item::Function(f) = item {
            let mut all = module.clone();
            Collect(&mut all).visit_function(f);
            Replace(&all).visit_function(f);
        }
    }
}

trait VisitFunction: VisitMut + Sized {
    fn visit_function(&mut self, f: &mut Function) {
        walk::walk_function(self, f);
    }
}

impl<V: VisitMut> VisitFunction for V {}
