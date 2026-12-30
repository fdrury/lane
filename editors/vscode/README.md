# Lane for Visual Studio Code

Colouring for Lane's `.lane`, `.recipe` and `.liner` files, the unit part
of each name dimmed, TODO marked in comments, a context's body, jump and
end written for you, continued lines indented as R117 says, names offered
in a text's holes, `lane check` on save, and a debugger. Install it as
`editors/README.md` says (copy this folder; nothing to build). This is
version 0.5.1.

## Colours

One scheme for every name (LN-1518). A name's **description** takes the
colour of what the name is, its underscores too; its **unit part**, from
`__` to the end, takes the unit's colour, the `__`, the `_` before the
letter, the letter and a nullable `_n` included:

| Name | Description colour | Unit part, in the unit colour |
|------|--------------------|-------------------------------|
| `max_seen__count_i` | a value | `__count_i` |
| `MAX__COUNT_I`, `OK__COLOURS_STATUS` | a constant or a choice member | `__COUNT_I`, `__COLOURS_STATUS` |
| `digit_value__count_i(c)`, `write_output(t)` | a routine | `__count_i` |
| `5__metres_i`, `2.5__volts_q` | a number | `__metres_i`, `__volts_q` |
| `best__count_i_n` | a value | `__count_i_n` |
| `loop_walk`, `context_kind` | a context, prefix and all | none |
| `record wheel_state {`, `unit metres;` | where a type or unit is declared, in the unit colour | none |

A name is coloured as soon as its `__` is typed: `speed__` and `5__`
already show their unit part, and a named number being typed (`5__count`)
is not marked wrong; what is missing is left to `lane check` (LN-1666).

Names in a string's holes (`"{here__point.x__count_i}"`) are coloured the
same way, and the hole's braces in the keyword blue, as TypeScript's
`${}` are. Nothing valid is red: red is left for what the compiler refuses
and the grammar can see (`x++`, a lone `=`, `12ab`, `"\q"`).

Keywords are never in a scope a theme colours red. Dark 2026 and Light
2026, VS Code's default themes, colour `storage.type` and bare `keyword`
in a red close to their error colour, so `procedure`, `constant` and
`first` looked like errors (LN-1664). Declarations are
`storage.modifier.declaration.lane` (blue in Dark 2026, Light 2026, Dark+
and Light+), control and proof-line words `keyword.control.lane` and
`keyword.control.contract.lane` (purple), and the anchors `all`, `first`
and `last` `constant.language.anchor.lane` (blue, as `true`). Context
names are `support.class.component.context.lane`, the scope of a JSX
component's name: green in Dark 2026 and Light 2026, and in Dark+ and
Light+ the colour of types and unit parts, as those two themes have no
colour left that Lane does not already use (`entity.name.tag`, which they
were, is Light+'s dark red for HTML tags, LN-1680). `test/colours.js`
checks all this: no code red and context names never plain, in all four.

Only `()` and `[]` take VS Code's bracket-pair colours; a context's braces
carry its name instead (LN-1671).

Each piece of the unit part has its own scope under
`entity.name.type.unit` (`.separator`, `.representation`), which every
theme colours like the unit unless told otherwise; a nullable `n` is
`storage.modifier.nullable.lane`, a colour of its own and never red
(LN-1561). To change one, for example to make the `n` bold, add to your
settings:

```json
"editor.tokenColorCustomizations": {
  "textMateRules": [
    { "scope": "storage.modifier.nullable.lane", "settings": { "fontStyle": "bold" } }
  ]
}
```

## Editing

- **A context's body, jump and end.** Typing the `{` that opens a
  context writes its body line, the jump its prefix implies as the
  body's last line, and its end, and puts the cursor on the body line
  (LN-1529, LN-1658):

  ```
  start loop_top_right if row__count_i > 0 {
      |
      restart loop_top_right;
  } end loop_top_right;
  ```

  A `context_` gets `leave context_x;`, a for-each (`start loop_x for
  ...`) and an `on` (whose body is its arms) get none. So a loop is never
  marked as wrongly named (L0307) while it is being written (LN-1665).
  One Ctrl+Z takes it all away.
- **Continued lines (R117).** Enter in a statement that isn't finished
  indents the new line two levels from the statement's first line, and
  later lines of the statement stay there; after its `;` the next line
  goes back to the statement's level, and after its `{` one level in
  from its first line (LN-1667). A list's items in braces, comments and
  proof lines keep their indentation.
- **Comments.** Enter inside a `//` comment, with text after the cursor,
  starts the next line with `// `, as in C++, Rust and Go; in a `///`
  comment it always does, until a `///` line is left empty (LN-1668).
  `TODO`, `FIXME` and `XXX` in a comment show in the colour
  `lane.todoForeground`, bold, with a mark beside the scroll bar
  (LN-1669); change the colour with `workbench.colorCustomizations`.
- **Holes.** Inside a hole (`"{|}"`), VS Code suggests the names
  declared above it in its routine (variables, constants, a for-each's
  items), the routine's parameters, and the file's constants and
  functions, nearest first; after a `.` it suggests its words, for a
  field (LN-1673). A `{` typed just before a text's closing quote gets
  its `}` (LN-1670).
- **Line ends.** For Lane files the extension turns on
  `files.trimTrailingWhitespace` and `files.insertFinalNewline`, so a
  saved line ends at its last visible character and a blank line is
  empty (R117, LN-1674), and `editor.formatOnType` (for continued
  lines), with four spaces for an indent. Each can be turned back off in
  your settings under `[lane]`.

## Settings

| Setting | Default | What it does |
|---------|---------|--------------|
| `lane.units.dim` | `true` | Shows the unit part of every name and named number, from `__` to its end, dimmed (LN-1535): `distance__metres_i` reads as `distance` with a faint `__metres_i`. It follows your edits; a file over a million characters is done around what is on screen. (A smaller font was tried and dropped: VS Code can't size part of a line without misplacing the cursor, LN-1537.) |
| `lane.units.opacity` | `0.6` | How strongly `lane.units.dim` dims: 1 is not at all, 0.2 the faintest. |
| `lane.todo.highlight` | `true` | Shows `TODO`, `FIXME` and `XXX` in comments in the colour `lane.todoForeground` (LN-1669). |
| `lane.contexts.addEnd` | `true` | When you type the `{` that opens a context, at the end of a `start context_x ...` or `start loop_x ...` line (or the last line of its condition), adds the body line and the end line, `} end loop_x;` under the `start`, with the cursor on the body line. Nothing is added if a `} end loop_x` is already there, for undo and redo, or for any other `{`. Undo once to take it away. (LN-1529) |
| `lane.contexts.addJump` | `true` | With `lane.contexts.addEnd`, also writes the jump the prefix implies as the body's last line: `restart loop_x;` for `start loop_x if ...` or `start loop_x`, `leave context_x;` for a `context_`, nothing for a for-each or an `on` (LN-1658). |
| `lane.indent.continuation` | `true` | Indents a continued line two levels on Enter (R117, LN-1667). It needs `editor.formatOnType`, which the extension turns on for Lane. |
| `lane.check.onSave` | `true` | Runs `lane check --format json` on a `.lane` file when it is opened or saved, and lists what it reports in the Problems panel and as squiggles: errors as errors (red), warnings as warnings (yellow), never a warning in red (LN-1518). Each shows its code (`L0918`) and the compiler's help. If the program can't be loaded (no bakery, a missing recipe), the reason is shown on the file's first line. |
| `lane.path` | `"lane"` | The `lane` program `lane.check.onSave` and the debugger run: `lane` on your PATH, or its full path, for example `C:\lane\language\stage0\target\release\lane.exe`. `${workspaceFolder}` stands for the file's workspace folder. If it can't be run, VS Code says so once and stops checking until you change this setting. |

## Debugging

Open a `.lane` file and press F5: the extension starts `lane debug
--dap` (the `lane` program `lane.path` names), which checks the program
as `lane run` does and runs it on the Lane VM, stopping where you ask
(LN-1584). With no `launch.json` it debugs the open file from its
bakery's `main`; to name another main procedure, arguments, or a file
for standard input, or the options `lane run` takes, add a
`launch.json` (Run > Add Configuration..., then "Lane"):

```json
{
  "type": "lane",
  "request": "launch",
  "name": "Day 4",
  "program": "${workspaceFolder}/2015/day04.lane",
  "main": "solve",
  "args": [],
  "input": "input_day04.txt",
  "stopOnEntry": false
}
```

| Field | What it says |
|-------|--------------|
| `program` | The `.lane` file, loaded as `lane run` loads it: its project, bakery and modules too. |
| `main` | The main procedure, as `lane run --main` names it (a procedure, or a start the bakery names); for a test program, the scenario. Without it, the bakery's `main`. |
| `args` | The program's arguments, as after `--` on `lane run`'s command line. |
| `input` | A file whose bytes are the program's standard input, from the program's folder if the path is relative. Without it, standard input is empty. |
| `stopOnEntry` | Stop at the main procedure's first statement. |
| `target` | The target to check the program for, as `lane run --target` names it: a bakery `target` block (its memory limit), or a system. Without it, the bakery's first target for this system (LN-1595). |
| `keepChecks` | `true` keeps every run-time check, even one the compiler proved can't fail, as `lane run --keep-checks` does. |
| `auditChecks` | `true` evaluates every check the compiler left out as proved, as `lane run --audit-checks` does: one that fails is a bug in `lane` (L1090). |
| `stepBackMemory` | The memory, in MiB, stepping back may keep (256 without it, LN-1603): see below. |

What you get:

- Breakpoints on a line. On a later line of a statement written over
  several (a record's field, a list's item), the breakpoint moves up to
  where the statement starts. Any other line with no statement of its
  own (a blank line, a comment, a loop's end) moves down to the next
  line of its routine that has one, so in a loop it stops each time
  round. A line outside every routine is refused, and the breakpoint is
  shown hollow (LN-1596).
- Stepping a statement at a time: over (F10), into a call (F11), out of
  the routine (Shift+F11), continue (F5) and pause.
- The call stack, each routine at the line it is on.
- Every local whose name means something where the program is (its
  parameters, and each local declared above it in a block it is still
  in; a for-each's item only inside its loop) and every module value,
  under its name as written, so its unit comes with it (`distance__metres_i = 150`), with
  its type (`whole range 0 .. 1000`). A fixed-point value shows its real
  value (`2.35`, type `fixed point, delta 0.05`), a choice its member,
  text in quotes; an outcome its member, with its payloads as a call
  gives them (`DATA__READ_RESULT({...}, 5)`, type `outcome read_result`),
  opening into that member's payloads only, as an `on` arm reads them
  (LN-1600); a record opens field by field, an array element by
  element (`[first]`, `[first + 1]`, ...), a queue, set or map item by
  item. A variable declared with no value shows `not assigned yet`
  until it is assigned (LN-1592).
- Hovering over a name shows its value; over a part of a path, the
  whole path up to it (LN-1727): `level__metres_q` in
  `sample__probe.level__metres_q` shows the probe's level, the `]` of
  `counts__count_i[first + 2__count_i]` that element, and a name in a
  hole of a text literal its value too. The Debug Console and the Watch
  view take any Lane expression (LN-1591): `distance__metres_i +
  1__metres_i`, `counts__count_i[last]`, `name__text.used()`,
  `to_float(distance__metres_i)`, `half__count_i(n__count_i)`. It is
  checked as if it were written in the routine just before the
  statement the frame is at, so it sees the names there with their
  declared types, and Lane's rules hold (in a routine of a module the
  program imports, the module's names, its private ones too, LN-1720): an expression Lane would
  refuse (units that don't agree, a number without its unit, two kinds
  of operator without parentheses) is refused with the checker's code
  and message. It may call the program's functions, which change
  nothing; it runs on a copy of the program's values, so a check that
  fails in it fails only the evaluation, and the program stays where it
  was. A procedure, or a built-in that reads or writes outside the
  program, is refused (L0622), and an evaluation stops after 1,000,000
  statements. Hovering over a selected expression shows its value too,
  if it calls none of the program's routines. A record, an array or a
  collection opens as it does under Variables. The modules, recipes and
  bakery are read as they were at the launch, so a file edited since
  doesn't change what an expression means (LN-1722). The first
  expression after the launch checks the whole program; later ones in
  the program's own file check only that file again, and the modules
  only when the frame is in one (LN-1721).
- Copy Value (in Variables, Watch or the Debug Console) copies the whole
  value: every item of an array or a collection, up to 100,000 in all,
  where the views show the first 8 (LN-1726).
- A run-time check that fails stops the program where it failed, with
  the check's code and message as `lane run` writes them, and every
  frame still there to look at. Continuing ends the program with exit
  code 70, as `lane run` would.
- The program's output in the Debug Console, standard error in red.
- Stepping backwards (LN-1585), with four buttons on the debug toolbar:
  - **Step Back** goes to the statement before this one in the same
    routine, over a call as Step Over (F10) goes forward over one, or
    out to the statement that called this routine if this is its first
    (LN-1602).
  - **Step Back Into**, the Lane extension's own button beside it (an
    arrow going left into a bracket; also "Lane: Step Back Into" in the
    Command Palette while a Lane program is stopped), goes to the
    statement that ran just before, wherever it is, so into a call that
    has just returned, at its last statement (LN-1620). From the line
    after `far__metres_i := twice__metres_i(distance__metres_i);`, Step
    Back goes to that line, before the call; Step Back Into goes to
    `twice__metres_i`'s `return`, with its result made. It is Step Into
    run backwards, as gdb's `reverse-step` is to `reverse-next`.
  - **Step Back Out**, the extension's button after Step Back Into (an
    arrow going out of a bracket; also "Lane: Step Back Out" in the
    Command Palette), goes back to the statement that called the routine
    the program is in, before it ran (LN-1642): Step Out run backwards,
    as gdb's `reverse-finish` is. In the main procedure, which nothing
    called, it is refused and says so, as `reverse-finish` is in the
    outermost frame.
  - **Reverse Continue** goes to the last place before this one where a
    breakpoint stops (the breakpoints set now), or to the program's
    start if there is none.

  All four work from a failed check, to see how a value got out of its
  range: Step Back and Step Back Into go first to the start of the
  statement that failed, Step Back Out to the statement that called the
  routine it failed in. At the program's start they stay there and say
  so. Going on forward after going back replays the same run: output
  already shown isn't shown again, a file is written once, and standard
  input and files are read once, their bytes recorded the first time. The debugger keeps a copy of the program's
  state every 10,000 statements or so, and goes back by replaying from
  the copy before; the copies and the recorded input are kept within
  about 256 MiB (`stepBackMemory` in the launch changes it; the size is
  an estimate, from the values the copies hold), and past that it keeps
  fewer copies, so going back replays further.

### A program with tasks

A program with tasks has no main of its own, so you debug its test
program (LN-1265), which runs a scenario as `lane run` does (LN-1590):
open `idle_speed_test.lane` and press F5, or name another scenario in
`main` (`"main": "faulted"`). Debugging the program with tasks itself
is refused, and the message names its test program.

- **A thread per task.** The Call Stack shows the scenario as the
  first thread and each task after it, by the name the bakery gives it
  (`speed_input`, `idle_control`, `overspeed_switch`, the health step's
  `monitor`). A breakpoint in a step stops on its task's thread. A
  job's frames are on its task's thread, and the scenario's below them
  on the scenario's thread, at the `run_until` that runs the job. A task
  with no job running shows one line, `no job running: next released
  at 20000`, and clicking it shows a Task scope with its state (as its
  next job will get it), its last release and its priority.
- **A stop holds logical time.** Nothing runs while the program is
  stopped, and going on runs the jobs in the same order and at the same
  times as `lane run`, so the output is the same, stopped or not. Each
  stop says when and where, `Paused on breakpoint, at 10000
  microseconds, in `idle_control`'s job`, and every frame has a
  Logical time scope: the time (`now__release_microseconds_i`), whose
  job is running, each task's next release (opening into its state),
  each shared value as a job released now reads it, with what is
  published and not seen yet (`22; 38 seen at 20000`), and each
  channel's items, each with its item's type as a local of it shows
  (`shared value of whole range 0 .. 9000`, `channel of record
  fault_report, capacity 4, 0 dropped`, LN-1742). A step's connection
  parameter under Locals shows the connection the same way, not the
  number the system passes it by (LN-1751).
- **Stepping.** Step Over and Step Into stay in the job. Step Over at a
  job's last statement goes where logical time goes next: the next
  job's first statement, at this instant or a later one, whichever task
  it belongs to, or the scenario's statement after its `run_until` if no
  job runs before then. Step Out of a job goes back to the scenario,
  after its `run_until`, running the jobs left before that time. In the
  scenario, Step Over a `run_until` runs the jobs up to its time, and
  Step Into goes to the first of them. A step on a thread other than
  the one stopped steps that thread: on the scenario's, to its next
  statement; on a task's with no job running, to that task's next job
  (Step Out there is refused).
- **Stepping back** works across jobs: Step Back at a job's first
  statement goes to the statement before it in logical time (the job
  before, or the scenario's `run_until`), Step Back Out of a job goes
  to the `run_until` that ran it, and Reverse Continue finds a
  breakpoint in any earlier job. Going back to an earlier job starts
  the run again and replays it silently to there, so in a long
  scenario it takes as long as running to that point (LN-1741).
- Hover, the Watch view and the Debug Console work in a job's frames
  as in any other, though the steps are in the program's file and not
  the test program's: an expression is checked where the job is
  stopped.

### Other debuggers and editors

This extension debugs a program on the Lane VM; an executable `lane
build --debug-info` made is debugged with the debuggers already there, reading the debug
information written beside it (LN-1586, LN-1587): gdb and LLDB on
Windows so far (LLDB reads the PDB too, with the gaps the compiler's
`native/README.md` lists); Linux, Visual Studio and WinDbg are not
checked yet (LN-1614, LN-1629).

`lane debug --dap` is not tied to VS Code: it speaks the Debug Adapter
Protocol on standard input and output, so Neovim (nvim-dap), Emacs
(dape or dap-mode), Helix and Zed can use it through their DAP clients,
with an adapter whose command is `lane debug --dap` and a launch request
with the fields above. Step Back Into and Step Back Out are requests of
Lane's own, which DAP doesn't have: a client sends `stepBackInto` or
`stepBackOut` with the stopped thread's `threadId`, as it sends `stepBack`, and gets
the same answer and a `stopped` event, after a `continued` event, since a
client can't know that a request of Lane's own sets the program going.

## Trying the text helpers

`lane-text.js` holds the parts that need no editor (finding unit parts
and TODOs, deciding whether a `{` opens a context whose end is missing
and which jump it takes, the indentation Enter gives, whether the cursor
is in a hole and the names it can use, reading `lane check`'s JSON,
filling in the launch F5 gives with no `launch.json`, choosing the
session and thread Step Back Into and Step Back Out go to).
`test/extension.test.js`
runs `extension.js` against a stand-in for VS Code's API and types a
context's `{`, presses Enter, and asks for a hole's names. Try both with
Node (or `npm test` in this folder):

```
node editors/vscode/test/lane-text.test.js
node editors/vscode/test/extension.test.js
```

`test/colours.js` colours every `.lane`, `.recipe` and `.liner` file in
the repository with VS Code's own TextMate engine and its default themes
(Dark 2026, Light 2026, Dark+, Light+), lists each scope's colour in each
(`--table`), and fails if any code is red (LN-1518, LN-1664). It runs on
the Electron inside a VS Code install, so nothing is installed:

```
ELECTRON_RUN_AS_NODE=1 "%LOCALAPPDATA%/Programs/Microsoft VS Code/Code.exe" editors/vscode/test/colours.js --table
```
