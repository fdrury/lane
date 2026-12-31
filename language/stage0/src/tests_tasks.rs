//! Tasks (LN-500 to LN-512): connections in source (L0854, L0855), the
//! wiring against the bakery (L0856 to L0859, L0863, L0864), test
//! programs and their scenarios (L0865, LN-1265), and runs in logical time
//! on the VM.

use std::path::PathBuf;

use crate::diag::{Diagnostic, Severity};
use crate::project::Loaded;

const RECIPE: &str = "unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;
unit seconds;

choice fault_kind {
    SLOW__FAULT_KIND,
    FAST__FAULT_KIND,
}
";

/// The program with tasks, `sys.lane`, and its test program, `test.lane`,
/// whose scenario is `scenario` (LN-1265).
const PROGRAM: &str = "program sys {\n    clock: release_microseconds,\n}\n\nprogram test {\n    tests: sys,\n    main: scenario,\n}\n";

/// A scenario that only runs the system until 1 ms.
const RUN_ONLY: &str = "constant END__RELEASE_MICROSECONDS_I := 1_000__release_microseconds_i;

procedure scenario(void) {
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// A project in a folder of its own: the bakery (after the program
/// blocks), the recipe, `sys.lane`, and the test program `test.lane`.
fn project(name: &str, bakery: &str, source: &str, test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lane-tasks-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lane.bakery"), format!("{PROGRAM}\n{bakery}")).unwrap();
    std::fs::write(dir.join("sys.recipe"), RECIPE).unwrap();
    std::fs::write(dir.join("sys.lane"), source).unwrap();
    std::fs::write(dir.join("test.lane"), test).unwrap();
    dir
}

/// The program with tasks, loaded.
fn load(name: &str, bakery: &str, source: &str) -> Loaded {
    let dir = project(name, bakery, source, RUN_ONLY);
    let path = dir.join("sys.lane");
    crate::project::load(&path, source).unwrap()
}

/// Its test program, `test`, loaded (LN-1265).
fn tested(name: &str, bakery: &str, source: &str, test: &str) -> Loaded {
    let dir = project(name, bakery, source, test);
    let path = dir.join("test.lane");
    crate::project::load(&path, test).unwrap()
}

fn errors(l: &Loaded) -> Vec<&Diagnostic> {
    l.diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .collect()
}

fn codes(l: &Loaded) -> Vec<&'static str> {
    errors(l).iter().map(|d| d.code).collect()
}

/// Run a checked test program's scenario `entry`: what it wrote, or the
/// error.
fn run_entry(l: &Loaded, entry: &str) -> Result<String, String> {
    if !errors(l).is_empty() {
        return Err(format!("{:#?}", l.diags));
    }
    let system = l
        .system
        .as_ref()
        .unwrap_or_else(|| panic!("{:#?}", l.diags));
    // LN-511: Oven, the native kernel, writes what the VM does.
    crate::native::kernel::tests::agree(l, entry);
    let mut out = Vec::new();
    let process = crate::process::Process::new(
        Vec::new(),
        Box::new(std::io::empty()),
        Box::new(std::io::sink()),
    );
    crate::tasks::run::run_scenario(
        &l.program,
        system,
        entry,
        std::env::temp_dir(),
        &mut out,
        process,
    )
    .map_err(|e| format!("{e:#?}"))?;
    Ok(String::from_utf8(out).unwrap())
}

/// Run a test program's bakery scenario, `scenario`.
fn run(l: &Loaded) -> Result<String, String> {
    run_entry(l, "scenario")
}

const PIPE_BAKERY: &str = "shared raw__rpm_i_shared {
    program: sys,
    initial: 0,
    outside: true,
}

shared speed__rpm_i_shared {
    program: sys,
    initial: 0,
}

task sensor {
    program: sys,
    step: sensed,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}

task control {
    program: sys,
    step: controlled__count_i,
    initial: 0,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 10__microseconds_i,
}
";

const PIPE: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure sensed(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    publish(speed__rpm_i_shared, latest(raw__rpm_i_shared));
    return;
} end sensed;

procedure controlled__count_i(old__count_i range 0 .. 1_000__count_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) range 0 .. 1_000__count_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: job {old__count_i} sees {SPEED__RPM_I}\\n\");
    return minimum(old__count_i + 1__count_i, MOST__COUNT_I);
} end controlled__count_i;
";

#[test]
fn shared_values_follow_logical_execution_time() {
    let l = load("let", PIPE_BAKERY, PIPE);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let system = l.system.as_ref().unwrap();
    // LN-506: the shorter deadline is the higher priority.
    assert_eq!(system.tasks[0].priority, 0);
    assert_eq!(system.tasks[1].priority, 1);
    assert_eq!(system.tasks[1].every, Some((2000, 0)));
    let scenario = "constant LOW__RPM_I := 700__rpm_i;
constant HIGH__RPM_I := 900__rpm_i;
constant CHANGE__RELEASE_MICROSECONDS_I := 2_500__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 7_000__release_microseconds_i;

procedure scenario(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    watch(speed__rpm_i_shared);
    publish(raw__rpm_i_shared, LOW__RPM_I);
    run_until(CHANGE__RELEASE_MICROSECONDS_I);
    publish(raw__rpm_i_shared, HIGH__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let t = tested("let-test", PIPE_BAKERY, PIPE, scenario);
    // The sensor's job at 0 reads 700 at once (the scenario writes from
    // outside); what it publishes is seen at its deadline, 1 ms. The
    // control job at 2 ms sees what the sensor's job at 1 ms published,
    // seen at 2 ms: publications come before releases at one instant.
    let out = run(&t).unwrap();
    assert_eq!(
        out,
        "0: job 0 sees 0
1000 microseconds: speed__rpm_i_shared := 700
2000 microseconds: speed__rpm_i_shared := 700
2000: job 1 sees 700
3000 microseconds: speed__rpm_i_shared := 700
4000 microseconds: speed__rpm_i_shared := 900
4000: job 2 sees 900
5000 microseconds: speed__rpm_i_shared := 900
6000 microseconds: speed__rpm_i_shared := 900
6000: job 3 sees 900
"
    );
    // The same every time: nothing depends on how long a job took.
    assert_eq!(run(&t).unwrap(), out);
}

#[test]
fn a_full_channel_drops_its_oldest_item_and_counts_it() {
    let bakery = "channel faults__fault_kind_channel {
    program: sys,
    capacity: 2,
}

task noisy {
    program: sys,
    step: noise,
    every: 10__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 10__microseconds_i,
}

task logger {
    program: sys,
    step: logged,
    on: faults__fault_kind_channel,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}
";
    let source = "procedure noise(faults__fault_kind_channel) {
    send(faults__fault_kind_channel, SLOW__FAULT_KIND);
    send(faults__fault_kind_channel, FAST__FAULT_KIND);
    send(faults__fault_kind_channel, SLOW__FAULT_KIND);
    return;
} end noise;

procedure logged(fault__fault_kind, faults__fault_kind_channel) {
    constant LOST__COUNT_I := faults__fault_kind_channel.dropped();
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    start context_kind on fault__fault_kind {
        SLOW__FAULT_KIND {
            write_output(\"{NOW__RELEASE_MICROSECONDS_I}: slow, {LOST__COUNT_I} dropped\\n\");
            leave context_kind;
        }
        FAST__FAULT_KIND {
            write_output(\"{NOW__RELEASE_MICROSECONDS_I}: fast, {LOST__COUNT_I} dropped\\n\");
            leave context_kind;
        }
    } end context_kind;
    return;
} end logged;
";
    let l = load("drop", bakery, source);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    // Three items in a channel of two: the first is dropped (LN-504).
    // The logger takes one item a release, at least 1 ms apart (3.6).
    // The first drop is a fault, written whether or not a health step
    // is told (LN-1264).
    let until = RUN_ONLY.replace("1_000__", "12_000__");
    let t = tested("drops-test", bakery, source, &until);
    let out = run(&t).unwrap();
    assert_eq!(
        out,
        "0 microseconds: fault: `faults__fault_kind_channel` was full and dropped its oldest item, the first time (DROPPED__TASK_FAULT_KIND, FAULTS__TASK_PART)\n\
         0: fast, 1 dropped\n1000: slow, 1 dropped\n10000: fast, 2 dropped\n11000: slow, 2 dropped\n"
    );
}

const HEALTH_BAKERY: &str = "channel faults__fault_kind_channel {
    program: sys,
    capacity: 1,
}

shared seen__count_i_shared {
    program: sys,
    initial: 0,
}

task counter {
    program: sys,
    step: counted__count_i,
    initial: 0,
    every: 10__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 300__microseconds_i,
    above: reader,
}

task reader {
    program: sys,
    step: read,
    every: 10__milliseconds_i,
    offset: 5__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 10__microseconds_i,
}

task logger {
    program: sys,
    step: logged,
    on: faults__fault_kind_channel,
    separation: 20__milliseconds_i,
    deadline: 20__milliseconds_i,
    budget: 10__microseconds_i,
}

health monitor {
    program: sys,
    step: handled__count_i,
    initial: 0,
    capacity: 4,
    separation: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}
";

const HEALTH: &str = "constant MOST__COUNT_I := 1_000__count_i;

procedure counted__count_i(old__count_i range 0 .. 1_000__count_i,
        seen__count_i_shared range 0 .. 1_000__count_i,
        faults__fault_kind_channel) range 0 .. 1_000__count_i {
    constant NEW__COUNT_I := minimum(old__count_i + 1__count_i, MOST__COUNT_I);
    publish(seen__count_i_shared, NEW__COUNT_I);
    send(faults__fault_kind_channel, SLOW__FAULT_KIND);
    return NEW__COUNT_I;
} end counted__count_i;

procedure read(seen__count_i_shared range 0 .. 1_000__count_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SEEN__COUNT_I := latest(seen__count_i_shared);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: speed {SEEN__COUNT_I}\\n\");
    return;
} end read;

procedure logged(fault__fault_kind) {
    return;
} end logged;

procedure handled__count_i(old__count_i range 0 .. 1_000__count_i, fault__task_fault) range 0 .. 1_000__count_i {
    constant NEW__COUNT_I := minimum(old__count_i + 1__count_i, MOST__COUNT_I);
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant AT__RELEASE_MICROSECONDS_I := fault__task_fault.at__release_microseconds_i;
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: health: fault {NEW__COUNT_I} at {AT__RELEASE_MICROSECONDS_I} from \");
    start context_source on fault__task_fault.source__task_part {
        COUNTER__TASK_PART {
            write_output(\"counter\\n\");
            leave context_source;
        }
        READER__TASK_PART {
            write_output(\"reader\\n\");
            leave context_source;
        }
        LOGGER__TASK_PART {
            write_output(\"logger\\n\");
            leave context_source;
        }
        MONITOR__TASK_PART {
            write_output(\"monitor\\n\");
            leave context_source;
        }
        FAULTS__TASK_PART {
            write_output(\"faults\\n\");
            leave context_source;
        }
    } end context_source;
    return NEW__COUNT_I;
} end handled__count_i;
";

#[test]
fn an_overrunning_job_is_stopped_and_the_health_step_told() {
    let l = load("health", HEALTH_BAKERY, HEALTH);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let system = l.system.as_ref().unwrap();
    assert_eq!(system.health, Some(2));
    // The job released at 10 ms is stopped at its budget: its count is
    // dropped, so the next job counts from the old state, and what it
    // published is never seen (LN-508). What it sent stays sent, so the
    // next job's item fills the channel, and its first drop is told too
    // (LN-1264).
    let scenario = "constant LATE__RELEASE_MICROSECONDS_I := 6_000__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 30_000__release_microseconds_i;

procedure scenario(void) {
    run_until(LATE__RELEASE_MICROSECONDS_I);
    overrun(COUNTER__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let out = run(&tested("health-test", HEALTH_BAKERY, HEALTH, scenario)).unwrap();
    assert_eq!(
        out,
        "5000: speed 0\n\
         10300 microseconds: fault: `counter` overran its budget and was stopped (OVERRUN__TASK_FAULT_KIND, COUNTER__TASK_PART)\n\
         10300: health: fault 1 at 10300 from counter\n\
         15000: speed 1\n\
         20000 microseconds: fault: `faults__fault_kind_channel` was full and dropped its oldest item, the first time (DROPPED__TASK_FAULT_KIND, FAULTS__TASK_PART)\n\
         20000: health: fault 2 at 20000 from faults\n\
         25000: speed 1\n"
    );
    // LN-1301: the source is named, not numbered, so reordering the
    // bakery changes nothing; an `on` over it names every task and
    // channel, like any choice's.
    assert_eq!(
        system.parts,
        vec![
            "COUNTER__TASK_PART",
            "FAULTS__TASK_PART",
            "LOGGER__TASK_PART",
            "MONITOR__TASK_PART",
            "READER__TASK_PART"
        ]
    );
    let blocks: Vec<&str> = HEALTH_BAKERY.split("\n\n").collect();
    let reversed: Vec<&str> = blocks.iter().rev().map(|b| b.trim_end()).collect();
    let l2 = tested(
        "health-reordered",
        &(reversed.join("\n\n") + "\n"),
        HEALTH,
        scenario,
    );
    assert!(errors(&l2).is_empty(), "{:#?}", l2.diags);
    assert_eq!(run(&l2).unwrap(), out);
    let missing = HEALTH.replace(
        "        MONITOR__TASK_PART {\n            write_output(\"monitor\\n\");\n            leave context_source;\n        }\n",
        "",
    );
    let l3 = load("health-missing", HEALTH_BAKERY, &missing);
    let e = errors(&l3);
    assert!(
        e.iter().any(|d| d.message.contains("MONITOR__TASK_PART")),
        "{e:#?}"
    );
    // Two of a program's parts that would be one member (L0290).
    let clash = HEALTH_BAKERY.replace("task logger {", "task faults {");
    let l4 = load("health-clash", &clash, HEALTH);
    assert!(codes(&l4).contains(&"L0290"), "{:#?}", l4.diags);
    // The health step takes the runtime's fault record (L0858), and a
    // scenario makes only a task of the bakery overrun (L0865).
    let wrong = "constant MOST__COUNT_I := 1_000__count_i;

procedure counted__count_i(old__count_i range 0 .. 1_000__count_i,
        seen__count_i_shared range 0 .. 1_000__count_i,
        faults__fault_kind_channel) range 0 .. 1_000__count_i {
    publish(seen__count_i_shared, old__count_i);
    send(faults__fault_kind_channel, SLOW__FAULT_KIND);
    return old__count_i;
} end counted__count_i;

procedure read(seen__count_i_shared range 0 .. 1_000__count_i) {
    constant SEEN__COUNT_I := latest(seen__count_i_shared);
    return;
} end read;

procedure logged(fault__fault_kind) {
    return;
} end logged;

procedure handled__count_i(old__count_i range 0 .. 1_000__count_i, fault__fault_kind) range 0 .. 1_000__count_i {
    return old__count_i;
} end handled__count_i;
";
    assert_eq!(
        codes(&load("health-item", HEALTH_BAKERY, wrong)),
        vec!["L0858"]
    );
    let nobody = scenario.replace("COUNTER__TASK_PART", "FAULTS__TASK_PART");
    let bad = tested("health-nobody", HEALTH_BAKERY, HEALTH, &nobody);
    assert_eq!(codes(&bad), vec!["L0865"], "{:#?}", bad.diags);
    assert!(errors(&bad)[0]
        .message
        .contains("no task, interrupt, or health step"));
}

#[test]
fn interrupts_come_first_and_keep_their_separation() {
    let bakery = "channel edges__count_i_channel {
    program: sys,
    capacity: 8,
}

interrupt edge {
    program: sys,
    step: counted,
    vector: exti3,
    separation: 500__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 2__microseconds_i,
}

task logger {
    program: sys,
    step: logged__count_i,
    initial: 0,
    on: edges__count_i_channel,
    separation: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}
";
    let source = "constant MOST__COUNT_I := 1_000__count_i;

procedure counted(edges__count_i_channel range 0 .. 1_000__count_i) {
    send(edges__count_i_channel, 1__count_i);
    return;
} end counted;

procedure logged__count_i(old__count_i range 0 .. 1_000__count_i, edge__count_i range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: edge {old__count_i}\\n\");
    return minimum(old__count_i + edge__count_i, MOST__COUNT_I);
} end logged__count_i;
";
    let l = load("irq", bakery, source);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let s = l.system.as_ref().unwrap();
    assert!(s.tasks[0].interrupt && s.tasks[0].priority == 0);
    // An edge inside the separation waits for it, as the pending flag
    // holds it (3.7).
    let scenario = "constant FIRST__RELEASE_MICROSECONDS_I := 10__release_microseconds_i;
constant SECOND__RELEASE_MICROSECONDS_I := 200__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 2_000__release_microseconds_i;

procedure scenario(void) {
    run_until(FIRST__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(SECOND__RELEASE_MICROSECONDS_I);
    raise(EDGE__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let t = tested("irq-test", bakery, source, scenario);
    assert_eq!(run(&t).unwrap(), "10: edge 0\n510: edge 1\n");
}

#[test]
fn connections_are_not_values() {
    let bakery = "shared s__rpm_i_shared {\n    program: sys,\n    initial: 0,\n}\n";
    let one = |name: &str, body: &str| {
        let l = load(name, bakery, body);
        let e = errors(&l);
        assert!(!e.is_empty(), "{body}");
        (e[0].code, e[0].message.clone())
    };
    let (c, m) = one("stored", "procedure p(s__rpm_i_shared range 0 .. 9__rpm_i) {\n    variable copy__rpm_i_shared := s__rpm_i_shared;\n    return;\n} end p;\n");
    assert_eq!(c, "L0854", "{m}");
    let (c, m) = one(
        "func",
        "function f__count_i(s__rpm_i_shared range 0 .. 9__rpm_i) range 0 .. 9__count_i {\n    return 0;\n} end f__count_i;\n",
    );
    assert_eq!(c, "L0854");
    assert!(m.contains("can't take the connection"), "{m}");
    let (c, m) = one("compared", "procedure p(s__rpm_i_shared range 0 .. 9__rpm_i, t__rpm_i_shared range 0 .. 9__rpm_i) {\n    write_output(\"{s__rpm_i_shared}\");\n    return;\n} end p;\n");
    assert_eq!(c, "L0854", "{m}");
    let (c, m) = one("latest_channel", "procedure p(c__rpm_i_channel range 0 .. 9__rpm_i) {\n    constant X__RPM_I := latest(c__rpm_i_channel);\n    write_output(X__RPM_I);\n    return;\n} end p;\n");
    assert_eq!(c, "L0855");
    assert!(m.contains("takes a shared value"), "{m}");
    let (c, m) = one("both", "procedure p(s__rpm_i_shared range 0 .. 9__rpm_i) {\n    publish(s__rpm_i_shared, latest(s__rpm_i_shared));\n    return;\n} end p;\n");
    assert_eq!(c, "L0855");
    assert!(m.contains("publishes and reads"), "{m}");
    let (c, _) = one("dropped", "procedure p(s__rpm_i_shared range 0 .. 9__rpm_i) {\n    write_output(s__rpm_i_shared.dropped());\n    return;\n} end p;\n");
    assert_eq!(c, "L0855");
    // Units and ranges cross with the value (R96, R22).
    let (c, m) = one("unit", "procedure p(s__rpm_i_shared range 0 .. 9__rpm_i) {\n    constant X__SECONDS_I := latest(s__rpm_i_shared);\n    write_output(X__SECONDS_I);\n    return;\n} end p;\n");
    assert_eq!(c, "L0713", "{m}");
    let (c, _) = one("range", "constant BIG__RPM_I := 20__rpm_i;\nprocedure p(s__rpm_i_shared range 0 .. 9__rpm_i) {\n    publish(s__rpm_i_shared, BIG__RPM_I);\n    return;\n} end p;\n");
    assert_eq!(c, "L0724");
}

#[test]
fn the_wiring_is_checked_against_the_bakery() {
    let l = load("wiring_ok", PIPE_BAKERY, PIPE);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    // Two writers of one shared value (L0856).
    let two = PIPE.replace(
        "    constant NOW__RELEASE_MICROSECONDS_I := release_time();",
        "    constant NOW__RELEASE_MICROSECONDS_I := release_time();\n    publish(speed__rpm_i_shared, 1__rpm_i);",
    );
    let l = load("two_writers", PIPE_BAKERY, &two);
    assert!(
        codes(&l).contains(&"L0856") || codes(&l).contains(&"L0855"),
        "{:#?}",
        l.diags
    );
    // A reader with no writer, a connection nobody reads (L0857).
    let bakery = PIPE_BAKERY.replace("    outside: true,\n", "");
    let l = load("no_writer", &bakery, PIPE);
    assert_eq!(codes(&l), ["L0857"], "{:#?}", l.diags);
    // Ranges differ across the connection (L0858).
    let other = PIPE.replace(
        "old__count_i range 0 .. 1_000__count_i,\n        speed__rpm_i_shared range 0 .. 9_000__rpm_i",
        "old__count_i range 0 .. 1_000__count_i,\n        speed__rpm_i_shared range 0 .. 100__rpm_i",
    );
    let l = load("ranges", PIPE_BAKERY, &other);
    assert_eq!(codes(&l), ["L0858"], "{:#?}", l.diags);
    // A starting state of another type (L0858).
    let bakery = PIPE_BAKERY.replace(
        "    initial: 0,\n    every",
        "    initial: true,\n    every",
    );
    let l = load("initial", &bakery, PIPE);
    assert_eq!(codes(&l), ["L0858"], "{:#?}", l.diags);
    // A step with state but no `initial`, and an unknown step (L0859).
    let bakery = PIPE_BAKERY.replace("    initial: 0,\n    every", "    every");
    let l = load("no_initial", &bakery, PIPE);
    assert_eq!(codes(&l), ["L0859"], "{:#?}", l.diags);
    let bakery = PIPE_BAKERY.replace("step: sensed,", "step: sensor_step,");
    let l = load("no_step", &bakery, PIPE);
    assert!(codes(&l).contains(&"L0859"), "{:#?}", l.diags);
    // A parameter naming no connection of the bakery (L0859).
    let other = PIPE.replace(
        "speed__rpm_i_shared range 0 .. 9_000__rpm_i) {",
        "speed__rpm_i_shared range 0 .. 9_000__rpm_i,\n        extra__rpm_i_shared range 0 .. 9_000__rpm_i) {",
    );
    let l = load("unknown_conn", PIPE_BAKERY, &other);
    assert!(codes(&l).contains(&"L0859"), "{:#?}", l.diags);
    // A deadline past the period, a time the clock can't count (L0863).
    let bakery = PIPE_BAKERY.replace(
        "    deadline: 2__milliseconds_i,",
        "    deadline: 3__milliseconds_i,",
    );
    let l = load("deadline", &bakery, PIPE);
    assert_eq!(codes(&l), ["L0863"], "{:#?}", l.diags);
    let bakery = PIPE_BAKERY.replace("every: 1__milliseconds_i,", "every: 1__seconds_i,");
    let l = load("unit_time", &bakery, PIPE);
    assert!(codes(&l).contains(&"L0863"), "{:#?}", l.diags);
    // No module-level variables in a program with tasks (R53, L0864).
    let globals = format!("variable shared_count__count_i range 0 .. 9__count_i := 0;\n{PIPE}");
    let l = load("global", PIPE_BAKERY, &globals);
    assert!(codes(&l).contains(&"L0864"), "{:#?}", l.diags);
}

#[test]
fn a_scenario_writes_only_what_the_world_outside_writes() {
    // LN-1265: a test program's scenario is the world outside the
    // program it tests.
    let bad = |name: &str, scenario: &str| -> Vec<(&'static str, String)> {
        let t = tested(name, PIPE_BAKERY, PIPE, scenario);
        errors(&t)
            .iter()
            .map(|d| (d.code, d.message.clone()))
            .collect()
    };
    let head = "constant FIVE__RPM_I := 5__rpm_i;
constant END__RELEASE_MICROSECONDS_I := 5_000__release_microseconds_i;

";
    // A connection a step writes.
    let e = bad(
        "scenario-step",
        &format!("{head}procedure scenario(speed__rpm_i_shared range 0 .. 9_000__rpm_i) {{\n    publish(speed__rpm_i_shared, FIVE__RPM_I);\n    run_until(END__RELEASE_MICROSECONDS_I);\n    return;\n}} end scenario;\n"),
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert_eq!(e[0].0, "L0865");
    assert!(e[0].1.contains("written by a step"), "{e:#?}");
    // A connection the program has none of, and a range that differs.
    let e = bad(
        "scenario-unknown",
        &format!(
            "{head}procedure scenario(torque__rpm_i_shared range 0 .. 9_000__rpm_i) {{\n    return;\n}} end scenario;\n"
        ),
    );
    assert!(
        e.iter()
            .any(|(c, m)| *c == "L0865" && m.contains("names no shared value of `sys`")),
        "{e:#?}"
    );
    let e = bad(
        "scenario-range",
        &format!("{head}procedure scenario(raw__rpm_i_shared range 0 .. 10__rpm_i) {{\n    return;\n}} end scenario;\n"),
    );
    assert_eq!(
        e.iter().map(|(c, _)| *c).collect::<Vec<_>>(),
        vec!["L0858"],
        "{e:#?}"
    );
    // A value outside the connection's range.
    let e = bad(
        "scenario-value",
        "constant HUGE__RPM_I := 99_999__rpm_i;\n\nprocedure scenario(raw__rpm_i_shared range 0 .. 9_000__rpm_i) {\n    publish(raw__rpm_i_shared, HUGE__RPM_I);\n    return;\n} end scenario;\n",
    );
    assert!(!e.is_empty(), "a value outside the range");
    // A time that isn't a reading of the clock.
    let e = bad(
        "scenario-time",
        "constant FIVE__SECONDS_I := 5__seconds_i;\n\nprocedure scenario(void) {\n    run_until(FIVE__SECONDS_I);\n    return;\n} end scenario;\n",
    );
    assert!(!e.is_empty(), "a time in seconds");
    // `raise` names an interrupt; the pipe has none.
    let e = bad(
        "scenario-raise",
        "procedure scenario(void) {\n    raise(SENSOR__TASK_PART);\n    return;\n} end scenario;\n",
    );
    assert_eq!(e.len(), 1, "{e:#?}");
    assert!(e[0].1.contains("is not one"), "{e:#?}");
    // A step can't drive the system, and a program with no test can't.
    let driving = PIPE.replace(
        "    publish(speed__rpm_i_shared, latest(raw__rpm_i_shared));\n",
        "    publish(speed__rpm_i_shared, latest(raw__rpm_i_shared));\n    watch(speed__rpm_i_shared);\n",
    );
    let l = load("scenario-step-drives", PIPE_BAKERY, &driving);
    assert!(codes(&l).contains(&"L0865"), "{:#?}", l.diags);
    let t = tested("scenario-step-drives-test", PIPE_BAKERY, &driving, RUN_ONLY);
    assert!(codes(&t).contains(&"L0865"), "{:#?}", t.diags);
    // The scenario's own checks: it takes only connections.
    let e = bad(
        "scenario-signature",
        "procedure scenario(speed__rpm_i range 0 .. 9_000__rpm_i) {\n    return;\n} end scenario;\n",
    );
    assert!(e.iter().any(|(c, _)| *c == "L0865"), "{e:#?}");
    // Running back in time stops the run.
    let back = "constant LATE__RELEASE_MICROSECONDS_I := 5_000__release_microseconds_i;
constant EARLY__RELEASE_MICROSECONDS_I := 1_000__release_microseconds_i;

procedure scenario(void) {
    run_until(LATE__RELEASE_MICROSECONDS_I);
    run_until(EARLY__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";
    let t = tested("scenario-back", PIPE_BAKERY, PIPE, back);
    let e = run(&t).unwrap_err();
    assert!(e.contains("L0291"), "{e}");
    // A scenario that checks what the system did, with `latest`, and gives
    // a status (R122).
    let checked = "constant LOW__RPM_I := 700__rpm_i;
constant END__RELEASE_MICROSECONDS_I := 2_000__release_microseconds_i;

procedure scenario__check_status(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    variable status__check_status := FAILED__CHECK_STATUS;
    publish(raw__rpm_i_shared, LOW__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    start context_seen if latest(speed__rpm_i_shared) == LOW__RPM_I {
        status__check_status := PASSED__CHECK_STATUS;
        leave context_seen;
    } end context_seen;
    return status__check_status;
} end scenario__check_status;
";
    let dir = project("scenario-status", PIPE_BAKERY, PIPE, checked);
    let bakery = std::fs::read_to_string(dir.join("lane.bakery")).unwrap();
    std::fs::write(
        dir.join("lane.bakery"),
        bakery.replace("main: scenario,", "main: scenario__check_status,"),
    )
    .unwrap();
    std::fs::write(
        dir.join("check.recipe"),
        "choice check_status {\n    PASSED__CHECK_STATUS,\n    FAILED__CHECK_STATUS,\n}\n\nencoding check_status exit_code {\n    PASSED__CHECK_STATUS := 0,\n    FAILED__CHECK_STATUS := 3,\n}\n",
    )
    .unwrap();
    let t = crate::project::load(&dir.join("test.lane"), checked).unwrap();
    assert!(errors(&t).is_empty(), "{:#?}", t.diags);
    let system = t.system.as_ref().unwrap();
    // LN-511: Oven gives the same status natively.
    crate::native::kernel::tests::agree(&t, "scenario__check_status");
    let status = crate::tasks::run::run_scenario(
        &t.program,
        system,
        "scenario__check_status",
        std::env::temp_dir(),
        &mut Vec::new(),
        crate::process::Process::new(
            Vec::new(),
            Box::new(std::io::empty()),
            Box::new(std::io::sink()),
        ),
    )
    .unwrap();
    assert_eq!(status, 0);
}

#[test]
fn native_code_refuses_a_job_s_built_ins() {
    let l = load("native", PIPE_BAKERY, PIPE);
    let out = crate::native::codegen::build_files_for(
        &l.program,
        "sensed",
        l.sources.file_table(),
        crate::native::target::Target::host(),
    );
    let Err(d) = out else {
        panic!("built");
    };
    assert_eq!(d.code, "L0701");
    assert!(d.message.contains("LN-511"), "{}", d.message);
}

/// `lane timing`'s report and diagnostics for a loaded system.
fn timing(l: &Loaded, proven: bool) -> (String, Vec<Diagnostic>) {
    let model = crate::timing::report::model(l.bakery.as_ref().map(|(b, _)| &**b), None).unwrap();
    crate::timing::report::analyse(l, &model, proven)
}

#[test]
fn lane_timing_checks_budgets_and_deadlines() {
    // `slow` runs 900 of every 1000 microseconds, so `late`, below it,
    // can't finish 120 within its deadline (L0873); `busy` does more than
    // its budget allows on the abstract core, one cycle a microsecond
    // (L0874); `spin`'s loop has no bound (L0875).
    let bakery = "task slow {
    program: sys,
    step: idle,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 900__microseconds_i,
    above: late,
}

task late {
    program: sys,
    step: busy,
    every: 4__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 120__microseconds_i,
}

task spinner {
    program: sys,
    step: spin__count_i,
    initial: 0,
    every: 8__milliseconds_i,
    deadline: 8__milliseconds_i,
    budget: 100__microseconds_i,
}
";
    let source = "constant SEVEN__COUNT_I := 7__count_i;
constant TEN__COUNT_I := 10__count_i;

procedure idle(void) {
    return;
} end idle;

procedure busy(void) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    write_output(\"{NOW__RELEASE_MICROSECONDS_I} {NOW__RELEASE_MICROSECONDS_I} {NOW__RELEASE_MICROSECONDS_I}\\n\");
    return;
} end busy;

procedure spin__count_i(old__count_i range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    variable y__count_i range 0 .. 1_000__count_i := old__count_i;
    start loop_digits if y__count_i != SEVEN__COUNT_I {
        y__count_i := (y__count_i / TEN__COUNT_I).round_toward_zero();
        restart loop_digits;
    } end loop_digits;
    return y__count_i;
} end spin__count_i;
";
    let l = load("timing", bakery, source);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let (text, diags) = timing(&l, false);
    let mut found: Vec<&str> = diags.iter().map(|d| d.code).collect();
    found.sort_unstable();
    assert_eq!(found, vec!["L0873", "L0874", "L0875"], "{text}\n{diags:#?}");
    assert!(diags.iter().all(|d| d.severity == Severity::Warning));
    assert!(
        text.contains("program sys: the abstract core: 1 cycle per microseconds"),
        "{text}"
    );
    assert!(
        text.contains("MAY MISS") && text.contains("OVER BUDGET"),
        "{text}"
    );
    assert!(text.contains("UNBOUNDED"), "{text}");
    assert!(
        text.contains("late (`busy`) reads `release_time()`"),
        "{text}"
    );
    // The coupling report (F13, LN-2381): what each connection carries and
    // its rates, and what releases each task and whom it may preempt.
    assert!(
        text.contains("rates (written / read)")
            && text.contains("releases (control coupling), highest priority first")
            && text.contains("the clock, every"),
        "{text}"
    );
    // A proven build refuses each (R115).
    let (_, diags) = timing(&l, true);
    assert!(diags.iter().all(|d| d.severity == Severity::Error));
    // `lane check` reports a step with no bound, which needs no timing
    // model (LN-1310): a warning, and an error in a proven build.
    let found = crate::timing::report::unbounded_steps(&l, false);
    let codes: Vec<&str> = found.iter().map(|d| d.code).collect();
    assert_eq!(codes, vec!["L0875"], "{found:#?}");
    assert_eq!(found[0].severity, Severity::Warning);
    let found = crate::timing::report::unbounded_steps(&l, true);
    assert_eq!(found[0].severity, Severity::Error);
}

#[test]
fn lane_timing_checks_function_budgets_in_the_target_block() {
    // LN-1315: a target block holds functions to times on its chip. At
    // 2 cycles a microsecond, `idle` fits 1 ms; `busy` can't fit 1
    // microsecond, 2 cycles (L1436); `spin__count_i`'s loop has no bound
    // (L1436); `bussy` names no function (L1437, with the nearest); and
    // `seconds` doesn't convert to the core's microseconds (L1438). And
    // `sender`, above `poller`, sends on a channel `poller` takes from
    // with `received`: a target may deliver its item to a running job of
    // `poller`, which the VM never does (LN-1266, LN-2353).
    let bakery = "target ecu {
    cycles_per__microseconds: 2,
    budget_idle: 1__milliseconds_i,
    budget_busy: 1__microseconds_i,
    budget_spin__count_i: 5__milliseconds_i,
    budget_bussy: 3__microseconds_i,
    budget_doubled__count_i: 1__seconds_i,
}

task slow {
    program: sys,
    step: idle,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 100__microseconds_i,
    above: poller,
}

channel samples__count_i_channel {
    program: sys,
    capacity: 4,
}

task sender {
    program: sys,
    step: sent,
    every: 1__milliseconds_i,
    deadline: 500__microseconds_i,
    budget: 100__microseconds_i,
}

task poller {
    program: sys,
    step: polled,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 400__microseconds_i,
}
";
    let source = "constant SEVEN__COUNT_I := 7__count_i;

procedure sent(samples__count_i_channel range 0 .. 100__count_i) {
    send(samples__count_i_channel, SEVEN__COUNT_I);
    return;
} end sent;

procedure polled(samples__count_i_channel range 0 .. 100__count_i) {
    constant ITEM__COUNT_I_N := received(samples__count_i_channel);
    start context_item if ITEM__COUNT_I_N is not null {
        write_output(\"{ITEM__COUNT_I_N}\\n\");
        leave context_item;
    } end context_item;
    return;
} end polled;
constant TEN__COUNT_I := 10__count_i;

procedure idle(void) {
    return;
} end idle;

procedure busy(void) {
    write_output(\"{SEVEN__COUNT_I} {TEN__COUNT_I} {SEVEN__COUNT_I}\\n\");
    return;
} end busy;

function doubled__count_i(x__count_i range 0 .. 100__count_i) range 0 .. 200__count_i {
    return x__count_i + x__count_i;
} end doubled__count_i;

procedure spin__count_i(old__count_i range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    variable y__count_i range 0 .. 1_000__count_i := old__count_i;
    start loop_digits if y__count_i != SEVEN__COUNT_I {
        y__count_i := (y__count_i / TEN__COUNT_I).round_toward_zero();
        restart loop_digits;
    } end loop_digits;
    return y__count_i;
} end spin__count_i;
";
    let l = load("function-budgets", bakery, source);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let (text, diags) = timing(&l, false);
    let mut found: Vec<&str> = diags.iter().map(|d| d.code).collect();
    found.sort_unstable();
    assert_eq!(
        found,
        vec!["L1436", "L1436", "L1437", "L1438"],
        "{text}\n{diags:#?}"
    );
    let of = |code: &str| -> Vec<&Diagnostic> { diags.iter().filter(|d| d.code == code).collect() };
    assert!(of("L1436").iter().all(|d| d.severity == Severity::Warning));
    assert!(
        of("L1436")[0]
            .message
            .contains("the function `busy` may run")
            && of("L1436")[0].message.contains("(2 cycles on target ecu)"),
        "{diags:#?}"
    );
    assert!(of("L1436")[1].message.contains("no bound"), "{diags:#?}");
    let unknown = of("L1437")[0];
    assert_eq!(
        unknown.message,
        "`budget_bussy` names no function of the program"
    );
    assert!(
        unknown
            .help
            .as_deref()
            .unwrap_or("")
            .contains("`budget_busy`"),
        "{unknown:#?}"
    );
    assert_eq!(unknown.severity, Severity::Error);
    assert!(
        of("L1438")[0]
            .message
            .contains("`seconds` is not a unit of time that converts to `microseconds`"),
        "{diags:#?}"
    );
    assert!(
        text.contains("function budgets (target ecu, LN-1315)"),
        "{text}"
    );
    assert!(
        text.lines().any(|l| l.contains("idle")
            && l.contains("1 milliseconds")
            && l.contains("2000")
            && l.ends_with("covered")),
        "{text}"
    );
    assert!(
        text.contains("OVER BUDGET") && text.contains("UNBOUNDED"),
        "{text}"
    );
    assert!(
        text.contains("  samples__count_i_channel: on a target, `sender` may send while a job of `poller` runs"),
        "{text}"
    );
    // A proven build refuses a function over its budget (R115).
    let (_, diags) = timing(&l, true);
    assert!(diags.iter().all(|d| d.severity == Severity::Error));
    // With no speed, a program with tasks counts one cycle per unit of
    // its clock, as for steps: 1 ms is 1,000 cycles.
    let bakery = bakery.replace("    cycles_per__microseconds: 2,\n", "");
    let l = load("function-budgets-clock", &bakery, source);
    let (text, _) = timing(&l, false);
    assert!(
        text.lines()
            .any(|l| l.contains("idle") && l.contains("1000") && l.ends_with("covered")),
        "{text}"
    );
}

#[test]
fn the_idle_speed_example_runs_as_expected() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/examples/idle-speed");
    if !dir.is_dir() {
        return;
    }
    let path = dir.join("idle_speed.lane");
    let source = std::fs::read_to_string(&path).unwrap();
    let l = crate::project::load(&path, &source).unwrap();
    assert!(l.diags.is_empty(), "{:#?}", l.diags);
    // Its test program's two scenarios (LN-1265).
    let test_path = dir.join("idle_speed_test.lane");
    let test = std::fs::read_to_string(&test_path).unwrap();
    let t = crate::project::load(&test_path, &test).unwrap();
    assert!(t.diags.is_empty(), "{:#?}", t.diags);
    assert_eq!(t.tests.as_deref(), Some("idle_speed"));
    assert_eq!(t.main.as_deref(), Some("idled"));
    let expected = std::fs::read_to_string(dir.join("idle_speed.expected"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(run_entry(&t, "idled").unwrap(), expected);
    // With faults: a stopped job and a bouncing interrupt (LN-508,
    // LN-1267).
    let expected = std::fs::read_to_string(dir.join("idle_speed_faults.expected"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(run_entry(&t, "faulted").unwrap(), expected);
    // Its timing: every step within its budget and every deadline met on
    // its target's core (`lane timing`, section 4.3).
    let (text, diags) = timing(&l, true);
    assert!(diags.is_empty(), "{text}\n{diags:#?}");
    assert!(
        text.starts_with("program idle_speed: target ecu (cycles_per__microseconds: 100"),
        "{text}"
    );
    // Six steps within their budgets, and `written` within its own
    // (LN-1315).
    assert_eq!(text.matches("covered").count(), 7, "{text}");
    assert!(
        text.contains("function budgets (target ecu, LN-1315)"),
        "{text}"
    );
    assert_eq!(text.matches(" met").count(), 6, "{text}");
}

#[test]
fn a_project_holds_several_programs_with_tasks() {
    // LN-1261: two ECUs' programs in one project. Each block names the
    // program it belongs to, and each program has names of its own: both
    // have a task `sensor` and a shared value `speed__rpm_i_shared`.
    let dir = std::env::temp_dir().join(format!("lane-tasks-two-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ecus")).unwrap();
    let blocks = |program: &str, every: u32| {
        format!(
            "program {program} {{
    clock: release_microseconds,
}}

shared speed__rpm_i_shared {{
    program: {program},
    initial: 0,
    outside: true,
}}

task sensor {{
    program: {program},
    step: sensed,
    every: {every}__milliseconds_i,
    deadline: {every}__milliseconds_i,
    budget: 200__microseconds_i,
}}

program {program}_test {{
    tests: {program},
    main: fed,
}}
"
        )
    };
    let bakery = format!("{}\n{}", blocks("ecus::front", 1), blocks("ecus::rear", 2));
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    std::fs::write(dir.join("sys.recipe"), RECIPE).unwrap();
    let source = |which: &str| {
        format!(
            "procedure sensed(speed__rpm_i_shared range 0 .. 9_000__rpm_i) {{
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    write_output(\"{which} {{NOW__RELEASE_MICROSECONDS_I}}: {{SPEED__RPM_I}}\\n\");
    return;
}} end sensed;
"
        )
    };
    // Each program's test program, which feeds its own speed.
    let scenario = "constant FED_SPEED__RPM_I := 700__rpm_i;
constant FED__RELEASE_MICROSECONDS_I := 1_000__release_microseconds_i;
constant END__RELEASE_MICROSECONDS_I := 4_000__release_microseconds_i;

procedure fed(speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    run_until(FED__RELEASE_MICROSECONDS_I);
    publish(speed__rpm_i_shared, FED_SPEED__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end fed;
";
    for which in ["front", "rear"] {
        std::fs::write(
            dir.join("ecus").join(format!("{which}.lane")),
            source(which),
        )
        .unwrap();
        std::fs::write(
            dir.join("ecus").join(format!("{which}_test.lane")),
            scenario,
        )
        .unwrap();
    }
    for (which, expected) in [
        (
            "front",
            "front 0: 0\nfront 1000: 700\nfront 2000: 700\nfront 3000: 700\n",
        ),
        ("rear", "rear 0: 0\nrear 2000: 700\n"),
    ] {
        let path = dir.join("ecus").join(format!("{which}.lane"));
        let text = source(which);
        std::fs::write(&path, &text).unwrap();
        let l = crate::project::load(&path, &text).unwrap();
        assert!(errors(&l).is_empty(), "{:#?}", l.diags);
        assert_eq!(l.name.as_deref(), Some(format!("ecus::{which}").as_str()));
        let system = l.system.as_ref().unwrap();
        assert_eq!(system.program, format!("ecus::{which}"));
        assert_eq!(system.tasks.len(), 1);
        let test_path = dir.join("ecus").join(format!("{which}_test.lane"));
        let t = crate::project::load(&test_path, scenario).unwrap();
        assert_eq!(t.tests.as_deref(), Some(format!("ecus::{which}").as_str()));
        assert_eq!(run_entry(&t, "fed").unwrap(), expected);
        let (text, diags) = timing(&l, true);
        assert!(diags.is_empty(), "{text}\n{diags:#?}");
        assert!(
            text.starts_with(&format!("program ecus::{which}: ")),
            "{text}"
        );
    }
}

/// LN-1740: the file a test program tests is named from the project's
/// folder as given, as the test program's own file is, not by its
/// canonical path (on Windows a verbatim one, `\\?\C:\...`), so `lane
/// run`'s messages about it and `lane debug`'s frames name it as an
/// editor does.
#[test]
fn a_tested_file_is_named_as_the_test_programs_own_file_is() {
    let wrong =
        "procedure helper(void) {\n    x__count_i := 1__count_i;\n    return;\n} end helper;\n";
    let dir = project("tested-name", "", wrong, RUN_ONLY);
    let path = dir.join("test.lane");
    let l = crate::project::load(&path, RUN_ONLY).unwrap();
    let expected = dir.join("sys.lane").display().to_string();
    assert_eq!(l.sources.files[0].path, path.display().to_string());
    assert_eq!(l.sources.files[1].path, expected);
    assert!(!l.sources.files[1].path.starts_with(r"\\?\"));
    // The error in it is shown at that name.
    let d = errors(&l)
        .into_iter()
        .find(|d| d.span.file == 1)
        .unwrap_or_else(|| panic!("{:#?}", l.diags));
    let shown = l.sources.render(d);
    assert!(shown.contains(&format!("--> {expected}:2:")), "{shown}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// LN-1512: two tasks of one program with one deadline are an error
/// (L1270) unless the bakery orders them, `above: other,` in the block of
/// the one that comes first; an `above` that orders nothing is L1271.
#[test]
fn two_tasks_with_one_deadline_are_ordered_by_the_bakery() {
    // The control task's deadline made the sensor's, 1 ms.
    let tied = PIPE_BAKERY.replace(
        "    every: 2__milliseconds_i,\n    deadline: 2__milliseconds_i,",
        "    every: 2__milliseconds_i,\n    deadline: 1__milliseconds_i,",
    );
    let l = load("tie", &tied, PIPE);
    assert_eq!(codes(&l), ["L1270"], "{:#?}", l.diags);
    let d = errors(&l)[0];
    assert_eq!(
        d.message,
        "`sensor` and `control` both have the deadline 1__milliseconds_i, and the bakery doesn't say which task comes first"
    );
    assert!(d
        .file
        .as_deref()
        .is_some_and(|f| f.ends_with("lane.bakery")));
    let help = d.help.clone().unwrap_or_default();
    assert!(
        help.contains("`above: control,` in `sensor`'s block"),
        "{help}"
    );
    // One deadline in two units is one deadline.
    let micro = tied.replace(
        "    every: 2__milliseconds_i,\n    deadline: 1__milliseconds_i,",
        "    every: 2__milliseconds_i,\n    deadline: 1_000__microseconds_i,",
    );
    let l = load("tie_units", &micro, PIPE);
    assert_eq!(codes(&l), ["L1270"], "{:#?}", l.diags);
    // Ordered either way, the bakery's line order no longer matters.
    let above = |task: &str, other: &str| {
        let end = format!("task {task} {{");
        let at = tied.find(&end).unwrap();
        let close = at + tied[at..].find("\n}").unwrap();
        format!("{}\n    above: {other},{}", &tied[..close], &tied[close..])
    };
    let l = load("sensor_first", &above("sensor", "control"), PIPE);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let s = l.system.as_ref().unwrap();
    assert_eq!((s.tasks[0].priority, s.tasks[1].priority), (0, 1));
    let l = load("control_first", &above("control", "sensor"), PIPE);
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let s = l.system.as_ref().unwrap();
    assert_eq!((s.tasks[0].priority, s.tasks[1].priority), (1, 0));
    // L1271: an `above` that orders nothing.
    let bad = |name: &str, bakery: &str| -> Vec<String> {
        let l = load(name, bakery, PIPE);
        let mut out: Vec<String> = errors(&l)
            .iter()
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect();
        out.sort();
        out
    };
    let untied = |task: &str, other: &str| {
        let b = above(task, other);
        b.replace(
            "    every: 2__milliseconds_i,\n    deadline: 1__milliseconds_i,",
            "    every: 2__milliseconds_i,\n    deadline: 2__milliseconds_i,",
        )
    };
    assert_eq!(
        bad("unknown", &above("sensor", "actuator")),
        [
            "L1270: `sensor` and `control` both have the deadline 1__milliseconds_i, and the bakery doesn't say which task comes first",
            "L1271: `sensor` is above `actuator`, which is no task, interrupt, or health step of program `sys`",
        ]
    );
    assert_eq!(
        bad("itself", &above("sensor", "sensor"))[1],
        "L1271: `sensor` is above itself"
    );
    assert_eq!(
        bad("untied", &untied("control", "sensor")),
        ["L1271: `control`'s deadline is 2__milliseconds_i and `sensor`'s 1__milliseconds_i, so their deadlines order them already"]
    );
    // A loop orders neither.
    let both = {
        let b = above("sensor", "control");
        let at = b.find("task control {").unwrap();
        let close = at + b[at..].find("\n}").unwrap();
        format!("{}\n    above: sensor,{}", &b[..close], &b[close..])
    };
    assert_eq!(
        bad("loop", &both),
        [
            "L1270: `sensor` and `control` both have the deadline 1__milliseconds_i, and the bakery doesn't say which task comes first",
            "L1271: `above` makes a loop: `sensor` is above `control` is above `sensor`",
        ]
    );
}

/// LN-1512: an interrupt and a task are never tied, so `above` between
/// them is L1271; three tasks of one deadline are a line.
#[test]
fn an_interrupt_is_above_every_task_without_above() {
    let bakery = "channel edges__count_i_channel {
    program: sys,
    capacity: 8,
}

interrupt edge {
    program: sys,
    step: counted,
    vector: exti3,
    separation: 500__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 2__microseconds_i,
    above: logger,
}

task logger {
    program: sys,
    step: logged__count_i,
    initial: 0,
    on: edges__count_i_channel,
    separation: 100__microseconds_i,
    deadline: 100__microseconds_i,
    budget: 10__microseconds_i,
}
";
    let source = "constant MOST__COUNT_I := 1_000__count_i;

procedure counted(edges__count_i_channel range 0 .. 1_000__count_i) {
    send(edges__count_i_channel, 1__count_i);
    return;
} end counted;

procedure logged__count_i(old__count_i range 0 .. 1_000__count_i, edge__count_i range 0 .. 1_000__count_i) range 0 .. 1_000__count_i {
    return minimum(old__count_i + edge__count_i, MOST__COUNT_I);
} end logged__count_i;
";
    let l = load("irq_above", bakery, source);
    let messages: Vec<String> = errors(&l).iter().map(|d| d.message.clone()).collect();
    assert_eq!(
        messages,
        ["`edge` is an interrupt and `logger` a task, and every interrupt is above every task already"]
    );
    // Three of one deadline: a line, each above the next, read in any
    // order; one left out is L1270, with the whole line as its help.
    let ticks = |name: &str, above: &str| {
        format!(
            "task {name} {{\n    program: sys,\n    step: ticked,\n    every: 100__microseconds_i,\n    deadline: 100__microseconds_i,\n    budget: 1__microseconds_i,\n{above}}}\n"
        )
    };
    let ticked = format!("{source}\nprocedure ticked(void) {{\n    return;\n}} end ticked;\n");
    let three = |a: &str, b: &str, c: &str| {
        let plain = bakery.replace("    above: logger,\n", "");
        format!(
            "{plain}\n{}\n{}\n{}",
            ticks("one", a),
            ticks("two", b),
            ticks("three", c)
        )
    };
    let l = load(
        "line",
        &three("", "    above: one,\n", "    above: logger,\n").replace(
            "    budget: 10__microseconds_i,\n}",
            "    budget: 10__microseconds_i,\n    above: two,\n}",
        ),
        &ticked,
    );
    assert!(errors(&l).is_empty(), "{:#?}", l.diags);
    let s = l.system.as_ref().unwrap();
    let order: Vec<&str> = s
        .by_priority()
        .iter()
        .map(|&k| s.tasks[k].name.as_str())
        .collect();
    assert_eq!(order, ["edge", "three", "logger", "two", "one"]);
    let l = load("line_short", &three("", "    above: one,\n", ""), &ticked);
    let d = errors(&l);
    assert_eq!(d.len(), 1, "{:#?}", l.diags);
    assert_eq!(
        d[0].message,
        "`logger`, `one`, `two`, and `three` all have the deadline 100__microseconds_i, and the bakery doesn't say which task comes first"
    );
    let help = d[0].help.clone().unwrap_or_default();
    assert!(
        help.ends_with(
            "write `above: two,` in `logger`'s block, and `above: three,` in `one`'s block"
        ),
        "{help}"
    );
}

/// Two ECUs' programs joined by a link (LN-1360): the brake ECU ramps
/// its demand up, and the engine ECU reads it. The bakery's blocks after
/// the program blocks are `extra`, with `with` the program the engine's
/// test program runs beside it (LN-2164), if any.
fn linked(name: &str, extra: &str, with: &str, engine_test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lane-links-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("ecus")).unwrap();
    let with = if with.is_empty() {
        String::new()
    } else {
        format!("    with: {with},\n")
    };
    let bakery = format!(
        "program ecus::brake {{
    clock: release_microseconds,
}}

program ecus::engine {{
    clock: release_microseconds,
}}

program ecus::engine_test {{
    tests: ecus::engine,
{with}    main: scenario,
}}

shared demand__percent_i_shared {{
    program: ecus::brake,
    initial: 0,
}}

task ramp {{
    program: ecus::brake,
    step: ramped__percent_i,
    initial: 0,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 10__microseconds_i,
}}

shared demand__percent_i_shared {{
    program: ecus::engine,
    initial: 0,
}}

task throttle {{
    program: ecus::engine,
    step: throttled,
    every: 2__milliseconds_i,
    deadline: 2__milliseconds_i,
    budget: 10__microseconds_i,
}}
{extra}"
    );
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    std::fs::write(dir.join("sys.recipe"), format!("{RECIPE}\nunit percent;\n")).unwrap();
    std::fs::write(dir.join("ecus").join("brake.lane"), BRAKE).unwrap();
    std::fs::write(dir.join("ecus").join("engine.lane"), ENGINE).unwrap();
    std::fs::write(dir.join("ecus").join("engine_test.lane"), engine_test).unwrap();
    dir
}

const BRAKE: &str = "constant STEP__PERCENT_I := 10__percent_i;
constant MOST__PERCENT_I := 100__percent_i;

procedure ramped__percent_i(old__percent_i range 0 .. 100__percent_i,
        demand__percent_i_shared range 0 .. 100__percent_i) range 0 .. 100__percent_i {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant NEXT__PERCENT_I := minimum(old__percent_i + STEP__PERCENT_I, MOST__PERCENT_I);
    publish(demand__percent_i_shared, NEXT__PERCENT_I);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: brake sends {NEXT__PERCENT_I}\\n\");
    return NEXT__PERCENT_I;
} end ramped__percent_i;
";

const ENGINE: &str = "procedure throttled(demand__percent_i_shared range 0 .. 100__percent_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant DEMAND__PERCENT_I := latest(demand__percent_i_shared);
    write_output(\"{NOW__RELEASE_MICROSECONDS_I}: engine sees {DEMAND__PERCENT_I}\\n\");
    return;
} end throttled;
";

/// The engine's scenario: it watches the demand that arrives.
const WATCHED: &str = "constant END__RELEASE_MICROSECONDS_I := 6_000__release_microseconds_i;

procedure scenario(demand__percent_i_shared range 0 .. 100__percent_i) {
    watch(demand__percent_i_shared);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

/// The engine's scenario playing the brake ECU: it writes the demand.
const PLAYED: &str = "constant HALF__PERCENT_I := 50__percent_i;
constant END__RELEASE_MICROSECONDS_I := 3_000__release_microseconds_i;

procedure scenario(demand__percent_i_shared range 0 .. 100__percent_i) {
    publish(demand__percent_i_shared, HALF__PERCENT_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end scenario;
";

const LINK: &str = "
link demand {
    from: ecus::brake::demand__percent_i_shared,
    to: ecus::engine::demand__percent_i_shared,
    latency: 500__microseconds_i,
}
";

/// Load the file `ecus/<which>.lane` of a project `linked` made.
fn load_linked(dir: &std::path::Path, which: &str) -> Loaded {
    let path = dir.join("ecus").join(format!("{which}.lane"));
    let text = std::fs::read_to_string(&path).unwrap();
    crate::project::load(&path, &text).unwrap()
}

/// Each error's code and message, sorted.
fn messages(l: &Loaded) -> Vec<String> {
    let mut out: Vec<String> = errors(l)
        .iter()
        .map(|d| format!("{}: {}", d.code, d.message))
        .collect();
    out.sort();
    out
}

#[test]
fn a_link_joins_two_programs_and_a_test_runs_both() {
    // LN-1360: with the link, the brake's demand has a reader and the
    // engine's a writer, so neither is L0857.
    let dir = linked("run", LINK, "ecus::brake", WATCHED);
    for which in ["brake", "engine"] {
        let l = load_linked(&dir, which);
        assert!(errors(&l).is_empty(), "{which}: {:#?}", l.diags);
    }
    // LN-2164: run together, the brake's job at 0 publishes 10, seen at
    // its deadline, 1 ms, and on the engine's side half a millisecond
    // later; the engine's job at 2 ms reads it. At each instant the
    // tested program's jobs run first, then the other's.
    let t = load_linked(&dir, "engine_test");
    let system = t.system.as_ref().unwrap();
    assert_eq!(system.partners.len(), 1);
    assert_eq!(system.routes.len(), 1);
    assert_eq!(system.routes[0].latency, 500);
    let out = run(&t).unwrap();
    assert_eq!(
        out,
        "0: engine sees 0
0: brake sends 10
1000: brake sends 20
1500 microseconds: demand__percent_i_shared := 10
2000: engine sees 10
2000: brake sends 30
2500 microseconds: demand__percent_i_shared := 20
3000: brake sends 40
3500 microseconds: demand__percent_i_shared := 30
4000: engine sees 30
4000: brake sends 50
4500 microseconds: demand__percent_i_shared := 40
5000: brake sends 60
5500 microseconds: demand__percent_i_shared := 50
"
    );
    assert_eq!(run(&t).unwrap(), out);
    // The scenario writes no value the program beside it sends (L1363).
    let dir = linked("played_with", LINK, "ecus::brake", PLAYED);
    let t = load_linked(&dir, "engine_test");
    assert_eq!(
        messages(&t),
        ["L1363: `demand__percent_i_shared` is sent by `ecus::brake` over the link `demand`, which runs with this test, so the scenario can't write it"]
    );
    // Without `with`, the scenario plays the brake ECU and writes it.
    let dir = linked("played", LINK, "", PLAYED);
    let t = load_linked(&dir, "engine_test");
    assert!(errors(&t).is_empty(), "{:#?}", t.diags);
    assert!(t.system.as_ref().unwrap().partners.is_empty());
    assert_eq!(
        run(&t).unwrap(),
        "0: engine sees 50\n2000: engine sees 50\n"
    );
}

#[test]
fn a_link_s_ends_agree() {
    let check = |name: &str, extra: &str, with: &str, which: &str| {
        let dir = linked(name, extra, with, WATCHED);
        messages(&load_linked(&dir, which))
    };
    // Without a link, each program's own wiring refuses its end (L0857).
    assert_eq!(
        check("none", "", "", "brake"),
        ["L0857: `ramp` writes `demand__percent_i_shared`, and nothing reads it"]
    );
    // The ends (L1360).
    let bad_to = LINK.replace("to: ecus::engine::demand", "to: ecus::engine::wish");
    assert_eq!(
        check("no_conn", &bad_to, "", "engine"),
        ["L1360: `ecus::engine` has no shared value or channel `wish__percent_i_shared`"]
    );
    let bare = LINK.replace(
        "to: ecus::engine::demand__percent_i_shared",
        "to: demand__percent_i_shared",
    );
    assert_eq!(
        check("bare", &bare, "", "engine"),
        ["L1360: `to: demand__percent_i_shared` names no program's connection"]
    );
    let from_outside = LINK.replace(
        "from: ecus::brake::demand__percent_i_shared",
        "from: outside",
    );
    assert_eq!(
        check("from_outside", &from_outside, "", "engine"),
        ["L1360: the link `demand` comes `from: outside`"]
    );
    let no_program = LINK.replace("to: ecus::engine::", "to: ecus::gearbox::");
    assert_eq!(
        check("no_program", &no_program, "", "brake"),
        ["L1360: the link `demand` names `ecus::gearbox`, which is no program with tasks"]
    );
    // Two programs, one name, one range (L1361, L1362).
    let itself = LINK.replace("to: ecus::engine::", "to: ecus::brake::");
    assert_eq!(
        check("itself", &itself, "", "brake"),
        ["L1362: the link `demand` joins `ecus::brake` to itself"]
    );
    let renamed = format!(
        "{}\nshared demand__count_i_shared {{\n    program: ecus::engine,\n    initial: 0,\n}}\n",
        LINK.replace(
            "to: ecus::engine::demand__percent_i_shared",
            "to: ecus::engine::demand__count_i_shared"
        )
    );
    assert_eq!(
        check("renamed", &renamed, "", "brake"),
        ["L1361: the link `demand` joins `demand__percent_i_shared` to `demand__count_i_shared`: one carries `__percent_i` and the other `__count_i`"]
    );
    let dir = linked("range", LINK, "", WATCHED);
    std::fs::write(
        dir.join("ecus").join("engine.lane"),
        ENGINE.replace(
            "range 0 .. 100__percent_i) {",
            "range 0 .. 120__percent_i) {",
        ),
    )
    .unwrap();
    assert_eq!(
        messages(&load_linked(&dir, "brake")),
        ["L1361: the link `demand` joins `demand__percent_i_shared` with the range 0 to 100 in `ecus::brake` to one with the range 0 to 120 in `ecus::engine`"]
    );
    // One writer: the link (L1362).
    let twice = format!("{LINK}{}", LINK.replace("link demand", "link demand_again"));
    assert_eq!(
        check("twice", &twice, "", "engine"),
        ["L1362: `ecus::engine::demand__percent_i_shared` is the reading end of two links"]
    );
    let dir = linked("outside_end", LINK, "", WATCHED);
    let bakery = std::fs::read_to_string(dir.join("lane.bakery"))
        .unwrap()
        .replace(
            "    program: ecus::engine,\n    initial: 0,\n",
            "    program: ecus::engine,\n    initial: 0,\n    outside: true,\n",
        );
    std::fs::write(dir.join("lane.bakery"), bakery).unwrap();
    assert_eq!(
        messages(&load_linked(&dir, "engine")),
        ["L1362: `demand__percent_i_shared` of `ecus::engine` is an end of the link `demand`, and is marked `outside`"]
    );
    // A link's latency converts exactly to the clock (L0863).
    let inexact = LINK.replace("500__microseconds_i", "1__seconds_i");
    assert_eq!(check("latency", &inexact, "", "engine").len(), 1);
    assert!(check("latency", &inexact, "", "engine")[0].starts_with("L0863: "));
    // `to: outside`: the world outside reads the brake's demand.
    let out = LINK.replace("to: ecus::engine::demand__percent_i_shared", "to: outside");
    assert!(check("to_outside", &out, "", "brake").is_empty());
    // `with` names a linked program with tasks (L1363), on a test program.
    assert_eq!(
        check("with_unlinked", "", "ecus::brake", "engine_test"),
        ["L1363: `ecus::engine_test` runs `ecus::brake` with `ecus::engine`, and no link joins them"]
    );
}

/// The brake-by-wire example (LN-1360, LN-2164): two ECUs' programs,
/// joined by links, each checking on its own, run together by the pedal
/// ECU's test program as `brake_by_wire.expected` says.
#[test]
fn the_brake_by_wire_example_runs_as_expected() {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../projects/examples/brake-by-wire");
    if !dir.is_dir() {
        return;
    }
    for which in ["pedal", "brakes"] {
        let l = load_linked(&dir, which);
        assert!(l.diags.is_empty(), "{which}: {:#?}", l.diags);
    }
    let t = load_linked(&dir, "pedal_test");
    assert!(t.diags.is_empty(), "{:#?}", t.diags);
    assert_eq!(t.tests.as_deref(), Some("ecus::pedal"));
    let system = t.system.as_ref().unwrap();
    assert_eq!(system.partners[0].system.program, "ecus::brakes");
    // Two links between the two programs; the third goes outside.
    assert_eq!(system.routes.len(), 2);
    let expected = std::fs::read_to_string(dir.join("brake_by_wire.expected"))
        .unwrap()
        .replace("\r\n", "\n");
    assert_eq!(run_entry(&t, "braked").unwrap(), expected);
}
