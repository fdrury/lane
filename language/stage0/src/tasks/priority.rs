//! Priorities (LN-506, LN-1512): every interrupt above every task, then the
//! shorter deadline first. Two of one class with one deadline are an error
//! (L1270) unless the bakery orders them: `above: throttle_actuator,` in
//! the block of the one that comes first. `above` names a task of the
//! same program, class, and deadline, and never makes a loop (L1271).
//!
//! How others state priority: ARINC 653 gives each process a base
//! priority number when it is created, OSEK and AUTOSAR give each task an
//! `OsTaskPriority` number in the configuration, and Ravenscar gives each
//! task a `Priority` aspect. All three let two tasks share a number and
//! serve them first in, first out, so the order between them is decided
//! while running. Lane computes priorities from deadlines and writes only
//! the order between equals, as a relation that names the other task: it
//! reads where it is written, needs no renumbering when a task is added,
//! and leaves no tie to be broken by when a job happened to arrive.

use std::collections::HashMap;

use super::wiring::TaskPlan;
use crate::bakery;
use crate::diag::Diagnostic;

/// Give each task its priority, 0 the highest; the order's errors.
/// `blocks` are the program's bakery blocks and `tasks` their plans, one
/// for one; `file` is the bakery's.
pub(super) fn assign(
    blocks: &[(usize, &bakery::Task)],
    tasks: &mut [TaskPlan],
    file: &str,
    program: &str,
) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    let mut report = |code: &'static str, span, message: String, help: String| {
        let mut d = Diagnostic::error(code, span, message).with_help(help);
        d.file = Some(file.to_string());
        diags.push(d);
    };
    let by_name: HashMap<&str, usize> = blocks
        .iter()
        .enumerate()
        .map(|(k, (_, t))| (t.name.value.as_str(), k))
        .collect();
    let deadline = |k: usize| {
        let d = &blocks[k].1.deadline;
        format!(
            "{}__{}_i",
            crate::lexer::show_int(&d.count.to_string()),
            d.unit
        )
    };
    let class = |k: usize| {
        if tasks[k].interrupt {
            "interrupt"
        } else {
            "task"
        }
    };
    // Each task's `above`, where it names one it can order (L1271).
    let mut above: Vec<Option<usize>> = vec![None; blocks.len()];
    for (k, (_, t)) in blocks.iter().enumerate() {
        let Some(a) = &t.above else { continue };
        let me = &t.name.value;
        let problem = match by_name.get(a.value.as_str()) {
            None => Some((
                format!("`{me}` is above `{}`, which is no task, interrupt, or health step of program `{program}`", a.value),
                "`above` names another task, interrupt, or health step of the same program, with the same deadline".to_string(),
            )),
            Some(&j) if j == k => Some((
                format!("`{me}` is above itself"),
                "`above` names the other task of the same deadline, the one this task comes before".to_string(),
            )),
            Some(&j) if tasks[j].interrupt != tasks[k].interrupt => Some((
                format!("`{me}` is {} and `{}` {}, and every interrupt is above every task already", if tasks[k].interrupt { "an interrupt" } else { "a task" }, a.value, if tasks[j].interrupt { "an interrupt" } else { "a task" }),
                "`above` orders two of one deadline and one class: remove it (LN-506)".to_string(),
            )),
            Some(&j) if tasks[j].deadline != tasks[k].deadline => Some((
                format!("`{me}`'s deadline is {} and `{}`'s {}, so their deadlines order them already", deadline(k), a.value, deadline(j)),
                "the shorter deadline comes first (LN-506); `above` orders only two with one deadline: remove it".to_string(),
            )),
            Some(&j) => {
                above[k] = Some(j);
                None
            }
        };
        if let Some((message, help)) = problem {
            report("L1271", a.span, message, help);
        }
    }
    // A loop, reported once, where its first member in the bakery is.
    let mut in_loop = vec![false; blocks.len()];
    for k in 0..blocks.len() {
        if in_loop[k] {
            continue;
        }
        let mut path = vec![k];
        let mut at = k;
        while let Some(j) = above[at] {
            if in_loop[j] {
                break;
            }
            if let Some(start) = path.iter().position(|&p| p == j) {
                let mut members: Vec<usize> = path[start..].to_vec();
                // Shown from its first member in the bakery.
                let first = (0..members.len())
                    .min_by_key(|&i| members[i])
                    .expect("a loop has members");
                members.rotate_left(first);
                let shown: Vec<String> = members
                    .iter()
                    .chain(std::iter::once(&members[0]))
                    .map(|&m| format!("`{}`", blocks[m].1.name.value))
                    .collect();
                report(
                    "L1271",
                    blocks[members[0]].1.above.as_ref().expect("in a loop").span,
                    format!("`above` makes a loop: {}", shown.join(" is above ")),
                    "each task of one deadline is above the next, in one line, so one of them is above none: remove one `above`".to_string(),
                );
                for m in members {
                    in_loop[m] = true;
                }
                break;
            }
            path.push(j);
            at = j;
        }
    }
    for (k, l) in in_loop.iter().enumerate() {
        if *l {
            above[k] = None;
        }
    }
    // Each task's chain: the tasks it is above, through `above`.
    let below = |k: usize| {
        let mut out = Vec::new();
        let mut at = k;
        while let Some(j) = above[at] {
            out.push(j);
            at = j;
        }
        out
    };
    // The tasks of each class and deadline; a deadline the clock can't
    // count is reported already (L0863).
    let mut groups: Vec<Vec<usize>> = Vec::new();
    for k in 0..blocks.len() {
        if tasks[k].deadline <= 0 {
            continue;
        }
        let same = |g: &&mut Vec<usize>| {
            tasks[g[0]].interrupt == tasks[k].interrupt && tasks[g[0]].deadline == tasks[k].deadline
        };
        match groups.iter_mut().find(same) {
            Some(g) => g.push(k),
            None => groups.push(vec![k]),
        }
    }
    let mut rank = vec![0usize; blocks.len()];
    for g in groups.iter().filter(|g| g.len() > 1) {
        // A task's rank: how many of its group are above it.
        for &k in g {
            rank[k] = g.iter().filter(|&&x| below(x).contains(&k)).count();
        }
        let ordered = g.iter().enumerate().all(|(i, &x)| {
            g[i + 1..]
                .iter()
                .all(|&y| below(x).contains(&y) || below(y).contains(&x))
        });
        if ordered {
            continue;
        }
        // The line to suggest: what `above` says kept, each `above` it
        // writes followed where it can be, then the bakery's order.
        let mut suggested: Vec<usize> = Vec::new();
        while suggested.len() < g.len() {
            let ready = |k: &usize| {
                !suggested.contains(k)
                    && g.iter()
                        .all(|&x| x == *k || suggested.contains(&x) || !below(x).contains(k))
            };
            let next = suggested
                .last()
                .and_then(|&l| above[l])
                .filter(|n| g.contains(n) && ready(n))
                .or_else(|| g.iter().copied().find(|k| ready(k)))
                .expect("without loops, one is always ready");
            suggested.push(next);
        }
        let names: Vec<String> = g
            .iter()
            .map(|&k| format!("`{}`", blocks[k].1.name.value))
            .collect();
        let all = match names.len() {
            2 => format!("{} and {} both have", names[0], names[1]),
            n => format!(
                "{}, and {} all have",
                names[..n - 1].join(", "),
                names[n - 1]
            ),
        };
        let fix: Vec<String> = suggested
            .windows(2)
            .filter(|w| above[w[0]] != Some(w[1]))
            .map(|w| {
                format!(
                    "`above: {},` in `{}`'s block",
                    blocks[w[1]].1.name.value, blocks[w[0]].1.name.value
                )
            })
            .collect();
        let second = g[1];
        report(
            "L1270",
            blocks[second].1.name.span,
            format!(
                "{all} the deadline {}, and the bakery doesn't say which {} comes first",
                deadline(g[0]),
                class(g[0])
            ),
            format!(
                "priorities come from deadlines, so two with one deadline must be ordered by hand (LN-1512): write {}",
                fix.join(", and ")
            ),
        );
        // Bakery order, so the rest of the check goes on.
        for &k in g {
            rank[k] = 0;
        }
    }
    let mut order: Vec<usize> = (0..tasks.len()).collect();
    order.sort_by_key(|&k| (!tasks[k].interrupt, tasks[k].deadline, rank[k], k));
    for (p, k) in order.into_iter().enumerate() {
        tasks[k].priority = p;
    }
    diags
}
