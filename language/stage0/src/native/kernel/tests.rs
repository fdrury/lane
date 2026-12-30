//! Oven against the VM (LN-511): every task program the VM's tests run
//! (`tests_tasks.rs` calls [`agree`] for each scenario it runs), and the
//! examples, built natively and run, must write the same output and give
//! the same exit status, on Windows and, through WSL where it is
//! installed, on Linux.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::diag::{Diagnostic, Severity};
use crate::native::target::Target;
use crate::project::Loaded;

/// What a run showed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ran {
    pub stdout: String,
    /// The code of the run-time error that stopped it, if one did.
    pub error: Option<String>,
    pub exit: i32,
}

/// The scenario `entry` of the checked test program `l` on the VM, as
/// `lane run` runs it.
fn on_vm(l: &Loaded, entry: &str) -> Ran {
    let system = l.system.as_ref().expect("a test program's system");
    let mut out = Vec::new();
    let process = crate::process::Process::new(
        Vec::new(),
        Box::new(std::io::empty()),
        Box::new(std::io::sink()),
    );
    let r = crate::tasks::run::run_scenario(
        &l.program,
        system,
        entry,
        std::env::temp_dir(),
        &mut out,
        process,
    );
    let stdout = String::from_utf8(out).unwrap();
    match r {
        Ok(status) => Ran {
            stdout,
            error: None,
            exit: i32::from(status),
        },
        Err(e) => {
            // As `lane run` reports it (`main.rs`).
            let e = if e.code == "L0623" || e.code == "L0865" {
                e
            } else {
                e.at_run_time()
            };
            Ran {
                stdout,
                error: Some(e.code.to_string()),
                exit: i32::from(crate::diag::exit::of_failure(&[e])),
            }
        }
    }
}

/// The scenario built for `target` with Oven.
fn build(l: &Loaded, entry: &str, target: Target) -> Result<Vec<u8>, Diagnostic> {
    let system = l.system.as_ref().expect("a test program's system");
    crate::native::codegen::build_tasks(
        &l.program,
        system,
        entry,
        l.sources.file_table(),
        target,
        None,
    )
    .map(|o| o.exe)
}

/// The first `error[...]` code in what a native program wrote to
/// standard error.
fn code_in(stderr: &str) -> Option<String> {
    let at = stderr.find("error[")? + "error[".len();
    let end = stderr[at..].find(']')?;
    Some(stderr[at..at + end].to_string())
}

fn ran(out: std::process::Output) -> Ran {
    let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
    Ran {
        stdout: String::from_utf8(out.stdout).unwrap(),
        error: code_in(&stderr),
        exit: out.status.code().unwrap_or(-1),
    }
}

fn scratch() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("lane-oven-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Run a Windows executable (on Windows), or a Linux one here or in
/// WSL; `None` where it can't run.
fn run(exe: &[u8], target: Target) -> Option<Ran> {
    let dir = scratch();
    let name = match target.extension() {
        Some(ext) => format!("oven.{ext}"),
        None => "oven".to_string(),
    };
    let path = dir.join(&name);
    std::fs::write(&path, exe).unwrap();
    let out = if target == Target::host() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Some(std::process::Command::new(&path).output().unwrap())
    } else if target == Target::LinuxX64 && wsl() {
        Some(
            std::process::Command::new("wsl.exe")
                .arg("--cd")
                .arg(&dir)
                .args(["-e", &format!("./{name}")])
                .output()
                .unwrap(),
        )
    } else {
        None
    };
    let _ = std::fs::remove_dir_all(&dir);
    out.map(ran)
}

/// Whether WSL runs Linux executables here.
fn wsl() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        cfg!(windows)
            && std::process::Command::new("wsl.exe")
                .args(["-e", "true"])
                .output()
                .is_ok_and(|o| o.status.success())
    })
}

/// The scenario `entry` of the checked test program `l`, built with Oven
/// and run, must agree with the VM: the same output, the same run-time
/// error's code, the same exit status. A system Oven doesn't run yet
/// (L1400) is skipped, with a note. Gives what the VM wrote.
pub(crate) fn agree(l: &Loaded, entry: &str) -> String {
    let vm = on_vm(l, entry);
    for target in [Target::host(), Target::LinuxX64] {
        if target == Target::LinuxX64 && Target::host() == Target::LinuxX64 {
            continue;
        }
        match build(l, entry, target) {
            Err(d) if d.code == "L1400" => {
                eprintln!("note: Oven doesn't run `{entry}` yet: {}", d.message);
                return vm.stdout;
            }
            Err(d) => panic!(
                "the scenario `{entry}` must build with Oven:\n{}",
                l.sources.render(&d)
            ),
            Ok(exe) => {
                if let Some(native) = run(&exe, target) {
                    assert_eq!(
                        native, vm,
                        "Oven ({target:?}) and the VM disagree on `{entry}`"
                    );
                }
            }
        }
    }
    vm.stdout
}

/// A project's test program, loaded and checked.
fn load(path: &Path) -> Loaded {
    let source = std::fs::read_to_string(path).unwrap();
    let l = crate::project::load(path, &source).unwrap();
    let errors: Vec<&Diagnostic> = l
        .diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    l
}

fn example(rel: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../projects/examples")
        .join(rel)
}

#[test]
fn the_idle_speed_example_runs_natively_as_on_the_vm() {
    let l = load(&example("idle-speed/idle_speed_test.lane"));
    let idled = agree(&l, "idled");
    let expected = std::fs::read_to_string(example("idle-speed/idle_speed.expected")).unwrap();
    assert_eq!(idled.replace("\r\n", "\n"), expected.replace("\r\n", "\n"));
    let faulted = agree(&l, "faulted");
    let expected =
        std::fs::read_to_string(example("idle-speed/idle_speed_faults.expected")).unwrap();
    assert_eq!(
        faulted.replace("\r\n", "\n"),
        expected.replace("\r\n", "\n")
    );
    // Both built, not skipped.
    for entry in ["idled", "faulted"] {
        assert!(build(&l, entry, Target::host()).is_ok());
    }
}

/// Two ECUs' programs joined by links (LN-1360, LN-2164): the pedal
/// ECU's test program runs the brake ECU beside it, and each value
/// crosses its link after the link's latency, natively as on the VM.
#[test]
fn the_brake_by_wire_example_runs_natively_as_on_the_vm() {
    let l = load(&example("brake-by-wire/ecus/pedal_test.lane"));
    let braked = agree(&l, "braked");
    let expected =
        std::fs::read_to_string(example("brake-by-wire/brake_by_wire.expected")).unwrap();
    assert_eq!(braked.replace("\r\n", "\n"), expected.replace("\r\n", "\n"));
    assert!(build(&l, "braked", Target::host()).is_ok());
}

/// A project in a folder of its own: the bakery, the recipe, `sys.lane`
/// and the test program `test.lane`; its test program, loaded.
fn project(name: &str, bakery: &str, recipe: &str, source: &str, test: &str) -> Loaded {
    let dir = std::env::temp_dir().join(format!("lane-oven-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    std::fs::write(dir.join("sys.recipe"), recipe).unwrap();
    std::fs::write(dir.join("sys.lane"), source).unwrap();
    std::fs::write(dir.join("test.lane"), test).unwrap();
    load(&dir.join("test.lane"))
}

const RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;

choice gear {
    LOW__GEAR,
    HIGH__GEAR,
}
";

/// Every kind of value Oven keeps and writes: a choice and a flag
/// watched as they become visible, whole numbers sent on a watched
/// channel and taken with `received` (null when it is empty), a whole
/// number as a task's state, and an event task released by its item; the
/// scenario checks the result and gives a status, the exit code.
#[test]
fn values_of_every_kind_and_a_status_agree() {
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario__check_status,
}

shared speed__rpm_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared gear__gear_shared {
    program: sys,
    initial: START__GEAR,
}

shared fast__flag_shared {
    program: sys,
    initial: false,
}

channel ticks__count_i_channel {
    program: sys,
    capacity: 3,
}

channel events__count_i_channel {
    program: sys,
    capacity: 2,
}

task shifter {
    program: sys,
    step: shifted__count_i,
    initial: 0,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 10__microseconds_i,
}

task counter {
    program: sys,
    step: counted,
    every: 3__milliseconds_i,
    offset: 1__milliseconds_i,
    deadline: 3__milliseconds_i,
    budget: 10__microseconds_i,
}

task listener {
    program: sys,
    step: heard__count_i,
    initial: 0,
    on: events__count_i_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}
";
    let source = "constant LIMIT__RPM_I := 3_000__rpm_i;
constant START__GEAR := LOW__GEAR;
constant MOST__COUNT_I := 1_000__count_i;

procedure shifted__count_i(old__count_i range 0 .. 1_000__count_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        gear__gear_shared,
        fast__flag_shared,
        ticks__count_i_channel range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    start context_gear if SPEED__RPM_I > LIMIT__RPM_I {
        publish(gear__gear_shared, HIGH__GEAR);
        publish(fast__flag_shared, true);
        leave context_gear;
    } else {
        publish(gear__gear_shared, LOW__GEAR);
        publish(fast__flag_shared, false);
        leave context_gear;
    } end context_gear;
    send(ticks__count_i_channel, old__count_i);
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end shifted__count_i;

procedure counted(ticks__count_i_channel range 0 .. 1_000__count_i,
        events__count_i_channel range 0 .. 1_000__count_i, gear__gear_shared) {
    constant NOW__GEAR := latest(gear__gear_shared);
    constant FIRST__COUNT_I_N := received(ticks__count_i_channel);
    constant SECOND__COUNT_I_N := received(ticks__count_i_channel);
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    start context_first if FIRST__COUNT_I_N is not null {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: took {FIRST__COUNT_I_N}\\n\");
        send(events__count_i_channel, FIRST__COUNT_I_N);
        leave context_first;
    } end context_first;
    start context_high if NOW__GEAR == HIGH__GEAR {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: high\\n\");
        leave context_high;
    } end context_high;
    start context_second if SECOND__COUNT_I_N is null {
        write_output(\"{NOW__RELEASE_MICROSECONDS_I}: nothing more\\n\");
        leave context_second;
    } end context_second;
    return;
} end counted;

procedure heard__count_i(old__count_i range 0 .. 1_000__count_i,
        tick__count_i range 0 .. 1_000__count_i,
        events__count_i_channel range 0 .. 1_000__count_i,
        fast__flag_shared) range 0 .. 1_000__count_i {
    constant FAST__FLAG := latest(fast__flag_shared);
    constant LOST__COUNT_I := events__count_i_channel.dropped();
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: heard {tick__count_i}, {LOST__COUNT_I} lost, {old__count_i} before\\n\");
    start context_fast if FAST__FLAG {
        write_output(\"fast\\n\");
        leave context_fast;
    } end context_fast;
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end heard__count_i;
";
    let test = "constant FAST__RPM_I := 4_000__rpm_i;
constant SLOW__RPM_I := 1_000__rpm_i;
constant SHIFT__RELEASE_MICROSECONDS_I := 5_000__release_microseconds_i;
constant BACK__RELEASE_MICROSECONDS_I := 9_000__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 14_000__release_microseconds_i;

procedure scenario__check_status(speed__rpm_i_shared range 0 .. 9_000__rpm_i,
        gear__gear_shared, fast__flag_shared,
        ticks__count_i_channel range 0 .. 1_000__count_i) {
    variable status__check_status := FAILED__CHECK_STATUS;
    watch(gear__gear_shared);
    watch(fast__flag_shared);
    watch(ticks__count_i_channel);
    run_until(SHIFT__RELEASE_MICROSECONDS_I);
    publish(speed__rpm_i_shared, FAST__RPM_I);
    run_until(BACK__RELEASE_MICROSECONDS_I);
    publish(speed__rpm_i_shared, SLOW__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    start context_seen if latest(gear__gear_shared) == HIGH__GEAR {
        status__check_status := PASSED__CHECK_STATUS;
        leave context_seen;
    } end context_seen;
    return status__check_status;
} end scenario__check_status;
";
    let recipe = format!(
        "{RECIPE}\nchoice check_status {{\n    PASSED__CHECK_STATUS,\n    FAILED__CHECK_STATUS,\n}}\n\nencoding check_status exit_code {{\n    PASSED__CHECK_STATUS := 0,\n    FAILED__CHECK_STATUS := 3,\n}}\n"
    );
    let l = project("kinds", bakery, &recipe, source, test);
    // The gear is low again at the end, so the check fails: exit code 3.
    assert_eq!(on_vm(&l, "scenario__check_status").exit, 3);
    let out = agree(&l, "scenario__check_status");
    assert!(out.contains("gear__gear_shared := HIGH__GEAR"), "{out}");
    assert!(out.contains("fast__flag_shared := true"), "{out}");
    assert!(out.contains("ticks__count_i_channel <- 0"), "{out}");
    assert!(out.contains("nothing more"), "{out}");
    assert!(build(&l, "scenario__check_status", Target::host()).is_ok());
}

/// Two programs joined both ways (LN-1360, LN-2164): the sensor sends
/// each count over a link to the logger's channel, which fills and drops
/// its oldest item while the logger waits out its separation; the
/// logger publishes what it took, carried back to the sensor's shared
/// value. Natively as on the VM.
#[test]
fn items_and_values_cross_links_both_ways() {
    let bakery = "program ecus::sensor {
    clock: release_microseconds,
}

program ecus::logger {
    clock: release_microseconds,
}

program ecus::logger_test {
    tests: ecus::logger,
    with: ecus::sensor,
    main: scenario,
}

channel samples__count_i_channel {
    program: ecus::sensor,
    capacity: 2,
}

shared last__count_i_shared {
    program: ecus::sensor,
    initial: 0,
}

task sampler {
    program: ecus::sensor,
    step: sampled__count_i,
    initial: 0,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

channel samples__count_i_channel {
    program: ecus::logger,
    capacity: 2,
}

shared last__count_i_shared {
    program: ecus::logger,
    initial: 0,
}

task logger {
    program: ecus::logger,
    step: logged,
    on: samples__count_i_channel,
    separation: 3__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

link samples {
    from: ecus::sensor::samples__count_i_channel,
    to: ecus::logger::samples__count_i_channel,
    latency: 300__microseconds_i,
}

link seen {
    from: ecus::logger::last__count_i_shared,
    to: ecus::sensor::last__count_i_shared,
    latency: 200__microseconds_i,
}
";
    let sensor = "constant MOST__COUNT_I := 1_000__count_i;

procedure sampled__count_i(old__count_i range 0 .. 1_000__count_i,
        samples__count_i_channel range 0 .. 1_000__count_i,
        last__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SEEN__COUNT_I := latest(last__count_i_shared);
    send(samples__count_i_channel, old__count_i);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: sensor sends {old__count_i}, logger saw {SEEN__COUNT_I}\\n\");
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end sampled__count_i;
";
    let logger = "procedure logged(sample__count_i range 0 .. 1_000__count_i,
        samples__count_i_channel range 0 .. 1_000__count_i,
        last__count_i_shared range 0 .. 1_000__count_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant LOST__COUNT_I := samples__count_i_channel.dropped();
    publish(last__count_i_shared, sample__count_i);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: logger takes {sample__count_i}, {LOST__COUNT_I} lost\\n\");
    return;
} end logged;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 8_000__release_microseconds_i;

procedure scenario(samples__count_i_channel range 0 .. 1_000__count_i,
        last__count_i_shared range 0 .. 1_000__count_i) {
    watch(samples__count_i_channel);
    watch(last__count_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let dir = std::env::temp_dir().join(format!("lane-oven-links-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ecus")).unwrap();
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    std::fs::write(dir.join("sys.recipe"), RECIPE).unwrap();
    std::fs::write(dir.join("ecus").join("sensor.lane"), sensor).unwrap();
    std::fs::write(dir.join("ecus").join("logger.lane"), logger).unwrap();
    std::fs::write(dir.join("ecus").join("logger_test.lane"), test).unwrap();
    let l = load(&dir.join("ecus").join("logger_test.lane"));
    let out = agree(&l, "scenario");
    assert!(out.contains("samples__count_i_channel <- 0"), "{out}");
    assert!(
        out.contains("was full and dropped its oldest item"),
        "{out}"
    );
    assert!(out.contains("last__count_i_shared := "), "{out}");
    assert!(!out.contains("logger saw 0\n7000"), "{out}");
    assert!(build(&l, "scenario", Target::host()).is_ok());
}
