# Proposal: concurrency and timing

Status: **decided; phases 1, 2 and 4 of section 10 built, with the
VM's simulation in logical time driven by test programs (section 7.2),
the health step (4.4), the coupling report (5.3), and several programs
with tasks in one project (3.3).** The owner decided LN-500 to LN-512 on
2026-11-26 and 2026-11-28; design notes 11.1 and 12.3 give the result
and what is built. Where the decisions differ from this text, they win:
a full channel drops its oldest item, so `send` gives no outcome
(LN-504); budgets are never written in source (LN-510). The bakery is
built in the form of LN-520, so its blocks are `key: value` pairs and a
time names its unit in its key (`every: 5__milliseconds_i,`, LN-1260)
rather than the sketches below. The health step is a `health` block
(LN-1300), told a `task_fault` naming its task or channel by a member of
the choice `task_part` (LN-1301); WCET is computed on the IR for
one abstract core whose speed and costs a `target` block gives
(`cycles_per__microseconds: 100,`, `cost_div: 40,`, LN-1306), and `lane
timing` prints the report of section 4.3 with the coupling of 5.3 in it
(LN-1311); Taster counts the coverage of that coupling over test
programs (LN-2380). Still to build: the kernel and
its budget timer (7.1), time tables (LN-505), and multicore (3.9). It answers LN-072, where the owner said "get
started on this". The decisions it asks for are at the end, and each one
has an entry in the [findings register](../findings.md) (LN-500 to
LN-512).

It also touches these findings: LN-012 (bounds on loops), LN-016 (frame
contracts), LN-024 (calibration), LN-026 (atomic access), LN-035
(hardware access), LN-071 (DMA addresses), and LN-318 (Steelman and
Ravenscar gaps).

Rules used throughout: R5 (static memory, recursion only bounded), R22 (ranges),
R25 and R101 (units, readings), R37 (functions are pure; procedures have
effects and may give one result), R38 (outcomes), R45 (entry points),
R53 (no program-wide globals), R62 (DMA buffers), R82 (nullable values),
R93 (reserved words), R96 (Lane ships no units), R100 (no dead code),
R110 (proofs never change the code), and R115 (`--proven` builds).

How to read it. Section 1 states the problem and the goals. Section 2
shows how six other systems handle concurrency, and what Lane takes or
rejects from each. Section 3 is the proposal: tasks, how they are
declared, how they share data, interrupts, time, and scheduling.
Section 4 is timing analysis. Section 5 is proofs and coupling. Section
6 lists what the compiler checks. Section 7 is the runtime. Section 8
lists the effects on existing rules, section 9 the new reserved words,
and section 10 the effort. The decisions come last.

**The examples.** They follow today's rules and the owner's recent
decisions that are not built yet:
- ranges written `a .. b` (LN-010; the examples assume declared ranges
  use it too: `range 0 .. 120`);
- proof lines that start with `-- ` (LN-206): `-- requires`,
  `-- ensures`, `-- decreases` (LN-012);
- looping contexts named `loop_`, as built (LN-311, LN-1012);
- a literal in an expression carries its name, `1__count_i` (LN-317);
- constants UPPER, variables lower case, records too (LN-003);
- one return point after guards (LN-483).

Syntax that this proposal adds is listed under each example, after
"Proposed here". The bakery syntax is being redesigned (LN-249), so
every bakery example is a sketch.

---

## 1. The problem

### 1.1 What Lane has today

R53 says there are no program-wide globals. State that persists lives
in a task. Tasks and interrupts share data only through channels or
protected objects. Section 11.1 of the design notes sketches static
tasks in the style of Ada's Ravenscar profile, channels, protected
objects with ceiling locking, and a schedulability check. None of it is
designed. Stage 0 runs one thread.

### 1.2 What an ECU or flight computer needs

A typical embedded program has:
- **periodic work**: a control loop every 1, 5, or 10 milliseconds;
- **event work**: a CAN frame arrives, a fault is reported, a button
  is pressed;
- **interrupts**: an ADC conversion ends, a wheel sensor edge, a timer;
- **data between them**: the latest sensor value, a queue of events;
- **deadlines**: each job must finish before its next release, or
  sooner;
- **evidence**: a worst-case execution time (WCET) for each job, a
  proof that every deadline is met, and an analysis of the data and
  control coupling between components (DO-178C 6.3.4, 6.4.4.2; ISO
  26262-6 freedom from interference).

### 1.3 Goals

1. **The task set is static.** Every task, interrupt handler, channel,
   and shared value is known when compiling. Nothing is created or
   destroyed while running (R5).
2. **No data races and no deadlocks, by construction.** Not by a
   checker that might miss a case: the language has no form that could
   cause one.
3. **Bounded blocking.** The longest time a job can wait for a lower
   priority job is computed and reported.
4. **Proofs stay sequential.** A task's code is proved the same way as
   any other Lane code. Nobody reasons about interleavings.
5. **Timing is reported and checked.** WCET for every function, and a
   response time for every task, with each deadline met or the proven
   build refused.
6. **Few new keywords.** The owner is about to review all reserved
   words.

---

## 2. How others do it

### 2.1 Ada's Ravenscar profile (and Jorvik)

Ravenscar is a subset of Ada tasking for certified, analysable systems.
It is defined by a list of restrictions:
- tasks are declared at library level, created before the program
  starts, and never end (no task hierarchy, no task termination, no
  task allocators);
- priorities are fixed (no dynamic priorities);
- a periodic task is a loop with one `delay until Next_Release;`.
  Relative delays are forbidden;
- data is shared through **protected objects**. Their operations run
  with mutual exclusion under **ceiling locking**: a caller's priority
  is raised to the object's ceiling while inside, so no lock is ever
  waited for on one core;
- a sporadic task waits on a protected **entry** with a simple boolean
  barrier. At most one entry per protected object, and at most one task
  queued on it;
- no `select`, no `requeue`, no `abort`, no implicit heap.

Jorvik (Ada 2022) relaxes some of these: several entries per protected
object, longer queues, and relative delays.

**Lane takes:** the static task set, fixed priorities, ceiling locking,
one release point per cycle, and no task creation or termination.
**Lane rejects:** protected objects with arbitrary operations, entries
and barriers, and user-written ceilings. A general protected operation
can do any amount of work while holding the lock, and an entry is a
blocking call in the middle of a task. Lane gets the same effect with
less (section 3.4): every lock is held for one copy, and the only
release point is the start of a job.

### 2.2 SPARK's tasking rules

SPARK supports Ravenscar and Jorvik. GNATprove adds static checks:
- **no data races**: an unprotected object may be used by only one
  task. Objects shared between tasks must be synchronized: protected,
  atomic, or a suspension object;
- the ceiling priorities are respected;
- two tasks may not queue on one entry;
- tasks' effects appear in `Global` and `Depends` contracts, so flow
  analysis sees what each task reads and writes.

SPARK proves each task's code sequentially, and treats a read of a
shared object as a read of a value that may change at any time.

**Lane takes:** data race freedom proved when compiling, and each
task's data flow visible to analysis. **Lane changes:** in Lane a
task's data flow is its parameter list (section 3.2), so no `Global`
contract is needed for it. And the value a task reads from a shared
object does not change during a job (section 3.5), so the proof has
nothing to assume about it changing.

### 2.3 AUTOSAR OS (from OSEK/VDX)

AUTOSAR Classic's operating system is configured statically, in
generated tables. Its main ideas:
- **basic tasks** run to completion and cannot wait. **Extended tasks**
  can wait for events in the middle;
- tasks are activated by alarms and **schedule tables** (periodic
  activation from a counter) or by other tasks;
- **resources** use the OSEK priority ceiling protocol, the same as
  Ada's ceiling locking;
- **category 1** interrupts may not call the OS; **category 2**
  interrupts may;
- **timing protection** stops a task that runs over its execution
  budget, or an interrupt that arrives faster than its declared
  inter-arrival time;
- the RTE above it maps **runnables** (C functions) to tasks.
  Sender-receiver communication is "last is best" (the latest value) or
  queued. Logical execution time (LET) is offered for multicore timing.

**Lane takes:** static configuration in a separate file, basic tasks
(run to completion), ceiling locking, timing protection, and the two
kinds of communication (latest value and queue). A Lane task's code is
one procedure called once per release, like a runnable (section 3.2).
**Lane rejects:** extended tasks (waiting in the middle of a job) and
category 1 interrupts that bypass the runtime.

### 2.4 ARINC 653 and time-triggered scheduling

ARINC 653 (avionics) divides a processor into **partitions**. Each gets
fixed windows in a repeating **major time frame**, set in a
configuration table. Inside a partition, processes run by priority.
Partitions talk through **sampling ports** (the latest message, with a
freshness check) and **queuing ports** (a FIFO). A **health monitor**
handles faults such as deadline misses by a table of actions.

Time-triggered architectures (Kopetz's TTA, cyclic executives) go
further: every job starts at a fixed time from a table computed before
the system runs. Nothing preempts, so nothing needs a lock.

**Lane takes:** the split between sampling and queuing communication,
the health monitor as a declared fault handler, and a design in which a
static time table can replace priority scheduling later without
changing any task's code (section 3.8). **Lane defers:** partitions.
They come with the kernel and memory protection, later.

### 2.5 Rust: `Send`, `Sync`, and RTIC

Rust marks types with two traits. `Send`: a value may move to another
thread. `Sync`: a reference to it may be shared between threads. The
borrow checker then rules out data races in safe code. Sharing uses
`Mutex<T>`, `Arc<T>`, atomics, or channels. Rust does not prevent
deadlocks or bound blocking, and `std` threads need the heap.

On microcontrollers, the RTIC framework is closer to what Lane needs.
Tasks are functions bound to interrupts that run to completion. Shared
resources are locked by raising the priority to a **ceiling computed
when compiling**. All tasks share one stack, and the system cannot
deadlock.

**Lane takes:** the type system decides what may cross between tasks,
and (from RTIC) ceilings computed by the compiler, run-to-completion
jobs, and one shared stack. **Lane simplifies:** Lane has no references,
so every value crosses by copy. The one thing that must not be copied
or stored is a connection to a channel or shared value, and those are
never values (section 3.4). Lane needs neither trait.

### 2.6 Go channels

Go's motto is "do not communicate by sharing memory; share memory by
communicating". Goroutines are cheap threads; channels carry values
between them, either unbuffered (sender and receiver meet) or with a
buffer. `select` waits on several channels and picks a ready one at
random.

But Go also allows shared memory, finds races only while running (the
race detector), and finds deadlocks only when every goroutine is stuck.
Goroutines and channels are created while running, and need the heap
and a garbage collector.

**Lane takes:** channels as the way to pass events, and the motto.
**Lane rejects:** creating tasks or channels while running, blocking
sends, unbuffered channels, `select`, and closures that capture
variables (R69).

### 2.7 Also relevant

- **Synchronous languages** (Lustre, SCADE, Esterel). A program is a
  step function called once per tick: `state := step(state, inputs)`.
  SCADE's code generator is qualified for DO-178C. Model checkers (Kind
  2 for Lustre) prove properties of exactly this shape.
- **Logical execution time** (Giotto, and AUTOSAR's LET). A job reads
  its inputs at its release and its outputs appear at its deadline,
  whatever time it really took. Results don't depend on execution
  times.
- **Lingua Franca** reactors: deterministic, by logical time.

These are the research directions listed in design notes 11.1. Lane's
proposed task form (section 3.2) is the synchronous step, and its
sharing (section 3.5) is LET.

### 2.8 Summary

| System | Lane takes | Lane rejects or defers |
|---|---|---|
| Ravenscar | static tasks, fixed priorities, ceiling locking, one release point | protected operations of any length, entries, written ceilings |
| SPARK | race freedom proved when compiling, data flow visible | `Global` contracts for tasks (the parameters say it) |
| AUTOSAR OS | static tables, basic tasks, timing protection, latest-value and queued data | extended tasks, interrupts that bypass the runtime |
| ARINC 653 | sampling and queuing ports, health monitor, time tables later | partitions (deferred) |
| Rust, RTIC | computed ceilings, run to completion, one stack | `Send`/`Sync`, `Mutex`, references between tasks |
| Go | channels for events | dynamic tasks, blocking sends, `select` |
| Lustre, Giotto | the step form, LET | a separate dataflow language |

---

## 3. The proposal

### 3.1 In brief

- **A task is a procedure called once per release.** It takes the
  task's state and gives the new state, as `state := step(state,
  input)` already does (design notes 7.3). It runs to completion and
  never waits. Call it the task's **step**.
- **Tasks are declared in the bakery**, with their step, initial state,
  release (a period, a channel, or an interrupt), deadline, and budget.
  The `.lane` code has no task syntax at all.
- **A step's connections are its parameters.** Each one names a
  **shared value** (one writer, the latest value) or a **channel** (a
  queue of events). Four built-in procedures use them: `latest`,
  `publish`, `send`, `received`.
- **Nothing ever blocks.** A job starts at its release and runs to its
  end. The only lock is held for one copy, inside the runtime.
- **A shared value is read as it was at the job's release** and
  published at the writer's deadline (LET). A job's inputs never change
  under it.
- **Priorities are computed** from deadlines (shorter deadline, higher
  priority). Ceilings are computed from the wiring.
- **Interrupt handlers are steps too**, released by the hardware, with
  a declared minimum separation.
- **The compiler reports WCET** for every function and a response time
  for every task, and a proven build refuses a deadline it cannot show
  is met.

### 3.2 Tasks are steps

A task's code is one procedure. Its first parameter is the task's
state, if it has one, and its result is the new state. The runtime
holds the state between releases, in static memory, and passes it to
the next call. The other parameters are the task's connections.

The recipe for the examples:
```
// brake.recipe
unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit millimetres;
unit newtons;

record pedal_filter {
    travels__millimetres_i[4] range 0 .. 120;
    slot__count_i range 0 .. 3;
}

record pedal_reading {
    travel__millimetres_i range 0 .. 120;
    valid__flag;
}

record brake_state {
    force__newtons_i range 0 .. 8000;
    lost__flag;
}

record brake_demand {
    force__newtons_i range 0 .. 8000;
}

choice fault_kind {
    PEDAL_INVALID__FAULT_KIND,
    DEMAND_LIMITED__FAULT_KIND,
}

record fault_event {
    kind__fault_kind;
    at__release_microseconds_i range 0 .. 9_223_372_036_854_775_807;
}

record fault_log {
    seen__count_i range 0 .. 65_535;
    last__fault_event_n;
}
```

**A periodic task.** The pedal task runs every millisecond. It keeps
the last four raw travels in its state and publishes their mean. The
reading is invalid while the four spread too far.
```
// pedal.lane
constant SAMPLES__COUNT_I := 4;
constant MAX_TRAVEL__MILLIMETRES_I := 120;
constant SPAN__MILLIMETRES_I := 6;

procedure filtered__pedal_filter(old__pedal_filter,
        raw_travel__millimetres_i_shared,
        pedal__pedal_reading_shared) {
    constant RAW__MILLIMETRES_I := latest(raw_travel__millimetres_i_shared);
    constant SLOT__COUNT_I := old__pedal_filter.slot__count_i;
    variable new__pedal_filter := old__pedal_filter;
    variable sum__millimetres_i range 0 .. 480 := 0;
    variable low__millimetres_i range 0 .. 120 := MAX_TRAVEL__MILLIMETRES_I;
    variable high__millimetres_i range 0 .. 120 := 0;
    new__pedal_filter.travels__millimetres_i[first + SLOT__COUNT_I] := RAW__MILLIMETRES_I;
    new__pedal_filter.slot__count_i := (SLOT__COUNT_I + 1__count_i) mod SAMPLES__COUNT_I;
    start loop_sum for travel__millimetres_i in new__pedal_filter.travels__millimetres_i {
        sum__millimetres_i := sum__millimetres_i + travel__millimetres_i;
        low__millimetres_i := minimum(low__millimetres_i, travel__millimetres_i);
        high__millimetres_i := maximum(high__millimetres_i, travel__millimetres_i);
        restart loop_sum;
    } end loop_sum
    publish(pedal__pedal_reading_shared, pedal_reading {
        travel__millimetres_i :=
                (sum__millimetres_i / SAMPLES__COUNT_I).round_toward_zero(),
        valid__flag := (high__millimetres_i - low__millimetres_i) <= SPAN__MILLIMETRES_I,
    });
    return new__pedal_filter;
}
```
Proposed here: the name endings `_shared` (and `_channel` below), and
the built-ins `latest` and `publish`. Everything else is ordinary Lane.

**A second periodic task.** Brake control runs every 5 milliseconds. It
turns the pedal reading into a force that moves at most a fixed step
per release. An invalid reading keeps the last force and is reported to
the fault logger.
```
// control.lane
use local brake::law { force_for__newtons_i, limited__newtons_i };

procedure controlled__brake_state(old__brake_state,
        pedal__pedal_reading_shared,
        demand__brake_demand_shared,
        faults__fault_event_channel) {
    constant PEDAL__PEDAL_READING := latest(pedal__pedal_reading_shared);
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    variable new__brake_state := old__brake_state;
    start context_pedal if PEDAL__PEDAL_READING.valid__flag {
        new__brake_state.force__newtons_i := limited__newtons_i(
                force_for__newtons_i(PEDAL__PEDAL_READING.travel__millimetres_i),
                old__brake_state.force__newtons_i);
        leave context_pedal;
    } else {
        variable sent__send_result := send(faults__fault_event_channel, fault_event {
            kind__fault_kind := PEDAL_INVALID__FAULT_KIND,
            at__release_microseconds_i := NOW__RELEASE_MICROSECONDS_I,
        });
        start context_sent on sent__send_result {
            SENT__SEND_RESULT {
                leave context_sent;
            }
            FULL__SEND_RESULT {
                // The logger is behind: remember that a report was lost.
                new__brake_state.lost__flag := true;
                leave context_sent;
            }
        } end context_sent
        leave context_pedal;
    } end context_pedal
    publish(demand__brake_demand_shared, brake_demand {
        force__newtons_i := new__brake_state.force__newtons_i,
    });
    return new__brake_state;
}
```
The control law itself is pure, and so it is proved and tested like any
function:
```
// law.lane
constant MAX_FORCE__NEWTONS_I := 8000;
constant STEP__NEWTONS_I := 250;

// The force moves toward the goal by at most STEP__NEWTONS_I.
function limited__newtons_i(goal__newtons_i range 0 .. MAX_FORCE__NEWTONS_I,
        was__newtons_i range 0 .. MAX_FORCE__NEWTONS_I) range 0 .. MAX_FORCE__NEWTONS_I
-- ensures (limited__newtons_i - was__newtons_i) <= STEP__NEWTONS_I;
-- ensures (was__newtons_i - limited__newtons_i) <= STEP__NEWTONS_I;
{
    return minimum(goal__newtons_i, was__newtons_i + STEP__NEWTONS_I)
            if goal__newtons_i > was__newtons_i;
    return maximum(goal__newtons_i, was__newtons_i - STEP__NEWTONS_I);
}
```
Proposed here: `send`, its outcome `send_result` (`SENT__SEND_RESULT`,
`FULL__SEND_RESULT`), and `release_time()`.

**Why a step, and not a loop.** Ravenscar writes a periodic task as a
loop that never ends, with a wait at its head:
```
// Rejected form (option (b) of LN-500), shown for comparison.
procedure brake_task(void) {
    variable state__brake_state := BRAKE_START__BRAKE_STATE;
    start loop_forever {
        wait_for_release();
        state__brake_state := controlled__brake_state(state__brake_state, ...);
        restart loop_forever;
    } end loop_forever
}
```
The step form is better for Lane:
- **The state is in the signature.** Data coupling is the parameter
  list (certification.md 2.2), with nothing hidden in a loop's locals.
- **No never-ending context.** LN-012 needs a bound on every restart,
  and `.restarts()` in a never-ending loop can overflow, the class of
  the 787 and Patriot counter bugs. With steps, user code has no
  never-ending loop at all; the runtime has the one loop.
- **No waiting call in user code.** Nothing in a job can block, so
  bounded blocking and freedom from deadlock follow from the form.
- **WCET is the WCET of one call.** The existing per-function analysis
  (design notes 12.3) gives it, with no "path from wait to wait".
- **A step can be tested by calling it** with a state and test
  connections, as any procedure (certification.md 2.3).
- **The same code runs under any scheduler**: priority-based, a time
  table, or AUTOSAR OS as a runnable (sections 3.8, 7.3).
- **An aborted job is clean**: its new state is dropped and the old one
  kept (section 4.4).

It changes R53's wording: state that persists is a task's state, passed
to its step and returned, rather than locals of a never-ending context.

A task with no state has a step with no state parameter and no result.

### 3.3 Declaring tasks in the bakery

The bakery declares the whole system: every task, interrupt, channel,
and shared value, and the timing of each. Lane source has no `task`
keyword. This keeps the integration (rates, deadlines, cores) apart from
the code, as AUTOSAR's OS configuration and ARINC 653's tables do, and
lets one step serve in two systems with different timing.

```
// lane.bakery: a sketch; the bakery syntax is being redesigned (LN-249).
program brake_unit {
    target "cortex_m4_168mhz.target";
    clock release_microseconds;

    shared raw_travel__millimetres_i_shared range 0 .. 120 := 0;
    shared pedal__pedal_reading_shared := PEDAL_UNKNOWN__PEDAL_READING;
    shared demand__brake_demand_shared := NO_DEMAND__BRAKE_DEMAND;
    channel faults__fault_event_channel[8];

    interrupt adc_done {
        step converted;
        vector ADC1;
        separation 250__microseconds_i;
        deadline 250__microseconds_i;
        budget 3__microseconds_i;
    }

    task pedal_input {
        step filtered__pedal_filter;
        initial PEDAL_START__PEDAL_FILTER;
        every 1__milliseconds_i;
        deadline 1__milliseconds_i;
        budget 50__microseconds_i;
    }

    task brake_control {
        step controlled__brake_state;
        initial BRAKE_START__BRAKE_STATE;
        every 5__milliseconds_i;
        offset 1__milliseconds_i;
        deadline 5__milliseconds_i;
        budget 400__microseconds_i;
    }

    task fault_logger {
        step logged__fault_log;
        initial EMPTY__FAULT_LOG;
        on faults__fault_event_channel;
        separation 2__milliseconds_i;
        deadline 2__milliseconds_i;
        budget 100__microseconds_i;
    }
}
```
- `clock` names the program's time unit. Lane ships no units (R96), so
  the recipe declares it, and the runtime converts timer ticks to it
  exactly or the build fails.
- Durations are written in the recipe's units, as literals with their
  names (LN-317), and converted exactly (R25).
- `shared` and `channel` declare the connections. A shared value has a
  starting value, so a reader released before the first write still
  gets one. A channel has a capacity, as a queue does (design notes
  10.5).
- `step` names a procedure; `initial` its starting state, a constant
  from the program's packages. The compiler checks that the constant has
  the step's state type, and that it meets the step's `-- requires`
  (section 5.2).
- A task's release is `every` (periodic) or `on` a channel (event). An
  `offset` delays a periodic task's first release. An event task and an
  interrupt declare a `separation`: the shortest time between two
  releases (section 3.6).
- `deadline` is at most the period or separation. `budget` is the
  longest the job may run; the runtime enforces it (section 4.4).
- There is no priority line. Priorities are computed (section 3.8);
  of two tasks with one deadline, the bakery says which comes first with
  `above: other_task,` (LN-1512).
- **Wiring is by name.** A step's connection parameter has the same
  name as a `shared` or `channel` in the bakery. A step named in two
  systems may be wired differently in each. Two instances of one step
  in one system (four wheels) need an explicit mapping; that is left
  for later (section 11).
- The `adc_done` step is not shown: it reads an ADC register, and
  registers are not designed yet (LN-035).

**Several programs in one project (LN-1261, built).** A vehicle's
project may hold two ECUs' programs, each with tasks. As built, the
blocks don't nest: each `task`, `interrupt`, `health`, `shared`, and
`channel` block names the program it belongs to, a `program` block with
a `clock`:

```
program ecus::brake {
    clock: release_microseconds,
}

program ecus::steering {
    clock: release_microseconds,
}

task sensor {
    program: ecus::brake,
    step: sensed,
    every: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 50__microseconds_i,
}
```

Names are each program's own: `ecus::steering` may have a task `sensor`
too. `lane run ecus/brake.lane` and `lane timing ecus/brake.lane` take
the program whose file they are given. How others hold several:
- AUTOSAR configures each ECU apart, its own OS tasks and RTE, from an
  ECU extract of one system description, whose mapping assigns each
  software component to an ECU;
- ARINC 653's configuration nests each partition's processes and ports
  inside its `Partition`, and joins two partitions' ports in a separate
  connection table;
- Simulink keeps one model per ECU, referenced from a top model, and
  System Composer connects their ports in an architecture model.

Nesting, as ARINC 653 does, was the other option. Naming the program
keeps the bakery's one shape (`kind name { key: value, }`), and says
where each block belongs in the block itself, as AUTOSAR's mapping names
each component's ECU.

**A connection between two programs** (a value one ECU sends another
over a bus) is a `link` block (LN-1360, decided as its option (b),
built): it names both ends and the medium, as ARINC 653's connection
table joins two partitions' ports and AUTOSAR maps a signal to a frame:

```
link demand {
    from: ecus::brake::demand__percent_i_shared,
    to: ecus::engine::demand__percent_i_shared,
    latency: 2__milliseconds_i,
}
```

The compiler checks that both ends exist and agree in name, kind, unit,
and range (L1360, L1361); the link counts as the reader's writer and
the writer's reader (L0857 met); `to: outside,` is a value only the
world outside the project reads (LN-2163); and a test program of one
end runs the other beside it with `with: ecus::brake,` (LN-2164). Of the
medium, the latency is built (LN-2170); the frame (LN-2162) and loss
(LN-2165) wait for buses (LN-035), and the bakery refuses them naming
their entries.

Proposed here: the whole block. Bakery words are `task`, `interrupt`,
`step`, `initial`, `every`, `separation`, `deadline`, `budget`,
`vector`, `clock`, and `core` (section 3.9), plus `shared` and
`channel`. `on`, `offset`, `range`, and `program` already exist.

### 3.4 Connections: shared values and channels

There are two kinds of connection, as in ARINC 653 (sampling and
queuing ports) and AUTOSAR (last is best, and queued):

| | Shared value | Channel |
|---|---|---|
| Holds | the latest value | a queue of items, oldest first |
| Writers | exactly one step | one or more steps |
| Readers | any number of steps | exactly one step |
| Write | `publish(x_shared, value);` | `variable r__send_result := send(c_channel, item);` gives `SENT__SEND_RESULT` or `FULL__SEND_RESULT` |
| Read | `constant X := latest(x_shared);` | `variable i__item_n := received(c_channel);` gives the oldest item or `null`; or the item is the step's parameter when the channel releases the task |
| When seen | at the reader's next release after the writer's deadline (3.5) | at once |
| Name ending | `_shared` | `_channel` |

The item type comes before the ending, as for collections (R89):
`faults__fault_event_channel` carries `fault_event`.

**Connections are not values.** A connection parameter can be passed on
to a procedure the step calls, and used by the four built-ins. It can't
be stored in a variable or record, returned, compared, or put in a
channel. A function can't take one, since the four built-ins act on the
world and are procedure-only (LN-015). So the compiler always knows
which step uses which connection. This is the part of Rust's `Send` and
`Sync` that Lane needs: every value crosses between tasks by copy, and
the only thing that must not cross is a connection.

**One writer per shared value.** A value that several tasks update
needs a read-modify-write under a lock, the source of most protected
object code in Ada. In Lane, the one writer keeps its own copy in its
state, and other tasks that want to change it send it a message on a
channel. This is the motto from Go, kept static.

A step may not both publish and read one shared value (it has its state
for that), nor both send on and receive from one channel.

**What is not proposed: protected objects with operations.** R53 and
design notes 11.1 name protected objects. This proposal replaces them
with the two connections above. A shared value is a protected object
with one write and one read, each a copy. Option (b) of LN-502 adds
Ada-style updates for when a single writer is not enough:
```
// Option (b) of LN-502, not recommended.
limits__speed_limits_shared := limits__speed_limits_shared.lowered(new_limit__knots_i);
```
where `lowered` is a pure function run under the ceiling lock. It needs
no new keyword, but its lock is held for a whole function, and the
blocking it causes depends on that function's WCET.

### 3.5 When a step sees a shared value: logical execution time

With priority scheduling, a reader may run before or after the writer
in a given period, and so see an older or a newer value, depending on
execution times. Tests on a host then disagree with the target.

Logical execution time removes this:
- a job's **reads** of shared values return the values as they were at
  its **release**. They don't change during the job;
- a job's **publishes** become visible at its **deadline** (release
  plus deadline), not when it ends;
- at one instant, publications happen before releases.

So what each job reads depends only on the release times, which are
fixed by the bakery, and never on how long anything took. The VM, the
host, and the target give the same results, as long as every deadline
is met (which section 4 proves). The cost is latency: a value becomes
visible up to one deadline after it is computed.

The runtime does it without copying and without locks. Each shared
value has one buffer per reader plus two. A publish writes the writer's
free buffer. At the deadline, the runtime switches one index. At a
release, it notes the index each reader will read. The layout report
shows the buffers.

Channels stay immediate: an item sent is in the queue at once, and may
release an event task at once. Channels carry events, and an event that
waits for a deadline is late.

This is option (b) of LN-503. Option (a) is immediate visibility
everywhere (Ravenscar's behaviour); option (c) is LET for channels too.

### 3.6 Event-driven tasks

A task declared `on` a channel is released by the arrival of an item.
The runtime takes one item per release and passes it to the step, as
its parameter after the state. Several waiting items mean several
releases, one after another, each at least `separation` after the last.

```
// faults.lane
constant SEEN_LIMIT__COUNT_I := 65_535;

// A log has seen an event exactly when it holds one.
function consistent__flag(log__fault_log) {
    return (log__fault_log.seen__count_i > 0)
            xor (log__fault_log.last__fault_event_n is null);
}

// The fault logger, released by each fault event: counts the events and
// keeps the latest. The count stops at SEEN_LIMIT__COUNT_I.
procedure logged__fault_log(old__fault_log, event__fault_event)
-- requires consistent__flag(old__fault_log);
-- ensures consistent__flag(logged__fault_log);
{
    variable new__fault_log := old__fault_log;
    new__fault_log.seen__count_i := minimum(old__fault_log.seen__count_i + 1__count_i,
            SEEN_LIMIT__COUNT_I);
    new__fault_log.last__fault_event_n := event__fault_event;
    return new__fault_log;
}
```
Proposed here: nothing in the code. The release by a channel, and the
item as the second parameter, are set by the bakery.

The separation is what makes an event task analysable: without a
shortest time between releases, its load on lower priority tasks has no
bound. The runtime enforces it: an item that arrives early waits in the
channel until the separation has passed.

### 3.7 Interrupts

An interrupt handler is a step released by the hardware. It is declared
in the bakery like a task, with the interrupt `vector` instead of
`every` or `on`, and a `separation`. It runs to completion at its
interrupt's priority, above every task.

A wheel sensor that interrupts on each tooth edge:
```
// wheel.lane
constant EDGES__COUNT_I := 65_536;
constant LAST_EDGE__COUNT_I := EDGES__COUNT_I - 1;

// On each tooth edge: counts it, wrapping, and publishes the count.
procedure counted__count_i(old__count_i range 0 .. LAST_EDGE__COUNT_I,
        edges__count_i_shared) range 0 .. LAST_EDGE__COUNT_I {
    constant NEW__COUNT_I := (old__count_i + 1__count_i) mod EDGES__COUNT_I;
    publish(edges__count_i_shared, NEW__COUNT_I);
    return NEW__COUNT_I;
}
```
```
// in the bakery (sketch)
shared edges__count_i_shared range 0 .. 65_535 := 0;

interrupt wheel_edge {
    step counted__count_i;
    initial 0;
    vector EXTI3;
    separation 200__microseconds_i;
    deadline 200__microseconds_i;
    budget 2__microseconds_i;
}
```
The wrapping range type the owner decided for timers (LN-028) would
replace `mod` here.

The rules:
- a handler may use all four built-ins, registers, and `release_time()`
  (the time the interrupt was taken). A transmit interrupt that takes
  the next byte with `received` is a common case;
- it never waits, like every step;
- its `separation` is enforced: the runtime masks the interrupt source
  until the separation has passed, so an early edge is handled late,
  not lost (the pending flag holds it). Two edges inside one separation
  are counted as a fault and reported (section 4.4);
- there are no handlers that bypass the runtime (AUTOSAR's category 1).
  A handler is short and its WCET is computed, so the runtime's few
  instructions cost little;
- DMA completion (R62) is an interrupt step that sends the buffer back
  to its owning task on a channel, as design notes 11.3a says.

Proposed here: the `interrupt` block and `vector` (bakery words).

### 3.8 Time and scheduling

**Time.** The program's clock unit is a reading declared in its recipe
(R101), named by the bakery's `clock` line. Two built-in procedures give
time:
- `release_time()`: the logical time of the current job's release. It
  is the same on every run, on every engine. Most steps need only this;
- `clock_time()`: the physical time now. It differs from run to run, so
  the coupling report lists every step that reads it (option (b) of
  LN-509).

Both are procedures (LN-015). A step that needs elapsed time keeps the
last release time in its state and subtracts: reading minus reading
gives a difference (R101).

**Scheduling.** Fixed-priority preemptive, as Ravenscar and AUTOSAR OS:
- **priorities are computed** from deadlines, shorter deadline first
  (deadline-monotonic, the optimal fixed-priority order when deadlines
  are at most periods). Every interrupt is above every task. Two of one
  class with one deadline are an error unless the bakery orders them:
  `above: throttle_actuator,` in `idle_control`'s block puts
  `idle_control` first (LN-1512, L1270). `lane timing` lists the result
  (option (a) of LN-506);
- a ready job preempts a running job of lower priority. Jobs of equal
  priority don't exist (every tie is ordered in the bakery);
- **ceilings are computed** from the wiring. Only a channel with
  several senders needs a lock; its ceiling is the highest priority
  among its senders and receiver. A shared value, and a channel with one
  sender, need no lock (section 3.5 and 7.1);
- **one stack.** Jobs never wait, so a preempted job resumes only after
  every job that preempted it has ended. All jobs can share one stack,
  as in RTIC and OSEK's basic tasks. Its size is the sum, along the
  priority order, of the deepest stack at each level.

**A time table later.** If every task is periodic and short, a tool can
compute a static table of start times instead (a cyclic executive, or
ARINC 653 within a partition). No job preempts another, so no lock is
needed. The step code is identical; only the bakery changes. Option
(c) of LN-505 makes this a second policy later.

### 3.9 Multicore

Each task and interrupt is placed on one core in the bakery (`core 1;`)
and never moves (partitioned scheduling). Between cores:
- a shared value works as on one core: the index switch is one atomic
  word, and readers on other cores read their noted buffer;
- a channel between cores must have one sender (a lock-free ring with
  one producer and one consumer). Several senders on several cores
  would need a spin lock, and spin locks have no bound that Lane can
  compute from the source;
- there are no locks between cores at all.

What this can't show is the time cores steal from each other through
shared buses and memory. AMC 20-193 asks for an interference analysis;
Lane reports what each step reads and writes in shared memory, but the
bound itself comes from the platform or from measurement. Multicore is
a target for the design, and is built after one core works (LN-505).

---

## 4. Timing: deadlines and worst-case execution time

### 4.1 Loop bounds come from the source

WCET needs a bound on every loop. Lane gives one for every loop
without annotations beyond what LN-012 already requires:
- a for-each runs at most the array's capacity (design notes 6.1a);
- `.restarts() < N` runs at most N passes;
- `-- decreases e;` bounds a loop by the upper end of `e`'s range;
- a collection method costs at most its capacity (a sorted insert is
  O(n), design notes 10.5);
- recursion runs at most its stated depth (R5, design notes 6.1b), and
  there are no function values (R69) and no dynamic dispatch, so the
  call graph is fixed.

A task that takes at most four frames from a channel each release:
```
// speed.lane
constant FRAMES__COUNT_I := 4;

procedure newest__kilometres_per_hour_i(old__kilometres_per_hour_i range 0 .. 300,
        frames__speed_frame_channel,
        speed__kilometres_per_hour_i_shared) range 0 .. 300 {
    variable last__kilometres_per_hour_i range 0 .. 300 := old__kilometres_per_hour_i;
    start loop_frames if loop_frames.restarts() < FRAMES__COUNT_I {
        -- decreases FRAMES__COUNT_I - loop_frames.restarts();
        variable frame__speed_frame_n := received(frames__speed_frame_channel);
        leave loop_frames if frame__speed_frame_n is null;
        last__kilometres_per_hour_i := frame__speed_frame_n.speed__kilometres_per_hour_i;
        restart loop_frames;
    } end loop_frames
    publish(speed__kilometres_per_hour_i_shared, last__kilometres_per_hour_i);
    return last__kilometres_per_hour_i;
}
```
Its WCET is four times the loop body, plus the rest. A frame left in
the channel waits for the next release. Proposed here: `received`.

### 4.2 WCET of each function

The compiler computes it from the code it generates:
- Lane generates code by fixed rules with no optimisation (design notes
  13.1), and `lane build --listing` maps each instruction to its source
  line (certification.md 4), so a path in the source is a path in the
  object code;
- ranges remove paths that can't run: an arm whose condition is false
  for every value in range is already an error (R55, R100);
- the target file gives each instruction's cost. For simple cores
  (Cortex-M0, M3, M4 without cache, with known flash wait states) this
  is close to exact;
- cores with caches and deep pipelines (Cortex-R and A, some TriCore
  setups) need cache analysis by abstract interpretation (as AbsInt's
  aiT does) or measurement (hybrid tools, as RapiTime). Lane exports its
  loop bounds and infeasible paths in their annotation formats, rather
  than building that analysis first.

R110 holds: the timing analysis reads the code and never changes it.

### 4.3 Response times and the report

A job's **response time** is the longest time from its release to its
end. For fixed priorities it is the smallest R with

  R = C + B + the sum, over each higher priority task j, of
  ceiling(R / T_j) × C_j

where C is the job's budget, B its longest blocking, and T_j the period
or separation of task j. The budget is used, not the WCET, because the
runtime enforces budgets (section 4.4): even a wrong WCET can't make
another task late. A separate check shows each step's WCET is within
its budget. So there are two arguments, and either alone would catch a
mistake in the other.

`lane timing` (a proposed subcommand) prints both. For the bakery in
3.3 (the numbers are illustrative):
```
$ lane timing brake_unit
target cortex_m4_168mhz: no cache, timing model exact

step                       WCET     budget   longest path
converted                  1.1 us   3 us     brake/adc.lane:14
filtered__pedal_filter     18 us    50 us    brake/pedal.lane:22 (loop_sum: 4 passes)
controlled__brake_state    140 us   400 us   brake/control.lane:15
logged__fault_log          6 us     100 us   brake/faults.lane:16

name           priority  release             deadline  blocking  response  verdict
adc_done       irq 1     >= 250 us apart     250 us    0 us      3 us      met
pedal_input    3         every 1 ms          1 ms      0 us      53 us     met
fault_logger   2         >= 2 ms apart       2 ms      0 us      153 us    met
brake_control  1         every 5 ms, +1 ms   5 ms      0 us      559 us    met

utilization 0.19; one stack, 1184 bytes
```
- **Blocking is 0 here**: the only channel has one sender, and shared
  values take no lock. A channel with several senders would show the
  time to copy one item.
- The runtime's own cost (releases, index switches) is added to each
  budget, from the runtime's own WCET.
- The same data is available as JSON, for review tools and editors (an
  editor could show each function's WCET beside it).
- **A proven build** (R115) refuses a deadline not shown met, a step
  whose WCET exceeds its budget, and a target with no timing model. A
  development build warns, and the runtime still enforces budgets. As
  built (LN-1310): `lane timing` gives the full report, L0873 to L0875
  as warnings or, with `--proven`, errors; `lane check` reports a step
  with no WCET bound (L0875), which needs no timing model; and `lane
  build --proven` refuses all three. Programs with tasks can't be built
  natively yet (L0701), so today it reports them before that refusal.

Budgets are written only in the bakery, per task (option (a) of
LN-510). A function's WCET is reported, but there is no way to write a
budget on a function in the source yet. Option (b) would add a proof
line, `-- within STEP_BUDGET__MICROSECONDS_I;`, and the word `within`.

### 4.4 Overruns and faults while running

Analysis can be wrong, and hardware can fail. The runtime checks:
- **budget**: a timer stops a job that runs past its budget;
- **separation**: an interrupt or event that comes too early;
- **channel full**: `send` gives `FULL__SEND_RESULT`, which the sender
  handles (section 3.4);
- **deadline**: a job not finished by its deadline (only possible after
  a budget fault).

When a job is stopped (option (a) of LN-508):
- its new state is dropped, and the task keeps its old state. The old
  state met the step's `-- requires`, so every invariant still holds;
- nothing it published becomes visible: under LET, publication is at
  the deadline, and a stopped job never reaches it;
- items it already sent stay sent: channels are immediate;
- a fault event goes to a **health step** declared in the bakery, an
  event task on a built-in fault channel (ARINC 653's health monitor).
  It decides what follows: count and continue, or command the system's
  safe state. As built (LN-1300, LN-1301) it is a `health` block, told a
  `task_fault`: the kind of fault, its source, and when. ARINC 653
  reports an error code and a process number; Lane names the source
  instead, by a member of `task_part`, a choice the compiler makes from
  the program's bakery (`IDLE_CONTROL__TASK_PART` for the task
  `idle_control`, `FAULTS__TASK_PART` for the channel
  `faults__fault_event_channel`), sorted so that reordering the bakery
  changes nothing. An `on` over the source names every part, as any
  `on` over a choice does, so a task added to the bakery is a task the
  health step must decide about.

The `FULL__SEND_RESULT` branch is live code under R100, even when the
rates prove the channel has room: a receiver whose job is stopped
doesn't take its items. It is the validation at a boundary that R100
allows, not a defensive check.

---

## 5. Proofs, data coupling, and control coupling

### 5.1 Proofs stay sequential

A step is a procedure. Its inputs are its parameters: its state, its
item, and the values `latest` gives, which don't change during the job
(section 3.5). Nothing else can change what it computes. So the prover
treats a step like any procedure, with no interleavings to consider.

**Ranges cross between tasks.** `publish` is a store, so the writer
proves the value is in the shared value's declared ranges (R22). The
reader may then assume those ranges for what `latest` gives. The same
holds for channels. This is rely and guarantee, done by the types.

**Frame contracts.** LN-016 asks for SPARK's `global` and `depends`
contracts, so a modular proof knows what a call may change. For a step
the signature is the frame: it can read only its parameters and change
only its result and its connections. The compiler can still derive
`depends` (which outputs follow from which inputs) and report it, but a
step needs no written contract for it.

### 5.2 Invariants over releases

A step's `-- requires` on its state is an invariant of the task. The
compiler proves it by induction:
1. the `initial` constant meets it (checked when compiling, as it is a
   constant);
2. each call's result meets it again (the step's `-- ensures`).

`logged__fault_log` in section 3.6 does exactly this:
`consistent__flag(EMPTY__FAULT_LOG)` holds, and the `-- ensures` gives
it back on every result. So the log is consistent at every release, for
the life of the system. A stopped job keeps the old state, which meets
it too.

**Properties between tasks** ("the demand is zero within 10 ms of the
pedal's release") are about the whole system. With steps and LET, the
whole system is a synchronous program: each task is `state :=
step(state, inputs)` at fixed times. That is the shape that Lustre's
model checkers (Kind 2) prove properties of, by k-induction. Lane can
add this later, as a tool over the same steps; this proposal doesn't.

### 5.3 Data and control coupling

DO-178C asks for an analysis of data coupling (which component depends
on which data, from where) and control coupling (which component
decides when another runs), and for tests that exercise both
(certification.md 2.2 gives Lane's answer within one task).

Between tasks:
- **data coupling** is the bakery's connections plus each step's
  parameters. The coupling report (F13) adds a system table: each
  shared value and channel, its type, its writer or senders, its
  readers or receiver, LET or immediate, and the rates;
- **control coupling** is the releases (a period, a channel that
  releases an event task, an interrupt) and the priority order (who can
  preempt whom). Both are fixed in the bakery and printed by
  `lane timing`;
- **coverage of coupling (built, LN-2380).** `lane taste` on a test
  program runs its scenario and counts, over the runs, that each
  connection was written and then read by each of its readers (a read
  of a value written since the start, not the starting value), each
  task was released (periodic, by a channel's item, by an interrupt, by
  a fault), each channel was sent to with room and when full (LN-504
  made `send` give no outcome, so the two results are the channel's),
  and each `received` gave `null`. A zero is a gap, marked as an MC/DC
  gap is; the counts merge through `.taste` files. The VM runs a system
  in logical time (section 7.2), so those tests give the same result
  every run. The table `lane timing` prints gives each connection's
  item type and range, its writers and readers (a link's ends
  included), when a reader sees it, and the rates; a second table gives
  what releases each task and the tasks it may preempt (LN-2381).

The architecture is in one place (the bakery) and the code is checked
against it when compiling, which is the review item of DO-178C 6.3.4.b.

---

## 6. What the compiler checks

| Property | Why it holds | Checked |
|---|---|---|
| No data races | No globals (R53: a program with tasks refuses package-level variables). Parameters are read-only copies (R37). Connections are used only by four built-ins with defined copying. One writer per shared value. | When compiling: the wiring check |
| No deadlock | No operation waits. A lock is held only for one copy inside the runtime, and never two at once. | By construction: there is nothing to check |
| Bounded blocking | The only lock is a send on a channel with several senders; it lasts one item's copy. | Computed per task; part of the response time |
| Bounded priority inversion | Ceilings are computed from the wiring. | Computed |
| Every deadline met | Response times from budgets; WCET within budget. | `lane timing`; a proven build refuses otherwise |
| Stack | One stack; jobs nest in priority order. | Computed |
| Memory | Channel buffers by capacity; shared buffers by readers plus two. | Layout report |
| Complete wiring | Every connection parameter names a bakery connection of the same type. A channel has one receiver; a shared value one writer and at least one reader. | When compiling |
| Connections don't escape | Not stored, returned, compared, or passed to functions. | Type check |
| Invariants over releases | `initial` meets the step's `-- requires`; the step keeps it. | The prover |
| Channel room | Most items sent per receiver separation, at most the capacity. | Reported, not required (4.4) |

What only the runtime can check: budgets, separations, a full channel,
a writer that stopped publishing (stale data, section 11), and hardware
faults.

New diagnostics would get codes in the L08xx range when built; none are
assigned here.

---

## 7. The runtime

### 7.1 What it needs

A small kernel (design notes 11.1 calls it "Oven"), generated in part
from the bakery:
- **tables**: tasks, priorities, periods, offsets, deadlines, budgets,
  connections, buffer counts, interrupt vectors, and cores;
- **start-up**: initialize memory, set each task's initial state, start
  the timer;
- **dispatcher**: one hardware timer set to the next release or
  deadline (no periodic tick); a ready set as a bit map by priority,
  since priorities are unique; jobs run on the one stack, a preemption
  being a nested call;
- **shared values**: the index switch at deadlines and the noted index
  at releases (section 3.5);
- **channels**: ring buffers; a ceiling lock (raise the priority or
  mask interrupts up to the ceiling) only for several senders;
- **monitoring**: a budget timer per running job, separation checks, and
  stopping a job by resetting the stack to where it began;
- **health**: a built-in fault channel to the health step.

There is no heap, no task creation or ending, no mode change, and no
time slicing. The kernel is written in Lane, with a few instructions of
assembly per target for interrupt entry and the stack reset, generated
by Lane's own back end (R15). It needs a back end for the target core,
which stage 0 doesn't have yet (it targets x86-64).

### 7.2 On a host: test programs

`lane run` runs a program with tasks on the VM in logical time: it
releases jobs in time order, runs each to its end in priority order,
and applies LET. Under LET the results equal the target's whenever
every deadline is met, so a host test is evidence about the target's
behaviour (not its timing).

**A test program drives it (LN-1265, built).** The test is Lane, not a
second notation: a test program is declared in the bakery with the
program it tests and its scenario, its `main`:

```
program idle_speed_test {
    tests: idle_speed,
    main: idled,
}
```

Its file is compiled with the tested program's file as one program, so
the scenario sees the tested program's constants and types and the
compiler checks it as it checks any Lane. This is the smallest form of
R43's build variants that a test needs: one variant of one program,
which adds a file and changes no body. A variant that swaps a module's
body for a test double at its `.liner` boundary (R43, LN-068) is not
built, and a scenario doesn't need it: the scenario stands where the
world outside does, and the program's own steps run unchanged.

The scenario is a procedure whose parameters are the connections it
feeds, reads, or watches, named as the bakery names them, as a step's
are, with the same ranges:

```
constant SLOW__RPM_I := 650;
constant FAST__RPM_I := 950;
constant SPEED_UP__RELEASE_MICROSECONDS_I := 40_000;
constant TRIPPED__RELEASE_MICROSECONDS_I := 55_250;
constant END__RELEASE_MICROSECONDS_I := 100_000;

procedure idled(raw_speed__rpm_i_shared range 0 .. 8000,
        demand__percent_i_shared range 0 .. 100) {
    watch(demand__percent_i_shared);
    publish(raw_speed__rpm_i_shared, SLOW__RPM_I);
    run_until(SPEED_UP__RELEASE_MICROSECONDS_I);
    publish(raw_speed__rpm_i_shared, FAST__RPM_I);
    run_until(TRIPPED__RELEASE_MICROSECONDS_I);
    raise(OVERSPEED_SWITCH__TASK_PART);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
}
```

- The scenario is the world outside the program. What it `publish`es
  on a connection the bakery marks `outside: true` is seen at once (no
  deadline: it is not a job), and what it `send`s is delivered at once.
  It may not write a connection a step writes (each has one writer,
  LN-502), and it doesn't take a channel's items with `received`.
- `run_until(t)` runs every instant before `t`, a reading of the clock
  (`release_microseconds_i`), and the scenario then acts at `t`, before
  anything else happens at `t`. A `t` before the run's time stops the
  run (L0291). `release_time()` gives the scenario's time.
- `raise(OVERSPEED_SWITCH__TASK_PART)` raises an interrupt, and
  `overrun(IDLE_CONTROL__TASK_PART)` makes the task's next job, released
  at or after now, overrun its budget (the VM has no real time,
  LN-1302). Both name a member of `task_part` (LN-1301).
- `watch(c)` writes each value a shared value takes as it becomes
  visible, and each item sent on a channel, from now on. `latest(x)`
  reads a shared value as it is now, so a scenario can check what the
  system did and give a status (R122) that fails the test.
- When the scenario returns, the run ends; what it did after its last
  `run_until` is written, and nothing else at that time runs.

The scenario built-ins are written only in the test program's own file
(L0865): a step of the program it tests never drives the system. A
project may have several test programs for one program, and one test
program several scenarios, `lane run idle_speed_test.lane --main
faulted` running another.

How others script scenarios:
- **SCADE Test** runs a scenario file (`.sss`) of commands on the
  model's inputs and outputs, cycle by cycle: set an input, run a number
  of cycles, check an output against an expected value with a
  tolerance. It is a notation of its own, beside the model.
- **Simulink Test** writes a Test Sequence or Test Assessment block: a
  table of steps, each with actions on the inputs and a transition
  (`after(2, sec)`, a condition), with `verify` statements, in MATLAB's
  action language, running in the model's own simulated time.
- **VectorCAST** sets a unit's inputs and expected outputs in a test
  case (a table, or a script of `TEST.VALUE` and `TEST.EXPECTED`
  lines), with stubs for the units around it; compound cases order
  several calls.

Lane's scenario is a Test Sequence written in the language itself: the
times, values, and checks are named constants and expressions the
compiler checks against the program's types, units, and ranges, as it
checks the program; there is no table format or script grammar to learn.
Like SCADE's cycles it is deterministic, since logical time and LET fix
what each job sees. What it gives up against a table: a scenario reads
in time order only (a `run_until` never goes back), where a script could
list its feeds in any order and have them sorted.

### 7.3 AUTOSAR and other kernels

Lane's own kernel comes first (R52). But steps map onto AUTOSAR
Classic directly: a step is a runnable, a task is a basic task, a
shared value is last-is-best sender-receiver communication with
implicit (copied) access, and a channel is queued communication. A
later target could generate AUTOSAR OS and RTE configuration instead of
the Oven tables, with no change to the steps (option (c) of LN-511).

---

## 8. Effects on existing rules and findings

- **R53** changes wording: "state that persists is a task's state,
  passed to its step and returned; tasks and interrupts share data only
  through shared values and channels". Package-level variables become an
  error in a program with tasks.
- **R45**: an embedded program has no start procedure. Its entry points
  are the steps the bakery names.
- **R37**: unchanged. Steps are procedures; the runtime and tests call
  them.
- **R5**: unchanged, and the single stack makes it cheaper.
- **R62** (DMA): unchanged. Completion is an interrupt step that sends
  the buffer to its owner on a channel.
- **LN-012**: user code has no never-ending context, so the bound on
  `.restarts()` in one is no longer needed.
- **LN-016**: answered for steps; the signature is the frame (5.1).
- **LN-024** (calibration): a calibration value can be read through the
  same release snapshot as a shared value, so it doesn't change during a
  job and a proof over its range holds for the whole job.
- **LN-026** (atomic access): shared values never tear, at any width,
  since readers and the writer never use one buffer at once. Frozen
  widths are still needed for the layout of shared values.
- **LN-035** (hardware): each register block belongs to one step in the
  bakery, and the compiler refuses a use from any other step.
- **LN-318**: answers its concurrency and real-time part.

---

## 9. New reserved words

R93 reserves every keyword everywhere. Two words are proposed for
`.lane` source:
- `channel` and `shared`, used only as the last word of a connection's
  name, as `queue`, `set`, and `map` are for collections (R89). Value
  names always hold `__`, so they can't clash with value names.

No new proof-line words are needed: `-- requires`, `-- ensures`, and
`-- decreases` are enough. Option (b) of LN-510 would add `within`.

The bakery adds `task`, `interrupt`, `step`, `initial`, `every`,
`separation`, `deadline`, `budget`, `vector`, `clock`, and `core`. It
reuses `on`, `offset`, `range`, and `program`. Whether bakery words are
reserved in `.lane` source too is for the bakery redesign (LN-249); the
recommendation is that they are bakery words only.

Built-in names, not keywords: `latest`, `publish`, `send`, `received`,
`release_time`, `clock_time`, and the outcome `send_result` with
`SENT__SEND_RESULT` and `FULL__SEND_RESULT` (not built: LN-504 dropped
it). A test program's scenario adds `run_until`, `raise`, `overrun`, and
`watch` (7.2, LN-1265), built-in names too; `tests` is a key of a
`program` block, as `main` and `clock` are.

For the keyword review: `shared` could be `latest` or `sampled`
(ARINC 653's word), and `channel` could be `mailbox`. Neither `shared`
nor `channel` is a keyword in C, C++, Ada, MATLAB, Python, or Rust, so
neither is a false friend (R27).

---

## 10. Effort

Rough, in agent time and tokens:

| Piece | Agent time | Tokens |
|---|---|---|
| Bakery tasks, connections, and wiring checks (grammar, checker, diagnostics) | 6 to 10 hours | 15 to 25 million |
| The four built-ins and `release_time` on every engine | 3 to 5 hours | 8 to 12 million |
| VM simulation in logical time, with LET and test programs | 4 to 6 hours | 10 to 15 million |
| WCET on the IR for one simple core, and `lane timing` with response times | 8 to 14 hours | 20 to 35 million |
| Coupling report and Taster coupling coverage | 3 to 5 hours | 8 to 12 million |
| Oven kernel for one core (needs that core's back end first, not counted) | 10 to 16 hours | 25 to 40 million |

The first four can be built and used on a host before any embedded back
end exists.

---

## 11. Left for later

- several instances of one step in one system (four wheels), with an
  explicit mapping of connections;
- a link's frame and losses (LN-2162, LN-2165), once buses are
  designed; links themselves are built (LN-1360);
- stale data: a reader learning that a writer stopped publishing (an
  age, or ARINC 653's freshness check), LN-2167;
- mode changes (flight phases, limp home), which change the task set's
  timing;
- partitions with memory protection (ARINC 653, AUTOSAR OS-Applications);
- a time-table policy (LN-505 (c));
- data parallelism over pure functions on several cores;
- system-level proofs over steps (section 5.2).

---

## Decisions for the owner

Each has an entry in the findings register with status `decision
needed`.

| ID | Decision | Options | Recommended |
|---|---|---|---|
| LN-500 | How a task is written | (a) a step procedure called once per release; (b) a never-ending loop with a wait at its head | (a) |
| LN-501 | Where tasks are declared | (a) the bakery; (b) `task` blocks in `.lane`; (c) a separate system file | (a) |
| LN-502 | How tasks share data | (a) shared values (one writer) and channels; (b) (a) plus protected updates; (c) channels only | (a) |
| LN-503 | When a shared value is seen | (a) at once; (b) LET for shared values, channels at once; (c) LET for both | (b) |
| LN-504 | A full channel | (a) `send` gives an outcome; (b) drop the oldest item and count it; (c) prove room, no outcome | (a) |
| LN-505 | Scheduling | (a) fixed priorities only; (b) a time table only; (c) fixed priorities now, a time table later, same code | (c) |
| LN-506 | Priorities | (a) computed from deadlines; (b) written in the bakery; (c) written, checked against (a) | (a) |
| LN-507 | Interrupts | (a) steps with an enforced separation; (b) (a) plus raw handlers outside the runtime | (a) |
| LN-508 | A job that overruns | (a) stop it, keep the old state, report to a health step; (b) let it finish and report; (c) go to the safe state at once | (a) |
| LN-509 | What time a step reads | (a) release time only; (b) release time, and the clock listed in reports; (c) the clock only | (b) |
| LN-510 | Timing budgets in source | (a) bakery only, per task; (b) also `-- within` on functions | (a) |
| LN-511 | The runtime | (a) Lane's own kernel; (b) an existing RTOS or AUTOSAR OS; (c) own kernel first, AUTOSAR as a later target | (c) |
| LN-512 | New reserved words | (a) `channel` and `shared` in source, bakery words reserved only in the bakery; (b) other words; (c) no source words, connection types as built-in records | (a) |

### LN-500. How is a task written?

(a) **A step.** The task's code is one procedure. It takes the state
and gives the new state; the runtime calls it once per release (3.2).
(b) **A loop.** As in Ravenscar: a procedure with locals and a
never-ending loop that waits for the next release at its head.

Recommended: (a). The state is in the signature, there is no
never-ending loop to bound, nothing in user code waits, WCET is one
call, tests call it directly, and the same code runs under any
scheduler. It changes R53's wording (section 8).

### LN-501. Where are tasks declared?

(a) **In the bakery**, with timing, wiring, and cores (3.3). The code
has no task syntax.
(b) **In `.lane` files**, as Ada does: `task brake_control { ... }`
with its period and deadline beside the code.
(c) **In a separate system file**, neither the bakery nor code.

Recommended: (a). Timing and wiring are integration choices that change
between systems while the code stays the same, as in AUTOSAR and ARINC
653. It adds no keyword to `.lane` code. The bakery is being redesigned
now (LN-249), so it can take this in.

### LN-502. How do tasks share data?

(a) **Shared values and channels.** A shared value has one writer and
holds the latest value. A channel is a queue with one receiver. No
protected objects with operations (3.4).
(b) **(a), plus protected updates**: `x_shared := x_shared.f(args);`
runs a pure function under a lock, so several tasks can update one
value.
(c) **Channels only**, as Go.

Recommended: (a). Every lock lasts one copy, so blocking is tiny and
deadlock impossible. Several writers send to the owner instead. (b) can
be added later without breaking (a). (c) makes "the latest sensor
value", the most common case, awkward.

### LN-503. When does a reader see a shared value?

(a) **At once**: a read gives whatever was last published.
(b) **Logical execution time for shared values**: a job reads values
as they were at its release, and its publications appear at its
deadline. Channels stay immediate (3.5).
(c) **LET for channels too.**

Recommended: (b). Results then don't depend on execution times, so the
host, the VM, and the target agree, and a job's inputs never change
under it. The cost is up to one deadline of latency. Channels carry
events, which shouldn't wait.

### LN-504. What happens when a channel is full?

(a) **`send` gives an outcome**, `SENT__SEND_RESULT` or
`FULL__SEND_RESULT`, and the sender handles it.
(b) **The oldest item is dropped** and a counter goes up.
(c) **The compiler proves there is room** from the rates, and `send`
gives nothing.

Recommended: (a). A full channel is a timing fault in another task,
which the rates can't rule out once a job can be stopped. Handling it
at the sender is the validation at a boundary that R100 allows. `lane
timing` still reports when the rates show room.

### LN-505. How are jobs scheduled?

(a) **Fixed priorities, preemptive**, only (Ravenscar, AUTOSAR OS).
(b) **A static time table**, only (cyclic executive, ARINC 653).
(c) **Fixed priorities now**, with a time table as a second policy
later. Steps are identical under both; only the bakery differs. One
core first; multicore with each task on a fixed core (3.9) after that.

Recommended: (c). Priorities handle interrupts and events well; tables
suit some avionics systems. With steps and LET, supporting both later
costs no change to the code.

### LN-506. Where do priorities come from?

(a) **Computed** from deadlines (shorter deadline, higher priority),
ties in bakery order, every interrupt above every task, listed by
`lane timing`.
(b) **Written** in the bakery for each task.
(c) **Written**, with a warning where they differ from (a).

Recommended: (a). Deadline-monotonic order is the best fixed order when
deadlines are at most periods. It is one less number to get wrong, and
the result is still printed for review.

### LN-507. How are interrupts handled?

(a) **Every handler is a step**, declared in the bakery with its
vector, separation, deadline, and budget. The runtime masks the source
until the separation passes.
(b) **(a), plus raw handlers** that bypass the runtime, for the lowest
latency (AUTOSAR's category 1), allowed only to touch registers.

Recommended: (a). One kind of handler, always analysed. Raw handlers
can come later if a measured latency needs them.

### LN-508. What happens when a job runs past its budget?

(a) **Stop it.** Keep the task's old state, publish nothing, and send a
fault to a health step that decides what follows (4.4).
(b) **Let it finish** and report it late.
(c) **Go to the safe state** at once.

Recommended: (a). Other tasks keep their deadlines, every invariant
still holds, and the system decides the response in one place. The
health step can choose (c).

### LN-509. What time may a step read?

(a) **Only `release_time()`**, the logical time of its release.
(b) **`release_time()` and `clock_time()`**, the physical clock, with
each step that reads the clock listed in the coupling report.
(c) **Only the clock**, as most languages do.

Recommended: (b). Release time keeps steps repeatable; the clock is
needed to measure (a capture, a timeout within a job), and listing it
keeps it visible.

### LN-510. Can source code state timing budgets?

(a) **No**: budgets are per task, in the bakery. `lane timing` reports
every function's WCET.
(b) **Also a proof line** on a function, `-- within LIMIT;`, that fails
the build when its WCET is larger. Adds the reserved word `within`.

Recommended: (a) now. (b) is useful for libraries (a filter that must
take under 20 µs on any project) and can come later.

### LN-511. What runs the tasks?

(a) **Lane's own kernel** ("Oven"), generated from the bakery and
written in Lane.
(b) **An existing RTOS or AUTOSAR OS**, with Lane generating its
configuration.
(c) **Lane's own kernel first**, and AUTOSAR Classic as a later target
(steps are runnables).

Recommended: (c). R52 puts the stand-alone toolchain first, and the
kernel is small because nothing waits. Most automotive customers run
AUTOSAR, so the design keeps that path open.

### LN-512. Which new reserved words?

(a) **`channel` and `shared`** in `.lane` source, only as the last word
of a name, like `queue`; the bakery's words (`task`, `interrupt`,
`step`, `initial`, `every`, `separation`, `deadline`, `budget`,
`vector`, `clock`, `core`) reserved only in the bakery.
(b) **Other words**: `latest` or `sampled` for `shared`, `mailbox` for
`channel`.
(c) **No new source words**: connections typed by built-in records
(`faults__fault_event_connection`), and their kind given only in the
bakery.

Recommended: (a). Two words in source, and the reader sees the kind of
connection in every name. (c) hides whether a parameter is a queue or a
latest value, which changes what a read means.
