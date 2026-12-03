# Lane for Visual Studio Code

Colouring for Lane's `.lane`, `.recipe` and `.liner` files, the unit part
of each name dimmed, a context's end line added for you, and
`lane check` on save. Install it as `editors/README.md` says (copy this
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
| `lane.path` | `"lane"` | The `lane` program `lane.check.onSave` runs: `lane` on your PATH, or its full path, for example `C:\lane\language\stage0\target\release\lane.exe`. `${workspaceFolder}` stands for the file's workspace folder. If it can't be run, VS Code says so once and stops checking until you change this setting. |

## Trying the text helpers

`lane-text.js` holds the parts that need no editor (finding unit parts,
deciding whether a `{` opens a context whose end is missing, reading
`lane check`'s JSON). Try them with Node:

```
node editors/vscode/test/lane-text.test.js
```
