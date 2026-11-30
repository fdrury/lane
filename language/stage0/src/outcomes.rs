//! Outcomes (R38) after checking: each outcome becomes a record and a
//! choice, so the unit checker, the VM, and the native back end see
//! only constructs they already run.
//!
//! `outcome parsed_line { WIRE__PARSED_LINE gives instruction__instruction,
//! MALFORMED__PARSED_LINE, }` becomes the choice `parsed_line member` (its
//! members are the outcome's members) and the record `parsed_line`, whose
//! first field, `member__parsed_line member`, holds the member, followed by
//! one field per payload. Neither name can be written in Lane (they hold a
//! space), so they never meet a program's own names.
//! - `WIRE__PARSED_LINE(x)` becomes `parsed_line { member := WIRE__PARSED_LINE,
//!   instruction__instruction := x }`, and `MALFORMED__PARSED_LINE` the
//!   literal with the member alone. The other payload fields are left out:
//!   every engine starts them empty (null, or zero bytes natively), and the
//!   checker allows a payload to be read only in its own member's branch.
//! - `on line__parsed_line { ... }` acts on `line__parsed_line.member`.
//! - A payload read, `line__parsed_line.instruction__instruction`, is
//!   already a field read.
//!
//! So an outcome holds its member and every payload (stage 0 doesn't
//! overlap them, as the planned layout of tag plus largest payload will).

use std::collections::HashMap;

use crate::ast::*;
use crate::names;
use crate::walk::{self, VisitMut};

struct Info {
    /// The record's name, as declared.
    name: Name,
    /// The field that holds the member.
    tag: Name,
}

struct Lower {
    /// Outcomes by lowercased name.
    outcomes: HashMap<String, Info>,
    /// Each member: its outcome and its payloads' names.
    members: HashMap<String, (String, Vec<Name>)>,
}

fn hidden(text: String, span: crate::span::Span) -> Name {
    Name {
        id: crate::ast::NodeId::NONE,
        norm: text.to_ascii_lowercase(),
        text,
        span,
    }
}

/// Lower every outcome of `program` (its own items; imported items were
/// lowered in their module).
pub fn lower(program: &mut Program) {
    let mut lower = Lower {
        outcomes: HashMap::new(),
        members: HashMap::new(),
    };
    for item in &program.items {
        if let Item::Outcome(o) = item {
            if lower.outcomes.contains_key(&o.name.norm) {
                continue;
            }
            let tag = hidden(format!("member__{} member", o.name.norm), o.name.span);
            lower.outcomes.insert(
                o.name.norm.clone(),
                Info {
                    name: o.name.clone(),
                    tag,
                },
            );
            for m in &o.members {
                lower.members.entry(m.name.norm.clone()).or_insert((
                    o.name.norm.clone(),
                    m.payloads.iter().map(|p| p.name.clone()).collect(),
                ));
            }
        }
    }
    if lower.outcomes.is_empty() {
        return;
    }
    let items = std::mem::take(&mut program.items);
    for item in items {
        let Item::Outcome(o) = item else {
            program.items.push(item);
            continue;
        };
        let tag = lower.outcomes[&o.name.norm].tag.clone();
        program.items.push(Item::Choice(ChoiceDecl {
            name: hidden(format!("{} member", o.name.text), o.name.span),
            members: o.members.iter().map(|m| m.name.clone()).collect(),
            ordered: false,
            file: o.file.clone(),
            span: o.span,
        }));
        let mut fields = vec![FieldDecl {
            span: tag.span,
            name: tag,
            dims: Vec::new(),
            names: Vec::new(),
            range: None,
            delta: None,
        }];
        for p in o.members.iter().flat_map(|m| &m.payloads) {
            fields.push(FieldDecl {
                span: p.name.span,
                name: p.name.clone(),
                dims: p.dims.clone(),
                names: p.names.clone(),
                // A whole-number payload keeps its range (R22).
                range: p.range.clone(),
                // A fixed-point payload keeps its delta (LN-108).
                delta: p.delta.clone(),
            });
        }
        program.items.push(Item::Record(RecordDecl {
            name: o.name,
            fields,
            file: o.file,
            span: o.span,
        }));
    }
    walk::walk_items(&mut lower, &mut program.items);
}

impl Lower {
    /// The outcome a path names by its last name's unit
    /// (`line__parsed_line`, `state.line__parsed_line`).
    fn outcome_of(&self, e: &Expr) -> Option<&Info> {
        let norm = match &e.kind {
            ExprKind::Name(n) => &n.norm,
            ExprKind::Field { field, .. } => &field.norm,
            _ => return None,
        };
        self.outcomes.get(names::unit(norm)?)
    }

    /// The record literal for `member`, with its payloads, if any.
    fn literal(&self, member: &Name, payloads: Vec<Expr>, span: crate::span::Span) -> Expr {
        let (outcome, payload_names) = &self.members[&member.norm];
        let info = &self.outcomes[outcome];
        let mut fields = vec![FieldInit {
            name: info.tag.clone(),
            init: Init::Expr(Expr {
                id: crate::ast::NodeId::NONE,
                kind: ExprKind::Name(member.clone()),
                span,
            }),
            span,
        }];
        for (p, value) in payload_names.iter().zip(payloads) {
            fields.push(FieldInit {
                name: p.clone(),
                init: Init::Expr(value),
                span,
            });
        }
        Expr {
            id: crate::ast::NodeId::NONE,
            kind: ExprKind::RecordLit {
                ty: Name {
                    span,
                    ..info.name.clone()
                },
                fields,
                close: span,
            },
            span,
        }
    }
}

impl VisitMut for Lower {
    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        let span = e.span;
        let lowered = match &mut e.kind {
            ExprKind::Name(n) if self.members.contains_key(&n.norm) => {
                Some(self.literal(&n.clone(), Vec::new(), span))
            }
            ExprKind::Call { callee, args } if self.members.contains_key(&callee.norm) => {
                let payloads = std::mem::take(args);
                Some(self.literal(&callee.clone(), payloads, span))
            }
            _ => None,
        };
        if let Some(l) = lowered {
            *e = l;
        }
    }

    fn stmt(&mut self, s: &mut Stmt) {
        walk::walk_stmt(self, s);
        if let StmtKind::On { value, .. } = &mut s.kind {
            if let Some(info) = self.outcome_of(value) {
                let tag = info.tag.clone();
                let span = value.span;
                let base = std::mem::replace(
                    value,
                    Expr {
                        id: crate::ast::NodeId::NONE,
                        kind: ExprKind::Null,
                        span,
                    },
                );
                *value = Expr {
                    id: crate::ast::NodeId::NONE,
                    kind: ExprKind::Field {
                        base: Box::new(base),
                        field: Name { span, ..tag },
                    },
                    span,
                };
            }
        }
    }
}
