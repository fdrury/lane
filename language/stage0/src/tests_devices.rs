//! Device registers (LN-560 to LN-563, LN-573): a program with tasks whose
//! steps reach registers of a chip's target file through `_device`
//! parameters wired in the bakery, the checks on that wiring (L1263, L1265)
//! and on `read_device` and `write_device` (L1264, L0806, L0854, L0855),
//! and the VM's simulated device memory, driven by a test program's
//! scenario (LN-1265).

use std::path::PathBuf;

use crate::diag::{Diagnostic, Severity};
use crate::project::Loaded;

const UNITS: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
";

/// The sample chip's target file and recipe, as `lane import svd` writes
/// them (`devices/testdata`).
const TARGET: &str = include_str!("devices/testdata/demo_mcu.target");
const CHIP_RECIPE: &str = include_str!("devices/testdata/demo_mcu.recipe");

/// The program blocks: `sys` with tasks on the target `demo`, and its
/// test program `test`, whose scenario is `scenario`.
const PROGRAMS: &str = "program sys {
    clock: release_microseconds,
    target: demo,
}

program test {
    tests: sys,
    main: scenario,
}

target demo {
    chip: \"demo_mcu.target\",
}
";

/// The timer's interrupt step: counts a tick when one is pending, and
/// clears the pending flag, writing every other field back as it read it.
const TICKED: &str = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    constant NOW__TIMER1_CONTROL := read_device(control__timer1_control_device);
    return old__count_i if not NOW__TIMER1_CONTROL.pending__flag;
    write_device(control__timer1_control_device, timer1_control_setting {
        enable__flag := NOW__TIMER1_CONTROL.enable__flag,
        mode__timer1_control_mode_n := NOW__TIMER1_CONTROL.mode__timer1_control_mode_n,
        prescale__count_i := NOW__TIMER1_CONTROL.prescale__count_i,
        clear_pending__flag := true,
    });
    return (old__count_i + 1__count_i) mod 65_536__count_i;
} end ticked__count_i;
";

const TICK_BAKERY: &str = "device control__timer1_control_device {
    program: sys,
    register: timer1_control,
}

interrupt timer_tick {
    program: sys,
    step: ticked__count_i,
    initial: 0,
    vector: timer1,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
";

const RUN_ONLY: &str = "constant END__RELEASE_MICROSECONDS_I := 1_000__release_microseconds_i;

procedure scenario(void) {
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// A project in a folder of its own: the bakery (after the program
/// blocks), the target file, the recipes, `sys.lane`, and `test.lane`.
fn project(name: &str, target: &str, bakery: &str, source: &str, test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lane-devices-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lane.bakery"), format!("{PROGRAMS}\n{bakery}")).unwrap();
    std::fs::write(dir.join("demo_mcu.target"), target).unwrap();
    std::fs::write(dir.join("demo_mcu.recipe"), CHIP_RECIPE).unwrap();
    std::fs::write(dir.join("sys.recipe"), UNITS).unwrap();
    std::fs::write(dir.join("sys.lane"), source).unwrap();
    std::fs::write(dir.join("test.lane"), test).unwrap();
    dir
}

/// The test program, loaded with the program it tests.
fn tested(name: &str, bakery: &str, source: &str, test: &str) -> Loaded {
    tested_on(name, TARGET, bakery, source, test)
}

fn tested_on(name: &str, target: &str, bakery: &str, source: &str, test: &str) -> Loaded {
    let dir = project(name, target, bakery, source, test);
    crate::project::load(&dir.join("test.lane"), test).unwrap()
}

fn errors(l: &Loaded) -> Vec<&Diagnostic> {
    l.diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

/// The first error with `code`, or a panic showing every diagnostic.
fn error<'a>(l: &'a Loaded, code: &str) -> &'a Diagnostic {
    errors(l)
        .into_iter()
        .find(|d| d.code == code)
        .unwrap_or_else(|| panic!("no {code} in {:#?}", l.diags))
}

/// Run the test program's scenario: what it wrote, or the error.
fn run(l: &Loaded) -> Result<String, String> {
    if !errors(l).is_empty() {
        return Err(format!("{:#?}", l.diags));
    }
    let system = l
        .system
        .as_ref()
        .unwrap_or_else(|| panic!("{:#?}", l.diags));
    // LN-511: Oven, the native kernel, writes what the VM does (devices
    // are not simulated by Oven yet, LN-2243: skipped, with a note).
    crate::native::kernel::tests::agree(l, "scenario");
    let mut out = Vec::new();
    let process = crate::process::Process::new(
        Vec::new(),
        Box::new(std::io::empty()),
        Box::new(std::io::sink()),
    );
    crate::tasks::run::run_scenario(
        &l.program,
        system,
        "scenario",
        std::env::temp_dir(),
        &mut out,
        process,
    )
    .map_err(|e| format!("{e:#?}"))?;
    Ok(String::from_utf8(out).unwrap())
}

/// The scenario is the timer: it sets the control register with a tick
/// pending and raises the interrupt; the step reads the register, counts,
/// and writes the pending flag clear; the scenario reads back what the
/// step wrote. Then a spurious interrupt: nothing pending, nothing
/// written.
#[test]
fn a_step_reads_and_writes_a_register() {
    let test = "constant SPURIOUS__RELEASE_MICROSECONDS_I := 2_000__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 5_000__release_microseconds_i;

procedure scenario(control__timer1_control_device) {
    watch(control__timer1_control_device);
    write_device(control__timer1_control_device, timer1_control {
        enable__flag := true,
        mode__timer1_control_mode_n := PERIODIC__TIMER1_CONTROL_MODE,
        prescale__count_i := 99__count_i,
        pending__flag := true,
    });
    raise(TIMER_TICK__TASK_PART);
    run_until(SPURIOUS__RELEASE_MICROSECONDS_I);
    shown(control__timer1_control_device);
    write_device(control__timer1_control_device, timer1_control {
        enable__flag := true,
        mode__timer1_control_mode_n := ONE_SHOT__TIMER1_CONTROL_MODE,
        prescale__count_i := 7__count_i,
        pending__flag := false,
    });
    raise(TIMER_TICK__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;

procedure shown(control__timer1_control_device) {
    constant WRITTEN__TIMER1_CONTROL_SETTING := read_device(control__timer1_control_device);
    return if not WRITTEN__TIMER1_CONTROL_SETTING.clear_pending__flag;
    write_output(\"cleared, prescale {WRITTEN__TIMER1_CONTROL_SETTING.prescale__count_i}\\n\");
    return;
} end shown;
";
    let l = tested("tick", TICK_BAKERY, TICKED, test);
    let out = run(&l).unwrap();
    assert_eq!(
        out,
        "0 microseconds: control__timer1_control_device := 0x8000_6303 (the device)\n\
         0 microseconds: control__timer1_control_device := 0x8000_6303\n\
         cleared, prescale 99\n\
         2000 microseconds: control__timer1_control_device := 0x0000_0701 (the device)\n",
        "{out}"
    );
}

/// The simulated device starts at the register's reset value, and holds
/// what was last written to it: a read-write register reads back the
/// step's write.
#[test]
fn device_memory_starts_at_reset_and_holds_writes() {
    let bakery = "device reload__timer1_reload_device {
    program: sys,
    register: timer1_reload,
}

task reloader {
    program: sys,
    step: reloaded__count_i,
    initial: 0,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
";
    // Each period: report what the register holds, then halve it.
    let source = "constant HALVES__COUNT_I := 2__count_i;

procedure reloaded__count_i(old__count_i range 0 .. 65_535__count_i,
        reload__timer1_reload_device) range 0 .. 65_535__count_i {
    constant NOW__TIMER1_RELOAD := read_device(reload__timer1_reload_device);
    write_output(\"reload {NOW__TIMER1_RELOAD.value__count_i}\\n\");
    write_device(reload__timer1_reload_device, timer1_reload {
        value__count_i := (NOW__TIMER1_RELOAD.value__count_i / HALVES__COUNT_I).round_toward_zero(),
    });
    return NOW__TIMER1_RELOAD.value__count_i;
} end reloaded__count_i;
";
    let test = "constant END__RELEASE_MICROSECONDS_I := 3_500__release_microseconds_i;

procedure scenario(void) {
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let l = tested("reset", bakery, source, test);
    let out = run(&l).unwrap();
    assert_eq!(
        out, "reload 65535\nreload 32767\nreload 16383\nreload 8191\n",
        "{out}"
    );
}

/// A read discarded with `null :=` is the access alone, as a FIFO's pop.
#[test]
fn a_discarded_read_is_an_access() {
    let bakery = "device data__uart1_data_device {
    program: sys,
    register: uart1_data,
}

task drain {
    program: sys,
    step: drained,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
";
    let source = "procedure drained(data__uart1_data_device) {
    null := read_device(data__uart1_data_device);
    return;
} end drained;
";
    let l = tested("discard", bakery, source, RUN_ONLY);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    run(&l).unwrap();
}

#[test]
fn writing_a_read_only_register_is_an_error() {
    let bakery = "device count__timer1_count_device {
    program: sys,
    register: timer1_count,
}

task counter {
    program: sys,
    step: counted,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
";
    let source = "procedure counted(count__timer1_count_device) {
    write_device(count__timer1_count_device, timer1_count {
        value__count_i := 0,
    });
    return;
} end counted;
";
    let l = tested("read-only", bakery, source, RUN_ONLY);
    let d = error(&l, "L1264");
    assert!(
        d.message.contains("`timer1_count` is read-only"),
        "{}",
        d.message
    );
}

#[test]
fn a_write_record_names_every_field() {
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    write_device(control__timer1_control_device, timer1_control_setting {
        enable__flag := true,
        clear_pending__flag := true,
    });
    return old__count_i;
} end ticked__count_i;
";
    let l = tested("missing-field", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L0806");
    assert!(
        d.message
            .contains("missing `mode__timer1_control_mode_n`, `prescale__count_i`"),
        "{}",
        d.message
    );
}

#[test]
fn a_write_takes_the_write_record() {
    // The read record written back as it was read would clear the
    // pending flag by accident: refused (LN-562).
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    constant NOW__TIMER1_CONTROL := read_device(control__timer1_control_device);
    write_device(control__timer1_control_device, NOW__TIMER1_CONTROL);
    return old__count_i;
} end ticked__count_i;
";
    let l = tested("wrong-record", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L1264");
    assert!(
        d.message
            .contains("takes a `timer1_control_setting`, and this is a `timer1_control`"),
        "{}",
        d.message
    );
    assert!(
        d.help.as_deref().unwrap_or("").contains("copy each field"),
        "{d:#?}"
    );
}

#[test]
fn a_read_stands_alone() {
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    return old__count_i if read_device(control__timer1_control_device).pending__flag;
    return old__count_i;
} end ticked__count_i;
";
    let l = tested("nested-read", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L1264");
    assert!(d.message.contains("stands alone"), "{}", d.message);
    // And into a name of another record.
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    constant NOW__TIMER1_RELOAD := read_device(control__timer1_control_device);
    return old__count_i;
} end ticked__count_i;
";
    let l = tested("read-into", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L1264");
    assert!(
        d.message.contains("gives a `timer1_control`"),
        "{}",
        d.message
    );
}

#[test]
fn a_device_is_used_only_through_its_built_ins() {
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    constant COPY__TIMER1_CONTROL := latest(control__timer1_control_device);
    return old__count_i;
} end ticked__count_i;
";
    let l = tested("latest", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L0855");
    assert!(d.message.contains("is a device"), "{}", d.message);
    assert!(
        d.help.as_deref().unwrap_or("").contains("read_device"),
        "{d:#?}"
    );
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    log(control__timer1_control_device);
    return old__count_i;
} end ticked__count_i;

procedure log(c__count_i) {
    return;
} end log;
";
    let l = tested("not-a-value", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L0854");
    assert!(d.message.contains("is a device"), "{}", d.message);
    // A function can't take one: it acts on the world.
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    return old__count_i;
} end ticked__count_i;

function pending__flag(control__timer1_control_device) {
    return false;
} end pending__flag;
";
    let l = tested("function", TICK_BAKERY, source, RUN_ONLY);
    let d = error(&l, "L0854");
    assert!(
        d.message.contains("can't take the connection"),
        "{}",
        d.message
    );
}

/// A procedure a step passes its device to reaches the same register.
#[test]
fn a_device_passes_to_a_procedure() {
    let source = "procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
        control__timer1_control_device) range 0 .. 65_535__count_i {
    cleared(control__timer1_control_device);
    return old__count_i;
} end ticked__count_i;

procedure cleared(timer__timer1_control_device) {
    constant NOW__TIMER1_CONTROL := read_device(timer__timer1_control_device);
    write_device(timer__timer1_control_device, timer1_control_setting {
        enable__flag := NOW__TIMER1_CONTROL.enable__flag,
        mode__timer1_control_mode_n := NOW__TIMER1_CONTROL.mode__timer1_control_mode_n,
        prescale__count_i := NOW__TIMER1_CONTROL.prescale__count_i,
        clear_pending__flag := false,
    });
    return;
} end cleared;
";
    let l = tested("passed", TICK_BAKERY, source, RUN_ONLY);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
}

const TWO_TASKS: &str = "device leds__gpioa_set_clear_device {
    program: sys,
    register: gpioa_set_clear,
}

task left {
    program: sys,
    step: lit,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}

task right {
    program: sys,
    step: lit,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 2__microseconds_i,
}
";

const LIT: &str = "procedure lit(leds__gpioa_set_clear_device) {
    write_device(leds__gpioa_set_clear_device, gpioa_set_clear {
        set__count_i := 1__count_i,
        clear__count_i := 0,
    });
    return;
} end lit;
";

#[test]
fn two_tasks_claiming_one_register_is_an_error() {
    let l = tested("two-tasks", TWO_TASKS, LIT, RUN_ONLY);
    let d = error(&l, "L1265");
    assert!(
        d.message
            .contains("the register `gpioa_set_clear` is used by `left` and by `right`"),
        "{}",
        d.message
    );
}

/// A write-only register the target marks `set_and_clear` may be written
/// by several tasks (LN-563).
#[test]
fn a_set_and_clear_register_takes_several_writers() {
    let target = TARGET.replace(
        "    writes: gpioa_set_clear,\n",
        "    writes: gpioa_set_clear,\n    set_and_clear: true,\n",
    );
    assert_ne!(target, TARGET);
    let l = tested_on("set-and-clear", &target, TWO_TASKS, LIT, RUN_ONLY);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    run(&l).unwrap();
}

#[test]
fn the_wiring_chain_is_checked() {
    // A register the target file doesn't have.
    let bakery = TICK_BAKERY.replace("register: timer1_control,", "register: timer9_control,");
    let l = tested("no-register", &bakery, TICKED, RUN_ONLY);
    let d = error(&l, "L1263");
    assert!(
        d.message.contains("has no register `timer9_control`"),
        "{}",
        d.message
    );
    // A program with devices and no target.
    let dir = project("no-target", TARGET, TICK_BAKERY, TICKED, RUN_ONLY);
    let bakery = std::fs::read_to_string(dir.join("lane.bakery"))
        .unwrap()
        .replace("    target: demo,\n", "");
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    let l = crate::project::load(&dir.join("test.lane"), RUN_ONLY).unwrap();
    let d = error(&l, "L1263");
    assert!(d.message.contains("names no target"), "{}", d.message);
    // A device named for another record than its register reads.
    let bakery = TICK_BAKERY.replace("register: timer1_control,", "register: timer1_reload,");
    let l = tested("wrong-name", &bakery, TICKED, RUN_ONLY);
    let d = error(&l, "L1263");
    assert!(
        d.message.contains(
            "says `timer1_control`, and its register `timer1_reload` reads `timer1_reload`"
        ),
        "{}",
        d.message
    );
    // A register the runtime owns.
    let target = TARGET.replace(
        "    writes: timer1_control_setting,\n}\n\n// The counter's value\nregister timer1_count",
        "    writes: timer1_control_setting,\n    owner: runtime,\n}\n\n// The counter's value\nregister timer1_count",
    );
    assert_ne!(target, TARGET);
    let l = tested_on("runtime", &target, TICK_BAKERY, TICKED, RUN_ONLY);
    let d = error(&l, "L1263");
    assert!(d.message.contains("the runtime's own"), "{}", d.message);
    // A target file that doesn't read: its own errors, in its own file.
    let target = TARGET.replace("    width__bits: 32,\n    access: read_write,\n    reset: 0x0000_0000,\n    encoding: timer1_control,", "    width__bits: 24,\n    access: read_write,\n    reset: 0x0000_0000,\n    encoding: timer1_control,");
    let l = tested_on("bad-target", &target, TICK_BAKERY, TICKED, RUN_ONLY);
    let d = error(&l, "L1261");
    assert!(
        d.file.as_deref().unwrap_or("").ends_with("demo_mcu.target"),
        "{d:#?}"
    );
}

/// A register whose encoding is of another width than the register.
#[test]
fn a_register_encoding_has_its_width() {
    let target = TARGET.replace(
        "    address: 0x4000_0008,\n    width__bits: 32,",
        "    address: 0x4000_0008,\n    width__bits: 16,",
    );
    assert_ne!(target, TARGET);
    let bakery = "device reload__timer1_reload_device {
    program: sys,
    register: timer1_reload,
}

task reloader {
    program: sys,
    step: reloaded,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
";
    let source = "procedure reloaded(reload__timer1_reload_device) {
    null := read_device(reload__timer1_reload_device);
    return;
} end reloaded;
";
    let l = tested_on("width", &target, bakery, source, RUN_ONLY);
    let d = error(&l, "L1263");
    assert!(
        d.message
            .contains("is 4 bytes, and the register `timer1_reload` is 16 bits wide"),
        "{}",
        d.message
    );
}

/// The bakery's own form for devices: a `device` block's name ends
/// `_device`, and it names its program and register.
#[test]
fn device_blocks_read() {
    let (b, diags) = crate::bakery::parse(&format!(
        "{PROGRAMS}\ndevice control__timer1_control_device {{\n    program: sys,\n    register: timer1_control,\n}}\n\ndevice wrong__flag_shared {{\n    program: sys,\n    register: r,\n}}\n\ndevice missing__timer1_count_device {{\n    program: sys,\n}}\n"
    ));
    let codes: Vec<(&str, String)> = diags.iter().map(|d| (d.code, d.message.clone())).collect();
    assert!(
        codes
            .iter()
            .any(|(c, m)| *c == "L0884" && m.contains("not named as a device")),
        "{codes:#?}"
    );
    assert!(
        codes
            .iter()
            .any(|(c, m)| *c == "L0883" && m.contains("needs `register`")),
        "{codes:#?}"
    );
    let d = b
        .connections
        .iter()
        .find(|c| c.kind == crate::names::ConnKind::Device)
        .unwrap();
    assert_eq!(d.register.as_ref().unwrap().value, "timer1_control");
    assert_eq!(b.programs[0].target.as_ref().unwrap().value, "demo");
    assert_eq!(b.targets[0].chip.as_ref().unwrap().value, "demo_mcu.target");
}
