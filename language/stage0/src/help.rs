//! `lane help` and `lane preheat`: written for people new to Lane and to
//! compiled languages. Explain *why*, not just *what*.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

pub const HELP: &str = r#"Lane: a programming language for safety-critical software
===========================================================

Lane checks your program very strictly before it runs, so many mistakes
that other languages only find at run time (or never) are found while you
write code. Every error has a code (like L0301) that `lane explain` turns
into a full explanation.

GETTING STARTED
  lane preheat                         Check that everything is installed
                                       and working ("is the oven ready?").
  lane check day01.lane                Check a program without running it.
  lane run day01.lane --main solve     Check, then run, starting at the
                                       main procedure, `procedure solve(void)`.
  lane explain L0301                   Explain an error code in detail.

COMMANDS
  check <file.lane>... [--format human|json] [--target <target>]
      Checks names, contexts, arrays, and the other rules, and reports
      every problem it finds. `--format json` produces machine-readable
      output for editors, scripts, and AI assistants.
      --checks needed|all|none [--main <procedure>]
                     which run-time checks a build keeps, one option
                     for check, run, build, timing, ir and fpga
                     (LN-1334). `needed`, the default, keeps each
                     check the compiler can't prove never fails and
                     leaves out the rest. `all` keeps every check,
                     and one the compiler proved that fails is a bug
                     in `lane` (L1090), not in the program. `none` is
                     a proven build: it builds only if every check is
                     proven. Here, `none` also compiles the program as
                     `build --checks none` would, and reports every
                     run-time check that remains unproven (L0853) and
                     every proof line it can't prove (L0916, L0917),
                     without building; `all` checks as `needed` does.
                     A precondition not shown at its call is an error
                     in every build (L0909).

  run <file.lane> [--main <procedure>] [--target <target>] [--checks needed|all]
  run --ir <file.ir> [-- arguments...]
      Checks the program, then runs it on the Lane virtual machine: a
      program inside `lane` that executes Lane's compiled instructions
      (`lane build` makes an executable instead, with identical results).
      A program starts at its main procedure, which you name with
      `--main` or in the bakery (`program head {` with
      `main: head__head_status,`, see BAKERY below); no procedure is the
      main one by its name. The bakery may name a program's other
      starts too, each by a short name (`main_example: example,`, and
      `test_check: check__verdict,` for a test, LN-1107): `--main
      check` runs the start `check`, and `--main` with no such start
      names a procedure. It is always a procedure (a function is
      pure, so it can't read or write), and nothing calls it (L0640),
      so its locals are static memory, not stack. If the main procedure gives a
      result, it is a status the program declares, a choice, and its
      recipe gives each member an exit code (R122):
        choice head_status {
            SUCCESS__HEAD_STATUS,
            FAILED__HEAD_STATUS,
        }
        encoding head_status exit_code {
            SUCCESS__HEAD_STATUS := 0,
            FAILED__HEAD_STATUS := 1,
        }
      (one member per line), and `procedure head__head_status(void)`
      ends with `return FAILED__HEAD_STATUS;` to fail. A main procedure
      that gives nothing exits with 0; a failed run-time check exits
      with 70. Paths that the
      program reads (read_file) are relative to the program's own folder.
      --checks all   keeps every run-time check, even one the compiler
                     proved can't fail (as `ir --checks all` records);
                     one it proved that fails is a bug in `lane`
                     (L1090, see `lane explain L1090`). `needed` is the
                     default; `none`, a proven build, is for `check`
                     and `build`.
      --ir <file.ir> runs Lane IR text that `lane ir` (or another Lane
                     compiler, such as stage 1) wrote, instead of a
                     .lane file: the IR names its main procedure, and
                     files are read from the IR file's folder. A
                     run-time error names the source file and line, with
                     no source line (the IR carries none). A file that
                     isn't IR as `lane ir` writes it is refused (L0270,
                     L0271, L0272).
      -- arguments   everything after `--` goes to the program, which
                     reads it with argument_count() and argument(k),
                     the argument's bytes (`byte`).
      A program with tasks (TASKS below) has no main procedure: its
      test program runs it, `lane run idle_speed_test.lane`, its
      scenario driving the tasks in logical time (`--main` picks
      another scenario).

  debug --dap
      Lane's debugger, for an editor to start: it speaks the Debug
      Adapter Protocol (DAP) on standard input and output, and runs the
      program on the VM, loaded as `lane run` loads it. In VS Code, the
      Lane extension starts it when you press F5 on a .lane file; Neovim,
      Emacs, Helix and Zed start it through their DAP clients. The
      launch names the program, and may name `main`, `args`, `input` (a
      file read as standard input), `stopOnEntry`, `target`,
      `keepChecks` and `auditChecks` (as `lane run --target` and
      `--checks all`, which turns on both), and `stepBackMemory` (the
      MiB stepping back may keep, 256 without it). It stops at a
      breakpoint on a line, steps a statement at a time (over, into,
      out), and shows the call stack and every local and module value
      under its name as written, so its unit comes with it; a
      fixed-point value as its real value, a choice by its member, an
      outcome by its member opened into that member's payloads, a
      record and an array opened field by field and element by
      element; Copy Value copies every item of an array, up to 100,000
      in all. The Debug Console and watches take any Lane expression,
      checked where the frame is stopped, in a module's routine with
      that module's names, against the files as the launch read them;
      hovering a part of a path shows the path up to it. A run-time
      check that fails stops the program where it failed, with its code
      and message as `lane run` writes them; going on ends it with exit
      code 70. It steps backwards too, from a
      failed check as well: Step Back (`stepBack`) goes back a
      statement, over a call as Step Over goes over one; Step Back Into
      (`stepBackInto`, a request of Lane's own, which the Lane
      extension's button sends) goes back into the end of a call that
      just returned; Step Back Out (`stepBackOut`, another) goes back to
      the statement that called the routine, refused in the main
      procedure as gdb's `reverse-finish` is; Reverse Continue goes back
      to the last breakpoint. The run is replayed: output is shown and
      files written only once. A test program that drives a program
      with tasks is debugged as `lane run` runs it (`main` picks the
      scenario; the program with tasks alone is refused): each task is
      a thread, named as the bakery names it, the scenario the first;
      a stop holds logical time and says it (at 10000 microseconds, in
      idle_control's job), and a `Logical time` scope shows each
      task's state and next release and each connection with its
      item's type. Step Over at a job's last statement goes to the next
      job or the scenario, Step Out of a job back to the scenario;
      stepping back crosses jobs.

  test [<file.lane> | <folder>]...
      Runs the project's tests on the VM and says which pass: each start
      a program's bakery block names with `test_` (`test_check:
      check__verdict,`), and each test program's scenarios (its `main`
      and its `test_` starts). A test passes when it ends normally with
      exit code 0: a status whose exit code is 0, or no status and no
      failed check. Each runs in its own file's folder with no arguments
      and nothing on standard input; what it writes is shown only when
      it fails. With no path, every test of the project whose bakery is
      at or above this folder; with paths, the tests of the programs in
      those files and folders (a path with none is an error). Exits 1
      when a test fails.

  timing <file.lane> [--target <target>] [--checks needed|all|none]
      Checks the program, then writes each function's worst-case
      execution time (WCET) in cycles of one simple core: the longest
      path through its IR, each instruction at its opcode's cost, each
      loop at the bound its source gives, each call at the callee's WCET.
      For a program with tasks it also writes each step's WCET against
      its task's budget, each task's priority and worst-case response
      time against its deadline, the connections between tasks (what
      each carries, who writes and reads it, a link's ends, when a
      reader sees it, and the rates), what releases each task and whom
      it may preempt, and the steps that read the clock. A step
      with no bound (L0875), a WCET over its budget (L0874), or a
      deadline not shown met (L0873) is a warning, and an error with
      `--checks none`. `lane check` reports a step with no bound too, which
      needs no timing model, and `lane build --checks none` refuses all
      three (LN-1310).
      --target <name>  the bakery `target` block whose core it is:
                       `cycles_per__microseconds: 100,` (its speed, in a
                       unit of time the recipes declare) and `cost_div:
                       40,` (any opcode's cycles, as `lane ir` names
                       it). Without one, the first target that gives
                       either, or the abstract core: its cost table, one
                       cycle per unit of the clock.
                       A target block may also hold a function to a
                       time on its chip, `budget_filtered__rpm_i:
                       50__microseconds_i,` (LN-1315): its WCET over
                       the budget is L1436, like L0874; a name no
                       function has is L1437, with the nearest; a unit
                       that doesn't convert to cycles is L1438.

  build <file.lane> [--main <procedure>] [--target <target>] [-o out] [--checks needed|all|none] [--debug-info[=embedded]]
  build --ir <file.ir> [--target <system>] [-o out] [--debug-info[=embedded]]
  build <package.lane> --library [--target <system>] [-o <object>] [--header <file.h>] [--checks needed|all|none]
      Checks the program, then compiles it to a program for this
      computer that starts at that procedure. Lane writes the machine
      code and the executable itself: no C compiler or linker is
      involved. The executable goes next to the .lane file unless you
      name it with -o, and the files read_file reads are relative to its
      folder. It prints the same output and the same errors as `lane
      run`, much faster. Whole numbers are 64-bit here as on the VM
      (128-bit or 256-bit where a range goes beyond 64 or 128 bits),
      and an overflow stops both the same way (L1009).
      --target windows-x86-64  a Windows .exe (the default on Windows)
      --target linux-x86-64    a Linux program for x86-64 PCs and
                               servers (and WSL), with no libc
      --target <name>          a `target` block of the bakery, which
                               names its system and memory
      --listing <file>         also write a listing: every machine
                               instruction of the executable (address,
                               bytes, instruction) under the source line
                               it was compiled from, or named as code the
                               compiler inserted (a prologue, a check, a
                               conversion, a runtime routine), with a
                               catalogue of that code and a summary of
                               the checks kept and left out, and why. The
                               executable is the same with or without it.
      --listing-format json    the listing as JSON (default: text)
      --checks needed|all|none which run-time checks the executable
                               keeps (LN-1334). `needed`, the default,
                               is a development build: it keeps each
                               check the compiler can't prove never
                               fails. `none` is a proven build: it
                               refuses to build while any run-time check
                               remains that the compiler can't prove
                               never fails (a range, bounds, overflow,
                               division, or file check, ...), and lists
                               each one with its file, line, kind, and
                               why (L0853); one that passes is the same
                               executable. `all` keeps every run-time
                               check, even one the compiler proved
                               can't fail.
      --format json            the proven build's report as JSON
      --debug-info             also write debug information, in a file
                               beside the executable: x.pdb beside x.exe
                               on Windows (for Visual Studio, WinDbg and
                               VS Code's C/C++ debugger), x.debug beside
                               x on Linux (DWARF, for gdb and LLDB). A
                               debugger then stops on a Lane line, steps
                               statement by statement, shows the call
                               stack by routine name, and prints values
                               by their names as written. Keep the two
                               files together. The code and data are the
                               same without it; the executable gains
                               only what names the file and, on
                               Windows, the stack's unwind tables
                               (small sections after the data: .dbgdir,
                               .pdata, .xdata); on Linux, section
                               headers after it.
      --debug-info=embedded    DWARF inside the executable instead, for
                               tools that read it only there (MinGW's
                               gdb on Windows, a board's probe), never
                               loaded on Linux (on Windows it follows
                               the data, read-only)
      --real-time              a test program's tasks run by the host's
                               clock instead of in logical time: each
                               instant waits for its time, and each job
                               is measured, one past its budget written
                               as a fault (its results kept). The clock
                               counts seconds, milliseconds,
                               microseconds or nanoseconds (L1401).
      --ir <file.ir>           compile Lane IR text that `lane ir` (or
                               stage 1) wrote, instead of a .lane file:
                               the same executable the source builds,
                               but its error reports have no source
                               line. The IR names its main procedure and
                               the target whose stack it must fit;
                               `--target` names another system.
      --library                a library a C program calls (R54),
                               instead of a program: the package's
                               body with its .liner, every routine the
                               .liner lists an entry point
                               `<package>_<routine>` with the C calling
                               convention, in an object file (x.o on
                               Linux, x.obj on Windows) the C program's
                               linker joins, and a C header (x.h) that
                               declares them, their types with Lane's
                               layout, and their ranges and contracts.
                               Call <package>__init() first; each entry
                               point returns a status (bad argument,
                               stopped, ...) and gives its result through
                               the pointers it takes last; arguments are
                               checked against their types and ranges
                               before anything runs, and a run-time stop
                               returns to C instead of ending the
                               process (design notes 13.4).
      --header <file.h>        where the library's header goes (beside
                               the object by default). `--checks` is as
                               for a program: `none` builds the library
                               only if every check its entry points
                               reach is proven (and none has a
                               `requires`, L1424); the checks of what
                               C passes are kept in every build
      A native program contains no code that can never run (R100): no
      check that can't fail (an index by a choice, `x[first]` on a
      declared array), no stop after an `on` that covers every case.
      Nor does a program: a condition `lane check` proves always true or
      always false where it is tested, `(i rem C) != C` or `i > 20`
      with `i` 0 to 9, is an error (L0728).

  RECIPES: check, run, and build first read every `.recipe` file in the
      program's folder and in each folder above it, up to the project
      root (the folder holding `lane.bakery`; without one, only the
      program's folder): a recipe applies to its folder and every folder
      below it. A recipe declares the records (grouped values), choices
      (named alternatives), outcomes (results that may have failed),
      encodings (the value each member of a choice has outside the
      program, the type first: `encoding head_status exit_code { ... }`
      gives the main procedure's status its exit codes), and units that the
      programs below it share. Lane ships no units: `unit metres;` declares one,
      `unit metres_per_second is metres / seconds;` one made of others,
      `unit feet equals 381/1_250 * metres;` one that converts, and
      `unit celsius is reading of kelvin offset 27_315/100;` a scale of
      readings (points such as temperatures or time stamps), whose
      differences are kelvin. A value's unit is in its name
      (`speed__metres_per_second_i`), and the checker makes sure the
      arithmetic agrees with it: a reading minus a reading is a
      difference, a reading plus a difference is a reading, and adding
      two readings is an error. A value stored where another unit of the
      same kind is wanted (feet into metres) is converted there, by the
      exact factor (and a reading's offset). An exact conversion is
      implicit; one that can round says how, after the value:
          variable d__metres_i range ? := distance__feet_i.round_toward_negative();
      or `.round_toward_positive()`, `.round_toward_zero()`,
      `.round_away_from_zero()`, or `.round_nearest_even()` (ties to
      even): -2.5 becomes -3, -2, -2, -3, or -2. `+`, `-`, and
      comparisons never convert, so store one side first. Division of
      whole numbers says how it rounds with the same five methods.

  MODULES: a program uses code from another file with a `use` line at
      the top:
          use local common::parsing { line_length__count_i, digit_value__count_i };
      Lane looks for the project root, the nearest folder at or above the
      program that holds a file named `lane.bakery` (it may be empty;
      create one if `use` asks for it), then reads
      `common/parsing.lane` (the module's body) and `common/parsing.liner`
      (its spec) from there. A path joins its names with `::`, as the
      bakery's program paths do; `.` is for fields (L0300). The spec lists what is public: constants
      with their values, and the signatures of functions and procedures
      with their proof lines (`-- requires`, `-- ensures`, `-- derives`),
      exactly as the body writes them, and the records, choices,
      outcomes, text types, and units they use, written as in a recipe,
      with the encodings of its choices (`encoding verdict exit_code {
      ... }`), which come with the choice to whoever imports it; no other
      file encodes that choice (L0280). Everything else in the body is
      private. A constant in
      the spec is shared: importers list it like a function
      (`use local common::parsing { TEXT_LIMIT__COUNT_I };`) and use it in
      sizes and ranges too, and so is a type or unit: list it too
      (`use lib geodesy::distance { great_circle__nautical_miles_q, nautical_miles };`)
      when a function you import names it. List every item
      you use, and nothing you don't (an unused import is an error). check,
      run, and build read every module, and build puts them all in one
      .exe. Errors name the file they are in. `use lib geodesy::distance`
      imports from a dependency the bakery pins (see BAKERY).
      `as` gives an item a new name in your file, its only name there:
          use local common::parsing { line_length__count_i as width__count_i };
      The new name keeps the unit after `__` and the case (a constant's
      capitals). A type may be renamed too, and then every name in your
      file whose unit is the type is written with the new name:
          use local common::parsing { text_span as span, parsed__text_span };
          constant FIRST__SPAN := parsed__span(line__text);
      Before your file is checked, each is mapped back to the type's own
      name, so the program has one type (L1384 for a new name that can't
      be used). A unit keeps its own name (L0260).
      A name may be qualified by its module, to show where it comes from:
          constant WIDTH__COUNT_I := parsing::width__count_i(line__text);
      The path is the end of a module path a `use` line imports
      (`parsing::` or `common::parsing::`, L1381, L1382), and the item is
      still listed on that line, by its name in your file (L1383). A hole
      takes no path: `{width__count_i}`.

  BAKERY: `lane.bakery` marks the project root and holds its settings,
      as blocks of `key: value` pairs, one per line, each with a comma:
          project flight_log {
              version: "1.4.0",
              lane: "0.0.1",
          }
      `lane` is the exact Lane version (another one warns, and a proven
      build refuses). `dependency geodesy {` pins a package by `version`
      and `sha256`; its files are copied into the project
      (`dependencies/geodesy/`, or its `directory`) by `lane fetch` from
      its `url`, and every build checks the hash, never the network. A
      second copy of a package under another name has `copy_of`; a build
      holds one version of each package. `target server {` names a
      `system`, `memory__mebibytes` (every array must fit), and
      `stack__kibibytes`; `--target server` picks it. `program
      tools::compare_routes {` names `tools/compare_routes.lane` and its
      `main` procedure (a folder may be named by digits, `program
      2026::day07 {`), and its other starts, `main_example: example,`
      and the tests `lane test` runs, `test_check: check__verdict,`, each
      run with `--main` and its short name (`lane explain L0895`).
      `limits {` sets `nesting`, `operators`, and `dimensions`;
      `lints {` the complexity thresholds; `format money {` a named
      format, which a hole names as `{x:money}` (`lane explain L0340`).
      `lane explain L0883` lists every key.

  TASKS: a program with tasks names its `clock` in its bakery block
      (`clock: release_microseconds,`, a reading from the recipes)
      instead of a `main`. Each task is a step: one procedure that takes
      the task's old state and gives the new one, called once per
      release. Each block names the program it belongs to (`program:
      idle_speed,`), so a project may hold several programs with tasks;
      `lane run`, `lane timing`, and `lane check` take the program whose
      file they are given. The bakery declares each `task` (`step`, `initial`,
      `every` or `on` a channel with a `separation`, `deadline`, and
      `budget`; a time is a named number, `every: 10__milliseconds_i,`),
      each `interrupt` (with a `vector`),
      and how they connect: `shared` values (one writer, the latest
      value) and `channel`s (a queue, one receiver). A step's
      connections are its parameters, named as the bakery names them:
      `latest(x_shared)` reads a value as it was at the job's release,
      `publish(x_shared, v);` is seen at the job's deadline,
      `send(c_channel, item);` delivers at once (a full channel drops its
      oldest, counted by `c_channel.dropped()`), `received(c_channel)`
      takes the oldest or gives null, and `release_time()` gives the
      time. Priorities come from deadlines; of two with one deadline,
      `above: other_task,` says which comes first. A `health` block declares
      the health step, released by each fault the runtime reports (a
      job stopped at its budget, a channel's first drop, an interrupt
      raised again while one waits): its step takes a `task_fault`,
      whose source names the task or channel by a member of the choice
      `task_part` the compiler makes from the bakery (`IDLE_CONTROL__TASK_PART`).
      A test program runs them: `program idle_speed_test {` with
      `tests: idle_speed,` and `main: idled,` in the bakery compiles
      its file with the program it tests, and its scenario, a
      procedure taking the connections it uses, drives the tasks in
      logical time: it publishes or sends at once to `outside`
      connections, `run_until(t);` runs every instant before `t`,
      `raise(OVERSPEED_SWITCH__TASK_PART);` raises an interrupt,
      `overrun(IDLE_CONTROL__TASK_PART);` stops the task's next job at
      its budget, `watch(c);` writes each value a connection takes,
      and `latest(x)` checks one (`lane run idle_speed_test.lane`);
      `lane timing prog.lane` gives each step's WCET and each task's
      response time; `lane build` refuses them until the kernel is
      built. See `lane explain L0854` to `L0859`, `L0863` to `L0865`,
      `L0873` to `L0876`, `L1270`, and `L1271`. A `link` block joins
      a connection of one program to the one of the same name in
      another (`from: ecus::brake::demand__percent_i_shared,`, `to:
      ecus::engine::demand__percent_i_shared,`, `latency:
      2__milliseconds_i,`), and a test program runs both with `with:
      ecus::brake,` (`lane explain L1360` to `L1363`).

  fetch [<folder>]
      Copies each dependency with a `url` (a folder, or a `file:` URL)
      into the project, and writes each dependency's SHA-256 hash into
      the bakery. Fetching over the network is not built yet (LN-661).

  header <package.lane> [--target <system>] [-o <file.h>]
      Writes the C header of the library `lane build <package.lane>
      --library` builds, alone (R54): the entry points and the types they
      take, as above.

  ir <file.lane> --main <procedure> [--target <target>] [-o <file.ir>] [--checks needed|all]
      Checks the program, then writes the Lane IR it is lowered to: the
      one list of instructions that `run` executes, `build` compiles,
      and `taste` measures. One line per instruction: `%n =` when it
      gives a value (later instructions name it `%n`), the operation and
      what it names (slots, and table entries such as `path#3`), its
      operands, the value's type, its template (operation/machine
      type), what became of each run-time check it carries (kept, or
      omitted with the proof), its span, and a note saying what its
      table entries hold. The text is complete: `run --ir` and
      `build --ir` read it back, and run and build it exactly as the
      source (stage 1's first target, LN-1129). It is read only as this
      command writes it.
      -o <file.ir>   write it to a file (PowerShell's `>` would write
                     UTF-16, which isn't read)
      --checks all   every run-time check kept, whatever the ranges
                     prove: the IR a compiler with no range prover
                     writes

  fpga <file.lane> [--top <function>] [-o <file.v>] [--vhdl] [--report] [--clock <rate>]
       [--part <part>] [--checks needed|all|none]
      Writes synthesizable Verilog-2005 for one pure function, straight
      from the Lane IR (direct FPGA synthesis, LN-890). Every value is
      held at the width its range gives (`range 0 .. 120` is 7 bits).
      A function with no loop is combinational; one with a loop is a
      state machine, one clock cycle a pass, with `start__flag`,
      `busy__flag` and `done__flag`. A run-time check the ranges can't
      prove sets `fault__flag`. A record is a port per field; an array
      parameter or result is a memory with an address, data and write
      port (its size from `-- requires x.capacity() == N;`, L1206).
      Floats, text, collections and procedures are refused (L1200 to
      L1203). With no `--top`, a program whose bakery block has tasks
      is one module: each task a process started by its release,
      shared values as registers seen at the publishing job's deadline,
      channels as FIFOs, and time as `tick__flag`, one clock cycle set
      each unit of the program's clock (L1209).
      -o <file.v>    write it to a file
      --vhdl         VHDL-2008 instead, a function or a task system; Lane's
                     names are extended identifiers, `\speed__metres_i\`
      --report       the cells and clock rate on each part, from Yosys and
                     nextpnr when installed (`pip install --user
                     yowasp-yosys yowasp-nextpnr-ice40 yowasp-nextpnr-ecp5`),
                     and the logic depth estimate; to standard error
      --clock <rate> a clock target, `50MHz` or `20ns`: a cycle deeper
                     than the estimate allows is split in two with
                     registers between (a design with no loop gains a
                     clock), a deep divider made serial, and a path
                     that still misses is named
      --part <part>  ice40-up5k (the default), ice40-hx8k, ecp5-25k or
                     ecp5-85k: what --clock estimates for and --report
                     builds (ice40-up5k and ecp5-25k without it)
      --checks none  refuse while the hardware keeps a check (L1205);
                     `all` keeps every check
      --ram-from <n> arrays of n elements or more are block RAM: one
                     read and one write a cycle, a read a cycle late
                     (64; 0 keeps every array in registers)
      --unroll <loop> unroll the loops of that context name, or `all`:
                     logic for every pass, no state (L1208)
      --divider serial  each division by a value not known when
                     compiling takes one cycle a bit of the dividend

  units <file.lane>
      Lists the units the program's recipes declare (readings with their
      offset), every place a value is converted to another unit (with
      the exact arithmetic, and whether it is exact or how it rounds),
      every conversion between fixed point and floats (each `to_float`,
      exact or rounded once to nearest even, and each `to_fixed` with
      its method and the destination's delta), and every place the
      program deliberately strips a unit with `to_count(...)`.

  floats <file.lane>
      Lists every float literal that isn't exact in binary, with the
      float it names, its exact decimal value: `0.1__count_f` (binary64) names
      0.1000000000000000055511151231257827021181583404541015625. Each is
      accepted, rounded once to nearest even at its width (binary32 in a
      unit whose recipe says `float 32`), and listed for review.

  ranges <file.lane>
      Lists every whole number's range: declared, or calculated for
      `range ?` (with the stores it came from), the storage width it
      implies, the ones that couldn't be calculated and why, and every
      run-time range check, kept or omitted because it is proved; then
      each callee's `-- requires` at each call and each `-- ensures`,
      shown by the ranges or not.

  proof <file.lane> --main <procedure> [-o <file.proof>] [--check <file.proof>]
      Writes the build's proof certificate (`<file>.proof`): the IR's
      fingerprint, each whole number's range, and each run-time check
      the build leaves out with the prover's reason; then checks it with
      a separate small checker that shares no analysis with the prover
      and says how many it re-verifies (an interim aid, LN-541).
      `--check` checks a certificate written before.

  flow <file.lane>
      Lists, for every function, which parameters its result is derived
      from, by data or by control (and each field's, for a result that
      is always a record literal). A `-- derives x from (a, b);` line
      after a signature is checked against it (L0914); a proven build
      needs one on every public routine of a module (L0916).

  taste <file.lane> --main <procedure> [--native [--object]]
        [--report text|json|none] [--output <file>] [--save <file.taste>]
        [--load <file.taste>]... [--gaps] [--checks]
  taste merge <a.taste> <b.taste>... [--save <file.taste>] [options]
      Taster: structural coverage, the evidence DO-178C asks for when
      testing safety-critical software. Runs the program exactly as
      `lane run` does (same output, same errors, same exit code) on the
      VM, counting what each line did, then reports:
        - statements: each one run at least once;
        - decisions: each condition that steers the program (a context's
          arms, `else if`, the `if` of `leave`, `restart` and `return`,
          and any flag worked out with `and`/`or`) seen both true and
          false; each branch of `on`; each for-each both entered and run
          out; every function called and every `return` used;
        - MC/DC: for a decision with several conditions, each condition
          shown to change the outcome on its own, by a pair of runs
          (masking, with `and`/`or` stopping early). For one not shown yet,
          it lists the condition values (T, F, - for not evaluated) that
          would show it, and the earlier vector they pair with.
      The report goes to the error stream (or `--output <file>`): each
      source file as written (modules too), with a count per line,
      ##### where a statement never ran, !! where something is missing,
      then a summary table (statement %, decision %, MC/DC %) and the
      checks the compiler inserted (index, overflow, range, ...): how
      often they ran and failed, for information. `--gaps` lists only the
      lines with something missing; `--checks` also lists each line's
      inserted checks; `--report json` is for tools.
      Coverage adds up over runs, the way requirements-based testing
      works: `--save run1.taste` keeps a run's counts, `--load` adds
      earlier ones (without `--main`, it only reports), and
      `taste merge a.taste b.taste` combines files. A .taste file is
      refused if the program has changed since. `--native` measures the
      same on the native executable (`lane build`'s, for this machine)
      instead of the VM: each probe is compiled into counting code, the
      executable runs beside the program and writes its counts as it
      ends, and they read back into the same .taste format, so VM and
      native runs merge. It takes decisions of at most 10 conditions
      (L1455). `--object` also counts both ways of every conditional
      jump in that executable (object-code branch coverage) and lists,
      by source line, each one never taken, or never fallen through,
      with the check or probe it belongs to; it covers the counting
      build, whose code differs from a plain `lane build`'s.
      On a test program, `--main <scenario>` runs the scenario as `lane
      run` does and also counts the coupling between its tasks: each
      connection written and then read by each reader, each task
      released, each channel sent with room and when full, and each
      `received` giving `null`; a zero is marked !! as a gap. The rules
      it measures are in language/docs/certification.md (sections 1
      and 7).

  explain <CODE>
      Full explanation of an error code, with how to fix it (`L0311`;
      `311` and `L311` work too).
  explain --list
      Every error code with its title.

  keywords [--json]
      Lists every keyword with its kind, marked current or planned, and
      where it is reserved (R93, K11): `source` words in all source, in
      any case, so `reading` or `of` can't be a name; `proof` words
      (`requires`, `invariant`, `from`, ...) only inside a proof line,
      and names elsewhere; `declarations` words (`ordered`) only in
      recipes and `.liner` specs; `bakery` words only in the bakery, where they
      name no block; `name-end` words (`channel`, `shared`) only as the
      last word of a connection's name. Planned ones are not reserved
      yet. Editor syntax colouring in editors/ is
      checked against this list.

  preheat
      Checks your installation and explains anything that is wrong.

  help
      This text.

RANGES OF WHOLE NUMBERS
  A whole number (a name ending in `_i`, or `_i_n` if it may be missing)
  says which values it can hold, after its name and any sizes:
      variable floor__count_i range -10_000__count_i .. 10_000__count_i := 0;
      variable grid__count_i[x: 10__count_i][y: 10__count_i] range 0 .. 9__count_i := { all := 0 };
      function lights__count_i(grid__flag[x:][y:]) range 0 .. 1_000_000__count_i {
      procedure visit(x__count_i range 0 .. 511__count_i) {
  Parameters, results, record fields, and file-level variables declare
  their range: they are where values cross from one part of a program to
  another. A local variable may write `range ?` instead, and the compiler
  calculates it from everything stored in it:
      variable total__count_i range ? := 0;
  That works when every store is bounded: a running total needs a loop
  whose number of passes is known (a for-each over an array,
  `if loop_x.restarts() < N`, or a counter `if i__count_i < LIMIT`
  stepped on every pass). A calculated range beyond 64 bits makes the
  local 128 bits, beyond 128 bits 256, and what is stored in it is
  worked out in that width (one beyond 256 bits is L0723). Otherwise Lane says which store is unbounded
  (L0723), and you declare the range. Constants need none. Until the
  prover exists, every store the compiler can't prove in range is checked
  while the program runs (L1020); one it can prove has no check at all.

  Long numbers group their digits with `_`, by threes (or by fours in
  hex and binary), so a missing digit shows: 1_000, 4_294_967_295,
  0.000_5, 0xFFFF_FFFF. A decimal of four digits or more must be grouped
  this way, three or fewer never are (999, 0.125); hex and binary group
  from five digits (0xFFFF, 0x1_FFFF) (L0107). Every number but 0
  carries its name, its unit and letter after `__` (L0311):
  `1__count_i`, `2.5__volts_q`, `0.5__count_f`. Bare hex and binary are
  bit patterns; a whole number may be written in binary or hex too, a
  raw code, named as any number is (LN-994):
      constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111__kilopascals_i;
  Division says how it rounds unless it is exact (L0717):
      variable share__count_i range ? := (total__count_i / PARTS__COUNT_I).round_toward_zero();

  A float (`_f`) is an IEEE 754 binary64 number (binary32 where its
  unit's recipe says `unit volts float 32;`), never NaN or infinite:
  a divisor of zero stops the program (L1002), and so does a result too
  large (L1009). Its literals show their fraction (`0.5__count_f`,
  `1.0__metres_f`); an exponent always shows its sign
  (`6.022e+23__count_f`, `1.0e-300__count_f`).
  It meets a whole number only through `to_float(n)` and a rounding
  method (`x__metres_f.round_nearest_even()`). `square_root(x)` is
  correctly rounded, in the root of x's unit (`square_metres` gives
  `metres`, L0320), and stops below zero (L1110). It is compared only with
  `compare` (L0881), whose three arms are each written once (L0880):
      start context_speed on compare(speed__knots_f, LIMIT__KNOTS_F) {
          above, overlap { ...; leave context_speed; }
          below { ...; leave context_speed; }
      } end context_speed;

  A fixed-point value (`_q`) is a whole number of steps of its delta,
  which every `_q` declaration states (L0303), decimal or binary:
      variable speed__metres_per_second_q range 0.0 .. 60.0__metres_per_second_q delta 0.001 := 0;
      constant GAIN__COUNT_Q delta 1/256 := 1.5__count_q;
  It is exact: `+`, `-`, and comparisons (`==` too) need one delta on
  both sides (L0306), and a value converts to another delta, or unit,
  only where it is stored, naming its rounding if it can round (L0715).
  A product is exact and rounds where it is stored; a quotient by a
  fixed-point value is computed at its destination's delta, rounded once:
      rate__metres_per_second_q := (d__metres_q / t__seconds_q).round_nearest_even();
  A named fixed-point number takes its delta from where it stands, but
  in a product or quotient it keeps its unit, with the delta its digits
  give, as a constant would (`2.5__volts_q` is volts at delta 0.1):
      p__watts_q := (2.5__volts_q * i__amperes_q).round_nearest_even();
  A whole number becomes fixed point by `to_fixed(n)`, and back by a
  rounding method, always written, even when nothing rounds (L0308).
  A fixed-point value becomes a float of its unit by `to_float(x)`,
  rounded once to nearest, and a float becomes fixed point by
  `to_fixed(y)` and the rounding, stored whole in a `_q` name, which
  gives the delta (L0715, L0261; the unit stays, L0262):
      model__volts_f := to_float(v__volts_q);
      v__volts_q := to_fixed(model__volts_f).round_nearest_even(); A hole shows the exact decimal: `12.50`.

NUMBERS HAVE NAMES
  Every number but `0` carries its name, the unit and letter of a
  value's name after `__`, so it can't silently change meaning when a
  name changes unit (L0311):
      constant LETTERS__COUNT_I := 26__count_i;
      variable d__metres_i range 0 .. 120__metres_i := 0;
      d__metres_i := d__metres_i + 5__metres_i;
      x__count_i[first + 2__count_i] := 1__count_i;
  The letter says the form: `5__metres_i` whole, `2.5__volts_q` fixed
  point, `0.5__count_f` a float (no `f`), `0xFFF__kilopascals_i` a raw
  code (L0312). A named number stands anywhere, an expression too; a
  constant is for a number that means something, `LETTERS__COUNT_I`.
  Written bare: `0`, a `delta`, a recipe's units and encodings, and bit
  patterns, which have no unit and are named by a constant
  (`LOW_BYTE__BITS32 := 0xFF`, L0851). Characters and text are not
  numbers, and are written anywhere.

  A constant takes its size from its value when that is known while
  compiling, so it needs no size of its own (L0852 says when it isn't):
      constant GREETING__TEXT := "hello";               // [5]
      constant HASH__TEXT := md5_hex__text(input__text); // [32]
  A constant in a block that holds a view takes the view's lengths,
  even those known only when the program runs (VIEWS below).

CAPITALS
  Names ignore case (`total__count_i` and `TOTAL__COUNT_I` are one name),
  but case shows what a name is: constants and choice members are UPPER
  (`LETTERS__COUNT_I`, `AND__GATE`), and everything else is lower case,
  types included (`record wheel_state {`, L0906), as a type is where it
  is a value's unit (`front__wheel_state`). Keywords ignore case too,
  and are written in lower case: `True` is `true`, with a warning
  (L1380).

  A context's name says whether it loops: every for-each, and any
  context a `restart` names, is `loop_` (`start loop_items for
  item__count_i in items__count_i {`), and any other `context_` (`start
  context_found on comma__count_i_n {`), so the start line shows whether
  the block can run again (L0307). A for-each that never restarts reads
  only its first item (L0918, a warning).

TWO RULES THAT SHAPE EVERY BLOCK
  Declarations come first. Each block (a function body, a context arm)
  lists its `constant` and `variable` declarations before any other
  statement, so its names are all at the top (L0627). An initializer can
  call functions, so a declaration carries its computation:
      variable input__text[20_000__count_i] := read_file("input_day01.txt");
  If a value needs earlier statements, declare it at the top with no
  value and assign it after them:
      variable high__count_i_n range ?;
      return null if DASH__INDEX_I_N is null;
      high__count_i_n := line__text[DASH__INDEX_I_N + 1__count_i .. last].parse_integer();
  Lane proves, along every path, that it is assigned before anything
  reads it (L0628): every arm assigns it, or the ones that don't leave
  or return. A constant always has its value. A whole array is refilled
  in the form it is declared in: `grid__count_i := { all := 0 };`, or a
  list with one item per line.
  Text escapes are \\ \" \n \t \r \a \b \e \f \v (L0103).

  Output is written exactly as given, and a hole shows a value in text:
      write_output("Flew {distance__kilometres_i} km\n");
  A hole holds one name or field path, never an expression (L0115). It
  shows a whole number in decimal, a fixed-point value's exact decimal,
  a character, text (its characters in use), or a character array (all
  of its characters); other kinds have no plain
  form (L0860). After a colon it names a format from the project's
  bakery, with its places, rounding, width and so on (L0340):
      write_output("Total: {total__cents_i:money}\n");
  A float always names a format, in a hole or written whole (L0860): its
  exact value can run to hundreds of digits, so the format says how it
  rounds. In `lane.bakery`:
      format two_places {
          places: 2,
          rounding: nearest_even,
      }
  and a hole `{x__metres_f:two_places}` shows 0.1f as 0.10.
  `{{` and `}}` write braces. There is no `print` (L0862).

  No hidden changes. A line changes only what it assigns: a change is
  always written `x := ...;`:
  `count__count_i := count__count_i + 1__count_i;`.
  There is no `++`, `--`, `+=`, or `-=` (L0111, L0110 give the
  assignment to write). Methods never change their receiver, so
  collections are updated by assignment too (L0809):
      todo__point_queue := todo__point_queue.add(next__point);
      next__point_n := todo__point_queue.first();
      todo__point_queue := todo__point_queue.without_first();
  It is a rule of the language that `x := x.method(...)`, with the same
  variable on both sides, updates `x` in place: no copy is made, so
  stack and timing follow from the source (LN-312).

  No operator precedence (R14). A chain may repeat one of `+ * and or
  xor`, and `+` and `-` mix freely, read left to right: `a + b - c`,
  and `a - b - c` is `(a - b) - c` (LN-1655). Every other mix takes
  parentheses, `(a * b) / c`, `a + (b * c)`, `(x > 0) and p` (L0301);
  `/` and comparisons never chain (L0302).

  A long text is written over several lines: adjacent literals are
  joined when compiling, one part per line (L0117), holes in any part:
      constant EXAMPLE__TEXT :=
              "line one\n"
              "line {count__count_i}\n";

  Every block ends with its name. A context ends `} end context_x;`
  (L0219), and so does every function and procedure, with its own
  name (LN-1653): a bare `}` is L0220, another name L0404:
      procedure solve(void) {
          write_output("done\n");
          return;
      } end solve;

TEXT
  Text has a capacity, in brackets, and the characters in use, every
  one of them data, trailing spaces too:
      variable line__text[80__count_i] := "";     // empty, room for 80
      line__text := "{line__text}{word__text} ";  // text grows by holes
  `.capacity()` is 80 and `.used()` the characters it holds now; `last`
  is the last character in use, and positions exist only up to it.
  `"ab" == "ab "` is false. Text too long for where it is stored is an
  error when compiling (L0620) or when it runs (L1011), never cut.
  `row__character[5__count_i]` is a plain array of characters, all of
  them data: a literal fills it only at its length (`"12345"`, L0244),
  and a hole makes text of it (`"{row__character}"`, L0247). A grid of
  characters is `keypad__character[row: 3__count_i][column: 3__count_i]`;
  an array of texts names a text type from a recipe (`type line is
  text[80__count_i];`, `lines__line[100__count_i]`).
  `.length` and `.size()` are now `.capacity()` and `.used()` (L0240,
  L0241).

VALUES THAT MAY BE MISSING
  A value that may be absent is "nullable", and its name says so with a
  final `_n`, always last, after the letter for a number
  (`comma__count_i_n`, `best__point_n`). On an array it marks the
  elements: `signals__count_i_n[729__count_i]`. `find`, `parse_integer`, and
  a map lookup give one. There is no default for a missing value: Lane
  makes you decide what absence means, where it happens (L0825).
  When absence means something, act on both cases:
      start context_found on comma__count_i_n {
          null {
              ...
              leave context_found;
          }
          not null {
              ...
              leave context_found;
          }
      } end context_found;
  When absence means the input is malformed or the work is done, guard
  it; after the guard the value is known present:
      leave loop_lines if COMMA__COUNT_I_N is null;
      return null if COMMA__COUNT_I_N is null;   (in a function)
  A guard that needs statements first is a context that always returns:
      start context_missing if COMMA__COUNT_I_N is null {
          print_malformed_line(line__count_i);
          return;
      } end context_missing;
  When a value is right for the missing case, store it there; after the
  context the value is present (Lane has no `??`):
      start context_default if best__count_i_n is null {
          best__count_i_n := 0;
          leave context_default;
      } end context_default;
  A map's lookup `m[k]` is checked in the same ways, and is present
  after `m.contains(k)` and inside `for k in m`.

RESULTS THAT MAY HAVE FAILED: OUTCOMES
  Absence is a nullable value; a failure is an outcome. An outcome,
  declared in a recipe, lists what can happen, and each member may carry
  one value:
      outcome parsed_line {
          WIRE__PARSED_LINE gives instruction__instruction,
          MALFORMED__PARSED_LINE,
      }
  A function builds one with `WIRE__PARSED_LINE(next__instruction)` or
  `MALFORMED__PARSED_LINE`, and the caller must handle every member with
  `on`. The value a member carries is readable only in that member's
  branch:
      start context_line on line__parsed_line {
          WIRE__PARSED_LINE {
              circuit := circuit.add(line__parsed_line.instruction__instruction);
              leave context_line;
          }
          MALFORMED__PARSED_LINE {
              ...
              leave context_line;
          }
      } end context_line;
  A member may carry a collection, its capacity in brackets, so a
  parsing function gives "these ranges, or malformed" (a collection is
  never null, so `_set_n` is no name):
      outcome parsed_ranges {
          RANGES__PARSED_RANGES gives ranges__ip_range_set[1_000__count_i],
          MALFORMED__PARSED_RANGES,
      }
  `RANGES__PARSED_RANGES(found__ip_range_set)` copies the set in, and
  the branch reads `parsed__parsed_ranges.ranges__ip_range_set`.
  An outcome can't be compared, written, tested with `is null`, or
  ignored: what happened is always handled.

POSITIONS: ANCHORED INDICES
  Every index, and every view's start, is written from an anchor, so
  there is no 0-or-1 question:
      x[first]            the first position
      x[first + i]        i positions after it (`first + y + 1__count_i`)
      x[last]             the last position; `x[last - 1__count_i]` too
      x[first + loop_walk.restarts()]    the pass number of a loop
      x[at__index_i + 1__count_i]   after a position in an `index` value
      line__text[first + DATE__COUNT_I .. first + DATE__COUNT_I + DATE_LENGTH__COUNT_I - 1__count_i]
                                         a view: that many elements
  After the anchor come counts, each after `+` or `-`, read left to
  right: `x[first + w - 1__count_i]`, also written `x[(first + w) -
  1__count_i]`. A count with another operator is in parentheses:
  `x[first + (y * WIDTH__COUNT_I)]`. Each
  dimension has its own anchor: `grid[x: first + i][y: first + j]`. A
  bare number or name, `x[0]` or `x[i]`, is an error (L0827) that says
  what to write; so is `x[loop_walk.restarts()]`, since a pass
  number is a count, not an anchor.
  `count` is how many and `index` is where (LN-1013): `find`,
  `find_last` and `index_of` give an `index`, and so are `first` and
  `last`. An index minus an index is a count, an index plus or minus a
  count is an index, and two indexes never add: `x[at__index_i]`, not
  `x[first + at__index_i]` (L0716). `at__index_i - first` is how far a
  position is from the start.

NAMED DIMENSIONS
  An array of two or more dimensions names each one, in a bracket of
  its own, so rows and columns can't be swapped (R56, LN-1656):
      variable grid__flag[x: 140__count_i][y: 140__count_i] := { all := false };
      grid__flag[x: first + 3__count_i][y: first + 5__count_i] := true;
      grid__flag.x.capacity()                  the length of dimension x
      function lit__count_i(grid__flag[x:][y:]) range 0 .. 19_600__count_i {
  An index names the dimensions it fixes or narrows, in any order, and
  every dimension it doesn't name is whole (LN-2600):
  `grid__flag[y: first + 5__count_i][x: first + 3__count_i]` is the
  element above, `grid__flag[x: first + 3__count_i]` a row and
  `grid__flag[y: first + 5__count_i]` a column. `all` is not written in
  an index (L0823); L0633 is a bracket without a name, L0634 an unknown
  dimension, L0635 a repeated one, and L0221 commas between dimensions,
  the form before LN-1656. An argument names the same dimensions as
  its parameter, in its order (L0637). A parameter is read-only; a copy to change takes its shape,
  its lengths and dimensions' names (LN-058):
      variable copy__flag[same as grid__flag] := grid__flag;
  in storage of the most the routine's `-- requires` states,
  `grid__flag.x.capacity() <= 140__count_i` and the same for y (L0869).
  A local of a fixed size takes such a copy only when `-- requires`
  states the length equal, `== 140__count_i` (L0877).
  An array of one dimension names none:
  `line__text[80__count_i]`. An array's size (`x[10__count_i]`) and a
  view's length are counts, not positions, and a map's key (`m["ab"]`)
  is a key. On text `last` is the last slot (as `.capacity()` is the
  capacity). Positions that `find` and `index_of` give are `index`
  values, their own anchor: `line__text[COMMA__INDEX_I + 1__count_i ..
  last]`. An index past either end is an error, never a wrap-around;
  its message counts from `first`: `first + 4 is past last (first +
  2)`, and `in dimension 2` in a grid (L1001). A position isn't
  printed, since where counting starts is hidden (L0867); print how
  far it is from `first`, a count: `{AT__COUNT_I}` after
  `constant AT__COUNT_I := at__index_i - first;`.

VIEWS: WINDOWS INTO ARRAYS
  A view is a window into an array, read and written in place. Each
  dimension it fixes or narrows is named, in any order: a position
  drops it, a range `start .. end` keeps it (both ends included, `..
  last` to the end), and a dimension not named is kept whole:
      line__text[first + 6__count_i .. first + 12__count_i]   7 characters from the 7th
      grid[y: first + i]              a row
      grid[y: first + 2__count_i .. first + 4__count_i]
                                              3 whole rows
      grid[y: first + 2__count_i .. first + 4__count_i][x: first + 4__count_i .. first + 8__count_i]
                                              a block of 3 rows of 5
      grid[x: first + j]              a column
  A view of `n` from `first + i` ends at `first + i + n -
  1__count_i`; an empty view ends one before it starts.
  A view is passed to a parameter with the same dimensions (`b[y:][x:]`
  for a block), looped over with `for` (row by row: each item is a row
  of the view), compared with `==`, copied into an array of its shape
  (`variable b__count_i[y: 3__count_i][x: 5__count_i] := grid[y: ...]
  [x: ...];`), and assigned to, which writes the array: `grid[y: first +
  2__count_i .. first + 4__count_i][x: first + 4__count_i .. first +
  8__count_i] := { all := 0 };`. A constant in a block
  may hold one, so a view used twice is written once (LN-1103):
      constant LINE__TEXT := input__text[first + at__count_i .. last];
  It has the view's shape and lengths, its start and length worked out
  and checked once, and its value is the view as it was declared: when
  the block writes the array later, it holds a copy (as large as the
  array); otherwise it reads the array in place and copies nothing
  (`lane ir` says which). A view is never stored in a variable, a field,
  or a file-level constant. Its bounds are checked when it is made
  (L1001), unless constants or ranges prove them (`lane ranges`).

ARRAY OPERATIONS
  The operators work on whole arrays and views, element by element,
  with a single value beside an array and nothing else spread:
      c__count_i := a__count_i + (b__count_i * TWO__COUNT_I);
      hot__flag := temperature__count_i > LIMIT__COUNT_I;
      grid__count_i := grid__count_i + other__count_i[row is x][col is y];
  The arrays have one shape: the same dimension names, in order, and
  lengths (L0922, L1011). `==` and `!=` still compare whole arrays. An
  operation stands on the right of `:=`, as an operand, or before a
  reduction (L0920):
      a.sum()   a.minimum()   a.maximum()   (null for an empty array)
      a.count_of(v)   a.all_of(v)   a.any_of(v)
  `a.each(f, extra...)` applies the function `f` to every element. A
  source may not view the target at another offset (L0923). A loop that
  is one of these is a warning with the replacement (L0927, L0928).

ARRAYS INDEXED BY A CHOICE
  A dimension may be a choice instead of a size, one element per member:
      constant RIGHT_OF__HEADING[heading] := {
          NORTH__HEADING := EAST__HEADING,
          EAST__HEADING := SOUTH__HEADING,
          SOUTH__HEADING := WEST__HEADING,
          WEST__HEADING := NORTH__HEADING,
      };
      variable registers__count_i[register] range ? := { all := 0 };
  The list names every member exactly once, or starts with `all := 0,`
  and names only the members that differ. Index it with a value of
  the choice: `RIGHT_OF__HEADING[facing__heading]`. A for-each visits
  the elements in member order.

WHERE YOUR PROGRAM RUNS: TARGETS
  A "target" is the kind of machine a program is built for. Programs
  have to be built differently for different machines because they
  differ in:
    - the processor's instruction set (x86-64 in most PCs, ARM in phones
      and most microcontrollers, ...),
    - whether there is an operating system at all (Windows and Linux
      provide files and a console; a microcontroller usually has neither),
    - the executable file format the system expects, and
    - how functions pass values to each other on that machine.
  Lane includes every target in this one tool, so there is nothing else
  to install.

  Today (stage 0) Lane runs programs on its built-in virtual machine, on
  this computer, and `lane build` makes executables for "this Windows
  PC" and for "a Linux PC or server" (both x86-64). Microcontrollers come
  next. `lane preheat` shows which work on this machine.

EXIT STATUS
  0 success; 64 the command line is wrong; 65 the program has compile
  errors; 66 a source file can't be read; 70 a run-time check failed
  (`lane run`, and a program built with `lane build`); 73
  an output file can't be written; 101 an internal error in `lane`.
  Otherwise, the status the program itself set (R122).

LEARN MORE
  - The design notes describe every rule and why it exists:
    language/docs/design-notes.md
  - Example programs: language/examples/, and the showcase programs at
    https://github.com/fdrury/lane-examples
"#;

/// The program `lane preheat` runs on the virtual machine: it writes 42.
const PREHEAT_PROGRAM: &str = "constant SIX__COUNT_I := 6__count_i;\nconstant SEVEN__COUNT_I := 7__count_i;\nprocedure preheat(void) {\n    constant ANSWER__COUNT_I := SIX__COUNT_I * SEVEN__COUNT_I;\n    write_output(\"{ANSWER__COUNT_I}\\n\");\n    return;\n} end preheat;\n";

/// Run the installation checks, explaining each result.
pub fn preheat() -> ExitCode {
    println!("Preheating Lane: checking that everything is ready.\n");
    let mut problems = 0;

    // 1. This program, and whether it can be run as `lane` from anywhere.
    let exe = std::env::current_exe().ok();
    match &exe {
        Some(p) => ok(&format!("Lane is running from {}", p.display())),
        None => {
            problems += 1;
            bad(
                "Couldn't tell where Lane is installed.",
                "This is unusual. Reinstalling Lane usually fixes it.",
            )
        }
    }
    let on_path = exe
        .as_ref()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .map(|dir| path_contains(&dir))
        .unwrap_or(false);
    if on_path {
        ok("`lane` is on your PATH, so you can run it from any folder.");
    } else {
        problems += 1;
        bad(
            "`lane` is not on your PATH.",
            "PATH is the list of folders your terminal searches for commands. \
             Without Lane's folder on it, you have to type the full path to lane \
             every time. Add the folder shown above to PATH (on Windows: Settings > \
             System > About > Advanced system settings > Environment Variables), \
             then open a new terminal.",
        );
    }

    // 2. Writing files (programs and build outputs need it).
    let probe = std::env::temp_dir().join("lane-preheat-probe.txt");
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            ok("Lane can write files (needed to build programs).");
        }
        Err(e) => {
            problems += 1;
            bad(
                &format!("Lane can't write to the temporary folder: {e}"),
                "Check that your temporary folder exists and that you have permission \
                 to write to it.",
            );
        }
    }

    // 3. The virtual machine.
    let mut out = Vec::new();
    match crate::run_source(PREHEAT_PROGRAM, "preheat", PathBuf::from("."), &mut out) {
        Ok(_) if out == b"42\n" => {
            ok("The Lane virtual machine runs programs (this is how `lane run` works).")
        }
        result => {
            problems += 1;
            // What went wrong, so a report can say (LN-1467).
            let codes: Vec<&str> = match &result {
                Ok(_) => Vec::new(),
                Err(diags) => diags.iter().map(|d| d.code).collect(),
            };
            bad(
                &format!(
                    "The Lane virtual machine didn't run a test program correctly: it wrote {:?}{}.",
                    String::from_utf8_lossy(&out),
                    if codes.is_empty() {
                        String::new()
                    } else {
                        format!(" and reported {}", codes.join(", "))
                    }
                ),
                "Please report this, including the output of `lane preheat`.",
            );
        }
    }

    // 4. Native executables for this machine.
    if cfg!(all(windows, target_arch = "x86_64")) {
        let path = std::env::temp_dir().join("lane-preheat-native.exe");
        let result = std::fs::write(&path, crate::native::selftest_exe())
            .ok()
            .and_then(|()| std::process::Command::new(&path).output().ok());
        let _ = std::fs::remove_file(&path);
        match result {
            Some(o) if o.status.success() => ok(
                "Native target \"this Windows PC\" (x86-64): Lane can build and run a \
                 real .exe on this machine (`lane build`).",
            ),
            _ => {
                problems += 1;
                bad(
                    "Lane couldn't run a native test program on this PC.",
                    "Security software sometimes blocks new executables in the \
                     temporary folder. Try allowing it, or report the problem.",
                );
            }
        }
    } else {
        note(
            "Native executables aren't available for this machine yet; programs run on \
             the Lane virtual machine instead, with identical results.",
        );
    }

    println!();
    if problems == 0 {
        println!("The oven is hot: everything is ready. Try `lane help` to get started.");
        ExitCode::SUCCESS
    } else {
        println!("{problems} problem(s) found. Each one above says how to fix it.");
        ExitCode::from(1)
    }
}

fn ok(msg: &str) {
    println!("  [ok]  {msg}");
}

fn note(msg: &str) {
    println!("  [--]  {msg}");
}

fn bad(msg: &str, fix: &str) {
    println!("  [!!]  {msg}\n        How to fix: {fix}");
}

fn path_contains(dir: &Path) -> bool {
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    let want = normalize(dir);
    std::env::split_paths(&path).any(|p| normalize(&p) == want)
}

fn normalize(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let s = s.trim_end_matches('/').to_string();
    if cfg!(windows) {
        s.to_ascii_lowercase()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    /// `lane preheat`'s own program checks and runs (LN-1467).
    #[test]
    fn the_preheat_program_runs() {
        let mut out = Vec::new();
        let result = crate::run_source(
            super::PREHEAT_PROGRAM,
            "preheat",
            std::path::PathBuf::from("."),
            &mut out,
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(out, b"42\n");
    }
}
