# Editor support for Lane

This folder adds syntax colouring for Lane (`.lane`, `.recipe` and `.liner` files) to several
editors. All of them use one shared keyword list, which lives in the
compiler (see [Keeping the editors in sync](#keeping-the-editors-in-sync)).

| Folder | Editor | What it is |
|--------|--------|------------|
| `vscode/` | Visual Studio Code (also JetBrains IDEs, and Sublime Text after conversion) | A small extension: a TextMate grammar, dimmed unit parts, TODO marks, context bodies and ends, continuation indents, names in holes, `lane check` on save, and a debugger (`lane debug --dap`) |
| `vim/` | Vim and Neovim | A syntax file and a file-type detector |
| `notepad++/` | Notepad++ | A User Defined Language (UDL) file |

## What gets coloured

Every name is coloured by one scheme (LN-1518), in VS Code and Vim alike:
a name's **description** takes the colour of what the name is, its
underscores too, and its **unit part**, from `__` to the end, takes the
unit's colour, the `__`, the `_` before the letter and the letter
included, except a nullable `n`, which has a colour of its own, never red
(LN-1561). So no underscore is coloured apart from the word it belongs to.

```
max_seen__count_i          max_seen | __count_i          a value, then its unit part
INPUT_CAPACITY__COUNT_I    INPUT_CAPACITY | __COUNT_I    a constant (or a choice member, OK__COLOURS_STATUS)
digit_value__count_i(c)    digit_value | __count_i       a routine
best__position_i_n         best | __position_i_n         nullable: the `n` has its own colour
5__metres_i                5 | __metres_i                a named number (LN-1144)
loop_walk, context_kind    loop_walk                     a context: one name, one colour
record wheel_state {       wheel_state                   a type where it is declared, in the unit colour
unit metres;               metres                        a unit where it is declared, in the unit colour
```

| Part | Example | VS Code scope | Vim group |
|------|---------|---------------|-----------|
| A value's description | `max_seen` in `max_seen__count_i` | `variable.other.lane` | `laneDescription` (normal colour) |
| A constant's or choice member's description | `INPUT_CAPACITY` in `INPUT_CAPACITY__COUNT_I`, `AND` in `AND__GATE` | `variable.other.constant.lane` | `laneConstantDescription`, `laneConstant` (Constant) |
| A routine's name or description | `digit_value` in `digit_value__count_i(...)`, `write_output(` | `entity.name.function.lane` | `laneFunctionDescription`, `laneFunction` (Function) |
| A context's name, prefix and all (LN-1012) | `loop_walk`, `context_kind` | `support.class.component.context.lane`, its prefix `support.class.component.context.prefix.lane` (LN-1680) | `laneContextName`, `laneContextPrefix` (Label) |
| The unit or type in a unit part | `count`, `metres_per_second`, `flag`, `wheel_state` | `entity.name.type.unit.lane` | `laneUnit` (Type) |
| The `__`, and the `_` before the letter or the `n` | `__`, `_` | `entity.name.type.unit.separator.lane` | `laneUnitSep`, `laneRepSep`, `laneNullSep` (as `laneUnit`) |
| The representation letter | `i`, `q`, `r`, `f` | `entity.name.type.unit.representation.lane` | `laneRep` (as `laneUnit`) |
| The nullable marker, always last | `n` in `best__position_i_n`, `found__flag_n` | `storage.modifier.nullable.lane` | `laneNullable` (as `StorageClass`) |
| A type's name where it is declared (type names are lower case, LN-1317) | `wheel_state` in `record wheel_state {` | `entity.name.type.lane` | `laneType` (Type) |
| A unit's name where it is declared | `metres` in `unit metres;` | `entity.name.type.unit.lane` | `laneUnitDeclared` (as `laneUnit`) |
| A named number's digits | `5` in `5__metres_i` | `constant.numeric.named.lane` | `laneNumber` (Number) |

The pieces of a unit part have their own scopes and groups so that you can
set one apart (see [Optional: change the colours](#install-in-visual-studio-code));
every theme colours them alike unless told otherwise, as VS Code themes
match a scope by its first words (`entity.name.type`).

`samples/colours.lane` (with its recipe and bakery, a project that passes
`lane check`) holds every form, to see the scheme in an editor.

**Proof lines** (LN-206), `-- requires ...;`, `-- ensures ...;`,
`-- decreases ...;`, `-- invariant ...;`, `-- recursion <= N;`, and
`-- derives x from (a, b);`, run from the `-- ` that starts a line to
the `;`, over every line they go on to. They are code, not comments, so
their words keep their colours, and the line as a whole is marked: VS
Code gives it the scope `meta.annotation.proof.lane` and the `--` marks
`keyword.control.contract.proof.lane`; Vim links `laneProofLine` to
`Special` and `laneProofMark` to `PreProc`; Notepad++ shows it in its
second delimiter style (slate on a pale violet background, italic).

Also coloured: keywords (by kind: declarations, control, word operators,
contracts, `true`/`false`, collections; `reading`, `of`, and `offset` of a
reading scale among the declarations), planned keywords (VS Code adds
`.planned` to their scope), `//` and `///` comments, strings with their
escapes (`\\ \" \n \t \r \a \b \e \f \v`; a bad escape such as `\q` shows as an error)
and holes, whose code is coloured as code (`{distance__kilometres_i}`,
`{car.speed__count_i}`, `{grid__character[first + k__count_i]}`,
`{total__count_i(xs__count_i)}`, `{total__cents_i:money}`; `{{` and `}}` as
escapes, and a lone brace as an error; VS Code and Vim only),
numbers (`123`, `1.5`, `0x1f`, `0b1010`, and grouped with `_`: `1_000`,
`4_294_967_295`, `0xFFFF_FFFF`), and operators. Things the compiler
rejects show as errors, in the theme's error colour (red in most): a lone
`=`, `!` or `%`, and numbers with letters or a trailing `_` stuck on
(`12ab`, `12_`). Nothing valid does: no error mark appears in the
repository's projects and examples. Whether the
digits are grouped as R105 says is left to the compiler (L0107).

**Notepad++ cannot colour parts of a word.** Its UDL format only matches
whole words or word prefixes, so in Notepad++ a name like
`floor__count_i` is one colour. It colours keywords by kind, comments,
strings, numbers, operators, and every `context_...` and `loop_...` name (by prefix).
It cannot tell constants from other names. So its scheme is the nearest
it can come to the one above: each name is one colour, the normal one, a
context's (by its prefix), or a number's for a named number (LN-1401),
and no underscore is coloured apart from its word. It opens `.recipe` and
`.liner` files as Lane too.

**Later:** the Lane language server (planned) will send *semantic
tokens*, which give exact, part-by-part colouring in every editor that
speaks LSP, including the parts these grammars can only guess at.

## Install in Visual Studio Code

The extension is a plain folder of JSON and JavaScript with no
dependencies, so there is nothing to build. Besides the colours it shows
each unit part dimmed and TODO marked in comments, writes a context's
body, its `leave` or `restart`, and its `} end loop_x;` line when you
type its `{`, indents a continued line twice on Enter (R117), continues a
comment on Enter, offers the names in scope inside a hole, trims spaces
at line ends on save, and runs `lane check` on save, its warnings as
warnings; [`vscode/README.md`](vscode/README.md) describes each and lists
its settings (`lane.units.dim`, `lane.units.opacity`,
`lane.todo.highlight`, `lane.contexts.addEnd`, `lane.contexts.addJump`,
`lane.indent.continuation`, `lane.check.onSave`, `lane.path`). It colours
`.recipe` and `.liner` files too.

1. Close VS Code.
2. Copy the whole `editors/vscode` folder into your VS Code extensions
   folder and rename the copy to `lane-language`:
   - Windows: `C:\Users\<you>\.vscode\extensions\lane-language`
     (type `%USERPROFILE%\.vscode\extensions` into the File Explorer
     address bar to get there)
   - macOS and Linux: `~/.vscode/extensions/lane-language`

   When you are done, the file
   `.vscode/extensions/lane-language/package.json` must exist.
3. Start VS Code and open any `.lane` file, for example
   `language/examples/temperature.lane`.
4. Check the bottom-right corner of the window: it should say **Lane**.
   If it says "Plain Text", click it and choose **Lane**, or check that
   step 2 put `package.json` directly inside `lane-language`.

To update, close VS Code, delete the old `lane-language` folder, copy the
new one in its place, and start VS Code again (or run **Developer: Reload
Window** from the Command Palette, `Ctrl+Shift+P`). The Extensions view
then shows version 0.5.1.

For `lane check` on save, VS Code must find the `lane` program: put it on
your PATH, or set **lane.path** in the settings (`Ctrl+,`, search for
`lane`) to its full path, such as
`C:\lane\language\stage0\target\release\lane.exe`.

To see which scope a character gets, put the cursor on it and run
**Developer: Inspect Editor Tokens and Scopes** from the Command Palette.

**Optional: change the colours.** Open the Command Palette, run
**Preferences: Open User Settings (JSON)**, and add, for example:

```json
"editor.tokenColorCustomizations": {
  "textMateRules": [
    { "scope": "entity.name.type.unit.lane", "settings": { "fontStyle": "italic" } },
    { "scope": "storage.modifier.nullable.lane", "settings": { "fontStyle": "bold underline" } }
  ]
}
```

### JetBrains IDEs (IntelliJ IDEA, CLion, PyCharm, ...)

1. Open **File > Settings** (macOS: **IntelliJ IDEA > Settings**).
2. Go to **Editor > TextMate Bundles**. (If it is missing, install the
   **TextMate Bundles** plugin from **Plugins > Marketplace** and restart.)
3. Click **+** and choose the `editors/vscode` folder.
4. Click **OK**. Open a `.lane` file to check.

### Sublime Text

Sublime Text reads TextMate grammars in the older XML ("plist") format,
not JSON. Install the **PackageDev** package, open
`lane.tmLanguage.json`, run **PackageDev: Convert (YAML, JSON, PLIST)
to...** from the Command Palette, choose **Property List**, and save the
result as `Lane.tmLanguage` in the folder that **Preferences > Browse
Packages...** opens (inside a new `Lane` folder). These steps have not
been tried yet.

### GitHub

GitHub colours code with the Linguist project, which uses TextMate
grammars. Lane is not registered there yet; when it is, this grammar is
the one to submit.

## Install in Vim or Neovim

1. Find your Vim folder (create it if it does not exist):
   - Vim on Windows: `C:\Users\<you>\vimfiles`
   - Vim on macOS and Linux: `~/.vim`
   - Neovim on Windows: `C:\Users\<you>\AppData\Local\nvim`
   - Neovim on macOS and Linux: `~/.config/nvim`
2. Copy the two files, keeping their folder names:
   - `editors/vim/syntax/lane.vim` to `<Vim folder>/syntax/lane.vim`
   - `editors/vim/ftdetect/lane.vim` to `<Vim folder>/ftdetect/lane.vim`
3. Make sure your vimrc (or Neovim's `init.vim`) contains `syntax on`
   and `filetype on`. Neovim turns both on by default.
4. Open a `.lane` file and type `:set filetype?`. It should print
   `filetype=lane`. The detector makes `.recipe` and `.liner` files Lane
   too, over Vim's own guess for `.recipe` (a Conary recipe).

A name's unit part is one colour, `Type`. To set a piece apart, link its
group elsewhere in your vimrc, for example `hi link laneNullable Special`
for the `n` of `_n` (the groups are in the table above).

To see the syntax group under the cursor, type
`:echo synIDattr(synID(line('.'), col('.'), 1), 'name')`.

## Debugging in other editors

`lane debug --dap` is Lane's debugger (LN-1584): it speaks the Debug
Adapter Protocol on standard input and output, so any editor with a DAP
client can start it. In Neovim (nvim-dap), Emacs (dape or dap-mode),
Helix and Zed, declare an adapter whose command is `lane debug --dap`
and a `launch` request with `program` (the `.lane` file) and, if
needed, `main`, `args`, `input`, `stopOnEntry`, `target`,
`keepChecks`, `auditChecks` and `stepBackMemory`, as
[`vscode/README.md`](vscode/README.md) describes. Step back, reverse
continue, and Step Back Into and Step Back Out, requests of Lane's own
(`stepBackInto` and `stepBackOut`, with a `threadId`, LN-1620,
LN-1642), work from any client that can send them; a DAP client sends
only the requests DAP has unless it is told otherwise, so those two
need a key or command of their own there.
Only VS Code's has been tried.

## Install in Notepad++

1. Open Notepad++.
2. Choose **Language > User Defined Language > Define your language...**
3. In the window that opens, click **Import...**, choose
   `editors/notepad++/lane.xml`, and confirm the message.
4. Close that window and restart Notepad++.
5. Open a `.lane` file. **Lane** should be ticked at the bottom of the
   **Language** menu. If not, choose it there.

Another way: copy `lane.xml` into `%AppData%\Notepad++\userDefineLangs\`
(type that into the File Explorer address bar) and restart Notepad++.

The colours are made for the default light theme. With a dark theme, go
back to **Define your language...**, pick **Lane** at the top, and change
the colours with the **Styler** buttons on each tab.

## Keeping the editors in sync

**The single source of truth** is the `KEYWORDS` table in
`language/stage0/src/lexer.rs`. The lexer reads its keywords from that
table, so the compiler and the list cannot differ. Print it with:

```
cd language/stage0
cargo run -- keywords          # word, kind, current or planned, scope
cargo run -- keywords --json   # the same, for scripts
```

Planned keywords are listed (and coloured) but not reserved yet, so they
still work as names in programs today. Each current keyword is reserved
everywhere in its own kind of text, in any case (R93, K11): the source
words in all source, so `reading`, `of`, and `offset` (a reading scale,
`unit celsius is reading of kelvin offset 27_315/100;`) can't be names;
the proof-line words (scope `proof`: `requires`, `ensures`, `decreases`,
`invariant`, `recursion`, `derives`, `from`) only inside a proof line,
so a record may be called `invariant`. VS Code and Vim colour those only
in proof lines; a Notepad++ UDL can't keep a list to one delimiter, so
it colours them everywhere. `ordered` (scope `declarations`, LN-300) is
a keyword only in recipes and `.liner` specs, before `choice`; one
grammar serves every file, so the editors colour it everywhere, which
does no harm, since a name in a program always has a `__`. The bakery's words (scope `bakery`) are
reserved only in the bakery, where they name no block, so they are in no
`.lane` grammar; `channel` and `shared` (scope `name-end`) end a
connection's name, as `queue` ends a collection's (LN-512).

The editor files are written by hand, not generated. `cargo test` checks
them against the list (`language/stage0/tests/editor_grammars.rs`): every
keyword must be in each file in the right group, and nothing else may be.
The test also checks that the TextMate grammar is valid JSON with a sound
structure, and runs its name patterns on example names to check the
scope of each part. CI runs it, so a keyword added to the compiler
without updating the editors fails the build.

### Adding or changing a keyword

1. Edit `KEYWORDS` in `language/stage0/src/lexer.rs` (and the `Kw` enum,
   for a current keyword). Pick its kind: `declaration`, `control`,
   `operator`, `contract`, `literal`, `other`, or `collection`.
2. Add the word to the matching place in each editor file:

   | Kind | VS Code (`keywords` in the grammar) | Vim (`syn keyword`) | Notepad++ |
   |------|-------------------------------------|---------------------|-----------|
   | declaration | `storage.modifier.declaration.lane` | `laneDeclaration` | `Keywords1` |
   | control | `keyword.control.lane` | `laneControl` | `Keywords2` |
   | operator | `keyword.operator.word.lane` | `laneOperator` | `Keywords3` |
   | contract | `keyword.control.contract.lane` | `laneContract` | `Keywords4` |
   | literal | `constant.language.lane` | `laneLiteral` | `Keywords5` |
   | other | `constant.language.anchor.lane` | `laneOther` | `Keywords6` |
   | collection | `support.type.collection.lane` | `laneCollection` | `Keywords7` |

   In VS Code, a planned keyword goes in the pattern whose scope has
   `.planned` before `.lane` (add one if that kind has none yet). No
   kind uses `storage.type` or bare `keyword` (`keyword.other`): VS
   Code's default themes, Dark 2026 and Light 2026, show those in a red
   next to their error colour (LN-1664); `editors/vscode/test/colours.js`
   checks the colours.
3. Run `cargo test` in `language/stage0`. The failure messages say which
   file and group to fix.
