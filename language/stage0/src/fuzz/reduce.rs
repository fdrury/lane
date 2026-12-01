//! Delta reduction of a failing program, and the repair of stores the
//! checker finds always out of range.
//!
//! The reducer tries one change at a time and keeps it while the program
//! still checks cleanly and still fails the same way (`still`): drop a
//! routine, a constant, a statement or declaration (with everything
//! inside it), an `if` arm or `else`; then replace an expression by one of
//! its parts or by `0`, `1`, `false`, or `true`. It repeats until no change
//! helps, or until its time is up.

use std::time::{Duration, Instant};

use super::gen::{lit, Block, Ctx, Init, Pos, Prog, E, S};

/// Visit every block in order (a block before the blocks inside it)
/// until `f` says to stop; gives whether it stopped.
fn visit_blocks(b: &mut Block, f: &mut dyn FnMut(&mut Block) -> bool) -> bool {
    if f(b) {
        return true;
    }
    for s in b.decls.iter_mut().chain(b.stmts.iter_mut()) {
        if let S::Ctx { body, .. } = s {
            let stop = match body {
                Ctx::Block(x) | Ctx::For(_, _, x) => visit_blocks(x, f),
                Ctx::If(arms, otherwise) => {
                    arms.iter_mut().any(|(_, x)| visit_blocks(x, f))
                        || otherwise.as_mut().is_some_and(|x| visit_blocks(x, f))
                }
                Ctx::On(_, branches) => branches.iter_mut().any(|(_, x)| visit_blocks(x, f)),
            };
            if stop {
                return true;
            }
        }
    }
    false
}

fn visit_prog(p: &mut Prog, f: &mut dyn FnMut(&mut Block) -> bool) -> bool {
    p.routines.iter_mut().any(|r| visit_blocks(&mut r.body, f))
}

/// Remove the `k`-th statement or declaration (counting every block in
/// order); false when there are fewer.
fn remove_stmt(p: &mut Prog, mut k: usize) -> bool {
    visit_prog(p, &mut |b| {
        let n = b.decls.len() + b.stmts.len();
        if k < n {
            if k < b.decls.len() {
                b.decls.remove(k);
            } else {
                b.stmts.remove(k - b.decls.len());
            }
            return true;
        }
        k -= n;
        false
    })
}

/// Empty the `k`-th block but for its last statement: `None` when there
/// are fewer blocks, `Some(false)` when it has nothing to remove.
fn clear_block(p: &mut Prog, mut k: usize) -> Option<bool> {
    let mut result = None;
    visit_prog(p, &mut |b| {
        if k > 0 {
            k -= 1;
            return false;
        }
        let n = b.decls.len() + b.stmts.len();
        result = Some(n > 1);
        if n > 1 {
            b.decls.clear();
            let last = b.stmts.pop();
            b.stmts.clear();
            b.stmts.extend(last);
        }
        true
    });
    result
}

/// Remove the `k`-th `if` arm or `else` (of a context with more than
/// one arm, or an `else`).
fn remove_arm(p: &mut Prog, mut k: usize) -> bool {
    visit_prog(p, &mut |b| {
        for s in b.stmts.iter_mut() {
            if let S::Ctx {
                body: Ctx::If(arms, otherwise),
                ..
            } = s
            {
                let n = arms.len() + usize::from(otherwise.is_some());
                if n < 2 {
                    continue;
                }
                if k < n {
                    if k < arms.len() {
                        arms.remove(k);
                    } else {
                        *otherwise = None;
                    }
                    return true;
                }
                k -= n;
            }
        }
        false
    })
}

/// Every expression root of a statement.
fn stmt_exprs(s: &mut S) -> Vec<&mut E> {
    fn init(i: &mut Init) -> Vec<&mut E> {
        match i {
            Init::E(e) | Init::Fill(e) => vec![e],
            Init::List(xs) => xs.iter_mut().collect(),
            Init::Rec(_, fs) => fs.iter_mut().map(|(_, e)| e).collect(),
        }
    }
    match s {
        S::Decl { init: Some(i), .. } => init(i),
        S::Decl { init: None, .. } | S::Comment(_) => vec![],
        S::Assign { place, value, .. } => {
            let mut v = vec![place];
            v.extend(init(value));
            v
        }
        S::Write { value, .. } | S::Discard { value, .. } => vec![value],
        S::Call { args, .. } => args.iter_mut().collect(),
        S::Exit { value, guard, .. } => value.iter_mut().chain(guard.iter_mut()).collect(),
        S::Ctx { body, .. } => match body {
            Ctx::Block(_) => vec![],
            Ctx::If(arms, _) => arms.iter_mut().map(|(c, _)| c).collect(),
            Ctx::For(_, over, _) => vec![over],
            Ctx::On(subject, _) => vec![subject],
        },
    }
}

/// Apply `f` to the `k`-th expression node of the program (in
/// pre-order); false when there are fewer.
fn with_expr(p: &mut Prog, k: usize, f: &mut dyn FnMut(&mut E)) -> bool {
    fn walk(e: &mut E, k: &mut usize, f: &mut dyn FnMut(&mut E)) -> bool {
        // A loop's bound, `loop_x.restarts() < N`, is left alone: made
        // `true`, or `0 < N`, the loop would never end.
        if let E::Bin("<" | "<=", a, _) = e {
            if matches!(a.as_ref(), E::Raw(s) if s.ends_with(".restarts()")) {
                return false;
            }
        }
        if *k == 0 {
            f(e);
            return true;
        }
        *k -= 1;
        e.children_mut().into_iter().any(|c| walk(c, k, f))
    }
    let mut k = k;
    visit_prog(p, &mut |b| {
        for s in b.decls.iter_mut().chain(b.stmts.iter_mut()) {
            for e in stmt_exprs(s) {
                if walk(e, &mut k, f) {
                    return true;
                }
            }
        }
        false
    })
}

/// Simpler expressions that could stand for `e`.
fn simpler(e: &E) -> Vec<E> {
    let mut out: Vec<E> = Vec::new();
    for c in e.children() {
        if !matches!(c, E::Raw(s) if s == "all") {
            out.push(c.clone());
        }
    }
    for s in ["0", "1__count_i", "false", "true"] {
        out.push(E::raw(s));
    }
    out.retain(|c| c != e && c.render().len() < e.render().len().max(2) + 1);
    out.dedup();
    out
}

/// Reduce `prog` while `still` holds (it is true of `prog`), for at most
/// `time`. Gives the smallest program found, and how many candidates
/// were tried.
pub fn reduce(prog: Prog, still: &mut dyn FnMut(&Prog) -> bool, time: Duration) -> (Prog, usize) {
    let start = Instant::now();
    let mut best = prog;
    let mut tried = 0;
    let mut try_it = |cand: Prog, best: &mut Prog, tried: &mut usize| -> bool {
        *tried += 1;
        if still(&cand) {
            *best = cand;
            true
        } else {
            false
        }
    };
    loop {
        let before = best.render().len();
        // Whole blocks first: all but a block's last statement.
        let mut k = 0;
        loop {
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut cand = best.clone();
            match clear_block(&mut cand, k) {
                None => break,
                Some(false) => k += 1,
                Some(true) => {
                    if !try_it(cand, &mut best, &mut tried) {
                        k += 1;
                    }
                }
            }
        }
        // Statements and declarations, then arms.
        let mut k = 0;
        loop {
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut cand = best.clone();
            if !remove_stmt(&mut cand, k) {
                break;
            }
            if !try_it(cand, &mut best, &mut tried) {
                k += 1;
            }
        }
        let mut k = 0;
        loop {
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut cand = best.clone();
            if !remove_arm(&mut cand, k) {
                break;
            }
            if !try_it(cand, &mut best, &mut tried) {
                k += 1;
            }
        }
        // Routines other than `main`, last first (later ones call earlier).
        let mut k = best.routines.len().saturating_sub(1);
        while k > 0 {
            k -= 1;
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut cand = best.clone();
            cand.routines.remove(k);
            try_it(cand, &mut best, &mut tried);
        }
        // Constants nothing uses any more.
        let mut k = 0;
        while k < best.consts.len() {
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut cand = best.clone();
            cand.consts.remove(k);
            if !try_it(cand, &mut best, &mut tried) {
                k += 1;
            }
        }
        // Expressions.
        let mut k = 0;
        loop {
            if start.elapsed() > time {
                return (best, tried);
            }
            let mut probe = best.clone();
            let mut node = None;
            if !with_expr(&mut probe, k, &mut |e| node = Some(e.clone())) {
                break;
            }
            let node = node.unwrap();
            let mut changed = false;
            for c in simpler(&node) {
                let mut cand = best.clone();
                with_expr(&mut cand, k, &mut |e| *e = c.clone());
                if try_it(cand, &mut best, &mut tried) {
                    changed = true;
                    break;
                }
            }
            if !changed {
                k += 1;
            }
        }
        if best.render().len() >= before {
            return (best, tried);
        }
    }
}

/// Clamp each store the checker found always outside its range (L0724),
/// and bring inside its array each view the checker found always past it
/// (L0726): the checker's intervals are sharper than the generator's in
/// places. `errors` are the check errors of `prog` as rendered; gives how
/// many stores and views were repaired.
pub fn repair(prog: &mut Prog, errors: &[crate::diag::Diagnostic]) -> usize {
    let (text, ids) = prog.render_with_lines();
    let lines: Vec<&str> = text.lines().collect();
    // The statement, the expression as shown, which occurrence of that
    // text in the statement it is, and the range (`None`: a view).
    let mut fixes: Vec<(u32, String, usize, Option<(i128, i128)>)> = Vec::new();
    for d in errors {
        let fixable = matches!(d.code, "L0724" | "L0726" | "L0727");
        if !fixable || d.file.is_some() || d.span.line != d.span.end_line {
            continue;
        }
        let Some(line) = lines.get(d.span.line as usize - 1) else {
            continue;
        };
        let (a, b) = (d.span.col as usize - 1, d.span.end_col as usize - 1);
        let Some(shown) = line.get(a..b) else {
            continue;
        };
        let range = if d.code == "L0726" {
            None
        } else if d.code == "L0727" {
            // A divisor always 0 (LN-1487) becomes 1: `Some((1, 1))`
            // clamps it there.
            Some((1, 1))
        } else {
            let Some(range) = d.message.rsplit_once("and the range is ") else {
                continue;
            };
            let Some((lo, hi)) = range.1.split_once(" to ") else {
                continue;
            };
            let (Ok(lo), Ok(hi)) = (lo.trim().parse::<i128>(), hi.trim().parse::<i128>()) else {
                continue;
            };
            Some((lo, hi))
        };
        let at = d.span.line as usize - 1;
        let id = ids.get(at).copied().unwrap_or(0);
        if id == 0 {
            continue;
        }
        let mut before: usize = (0..at)
            .filter(|&k| ids[k] == id)
            .map(|k| lines[k].matches(shown).count())
            .sum();
        before += line[..a].matches(shown).count();
        // The text names a loop `loop_c7`; the program, which names its
        // contexts before it knows which loop, `context_c7` (`name_loops`).
        let mut unnamed = shown
            .replace("loop_c", "context_c")
            .replace("loop_w", "context_w");
        // A divisor's span takes in its parentheses; the expression
        // renders without them (L0727).
        while d.code == "L0727"
            && unnamed.starts_with('(')
            && unnamed.ends_with(')')
            && balanced(&unnamed[1..unnamed.len() - 1])
        {
            unnamed = unnamed[1..unnamed.len() - 1].to_string();
        }
        fixes.push((id, unnamed, before, range));
    }
    let mut done = 0;
    for (id, shown, nth, range) in fixes {
        let bounds = range.map(|(lo, hi)| (constant(prog, lo), constant(prog, hi)));
        visit_prog(prog, &mut |b| {
            for s in b.decls.iter_mut().chain(b.stmts.iter_mut()) {
                if stmt_id(s) != Some(id) {
                    continue;
                }
                let mut nth = nth;
                for root in stmt_exprs(s) {
                    if replace_shown(root, &shown, &mut nth, bounds.as_ref()) {
                        done += 1;
                        break;
                    }
                }
            }
            false
        });
    }
    done
}

fn stmt_id(s: &S) -> Option<u32> {
    match s {
        S::Decl { id, .. }
        | S::Assign { id, .. }
        | S::Write { id, .. }
        | S::Call { id, .. }
        | S::Discard { id, .. }
        | S::Exit { id, .. }
        | S::Ctx { id, .. } => Some(*id),
        S::Comment(_) => None,
    }
}

/// Clamp the `nth` subexpression (in order) shown as `shown` between
/// `bounds`; or, with no bounds, make that view take the first element
/// of each dimension it indexes and one of each it keeps.
fn replace_shown(e: &mut E, shown: &str, nth: &mut usize, bounds: Option<&(E, E)>) -> bool {
    if e.render() == shown && *nth > 0 {
        *nth -= 1;
        return false;
    }
    if e.render() == shown {
        match (bounds, &mut *e) {
            (Some((lo, hi)), _) => {
                let inner = std::mem::replace(e, E::raw("0"));
                *e = E::Call(
                    "minimum".into(),
                    vec![
                        E::Call("maximum".into(), vec![inner, lo.clone()]),
                        hi.clone(),
                    ],
                );
            }
            (None, E::Index(_, parts)) => {
                // A view of one element, or of none when it already is one:
                // an array a function is only ever passed empty has no
                // element to view (seed 1604).
                for p in parts.iter_mut().filter(|p| p.pos != Pos::All) {
                    let one = p.pos == Pos::First(None)
                        && p.len.as_deref() == Some(&E::raw("1__count_i"));
                    p.pos = Pos::First(None);
                    if p.len.is_some() {
                        p.len = Some(Box::new(E::raw(if one { "0" } else { "1__count_i" })));
                    }
                }
            }
            (None, _) => return false,
        }
        return true;
    }
    e.children_mut()
        .into_iter()
        .any(|c| replace_shown(c, shown, nth, bounds))
}

/// A module constant holding `v` (made if there is none).
fn constant(prog: &mut Prog, v: i128) -> E {
    if v == 0 || v == 1 {
        return E::raw(lit(v));
    }
    let text = lit(v);
    if let Some((n, _)) = prog.consts.iter().find(|(_, t)| *t == text) {
        return E::raw(n.clone());
    }
    let mut n = prog.consts.len() + 1;
    while prog
        .consts
        .iter()
        .any(|(c, _)| *c == format!("KR{n}__COUNT_I"))
    {
        n += 1;
    }
    let name = format!("KR{n}__COUNT_I");
    prog.consts.push((name.clone(), text));
    E::raw(name)
}

/// Whether every `(` in `s` closes, in order, within it.
fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if depth < 0 {
            return false;
        }
    }
    depth == 0
}
