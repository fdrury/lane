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
    // The Cortex-M4 kernel too (LN-2005), where the scenario's results
    // don't depend on the target's clock: a step that reads
    // `clock_time()` reads the cycles counted, which the VM can't know.
    let reads_clock = l
        .sources
        .file_table()
        .iter()
        .any(|(_, src)| src.contains("clock_time("));
    if !reads_clock {
        // The M4 measures each job against its budget, which the VM, in
        // logical time, never does: a step that takes longer than its
        // budget at 168 MHz is stopped there (LN-2346). The run is then
        // compared at a clock a hundred times faster, where only the
        // kernel's logic, not the chip's speed, is checked.
        let overruns = |out: &str| out.matches("overran its budget").count();
        let mut m4 = on_cortex_m4(l, entry, None);
        if let Some(r) = &m4 {
            if overruns(&r.stdout) > overruns(&vm.stdout) {
                eprintln!(
                    "note: a job of `{entry}` takes longer than its budget on the cortex-m4 at {} MHz; compared at a hundred times that",
                    crate::native::thumb::gen::kernel::DEFAULT_MHZ
                );
                m4 = on_cortex_m4(
                    l,
                    entry,
                    Some(crate::native::thumb::gen::kernel::DEFAULT_MHZ * 100),
                );
            }
        }
        if let Some(m4) = m4 {
            assert_eq!(
                m4, vm,
                "the Cortex-M4 kernel and the VM disagree on `{entry}`"
            );
        }
    }
    vm.stdout
}

/// The scenario built for the Cortex-M4 with Oven on SysTick (LN-2005)
/// and run in the emulator: `None` where the emulator isn't installed;
/// a note and `None` for what the kernel doesn't run yet (L1430).
pub(crate) fn on_cortex_m4(l: &Loaded, entry: &str, mhz: Option<u64>) -> Option<Ran> {
    let system = l.system.as_ref().expect("a test program's system");
    let built = crate::native::thumb::build_tasks(
        &l.program,
        system,
        entry,
        l.sources.file_table(),
        &crate::native::thumb::Layout::default_map(),
        mhz.unwrap_or_else(|| {
            std::env::var("LANE_M4_MHZ")
                .ok()
                .and_then(|m| m.parse().ok())
                .unwrap_or(crate::native::thumb::gen::kernel::DEFAULT_MHZ)
        }),
    );
    let elf = match built {
        Ok(o) => o.elf,
        Err(d) if d.code == "L1430" || d.code == "L1300" || d.code == "L1304" => {
            eprintln!(
                "note: the cortex-m4 kernel doesn't run `{entry}` yet: {}",
                d.message
            );
            return None;
        }
        Err(d) => panic!(
            "the scenario `{entry}` must build for the cortex-m4:\n{}",
            l.sources.render(&d)
        ),
    };
    let r = crate::native::thumb::tests::run_elf(entry, &elf, &[])?;
    Some(Ran {
        stdout: r.stdout,
        error: code_in(&r.stderr),
        exit: r.exit,
    })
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

/// Connections of characters, nullable values, and records holding an
/// array and text, kept and watched on the Cortex-M4 as on the VM
/// (LN-2343): a character shared value, a nullable one, and a channel of
/// records.
#[test]
fn characters_nullables_arrays_and_text_on_connections_agree() {
    let recipe = format!(
        "{RECIPE}\nrecord plot {{\n    cells__count_i[3__count_i] range 0 .. 9__count_i;\n    label__text[4__count_i];\n}}\n"
    );
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

shared letter__character_shared {
    program: sys,
    initial: START__CHARACTER,
}

shared level__count_i_n_shared {
    program: sys,
    initial: 0,
}

channel plots__plot_channel {
    program: sys,
    capacity: 2,
}

task writer {
    program: sys,
    step: written__count_i,
    initial: 0,
    every: 1__milliseconds_i,
    offset: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 100__microseconds_i,
    above: reader,
}

task reader {
    program: sys,
    step: read,
    on: plots__plot_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 100__microseconds_i,
}
";
    let source = "constant START__CHARACTER := \"a\";
constant MOST__COUNT_I := 9__count_i;

procedure written__count_i(old__count_i range 0 .. 9__count_i,
        letter__character_shared,
        level__count_i_n_shared range 0 .. 9__count_i,
        plots__plot_channel) range 0 .. 9__count_i {
    publish(letter__character_shared, \"z\");
    publish(level__count_i_n_shared, old__count_i);
    send(plots__plot_channel, plot {
        cells__count_i := { all := old__count_i },
        label__text := \"ab\",
    });
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end written__count_i;

procedure read(plot__plot, plots__plot_channel, letter__character_shared,
        level__count_i_n_shared range 0 .. 9__count_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant LETTER__CHARACTER := latest(letter__character_shared);
    constant LEVEL__COUNT_I_N := latest(level__count_i_n_shared);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: {plot__plot.label__text} {plot__plot.cells__count_i[first]} {LETTER__CHARACTER} {LEVEL__COUNT_I_N}\\n\");
    return;
} end read;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 3_500__release_microseconds_i;

procedure scenario(letter__character_shared,
        level__count_i_n_shared range 0 .. 9__count_i,
        plots__plot_channel) {
    watch(letter__character_shared);
    watch(level__count_i_n_shared);
    watch(plots__plot_channel);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let l = project("m4-values", bakery, &recipe, source, test);
    let out = agree(&l, "scenario");
    assert!(out.contains("2000: ab 1 z 0\n"), "{out}");
    assert!(out.contains("letter__character_shared := z"), "{out}");
    assert!(out.contains("level__count_i_n_shared := 0"), "{out}");
    assert!(
        out.contains(
            "plots__plot_channel <- plot { cells__count_i := {1, 1, 1}, label__text := ab }"
        ),
        "{out}"
    );
    if crate::native::thumb::tests::unicorn().is_some() {
        assert!(on_cortex_m4(&l, "scenario", None).is_some());
    }
}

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

/// The scenario built for `target` with Oven in real time (LN-2248).
fn build_real_time(l: &Loaded, entry: &str, target: Target) -> Result<Vec<u8>, Diagnostic> {
    let system = l.system.as_ref().expect("a test program's system");
    crate::native::codegen::build_tasks_with(
        &l.program,
        system,
        entry,
        l.sources.file_table(),
        target,
        None,
        true,
    )
    .map(|o| o.exe)
}

/// Real-time mode (LN-2248): each instant waits for its time on the
/// host's clock, so a job never starts before its release, and the run
/// takes at least as long as the scenario's time. A job that takes
/// longer than its budget on the host is stopped at its end, exactly as
/// the VM stops a job the scenario overruns (LN-508, LN-2352): its task
/// keeps its old state, nothing it published is seen, its fault is
/// reported at its release plus its budget, and the health step is told.
/// So the real-time run of `scenario` writes what the VM writes for
/// `stopped`, which overruns the same three jobs, but for how long each
/// ran on the host.
#[test]
fn real_time_mode_paces_the_instants_and_stops_a_job_past_its_budget() {
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

shared total__count_i_shared {
    program: sys,
    initial: 0,
}

task pacer {
    program: sys,
    step: paced__count_i,
    initial: 0,
    every: 20__milliseconds_i,
    deadline: 20__milliseconds_i,
    budget: 20__milliseconds_i,
}

task worker {
    program: sys,
    step: worked__count_i,
    initial: 0,
    every: 40__milliseconds_i,
    offset: 10__milliseconds_i,
    deadline: 40__milliseconds_i,
    budget: 1__microseconds_i,
}

health monitor {
    program: sys,
    step: told,
    capacity: 4,
    separation: 5__milliseconds_i,
    deadline: 5__milliseconds_i,
    budget: 5__milliseconds_i,
}
";
    let source = "constant MOST__COUNT_I := 1_000__count_i;
constant ROUNDS__COUNT_I := 200_000__count_i;

procedure paced__count_i(old__count_i range 0 .. 1_000__count_i,
        total__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant TOTAL__COUNT_I := latest(total__count_i_shared);
    constant RELEASED__RELEASE_MICROSECONDS_I := release_time();
    constant NOW__RELEASE_MICROSECONDS_I := clock_time();
    start context_early if NOW__RELEASE_MICROSECONDS_I < RELEASED__RELEASE_MICROSECONDS_I {
        write_output(\"{RELEASED__RELEASE_MICROSECONDS_I}: started before its release\\n\");
        leave context_early;
    } end context_early;
    write_output(\"{RELEASED__RELEASE_MICROSECONDS_I}: job {old__count_i} sees {TOTAL__COUNT_I}\\n\");
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end paced__count_i;

procedure worked__count_i(old__count_i range 0 .. 1_000__count_i,
        total__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant RELEASED__RELEASE_MICROSECONDS_I := release_time();
    variable sum__count_i range 0 .. 1_000__count_i := 0;
    start loop_sum if loop_sum.restarts() < ROUNDS__COUNT_I {
        constant K__COUNT_I := 1__count_i + loop_sum.restarts();
        sum__count_i := (sum__count_i + K__COUNT_I) mod 1_000__count_i;
        restart loop_sum;
    } end loop_sum;
    write_output(\"{RELEASED__RELEASE_MICROSECONDS_I}: worker job {old__count_i}\\n\");
    publish(total__count_i_shared, sum__count_i);
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end worked__count_i;

procedure told(fault__task_fault) {
    constant AT__RELEASE_MICROSECONDS_I := fault__task_fault.at__release_microseconds_i;
    write_output(\"{AT__RELEASE_MICROSECONDS_I}: the health step is told\\n\");
    return;
} end told;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 100_000__release_microseconds_i;

procedure scenario(total__count_i_shared range 0 .. 1_000__count_i) {
    watch(total__count_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;

procedure stopped(total__count_i_shared range 0 .. 1_000__count_i) {
    watch(total__count_i_shared);
    overrun(WORKER__TASK_PART);
    overrun(WORKER__TASK_PART);
    overrun(WORKER__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end stopped;
";
    let l = project("real-time", bakery, RECIPE, source, test);
    let vm = on_vm(&l, "scenario");
    assert!(vm.error.is_none(), "{:?}", vm.error);
    assert!(vm.stdout.contains("80000: job 4 sees "), "{}", vm.stdout);
    assert!(vm.stdout.contains("90000: worker job 2"), "{}", vm.stdout);
    let vm = on_vm(&l, "stopped");
    assert!(vm.error.is_none(), "{:?}", vm.error);
    assert!(vm.stdout.contains("90000: worker job 0"), "{}", vm.stdout);
    assert!(
        !vm.stdout.contains("total__count_i_shared := "),
        "{}",
        vm.stdout
    );
    assert_eq!(
        vm.stdout.matches("the health step is told").count(),
        3,
        "{}",
        vm.stdout
    );
    for target in [Target::host(), Target::LinuxX64] {
        if target == Target::LinuxX64 && Target::host() == Target::LinuxX64 {
            continue;
        }
        let exe = build_real_time(&l, "scenario", target).unwrap();
        let started = std::time::Instant::now();
        let Some(native) = run(&exe, target) else {
            continue;
        };
        let took = started.elapsed();
        assert!(
            took >= std::time::Duration::from_millis(100),
            "{target:?}: {took:?}"
        );
        assert_eq!(native.error, None, "{target:?}: {}", native.stdout);
        // The worker's every job is measured past its 1 microsecond and
        // stopped; written as the VM writes a stopped job, with its time.
        let measured = native
            .stdout
            .lines()
            .filter(|l| l.contains(" ns on the host against 1 microseconds"))
            .count();
        assert_eq!(measured, 3, "{target:?}: {}", native.stdout);
        let lines: Vec<String> = native
            .stdout
            .lines()
            .map(|l| match (l.find(", after "), l.find(" microseconds (")) {
                (Some(a), Some(b)) if a < b => {
                    format!("{}{}", &l[..a], &l[b + " microseconds".len()..])
                }
                _ => l.to_string(),
            })
            .collect();
        let expected: Vec<&str> = vm.stdout.lines().collect();
        assert_eq!(lines, expected, "{target:?}");
    }
}

/// The health step stopped at its budget (LN-2355): its own overrun is
/// written, never told to it, so it runs once for the worker's fault and
/// not again for its own; natively as on the VM.
#[test]
fn the_health_step_is_not_told_of_its_own_overrun() {
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

task worker {
    program: sys,
    step: worked,
    every: 10__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 1__milliseconds_i,
}

health monitor {
    program: sys,
    step: told,
    capacity: 4,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 1__milliseconds_i,
}
";
    let source = "procedure worked(void) {
    constant RELEASED__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{RELEASED__RELEASE_MICROSECONDS_I}: worker\\n\");
    return;
} end worked;

procedure told(fault__task_fault) {
    constant AT__RELEASE_MICROSECONDS_I := fault__task_fault.at__release_microseconds_i;
    write_output(\"{AT__RELEASE_MICROSECONDS_I}: the health step is told\\n\");
    return;
} end told;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 30_000__release_microseconds_i;

procedure scenario(void) {
    overrun(WORKER__TASK_PART);
    overrun(MONITOR__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let l = project("health-overrun", bakery, RECIPE, source, test);
    let out = agree(&l, "scenario");
    assert_eq!(out.matches("the health step is told").count(), 1, "{out}");
    assert!(
        out.contains("fault: `monitor` overran its budget and was stopped"),
        "{out}"
    );
    assert!(
        out.contains("fault: `worker` overran its budget and was stopped"),
        "{out}"
    );
}

/// A time table of partitions (LN-505, LN-2249): `control` runs in the
/// first half of a 20 ms frame and `logging` in the second. The control
/// task's releases are in its windows; the logger, an event task of
/// `logging`, waits for its partition's window to take what `control`
/// sent, natively as on the VM.
const PARTITIONED: &str = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

schedule frame {
    program: sys,
    major_frame: 20__milliseconds_i,
}

window control_window {
    program: sys,
    partition: control,
    offset: 0__milliseconds_i,
    duration: 10__milliseconds_i,
}

window logging_window {
    program: sys,
    partition: logging,
    offset: 10__milliseconds_i,
    duration: 10__milliseconds_i,
}

channel samples__count_i_channel {
    program: sys,
    capacity: 4,
}

task controller {
    program: sys,
    step: controlled__count_i,
    initial: 0,
    every: 20__milliseconds_i,
    offset: 2__milliseconds_i,
    deadline: 20__milliseconds_i,
    budget: 1__milliseconds_i,
    partition: control,
}

task logger {
    program: sys,
    step: logged,
    on: samples__count_i_channel,
    separation: 5__milliseconds_i,
    deadline: 5__milliseconds_i,
    budget: 2__milliseconds_i,
    partition: logging,
}

task monitor {
    program: sys,
    step: monitored,
    every: 20__milliseconds_i,
    offset: 15__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 1__milliseconds_i,
    partition: logging,
}
";

const PARTITIONED_SOURCE: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure controlled__count_i(old__count_i range 0 .. 1_000__count_i,
        samples__count_i_channel range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    send(samples__count_i_channel, old__count_i);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: control sends {old__count_i}\\n\");
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end controlled__count_i;

procedure logged(sample__count_i range 0 .. 1_000__count_i,
        samples__count_i_channel range 0 .. 1_000__count_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: logger takes {sample__count_i}\\n\");
    return;
} end logged;

procedure monitored(void) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: monitor\\n\");
    return;
} end monitored;
";

const PARTITIONED_TEST: &str =
    "constant END__RELEASE_MICROSECONDS_I := 60_000__release_microseconds_i;

procedure scenario(samples__count_i_channel range 0 .. 1_000__count_i) {
    watch(samples__count_i_channel);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// `lane timing` checks each window of a time table against the budgets
/// of the jobs it may hold (LN-2252 (b), L1432): in `logging_window`,
/// four of the logger's jobs (those arriving in the 20 ms since the
/// window last closed, fewer than its channel and the window's own
/// arrivals hold) and the monitor's one.
#[test]
fn lane_timing_checks_each_window_against_its_jobs_budgets() {
    let timing = |bakery: &str| {
        let l = project(
            "window-timing",
            bakery,
            RECIPE,
            PARTITIONED_SOURCE,
            PARTITIONED_TEST,
        );
        let model =
            crate::timing::report::model(l.bakery.as_ref().map(|(b, _)| &**b), None).unwrap();
        crate::timing::report::analyse(&l, &model, false)
    };
    let (out, diags) = timing(PARTITIONED);
    assert!(
        out.contains("windows of the time table `frame` (a 20000 microseconds frame)"),
        "{out}"
    );
    let rows: Vec<&str> = out.lines().filter(|l| l.contains("_window ")).collect();
    assert_eq!(rows.len(), 2, "{out}");
    assert!(
        rows[0].contains("control") && rows[0].contains("1000") && rows[0].contains("fits"),
        "{out}"
    );
    assert!(
        rows[1].contains("logging") && rows[1].contains("9000") && rows[1].contains("fits"),
        "{out}"
    );
    assert!(!diags.iter().any(|d| d.code == "L1432"), "{diags:?}");
    // An item the logger may take arrives just after 18 ms, too late for a
    // 2 ms job in `logging_window` (10 to 20 ms): it waits 12 ms for the
    // next one, then the job answers in 2 (LN-2253).
    let logger = out
        .lines()
        .find(|l| l.trim_start().starts_with("logger "))
        .unwrap_or_else(|| panic!("{out}"));
    assert!(logger.contains("14000 (12000 for a window)"), "{out}");
    // A logger of 3 ms: 4 jobs of 3 and the monitor's 1 are 13 ms.
    let heavy = PARTITIONED.replace(
        "    budget: 2__milliseconds_i,\n    partition: logging,",
        "    budget: 3__milliseconds_i,\n    partition: logging,",
    );
    assert_ne!(heavy, PARTITIONED);
    let (out, diags) = timing(&heavy);
    assert!(out.contains("MAY OVERRUN"), "{out}");
    let d = diags.iter().find(|d| d.code == "L1432").expect("L1432");
    assert_eq!(d.severity, crate::diag::Severity::Warning);
    assert!(
        d.message.contains("the window `logging_window` of `logging` is 10000 microseconds, and the jobs it may hold have budgets of 13000 microseconds"),
        "{}",
        d.message
    );
}

#[test]
fn a_time_table_runs_each_partition_in_its_windows() {
    let l = project(
        "partitions",
        PARTITIONED,
        RECIPE,
        PARTITIONED_SOURCE,
        PARTITIONED_TEST,
    );
    let schedule = l.system.as_ref().unwrap().schedule.clone().unwrap();
    assert_eq!(schedule.major_frame, 20_000);
    assert_eq!(schedule.partitions, ["control", "logging"]);
    let out = agree(&l, "scenario");
    assert_eq!(
        out.replace("\r\n", "\n"),
        "2000: control sends 0
2000 microseconds: samples__count_i_channel <- 0
10000: logger takes 0
15000: monitor
22000: control sends 1
22000 microseconds: samples__count_i_channel <- 1
30000: logger takes 1
35000: monitor
42000: control sends 2
42000 microseconds: samples__count_i_channel <- 2
50000: logger takes 2
55000: monitor
"
    );
    assert!(build(&l, "scenario", Target::host()).is_ok());
    // Without the table, the logger takes each item as it is sent: the
    // steps are the same code under both policies (LN-505).
    let plain = PARTITIONED
        .split("schedule frame {")
        .next()
        .unwrap()
        .to_string()
        + &PARTITIONED[PARTITIONED.find("channel samples").unwrap()..]
            .replace("    partition: control,\n", "")
            .replace("    partition: logging,\n", "");
    let l = project(
        "unpartitioned",
        &plain,
        RECIPE,
        PARTITIONED_SOURCE,
        PARTITIONED_TEST,
    );
    let out = agree(&l, "scenario");
    assert!(out.contains("2000: logger takes 0"), "{out}");
}

/// Each check of a time table (LN-2249), by its code.
#[test]
fn a_time_table_is_checked() {
    let codes = |bakery: &str| -> Vec<String> {
        let dir = std::env::temp_dir().join(format!(
            "lane-oven-table-{}-{}",
            std::process::id(),
            bakery.len()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
        std::fs::write(dir.join("sys.recipe"), RECIPE).unwrap();
        std::fs::write(dir.join("sys.lane"), PARTITIONED_SOURCE).unwrap();
        std::fs::write(dir.join("test.lane"), PARTITIONED_TEST).unwrap();
        let l = crate::project::load(&dir.join("test.lane"), PARTITIONED_TEST).unwrap();
        let mut out: Vec<String> = l
            .diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| d.code.to_string())
            .collect();
        out.sort();
        out.dedup();
        out
    };
    let without = |from: &str, to: &str| {
        let (a, b) = (
            PARTITIONED.find(from).unwrap(),
            PARTITIONED.find(to).unwrap(),
        );
        format!("{}{}", &PARTITIONED[..a], &PARTITIONED[b..])
    };
    assert!(codes(PARTITIONED).is_empty());
    // A partition, and windows, with no schedule.
    assert_eq!(
        codes(&without("schedule frame", "window control_window")),
        ["L1403"]
    );
    // Two schedules.
    assert_eq!(
        codes(&PARTITIONED.replace(
            "window control_window",
            "schedule other {\n    program: sys,\n    major_frame: 20__milliseconds_i,\n}\n\nwindow control_window"
        )),
        ["L1404"]
    );
    // Windows that overlap, and one past the frame.
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    offset: 10__milliseconds_i,\n    duration: 10__milliseconds_i,",
            "    offset: 8__milliseconds_i,\n    duration: 10__milliseconds_i,"
        )),
        ["L1405"]
    );
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    offset: 10__milliseconds_i,\n    duration: 10__milliseconds_i,",
            "    offset: 10__milliseconds_i,\n    duration: 11__milliseconds_i,"
        )),
        // The window is left out, so `logging` has none.
        ["L1405", "L1406"]
    );
    // A task with no partition, and one with no window.
    assert_eq!(
        codes(&PARTITIONED.replace("    partition: control,\n}", "}")),
        ["L1406"]
    );
    assert_eq!(
        codes(&PARTITIONED.replace("    partition: control,\n}", "    partition: nowhere,\n}")),
        ["L1406"]
    );
    // A period that doesn't divide the frame.
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    every: 20__milliseconds_i,\n    offset: 2__milliseconds_i,\n    deadline: 20__milliseconds_i,",
            "    every: 15__milliseconds_i,\n    offset: 2__milliseconds_i,\n    deadline: 15__milliseconds_i,"
        )),
        ["L1407"]
    );
    // A release outside its partition's windows, and one too late in
    // its window for its budget.
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    offset: 2__milliseconds_i,",
            "    offset: 12__milliseconds_i,"
        )),
        ["L1408"]
    );
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    offset: 2__milliseconds_i,",
            "    offset: 9_500__microseconds_i,"
        )),
        ["L1408"]
    );
    // An event task whose budget no window holds.
    assert_eq!(
        codes(&PARTITIONED.replace(
            "    separation: 5__milliseconds_i,\n    deadline: 5__milliseconds_i,\n    budget: 2__milliseconds_i,",
            "    separation: 12__milliseconds_i,\n    deadline: 12__milliseconds_i,\n    budget: 11__milliseconds_i,"
        )),
        ["L1409"]
    );
}

/// Watched records, floats and bit patterns, and a record of 320 bytes
/// crossing a link (LN-2243): natively as on the VM.
#[test]
fn records_floats_and_bit_patterns_are_watched_and_cross_links() {
    let fields: Vec<String> = (1..=40).map(|k| format!("f{k}__count_i")).collect();
    let decl: String = fields
        .iter()
        .map(|f| format!("    {f} range 0 .. 1_000__count_i;\n"))
        .collect();
    let lit: Vec<String> = fields
        .iter()
        .map(|f| format!("        {f} := old__count_i,\n"))
        .collect();
    let recipe = format!(
        "{RECIPE}unit volts;\n\nrecord frame {{\n{decl}}}\n\nrecord note {{\n    level__volts_f;\n    pattern__bits16;\n    on__flag;\n    gear__gear;\n}}\n"
    );
    let mut bakery = String::from(
        "program ecus::sensor {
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

task sampler {
    program: ecus::sensor,
    step: sampled__count_i,
    initial: 0,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

task logger {
    program: ecus::logger,
    step: logged,
    on: frames__frame_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

task noter {
    program: ecus::logger,
    step: noted,
    on: notes__note_channel,
    separation: 1__milliseconds_i,
    deadline: 900__microseconds_i,
    budget: 10__microseconds_i,
}
",
    );
    for side in ["sensor", "logger"] {
        for c in ["frames__frame_channel", "notes__note_channel"] {
            bakery.push_str(&format!(
                "\nchannel {c} {{\n    program: ecus::{side},\n    capacity: 2,\n}}\n"
            ));
        }
    }
    for (name, c) in [
        ("frames", "frames__frame_channel"),
        ("notes", "notes__note_channel"),
    ] {
        bakery.push_str(&format!(
            "\nlink {name} {{\n    from: ecus::sensor::{c},\n    to: ecus::logger::{c},\n    latency: 300__microseconds_i,\n}}\n"
        ));
    }
    let sensor = format!(
        "constant MOST__COUNT_I := 1_000__count_i;
constant LEVEL__VOLTS_F := 0.1__volts_f;
constant PATTERN__BITS16 := 0x0A5F;

procedure sampled__count_i(old__count_i range 0 .. 1_000__count_i,
        frames__frame_channel, notes__note_channel) range 0 .. 1_000__count_i {{
    send(frames__frame_channel, frame {{
{}    }});
    send(notes__note_channel, note {{
        level__volts_f := LEVEL__VOLTS_F,
        pattern__bits16 := PATTERN__BITS16,
        on__flag := true,
        gear__gear := HIGH__GEAR,
    }});
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
}} end sampled__count_i;
",
        lit.concat()
    );
    let logger = "procedure logged(frame__frame, frames__frame_channel) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: logger takes {frame__frame.f40__count_i}\\n\");
    return;
} end logged;

procedure noted(note__note, notes__note_channel) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: noted\\n\");
    return;
} end noted;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 3_000__release_microseconds_i;

procedure scenario(frames__frame_channel, notes__note_channel) {
    watch(frames__frame_channel);
    watch(notes__note_channel);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let dir = std::env::temp_dir().join(format!("lane-oven-watched-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ecus")).unwrap();
    std::fs::write(dir.join("lane.bakery"), &bakery).unwrap();
    std::fs::write(dir.join("sys.recipe"), &recipe).unwrap();
    std::fs::write(dir.join("ecus").join("sensor.lane"), &sensor).unwrap();
    std::fs::write(dir.join("ecus").join("logger.lane"), logger).unwrap();
    std::fs::write(dir.join("ecus").join("logger_test.lane"), test).unwrap();
    let l = load(&dir.join("ecus").join("logger_test.lane"));
    if let Err(d) = build(&l, "scenario", Target::host()) {
        panic!("{}", l.sources.render(&d));
    }
    let out = agree(&l, "scenario");
    assert!(out.contains("notes__note_channel <- note { "), "{out}");
    assert!(out.contains("pattern__bits16 := 0x0a5f"), "{out}");
    assert!(
        out.contains("level__volts_f := 0.1000000000000000055511151231257827021181583404541015625"),
        "{out}"
    );
    assert!(out.contains("f40__count_i := 1 }"), "{out}");
    assert!(out.contains("logger takes 1"), "{out}");
}

/// The Cortex-M4 kernel (LN-2005) runs the idle speed example in the
/// emulator, SysTick and all, and writes what the VM writes: both
/// scenarios, the second with jobs its `overrun` lines make the kernel's
/// budget timer stop.
#[test]
fn the_cortex_m4_kernel_runs_the_idle_speed_example_as_the_vm_does() {
    let l = load(&example("idle-speed/idle_speed_test.lane"));
    for entry in ["idled", "faulted"] {
        let system = l.system.as_ref().unwrap();
        let built = crate::native::thumb::build_tasks(
            &l.program,
            system,
            entry,
            l.sources.file_table(),
            &crate::native::thumb::Layout::default_map(),
            crate::native::thumb::gen::kernel::DEFAULT_MHZ,
        );
        assert!(built.is_ok(), "{:?}", built.err().map(|d| d.message));
        if let Some(m4) = on_cortex_m4(&l, entry, None) {
            assert_eq!(m4, on_vm(&l, entry), "`{entry}` on the Cortex-M4");
        }
    }
}

/// A job that really runs past its budget on the Cortex-M4 is stopped by
/// the kernel's SysTick budget timer (LN-508, LN-2342): its fault written
/// at its release plus its budget, its publication never seen, its task
/// keeping its old state; the VM, where a job takes no time, sees none.
#[test]
fn the_cortex_m4_kernel_stops_a_job_past_its_budget() {
    let bakery = "program sys {
    clock: release_microseconds,
}

program test {
    tests: sys,
    main: scenario,
}

shared level__count_i_shared {
    program: sys,
    initial: 0,
}

task spinner {
    program: sys,
    step: spun__count_i,
    initial: 0,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 5__microseconds_i,
}

task reader {
    program: sys,
    step: read,
    every: 1__milliseconds_i,
    offset: 500__microseconds_i,
    deadline: 500__microseconds_i,
    budget: 100__microseconds_i,
}
";
    let source = "constant SPINS__COUNT_I := 5_000__count_i;
constant MOST__COUNT_I := 1_000_000__count_i;

procedure spun__count_i(old__count_i range 0 .. 1_000__count_i,
        level__count_i_shared range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    variable sum__count_i range 0 .. 1_000_000__count_i := 0;
    start loop_c {
        sum__count_i := minimum(sum__count_i + 1__count_i, MOST__COUNT_I);
        restart loop_c if loop_c.restarts() < SPINS__COUNT_I;
        leave loop_c;
    } end loop_c;
    publish(level__count_i_shared, minimum(old__count_i + 1__count_i, 1_000__count_i));
    return minimum(old__count_i + 1__count_i, 1_000__count_i);
} end spun__count_i;

procedure read(level__count_i_shared range 0 .. 1_000__count_i) {
    constant LEVEL__COUNT_I := latest(level__count_i_shared);
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: level {LEVEL__COUNT_I}\\n\");
    return;
} end read;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 3_000__release_microseconds_i;

procedure scenario(level__count_i_shared range 0 .. 1_000__count_i) {
    watch(level__count_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let l = project("m4-budget", bakery, RECIPE, source, test);
    let vm = on_vm(&l, "scenario");
    assert!(vm.stdout.contains("500: level 0\n"), "{}", vm.stdout);
    assert!(vm.stdout.contains("1500: level 1\n"), "{}", vm.stdout);
    assert!(!vm.stdout.contains("fault"), "{}", vm.stdout);
    let Some(m4) = on_cortex_m4(&l, "scenario", None) else {
        return;
    };
    assert_eq!(m4.exit, 0, "{m4:?}");
    assert!(
        m4.stdout.contains(
            "5 microseconds: fault: `spinner` overran its budget and was stopped (OVERRUN__TASK_FAULT_KIND, SPINNER__TASK_PART)\n"
        ),
        "{}",
        m4.stdout
    );
    // Every job is stopped, so the reader sees the first value all along.
    for line in ["1500: level 0\n", "2500: level 0\n"] {
        assert!(m4.stdout.contains(line), "{}", m4.stdout);
    }
    assert!(!m4.stdout.contains("level 1"), "{}", m4.stdout);
    assert!(
        !m4.stdout.contains("level__count_i_shared := 1"),
        "{}",
        m4.stdout
    );
}
