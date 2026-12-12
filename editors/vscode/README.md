# Lane for Visual Studio Code

Colouring for Lane's `.lane`, `.recipe` and `.liner` files, the unit part
of each name dimmed, a context's end line added for you, `lane check` on
save, and a debugger. Install it as `editors/README.md` says (copy this
folder; nothing to build).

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

Names in a string's holes (`"{here__point.x__count_i}"`) are coloured the
same way. Nothing valid is red: red is left for what the compiler refuses
and the grammar can see (`x++`, a lone `=`, `12ab`, `"\q"`).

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

## Settings

| Setting | Default | What it does |
|---------|---------|--------------|
| `lane.units.dim` | `true` | Shows the unit part of every name and named number, from `__` to its end, dimmed (LN-1535): `distance__metres_i` reads as `distance` with a faint `__metres_i`. It follows your edits; a file over a million characters is done around what is on screen. (A smaller font was tried and dropped: VS Code can't size part of a line without misplacing the cursor, LN-1537.) |
| `lane.units.opacity` | `0.6` | How strongly `lane.units.dim` dims: 1 is not at all, 0.2 the faintest. |
| `lane.contexts.addEnd` | `true` | When you type the `{` that opens a context, at the end of a `start context_x ...` or `start loop_x ...` line (or the last line of its condition), adds the end line: `{` becomes `{} end loop_x`, and Enter puts `} end loop_x` on its own line under the `start`. Nothing is added if a `} end loop_x` is already there, for undo and redo, or for any other `{`. Undo once to take the end away. (LN-1529) |
| `lane.check.onSave` | `true` | Runs `lane check --format json` on a `.lane` file when it is opened or saved, and lists what it reports in the Problems panel and as squiggles: errors as errors (red), warnings as warnings (yellow), never a warning in red (LN-1518). Each shows its code (`L0918`) and the compiler's help. If the program can't be loaded (no bakery, a missing recipe), the reason is shown on the file's first line. |
| `lane.path` | `"lane"` | The `lane` program `lane.check.onSave` and the debugger run: `lane` on your PATH, or its full path, for example `C:\lane\language\stage0\target\release\lane.exe`. `${workspaceFolder}` stands for the file's workspace folder. If it can't be run, VS Code says so once and stops checking until you change this setting. |

## Debugging

Open a `.lane` file and press F5: the extension starts `lane debug
--dap` (the `lane` program `lane.path` names), which checks the program
as `lane run` does and runs it on the Lane VM, stopping where you ask
(LN-1584). With no `launch.json` it debugs the open file from its
bakery's `main`; to name another main procedure, arguments, or a file
for standard input, add a `launch.json` (Run > Add Configuration...,
then "Lane"):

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
| `main` | The main procedure, as `lane run --main` names it (a procedure, or a start the bakery names). Without it, the bakery's `main`. |
| `args` | The program's arguments, as after `--` on `lane run`'s command line. |
| `input` | A file whose bytes are the program's standard input, from the program's folder if the path is relative. Without it, standard input is empty. |
| `stopOnEntry` | Stop at the main procedure's first statement. |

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
  text in quotes; a record opens field by field, an array element by
  element (`[first]`, `[first + 1]`, ...), a queue, set or map item by
  item. Hovering over a name shows its value, and so does typing a name,
  or a path into one (`probe__probe.level__metres_q`,
  `counts__count_i[first + 2]`), in the Debug Console. A variable
  declared with no value shows `not assigned yet` until it is assigned
  (LN-1592).
- A run-time check that fails stops the program where it failed, with
  the check's code and message as `lane run` writes them, and every
  frame still there to look at. Continuing ends the program with exit
  code 70, as `lane run` would.
- The program's output in the Debug Console, standard error in red.
- Stepping backwards (LN-1585), with three buttons on the debug toolbar:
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
  - **Reverse Continue** goes to the last place before this one where a
    breakpoint stops (the breakpoints set now), or to the program's
    start if there is none.

  All three work from a failed check, to see how a value got out of its
  range: Step Back and Step Back Into go first to the start of the
  statement that failed. At the program's start they stay there and say
  so. Going on forward after going back replays the same run: output
  already shown isn't shown again, a file is written once, and standard
  input and files are read once, their bytes recorded the first time. The debugger keeps a copy of the program's
  state every 10,000 statements or so, and goes back by replaying from
  the copy before; the copies and the recorded input are kept within
  about 256 MiB, and past that it keeps fewer copies, so going back
  replays further.

Not yet: a program with tasks (LN-1590). This extension debugs a
program on the Lane VM; an executable `lane build --debug-info` made is
debugged with the debuggers already there, reading the debug
information written beside it (LN-1586, LN-1587): gdb on Windows so
far; LLDB, Linux and the debuggers that read a PDB are not checked yet
(LN-1613, LN-1614, LN-1629).

`lane debug --dap` is not tied to VS Code: it speaks the Debug Adapter
Protocol on standard input and output, so Neovim (nvim-dap), Emacs
(dape or dap-mode), Helix and Zed can use it through their DAP clients,
with an adapter whose command is `lane debug --dap` and a launch request
with the fields above. Step Back Into is a request of Lane's own, which
DAP doesn't have: a client sends `stepBackInto` with `{ "threadId": 1 }`,
as it sends `stepBack`, and gets the same answer and a `stopped` event,
after a `continued` event, since a client can't know that a request of
Lane's own sets the program going.

## Trying the text helpers

`lane-text.js` holds the parts that need no editor (finding unit parts,
deciding whether a `{` opens a context whose end is missing, reading
`lane check`'s JSON, filling in the launch F5 gives with no
`launch.json`, choosing the session and thread Step Back Into goes
to). Try them with Node:

```
node editors/vscode/test/lane-text.test.js
```
