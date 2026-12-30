//! The tests' second engine: every program a test runs on the VM is also
//! built as a native executable for the machine running the tests and run
//! (`tests::run_in` and the other test helpers call `vm_and_native`).
//! Standard output, the error report (rendered as `lane run` renders it),
//! and the exit status must match the VM's exactly.
//!
//! Every program that checks builds natively (LN-980): native code
//! refusing one (L0701) fails the test, so every value a test computes,
//! floats (R116) and fixed point (LN-108) too, is computed by both engines
//! and compared to the bit (each result's exact decimal is in the output,
//! `floats::show` and `fixed::show`). A build that stops with the VM's own run-time type error
//! (L1010, L1017: certain from types, so nothing is compiled, R100) must
//! stop with the error the VM stopped with. `differential.rs` also runs
//! its programs as Linux executables in WSL.
//!
//! Every such program's IR is also printed and read back (LN-1129): the
//! program read back must be the one printed, item for item, run on the
//! VM as the program itself does, and build the same executable, byte
//! for byte.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::target::Target;
use crate::ast::Program;
use crate::diag::{Diagnostic, Severity};
use crate::process::Process;

/// What a run showed: standard output, the error report on standard
/// error (empty when the program finished), and the exit status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    pub stdout: String,
    pub stderr: String,
    pub exit: i32,
}

/// What `run_process` gives: the warnings and the exit status, or the
/// errors that stopped the program.
pub(crate) type VmResult = Result<(Vec<Diagnostic>, u8), Vec<Diagnostic>>;

/// Run a program (checked, with its diagnostics) on the VM as `lane run`
/// does, from `dir`, and natively too when native code supports it; the
/// two must agree. `files` are the program's sources (as
/// `project::Sources::file_table`), and `render` shows a diagnostic as
/// `lane run` does. Gives the VM's standard output and its result, as
/// `run_process` gives it.
pub(crate) fn vm_and_native(
    program: Program,
    diags: Vec<Diagnostic>,
    files: Vec<(String, String)>,
    entry: &str,
    dir: &Path,
    render: &dyn Fn(&Diagnostic) -> String,
) -> (String, VmResult) {
    let checked = !diags.iter().any(|d| d.severity == Severity::Error);
    // A checked program has every expression typed (LN-320).
    if checked {
        if let Some(at) = program.typed.first_unknown(&program) {
            panic!("an expression at {at:?} has no type");
        }
    }
    // LN-1129: the IR as `lane ir` prints it, read back, with what the
    // VM needs to report a failure as the program itself does.
    let start = crate::start::find(&program, entry)
        .ok()
        .map(|f| (f.name.norm.clone(), crate::start::exit_codes(&program, f)));
    let read_back = match (checked, &start) {
        (true, Some((_, exit_codes))) => {
            let header = crate::ir::Header {
                start: entry.to_string(),
                exit_codes: exit_codes.clone(),
                files: files.iter().map(|(f, _)| f.clone()).collect(),
                target: None,
            };
            let ir = crate::ir::lower(&program);
            Some((
                crate::ir::read::round_trip(&ir, &header),
                program.ranges.clone(),
            ))
        }
        _ => None,
    };
    let ir_files = files.clone();
    // Built before the VM runs, so the build sees the program the VM gets.
    let built =
        checked.then(|| super::codegen::build_files_for(&program, entry, files, Target::host()));
    // With `LANE_WASM_DIFF=1`, as WebAssembly too (`wasm/tests.rs`).
    let wasm = (checked && crate::wasm::tests::everywhere()).then(|| program.clone());
    let mut out = Vec::new();
    let process = Process::real(Vec::new());
    let r = crate::run_process(program, diags, entry, dir.to_path_buf(), &mut out, process);
    let stdout = String::from_utf8(out).unwrap();
    let vm = match &r {
        Ok((_, status)) => Ran {
            stdout: stdout.clone(),
            stderr: String::new(),
            exit: i32::from(*status),
        },
        Err(errors) => Ran {
            stdout: stdout.clone(),
            stderr: errors.iter().map(render).collect(),
            exit: i32::from(crate::diag::exit::of_failure(errors)),
        },
    };
    if let Some(p) = &wasm {
        let vm = (vm.stdout.as_str(), vm.stderr.as_str(), vm.exit);
        crate::wasm::tests::also("run_in", p, entry, ir_files.clone(), &[], vm, render);
    }
    match &built {
        // Stopped before running (a check error, or no such start): there
        // is nothing to build.
        None => {}
        // Native code supports every program that checks (LN-980).
        Some(Err(d)) if d.code == "L0701" => {
            panic!("a checked program must build natively:\n{}", render(&d))
        }
        Some(Err(d)) => assert!(
            vm.exit != 0 && vm.stderr.contains(&format!("[{}]", d.code)),
            "the native build stopped, but the VM didn't stop with its error:\n{}\nVM: {vm:?}",
            render(&d)
        ),
        Some(Ok(o)) => {
            let native = run_native(&o.exe, dir);
            assert_eq!(native, vm, "native and VM disagree");
        }
    }
    if let (Some((back, ranges)), Some(start)) = (read_back, start) {
        // The VM, on the program read back from its IR text.
        let mut out = Vec::new();
        let mut process = Process::real(Vec::new());
        process.exit_codes = back.header.exit_codes.clone().unwrap_or_default();
        let ran = match crate::run_ir(&back.program, entry, dir.to_path_buf(), &mut out, process) {
            Ok(status) => Ran {
                stdout: String::from_utf8(out).unwrap(),
                stderr: String::new(),
                exit: i32::from(status),
            },
            Err(e) => {
                let e = crate::ranges::audit_remap(&ranges, e).at_run_time();
                Ran {
                    stdout: String::from_utf8(out).unwrap(),
                    stderr: render(&e),
                    exit: i32::from(crate::diag::exit::of_failure(&[e])),
                }
            }
        };
        assert_eq!(
            ran, vm,
            "the program read back from its IR runs differently on the VM"
        );
        // Native code, from the program read back: the same executable.
        if let Some(Ok(o)) = &built {
            let again =
                super::codegen::build_ir(&back.program, Ok(start), entry, ir_files, Target::host())
                    .unwrap_or_else(|d| panic!("the IR read back doesn't build: {}", render(&d)));
            assert!(
                again.exe == o.exe,
                "the IR read back builds a different executable"
            );
        }
    }
    (stdout, r)
}

/// Run the executable `exe` from `dir`, where the files it reads are
/// (native paths are relative to the executable's folder), or from a
/// fresh folder when `dir` is the current one.
fn run_native(exe: &[u8], dir: &Path) -> Ran {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("lane-agree-{}-{n}", std::process::id());
    let fresh = dir.as_os_str().is_empty() || dir == Path::new(".");
    let folder = if fresh {
        let f = std::env::temp_dir().join(&name);
        std::fs::create_dir_all(&f).unwrap();
        f
    } else {
        dir.to_path_buf()
    };
    let path = match Target::host().extension() {
        Some(ext) => folder.join(format!("{name}.{ext}")),
        None => folder.join(&name),
    };
    std::fs::write(&path, exe).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let out = std::process::Command::new(&path).output().unwrap();
    if fresh {
        let _ = std::fs::remove_dir_all(&folder);
    } else {
        let _ = std::fs::remove_file(&path);
    }
    Ran {
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
        exit: out.status.code().unwrap_or(-1),
    }
}

/// Programs whose every statement native code must compile: here the VM
/// and native code can't agree by the native build stepping aside (L0701).
#[cfg(test)]
pub(crate) fn native_too(src: &str) -> String {
    native_too_with(&[], src)
}

/// `native_too`, with these recipes.
#[cfg(test)]
pub(crate) fn native_too_with(recipes: &[crate::Recipe], src: &str) -> String {
    let (program, diags) = crate::front_end_with(src, recipes);
    let errors: Vec<_> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let files = vec![("main.lane".to_string(), src.to_string())];
    if let Err(d) = super::codegen::build_files_for(&program, "main", files.clone(), Target::host())
    {
        panic!("native code doesn't compile it: {d:?}");
    }
    let render = |d: &Diagnostic| crate::render(d, "main.lane", src, recipes);
    let (out, r) = vm_and_native(program, diags, files, "main", Path::new("."), &render);
    assert!(r.is_ok(), "{r:?}");
    out
}

#[cfg(test)]
mod tests {

    /// LN-923: fixed point made a float and the float made fixed point
    /// again, by every method, at a decimal and a binary delta, natively
    /// as on the VM (`floats::fixed_to_float`, `floats::to_fixed`), each
    /// value passed in so nothing is folded.
    #[test]
    fn fixed_point_and_floats_convert_natively() {
        let recipes = vec![crate::Recipe {
            file: "units.recipe".into(),
            source: "unit volts;\n".into(),
        }];
        let steps: [i64; 9] = [
            0,
            1,
            -1,
            12_345,
            -98_765,
            (1 << 53) + 1,
            -((1 << 53) + 3),
            4_611_686_018_427_387_903,
            -4_611_686_018_427_387_904,
        ];
        let methods = [
            "round_toward_negative",
            "round_toward_positive",
            "round_toward_zero",
            "round_away_from_zero",
            "round_nearest_even",
        ];
        let mut src = String::new();
        let mut want = String::new();
        for (d, (delta, den)) in [("0.001", 1000_u64), ("1/1_024", 1024)].iter().enumerate() {
            let full = |k: i64| {
                let shown = crate::fixed::show(i128::from(k), *den);
                match shown.strip_prefix('-') {
                    Some(rest) => format!("-{}__volts_q", crate::lexer::show_int(rest)),
                    None => format!("{}__volts_q", crate::lexer::show_int(&shown)),
                }
            };
            let range = format!(
                "range {} .. {} delta {delta}",
                full(i64::MIN),
                full(i64::MAX)
            );
            src.push_str(&format!(
                "procedure round_trip{d}(x__volts_q {range}) {{\n    constant F__VOLTS_F := to_float(x__volts_q);\n    variable y__volts_q {range} := 0;\n"
            ));
            for m in methods {
                src.push_str(&format!(
                    "    y__volts_q := to_fixed(F__VOLTS_F).{m}();\n    write_output(\"{{y__volts_q}} \");\n"
                ));
            }
            src.push_str(&format!(
                "    write_output(\"\\n\");\n    return;\n}} end round_trip{d};\n\n"
            ));
            for k in steps {
                let f = crate::floats::fixed_to_float(i128::from(k), *den as i64);
                for r in crate::ast::Rounding::METHODS {
                    let back = crate::floats::to_fixed(f, *den as i64, r).unwrap();
                    want.push_str(&crate::fixed::show(i128::from(back), *den));
                    want.push(' ');
                }
                want.push('\n');
            }
        }
        let mut consts = String::new();
        let mut calls = String::new();
        for (d, (delta, den)) in [("0.001", 1000_u64), ("1/1_024", 1024)].iter().enumerate() {
            for (k, s) in steps.iter().enumerate() {
                let shown = crate::fixed::show(i128::from(*s), *den);
                let lit = match shown.strip_prefix('-') {
                    Some(rest) => format!("-{}", crate::lexer::show_int(rest)),
                    None => crate::lexer::show_int(&shown),
                };
                consts.push_str(&format!(
                    "constant X{d}_{k}__VOLTS_Q delta {delta} := {lit}__volts_q;\n"
                ));
                calls.push_str(&format!("    round_trip{d}(X{d}_{k}__VOLTS_Q);\n"));
            }
        }
        let src =
            format!("{consts}\n{src}procedure main(void) {{\n{calls}    return;\n}} end main;\n");
        assert_eq!(super::native_too_with(&recipes, &src), want);
    }
    /// Array operations, reductions, `.each`, and renaming views (LN-590
    /// to LN-599) become loops before the engines see them, so native code
    /// runs every one, and agrees with the VM.
    #[test]
    fn array_operations_run_natively() {
        use crate::tests_arrays as t;
        for (src, out) in [
            (t::ELEMENT_BY_ELEMENT, t::ELEMENT_BY_ELEMENT_OUTPUT),
            (t::EACH_ELEMENT, t::EACH_ELEMENT_OUTPUT),
            (t::RENAMED_VIEWS, t::RENAMED_VIEWS_OUTPUT),
        ] {
            assert_eq!(super::native_too(src), out);
        }
    }

    /// Bounded recursion (R5, LN-065): native code compiles every
    /// recursive routine, direct and mutual, functions and procedures,
    /// with a frame per call, and agrees with the VM. (Its failures,
    /// L1040 and L1041, agree in `tests_recursion` through `run_in`.)
    #[test]
    fn recursion_runs_natively() {
        use crate::tests_recursion as t;
        let factorial = t::factorial("20", 10);
        for (src, out) in [
            (factorial.as_str(), "3628800\n"),
            (t::EVEN_ODD, "0 1 1\n"),
            (t::HANOI, "AC AB CB AC BA BC AC \n"),
            (t::OVER_AN_ARRAY, "8\n8 is there\n9 isn't there\n"),
        ] {
            assert_eq!(super::native_too(src), out);
        }
    }

    pub(crate) const GEARS: &str = "choice gear_state {
    PARK__GEAR_STATE,
    DRIVE__GEAR_STATE,
    REVERSE__GEAR_STATE,
}
record frame {
    gear__gear_state_n;
}
";

    pub(crate) fn gears() -> Vec<crate::Recipe> {
        vec![crate::Recipe {
            file: "gears.recipe".into(),
            source: GEARS.into(),
        }]
    }

    /// A nullable choice known present (LN-980): copied into a constant,
    /// dispatched on by a nested `on` over the same name (in the `not
    /// null` branch, after a guard, under `if x is not null`), passed,
    /// compared, returned and used as an index.
    pub(crate) const NULLABLE_CHOICES: &str = r#"variable last__gear_state_n := null;

function gear_code__count_i(g__gear_state) range 0 .. 9__count_i {
    start context_c on g__gear_state {
        PARK__GEAR_STATE {
            return 0;
        }
        DRIVE__GEAR_STATE, REVERSE__GEAR_STATE {
            return 1__count_i;
        }
    } end context_c;
} end gear_code__count_i;

function present__gear_state(g__gear_state_n) {
    return PARK__GEAR_STATE if g__gear_state_n is null;
    return g__gear_state_n;
} end present__gear_state;

procedure show(f__frame) {
    variable tally__count_i[gear_state] range 0 .. 9__count_i := { all := 0 };
    start context_gear on f__frame.gear__gear_state_n {
        null {
            write_output("null");
            leave context_gear;
        }
        not null {
            constant GEAR__GEAR_STATE := f__frame.gear__gear_state_n;
            constant CODE__COUNT_I := gear_code__count_i(f__frame.gear__gear_state_n);
            constant SAME__FLAG := f__frame.gear__gear_state_n == present__gear_state(GEAR__GEAR_STATE);
            tally__count_i[f__frame.gear__gear_state_n] := CODE__COUNT_I;
            start context_member on GEAR__GEAR_STATE {
                PARK__GEAR_STATE {
                    write_output("park");
                    leave context_member;
                }
                DRIVE__GEAR_STATE, REVERSE__GEAR_STATE {
                    write_output("moving");
                    leave context_member;
                }
            } end context_member;
            start context_nested on f__frame.gear__gear_state_n {
                PARK__GEAR_STATE {
                    write_output(" park");
                    leave context_nested;
                }
                DRIVE__GEAR_STATE {
                    write_output(" drive");
                    leave context_nested;
                }
                REVERSE__GEAR_STATE {
                    write_output(" reverse");
                    leave context_nested;
                }
            } end context_nested;
            start context_same if SAME__FLAG {
                write_output(" same ");
                leave context_same;
            } else {
                // never: a value is the same as itself
                leave context_same;
            } end context_same;
            leave context_gear;
        }
    } end context_gear;
    write_output("{tally__count_i.sum()}");
    write_output("\n");
    last__gear_state_n := f__frame.gear__gear_state_n;
    return;
} end show;

procedure guarded(g__gear_state_n) {
    return if g__gear_state_n is null;
    start context_g on g__gear_state_n {
        PARK__GEAR_STATE, DRIVE__GEAR_STATE {
            write_output("guarded forward\n");
            leave context_g;
        }
        REVERSE__GEAR_STATE {
            write_output("guarded reverse\n");
            leave context_g;
        }
    } end context_g;
    return;
} end guarded;

procedure main(void) {
    constant FRAMES__FRAME[4__count_i] := {
        frame {
            gear__gear_state_n := DRIVE__GEAR_STATE,
        },
        frame {
            gear__gear_state_n := null,
        },
        frame {
            gear__gear_state_n := REVERSE__GEAR_STATE,
        },
        frame {
            gear__gear_state_n := PARK__GEAR_STATE,
        },
    };
    start loop_frames for f__frame in FRAMES__FRAME {
        show(f__frame);
        guarded(f__frame.gear__gear_state_n);
        restart loop_frames;
    } end loop_frames;
    start context_last if last__gear_state_n is not null {
        start context_l on last__gear_state_n {
            PARK__GEAR_STATE {
                write_output("last park\n");
                leave context_l;
            }
            DRIVE__GEAR_STATE, REVERSE__GEAR_STATE {
                write_output("last moving\n");
                leave context_l;
            }
        } end context_l;
        leave context_last;
    } else {
        // nothing was shown
        leave context_last;
    } end context_last;
    return;
} end main;
"#;

    pub(crate) const NULLABLE_CHOICES_OUTPUT: &str = "moving drive same 1
guarded forward
null0
moving reverse same 1
guarded reverse
park park same 0
guarded forward
last park
";

    #[test]
    fn nullable_choices_run_natively() {
        let out = super::native_too_with(&gears(), NULLABLE_CHOICES);
        assert_eq!(out, NULLABLE_CHOICES_OUTPUT);
    }

    /// An ordered choice (LN-300): its members compare by declaration
    /// order with `<`, `<=`, `>` and `>=`, and `minimum` and `maximum`
    /// give one of two, on both engines; a nullable one known present
    /// compares too.
    pub(crate) const STATUSES: &str = "ordered choice run_status {
    SUCCESS__RUN_STATUS,
    WARNING__RUN_STATUS,
    FAILURE__RUN_STATUS,
}
";

    pub(crate) const ORDERED_CHOICES: &str = r#"function worse__run_status(a__run_status, b__run_status) {
    return maximum(a__run_status, b__run_status);
} end worse__run_status;

procedure show(s__run_status) {
    start context_s on s__run_status {
        SUCCESS__RUN_STATUS {
            write_output("success");
            leave context_s;
        }
        WARNING__RUN_STATUS {
            write_output("warning");
            leave context_s;
        }
        FAILURE__RUN_STATUS {
            write_output("failure");
            leave context_s;
        }
    } end context_s;
    return;
} end show;

procedure main(void) {
    variable steps__run_status[4__count_i] := {
        SUCCESS__RUN_STATUS,
        WARNING__RUN_STATUS,
        SUCCESS__RUN_STATUS,
        FAILURE__RUN_STATUS,
    };
    variable status__run_status := SUCCESS__RUN_STATUS;
    variable best__run_status := FAILURE__RUN_STATUS;
    variable last__run_status_n := null;
    start loop_steps for step__run_status in steps__run_status {
        status__run_status := worse__run_status(status__run_status, step__run_status);
        best__run_status := minimum(best__run_status, step__run_status);
        start context_late if (last__run_status_n is not null) and (last__run_status_n < step__run_status) {
            write_output("up ");
            leave context_late;
        } end context_late;
        last__run_status_n := step__run_status;
        restart loop_steps;
    } end loop_steps;
    show(status__run_status);
    write_output(" ");
    show(best__run_status);
    write_output("\n");
    start context_order if (SUCCESS__RUN_STATUS < WARNING__RUN_STATUS) and (FAILURE__RUN_STATUS >= WARNING__RUN_STATUS)
            and (status__run_status > best__run_status) and (best__run_status <= best__run_status) {
        write_output("in order\n");
        leave context_order;
    } end context_order;
    return;
} end main;
"#;

    #[test]
    fn ordered_choices_run_natively() {
        let recipes = vec![crate::Recipe {
            file: "status.recipe".into(),
            source: STATUSES.into(),
        }];
        let out = super::native_too_with(&recipes, ORDERED_CHOICES);
        assert_eq!(out, "up up failure success\nin order\n");
    }

    /// A hole holds a call, an element, or a field of one (LN-1240), with
    /// any expression inside its brackets, written straight out or stored
    /// as text: the same on both engines.
    #[test]
    fn holes_hold_calls_elements_and_fields() {
        let recipes = vec![crate::Recipe {
            file: "spot.recipe".into(),
            source: "record spot {\n    x__count_i range 0 .. 9__count_i;\n    marks__count_i[2__count_i] range 0 .. 9__count_i;\n}\n".into(),
        }];
        let src = r#"constant SIX__COUNT_I := 6__count_i;

function total__count_i(xs__count_i[] range 0 .. 9__count_i) range 0 .. 900__count_i {
    return xs__count_i.sum();
} end total__count_i;

function spot__spot(x__count_i range 0 .. 9__count_i) {
    return spot {
        x__count_i := x__count_i,
        marks__count_i := { all := x__count_i },
    };
} end spot__spot;

procedure main(void) {
    variable xs__count_i[3__count_i] range 0 .. 9__count_i := { all := 1__count_i };
    variable word__text[4__count_i] := "lane";
    variable k__count_i range 0 .. 2__count_i := 1__count_i;
    variable line__text[40__count_i] := " ";
    xs__count_i[last] := SIX__COUNT_I;
    write_output("{total__count_i(xs__count_i)} {xs__count_i[first + k__count_i]} {xs__count_i[last]} {word__text[last - k__count_i]}\n");
    write_output("{spot__spot(xs__count_i[last]).x__count_i} {spot__spot(k__count_i).marks__count_i[first]} {xs__count_i.sum()}\n");
    line__text := "[{total__count_i(xs__count_i[first .. first + k__count_i])}]";
    write_output("{line__text}\n");
    return;
} end main;
"#;
        let out = super::native_too_with(&recipes, src);
        assert_eq!(out, "8 1 6 n\n6 1 8\n[2]\n");
    }

    /// Only an ordered choice orders (LN-300): any other refuses `<` and
    /// `maximum` with L0810, whose help says to mark it `ordered`; two
    /// different choices never compare; `ordered` marks only a choice
    /// (L0251), and is a name in a program (K11).
    #[test]
    fn only_an_ordered_choice_orders() {
        let recipe = format!("{STATUSES}{GEARS}");
        let recipes = vec![crate::Recipe {
            file: "types.recipe".into(),
            source: recipe,
        }];
        let diags = |body: &str| {
            let src = format!("procedure main(void) {{\n    variable g__gear_state := PARK__GEAR_STATE;\n    variable s__run_status := SUCCESS__RUN_STATUS;\n{body}    return;\n}} end main;\n");
            crate::front_end_with(&src, &recipes).1
        };
        for body in [
            "    g__gear_state := maximum(g__gear_state, DRIVE__GEAR_STATE);\n",
            "    start context_x if g__gear_state < DRIVE__GEAR_STATE {\n        leave context_x;\n    } end context_x;\n",
        ] {
            let d = diags(body);
            let errors: Vec<_> = d.iter().filter(|d| d.code == "L0810").collect();
            assert_eq!(errors.len(), 1, "{body}: {d:#?}");
            assert!(
                errors[0]
                    .help
                    .as_deref()
                    .is_some_and(|h| h.contains("`ordered choice gear_state { ... }`")),
                "{d:#?}"
            );
        }
        for body in [
            "    s__run_status := maximum(s__run_status, PARK__GEAR_STATE);\n",
            "    start context_x if s__run_status < g__gear_state {\n        leave context_x;\n    } end context_x;\n",
        ] {
            let codes: Vec<_> = diags(body).iter().map(|d| d.code).collect();
            assert!(codes.contains(&"L0810"), "{body}: {codes:?}");
        }
        let ok = "    s__run_status := maximum(s__run_status, WARNING__RUN_STATUS);\n    start context_x if s__run_status >= WARNING__RUN_STATUS {\n        leave context_x;\n    } end context_x;\n";
        assert!(diags(ok).is_empty(), "{:#?}", diags(ok));
        let record = vec![crate::Recipe {
            file: "types.recipe".into(),
            source: "ordered record pair {\n    a__count_i range 0 .. 9__count_i;\n}\n".into(),
        }];
        let src = "procedure main(void) {\n    return;\n} end main;\n";
        let codes: Vec<_> = crate::front_end_with(src, &record)
            .1
            .iter()
            .map(|d| d.code)
            .collect();
        assert_eq!(codes, vec!["L0251"]);
        // In a program, `ordered` is a name like any other (K11).
        let mut lexed = Vec::new();
        let tokens = crate::lexer::lex("ordered", &mut lexed, &mut Vec::new());
        assert_eq!(tokens[0].tok, crate::lexer::Tok::Ident("ordered".into()));
    }

    /// Members are listed only where the nullable choice is known present
    /// (LN-980); elsewhere its cases are `null` and `not null` (L0811),
    /// and the two kinds of case never mix.
    #[test]
    fn members_only_where_known_present() {
        let codes = |body: &str| -> Vec<&'static str> {
            let src = format!(
                "procedure main(void) {{\n    variable g__gear_state_n := null;\n{body}    return;\n}} end main;\n"
            );
            crate::front_end_with(&src, &gears())
                .1
                .iter()
                .map(|d| d.code)
                .collect()
        };
        let members = "    start context_g on g__gear_state_n {
        PARK__GEAR_STATE, DRIVE__GEAR_STATE {
            leave context_g;
        }
        REVERSE__GEAR_STATE {
            leave context_g;
        }
    } end context_g;
";
        let unknown = codes(members);
        assert!(
            !unknown.is_empty() && unknown.iter().all(|c| *c == "L0811"),
            "{unknown:?}"
        );
        let guard =
            "    g__gear_state_n := PARK__GEAR_STATE;\n    return if g__gear_state_n is null;\n";
        let guarded = format!("{guard}{members}");
        assert!(codes(&guarded).is_empty(), "{:?}", codes(&guarded));
        let mixed = format!(
            "{guard}{}",
            members.replace("REVERSE__GEAR_STATE {", "null {")
        );
        assert!(codes(&mixed).contains(&"L0811"), "{:?}", codes(&mixed));
    }

    /// A nullable single value known present (LN-408) is read as a value
    /// wherever one goes: a list item, a fill, a record's field, an
    /// element, and text.
    #[test]
    fn nullable_values_known_present_are_values() {
        let recipe = vec![crate::Recipe {
            file: "page.recipe".into(),
            source: "record page {\n    length__count_i range 0 .. 99__count_i;\n}\n".into(),
        }];
        let src = r#"procedure main(void) {
    constant LINE__TEXT := "2";
    constant AT__COUNT_I_N := LINE__TEXT.parse_integer();
    constant LETTER__CHARACTER_N := "x";
    variable page__page := page {
        length__count_i := 0,
    };
    variable spare__count_i[3__count_i] range 0 .. 99__count_i := { all := 0 };
    variable word__text[4__count_i] := "";
    start context_at on AT__COUNT_I_N {
        null {
            leave context_at;
        }
        not null {
            variable list__count_i[2__count_i] range 0 .. 99__count_i := {
                AT__COUNT_I_N,
                AT__COUNT_I_N,
            };
            variable fill__count_i[2__count_i] range 0 .. 99__count_i := { all := AT__COUNT_I_N };
            page__page.length__count_i := AT__COUNT_I_N;
            spare__count_i[first + 1__count_i] := AT__COUNT_I_N;
            spare__count_i := { all := AT__COUNT_I_N };
            write_output("{list__count_i.sum()}");
            write_output("{fill__count_i.sum()}");
            write_output("{page__page.length__count_i}");
            write_output("{spare__count_i.sum()}");
            write_output("\n");
            leave context_at;
        }
    } end context_at;
    start context_letter if LETTER__CHARACTER_N is not null {
        word__text := LETTER__CHARACTER_N;
        write_output("{word__text}\n");
        leave context_letter;
    } end context_letter;
    return;
} end main;
"#;
        assert_eq!(super::native_too_with(&recipe, src), "4426\nx\n");
    }

    /// LN-119: a for-each over a view, of a length known only when
    /// running, of an array its body changes walks a snapshot of the
    /// view; a bit-pattern literal argument takes its parameter's width.
    #[test]
    fn changed_views_and_bit_literal_arguments_run_natively() {
        let src = r#"constant TWO__COUNT_I := 2__count_i;
constant MASK__BITS8 := 0x0F;

function low__bits8(b__bits8) {
    return b__bits8 and MASK__BITS8;
} end low__bits8;

procedure main(void) {
    variable xs__count_i[5__count_i] range 0 .. 99__count_i := { all := 1__count_i };
    variable grid__count_i[row: 2__count_i][col: 3__count_i] range 0 .. 99__count_i := { all := 1__count_i };
    variable n__count_i range 0 .. 5__count_i := TWO__COUNT_I;
    constant ONE__BITS8 := low__bits8(0x1);
    start loop_each for x__count_i in xs__count_i[first + 1__count_i .. first + n__count_i] {
        xs__count_i[first + 1__count_i] := xs__count_i[first + 1__count_i] + x__count_i;
        write_output("{x__count_i}");
        restart loop_each;
    } end loop_each;
    start loop_column for g__count_i in grid__count_i[row: first .. first + (n__count_i - 1__count_i)][col: last] {
        grid__count_i[row: last][col: last] := grid__count_i[row: last][col: last] + g__count_i;
        write_output("{g__count_i}");
        restart loop_column;
    } end loop_column;
    write_output(" ");
    write_output("{xs__count_i.sum()}");
    write_output(" ");
    write_output("{grid__count_i[row: last][col: last]}");
    write_output(" ");
    write_output("{to_count(ONE__BITS8)}");
    write_output("\n");
    return;
} end main;
"#;
        assert_eq!(super::native_too(src), "1111 7 3 1\n");
    }

    /// LN-1180: a bit-pattern literal passed, assigned or returned takes
    /// the width of where it goes on the VM too, so `not` of it agrees.
    #[test]
    fn bit_literals_take_the_width_they_go_to() {
        let src = r#"function one__bits8(void) {
    return 0x1;
} end one__bits8;

procedure show(b__bits8) {
    constant FLIPPED__BITS8 := not b__bits8;
    write_output("{to_count(FLIPPED__BITS8)}");
    write_output(" ");
    return;
} end show;

procedure show_wide(b__bits16) {
    constant FLIPPED__BITS16 := not b__bits16;
    write_output("{to_count(FLIPPED__BITS16)}");
    write_output("\n");
    return;
} end show_wide;

procedure main(void) {
    variable b__bits8 := 0x0;
    variable many__bits16[2__count_i] := { all := 0x0 };
    show(0x1);
    show(one__bits8());
    b__bits8 := 0x1;
    show(b__bits8);
    many__bits16[first] := 0x1;
    show_wide(many__bits16[first]);
    return;
} end main;
"#;
        assert_eq!(super::native_too(src), "254 254 254 65534\n");
    }

    /// LN-118: a nullable bit pattern is a bit pattern and a presence
    /// byte, as a nullable number is: kept at module level and in arrays,
    /// passed, returned, set to null, and read where known present.
    #[test]
    fn nullable_bit_patterns_run_natively() {
        let src = r#"constant MASK__BITS8 := 0x0F;
constant FULL__BITS8 := 0x3C;
constant NONE__BITS8 := 0x00;

variable last__bits8_n := null;

function low__bits8_n(b__bits8) {
    return null if b__bits8 == NONE__BITS8;
    return b__bits8 and MASK__BITS8;
} end low__bits8_n;

procedure show_bits(b__bits8_n) {
    start context_m on b__bits8_n {
        null {
            write_output("null\n");
            leave context_m;
        }
        not null {
            constant FLIPPED__BITS8 := not b__bits8_n;
            write_output("{to_count(b__bits8_n)}");
            write_output(" ");
            write_output("{to_count(FLIPPED__BITS8)}");
            write_output("\n");
            last__bits8_n := b__bits8_n;
            leave context_m;
        }
    } end context_m;
    return;
} end show_bits;

procedure main(void) {
    variable mask__bits8_n := null;
    constant LOWER__BITS8_N := low__bits8_n(NONE__BITS8);
    variable many__bits8_n[3__count_i] := { all := null };
    show_bits(mask__bits8_n);
    mask__bits8_n := FULL__BITS8;
    show_bits(mask__bits8_n);
    show_bits(LOWER__BITS8_N);
    show_bits(low__bits8_n(FULL__BITS8));
    many__bits8_n[first + 1__count_i] := MASK__BITS8;
    show_bits(many__bits8_n[first]);
    show_bits(many__bits8_n[first + 1__count_i]);
    show_bits(last__bits8_n);
    return;
} end main;
"#;
        assert_eq!(
            super::native_too(src),
            "null\n60 195\nnull\n12 243\nnull\n15 240\n15 240\n"
        );
    }

    /// LN-405: a text literal passed where bytes are held is its bytes on
    /// every engine, and `""` is no bytes.
    #[test]
    fn text_literals_pass_as_bytes() {
        let src = r#"procedure show(data__byte[]) {
    start loop_each for b__byte in data__byte {
        write_output("{to_count(b__byte)}");
        write_output(" ");
        restart loop_each;
    } end loop_each;
    write_output("{data__byte.capacity()}");
    write_output("\n");
    return;
} end show;

procedure main(void) {
    show("--");
    show("ab");
    show("");
    write_output("hi\n");
    return;
} end main;
"#;
        assert_eq!(super::native_too(src), "45 45 2\n97 98 2\n0\nhi\n");
    }

    /// LN-452: a function whose text `return`s differ in length gives
    /// the one it returns, with its length, natively too (the caller keeps
    /// room for the longest), through a call that returns it; a
    /// bit-pattern literal returned beside a byte takes the byte's width.
    #[test]
    fn returns_of_different_lengths_run_natively() {
        let src = r#"constant A__TEXT := "abcd";
constant B__TEXT := "abcdefghijk";
constant C__TEXT := "xyz";
constant TWO__COUNT_I := 2__count_i;

function names__text(sized__flag) {
    return B__TEXT if sized__flag;
    return A__TEXT;
} end names__text;

function either__text(k__count_i range 0 .. 2__count_i) {
    return C__TEXT if k__count_i == 0;
    return names__text(k__count_i == 1__count_i);
} end either__text;

function pick__byte(k__count_i range 0 .. 9__count_i) {
    return 0x00 if k__count_i == 0;
    return to_byte(k__count_i);
} end pick__byte;

procedure main(void) {
    variable small__text[5__count_i] := "";
    variable long__text[20__count_i] := names__text(true);
    write_output("{long__text}|\n");
    write_output("{either__text(0).used()}");
    write_output("{either__text(1__count_i).used()}");
    write_output("{either__text(TWO__COUNT_I).used()}");
    write_output(" ");
    write_output("{to_count(pick__byte(0))}");
    write_output("{to_count(pick__byte(TWO__COUNT_I))}");
    write_output("\n");
    small__text := either__text(0);
    write_output("{small__text}|\n");
    small__text := either__text(TWO__COUNT_I);
    write_output("{small__text}|\n");
    return;
} end main;
"#;
        assert_eq!(
            super::native_too(src),
            "abcdefghijk|\n3114 02\nxyz|\nabcd|\n"
        );
    }
}
