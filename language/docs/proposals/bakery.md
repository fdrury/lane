# Proposal: the bakery

Status: **decided and built in stage 0** (owner, 2026-11-26). The owner
chose option C (LN-520) and the recommended answers to LN-521 to LN-528,
with these changes, so this proposal is kept as the record of the
comparison: the one word is **package**, not module (LN-473), and the
keyword stays `use lib`; a program's path is written with `::`
(`program tools::compare_routes`, LN-527); `lane fetch` copies from a
`url` in the bakery (LN-521); and there is no `profile` block, since the
target is chosen with `--target` (LN-524). The bakery as built is
described in the [design notes](../design-notes.md) 13.2 and its grammar
in [grammar.md](../grammar.md) 5; holes that name a format are built too
(LN-660). Tasks, interrupts, shared values, and channels are built too, in the
same form (LN-663, LN-500 to LN-512, design notes 13.2 and 11.1): `task`,
`interrupt`, `health`, `shared`, and `channel` blocks, with each time
naming its unit in its key (`every: 5__milliseconds_i,`, LN-1260, LN-1300);
and a `target` block may give the timing model `lane timing` uses
(`cycles_per__microseconds: 100,`, `cost_div: 40,`), with no `system`
when Lane has no back end for its core (LN-1306). What is left:
fetching over the network (LN-661) and the complexity lint (LN-662). It answered LN-249 (one
bakery redesign session) and LN-473 (one word for module and library);
each decision has an entry in the [findings register](../findings.md),
LN-520 to LN-528.

The bakery is Lane's build and project file (R48), `lane.bakery`. The
owner doesn't like its current syntax: the sketches in
[text-formatting-and-programs.md](text-formatting-and-programs.md) 2.7
and 3.5 (`program head { source "head.lane"; start ...; version "0.1"; }`).
Since then, many decided items have put things in the bakery. This
proposal collects them and gives one syntax for all of them.

How to read it. Section 1 compares five other project files. Section 2
lists what the bakery must hold. Section 3 shows three syntax options,
each as the same complete bakery. Section 4 recommends one. Section 5
proposes the word for LN-473. Section 6 lists the open questions.

---

## 1. How others do it

### 1.1 Cargo (`Cargo.toml`, Rust)

```toml
[package]
name = "flight_log"
version = "1.4.0"
edition = "2021"

[dependencies]
geodesy = "=2.1.0"
geodesy_1_9 = { package = "geodesy", version = "=1.9.3" }

[profile.release]
overflow-checks = true
```

- **Holds:** the package's name and version, the Rust edition,
  dependencies, features, build profiles (`dev`, `release`, and custom
  ones), binaries (`[[bin]]`), lint levels (`[lints]`), workspaces, and
  dependencies per target (`[target.'cfg(windows)'.dependencies]`).
- **Versions:** `"2.1.0"` means `^2.1.0`, any compatible version. Exact
  needs `=`. The exact versions and checksums go in a second file,
  `Cargo.lock`.
- **Two versions of one crate:** allowed, and silent when their major
  versions differ. The `package` key renames one, as above.
- **Build logic:** `build.rs` runs Rust code at build time.
- **Readability:** good. TOML is familiar, but it has several ways to
  write one table (`[a.b]`, dotted keys, inline tables), and
  `[[bin]]` surprises newcomers.

### 1.2 Go (`go.mod`)

```
module example.com/flightlog

go 1.22

require (
    example.com/geodesy/v2 v2.1.0
    example.com/geodesy v1.9.3
)

replace example.com/geodesy v1.9.3 => ./vendor/geodesy
```

- **Holds:** the module's path, the Go version, the toolchain,
  dependencies, `replace` (use a local copy), `exclude`, and `retract`.
  Nothing about targets, profiles, or programs: targets come from
  environment variables (`GOOS`, `GOARCH`), and a program is any
  `package main` with `func main`.
- **Versions:** each is exact as written, but it is a minimum. The build
  picks the highest minimum any module asks for (minimal version
  selection). Hashes go in `go.sum`.
- **Two versions of one module:** only across major versions, because a
  major version is part of the import path (`/v2`). Two minor versions
  can't coexist.
- **Build logic:** none in `go.mod`. Build tags in source files give
  conditional compilation.
- **Readability:** the best of the five. One line per dependency, its
  own tiny grammar, almost no punctuation.

### 1.3 Alire (`alire.toml`, Ada)

```toml
name = "flight_log"
version = "1.4.0"
executables = ["flight_log"]

[[depends-on]]
geodesy = "=2.1.0"

[build-profiles]
flight_log = "validation"

[configuration.variables]
Buffer_Size = { type = "Integer", first = 0, last = 4096, default = 256 }
```

- **Holds:** the crate's name, version, and description, executables,
  dependencies, pins to local or git copies (`[[pins]]`), build profiles
  (`development`, `validation`, `release`), compiler switches per
  profile, typed configuration variables, and actions.
- **Versions:** ranges (`^1.2`, `~1.2`, `>=1.0`) or exact (`=1.2.3`).
  Exact versions go in `alire.lock`.
- **Two versions of one crate:** refused. A build has one release of
  each crate, as Lane decided (LN-470).
- **Build logic:** `[[actions]]` run commands before and after a build.
  The real build is a GNAT project file (`.gpr`), which names the main
  procedure (`for Main use ("flight_log.adb");`). Ada, like Lane (R45),
  has no fixed name for the main procedure.
- **Typed configuration** is Alire's best idea for Lane: each variable
  has a type and a range, the tool checks the value, and generates Ada
  constants from it.
- **Readability:** fair. TOML again, plus a `.gpr` file in Ada-like
  syntax, so a project has two build languages.

### 1.4 Zig (`build.zig.zon`)

```zig
.{
    .name = .flight_log,
    .version = "1.4.0",
    .minimum_zig_version = "0.14.0",
    .dependencies = .{
        .geodesy = .{
            .url = "https://example.org/geodesy-2.1.0.tar.gz",
            .hash = "...",
        },
        .geodesy_1_9 = .{ .path = "vendor/geodesy_1_9" },
    },
    .paths = .{ "build.zig", "build.zig.zon", "src" },
}
```

- **Holds:** the package's name and version, the oldest Zig it needs,
  dependencies (a URL and a content hash, or a local path), and the
  files that belong to the package.
- **Versions:** none for dependencies. The content hash is the
  identity, so a dependency is exact by construction.
- **Two versions of one package:** allowed. Each dependency has a local
  name, as `geodesy_1_9` above.
- **Build logic:** `build.zig`, Zig code run at build time. It names the
  executables, their root files, the targets, and the optimize modes.
- **Readability:** fair. ZON is a subset of Zig's own syntax, read by
  Zig's own parser: one grammar for code and manifest. The cost is
  punctuation (`.{`, `.name =`) that means nothing to a newcomer.

### 1.5 npm (`package.json`, JavaScript)

```json
{
  "name": "flight-log",
  "version": "1.4.0",
  "bin": { "flight-log": "bin/flight-log.js" },
  "scripts": { "build": "tsc" },
  "dependencies": {
    "geodesy": "2.1.0",
    "geodesy-1-9": "npm:geodesy@1.9.3"
  },
  "engines": { "node": ">=20" }
}
```

- **Holds:** the package's name and version, entry points (`main`,
  `bin`, `exports`), scripts, dependencies of several kinds, and the
  runtime version (`engines`).
- **Versions:** ranges by default (`npm install` writes `^2.1.0`), and
  `latest` and `*` are allowed. Exact versions and hashes go in
  `package-lock.json`.
- **Two versions of one package:** allowed, and usually silent: nested
  `node_modules` folders hold several copies. The `npm:` alias imports a
  second version under another name, as above.
- **Build logic:** `scripts`, including install scripts that run any
  command on the developer's machine.
- **Readability:** poor for people. JSON has no comments, quotes every
  key, and refuses a trailing comma.

### 1.6 What Lane takes, and what it leaves

| | Cargo | Go | Alire | Zig | npm | Lane (decided) |
|---|---|---|---|---|---|---|
| Exact versions only | no | minimums | no | by hash | no | yes (R119) |
| Hashes in the manifest | no (lock) | no (`go.sum`) | no (lock) | yes | no (lock) | proposed (LN-522) |
| Two versions of one dependency | silent | by major path | refused | by local name | silent | refused; a named copy resolves it (LN-470) |
| Code run at build time | `build.rs` | no | actions | `build.zig` | scripts | never (R34) |
| Targets in the manifest | by `cfg` | no | no | in `build.zig` | no | yes (13.8) |
| Profiles | yes | no | yes | in `build.zig` | no | development and proven (R115) |
| Main procedure named | by convention | by convention | in `.gpr` | in `build.zig` | `bin` | in the bakery (R45) |
| Own grammar | TOML | own | TOML | the language's | JSON | section 3 |

Lane takes:
- Zig's content hash as a dependency's identity, kept in the manifest,
  and its local name for each dependency;
- Go's one line per thing and small grammar;
- Alire's rule of one release per dependency, its typed and checked
  values, and its named profiles;
- Cargo's and npm's renaming of a second copy.

Lane leaves: version ranges, `latest`, lock files beside the manifest,
build scripts and actions, targets from environment variables, and
conditional dependencies.

---

## 2. What the bakery must hold

Every row comes from a decided item. The keys are option C's (section
3.3).

| What | Decided by | Option C key | Built in stage 0 |
|---|---|---|---|
| The project root: the nearest directory at or above the program's that holds `lane.bakery` | R26, 13.2 | (the file itself) | yes (L0841) |
| The project's name and version; `--version` prints it | R45, LN-243 | `project`, `version` | no |
| The Lane version the project is built with | R34 (bit-for-bit builds) | `lane` | no (LN-523) |
| Each program and its main procedure; libraries have none | R45, R122, LN-260, K10 | `program`, `main` | no (`--main`) |
| Each dependency, at its full, exact version; no ranges, no `latest` | R119, LN-200 | `dependency`, `version` | no (L0847) |
| Each dependency's content hash | 13.3 | `sha256` | no |
| A second copy of a dependency, in another directory, under another name | LN-470, LN-073 | `copy_of`, `directory` | no |
| Named formats: key and value options, a numeric base | LN-236, LN-237, LN-248 | `format` | built: design notes 13.2 lists the keys |
| A hole names a format with a colon: `{TOTAL__DOLLARS_Q:money}` | LN-484 | (the format's name) | built (LN-660) |
| Targets, chosen in plain words, with an explanatory comment | 13.7, 13.8 | `target`, `system` | `--target` |
| The target's memory; array limits derived from it | LN-352, LN-353 | `memory__mebibytes`, `stack__kibibytes` | no (fixed 2^27) |
| The array dimension limit | LN-352 | `limits`, `dimensions` | no (fixed 8) |
| The parser's nesting limit (`Parser::with_max_nesting`) | LN-474, `limits.rs` | `limits`, `nesting` | hook only (fixed 256) |
| Complexity thresholds, checked by a lint | LN-075, R41 | `lints` | no |
| The proven build, `--proven` | R115, LN-256 | `profile proven` | the flag, yes |

**Later, not in the examples.** Variants and test doubles, by
substitution at `.liner` boundaries (R34, R43, LN-068); workspaces
(R34); target files with a memory map, partitions, and a timing model
(R34, 13.2). Each will be one more block kind in the same syntax.

**Not in the bakery, and why.**
- **Recipes.** They apply by directory (4.3, 13.2). The bakery doesn't
  list them.
- **Encodings and boundaries.** `encoding head_status exit_code`
  stays in a recipe (LN-301), and `encoded(value, boundary)` names its
  boundary at each use (LN-279).
- **The command line.** A `command` is declared in a recipe (LN-240).
- **Escapes.** They are fixed in every text literal (LN-257).
- **Default formats.** A plain `{x}` always means the same thing
  (LN-484). Only named formats live in the bakery.

**What stays the same.** The file is `lane.bakery`, found by searching
upward, as `project.rs` does today. An empty bakery, or one with only
comments, stays valid: every key has a default (R34, zero
configuration). The two bakeries in `projects/` need no change.
`lane run file.lane --main <procedure>` keeps working without a
bakery, for one file.

---

## 3. Three syntax options

Each option shows the same small project, `flight_log`. It reads a
fleet's flight records and reports distances and fuel costs. It has:
- two dependencies at exact versions: `geodesy` 2.1.0 and `atmosphere`
  1.2.0;
- a second copy of `geodesy`, version 1.9.3, kept in
  `vendor/geodesy_1_9` to compare routes with results certified on that
  version, imported as `geodesy_1_9`;
- two named formats, `money` and `distance`;
- two targets, a Windows PC and a Linux server, with memory limits;
- two programs, each with its main procedure;
- complexity thresholds, tighter compiler limits, and a `--proven`
  profile.

Hashes are shortened to 16 digits here. The tool writes them, so no
person types one.

### 3.1 The program side, the same for every option

```
// flight_log.lane
use pinned geodesy::distance { great_circle__nautical_miles_q };
use pinned atmosphere.density { density_at__kilograms_per_cubic_metre_q };
```

```
// tools/compare_routes.lane
use pinned geodesy::distance { great_circle__nautical_miles_q };
use pinned geodesy_1_9.distance {
    great_circle__nautical_miles_q as old_great_circle__nautical_miles_q
};
```

```
write_output("Fuel: ${FUEL__DOLLARS_Q:money}\n");
write_output("Leg: {LEG__NAUTICAL_MILES_Q:distance} nmi\n");
```

`use pinned` replaces `use lib` (section 5). Both copies of `geodesy`
export `great_circle__nautical_miles_q`, so the second import renames
it with `as` (R119); without it, the names clash (L0846). A type from
`geodesy_1_9` is not a type from `geodesy` (LN-470).

### 3.2 Option A: Lane's own record syntax

Each block is a kind, a name, and a **record literal's body**, the
`RecordBody` production Lane already has: `name := value,`, one per
line. Keys are field names of built-in bakery records, so they follow
Lane's naming: a number's key carries its unit and type, a flag's key
ends in `__flag`. Values are Lane values: text literals, numbers,
`true` and `false`, and choice members in capitals.

```
// lane.bakery: the root of flight_log, which reports the fleet's
// distances and fuel costs.

project flight_log {
    version := "1.4.0",
    lane_version := "0.3.0",
}

// Great-circle distances.
dependency geodesy {
    version := "2.1.0",
    sha256 := "5c1f0e7a9b3d2e48",
}

// Air density and pressure by altitude.
dependency atmosphere {
    version := "1.2.0",
    sha256 := "a90d44be1c7f3e02",
}

// A second copy of geodesy, kept to compare routes with the results
// certified on 1.9.3 (LN-470).
dependency geodesy_1_9 {
    copy_of := geodesy,
    version := "1.9.3",
    directory := "vendor/geodesy_1_9",
    sha256 := "0e3b7712fa58c9d1",
}

format money {
    base__count_i := 10,
    places__count_i := 2,
    grouped__flag := true,
}

format distance {
    unit := nautical_miles,
    base__count_i := 10,
    places__count_i := 1,
    rounding := NEAREST_EVEN__ROUNDING,
}

// This Windows PC: an x86-64 processor, Windows, and .exe files.
target pc {
    system := WINDOWS_X86_64__SYSTEM,
    memory__mebibytes_i := 1536,
    stack__kibibytes_i := 1024,
}

// A Linux server: an x86-64 processor, Linux, and ELF files.
target server {
    system := LINUX_X86_64__SYSTEM,
    memory__mebibytes_i := 1024,
    stack__kibibytes_i := 8192,
}

program flight_log {
    entry := flight_log__flight_status,
}

program tools.compare_routes {
    entry := compare_routes__compare_status,
}

// The HIS thresholds, checked by the lint.
lints {
    cyclomatic__count_i := 10,
    statements__count_i := 50,
    parameters__count_i := 5,
    context_depth__count_i := 4,
}

// Tighter than the compiler's defaults (256 and 8).
limits {
    nesting__count_i := 64,
    dimensions__count_i := 3,
}

// `lane build --proven`: every check proved, and lints are errors.
profile proven {
    target := pc,
    lints := ERROR__LINT_LEVEL,
}
```

**For it.**
- One grammar, fully: the bakery adds one production
  (`BakeryItem = name [ Path ] RecordBody`) and reuses the rest.
- Values are typed. `system` takes a member of a built-in choice, so a
  misspelt system is an ordinary type error.
- It looks like the encodings (`SUCCESS__HEAD_STATUS := 0,`, LN-301)
  and keyed fills (LN-482).

**Against it.**
- Noisy: `places__count_i := 2` says three times what `places: 2` says
  once.
- `mebibytes` and `kibibytes` would be units Lane ships, against R96
  (Lane ships no units).
- A bakery number is a literal outside a constant, a range, or a size,
  so R108 would need an exception for the bakery.
- `start` is a keyword (R93), so it can't be a field name. The program's
  start becomes `entry`: two words for one idea.
- `:=` reads as assignment, and Lane values invite expressions. The
  bakery must refuse both, or it becomes a build script (R34).
- It contradicts the decided format form, `base:10` (LN-236).

The extreme form of A is a file of constants,
`constant MONEY__FORMAT := Format { ... };`. It is ZON's idea taken
all the way. A hole would then name `MONEY__FORMAT`, not `money`.

### 3.3 Option B: plain lines

One item per line, like `go.mod`. A line is a kind, a name, and
`key:value` words separated by spaces. There are no braces, no quotes,
and no commas. A value is one word with no spaces.

```
// lane.bakery: the root of flight_log, which reports the fleet's
// distances and fuel costs.

project flight_log version:1.4.0 lane:0.3.0

// Great-circle distances.
dependency geodesy version:2.1.0 sha256:5c1f0e7a9b3d2e48
// Air density and pressure by altitude.
dependency atmosphere version:1.2.0 sha256:a90d44be1c7f3e02
// A second copy of geodesy, kept to compare routes with the results
// certified on 1.9.3 (LN-470).
dependency geodesy_1_9 copy_of:geodesy version:1.9.3 directory:vendor/geodesy_1_9 sha256:0e3b7712fa58c9d1

format money base:10 places:2 grouped:true
format distance unit:nautical_miles base:10 places:1 rounding:nearest_even

// This Windows PC: an x86-64 processor, Windows, and .exe files.
target pc system:windows-x86-64 memory_mebibytes:1536 stack_kibibytes:1024
// A Linux server: an x86-64 processor, Linux, and ELF files.
target server system:linux-x86-64 memory_mebibytes:1024 stack_kibibytes:8192

program flight_log main:flight_log__flight_status
program tools.compare_routes main:compare_routes__compare_status

// The HIS thresholds, checked by the lint.
lints cyclomatic:10 statements:50 parameters:5 context_depth:4
// Tighter than the compiler's defaults (256 and 8).
limits nesting:64 dimensions:3

// `lane build --proven`: every check proved, and lints are errors.
profile proven target:pc lints:error
```

**For it.**
- The shortest and plainest. One dependency, format, or program per
  line, so a change is a one-line diff and `grep` finds anything.
- Versions, paths, and system names are written as people write them
  (`1.4.0`, `vendor/geodesy_1_9`, `windows-x86-64`), as on the
  command line.
- It keeps the owner's format form exactly: `base:10 places:2`.

**Against it.**
- A second grammar. `1.4.0` and `vendor/geodesy_1_9` aren't Lane
  tokens, so the bakery needs its own lexer, its own rules for comments
  and numbers (is `1536` grouped as R105 says?), and its own tests.
- No value can hold a space, so a description or a path with a space
  can't be written.
- Nothing can nest. Target files (a memory map with regions) and
  variants (one module substituted for another) will need structure.
- Lines grow past Lane's 90 columns (the `geodesy_1_9` line is 105),
  and a rule for continuing a line is one more rule.

### 3.4 Option C: blocks of `key: value`

The decided format form, `format money { base:10, places:2,
grouped:true }` (LN-236), used for every block. A block is a kind, a
name, and `key: value` pairs in braces. Lane's lexer reads it: its
comments, names, numbers, and text literals. Keys are words that mean
something only in the bakery, like a format's options (LN-248). Values
are text literals, whole numbers, `true`, `false`, or a name.

```
// lane.bakery: the root of flight_log, which reports the fleet's
// distances and fuel costs.

project flight_log {
    version: "1.4.0",
    lane: "0.3.0",
}

// Great-circle distances.
dependency geodesy {
    version: "2.1.0",
    sha256: "5c1f0e7a9b3d2e48",
}

// Air density and pressure by altitude.
dependency atmosphere {
    version: "1.2.0",
    sha256: "a90d44be1c7f3e02",
}

// A second copy of geodesy, kept to compare routes with the results
// certified on 1.9.3 (LN-470).
dependency geodesy_1_9 {
    copy_of: geodesy,
    version: "1.9.3",
    directory: "vendor/geodesy_1_9",
    sha256: "0e3b7712fa58c9d1",
}

format money {
    base: 10,
    places: 2,
    grouped: true,
}

format distance {
    unit: nautical_miles,
    base: 10,
    places: 1,
    rounding: nearest_even,
}

// This Windows PC: an x86-64 processor, Windows, and .exe files.
target pc {
    system: "windows-x86-64",
    memory__mebibytes: 1_536,
    stack__kibibytes: 1_024,
}

// A Linux server: an x86-64 processor, Linux, and ELF files.
target server {
    system: "linux-x86-64",
    memory__mebibytes: 1_024,
    stack__kibibytes: 8_192,
}

program flight_log {
    main: flight_log__flight_status,
}

program tools.compare_routes {
    main: compare_routes__compare_status,
}

// The HIS thresholds, checked by the lint.
lints {
    cyclomatic: 10,
    statements: 50,
    parameters: 5,
    context_depth: 4,
}

// Tighter than the compiler's defaults (256 and 8).
limits {
    nesting: 64,
    dimensions: 3,
}

// `lane build --proven`: every check proved, and lints are errors.
profile proven {
    target: pc,
    lints: error,
}
```

**For it.**
- It is the owner's own format syntax, made the rule for the whole
  file. One shape to learn: `kind name { key: value, }`.
- `name: value, name: value` is already Lane: named dimensions are
  written `[x: GRID_SIZE__COUNT_I, y: GRID_SIZE__COUNT_I]`. The spacing
  follows them.
- One grammar file and one lexer. The `Bakery` production in
  `grammar.md` grows from nothing to five small productions, and `tests/grammar.rs`
  checks every bakery as it checks every program.
- Lane's layout rules apply unchanged: one pair per line, each with a
  comma, the closing `}` on its own line (L0602, L0603), K&R braces,
  90 columns.
- No expressions, no constants, no references to code except the main
  procedure and a format's unit. Nothing can be computed, so the bakery
  can't become a build script (R34).
- No new keywords (R93). Kinds and keys are names the bakery checker
  knows. Only `start` is a keyword, and the grammar allows it as a key.
- Readable by anyone who has seen JSON, TOML, or YAML, without their
  quoting rules.

**Against it.**
- Values are checked against a fixed list of keys, not by Lane's type
  checker. The bakery checker must give errors as good as the
  compiler's: a misspelt key names the nearest real one.
- Versions and paths need quotes, since `1.4.0` isn't a Lane number.
- The owner wrote `base:10` with no space. The tokens are the same; the
  formatter would write `base: 10`, as named dimensions do.

---

## 4. Recommendation: option C

Option C, for these reasons:

1. **It is the owner's choice already.** Formats are decided as
   `key:value` options in the bakery (LN-236), and holes name them with
   a colon (LN-484). C uses that one form for everything else, so there
   is nothing new to learn.
2. **One grammar.** Lane's lexer and `grammar.md` cover the bakery, as
   they cover recipes and `.liner` specs. Option B needs a second lexer
   and a second set of tests.
3. **It can grow.** Target files, variants, and workspaces are blocks
   too. Option B can't nest; option A can, but only by bringing in
   expressions.
4. **It stays data.** No expressions and no constants, so the bakery
   can't compute (R34). Option A has to forbid what its own syntax
   offers.
5. **It reads plainly.** `places: 2` against A's `places__count_i := 2`.
   C keeps Lane's naming only where it carries meaning: a key whose
   value has a unit names it (`memory__mebibytes`), so a reader never
   guesses bytes or kilobytes.
6. **It keeps Lane's layout.** One pair per line, a comma after each,
   as for every record, choice, and encoding. The formatter puts the
   blocks in a fixed order (project, dependency, format, target,
   program, lints, limits, profile) and the keys of each block in a
   fixed order, and `lane format` corrects both, as the owner asked for
   formats.

### 4.1 The grammar it would add

```ebnf
(* The bakery (R48): blocks of `key: value` pairs. Checked: each kind
   and key is one the bakery defines, each once, in its order; each
   value has the key's kind. *)
Bakery = { BakeryBlock } .

(* A block: its kind, its name if the kind has one, and its pairs, one
   per line, each with a comma. *)
BakeryBlock = name [ BakeryName ] "{" { BakeryKey ":" BakeryValue "," } "}" .

(* A block's name, which may be a root-relative path (a program). *)
BakeryName = name { "." name } .

(* A key: a name, such as `main` (a program's main procedure, R45, K10). *)
BakeryKey = name .

(* A value: text, a whole number, a flag, or a name. *)
BakeryValue = TextLiteral | whole_number | "true" | "false" | name .
```

It is LL(1): after a block's kind, a name starts its name and `{` its
body.

### 4.2 What the bakery checker checks

- Each kind and key is known; a misspelt one names the nearest.
- Each dependency has `version` and `sha256`, and the hash matches the
  files in its directory.
- Two dependencies that are the same project at different versions are
  an error, unless one is a named copy (`copy_of`, LN-470). The error
  walks the developer through making the copy.
- Each program's file exists, its main procedure is a procedure with no
  parameters or one command record (R45, LN-240), and its result, if
  any, is a status choice with an `exit_code` encoding (R122).
- Each format's keys suit each other (LN-236); a format's `unit` is one
  a recipe at the root declares.
- Each number is in its key's range: `dimensions` from 1 to 8,
  `memory__mebibytes` within what the system allows, and `nesting` from
  1 up to what the compiler's own stack allows. Raising `nesting` above
  256 is for generated code (LN-474, `limits.rs`).
- A target's `system` is one `lane targets` lists.

---

## 5. One word for module and library (LN-473)

Proposed word: **module.**

- A **module** is what `use` imports: one `.lane` body and its `.liner`
  spec. This is what Lane calls it today, in the design notes, in
  `project.rs`, and in L0840 to L0849.
- A dependency is **another project**: a directory with its own
  bakery, its own name, and its own version. Its modules are imported
  as `use pinned geodesy::distance { ... }`. "Project" is already
  Lane's word for a directory with a bakery (13.2).
- **"Library" goes.** The docs, the diagnostics, and the `use lib`
  keyword stop using it. A project's own name may not be `lib` or
  contain `library` (LN-473).
- `use lib` becomes **`use pinned`**: the module comes from a
  dependency the bakery pins at one exact version. `use local` stays.
  `lib` leaves the keywords and `pinned` joins them, so the count is
  unchanged.

Other words, and why not:
- **package:** Ada's word for spec and body, which fits; but in Go,
  npm, and Cargo it means the published set, so readers from each
  arrive with a different picture.
- **crate:** Rust's word; it would read as borrowed.
- **unit:** taken by units of measure (R96).
- **component:** vague, and in AUTOSAR it means something specific.
- A bakery word (a batch, a tray): tools follow the bakery theme, but
  the language keeps plain names (R48).
- Other keywords for `use pinned`: `use project` (names the level, but
  "project" would become a keyword), `use dependency` (long), or no
  keyword at all, the first word naming a dependency (shorter, but the
  reader can't tell a local module from a pinned one).

---

## 6. Decisions for the owner

Each has an entry in the register. Recommended answers are in bold.

- **LN-520, the syntax:** (a) Lane record bodies; (b) plain lines;
  **(c) blocks of `key: value`** (section 4).
- **LN-473, the word:** **module**, with a dependency called a project,
  "library" dropped, and `use pinned` for `use lib` (section 5).
- **LN-521, where a dependency's files live:** **every dependency is a
  directory in the project (`dependencies/<name>/` unless `directory`
  says otherwise), filled by an explicit `lane fetch` and kept under
  version control; a build never uses the network.** Where `lane fetch`
  gets it (a URL in the bakery, a registry, a local path) is still open.
- **LN-522, hashes:** **in the bakery, written by `lane fetch`, SHA-256
  over the dependency's files in a fixed order; no lock file.**
- **LN-523, the Lane version:** **the bakery names the exact Lane
  version; another version warns in a development build and refuses a
  proven one.**
- **LN-524, profiles:** **two only, `development` (the default) and
  `proven` (`--proven`); a profile sets the target and how lints
  report, and never what a program means.**
- **LN-525, memory and array limits:** **a target gives its static
  memory and stack; every array must fit in that memory, replacing the
  fixed 2^27 elements; the dimension limit is set in `limits`, at most
  8, and the engines size their buffers from the most a program uses;
  `limits` also sets the parser's nesting limit.**
- **LN-526, formats and dependencies:** **a project's formats apply
  only to its own modules; a dependency's holes use its own bakery's
  formats.**
- **LN-527, programs:** **a program is named by its root-relative path,
  which gives its file (`tools.compare_routes` is
  `tools/compare_routes.lane`), as `use local` does; `--version` prints
  the project's version.**
- **LN-528, complexity thresholds:** **the HIS metrics and limits
  (cyclomatic complexity 10, statements 50, parameters 5, context depth
  4) as defaults, each changeable in `lints`.**
