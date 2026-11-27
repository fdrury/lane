//! Bounded recursion (R5, LN-065, LN-550): which routines call each other
//! in a cycle, and how deep each cycle may go.
//!
//! A routine may recurse, directly or through others, only when every
//! routine in the cycle states `-- recursion <= N;` and a `-- decreases`
//! measure (the checker, L0619, L0940, L0941). The cycles are the call
//! graph's strongly connected components that hold a cycle: one routine
//! that calls itself, or several that reach each other. A cycle shares one
//! depth: at most `N` calls nested below the first, so at most `N + 1` of
//! its frames are on the stack at once. Every engine reads the cycles from
//! here: the ranges prove each recursive call's measure and the depth
//! (`ranges.rs`), the IR checks them when a development build runs
//! (`ir/lower.rs`, L1040, L1041), and native code sizes the stack from
//! them (`native/codegen.rs`).

use std::collections::{BTreeSet, HashMap};

use crate::ast::{Expr, ExprKind, Function, Item, Program};
use crate::walk::{self, VisitMut};

/// The cycles of a program's call graph.
#[derive(Debug, Clone, Default)]
pub struct Cycles {
    /// Each cycle: its routines' normalized names, in the program's order.
    pub cycles: Vec<Vec<String>>,
    /// The cycle each recursive routine is in, by normalized name.
    pub of: HashMap<String, usize>,
}

impl Cycles {
    /// The cycle of the routine `norm`, if it recurses.
    pub fn cycle_of(&self, norm: &str) -> Option<usize> {
        self.of.get(norm).copied()
    }

    /// Do `a` and `b` call each other (or is `a` == `b`, recursive)?
    pub fn same(&self, a: &str, b: &str) -> bool {
        matches!((self.of.get(a), self.of.get(b)), (Some(x), Some(y)) if x == y)
    }
}

/// The cycles of a call graph: `calls` gives each routine's callees (any
/// name not in `order` is ignored); `order` lists the routines, so the
/// result doesn't depend on hashing.
pub fn cycles_of(order: &[String], calls: &HashMap<String, Vec<String>>) -> Cycles {
    // Tarjan's algorithm, with an explicit stack (the compiler's own
    // stack must not depend on the program's call depth).
    let index_of: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(k, n)| (n.as_str(), k))
        .collect();
    let succ: Vec<Vec<usize>> = order
        .iter()
        .map(|n| {
            let set: BTreeSet<usize> = calls
                .get(n)
                .map(|v| {
                    v.iter()
                        .filter_map(|c| index_of.get(c.as_str()).copied())
                        .collect()
                })
                .unwrap_or_default();
            set.into_iter().collect()
        })
        .collect();
    let n = order.len();
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0usize; n];
    let mut on_stack = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut next = 0usize;
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        // (node, position in its successors)
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on_stack[root] = true;
        while let Some(&(v, at)) = work.last() {
            if at < succ[v].len() {
                let w = succ[v][at];
                if let Some(top) = work.last_mut() {
                    top.1 += 1;
                }
                if index[w] == usize::MAX {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on_stack[w] = true;
                    work.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut comp = Vec::new();
                while let Some(w) = stack.pop() {
                    on_stack[w] = false;
                    comp.push(w);
                    if w == v {
                        break;
                    }
                }
                let cyclic = comp.len() > 1 || succ[v].contains(&v);
                if cyclic {
                    comp.sort_unstable();
                    comps.push(comp);
                }
            }
        }
    }
    comps.sort_unstable();
    let mut out = Cycles::default();
    for comp in comps {
        let k = out.cycles.len();
        let names: Vec<String> = comp.iter().map(|&i| order[i].clone()).collect();
        for name in &names {
            out.of.insert(name.clone(), k);
        }
        out.cycles.push(names);
    }
    out
}

/// The routines each routine of `funcs` calls: by a call, a method call
/// (R85), or by naming one (an array operation's function, `xs.each(f)`).
/// Proof lines count: a development build runs them (R110 keeps the
/// same calls in every build's call graph).
pub fn calls_of<'a>(
    funcs: impl Iterator<Item = &'a Function>,
) -> (Vec<String>, HashMap<String, Vec<String>>) {
    struct Collect(Vec<String>);
    impl VisitMut for Collect {
        fn expr(&mut self, e: &mut Expr) {
            match &e.kind {
                ExprKind::Call { callee, .. } => self.0.push(callee.norm.clone()),
                ExprKind::MethodCall { method, .. } => self.0.push(method.norm.clone()),
                ExprKind::Name(n) => self.0.push(n.norm.clone()),
                _ => {}
            }
            walk::walk_expr(self, e);
        }
    }
    let mut order = Vec::new();
    let mut calls: HashMap<String, Vec<String>> = HashMap::new();
    for f in funcs {
        let mut c = Collect(Vec::new());
        walk::walk_function(&mut c, &mut f.clone());
        order.push(f.name.norm.clone());
        calls.entry(f.name.norm.clone()).or_default().extend(c.0);
    }
    (order, calls)
}

/// The cycles of a program's own routines (not the imported ones, which
/// were checked in their modules and can't call back into the program).
pub fn of_program(program: &Program) -> Cycles {
    let funcs = program.items.iter().filter_map(|i| match i {
        Item::Function(f) => Some(f),
        _ => None,
    });
    let (order, calls) = calls_of(funcs);
    cycles_of(&order, &calls)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &str)], nodes: &[&str]) -> Cycles {
        let order: Vec<String> = nodes.iter().map(|s| s.to_string()).collect();
        let mut calls: HashMap<String, Vec<String>> = HashMap::new();
        for (a, b) in edges {
            calls.entry(a.to_string()).or_default().push(b.to_string());
        }
        cycles_of(&order, &calls)
    }

    #[test]
    fn finds_direct_and_mutual_cycles_only() {
        let c = graph(
            &[("a", "a"), ("b", "c"), ("c", "b"), ("c", "d"), ("e", "f")],
            &["a", "b", "c", "d", "e", "f"],
        );
        assert_eq!(
            c.cycles,
            vec![vec!["a".to_string()], vec!["b".into(), "c".into()]]
        );
        assert!(c.same("b", "c"));
        assert!(!c.same("a", "b"));
        assert_eq!(c.cycle_of("d"), None);
        assert_eq!(c.cycle_of("e"), None);
    }

    #[test]
    fn a_long_chain_needs_no_deep_stack() {
        let names: Vec<String> = (0..100_000).map(|k| format!("f{k}")).collect();
        let mut calls: HashMap<String, Vec<String>> = HashMap::new();
        for k in 0..names.len() - 1 {
            calls.insert(names[k].clone(), vec![names[k + 1].clone()]);
        }
        calls.insert(names[names.len() - 1].clone(), vec![names[0].clone()]);
        let c = cycles_of(&names, &calls);
        assert_eq!(c.cycles.len(), 1);
        assert_eq!(c.cycles[0].len(), names.len());
    }
}
