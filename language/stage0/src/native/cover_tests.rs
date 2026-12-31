//! `lane taste --native` (LN-2390): for each program and start, the
//! counts the native executable writes, read back, are exactly the VM's
//! (`vm/probes.rs`): every statement, entry, branch outcome and inserted
//! check counter, every condition vector in the order first seen, and
//! the failed check of a run a check stops. The output and exit status
//! are those of the program without coverage. The Linux executable runs
//! in WSL when it is installed (skipped with a note otherwise).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::codegen::{self, CoverSpec};
use super::target::Target;
use crate::taster::{Hits, Model};
use crate::Recipe;

const FILE: &str = "main.lane";

/// A run: its hits, standard output, and exit status.
struct Ran {
    hits: Hits,
    stdout: String,
    exit: i32,
}

/// A fresh folder for one test's executables, removed when dropped.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("lane-cover-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn front(src: &str, recipes: &[Recipe]) -> crate::ast::Program {
    let (program, diags) = crate::front_end_with(src, recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == crate::diag::Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    program
}

/// The program on the VM with coverage, as `lane taste` runs it.
fn on_vm(
    program: &crate::ast::Program,
    ir: &crate::ir::Program,
    model: &Model,
    entry: &str,
) -> Ran {
    let mut out = Vec::new();
    let mut vm = crate::vm::Vm::new(ir, PathBuf::new(), &mut out);
    vm.set_coverage(Hits::new(model));
    let result = crate::start::find(program, entry)
        .map(|f| {
            vm.process.exit_codes = crate::start::exit_codes(program, f).unwrap_or_default();
        })
        .and_then(|()| vm.run_entry_covered(entry));
    let status = vm.process.exit_status;
    let hits = vm.take_coverage().unwrap();
    drop(vm);
    Ran {
        hits,
        stdout: String::from_utf8(out).unwrap(),
        exit: match result {
            Ok(()) => i32::from(status),
            Err(_) => i32::from(crate::diag::exit::CHECK_FAILED),
        },
    }
}

/// Whether Linux executables can run here (asked once).
fn wsl() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let ok = std::process::Command::new("wsl.exe")
            .args(["-e", "true"])
            .output()
            .is_ok_and(|o| o.status.success());
        if !ok {
            eprintln!("note: wsl.exe is not available, so the Linux coverage runs are skipped");
        }
        ok
    })
}

/// A Windows path as WSL sees it (`C:\x\y` is `/mnt/c/x/y`).
fn wsl_path(p: &Path) -> String {
    let s = p.display().to_string().replace('\\', "/");
    match s.split_once(":/") {
        Some((drive, rest)) => format!("/mnt/{}/{rest}", drive.to_ascii_lowercase()),
        None => s,
    }
}

/// The program as a native executable for `target` with coverage, run
/// in `dir`: `None` for a Linux executable when WSL isn't here.
fn on_native(
    program: &crate::ast::Program,
    src: &str,
    ir: &crate::ir::Program,
    model: &Model,
    entry: &str,
    target: Target,
    dir: &Path,
) -> Option<Ran> {
    on_native_with(program, src, ir, model, entry, target, dir, false).map(|(r, _)| r)
}

/// `on_native`, counting the executable's conditional jumps too when
/// `object` (LN-2392): with them, each jump's place and counts.
#[allow(clippy::too_many_arguments)]
fn on_native_with(
    program: &crate::ast::Program,
    src: &str,
    ir: &crate::ir::Program,
    model: &Model,
    entry: &str,
    target: Target,
    dir: &Path,
    object: bool,
) -> Option<(Ran, Vec<(codegen::ObjectBranch, [u64; 2])>)> {
    if target == Target::LinuxX64 && !wsl() {
        return None;
    }
    let name = format!("{entry}_{}", target.name());
    let counts = dir.join(format!("{name}.counts"));
    let spec = CoverSpec {
        model,
        counts_path: match target {
            Target::WindowsX64 => counts.display().to_string(),
            Target::LinuxX64 => wsl_path(&counts),
        },
        object,
    };
    let start = crate::start::find(program, entry)
        .map(|f| (f.name.norm.clone(), crate::start::exit_codes(program, f)));
    let files = vec![(FILE.to_string(), src.to_string())];
    let built = codegen::build_covered(ir, start, entry, files, target, &spec)
        .unwrap_or_else(|d| panic!("{}", crate::diag::render_human(&d, FILE, src)));
    let layout = built.cover.expect("a covered build's layout");
    // Every probe of the routines compiled has its code.
    assert!(
        layout.unplaced.is_empty(),
        "{name}: probes with no code at {:?}",
        layout.unplaced
    );
    let exe = dir.join(match target {
        Target::WindowsX64 => format!("{name}.exe"),
        Target::LinuxX64 => name.clone(),
    });
    std::fs::write(&exe, &built.exe).unwrap();
    let out = match target {
        Target::WindowsX64 => std::process::Command::new(&exe).output().unwrap(),
        Target::LinuxX64 => std::process::Command::new("wsl.exe")
            .arg("--cd")
            .arg(dir)
            .args(["-e", &format!("./{name}")])
            .output()
            .unwrap(),
    };
    let bytes = std::fs::read(&counts).unwrap_or_else(|e| panic!("{name}: no counts: {e}"));
    let run = layout.hits(model, &bytes).unwrap();
    let branches = layout.branches.iter().cloned().zip(run.branches).collect();
    Some((
        Ran {
            hits: run.hits,
            stdout: String::from_utf8(out.stdout).unwrap(),
            exit: out.status.code().unwrap_or(-1),
        },
        branches,
    ))
}

fn assert_same(what: &str, vm: &Hits, native: &Hits) {
    assert_eq!(vm.runs, native.runs, "{what}: runs");
    assert_eq!(vm.statements, native.statements, "{what}: statements");
    assert_eq!(vm.entries, native.entries, "{what}: entries");
    assert_eq!(vm.outcomes, native.outcomes, "{what}: branch outcomes");
    assert_eq!(vm.checks, native.checks, "{what}: inserted checks");
    assert_eq!(vm.vectors, native.vectors, "{what}: vectors");
}

/// Each start of `src` run on the VM and natively (for Windows, and for
/// Linux too when `linux`), with coverage: the hits, the output and the
/// exit status must agree. Gives the VM's hits, merged over the starts.
fn agree(
    name: &str,
    src: &str,
    recipes: &[Recipe],
    entries: &[&str],
    linux: bool,
) -> (Model, Hits) {
    let program = front(src, recipes);
    let (ir, model) = crate::ir::lower_covered(&program);
    let dir = Dir::new(name);
    let mut all = Hits::new(&model);
    for entry in entries {
        let vm = on_vm(&program, &ir, &model, entry);
        let mut targets = vec![Target::WindowsX64];
        if linux {
            targets.push(Target::LinuxX64);
        }
        for target in targets {
            let what = format!("{name} {entry} ({})", target.name());
            let Some(native) = on_native(&program, src, &ir, &model, entry, target, &dir.0) else {
                continue;
            };
            assert_eq!(vm.stdout, native.stdout, "{what}: output");
            assert_eq!(vm.exit, native.exit, "{what}: exit status");
            assert_same(&what, &vm.hits, &native.hits);
        }
        all.merge(&vm.hits);
    }
    (model, all)
}

const STRAIGHT: &str = "constant BASE__COUNT_I := 40__count_i;

function twice__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return x__count_i + x__count_i;
} end twice__count_i;

procedure main(void) {
    variable a__count_i range 0 .. 200__count_i := twice__count_i(BASE__COUNT_I);
    a__count_i := a__count_i + 1__count_i;
    write_output(\"{a__count_i}\\n\");
    return;
} end main;
";

#[test]
fn straight_code_counts_the_same() {
    let (model, hits) = agree("straight", STRAIGHT, &[], &["main"], true);
    assert!(
        hits.statements.iter().all(|&n| n == 1),
        "{:?}",
        hits.statements
    );
    assert_eq!(hits.entries, vec![1; model.entries.len()]);
}

const BAND: &str =
    "function band__count_i(speed__count_i range 0 .. 400__count_i) range 0 .. 2__count_i {
    start context_band if speed__count_i < 100__count_i {
        return 0;
    } else if speed__count_i < 160__count_i {
        return 1__count_i;
    } else {
        return 2__count_i;
    } end context_band;
} end band__count_i;

procedure slow(void) {
    write_output(\"{band__count_i(50__count_i)}\");
    return;
} end slow;

procedure middle(void) {
    write_output(\"{band__count_i(120__count_i)}{band__count_i(30__count_i)}\");
    return;
} end middle;

procedure fast(void) {
    write_output(\"{band__count_i(170__count_i)}\");
    return;
} end fast;
";

#[test]
fn if_and_else_if_count_the_same() {
    agree("band", BAND, &[], &["slow", "middle", "fast"], true);
}

const LOGIC: &str = "constant LIMIT__COUNT_I := 160__count_i;

function warn__flag(speed__count_i range 0 .. 400__count_i, flaps__flag, slats__flag) {
    return (speed__count_i > LIMIT__COUNT_I) and (flaps__flag or slats__flag);
} end warn__flag;

function same__flag(a__flag, b__flag) {
    return not (a__flag xor b__flag);
} end same__flag;

function equal__flag(a__flag, b__flag) {
    return (a__flag and b__flag) or ((not a__flag) and (not b__flag));
} end equal__flag;

procedure check(speed__count_i range 0 .. 400__count_i, flaps__flag, slats__flag) {
    variable w__flag := warn__flag(speed__count_i, flaps__flag, slats__flag);
    variable s__flag := same__flag(flaps__flag, slats__flag) and w__flag;
    start context_c if w__flag xor s__flag {
        write_output(\"x\");
        leave context_c;
    } else if equal__flag(flaps__flag, slats__flag) {
        write_output(\"e\");
        leave context_c;
    } else {
        write_output(\"-\");
        leave context_c;
    } end context_c;
    return;
} end check;

procedure t1(void) {
    check(170__count_i, true, false);
    check(100__count_i, true, true);
    return;
} end t1;

procedure t2(void) {
    check(170__count_i, false, false);
    check(170__count_i, false, true);
    check(170__count_i, true, false);
    check(0, false, false);
    return;
} end t2;
";

#[test]
fn and_or_xor_decisions_record_the_same_vectors() {
    let (model, hits) = agree("logic", LOGIC, &[], &["t1", "t2"], true);
    // The first decision, `(speed > LIMIT) and (flaps or slats)`, saw
    // several vectors.
    assert_eq!(model.decisions[0].conds.len(), 3);
    assert!(hits.vectors[0].len() >= 3, "{:?}", hits.vectors[0]);
}

const GUARD: &str = "function scan__count_i(values__count_i[] range 0 .. 100__count_i, done__flag) range 0 .. 1_000__count_i {
    variable total__count_i range 0 .. 1_000__count_i := 0;
    start loop_scan for value__count_i in values__count_i {
        leave loop_scan if (value__count_i == 0) or done__flag;
        total__count_i := total__count_i + value__count_i;
        restart loop_scan;
    } end loop_scan;
    return total__count_i;
} end scan__count_i;

function first_big__count_i(values__count_i[] range 0 .. 100__count_i) range 0 .. 100__count_i {
    start loop_find for value__count_i in values__count_i {
        return value__count_i if value__count_i > 10__count_i;
        restart loop_find;
    } end loop_find;
    return 0;
} end first_big__count_i;

procedure zero(void) {
    variable values__count_i[3__count_i] range 0 .. 100__count_i := {
        4__count_i,
        0,
        1__count_i,
    };
    write_output(\"{scan__count_i(values__count_i, false)} {first_big__count_i(values__count_i)}\\n\");
    return;
} end zero;

procedure done(void) {
    variable values__count_i[2__count_i] range 0 .. 100__count_i := {
        50__count_i,
        5__count_i,
    };
    write_output(\"{scan__count_i(values__count_i, true)} {first_big__count_i(values__count_i)}\\n\");
    write_output(\"{scan__count_i(values__count_i, false)}\\n\");
    return;
} end done;
";

#[test]
fn for_each_and_guards_count_the_same() {
    let (model, hits) = agree("guard", GUARD, &[], &["zero", "done"], true);
    assert_eq!(model.branch_points.len(), 2);
    assert!(
        hits.outcomes[0].iter().all(|&n| n > 0),
        "{:?}",
        hits.outcomes
    );
}

const GEAR_RECIPE: &str =
    "choice gear_state {\n    UP__GEAR_STATE,\n    TRANSIT__GEAR_STATE,\n    DOWN__GEAR_STATE,\n}\n";

const GEAR: &str = "procedure show(gear__gear_state) {
    start context_gear on gear__gear_state {
        UP__GEAR_STATE, TRANSIT__GEAR_STATE {
            write_output(\"0\\n\");
            leave context_gear;
        }
        DOWN__GEAR_STATE {
            write_output(\"1\\n\");
            leave context_gear;
        }
    } end context_gear;
    return;
} end show;

procedure width(w__count_i_n range 0 .. 9__count_i) {
    start context_width on w__count_i_n {
        null {
            write_output(\"none\\n\");
            leave context_width;
        }
        not null {
            write_output(\"{w__count_i_n}\\n\");
            leave context_width;
        }
    } end context_width;
    return;
} end width;

procedure up(void) {
    show(UP__GEAR_STATE);
    show(TRANSIT__GEAR_STATE);
    width(null);
    return;
} end up;

procedure down(void) {
    show(DOWN__GEAR_STATE);
    show(DOWN__GEAR_STATE);
    width(7__count_i);
    return;
} end down;
";

#[test]
fn on_with_members_and_null_counts_the_same() {
    let recipe = Recipe {
        file: "gear.recipe".into(),
        source: GEAR_RECIPE.into(),
    };
    let (_, hits) = agree("gear", GEAR, &[recipe], &["up", "down"], true);
    assert_eq!(hits.outcomes[0], [1, 1, 2]);
    assert_eq!(hits.outcomes[1], [1, 1]);
}

const STOPS: &str = "procedure index(void) {
    variable a__count_i[2__count_i] range 0 .. 9__count_i := { all := 0 };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    write_output(\"{a__count_i[first + k__count_i]}\");
    k__count_i := k__count_i + 1__count_i;
    write_output(\"{a__count_i[first + k__count_i]}\");
    return;
} end index;

function share__count_i(total__count_i range 0 .. 100__count_i, parts__count_i range 0 .. 10__count_i) range 0 .. 100__count_i {
    return (total__count_i / parts__count_i).round_toward_zero();
} end share__count_i;

procedure divide(void) {
    write_output(\"{share__count_i(60__count_i, 3__count_i)}\\n\");
    write_output(\"{share__count_i(60__count_i, 0)}\\n\");
    return;
} end divide;
";

#[test]
fn a_run_a_check_stops_counts_the_failed_check() {
    let (model, hits) = agree("stops", STOPS, &[], &["index", "divide"], true);
    let failed: Vec<_> = model
        .checks
        .iter()
        .zip(&hits.checks)
        .filter(|(_, h)| h[1] > 0)
        .map(|(c, h)| (c.kind.name(), c.span.line, *h))
        .collect();
    assert_eq!(failed.len(), 2, "{failed:?}");
}

const STATUS_RECIPE: &str = "choice main_status {
    SUCCESS__MAIN_STATUS,
    MISSING__MAIN_STATUS,
    FAILED__MAIN_STATUS,
}

encoding main_status exit_code {
    SUCCESS__MAIN_STATUS := 0,
    FAILED__MAIN_STATUS := 1,
    MISSING__MAIN_STATUS := 3,
}
";

const STATUS: &str = "procedure checked__main_status(n__count_i range 0 .. 9__count_i) {
    write_output(\"{n__count_i}\");
    return MISSING__MAIN_STATUS if (n__count_i > 1__count_i) and (n__count_i < 5__count_i);
    return SUCCESS__MAIN_STATUS;
} end checked__main_status;

procedure main__main_status(void) {
    variable status__main_status := checked__main_status(2__count_i);
    return status__main_status;
} end main__main_status;

procedure fine__main_status(void) {
    return checked__main_status(7__count_i);
} end fine__main_status;
";

#[test]
fn a_run_with_an_exit_status_counts_the_same() {
    let recipe = Recipe {
        file: "status.recipe".into(),
        source: STATUS_RECIPE.into(),
    };
    agree(
        "status",
        STATUS,
        &[recipe],
        &["main__main_status", "fine__main_status"],
        true,
    );
}

/// A builds without coverage is the same code as before: the native
/// back end's other tests compare its output; here, a covered build of a
/// program differs from its plain build only by the probes' code, and a
/// decision of more than `MAX_CONDITIONS` conditions is refused (L1455).
#[test]
fn a_decision_too_large_is_refused() {
    let conds: Vec<String> = (1..=11)
        .map(|k| format!("(x__count_i > {k}__count_i)"))
        .collect();
    let src = format!(
        "procedure main(void) {{
    variable x__count_i range 0 .. 20__count_i := 3__count_i;
    variable y__flag := {};
    return;
}} end main;
",
        conds.join(" and ")
    );
    let program = front(&src, &[]);
    let (ir, model) = crate::ir::lower_covered(&program);
    let spec = CoverSpec {
        model: &model,
        counts_path: "counts".into(),
        object: false,
    };
    let start = crate::start::find(&program, "main")
        .map(|f| (f.name.norm.clone(), crate::start::exit_codes(&program, f)));
    let files = vec![(FILE.to_string(), src.clone())];
    let Err(d) = codegen::build_covered(&ir, start, "main", files, Target::WindowsX64, &spec)
    else {
        panic!("built a decision of 11 conditions");
    };
    assert_eq!(d.code, "L1455");
}

/// `--object` (LN-2392): counting every conditional jump of the
/// executable leaves the program's output and its source coverage as they
/// are, and counts each jump's two ways: here, the arm of `context_c`
/// both ways, and an index check's jump to its failure path never.
#[test]
fn object_branches_are_counted_and_change_nothing_else() {
    let program = front(LOGIC, &[]);
    let (ir, model) = crate::ir::lower_covered(&program);
    let dir = Dir::new("object");
    let mut taken = Vec::new();
    for entry in ["t1", "t2"] {
        let vm = on_vm(&program, &ir, &model, entry);
        let (native, branches) = on_native_with(
            &program,
            LOGIC,
            &ir,
            &model,
            entry,
            Target::WindowsX64,
            &dir.0,
            true,
        )
        .unwrap();
        assert_eq!(vm.stdout, native.stdout, "{entry}");
        assert_same(entry, &vm.hits, &native.hits);
        assert!(branches.len() > 20, "{}", branches.len());
        taken.push(branches);
    }
    // The same build twice: the same jumps, in the same order.
    assert_eq!(taken[0].len(), taken[1].len());
    // `start context_c if w__flag xor s__flag` (line 18): its arm's jump.
    let arm: Vec<[u64; 2]> = taken[1]
        .iter()
        .filter(|(b, _)| b.inserted.is_none() && b.span.line == 18)
        .map(|(_, c)| *c)
        .collect();
    assert!(
        !arm.is_empty() && arm.iter().all(|c| c[0] > 0 && c[1] > 0),
        "{arm:?}"
    );
    // Every runtime jump is in a named routine.
    assert!(taken[1]
        .iter()
        .filter(|(b, _)| b.span.line == 0)
        .all(|(b, _)| !b.routine.is_empty()));
}

/// A run a check stops part-way through a tree (LN-2391): the checks of
/// the tree compiled in place that ran before it, which count at the
/// tree's end, are counted by the failure stub or before a call that
/// stops the run, as the VM counts them.
const STOPS_IN_PLACE: &str = "function pick__count_i(x__count_i range 0 .. 100__count_i, y__count_i range 0 .. 100__count_i) range 0 .. 100__count_i {
    return x__count_i - y__count_i;
} end pick__count_i;

procedure args(void) {
    variable a__count_i range 0 .. 100__count_i := 40__count_i;
    variable b__count_i range 0 .. 100__count_i := 50__count_i;
    variable t__count_i range 0 .. 100__count_i := pick__count_i(a__count_i + b__count_i, a__count_i + b__count_i + a__count_i);
    write_output(\"{t__count_i}\\n\");
    return;
} end args;

procedure callee(void) {
    variable a__count_i range 0 .. 100__count_i := 40__count_i;
    variable b__count_i range 0 .. 100__count_i := 50__count_i;
    variable t__count_i range 0 .. 100__count_i := a__count_i + b__count_i + pick__count_i(a__count_i, b__count_i);
    write_output(\"{t__count_i}\\n\");
    return;
} end callee;

procedure list(void) {
    variable a__count_i range 0 .. 100__count_i := 40__count_i;
    variable b__count_i range 0 .. 100__count_i := 50__count_i;
    variable v__count_i[3__count_i] range 0 .. 100__count_i := {
        a__count_i + b__count_i,
        a__count_i - b__count_i + 60__count_i,
        a__count_i + b__count_i + b__count_i,
    };
    write_output(\"{v__count_i[first]}\\n\");
    return;
} end list;

procedure cond(void) {
    variable a__count_i range 0 .. 100__count_i := 40__count_i;
    variable b__count_i range 0 .. 100__count_i := 50__count_i;
    start context_c if ((a__count_i + b__count_i) > 10__count_i) and ((a__count_i + b__count_i + a__count_i) > 120__count_i) {
        write_output(\"yes\\n\");
        leave context_c;
    } end context_c;
    return;
} end cond;

procedure chain(void) {
    variable a__count_i range 0 .. 100__count_i := 40__count_i;
    variable b__count_i range 0 .. 100__count_i := 50__count_i;
    variable c__count_i range 0 .. 100__count_i := 30__count_i;
    variable t__count_i range 0 .. 100__count_i := a__count_i + b__count_i;
    t__count_i := (a__count_i + b__count_i) - c__count_i + b__count_i + c__count_i;
    write_output(\"{t__count_i}\\n\");
    return;
} end chain;

procedure past_end(void) {
    variable a__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    variable k__count_i range 0 .. 9__count_i := 1__count_i;
    variable t__count_i range 0 .. 99__count_i := a__count_i[first + k__count_i] + a__count_i[first + k__count_i + 1__count_i] + a__count_i[first + k__count_i + 2__count_i];
    write_output(\"{t__count_i}\\n\");
    return;
} end past_end;
";

#[test]
fn a_run_stopped_inside_a_tree_counts_the_checks_before() {
    let (model, hits) = agree(
        "stops-in-place",
        STOPS_IN_PLACE,
        &[],
        &["args", "callee", "list", "cond", "chain", "past_end"],
        true,
    );
    let failed = hits.checks.iter().filter(|h| h[1] > 0).count();
    assert_eq!(failed, 5, "{:?}", model.checks.len());
}

const CLOSED_PIPE: &str = "constant TIMES__COUNT_I := 200_000__count_i;
procedure main(void) {
    start loop_write if loop_write.restarts() < TIMES__COUNT_I {
        write_output(\"a line of output\\n\");
        restart loop_write;
    } end loop_write;
    write_error(\"finished\\n\");
    return;
} end main;
";

/// A failed write to standard output (LN-361) ends the executable with
/// exit status 1, and it writes its counts first: the loop ran, and
/// stopped part-way (with SIGPIPE ignored on Linux, as `lane run`'s
/// tests run it; a process SIGPIPE ends writes none, L1456).
#[test]
fn a_failed_write_keeps_the_counts() {
    let program = front(CLOSED_PIPE, &[]);
    let (ir, model) = crate::ir::lower_covered(&program);
    let dir = Dir::new("closed-pipe");
    for target in [Target::WindowsX64, Target::LinuxX64] {
        if target == Target::LinuxX64 && !wsl() {
            continue;
        }
        let name = format!("pipe_{}", target.name());
        let counts = dir.0.join(format!("{name}.counts"));
        let spec = CoverSpec {
            model: &model,
            counts_path: match target {
                Target::WindowsX64 => counts.display().to_string(),
                Target::LinuxX64 => wsl_path(&counts),
            },
            object: false,
        };
        let start = crate::start::find(&program, "main")
            .map(|f| (f.name.norm.clone(), crate::start::exit_codes(&program, f)));
        let files = vec![(FILE.to_string(), CLOSED_PIPE.to_string())];
        let built = codegen::build_covered(&ir, start, "main", files, target, &spec)
            .unwrap_or_else(|d| panic!("{}", crate::diag::render_human(&d, FILE, CLOSED_PIPE)));
        let layout = built.cover.expect("a covered build's layout");
        let exe = dir.0.join(match target {
            Target::WindowsX64 => format!("{name}.exe"),
            Target::LinuxX64 => name.clone(),
        });
        std::fs::write(&exe, &built.exe).unwrap();
        let (status, stderr) = match target {
            Target::WindowsX64 => {
                let mut child = std::process::Command::new(&exe)
                    .stdout(std::process::Stdio::piped())
                    .stderr(std::process::Stdio::piped())
                    .spawn()
                    .unwrap();
                drop(child.stdout.take());
                let out = child.wait_with_output().unwrap();
                (
                    out.status.code().unwrap_or(-1).to_string(),
                    String::from_utf8(out.stderr).unwrap(),
                )
            }
            Target::LinuxX64 => {
                let out = std::process::Command::new("wsl.exe")
                    .arg("--cd")
                    .arg(&dir.0)
                    .args([
                        "-e",
                        "bash",
                        "-c",
                        &format!("trap '' PIPE; ./{name} 2>&1 | true; echo ${{PIPESTATUS[0]}}"),
                    ])
                    .output()
                    .unwrap();
                (
                    String::from_utf8(out.stdout).unwrap().trim().to_string(),
                    String::new(),
                )
            }
        };
        assert_eq!((status.as_str(), stderr.as_str()), ("1", ""), "{name}");
        let bytes = std::fs::read(&counts).unwrap_or_else(|e| panic!("{name}: no counts: {e}"));
        let hits = layout.hits(&model, &bytes).unwrap().hits;
        // The loop's statement ran, but not every time, and the program
        // never reached its last write.
        let ran: Vec<u64> = hits.statements.clone();
        assert!(ran.iter().any(|&n| n > 1 && n < 200_000), "{name}: {ran:?}");
        assert!(ran.contains(&0), "{name}: {ran:?}");
    }
}
