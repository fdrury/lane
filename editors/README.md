# Editor support for Lane

This folder adds syntax colouring for Lane (`.lane` files) to several
editors. All of them use one shared keyword list, which lives in the
compiler (see [Keeping the editors in sync](#keeping-the-editors-in-sync)).

| Folder | Editor | What it is |
|--------|--------|------------|
| `vscode/` | Visual Studio Code (also JetBrains IDEs, and Sublime Text after conversion) | A small extension with a TextMate grammar |
| `vim/` | Vim and Neovim | A syntax file and a file-type detector |
| `notepad++/` | Notepad++ | A User Defined Language (UDL) file |

## What gets coloured

Lane names have a fixed structure, and the VS Code and Vim files colour
each part on its own:

```
best__position_i_n         best | __ | position | _ | i                     | _ | n
                           description, separator, unit, `_`, representation letter, `_`, nullable
INPUT_CAPACITY__COUNT_I    INPUT_CAPACITY | __ | COUNT | _ | I
context_walk               context_ | walk
loop_walk                  loop_ | walk
```

| Part | Example | VS Code scope | Vim group |
|------|---------|---------------|-----------|
| Description | `floor` in `floor__count_i` | `variable.other.lane` | `laneDescription` (normal colour) |
| `__` separator | `__` | `comment.separator.unit.lane` (dim) | `laneUnitSep` (Comment) |
| Unit or type | `count`, `metres_per_second`, `flag`, `bits32` | `entity.name.type.unit.lane` | `laneUnit` (Type) |
| `_` before the letter or the nullable marker | `_` in `_i` and `_n` | `comment.separator.representation.lane` (dim) | `laneRepSep` (Comment) |
| Nullable marker, always last | `n` in `best__position_i_n`, `found__flag_n` | `invalid.deprecated.nullable.lane` (stands out) | `laneNullable` (WarningMsg) |
| Representation letter | `i`, `q`, `r`, `f` after the unit | `storage.type.representation.lane` | `laneRep` (StorageClass) |
| Constant or choice member | `INPUT_CAPACITY` in `INPUT_CAPACITY__COUNT_I`, `AND` in `AND__GATE` | `variable.other.constant.lane` | `laneConstantDescription`, `laneConstant` |
| Type name, where it is declared (type names are lower case, LN-1317) | `wheel_state` in `record wheel_state {` | `entity.name.type.lane` | `laneType` |
| Function name | `digit_value` in `digit_value__count_i(...)`, `write_output(` | `entity.name.function.lane` | `laneFunctionDescription`, `laneFunction` |
| Context prefix and name | `context_` + `walk`, or `loop_` + `walk` for a context that loops (LN-1012) | `keyword.control.context.lane` + `entity.name.tag.context.lane` | `laneContextPrefix` + `laneContextName` |

**Proof lines** (LN-206), `-- requires ...;`, `-- ensures ...;`,
`-- decreases ...;`, `-- invariant ...;`, `-- recursion <= N;`, and
`-- derives x from (a, b);`, run from the `-- ` that starts a line to
the `;`, over every line they go on to. They are code, not comments, so
their words keep their colours, and the line as a whole is marked: VS
Code gives it the scope `meta.annotation.proof.lane` and the `--` marks
`keyword.other.contract.proof.lane`; Vim links `laneProofLine` to
`Special` and `laneProofMark` to `PreProc`; Notepad++ shows it in its
second delimiter style (slate on a pale violet background, italic).

Also coloured: keywords (by kind: declarations, control, word operators,
contracts, `true`/`false`, collections; `reading`, `of`, and `offset` of a
reading scale among the declarations), planned keywords (VS Code adds
`.planned` to their scope), `//` and `///` comments, strings with their
escapes (`\\ \" \n \t \r \a \b \e \f \v`; a bad escape such as `\q` shows as an error)
and holes (`{distance__kilometres_i}`, `{car.speed__count_i}`, `{total__cents_i:money}`; `{{` and `}}` as
escapes, and a lone brace as an error; VS Code and Vim only),
numbers (`123`, `1.5`, `0x1f`, `0b1010`, and grouped with `_`: `1_000`,
`4_294_967_295`, `0xFFFF_FFFF`), and operators. Things the compiler
rejects show as errors: a lone `=`, `!` or `%`, and numbers with letters
or a trailing `_` stuck on (`12ab`, `12_`). Whether the digits are grouped
as R105 says is left to the compiler (L0107).

The `__` and `_` separators use a `comment` scope on purpose: it is the
only way to make them dim in every colour theme. The side effect is that
VS Code treats those two characters as comment text, which only matters
for features such as auto-closing quotes typed right after them.

**Notepad++ cannot colour parts of a word.** Its UDL format only matches
whole words or word prefixes, so in Notepad++ a name like
`floor__count_i` is one colour. It colours keywords by kind, comments,
strings, numbers, operators, and every `context_...` and `loop_...` name (by prefix).
It cannot tell constants from other names.

**Later:** the Lane language server (planned) will send *semantic
tokens*, which give exact, part-by-part colouring in every editor that
speaks LSP, including the parts these grammars can only guess at.

## Install in Visual Studio Code

The extension is a plain folder, so there is nothing to build.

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

To update, copy the folder again and restart VS Code (or run
**Developer: Reload Window** from the Command Palette, `Ctrl+Shift+P`).

To see which scope a character gets, put the cursor on it and run
**Developer: Inspect Editor Tokens and Scopes** from the Command Palette.

**Optional: change the colours.** Open the Command Palette, run
**Preferences: Open User Settings (JSON)**, and add, for example:

```json
"editor.tokenColorCustomizations": {
  "textMateRules": [
    { "scope": "entity.name.type.unit.lane", "settings": { "fontStyle": "italic" } },
    { "scope": "invalid.deprecated.nullable.lane", "settings": { "foreground": "#ff5555", "fontStyle": "bold underline" } }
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
   `filetype=lane`.

To see the syntax group under the cursor, type
`:echo synIDattr(synID(line('.'), col('.'), 1), 'name')`.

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
   | declaration | `storage.type.declaration.lane` | `laneDeclaration` | `Keywords1` |
   | control | `keyword.control.lane` | `laneControl` | `Keywords2` |
   | operator | `keyword.operator.word.lane` | `laneOperator` | `Keywords3` |
   | contract | `keyword.other.contract.lane` | `laneContract` | `Keywords4` |
   | literal | `constant.language.lane` | `laneLiteral` | `Keywords5` |
   | other | `keyword.other.lane` | `laneOther` | `Keywords6` |
   | collection | `support.type.collection.lane` | `laneCollection` | `Keywords7` |

   In VS Code, a planned keyword goes in the pattern whose scope has
   `.planned` before `.lane` (add one if that kind has none yet).
3. Run `cargo test` in `language/stage0`. The failure messages say which
   file and group to fix.
