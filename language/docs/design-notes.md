# Lane: Design Notes

This document describes the **current** state of the Lane design. It is
kept up to date: superseded text is deleted, not struck through. **Git
history is the historical record.** The adversarial review of
2026-11-18 is in [review-2026-11-18.md](review-2026-11-18.md).

**The syntax is in [grammar.md](grammar.md), and it is normative**
(LN-314, LN-326): it gives every form a `.lane` program, a `.recipe`
file, a `.liner` spec, and the bakery may take, in EBNF, and marks each
rule the compiler enforces beyond it with the rule number here and its
diagnostic code. This document keeps the meaning and the semantic rules;
the examples here follow the grammar. The parser must agree with the
grammar: a file the compiler accepts is a sentence of it, and a sentence
of it is accepted unless a semantic rule stated here rejects it. A
change to the syntax changes `grammar.md` first. `tests/grammar.rs`
enforces this: it reads the grammar from `grammar.md`, checks that it is
well formed and LL(1), with no conflicts (LN-390), checks
its keywords and symbols against the lexer, and parses every Advent of
Code and coreutils file with a table-driven parser built from it.

Status labels used below:
- **Decided**: settled by the language owner.
- **Proposed**: a worked-out suggestion awaiting a decision.
- **Open**: an unresolved question, listed at the end of this document.

---

## 1. Overview

**Lane** is a programming language for safety-critical software in
automotive (ISO 26262) and aerospace (DO-178C). Its incumbents are C,
C++, and Ada/SPARK; Rust is being qualified through Ferrocene and the
Safety-Critical Rust Consortium.

Goals:
1. **Safety-critical use**, with certification in mind from the start.
2. **Native formal methods.** Verification is part of the language and
   compiler, not an add-on tool.
3. **Stand-alone, self-hosted toolchain** (R15, R52). The compiler
   generates machine code itself and is eventually written in Lane.

**Why Lane.** Today's systems languages carry decades of backward compatibility. C and
C++ keep every old way of doing things beside the new ones, so
safety-critical teams add coding standards (MISRA, AUTOSAR, CERT) whose
main job is to forbid most of the language. Lane starts again from what
those standards want, and builds it in:

- **Fast and safe.** Lane compiles to native code with no heap and no
  hidden run-time machinery. Mistakes such as overflow, out-of-range
  indexing, and mixed-up units are caught before the program runs.
- **One way to do each thing.** No legacy forms, no synonyms, and no
  style left to taste: one loop construct, one way to change a value
  (`name := ...`), one grammar for names. A reviewer never has to ask
  which of several equivalent forms the author meant.
- **Written fast by agents, read easily by people.** Lane is explicit,
  even verbose: units and types in every name, no operator precedence,
  every exit named. That costs little when an AI coding agent writes
  much of the code, and it pays back every time a person reads, reviews,
  or certifies it. Lane is designed for reading, not for typing.
- **Built for collaboration.** Code reads the same whoever, or whatever,
  wrote it, so teams, reviewers, and auditors share one style without a
  separate style guide.

The name nods to Drury Lane (the Muffin Man) and to lane-keeping, i.e.
staying inside safe bounds. Tools follow a bakery theme (R48); the
language and core libraries keep plain names.

Current implementation: `language/stage0`, a Rust bootstrap front end
with a VM and a first native back end (section 13.7). Practice programs live in `projects/advent-of-code/`,
and GNU coreutils rewritten in Lane, compared with GNU's, in
`projects/coreutils/` (on the process built-ins, 13.10).

## 2. Principles

- **Units and types are part of every value.** Arithmetic between
  quantities must be declared and is dimensionally checked.
- **Every number has a declared range and accuracy.** Absence of runtime
  errors is proven at compile time.
- **All memory is static.** No heap, no unbounded recursion, no
  program-wide globals.
- **Nothing hidden.** No operator precedence, no untraceable optimisations,
  and no representation changes behind the programmer's back.
  Conversions between units, declared once in `.recipe` files, are the
  one deliberate implicit step, and only when the compiler proves them
  exact; one that can round says how, after the value (R25). Every one
  is reported.
- **Explicit, reviewable control flow.** Every loop and conditional is a
  named context with explicit exits.
- **English keywords**, each with one meaning and no false friends
  (R27).
- **Stand-alone.** No C in the compilation path (R15). Lane must be
  callable from C (R54).

---

## 3. Rules

IDs are stable. A retired rule keeps its row so references never change
meaning. Short sketches in a rule's text may use bare names such as
`q := q.add(x);` or `grid := step(grid);`; they show a shape only, and
a real name carries its unit (L0406).

| # | Rule | Status |
|---|------|--------|
| R1 | A value's type is encoded in its name (see 4.1). | Decided (LN-002): a value's type and unit come from its name, grammar in 4.1 |
| R2 | Base (primitive) types such as `int` or `bool` cannot be used directly. Every value has a domain type. | Decided |
| R3 | A value's unit is encoded in its name, after `__` (R29). | Decided; implemented (units checked, 4.3) |
| R4 | Units are checked by their dimensions. The compiler works out the dimensions of every arithmetic result from its operands' units (`metres / seconds`), and the result must match the declared unit it is stored in, passed as, or compared with; mixing dimensions, or the same dimension at another scale without a conversion, is a compile error. There are no declared operations (`distance / duration gives speed`) and no quantity kinds: two quantities with the same dimensions, such as torque and energy, are told apart by their names (LN-070, LN-1014). | Decided; implemented in stage 0 (4.3), on every engine and natively |
| R5 | All memory is statically allocated. No heap. Recursion (direct or indirect) only with a stated depth and a measure, `-- recursion <= N;` and `-- decreases e;` on every routine of the cycle, so the stack stays known (LN-065, LN-550); the measure may be a list compared in order, `-- decreases m__count_i, n__count_i;` (LN-773). | Decided; implemented (6.1b: checked when compiling, L0619, L0940, L0941, L0999; depth and measure checked when a development build runs, L1040, L1041, and proved in a proven build, L0917, a list's depth from the lists below its largest start, LN-989; the stack counts `N + 1` frames of the cycle); stage 0 bounds what a program may nest (256 levels, L0120, a chain of one operator being one level), how many operators deep an expression is (10,000, L0121), array dimensions (8, L0870), and elements (the target's memory at 8 bytes each, 2^27 by default, L0871) when checking (`limits.rs`, 13.7); the bakery's `limits` block and the target's `memory__mebibytes` change them (13.2, LN-525) |
| R6 | Retired, see R7. | Retired |
| R7 | **Restartable contexts** replace loops and blocks. A named context runs top to bottom. Every path through it ends in `leave`, `restart`, or `return`. Iteration happens only through an explicit `restart`. | Decided; implemented; The one return point after the guards is decided, not yet built (LN-483) |
| R8 | Every context is named. Every `leave` and `restart` names its target, which may be any enclosing context. | Decided; implemented |
| R9 | Conditionals are the arms of a named context (R47). Every arm ends in `leave`, `restart`, or `return`. Guards need not be exclusive or exhaustive (R49, R55). | Decided; implemented; The one return point after the guards is decided, not yet built (LN-483) |
| R10 | Contexts, arms, and function bodies are delimited by braces, which are always required. | Decided |
| R11 | Formatting has one canonical form (K&R braces), defined in the spec and enforced by the tooling. | Decided |
| R12 | Accuracy is declared on types and enforced by the compiler from tracked error bounds. | Decided; redesign for feedback loops open (LN-001) |
| R13 | Every statement ends with `;`. One statement per line. A proof line (`-- requires ...;`, LN-206) ends with `;` too and is not a statement: it starts with `-- ` first on its line, and each line it goes on to starts with `-- ` (L0112). | Decided; implemented (proof lines: 12.1) |
| R14 | No operator precedence. Only a chain of the same associative operator (`+`, `*`, `and`, `or`, `xor`), or a chain of `+` and `-` in any mix, which reads left to right (`a + b - c`; `a - b - c` is `(a - b) - c`, LN-1655), may go without parentheses; every other mix takes them (L0301), and `/` and comparisons never chain (L0302). `not` has no binding order either: an operand that starts with `not` takes parentheses in a chain of `and` or `or`, `(not p__flag) and q__flag` or `not (p__flag and q__flag)` (LN-007, L0301). The operators work on whole arrays and views as on single values, with the same rule: `a + (b * c)`, never `a + b * c` (LN-590, 10.7). | Decided; implemented |
| R15 | Lane stands alone. The compiler generates machine code directly, with no C or other language in the compilation path. | Decided |
| R16 | No user-defined generics. The language provides fixed-capacity building blocks and numeric operations that work on every type. | Decided |
| R17 | `==` and `!=` are allowed only on exact values (no accumulated error). Values that carry error are compared with `compare` (R20). | Decided; floats are compared only with `compare` (L0881) |
| R18 | Angles have both units, `turns` and `radians`. The standard math library is written in turns: wrapping and common fractions are exact, especially with `_r` fractions, where 1/360 turn is exact. Radians come from a declared conversion whose 2π factor carries a declared error, so kinematics written in radians still works. | Decided |
| R19 | `:=` assigns, `==` compares, `!=` is not-equal. A lone `=` is a syntax error. Logical operators are `and`, `or`, `not`, and `xor`. A flag is never compared with `==` or `!=`: it is tested as it is (`p__flag`, `not p__flag`, never `p__flag == true`), and two flags differ by `xor` (`a__flag xor b__flag`; the same is `not (a__flag xor b__flag)`) (LN-144, L0838). | Decided; implemented |
| R20 | Values that carry error are compared with an exhaustive three-way `compare` (above / overlap / below). Every outcome is handled, and outcomes share an arm only by being listed explicitly. No built-in margin: a margin is ordinary arithmetic on an operand. | Decided; implemented in stage 0 on every engine and natively as `start context_x on compare(a, b) { above ... overlap ... below ... }` (LN-008, 5.6, L0880), on whole numbers and floats; error bands wait for declared accuracies (R12) |
| R21 | Text is 7-bit ASCII and its own type: a capacity, declared in brackets (`line__text[80__count_i]`), and the characters in use, every one of them data, trailing spaces too. A character array (`row__character[5__count_i]`) is a plain array, all of its characters data. Text compares by its characters in use (`"ab" == "ab "` is false); a character array only with one of its length; text against characters through a window as long as the text. Text too long for where it is stored is a compile error when its length is known (L0620), and otherwise checked when it runs (L1011) and refused by a proven build. A long text literal is written over several lines as adjacent literals, joined when compiling, one part per line (LN-343, 10.3). | Decided; implemented in stage 0, on every engine and natively (LN-195, LN-230 to LN-234; L0242 to L0247); adjacent literals on one line are L0117 |
| R22 | Integers declare only a range: `variable floor__count_i range -10_000__count_i .. 10_000__count_i := 0;`, after the name and any sizes. Parameters, function results, record fields, and package-level variables declare it explicitly; locals declare it or `range ?` (R98); constants need none. A bound is known when compiling: numbers, constants with such values, an array's or text's `.capacity()`, a constant text's `.used()` (LN-1532), and arithmetic on them; so is an array's size, a collection's capacity and a text's capacity (L0615 says when a constant is worked out only while the program runs). The compiler picks signedness and width by a fixed rule in the spec. A record's bit layout at a boundary is declared apart from it, as an encoding (R23, 5.9). | Decided; ranges implemented in stage 0 on every engine and natively (5.2, L0720-L0725, L1020); a range beyond 64 bits holds 128 bits on every engine (LN-1403), narrower widths not yet (R86); a store proved in range has no check, and `lane build --listing` lists each range check kept or left out; review concerns open (LN-106, LN-026); package-level variables are removed by decision, not yet built (LN-545) |
| R23 | Bit packing is an encoding of an ordinary record at a boundary (LN-207, LN-273): `encoding wheel_speed chassis_can { byte[8], LEAST_SIGNIFICANT_FIRST__BYTE_ORDER, ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING, speed__count_i := bits[first + 3 .. first + 14], unused := bits[first + 15 .. last], }` in a recipe, with the byte order and bit numbering written on every layout, every bit a field's or `unused`, and every raw value decoding; `encoded(value, boundary)` and `decoded(frame, boundary)` convert (5.9). | Decided; implemented in stage 0, on every engine and natively (5.9; L0890-L0894); the type comes first (K5) |
| R24 | The compiler reorders fields of internal records to remove padding, by a documented rule shown in the layout report. Interface records keep their declared layout. | Decided |
| R25 | Unit conversions are declared in `.recipe` files (`unit feet equals 381/1_250 * metres;`) and happen only at a destination (assignment, initializer, argument, `return`, field, queue item), never into a set item or map key. A conversion the compiler proves exact is implicit. One that can round is an error unless the source is followed by its rounding direction, written as an afterthought on the converted value: `distance__feet_i.round_toward_negative()`, `.round_toward_positive()`, `.round_toward_zero()`, `.round_away_from_zero()`, or `.round_nearest_even()` (to the nearest whole number, ties to the even one). Rounding is written nowhere else, except after a division (R104) and as a bakery format's `rounding` (LN-484, 13.2). A float converts implicitly: times the binary64 nearest the factor, rounded to nearest even, its one rounding (LN-900). Every conversion is listed by `lane units`. | Decided; implemented in stage 0 (4.5): the five methods on every engine and natively; the names before them (`round_down`, `round_up`, `round_nearest`) are L0718, which names the replacement (LN-095) |
| R26 | Imports combine a project manifest (pinned libraries), `lib`/`local` keywords with root-relative paths, and explicit item lists: `use local common::parsing { line_length__count_i, digit_value__count_i };`, first in a file. No wildcards, no cycles, no conditional imports; unused imports and imported names that clash with local ones (in any case) are errors (13.3). | Decided; implemented in stage 0, on every engine and natively (L0840-L0849): `local` packages, and `lib` packages of the dependencies the bakery pins (13.2, 13.3); a path joins its names with `::` (`common::parsing`), and the earlier `.` is L0300, whose help gives the path (LN-006); an imported name may be qualified by its module in an expression, `parsing::f(x)` (LN-006, L1381 to L1383) |
| R27 | English keywords over symbols and shorthand. Each keyword has exactly one meaning, and none is a false friend in C, C++, Ada, MATLAB, Python, or Rust. | Decided |
| R28 | Identifiers and keywords are case-insensitive. The formatter enforces one canonical capitalisation. A recipe rejects unit names that collide case-insensitively. | Decided; implemented |
| R29 | Units are spelled out in names (`metres_per_second`, `megawatts`), after a double underscore `__`. | Decided |
| R30 | Canadian spelling, falling back to US spelling where Canada doesn't specify. Applies to keywords, the standard recipe, and documentation. | Decided |
| R31 | Every constant is written UPPER_SNAKE_CASE, whether its value is known when compiling or worked out while running (the compiler tells them apart, K2); every variable, parameter, function, and unit is lower snake_case, a record value included, and so is every type name (`wheel_state`, R79, LN-1317). Case has no meaning to the compiler; the formatter enforces it (LN-003). | Decided; implemented as warnings (L0901, L0902; L0906 for a capital in a type's name) |
| R32 | Retired, see R99: positions are written from an anchor, so a bare index (and with it the zero-or-one choice) no longer appears. Counts measured from `first` start at 0. | Retired |
| R33 | Multi-dimensional arrays are native, with static shapes checked at compile time. NumPy- and Matplotlib-like libraries (`numerics`, `plotting`) come early. | Decided; design proposed |
| R34 | Builds work by convention with zero configuration, plus declarative variants, workspaces, and target files. No build scripts, no conditional compilation. Builds are reproducible bit for bit. | Decided |
| R35 | Lane calling C (a foreign-function interface) is deferred. C calling Lane is planned separately (R54). | Deferred |
| R36 | The documentation tool is named **Cookbook**. | Decided |
| R37 | **All parameters are passed by value and are read-only.** There are no `in`/`out` modes. A **function** is pure: it returns exactly one value (possibly an array or record), has no side effects, reads nothing outside the program (`read_file`, `argument`: L0622, LN-015), and can't call procedures. A **procedure** may have effects such as I/O and may return one value, used only as the whole value of a declaration, assignment, or `return`. A program always starts with a procedure; its result, if it declares one, is the program's status, a choice it declares (R122). Every change to a variable is a visible assignment (`grid := step(grid);`). | Decided; implemented in stage 0, on every engine and natively (7.1, 13.10; L0630, L0631) |
| R38 | Errors are reported through exhaustive outcomes, never exceptions, NaN, or null. A value is readable only inside the arm that checked its status. Outcomes are declared in recipes (`outcome parsed_line { WIRE__PARSED_LINE gives instruction__instruction, MALFORMED__PARSED_LINE, }`; several payloads in parentheses, `gives (data__byte[65_536__count_i], size__count_i range 1__count_i .. 65_536__count_i)`; a collection with its capacity, `gives ranges__ip_range_set[1_000__count_i]`, LN-1105), built as `WIRE__PARSED_LINE(x)` or `MALFORMED__PARSED_LINE`, and handled only with `on` (section 8). Failures are outcomes; ordinary absence is a nullable value (R82). | Decided; implemented in stage 0, on every engine and natively (L0829-L0832) |
| R39 | Context names start with a reserved prefix: `loop_` for a context that loops, every for-each whatever its body (LN-1383) and any context a `restart` names (from any of its arms, or from a context inside it), and `context_` for any other (LN-311, LN-1012). They are written `start context_x { ... } end context_x;`, `start loop_x if c { ... restart loop_x; } end loop_x;` and `start loop_x for item__unit in items__unit { ... } end loop_x;`, so the start line shows whether the block can run again. The end is a statement, and takes a `;` as every statement does, as Ada's `end loop;` (LN-1515). Every function and procedure ends the same way, with its own name, `procedure solve(void) { ... } end solve;`, as Ada ends `end Solve;`, so every block ends one way and a long routine's end says what it ends (LN-1653); C, Rust and Go end with `}` alone. Each context in a function or procedure has its own name, even two that don't nest, so `leave`, `restart` and `end` name one place (LN-1527). | Decided; implemented: the wrong prefix is L0307, whose help gives the right name; neither prefix is L0401; both are reserved for contexts (L0402); a missing `;` after the end is L0219; a routine whose body ends in a bare `}` is L0220, whose help gives `} end name;`, and an end naming another routine or context is L0404; the VS Code extension writes a routine's end, as a context's, when its `{` is typed; a name used twice in a routine is L0414 (one inside another of its name, L0607); a for-each that never restarts, so reads one item, is L0918, a warning, not given in a file that doesn't parse (LN-1533) |
| R40 | Comments are `//` to end of line; there are no block comments. `///` marks Cookbook doc comments (proposed). Newlines are otherwise insignificant to the grammar. | Decided; implemented |
| R41 | Complexity limits (nesting depth, cyclomatic complexity, statements and parameters per function), HIS-style defaults, configurable per project, enforced by the linter. | Decided (LN-075, LN-528): the `lints` block of the bakery is read and checked; the lint itself is not yet built (LN-662) |
| R42 | Array declarations give an explicit size, or, for a local in a routine, an array parameter's shape, `variable copy__count_i[same as xs__count_i] := xs__count_i;`: the parameter's lengths and dimensions' names, starting as a copy of it, in storage of the most the routine's `-- requires` states (LN-058; L0868, L0869). A declaration with a value gives a complete initializer, one item per line with a trailing comma, or the fill form `{ all := <value> }`; an array indexed by a choice may start its list with `all := <value>,` and then name only the members that differ (LN-482); a local with no value is allowed (R112). | Decided; implemented (the fill before LN-482, `{ all <value> }`, is L0233; `all` not first, or a fill alone with a comma, is L0234; `[same as xs]` on every engine and natively, LN-058) |
| R43 | Packages have a `.liner` spec file and a `.lane` body. The `.liner` declares the public constants and signatures, the types and units they use (LN-664), and the encodings of the choices it declares, which go with the choice (LN-1161); an importer lists the constants, types, and units by name like the functions (`use local common::parsing { TEXT_LIMIT__COUNT_I, line_length__count_i };`, LN-340). Implementation substitution (variants, test doubles) happens at the `.liner` boundary through the bakery (R34). | Decided; spec, body, shared constants, and public types implemented in stage 0 (13.3); one variant built, a test program of a program with tasks, which adds a file and replaces no body (11.1, LN-1265); substitution not yet (LN-068); a recipe still can't name a constant (LN-370); a path joins its names with `::` (LN-006, L0300) |
| R44 | Counts use the dimensionless unit `count`, and positions the built-in unit `index` (LN-011, LN-1013). In `first__count_i`, `first` is description and `count` is the type and unit. `count` is how many (a length, a size, a total, an offset); `index` is where (what `find`, `find_last` and `index_of` give, and the anchors `first` and `last`). `index` is a reading of `count` (R101): an index minus an index is a count, an index plus or minus a count is an index, and adding two indexes, or scaling one, is L0716. | Decided; implemented (`count` only scales other units; `index` in stage 0, LN-1013) |
| R45 | A program starts at its **main procedure**, which the bakery names with the key `main:` (`program head {` with `main: head__head_status,`); no procedure is the main one by its name, and libraries have none (K10). A program's other starts have short names in its block (`main_example: example,`, and for a test `test_check: check__verdict,`, LN-1107). On the command line, `lane run file.lane --main <name>` runs the start of that name, else the procedure (`--start` is refused with the new spelling); `lane test` runs the tests. The main procedure has no parameters; its result, if any, is the program's status (R37, R122, 13.10). Nothing calls it (L0640, LN-1330), so its locals are static memory (LN-1125). Stage 0's convention names a program's main procedure after it, with its status as its result: `procedure head__head_status(void)` in `head.lane` (LN-260). | Decided; implemented: a bakery `program` block names each program's main procedure and its other starts (13.2, LN-527, K10, LN-1107, L0895), `--main` chooses another, and `lane test` runs the tests; a call to the main procedure is L0640, and its locals are static memory on both engines (7.5) |
| R46 | A context may carry `if` arms on its `start` line. They are re-checked on every entry, including after `restart`, so a single arm with `restart` is a while loop (see R47). | Decided; implemented |
| R47 | Every condition belongs to a named context: `start context_x if a { ... } else if b { ... } else { ... } end context_x;`. If no arm is true and there is no `else`, the context is skipped. A bare `if` statement is an error (L0209). `leave`, `restart`, and `return` accept a trailing `if cond` (a guard). | Decided; implemented. The dispatch-header alternative is retired (LN-009, wontfix); `on` with arms is the one way; The one return point after the guards is decided, not yet built (LN-483) |
| R48 | Bakery naming: the **bakery** is the build file/manifest, **`.recipe`** files declare types and units, **`.liner`** files are package specs, and **Cookbook** is the documentation tool. | Decided |
| R49 | Only a chain containing `else if` must end with an `else` arm (L0211), matching MISRA C Rule 15.7. An `else` that only exits must carry a comment saying why (L0210). | Decided; implemented |
| R50 | License: Apache-2.0. | Decided |
| R51 | Retired (LN-316): there is no `++`, `--`, `+=`, `-=`, `*=`, or `/=`. A change is an assignment, `x := x + 1__count_i;` (6.2). Each shortcut is a targeted error whose fix-it is the assignment (L0111, L0110). | Retired; the errors are implemented |
| R52 | Lane stands alone: a self-hosted native toolchain takes priority over using existing tools as a certification shortcut. Reviewer advice is adopted only where it doesn't compromise this. | Decided |
| R53 | **No program-wide globals.** State is passed as parameters and returned, often as records. State that persists is the state a task's step takes and returns (LN-500). Tasks and interrupts share data only through shared values and channels; there are no protected objects (LN-502). External data uses the calibration and register storage classes. | Decided; tasks, shared values, channels, and the health step built in stage 0 on the VM, a program with tasks refusing module-level variables (11.1, L0854 to L0859, L0863, L0864), with WCET and response times from `lane timing` (12.3); the kernel not yet (LN-500 to LN-512) |
| R54 | Lane is callable from C: C-ABI exports, C headers generated from `.liner` specs, explicit boundary layouts, an initialization entry point, and validation of incoming values at the boundary. | Decided; built in stage 0 for x86-64 Windows and Linux (`lane build --library`, 13.4; LN-2320 to LN-2338); the Cortex-M4 not yet (LN-2330) |
| R55 | `else if` arms are evaluated in order and the first true arm runs, as in C. Arms need not be exclusive, but an arm whose condition the checker proves always false where it is tested, the arms above it false, never runs, and one proved always true makes the arms below it dead: both are errors (L0728, R100, LN-1488). | Decided; implemented |
| R56 | Multi-dimensional arrays name their dimensions, e.g. `variable grid__flag[x: 140__count_i][y: 140__count_i] := { all := false };`, indexed `grid__flag[x: first + 3__count_i][y: first + 5__count_i]`, viewed `grid__flag[y: first + 2__count_i]`, with length `grid__flag.x.capacity()`. Each dimension has its own bracket with its name (LN-1656), so a row `grid__flag[x: first + 3__count_i]` reads as the start of an element; the form before LN-1656, every dimension in one bracket with commas, is L0221. Every index and view names the dimensions it fixes or narrows, in any order, and every dimension it doesn't name is whole (R84, LN-2600); `all` is not written in an index (L0823), and the declaration's order fixes only the layout; a parameter names them without sizes, `grid__flag[x:][y:]`, and an argument (or a whole array assigned or returned) names the same ones in the same order, or maps its own to them in the call, in any order, `total__count_i(grid__flag[x is row][y is column])`, which turns it when the order differs (LN-475). A one-dimensional array names none. See 10.1. A view may rename a dimension it keeps whole, `other__count_i[row is x][col is y]`, its brackets in any order, so arrays of other names meet in one array operation (LN-596, 10.7); the arrays of an operation name the same dimensions in the same order (L0637). | Decided (owner, 2026-11-20; mapping, 2026-11-21); implemented in stage 0, on every engine and natively (L0633-L0639), renaming in a view (LN-596) too |
| R57 | No overloading of names or operators. | Decided |
| R58 | `.capacity()` is the fixed capacity: an array's length (`array.capacity()`, also on a row, `grid[first].capacity()`, and a named dimension, `grid__flag.x.capacity()`), a text's capacity, a collection's. It is known at compile time for a declared array, and at run time for a `name[]` parameter (R75). `.used()` is how much is in use now: a text's characters, a collection's items (R92). An array is always full, so it has no `.used()` (L0242). Both take parentheses (L0215). The spellings before LN-006, `.capacity()` and `.used()`, are L0240 and L0241, whose help writes the new one. | Decided; implemented (LN-006, LN-231) |
| R59 | Floating point is **allowed but discouraged** (owner decision): float literals are named numbers ending `_f` (`0.5__count_f`; zero is `0.0f`, LN-1144), float names end in `_f` (R70), and a lint warns wherever fixed point (`_q`) or fractions (`_r`) would meet the declared range and accuracy. It is an opt-in profile of IEEE 754 binary64 and binary32 (LN-025). | Decided; implemented in stage 0 on every engine and natively (5.1): binary64, and binary32 where a unit's recipe says `float 32` (LN-620); the opt-in waits for the bakery (LN-625); the lint is not built |
| R60 | Float literals always show a fractional part: `1.0__count_f`, never `1__count_f` (L0312), and a bare zero `0.0f`, never `0f` or `0.f`. | Decided; implemented (L0106, L0312), with an exponent whose sign is always written, `6.022e+23__count_f` (LN-621); the name replaces the `f` suffix (LN-1144) |
| R61 | Bit-pattern literals are written in hex (`0x0`) or binary (`0b0`), never in decimal (LN-985, LN-1344): a whole-number literal where a bit pattern is held, passed or compared is L0315, whose help writes it in hex (`constant LOW_BYTE__BITS32 := 0xFF;`, `flags__bits8 == 0x0`). A whole number (`_i`) is written in decimal, or in binary or hex where it stands for a raw code, named as every number is: `0b1111_1111_1111__kilopascals_i` is the whole number 4095 in kilopascals wherever it stands (LN-994, LN-1395). | Decided; implemented in stage 0 (a bare binary or hex number is always a bit pattern, L0311 where a whole number is wanted; a named one, like a decimal one, at most 2^127 - 1, L0106, LN-1403, LN-1576) |
| R62 | DMA buffers are a storage class with ownership: handing a buffer to the hardware makes reading it a compile error until completion hands it back; the built-in passes the address and does cache maintenance, so user code never sees an address. | Decided; design proposed (LN-071) |
| R63 | **Bit patterns:** `bits8/16/32/64` values (named `x__bits32`), with per-bit `and`/`or`/`xor`/`not`. A `%` suffix means "wraps around": `+%` `-%` `*%` are wrapping arithmetic (Zig's convention), `<<`/`>>` shift (bits fall off), and `<<%`/`>>%` rotate (bits wrap around to the other end). Plain `+`/`-`/`*` on bit patterns is an error. The same `+% -% *%` are the arithmetic of a wrapping range (LN-028, 5.7), where plain arithmetic is an error too. No mixing with numbers or other widths without `to_bits32(n)` / `to_count(x)`. **Every shift amount is defined:** shifting by the width or more gives 0; rotating by n rotates by n mod width (C leaves large shifts undefined). | Decided; implemented |
| R64 | Remainder and modulo are Ada-style keywords: `a rem b` has the sign of `a` (pairs with `/`), `a mod b` has the sign of `b` (`-7 mod 3` is 2, for wrapping negative coordinates). There is no `%` operator (L0116); the `%` suffix means wrapping on bit patterns. | Decided; implemented |
| R65 | `/` on whole numbers rounds as written after it (R104); `rem` gives the remainder of `(a / b).round_toward_zero()` (R64). Division by zero must be proven impossible. Proposed lint: warn on `(a / b).round_toward_zero() * c`, which loses precision ("divide last"). | Decided; implemented (LN-064, LN-186) |
| R66 | A function's name carries its result's unit and stands for its result in `-- ensures`: `function ground_speed__knots_q(...)`. A procedure that gives a result carries its unit the same way (`procedure read_word__text(...)`, R37); one that gives nothing carries none. | Decided; implemented |
| R67 | The setup check is `lane preheat`; `lane help` explains everything for newcomers. | Decided; implemented |
| R68 | Comments must not repeat what the code states; enforced by a lint for repeated values and by checked name references in doc comments. | Decided; tooling planned (LN-142) |
| R69 | No lambdas and no built-in aggregate forms; users write ordinary functions. | Decided |
| R70 | Every number's name ends with a representation letter after its unit: `_i` whole number, `_q` fixed point (embedded engineers' Q format), `_r` bounded fraction (rational), `_f` float. Example: `steps__count_i`, `altitude__feet_q`, `gear__ratio_r`, `drag__newtons_f`. Flags, characters, text, bit patterns, records, and choices take none (L0409). The compiler also takes none for `byte`. | Decided; `_i`, `_q` and `_f` implemented. `_r` is implemented in stage 0 on every engine and natively as a local, a parameter or a result (5.1, LN-066; not yet built elsewhere, LN-1898) |
| R71 | Retired: `here.` would only be a second way to write a local call (unqualified already means local). | Retired |
| R72 | Input/output and utilities such as `write_output` and `read_file` come from standard-library packages that a program imports, since not every project needs them (e.g. embedded targets without a console or files). | Decided; imports exist (R26), the standard-library packages don't yet (LN-125) |
| R73 | A variable, constant, or parameter may not share a name with a function (L0410), even though the compiler could tell them apart. | Decided; implemented |
| R74 | Units are written in their plural, naturally readable form: `altitude__feet_q`, `speed__metres_per_second_q`, `torque__newton_metres_q`, `steps__count_i`. One spelling per unit, declared in the recipe (including irregular plurals such as foot to feet, and invariant ones such as hertz). | Decided; applied to all code |
| R75 | Array parameters are written `name[]` and take any length: the length travels with the array (as Ada unconstrained arrays and Rust slices do), so one compiled function serves every size, with no hidden generic copies. A text parameter (`line__text[]`) takes any text, its characters in use and its capacity. A required size is a precondition (`-- requires name.capacity() == 16;`), not a second syntax (L0413). A parameter without brackets is a single value (L0411). A copy of one is a local of its shape, `[same as xs]` (R42, LN-058); a local of a fixed size takes a copy only when the routine states the length equal, `-- requires xs.capacity() == 16;`, since otherwise it would stop when it runs (L0877, LN-1652; text is copied by what it holds). | Decided; implemented (LN-006, LN-231, LN-058, LN-1652) |
| R76 | For-each contexts: `start loop_each for item__unit in array { ...; restart loop_each; } end loop_each;`. `restart` moves to the next element, `leave` stops early, and the item is a read-only copy. | Decided; implemented |
| R77 | Every context has `.restarts()`, `loop_x.restarts()`: how many times it has restarted, starting at 0 (the index in a for-each; the pass number in any loop). Counted loops need no other syntax: `start loop_x if loop_x.restarts() < ROUNDS__COUNT_I {` runs exactly `ROUNDS__COUNT_I` times. | Decided; implemented; natively a counter is kept only where `.restarts()` is read, and in a for-each (certification.md D7 (b)); the bound for never-ending contexts is written `-- decreases` (LN-012, L0955) |
| R78 | Warn on `restarts() <=` (L0905): it runs one extra pass; `< N` means exactly N passes. | Decided; implemented |
| R79 | Records (grouped fields) are declared in `.recipe` files, keyword `record`, and are how a function returns several results. Type names are lower case (`wheel_state`), records, choices, outcomes, and named text types alike, as a type is where it is a value's unit (L0906, LN-1317). A value holding a record is lower case like any variable (`front__wheel_state`, L0902), and a constant one UPPER (LN-003). | Decided; implemented in stage 0, natively too |
| R80 | Choices (enums): one member per line, members numbered implicitly in order (no manual values; outside encodings are declared separately on interfaces), members named `NAME__CHOICE` like constants (`AND__GATE`), variables lower snake (`kind__gate`). A choice declared `ordered choice gear { ... }` compares its members by their order (`<`, `<=`, `>`, `>=`, `minimum`, `maximum`, LN-300); any other refuses ordering (L0810). An outside encoding is declared in a recipe, apart from the choice, or in the `.liner` that declares the choice, which it then goes with (LN-1161): `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, ... }` (LN-301: one line per member, written `:=` as in a keyed list; `exit_code` is the process status, R122; any other boundary is a bit encoding's, where each code, written in binary or hex (L0837, LN-985), decodes to one member and `null := 0b11,` names a code that means `null`, 5.9; L0836). | Decided; implemented in stage 0, natively too, `ordered` choices too (LN-300); the type comes first, `encoding head_status exit_code` (K5; the older order is L0235) |
| R81 | Acting on a choice, outcome, or nullable value uses `on`: `start context_apply on kind__gate { AND__GATE { ... } OR__GATE, NOR__GATE { ... } } end context_apply;`. Every case is handled exactly once, there is no fall-through, and several values may share one branch. | Decided; implemented in stage 0, natively too (choices, outcomes, and nullables); natively the last branch is taken without a compare and nothing follows the branches (R100) |
| R82 | Nullable values: one marker, `_n`, always last, after the representation letter for numbers (`best__position_i_n`, `reading__knots_q_n`) and after the unit or type for anything else (`found__flag_n`, `name__text_n`); on an array it marks the elements (`signals__count_i_n[729__count_i]`); a collection is never null and holds no null items, so its name never ends in `_n` (L0409, whose help points to an outcome for "a collection, or malformed", LN-1105). The older `_ni` is L0409, whose help gives the new name (LN-005). They are handled with `on` (R81) using `null { … }` and `not null { … }` branches (R94); inside `not null` the value is known to be present. A guard (`leave`/`restart`/`return … if x is null;`) also proves it present for the rest of the block; the lines after a context know what every path out of it knows, a store of a value that is never null proves its place, and a map's lookup with a plain key is checked as a name is (section 8, LN-1520, LN-1522). | Decided; implemented in stage 0, natively too |
| R83 | Containers start empty with `:= {}`; items may be listed to pre-fill them, as with arrays (a queue or set; a map starts empty). | Decided; implemented in stage 0, natively too |
| R84 | Views (windows into any array, internally a pointer, a length per dimension, and a step per dimension, existing only for the statement or call that reads them): `line__text[first + 6__count_i .. first + 12__count_i]` (the 7 elements from 6 after `first` to 12 after it, both ends included, LN-010), `line__text[first + 6__count_i .. last]` (to the end). On an array of more dimensions each one a view fixes or narrows is named (R56), in any order: a position drops it, a range keeps it, and a dimension not named is kept whole: `grid[x: first + 2__count_i .. first + 4__count_i][y: first + 4__count_i .. first + 8__count_i]` is a 3 by 5 block, `grid[y: first + 2__count_i]` a column, `grid[x: first + 1__count_i]` a row; `all` is not written in an index, so `grid[x: first + 1__count_i][y: all]` is L0823, as `[y: first .. last]` and a one-dimensional `x[all]` are, each with a help that drops the bracket (LN-254, LN-1656, LN-2600). A view is read where it is written, a constant in a block may hold one for the rest of the block, a snapshot that is read in place when nothing writes its array meanwhile (LN-1103), and a view of a variable is also a place of `:=`, which writes the array (R113). Both ends are positions, anchored (R99); an empty view ends one before it starts, and an end further back is L0232. The form before LN-010, `[first + 6__count_i for 7__count_i]`, is L0231, whose help gives the end. See 10.4. A view is an operand of an array operation and the place it is computed into (LN-590, 10.7). | Decided; implemented in stage 0, natively too: blocks, columns, and view places on every engine (LN-250); a view of text is text, as long as the view (LN-195), and a column of characters is a character array |
| R85 | Methods without OOP: `x.f(args)` means `f(x, args)`, in expressions only. There is no statement shorthand for changing `x`: a change is always written `x := x.f(args);` (R37). With the same variable on both sides, `x := x.f(...)` updates `x` in place: a language rule, not an optimisation, so no copy of `x` is ever made and the stack and timing a program states don't rest on something hidden (LN-312, 7.2). No inheritance, no dynamic dispatch, no hidden `this`. | Decided; implemented (the statement form is L0809; the update runs in place on every engine and natively) |
| R86 | Whole-number widths come only from declared ranges (R22); there is no default width. A whole number whose declared range goes beyond 64 bits is held in 128 bits, and one whose range goes beyond 128 bits in 256, on the VM and natively (LN-1403, LN-1940): the smallest of 64, 128 and 256 bits that holds the range, fixed when compiling, as Ada lets a range choose its type: no new letter or type name. 256 bits is the widest (`semantics::MAX_BITS`, one constant; LN-2450 asks whether it should be wider); a range beyond it is L0723 (calculated) or L0106 (a literal), and the message gives the range and the widest. So is a literal or constant beyond 64 (or 128) bits, an operation with an operand that wide (as wide as its widest operand), a `range ?` local such a value is stored in (LN-1570), and a `range ?` local whose calculated range passes 64 or 128 bits (LN-1753); every other whole number is held in 64. Every intermediate fits its width or stops with L1009 (`semantics.rs`, `semantics::wide` and `semantics::huge`, the one definition the VM, native code, constant folding, and the ranges share; `int.rs` is the fixed-width arithmetic beneath, no heap allocation). A narrower operand meeting a wider one widens, exactly, and arithmetic on narrower numbers whose result goes straight into a wider name (a declaration's value, an assignment, a `return` from a wider function, an argument for a wider parameter) is done in the name's width, all of it (LN-1572, LN-1745); a value narrows only where it is stored into a declared range of a narrower width, which is checked (L1020) or proved, and anywhere else a 64-bit number is needed it is L0866, but for `to_float`, which rounds it once to the nearest float (LN-1575; binary64 only for 256 bits). A fixed-point range beyond 64 bits of steps is held in 128 bits too (LN-1573), and no wider (LN-2451), and a fixed-point product converted where it is stored is one operation, exact inside, so only its rounded result must fit (LN-1746). Narrower widths following from ranges are the next step. `lane ranges` shows the width each range implies. | Decided; 64 and 128 bits implemented on every engine, 256 on the VM and x86-64 (WebAssembly, Cortex-M and the FPGA refuse it by name), and the overflow checks the ranges prove left out natively (5.2a); narrower widths next (LN-106) |
| R87 | No constructors: records are built with a literal naming every field, and setup logic lives in ordinary functions that return a record. No inheritance: composition plus variants handled with `on` instead. | Decided |
| R88 | All maps and sets are sorted: predictable lookup time (no hash-collision worst case), ordered iteration, and deterministic behaviour. | Decided; implemented in stage 0, natively too |
| R89 | A collection's kind is part of its name, after the element type: `todo__point_queue`, `seen__point_set`, `signals__wire_name_to_count_i_map` (R92, R95). | Decided; implemented in stage 0, natively too |
| R90 | Comments and documentation follow a controlled English modelled on ASD-STE100 Simplified Technical English (one instruction per sentence, short sentences, active voice, words with one meaning), using **Lane's own dictionary**, named **Lane Plain English**, so nothing copyrighted is shipped. (Teams needing official STE compliance can load the real ASD-STE100 dictionary into the same checker.) A lint checks it, and a helper suggests rewrites. | Decided; not yet implemented (LN-141) |
| R91 | Operators stay words throughout (`and`, `or`, `not`, `xor`, `rem`, `mod`). There is no null default and no shorthand for one (no `otherwise`, no `??` or `?:`, no declared defaults): a nullable value is handled with `on` (R81), or with `leave`/`restart`/`return … if x is null;`, after which `x` is known present (R82), or a context that stores a default where it is null (`start context_d if x is null { x := 0; leave context_d; } end context_d;`, LN-1522). Null tests are `is null` / `is not null` (R94). | Decided; implemented (`otherwise` is not a keyword; writing it, `??` or `?:` is L0825, which names the three ways; whether to add a default is LN-1542) |
| R92 | Collections are `queue`, `set`, and `map`; one queue kind serves as both FIFO and LIFO. Sets and maps are sorted (R88). Collection methods never change the collection: a change is an assignment (R37). `q := q.add(x);` puts an item in (at the end of a queue; a map's is `m := m.add(key, value);`, which only adds a key that is missing, and `m[key] := value;` only updates a key known present, L0839, LN-1524; an add of a key known present is L0878, and a run that adds a key already there stops, L1027, LN-1550). `first()` / `last()` give the first or last item, or null (oldest or newest in a queue; smallest or largest in a set or map, where they give the value). `q := q.without_first();` / `q := q.without_last();` remove it. `contains(x)` gives a flag on a set (an item) or a map (a key). A queue read with `first()` is FIFO, with `last()` LIFO; a sorted set read with `first()` is a priority queue (records compare field by field, in declaration order). `q := q.add(x);` updates `q` in place, by rule (R85, LN-312). | Decided; implemented in stage 0, natively too |
| R93 | Keywords are lowercase (one written otherwise, `True`, is still the keyword, with a warning, L1380, LN-1481), and each is reserved everywhere in its own kind of text (K11): source words in every source file and the bakery; proof-line words (`requires`, `ensures`, `decreases`, `invariant`, `recursion`, `derives`, `from`) only inside a proof line, after its `-- `; `ordered` only in the files that declare types, recipes and `.liner` specs (LN-300); bakery words only in the bakery; `channel` and `shared` only as the last word of a connection's name, as `queue` is of a collection's (LN-512). Outside its own kind of text a word is an ordinary name. Within its kind it is never a name. Capitals are reserved for fixed values (constants, choice members); every other name, a type's included, is lower case (R31, LN-1317). Syntax colouring is provided for several editors from one shared keyword list, which gives each word its scope (`lane keywords`). | Decided; implemented: the proof-line words are keywords only in proof lines, in stage 0's and stage 1's lexers and in the editor grammars; `ordered` only in recipes and specs (stage 1 lexes programs, where it is a name); the bakery's scheduling words are reserved in the bakery, where they name no block, and `channel` and `shared` end a connection's name (LN-512, 11.1); `reading`, `of`, and `offset` are reserved everywhere (LN-096) |
| R94 | Null tests use SQL's words: `x is null`, `x is not null`. `== null` and `!= null` are errors. The `on` branches are named `null` and `not null` (two words). | Decided; implemented in stage 0, natively too |
| R95 | Map names give the key type first, then the value type: `signals__wire_name_to_count_i_map` (keys are `wire_name`, values are whole numbers). Sets need no joining word: `seen__point_set`. Text keys use a named text type from the recipe (`type wire_name is text[2]`), so the key length is declared once. | Decided; implemented in stage 0, natively too |
| R96 | Lane ships no units. Every unit, including compound units, is declared by the project in its recipes. A compound unit is declared from other declared units with `*` and `/` (`metres / seconds`), so its declaration never depends on how its name reads. Only `count`, `index` (a position, a reading of `count`, LN-1013), `flag`, `character`, `text`, `byte`, and `bits8`-`bits64` are built in; there is no built-in exit-status unit (R122). An array operation has the unit rules of the same operation on one element; a sum of readings is refused, a minimum or maximum of readings is a reading, and `.count_of(v)` is a `count` (10.7). | Decided; implemented in stage 0 (4.3), compile time only |
| R97 | Declarations come before logic in every block: each block (a function body or a context arm) declares its constants and variables first, then its statements. Names are scoped to their block, and a name may not reuse one from an enclosing block in any case (L0607). | Decided; implemented (L0627) |
| R98 | A whole number declared with range `?` gets its range calculated by the compiler from the declared ranges of everything it is computed from. Ranges are declared at boundaries (recipe types, parameters, record fields, function results); `?` is for the values in between. When a range can't be calculated (e.g. a running total in a loop with no bound), it is a compile error asking for a declared range. A reduction's range is calculated from the elements' declared ranges and the array's lengths: a sum of `n` elements in `lo to hi` lies in `n * lo to n * hi`, a count in `0 to n` (LN-592, 10.7). | Decided; implemented in stage 0 (5.2, L0723); the checks its ranges prove away are absent from native code (R100) |
| R99 | Every index and view start is written relative to an anchor, `first` or `last`, or a position held in an `index` value (LN-1013), optionally plus or minus counts, read left to right (R14): `x[first]`, `x[first + i]`, `x[last - 1__count_i]`, `x[first + w - 1__count_i]`, `x[first + loop_walk.restarts()]`, `line__text[first + 6__count_i .. first + 12__count_i]`, `line__text[at__index_i + 1__count_i .. last]`. The anchors are positions, `index` values: `first` may stand anywhere (`at__index_i - first` is how far a position is from the start, a count), and `last` only inside an index or a view, whose array it ends. In text, positions are only inside the used part, and `last` is the last character in use (LN-231); the old third anchor, `x.used()`, is retired (`x[x.used() - 1]` is L0246, whose help gives `x[last]`). A context's pass number is a count, not an anchor (LN-316): `x[loop_walk.restarts()]` is L0827, whose fix-it adds `first + `, so nobody needs to know where counting starts. Bare numbers and bare `count` variables are not indices, so there is no 0-or-1 question. Positions held in variables (from `find`, `index_of`) are `index` values, counted from `first`, and are their own anchor: `x[at__index_i]`, never `x[first + at__index_i]`, which adds two positions (L0716); `.find` on a view gives a position in the view. An index outside the array is an error, never a wrap-around, and its message names positions from `first` too, `first + 4 is past last (first + 2)`, with the dimension in an array of more than one (L1001, LN-1482). A position is never printed, since that would show where counting starts: `{at__index_i}` is L0867, whose help prints `at__index_i - first`, a count (LN-1482). The anchor is written once: a count after it holds no `first` or `last` (`x[first + (first + w)]` is L0826). | Decided; implemented in stage 0, natively too (L0827, L0826, L0246; an index into an empty array says it is empty, L1001); a constant position inside a declared array (`x[first]`, `x[last - 1__count_i]`) has no run-time check natively (R100); a position in text is always checked, since text's length changes with each store |
| R100 | No dead code, including no "defensive" checks the compiler can prove never fire. Values from outside the program (hardware, files, other partitions) enter with their raw range and are validated where they enter; that validation is live code, not defensive code. Protection against hardware faults (bit flips) belongs to the system (ECC, lockstep cores), not to unreachable checks. | Decided; applied to native output in stage 0: no range check a range proves (R22), no overflow, division, or bounds check the intervals prove (5.2a), no bounds check on a choice index or a constant position, no stop after an `on` (its last branch is the fall-through), no stop after a body every path of which returns, no jump that could never run, no restart counter nobody reads, `last` of a call's result without a second call, and a failure certain from the program is a check error rather than a compiled stop: a type error (L0834), a store always outside its range (L0724), an index or a view always past an array of known length (L0726), a divisor always 0 (L0727), and an array operation or `==` on arrays of different known lengths (L0922) (LN-1487); a condition, or a part of one, always true or always false where it is tested is a check error too (L0728, LN-1488, 5.2a). `lane build --listing` shows every check kept or left out, with the reason (certification.md 4) |
| R101 | Readings and differences are distinct units. A recipe declares a reading scale on a difference unit with the keyword `reading`, optionally with an offset: `unit kelvin;`, `unit celsius is reading of kelvin offset 27_315/100;`, `unit timestamp_seconds is reading of seconds;`. Reading minus reading gives a difference; reading plus or minus a difference gives a reading; adding two readings, or scaling or multiplying a reading, is an error. Converting a reading applies the scale and the offset; converting a difference applies only the scale. | Decided; implemented in stage 0 (4.3-4.5), on every engine and natively; the earlier `is point of` is L0850, which names `reading` (LN-096) |
| R102 | An array may be indexed by a choice instead of a position: `constant RIGHT_OF__HEADING[heading] := { NORTH__HEADING := EAST__HEADING, ... };` lists every member exactly once, or starts with `all := value,` and names only the members that differ, each at most once (`{ all := 0, NORTH__HEADING := 5__count_i, }`, LN-482), and `x[kind__gate]` reads it. | Decided; implemented in stage 0, natively too (L0828), with no bounds check: a choice always holds one of its members (R100) |
| R103 | A set's sort order may be chosen per set, not per record type. Without an `order` clause, items sort ascending by their fields in declaration order (as map keys always do; maps take no `order`). With one, it names every field exactly once and gives each a direction: `order (count__count_i descending, letter__character ascending)`. A set of single values gives one direction and no field: `order (descending)`. An `order` clause identical to the default is an error. The order decides which items are equal and is part of the set's type, so a parameter or a function's result that takes such a set writes it too (10.5). `order`, `ascending`, and `descending` are keywords. | Decided; implemented in stage 0, on every engine and natively (L0833) |
| R104 | Whole-number division `/` that can leave a remainder must say how it rounds, with the same five methods as conversions: `(total__count_i / parts__count_i).round_toward_zero()`. Division the compiler proves exact needs none: the divisor is the constant 1 (or -1), or both sides are constants that divide evenly (5.3). `rem` and `mod` are unchanged. | Decided; implemented in stage 0 (5.3, L0717) on every engine and natively, in ranges and units too; the Advent of Code and coreutils programs say how each of their 42 divisions rounds (LN-064) |
| R105 | Digit separators: `_` between digits. A decimal literal of four or more digits must group by threes from the right (`1_000`, `2_015`, `4_294_967_295`, a 128-bit `170_141_183_460_469_231_731_687_303_715_884_105_727`), and a fraction of four or more digits by threes from the point (`0.000_5`, `0.000_25`); three or fewer have no `_` (`999`, `0.125`) (LN-1402). Hex and binary literals of more than four digits group by fours from the right (`0xFFFF_FFFF`), and four or fewer have no `_` (`0xFFFF`) (5.1). | Decided; implemented in stage 0 (L0107, whose message shows the number grouped); the editor grammars colour grouped numbers (LN-063) |
| R106 | `and` and `or` evaluate left to right and stop as soon as the result is known, so a safety or null test can guard the comparison after it: `(x is not null) and (x > LIMIT)`. Coverage uses masking MC/DC (certification D1). | Decided; implemented |
| R107 | The standard library includes a state machine library. | Decided; design to come (LN-139) |
| R108 | Every number but `0` carries its name, the unit and letter of a value's name after `__` (`1__count_i`, `5__metres_i`, `2.5__volts_q`, `0.5__count_f`, LN-317, LN-1144), in every use: expressions, constants' and variables' values, range bounds, sizes, contracts, and proof lines. A named number stands anywhere without a constant, and its unit is the one where it stands, so renaming a value into a new unit leaves a number the checker refuses. Written bare: `0`, a fixed-point `delta`, a recipe's unit declarations and encodings, and bit patterns, which have no unit and are named by a constant (`LOW_BYTE__BITS32 := 0xFF`). Character and text literals are allowed anywhere. | Decided; implemented in stage 0 (5.1, L0311, L0312, L0313, L0851 for bit patterns; LN-1144), and every program, test program, and code block of the current docs carries named numbers, renamed by the compiler's own L0311 help; before LN-1144, numbers were named constants (LN-188) |
| R109 | A constant takes its size from its value: `constant HASH__TEXT := md5_hex__text(input__text);` needs no `[32]`. | Decided; implemented in stage 0 (10.1, L0852 when the size is known only when the program runs), on every engine and natively (LN-092) |
| R110 | The prover never changes the generated code: proofs remove nothing and add nothing by themselves; code generation follows fixed rules from the source and declared ranges. | Decided (LN-542): the relational domains join the fixed rules (built, prover phase 2: relations, congruences, loop exits, inferred loop bounds, 5.2a); the decision procedure only accepts or rejects (built, prover phase 3: it shows proof lines, never removes a check, 5.2a); the build mode is a fixed rule too: a proven build has no code for proof lines, which it proves instead (13.1) |
| R111 | A division whose result is also converted names both roundings, one per operation: `(d__feet_i / n__count_i).round_toward_zero().round_nearest_even()`. | Decided; implemented |
| R112 | A variable may be declared with no value (`variable space__count_i_n;`); the compiler proves it is assigned before anything reads it, so guards can come between declaration and assignment (LN-199). A predicate after such a declaration (`-- invariant`, LN-546) holds from its first store. | Decided; implemented in stage 0 (4.7, L0628, L0629) on every engine, and natively with no store where it is declared |
| R113 | Whole-array assignment uses the same forms as a declaration: `grid := { all := 0 };` (LN-204). | Decided; implemented in stage 0 (10.1) on every engine and natively: arrays of any dimension, rows, record array fields, text, and views of a variable's array (10.4) |
| R114 | A nullable value must be proven present before it is compared with anything but `null`; comparing two nullables needs both proven (LN-062). | Decided; implemented |
| R115 | Development builds keep run-time checks the compiler can't yet prove; a proven build (`--checks none`, LN-256, LN-1334) refuses to build while any check remains unproven, and lists each one (LN-145). Outside-world failures handled through outcomes don't count against it; a built-in that stops the program on one isn't allowed (LN-223). A proven build proves every proof line written too (LN-552). | Decided; implemented in stage 0 (13.1): `lane build --checks none` and `lane check --checks none --main` list each check the listing keeps (L0853), each call of a built-in that stops on an outside failure (L0872), and each proof line not proved (L0916, L0917; a precondition not shown at its call is an error in every build, L0909, LN-601), for a person or as JSON; after prover phase 2, 703 checks remain unproven in the Advent of Code's 50 `solve`s and 4,094 in the 35 coreutils tools (887 and 4,618 before; 5.2a), and the calls of `argument` and `read_file` are refused; no Advent of Code day passes yet (LN-221, LN-360) |
| R116 | Floating point (R59): no NaN and no infinity (every operation that could produce one is proven not to, or checked as whole-number arithmetic is: a divisor of zero is L1002, a result too large is L1009); one rounding mode, nearest with ties to even; no fused multiply-add; no flushing tiny values to zero; float to whole number only through the five rounding methods (LN-025, LN-202); float to fixed point only through `to_fixed(y)` and one of the five, fixed point to float through `to_float(x)`, rounded once to nearest even (LN-923). | Decided; implemented in stage 0 (5.1) for binary64 and binary32 (LN-620), checked at run time on every engine and natively with SSE2 scalar instructions (single-precision ones at binary32); proofs wait for the prover (LN-623) |
| R117 | Layout, enforced by the formatter (Tin): 4 spaces per level, no tabs; a continued line is indented twice and later continuation lines stay there; at most 90 characters per line (two panes side by side on a 1080p screen); a long expression breaks before an operator; a line ends at its last visible character, so no line ends in spaces and a blank line is empty, and the formatter removes the rest (a text literal can't run past a line's end, so this changes no value, LN-1674). | Decided; formatter not yet built; the VS Code extension indents a continued line twice on Enter (LN-1667) and removes spaces at line ends on save (LN-1674) |
| R118 | Map keys and set items are never nullable. | Decided |
| R119 | The bakery names every dependency with its full, exact version; there is no "latest" and no version range. An imported item may be renamed with `as` on its `use` line (`use local common::parsing { line_length__count_i as width__count_i };`), and the new name is its only name in the file. | Decided; implemented in stage 0 (13.2, L0884): a version is three whole numbers, pinned with its SHA-256 hash; renaming with `as` (13.3, LN-668, L0260): functions, procedures and constants, the unit kept; a type too, with every name of the file whose unit it is mapped back to its own name (LN-1340, L1384), but not a unit; a second copy of a package is a `copy_of` dependency (LN-470) |
| R120 | There is no `print`. Output goes through `write_output`, which writes exactly what it is given; a line break is written as `"\n"`, and a value in a hole: `write_output("{x}\n");` (10.3). | Decided; implemented in stage 0 (L0862 names the replacement), on every engine and natively; about 1_120 calls were rewritten (210 in the Advent of Code, example, and native test programs, about 910 in the Rust test programs) with byte-identical output; a whole number is written only in a hole (LN-292, L0250), and a hole holds a call, an element, or a field (LN-1240); LN-293 and LN-294 are what remains |
| R121 | A collection is emptied with `q := {}`, the one form in braces it takes after its declaration (a fill or a list is L0616); it keeps its capacity. | Decided; implemented in stage 0, on every engine and natively (10.5) |
| R122 | The main procedure's result, if any, is a choice the program declares to say what each status means, with an explicit encoding to process exit codes at the boundary (R80): `encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, FAILED__HEAD_STATUS := 1, }` in a recipe, or beside the choice in the `.liner` that declares it (LN-1161), covering every member, each in 0 to 255 (L0836). There is no built-in exit-status unit. A start with no result exits 0. | Decided; implemented in stage 0, on every engine and natively (13.10; L0631, L0836); the type comes first, `encoding head_status exit_code` (K5; the older order is L0235) |

### 3.1 Decided, not yet built

The owner has decided these, and stage 0 still accepts the older form
(which this document describes where it says what is built). Each
points at its entry in the register.

| Decision | Entry |
|---|---|
| One return point, after the guards | LN-483 |
| No package-level variables, and no `global` | LN-545 |

| Tasks are steps, with shared values, channels, and a health step (built on the VM, 11.1), timed by `lane timing` (12.3); still to build: budgets enforced by the kernel, coupling coverage, the kernel and native code, time tables, and multicore | LN-500 to LN-512 |


---

## 4. Names, types, units, and recipes

### 4.1 Name structure (R1, R3, R29, R44)

A value name is `description__unit`, plus endings:
- Everything after the single `__` is the **unit**, in its plural form
  (R74), e.g. `metres_per_second`.
- A number's name ends with its representation letter (`_i`, `_q`, `_r`,
  `_f`, R70). A nullable value adds one marker, `_n`, always last: after
  the letter for a number (`best__position_i_n`), after the unit or type
  for anything else (`found__flag_n`) (R82, LN-005). On an array the
  marker marks the elements (`signals__count_i_n[729__count_i]`). A collection's
  kind comes last (`_queue`, `_set`, `_map`, R89, R95).
- Words before `__` are free **description** (`indicated`, `first`).
- Some units name the type as well: `count` in `first__count_i` is the
  type and the unit (R44). A choice or record value carries its type as
  the unit (`kind__gate`, `front__wheel_state`, R79, R80), with no
  representation letter (R70).

Shape rules (implemented, L0403): no leading or trailing `_`, no `___`,
and at most one `__`. Every value's name has a unit (LN-380, L0406): a
variable, a constant, a parameter, a for-each item, a record's field,
and an outcome's payload. So every type is known from the names alone,
and a certain type error (`x := "a"` into a number) is found when
checking, never when running; a name with no unit used to be a number
or text by its value, so that store checked and stopped when run.
A function's name carries its result's unit (R66,
L0405); a procedure's name has none unless it gives a result. Context names start with
`context_`, and nothing else may (L0401, L0402).

The type comes from the unit and the representation letter, never from
the description (LN-002): in `line_length__count_i` the type is `count`,
and `line_length` only says what the number is for.

### 4.2 Case and spelling (R28, R30, R31)

- Identifiers and keywords are case-insensitive, as in Ada, Fortran, and
  Pascal. `Airspeed__KNOTS_q` and `airspeed__knots_q` are the same name, and
  the formatter writes one canonical form. A keyword is written in lower
  case: `True` is `true`, with a warning (L1380, LN-1481), as a name's
  case is warned of. Ada and Pascal accept `True` silently; C, Rust and
  Python, being case-sensitive, read it as another word.
- Case-insensitivity makes symbol pairs such as `MW` (megawatt) and `mW`
  (milliwatt) collide, which is why units are spelled out (R29) and why a
  recipe rejects case-insensitive collisions.
- Every constant is UPPER_SNAKE_CASE, known when compiling or worked
  out while running (`constant TOTAL__COUNT_I := f(x__count_i);`);
  variables, parameters, functions, and units are lower snake_case, a
  record value included (`front__wheel_state`), and so are type names
  (`wheel_state`, `wire_name`) (R31, LN-003, LN-1317): a type is a unit,
  and reads the same where it is declared and where it ends a value's
  name. Case carries no meaning, so the `constant` keyword is still
  required.
- Canadian spelling: `metre`, `litre`, `colour`; US where Canada doesn't
  specify.
- Unit names are plural, with one spelling per unit declared in the
  recipe (R74): `altitude__feet_q`, `frequency__hertz_q`.

### 4.3 Recipe files: the type and unit registry

A `.recipe` file declares the types and units for its folder and every
subfolder. Subfolders may **add** entries but never redefine inherited
ones. Recipes are written in a declarative subset of Lane, using the
same parser, so there is one grammar to qualify. **Lane ships no units**
(R96): every dimension, unit, compound unit, and conversion is declared
by the project in its recipes. Only the types that aren't measurements
are built in: `count` (a plain number of things), `flag`, `character`,
`text`, `byte` (raw data, 13.10), and `bits8`-`bits64`. Recipes for SI or aviation units may be published as examples
to copy, outside the language.

A recipe declares:
- **Units:** a base unit is its own dimension (`unit metres;`), a
  compound unit is a product and quotient of declared units
  (`unit metres_per_second is metres / seconds;`), a scaled unit has
  an exact rational conversion factor (`unit feet equals 381/1_250 *
  metres;`, R25), and a reading scale is declared with `reading` on a
  difference unit, with an exact offset (`unit celsius is reading of
  kelvin offset 27_315/100;`, R101). Each may end with `float 32`
  before its `;` (LN-620): its floats are then IEEE 754 binary32, and
  binary64 otherwise (5.1). Later: a complete LaTeX rendering for display.
  Nothing is generated from unit structure or from how a name reads.
- **Quantity kinds:** speed is length per time. Torque and energy are
  distinct kinds even though they share a dimension.
- **Domain types:** a quantity kind plus range, resolution, and accuracy.
- **Declared operations** (R4).
- **Records and choices** (section 8).
- **Encodings** (R80, R122, LN-301): what a choice or a record is at a
  boundary, apart from the type. A choice's gives each member its value
  (`encoding head_status exit_code { SUCCESS__HEAD_STATUS := 0, ... }`,
  13.10); a record's is a bit layout (`encoding wheel_speed chassis_can {
  byte[8], ... }`, 5.9). One line each, written `:=` as a
  keyed list is, and one encoding of a type at each boundary.
- **Commands** (LN-198, 13.10): the options and positional words a
  program takes, which its main procedure gets as one record.

Sketch (the `unit ...;`, `unit ... is ...;`, `unit ... equals ...;`, and
`unit ... is reading of ...;` lines are implemented; renderings,
quantities, types, and operations are provisional):
```
unit metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit feet equals 381/1_250 * metres;
unit knots equals 1_852/3_600 * metres_per_second;
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit timestamp_seconds is reading of seconds;

unit feet {
    render "\mathrm{ft}";
}

quantity distance measures length;
quantity duration measures time;
quantity speed measures length per time;

type airspeed is speed {
    range 0 .. 400 knots;
    resolution 1/10 knots;
    accuracy 1/2 knots;
}

operation distance / duration gives speed;
```

**Stage 0** implements a first slice. Before checking a file (a program
or a package) it reads every `*.recipe` file in the file's folder and in
each folder above it up to the project root, the folder holding
`lane.bakery` (13.2; without one, only the file's own folder), each
folder's in file-name order: a recipe applies to its folder and every
folder below it. Those recipes hold only `record`, `choice`, `outcome`,
named text type, and `unit` declarations (anything else is L0801; one of
these in a `.lane` file is L0802). Problems in a recipe are reported
with the recipe's file name.

**Units (R96, implemented in stage 0, compile time only):**
- **Declarations.** `unit metres;` declares a base unit, its own
  dimension. `unit metres_per_second is metres / seconds;` declares a
  compound unit from declared units and `count`, with `*`, `/`, and
  parentheses under R14 (no precedence: `metres / (seconds * seconds)`;
  `a * b / c` is L0301 and `a / b / c` L0302). `unit feet equals
  381/1_250 * metres;` declares a scaled unit (R25, 4.5): an exact positive
  factor (a whole number, `a/b`, or a decimal such as `0.304_8`, read
  exactly), then `*` and the units it applies to, which may be compound
  (`unit knots equals 1_852/3_600 * metres_per_second;`). The `*` ends the
  factor (LN-390): written side by side, `unit feet equals 2 - metres;`
  read `2 - metres` as the factor, and the grammar had four LL(1)
  conflicts; now it has none (`grammar.md` 6.1). `unit celsius is
  reading of kelvin offset 27_315/100;` declares a reading scale (R101):
  its readings are points on the scale of its difference unit, the unit
  after `of`, and the offset is where its 0 is, in that unit (an exact
  number of either sign, as for factors; absent is 0, as in `unit
  timestamp_seconds is reading of seconds;`). `reading`, `of`, and
  `offset` are source keywords, reserved in all source (R93),
  so no record, unit, or value is named `reading` or `of`; the earlier
  spelling `is point of` is L0850, which names `reading`, and `point` is
  an ordinary name. Compared: Ada and SPARK, Rust, and C reserve all
  their keywords everywhere (C# and Kotlin have contextual ones, which
  read as names in one place and keywords in another); Lane follows the
  first group, so a word has one meaning in every file. Every recipe in the folder shares the
  units, and order doesn't matter. L0711 rejects a unit declared twice
  (names ignore case), a component that isn't a declared unit, a unit
  defined as one other unit (a second spelling, R74; also with a factor
  of 1), a dimensionless one (that is `count`), a cycle, a factor of zero
  or below, an offset after `equals` (`equals 1 * kelvin + 273`, whose
  help shows the reading scale to write), a reading scale of `count`, of
  an undeclared unit, or of another reading, an offset that isn't an
  exact number, a reading used in another unit's definition, and a name
  that is built in, is a record, choice, or named text type, or ends
  like a representation letter or collection kind.
- **A value's unit comes from its name**: the part between `__` and the
  representation letter (`kilometres_per_second` in
  `speed__kilometres_per_second_i`). `count` is dimensionless. Flags,
  characters, text, bit patterns, records, choices, and named text types
  are not measurements and are not checked; a collection gives its
  item's unit (a map: its key's and its value's) to what is read from it.
  A name whose unit no recipe declares is L0710, reported once per unit
  with the line to add (`unit teaspoons;`, or a likely compound
  definition for `x_per_y`, `square_x`, `cubic_x`).
- **A unit is a dimension and a scale:** each base unit's power, after
  expanding compound units, and an exact rational scale relative to the
  base units, so `metres / seconds` is `metres_per_second`, and
  `kilometres / hours` (with `unit kilometres equals 1_000 * metres;` and
  `unit hours equals 3_600 * seconds;`) is metres per second at 5/18. A
  compound unit built from scaled units gets its scale from them.
  `feet` and `metres` have the same dimension and different scales:
  they convert where a value is stored (4.5), and nowhere else. A
  reading's unit also has a zero, in base units: `celsius` has kelvin's
  dimension and scale, and its 0 is 273.15 kelvin; `fahrenheit` has
  rankine's (5/9 kelvin), and its 0 is 459.67 rankine.
- **Rules.** `+`, `-`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `minimum`,
  and `maximum` need the same unit on both sides,
  dimension and scale (L0712; a mismatch of scale only says how to
  convert by storing one side first). `.capacity()`, `.used()`, `first`, and
  `last` (R99) are counts, so the arithmetic after an anchor is in counts. `*` and `/` multiply and divide
  dimensions and multiply scales; `count` only
  scales, so `count_i * metres_i` is metres and `count_i + metres_i` is an
  error. `rem` and `mod` keep the left side's unit, and the right side
  has it or is `count` (L0712). Negation and `absolute_value` keep
  the unit. Assignments, initializers, arguments, results (a function's
  name carries its unit, R66), record fields, for-each items, collection
  items, and map keys take the destination's unit (L0713), converting
  where 4.5 allows. Array indices,
  sizes, capacities, and a view's start and length are `count` (L0714).
- **Readings and differences (R101).** Reading minus reading (the same
  reading unit) is its difference unit: `b__celsius_i - a__celsius_i`
  is kelvin, `landing__timestamp_seconds_i - takeoff__timestamp_seconds_i`
  is seconds. Reading plus or minus a difference, and a difference plus
  a reading, is the reading; the difference must be in the reading's
  difference unit (another scale is L0712, saying to convert it first by
  storing it). A literal is a difference beside a reading (`t + 5`) and
  a reading when a reading is taken from it (`100 - t` is a difference).
  Comparisons, `minimum`, and `maximum` of readings of the same unit are
  fine. All L0716: adding two readings ("`a__celsius_i + b__celsius_i`
  adds two readings; subtract them for a difference (kelvin), or add a
  difference to a reading"), subtracting a reading from a difference,
  `*`, `/`, `rem`, and `mod` with a reading on either side, negating a
  reading or taking its `absolute_value` (each would depend on where the
  scale puts 0), comparing a reading with a difference, and storing a
  reading where a difference is wanted or the other way round. Readings
  of different units (`celsius`, `fahrenheit`) don't mix in an operation
  either: store one first (L0712). `to_count` strips a reading too, and
  a reading other than `index` (LN-1013) is never an index.
- **Numbers carry their units (LN-1144):** `distance__metres_i +
  5__metres_i`; in `*` and `/` a `count` scales (`5__count_i *
  distance__metres_i` is metres). Only `0` is bare, and takes the unit
  of where it stands, as a number parsed from text (`parse_integer()`)
  does. A number that is a `count` (a hand-parsed one, say) gets a unit
  by multiplying it by one of that unit: `number__count_i * 1__feet_i`.
- **Built-ins:** `character_code`, `file_length`, `.capacity()`, `.used()`,
  and `restarts()` give `count`; `find`, `find_last`, and `index_of` give
  `index`, a position (LN-1013);
  `character_from_code`, `to_bits8`-`to_bits64`, and `to_byte` take
  `count`. `to_count(x)` deliberately strips a unit (it also turns a bit
  pattern or a byte into a number); it is the only escape, folds in constant arithmetic
  (`to_count(EGGNOG__LITRES_I) + 1` as an array size), and
  `lane units <file>` lists every use, beside the declared units.
- **Messages** say both units in plain words and how each arose:
  "`speed__kilometres_per_second_i * flown__seconds_i` is kilometres
  (kilometres_per_second × seconds), but `distance__metres_i` is metres",
  with help to rename, declare a compound unit, or convert explicitly.
- Units cost nothing at run time, except conversions (4.5): the engines
  and native code ignore `unit` lines, and the unit checker wraps each
  converted value in a conversion node (`ExprKind::Convert`) that they
  run.

**Named text types (R95, implemented in stage 0, not native):**
`type wire_name is text[2];` names a text of a fixed length. A value
whose unit is `wire_name` (`target__wire_name`, nullable
`target__wire_name_n`) is text of capacity 2, holding 0 to 2 characters
(fitted to it when it arrives as a parameter or a map key, LN-195), and
takes no representation letter. The type name is lower case like every
type (L0906 warns otherwise, LN-1317), as it is where it is a unit; it
can't look like a built-in unit, a representation letter, or a
collection kind (L0819). Only text types can be named so
far; ranged numeric types come with units.

Whole numbers declare their range on each declaration, in the unit
their name gives (5.2). A domain type's range, resolution, and accuracy
(proposed above) would convert exactly, so the same `airspeed` type could
be held in `knots` or `metres_per_second`.

### 4.4 Declared operations and quantity kinds (R4)

- A declared operation must be dimensionally consistent. For example,
  `speed / distance gives velocity` is rejected, because speed ÷ distance
  is 1/time.
- **Absolute vs. relative quantities** are distinct (timestamp vs.
  duration, absolute vs. delta temperature, position vs. displacement):
  readings and differences (R101, implemented in stage 0, 4.3).
  `timestamp - timestamp` is a duration, while `timestamp + timestamp` is
  an error.
- **Reference frames** (body, NED, ECEF) are part of vector and rotation
  types (section 10.2).
- **Counts (implemented):** `count` is dimensionless, so it scales any
  unit (`count * metres` is metres, either way round, and `metres /
  count` is metres) while `count + metres` is an error. That is how a
  float or a whole number is scaled by a plain number: name the number
  in `count` (`constant HALF__COUNT_F := 0.5__count_f;`, then
  `HALF__COUNT_F * d__metres_f` is metres), and the quotient of two
  values of one unit is `count` (LN-901). There is no separate ratio
  unit, as in SI, where a ratio of like quantities is the number one;
  F# units of measure call it `1` and Boost.Units `dimensionless`.
  There is no standard recipe (R96).

### 4.5 Unit conversion (R25, R101)

Conversions declared in recipes apply where a value is stored, under
these rules:
- **Same quantity kind only.** ft ↔ m converts. Torque ↔ energy never
  does.
- **Exact factors.** Factors and offsets are exact rationals, and exact
  intermediate semantics make the conversion exact. Rounding happens
  once, at the destination, and the error tracker includes it.
- **Implicit only when exact.** A conversion the compiler proves can
  never leave a fraction for its source and destination (kilometres to
  metres for whole numbers) is implicit. One that can round is an error
  unless the value is followed by its rounding direction, written as an
  afterthought on the converted value:
  `variable d__metres_i := distance__feet_i.round_toward_negative();`,
  `.round_toward_positive()`, `.round_toward_zero()`,
  `.round_away_from_zero()`, or `.round_nearest_even()`. The same five
  methods say how a division rounds (R104, 5.3); rounding is written
  nowhere else.
- **The destination's unit wins** (assignment target, parameter, or the
  declared result of an operation).
- **Readings and differences** (R101): a reading converts by its scale
  and its offset (celsius to fahrenheit is × 9/5 + 32), a difference by
  its scale only (kelvin to rankine is × 9/5).
- **Every conversion appears in the compiler report**, as exact or with
  its rounding, and the editor can highlight it.

**Stage 0 (implemented, on every engine and natively):** a unit is a
dimension and an exact rational scale, and a reading also a zero
(4.3). Conversions happen only at **destinations**: an assignment, an
initializer, an argument to a parameter, `return`, a record field, and a
queue item.
- A value whose unit has the destination's dimension but another scale
  (or, between readings, another zero) is converted exactly: multiplied
  by the factor (the ratio of the scales) and, for a reading, shifted by
  the offset between the zeros, `w = v × gs/ws + (gz − wz)/ws`. A
  difference converts by the factor alone.
- **Exact or written rounding (L0715).** The conversion is exact when
  the factor and the offset are both whole numbers in lowest terms
  (kilometres to metres, × 1_000; celsius to hundredths of a kelvin above
  absolute zero, × 100 + 27_315). The converted value is then checked
  against the destination's range, in the destination's unit (5.2). Otherwise it needs its rounding method, and the message
  says so: "`distance__feet_i` converted to metres can round
  (× 381/1_250); say how: `distance__feet_i.round_toward_negative()`,
  `.round_toward_positive()`, `.round_toward_zero()`,
  `.round_away_from_zero()`, or `.round_nearest_even()`". The method goes
  right after the whole value that is stored
  (`(a__feet_i + b__feet_i).round_toward_positive()`); written where
  nothing converts, where the conversion is exact, or where the value
  isn't stored (`write_output(x.round_toward_negative())`,
  `x.round_toward_negative() + 1`), it has nothing to round (L0715). The
  rounding names are built-in methods, not keywords, and no procedure may
  take them; the names before the five methods (`round_down`,
  `round_up`, `round_nearest`) are L0718, which names the new one. After
  a division the method is the division's (R104): a division stored
  where it converts and can round says both,
  `(d__feet_i / n__count_i).round_toward_zero().round_nearest_even()`,
  the division first.
- **Rounding follows the mathematical value.** Each method names the
  direction it goes: toward negative infinity, toward positive infinity,
  toward zero, away from zero, or to the nearer whole number with **ties
  to even** (unbiased, so rounding errors don't drift one way over many
  conversions, and the IEEE 754 default):

  | value | `toward_negative` | `toward_positive` | `toward_zero` | `away_from_zero` | `nearest_even` |
  |---|---|---|---|---|---|
  | 2.5 | 2 | 3 | 2 | 3 | 2 |
  | 3.5 | 3 | 4 | 3 | 4 | 4 |
  | -0.5 | -1 | 0 | 0 | -1 | 0 |
  | -2.5 | -3 | -2 | -2 | -3 | -2 |
  | -2.78 (27 °F in °C) | -3 | -2 | -2 | -3 | -3 |

  Other languages name these differently, and Lane's names say where
  each goes rather than borrowing one: IEEE 754 has the same directions
  as attributes (with ties away from zero as a sixth), Ada has `'Floor`,
  `'Ceiling`, `'Truncation`, `'Rounding` (ties away), and
  `'Unbiased_Rounding` (ties to even), and Rust and MATLAB have `floor`,
  `ceil`, `trunc`/`fix`, and a `round` whose ties go away from zero.
  Lane has no method whose tie rule is hidden in a short name.

- **Never into a key:** a set item or a map key is never converted (and
  neither is a lookup with `contains` or `index_of`), because two keys
  could become one, so a reading can't become a key of another reading
  unit either. That is L0713, as is a whole array (convert item by
  item), a for-each item, a built-in's argument, a value that may be
  null stored into a nullable one, and a conversion whose numerator,
  offset, or denominator needs more than 64 bits.
- **Operations never convert:** `+ - == != < <= > >= minimum maximum
  rem mod` need the same scale, and a mismatch of scale
  only gets a targeted L0712: "`a__feet_i + b__metres_i` mixes feet and
  metres; convert one first by storing it, e.g. `variable a__metres_i :=
  a__feet_i.round_nearest_even();`" (the example has a rounding method only
  when the conversion can round). `*` and `/` multiply scales, so
  `kilometres_per_hour * seconds` is metres at 5/18, converted where it
  is stored.
- **Reported:** `lane units <file>` lists the reading scales with their
  offsets, and every conversion: the location, the value and its
  destination, from and to, the exact arithmetic (`× 381/1_250`,
  `+ 273.15`, `× 9/5 + 32`), and "exact" or its rounding ("rounds
  toward negative infinity").
- **Run time:** the checker turns each conversion into `(v × num + add) /
  den` over one denominator, with its rounding, in a conversion node
  (`ExprKind::Convert`) that replaces the rounding method. The VM
  computes it in an exact 128-bit intermediate and divides with the
  written rounding; native code does the same with a
  128-bit `imul`, a 128-bit add of the offset (`add`/`adc`), an unsigned
  `div` of the magnitude, and the rounding applied to the magnitude by
  the remainder and the sign. A result that doesn't fit is L1009
  ("arithmetic overflow converting feet to metres"; 64 bits natively, as
  for all whole numbers). A fixed-point value converts the same way, its
  delta part of its scale, so one conversion changes unit and delta with
  one rounding (5.1, LN-108).
- **Not built, by decision:** quantity kinds and automatic SI prefixes.
  Torque and energy share a dimension, so they convert if both are
  declared that way; telling them apart is the developer's job, through
  naming (LN-070, wontfix). Each prefixed unit is declared, `unit
  kilometres equals 1_000 * metres;` (LN-067).

Where there is no destination (`compare`, `==`), stage 0 doesn't
convert. A division stored where it converts rounds twice, and names
both roundings (R111, LN-190).

### 4.6 Rendering (Icing)

Source stays plain ASCII, so diffs, reviews, and qualification work
normally. The editor (LSP) and Cookbook render unit suffixes using each
unit's declared LaTeX, e.g. `metres_per_second` as a stacked m/s
fraction. A VS Code extension can hide the raw suffix and draw an inline
SVG, showing the raw text on the cursor's line; plain Unicode
(`m·s⁻¹`) is the fallback. Rendering must be lossless and one-to-one.

### 4.7 Declarations

```
constant VNE_AIRSPEED__KNOTS_Q delta 0.5 := 250.0;
variable indicated_airspeed__knots_q range 0.0 .. 400.0 delta 0.5 := 0.0;
variable main__engine_state := STOPPED__ENGINE_STATE;
```
- `constant` or `variable`, then the name, then `:=` and a starting
  value. A constant always has one (L0629), and so does a package-level
  variable, which any procedure may read.
- **A variable in a block may be declared with no value (R112,
  implemented in stage 0):** `variable space__count_i_n;`, with sizes, a
  range, or a record type as usual. The compiler proves, along every
  path in statement order, that it is assigned before anything reads it;
  a read that may come first is L0628, which names the read and a path
  on which nothing assigned it (no arm taken, a `leave` before the
  assignment, a for-each with no items). The rule (`definite.rs`):
  - only `x := ...;` or `x := { ... };` (R113) assigns `x`; writing an
    element or a field (`x[first] := 1__count_i;`) needs `x` assigned whole first,
    as reading it does, so a variable is never half assigned;
  - every other use is a read: conditions, indices, `.capacity()`, its own
    right side;
  - after a context, `x` is assigned only if every way out assigned it:
    each `leave`, the way past it when no `if` arm is taken, and a
    for-each with no items (or going past its last); `return` and
    `restart` leave nothing for the lines after them;
  - a context's body is checked once, from the state before it: a later
    pass starts with at least as much assigned, so an assignment later in
    the body never counts for a read earlier in it.
  Compared: Java and C# have "definite assignment" over their flow
  graphs (C# also tracks a struct's fields one by one); Rust has the
  same rule for `let x;` and refuses a struct assigned only in part.
  Lane takes Java's rule with Rust's whole-variable writes, the simplest
  that is sound, so no invented value can ever be read. The VM gives
  such a variable a starting value of its type that is never read; native code reserves its storage and writes nothing there
  (R100).
- **Declarations come first in every block (R97, L0627):** a function
  or procedure body, a context arm, a for-each body, and an `on` branch
  list their declarations before any other statement. An initializer
  can call functions, including ones that return arrays, records, or
  collections, so a declaration carries its computation (`variable
  input__text[20_000] := read_file("input.txt");`; declared text holds
  any text up to its capacity, as an assignment does). A value that needs
  earlier statements is declared at the top with no value and assigned
  after them (R112), or declared first in a nested context. The error
  names the line where the block's logic starts.
- Base types don't exist in user code (R2). Even a yes/no value has a
  declared type (`flag`).

### 4.8 Static types and typing rules (implemented in stage 0)

Every expression and every declaration of a checked program has one
static type, decided when compiling. Stage 0 records it in a table beside
the tree (`typed.rs`, below); the rules for operators and built-ins are
pure functions of types (`types.rs`), checked against the engines by a
test, so the checker, the VM and native code can't disagree.

**The types.** A name's unit (R1, R3) gives its type; a name without a
unit (stage 0 allows `variable x := 1__count_i;`) takes its starting value's.
- **Whole number** (`_i`, R70): 64 bits, signed, on every engine
  (LN-350), or 128 bits where its declared range goes beyond 64 bits
  (LN-1403, R86; `whole128` in the IR, `Type::Wide`): a literal or
  constant beyond 64 bits is one, so is an operation with one as an
  operand (a 64-bit operand widens), and so is a `range ?` local a
  128-bit value is stored in or whose calculated range passes 64 bits
  (LN-1570, LN-1753). Its **unit** (`metres`, `count`) is part of its type for the
  unit checker (R96, 4.3): `+`, `-`, comparison and storing need one
  dimension, and a different scale or offset converts (R25, R101);
  `*` and `/` combine units. Its **range** (R22, R98) is part of its
  declaration: what may be stored, checked by the range checker (5.2),
  not how it is held or which operators apply.
- **Bounded fractions** (`_r`, LN-066, 5.1): a numerator and a
  denominator in lowest terms, the denominator at most the bound its
  declaration says, held as a record of two whole numbers on every
  engine. `+ - * /` and comparisons are exact, and a store that may not
  fit names its rounding.
- **Fixed point** (`_q`, LN-108, 5.1): a whole number of steps of its
  declared delta, held and computed as a whole number on every engine.
  The delta is part of its unit's scale for the unit checker, so `+`,
  `-` and comparisons need one delta (L0306) and a change of delta
  converts where a value is stored (R25); the stored whole number is
  what the ranges see.
- **Float** (`_f`, R59, R116): an IEEE 754 binary64 number, never NaN
  or infinite, on every engine; **binary32** (a separate static type)
  where its unit's recipe says `float 32` (LN-620), and the two never
  meet in one operation (L0899). Its unit is checked as a whole number's
  is; it takes no range (L0721, LN-623). It never meets a whole number in
  one operation: `to_float(n)` and a rounding method convert (L0834).
- **Character** (`__character`): one character, 0 to 127.
- **Text** (`__text[n]`): an array of characters; a **named text type**
  (`type wire_name is text[2]`, R95) is text of exactly that length.
- **Flag** (`__flag`): `true` or `false`.
- **Bit pattern** (`__bits8` to `__bits64`, R61): exactly that many bits.
  A literal (`0x0f`) has no width until it is used.
- **Byte** (`__byte`, LN-246): raw data, held as 8 bits, only compared
  with another byte and converted (`to_byte`, `to_count`); its literal
  is a bit literal of 8 bits or fewer (`0x2d`).
- **Choice** (R80): a member of one choice. **Record** (R79): its fields,
  by name. **Outcome** (R38): a choice whose members may carry values;
  once checked it is a record holding the member and every payload
  (`outcomes.rs`).
- **Nullable** (R82, `_n`, `_i_n`): a value of the base type, or `null`.
  On a text name the `n` is the whole text's; on any other array, each
  element's.
- **Array** (R42, R56): an element type and one size per dimension,
  known when compiling or only when running (a parameter `x[]`); a
  dimension may have a name (`x:`), and one indexed by a choice (R102)
  has that choice's member count once checked.
- **Collection** (R92): a queue or set of items, or a map from keys to
  values, with a capacity; a set's order (R103) is part of its type.
- **View** (R84): an expression, not a type: it has the type of an array
  of its base's element, one dimension per range.
- `null` has its own type, stored only where a nullable is held; a
  procedure with no result gives nothing.

**Rules for expressions** (the result, or the error every engine stops
with: L1010 for kinds, L1017 for bit widths):
- A literal: `5` whole, `true` flag, `"a"` character, `"ab"` text of 2,
  text with holes text of its worked-out length (R109), `0x..` a literal
  bit pattern. A name: its symbol's type. `x[i, ...]`: the element after
  that many indices; `m[k]` on a map: the value, nullable. `r.f`: the
  field's type. A call: the function's result type (its name's unit and
  the sizes worked out from its `return`s, R109).
- `+ - * /` (with rounding, R104), `rem`, `mod`: whole numbers, giving a
  whole number. On bit patterns, `+ - * /` are refused; `+% -% *%`
  (wrapping), `and or xor` give a pattern of the operands' width (a
  literal takes the other's; two literals, or two widths, are refused);
  `<< >> <<% >>%` take a pattern of known width and a whole number.
- `== !=`: two values of the same kind (bit patterns of one width,
  records of one type, arrays item by item), or anything with `null`;
  a flag. Never a single flag, nor `true` or `false`, when checking
  (L0838, LN-144): `xor` says two flags differ. `< <= > >=`: two whole
  numbers or two characters; a flag.
- `and`, `or` on flags stop early and need a flag on the right; `xor`
  of two flags evaluates both and gives a flag (LN-144); `not` takes a
  flag or a pattern of known width; `-` a whole number.
- `x is null`: a flag. `.capacity()`, `.used()`, `first`, `last`,
  `loop_x.restarts()`: whole numbers.
- Storing (`:=`, a starting value, an argument, a field, `return`): the
  same kind; a bit pattern only of the destination's width (a literal
  must fit it); a character into text is text of one; text into text of
  a capacity at least its length keeps its characters (R21, LN-232);
  `null` only where a nullable is held. Units and
  ranges are checked by their own passes.
- Built-ins: `character_code(character)` whole; `character_from_code(
  whole)` character; `minimum`, `maximum` of two whole numbers or two
  characters, the same type; `to_bits8` to `to_bits64(whole)` the
  pattern; `to_byte(whole or character)` a byte; `to_count(pattern or
  whole)` whole; `absolute_value(whole)` whole; `read_file(text)` text
  of a length known when running; `file_length(text)`,
  `argument_count()`, `standard_input()` whole; `argument(whole)` bytes
  known when running; `write_output`, `write_error`, `close_file`
  nothing; `open_file`, `create_file`, `append_file` give `open_result`,
  `read_chunk` `read_result`, `write_file` `write_result`,
  `current_folder` `folder_result` (13.10).
- Methods (R85, R92): `add`, `without_first`, `without_last` give the
  receiver's collection; `first`, `last` a nullable item (a map's value);
  `index_of`, `find`, `find_last`, `parse_integer()` a nullable whole
  number; `contains`, `starts_with` a flag; `.round_...()` its value.

**Where it is decided.** After parsing and lowering, `typed::analyse`
numbers every expression and name, gives every declaration a symbol
(constants, variables, parameters, for-each items, results, functions,
built-ins, members, contexts, fields, and the recipes' types), resolves
every use, and records each expression's type in a side table keyed by
node. The range checker and the lowering to the Lane IR (13.11) read
names and types from it, and the engines read them from the IR, which
gives every value a slot and a static type; the checker of the program as written
(`check.rs`) still keeps its own scopes, since it reports on constructs
the lowering removes (LN-381). A type error certain from the names'
units and the literals is a check error (L0834, L0835), and so is a
built-in given an argument of a type its rule refuses (`to_bits8` of a
byte, LN-916; a flag to `write_output`, LN-940); any other the VM stops at when it gets there, and native
code refuses to compile (LN-380).

Compared: rustc lowers to HIR and keeps types in side tables
(`TypeckResults`) keyed by `HirId`, which the MIR is built from; GNAT
annotates the tree itself (every entity and expression carries its
`Etype`, every name its `Entity`); Appel and Cooper & Torczon describe
attributed trees, attributes on the nodes. Stage 0 uses rustc's side
table: the tree keeps its shape through the lowerings, a node number is
a plain integer a Lane compiler (stage 1, no pointers) can use as an
array index, and the Lane IR (13.11) is produced by walking the tree
with the table beside it.

---

## 5. Numbers and accuracy

### 5.1 Representations

Every number's name ends with a letter that says which one it uses
(R70).
1. **Integers** (`_i`), ranged.
2. **Fixed point** (`_q`, LN-108), implemented in stage 0 on the VM and
   natively. A value is a stored whole number times its **delta**, the
   step between neighbouring values:
   ```
   constant KP__NEWTONS_PER_METRES_PER_SECOND_Q delta 0.01 := 100.0;
   variable speed__metres_per_second_q range 0.0 .. 60.0 delta 0.001 := 0;
   function rate__metres_per_second_q(d__metres_q range 0.0 .. 500.0 delta 1/256)
           range 0.0 .. 50.0 delta 0.001 {
   ```
   - **The delta** is part of the type, so every `_q` declaration states
     it: after the range, or after the name and sizes of a constant
     (which takes no range); parameters, results, fields, payloads, and
     `range ? delta 0.01` locals too. A missing delta, or one on
     anything else, is L0303. It is exact and written as a decimal
     (`0.01`, `0.05`, `0.25`) or a fraction (`1/256`); it must be 1/N
     for N from 2 to 10^18 whose only prime factors are 2 and 5 (L0304),
     so every value has an exact, finite decimal. The range is in the
     value's unit, and with the delta gives the stored whole numbers
     (`0.0 to 60.0 delta 0.001` is 0 to 60_000, 16 bits) and so the
     width (5.2); every engine holds them in 64 bits, or in 128 when
     they pass 64 (LN-1573).
   - **Binary or decimal: both, chosen by the delta.** Ada has both
     kinds (ordinary fixed point, whose `small` is a power of two unless
     a clause says otherwise, and decimal fixed point, `delta 0.01
     digits 9`), and its rationale is the guide: decimal steps for
     quantities people write and exchange in decimals (money, sensor
     scalings, a CAN signal's factor of 0.1 or 0.05, all exact), binary
     steps where rescaling must be cheap (a shift: DSP code and the
     FPGA target, LN-890). Embedded C (ISO/IEC TR 18037 `_Fract` and
     `_Accum`), Rust's `fixed` (`I16F16`), MATLAB (word and fraction
     lengths) and the AUTOSAR fixed-point library (IFX, shifts named in
     each function) are binary only. Prefer decimal for engineering
     values; choose binary where the cost of a rescale matters. Lane
     drops Ada's one surprise: the step written is the step held (Ada's
     `delta 0.1` holds sixteenths unless `small` is given).
   - **Literals** follow R108: a decimal or whole literal only where a
     number is named (a constant's value, a range's bounds, the delta),
     each a multiple of the delta (L0305); in an expression only `0`,
     `1`, and `-1`. A literal takes the unit, and the delta, of where it
     goes (`x__volts_q + 1__volts_q` adds 1.00 V at delta 0.01), except in `*` and
     `/`, where it is a count. A decimal literal where a whole number is
     wanted is L0305.
   - **Arithmetic** is the stored whole numbers' arithmetic (5.3), so it
     is exact and every intermediate fits its width (64 bits, or 128)
     or stops with L1009 unless the ranges prove it fits (5.2a), and the
     prover's facts carry over unchanged; a product converted where it
     is stored is one operation, below.
     - `+`, `-`, comparisons, `minimum`, `maximum`, `compare`, `rem`, and
       `mod` need one unit and one delta on both sides (L0306): as with
       units (R25), nothing converts inside an operation. `==` is allowed
       (R17): a fixed-point value is exact.
     - `*` by a whole number keeps the delta (`step__count_i *
       DT__SECONDS_Q` is exact); `*` of two fixed-point values is exact at
       the product of the deltas and rounds only where it is stored. The
       product and its conversion to the destination's delta are one
       operation, exact inside (LN-1746): `p__newtons_q := (KP__..._Q *
       error__..._q).round_nearest_even();` computes `(a × b × num +
       add) / den` once, so the product of the stored numbers may pass
       64 bits (or 128) and only the rounded result must fit, as Ada's
       product of two fixed-point values is a `universal_fixed`
       converted once and GCC widens `_Fract` arithmetic inside. Only the
       product straight inside the conversion: in `(a * b) + (c * d)`
       each product is an intermediate that fits its width.
     - `/` by a whole number keeps the dividend's delta and names its
       rounding (R104). `/` by a fixed-point value is computed at its
       destination's unit and delta and rounded once, as written:
       `rate__metres_per_second_per_second_q := (change__metres_per_second_q /
       dt__seconds_q).round_nearest_even();` computes `(a × P) / (b × Q)`
       with P/Q fixed when compiling. It must be the whole value stored
       (L0309), since only the destination says its delta.
     - Overflow is an error, never saturation or wrapping: TR 18037 and
       MATLAB offer saturation, and the IFX library saturates, which
       hides a fault a safety case has to explain.
   - **Conversions** are R25's: at a destination, a value whose unit or
     delta differs is multiplied by the exact factor (the unit factor
     times the ratio of the deltas, and a reading's offset, R101) in one
     operation, implicit when exact and otherwise rounded by the method
     written after the value (L0715). So delta 0.01 to 0.001 is implicit,
     0.001 to 0.01 names its rounding, and a product rounds once to where
     it goes: `p__newtons_q := (KP__..._Q * error__..._q).round_nearest_even();`.
     A whole number becomes fixed point only by `to_fixed(n)` (exact, at
     delta 1 until stored; L0308 without it), and fixed point becomes a
     whole number only by a rounding method stored into `_i`
     (`x__volts_q.round_toward_zero()`), even when the conversion is
     exact (LN-929, L0715): `x__kilovolts_q` at delta 0.001 is a whole
     number of volts, and still names its method, as a float does, so
     a reader sees on the line where fixed point is left. Within fixed
     point an exact change of delta stays implicit. `to_count` takes
     whole numbers (L0308).
   - **To and from floats (LN-923, option A of
     `proposals/fixed-float-conversion.md`).** Always written, never
     implicit. `to_float(v__volts_q)` is a float in the same unit, the
     exact value `k / N` rounded once to nearest even (a float's one
     rounding, so no method is written), at binary32 in a binary32 unit.
     `to_fixed(model__volts_f).round_nearest_even()` is fixed point at
     its destination's delta: the float's exact value times N, rounded
     once by the method written, any of the five (12.345 V at delta 0.01
     is 12.34 toward zero, 12.35 away from zero); without one it is
     L0715. It is the whole value of a declaration, assignment,
     argument, or result into a fixed-point name, which gives the delta
     (L0261 elsewhere, or into a whole number: a float becomes one by a
     rounding method alone). The unit is the same on both sides; a
     change of unit in the same step is L0262, since two conversions on
     one line would hide which one rounded: convert the unit first,
     where it is exact or names its rounding. Both are worked out from
     the exact values in whole-number arithmetic on every engine and
     natively (`floats::fixed_to_float`, `floats::to_fixed`), never as
     `k as f64 / N as f64`, which rounds twice. A result beyond a whole
     number is L1009, and the destination's range is checked (L1020);
     a Lane float is never NaN or infinite, so neither needs a rule.
     `lane units` lists each one, with its unit and the fixed-point
     side's delta, so a reviewer finds every place a float meets fixed
     point (LN-1346): a `to_float` as exact while its steps fit 53 bits
     (24 at binary32) when the delta is binary, else rounded once to
     nearest even; a `to_fixed` with its method and its destination.
     Ada converts with `Float (X)` and `Volts (F)` but leaves the
     rounding to the compiler; MATLAB's `fi` names it in a settings
     object; Embedded C converts implicitly. On the FPGA target a float
     is refused, so these are too (LN-890).
   - **Shown** in a hole or by `write_output` as its exact decimal, with
     as many places as the delta needs (the larger power of 2 or 5 in
     N): `12.50` at 0.01, `0.00390625` at 1/256, `-0.5` at 0.5; a range
     check's message (L1020) shows its value and bounds the same way.
   - **Natively** the stored whole numbers use the whole-number
     instructions, and a conversion is the 128-bit one of 4.5; a product
     converted is one `imul` and that conversion when the product fits
     64 bits, and otherwise the runtime routine `product_convert`
     (`wide_runtime.rs`, exact in 320 bits), so the VM and native code
     agree bit for bit (`native/agree.rs`, and the random
     programs compute with fixed point too).
   - **Not yet:** fixed point in collections and bit encodings, and a
     bakery format in a fixed-point hole (L0310, LN-931), conversion to
     and from floats, an offset form (a CAN signal's
     offset is an encoding's, LN-207, or a reading's, R101). Fixed point
     on a circle (a heading of 0.00 to 359.99 degrees) is a wrapping
     range (5.7).
3. **Bounded fractions** (`_r`, LN-066; implemented in stage 0 on every
   engine and natively): a fraction whose denominator has a declared
   maximum. A gear ratio of 7/3, a third of a turn, or a scale of
   1000/1024 is held exactly, where fixed point would round it.
   - **Declaration.** A fraction says its range and the largest
     denominator it holds: `variable gear__ratio_r range 0 .. 10__ratio_r
     denominator 1_000 := 1__ratio_r;` (L1296 without them). The bound is
     a whole number from 1 to 2_147_483_647, so a sum or product of two
     fractions stays inside 64 bits. A constant takes its denominator
     from its value: `constant THIRD__RATIO_R := 1__ratio_r / 3__count_i;`.
     `denominator` on a name that isn't a fraction is L1297 (LN-1895).
   - **Literals.** A named number ending `_r` is a fraction, exactly:
     `3__ratio_r`, `0.125__ratio_r` (1/8). A third is written as one:
     `1__ratio_r / 3__count_i`.
   - **Exact arithmetic.** `+`, `-`, `*`, `/` and negation are exact. A
     result is stored as it is when its denominator surely fits where it
     goes; the compiler bounds it from the names: a fraction's declared
     bound, 1 for a whole number, a literal's own, both bounds multiplied
     for `+`, `-` and `*`, and the dividend's times the divisor's largest
     numerator for `/`. Halving a fraction of denominator 100 into one of
     200 needs no word; adding two of 1_000 into one of 1_000 does
     (L1291, LN-1896).
   - **Rounding names its direction.** Where a value may not fit, the
     store names one of the five roundings every rounding in Lane names:
     `c__ratio_r := (a__ratio_r + b__ratio_r).round_nearest_even();`. It
     gives the nearest fraction whose denominator is inside `c`'s bound
     (the neighbours in the Farey sequence of that order, found by the
     continued fraction); a tie goes to the even numerator, or else the
     even denominator, which for denominator 1 is the whole numbers'
     ties-to-even (LN-1900). `round_toward_negative` and
     `round_toward_positive` give the neighbour below or above,
     `round_toward_zero` and `round_away_from_zero` the one on that side
     of zero. π, 3.141_59, rounded to a denominator of 7 is 22/7 to
     nearest, 22/7 up, and 3/1 down. A rounding is written only where its
     value is stored (L1294), as a whole division's is.
   - **Whole numbers.** A whole number becomes a fraction where it meets
     one, exactly (LN-1899): `c__ratio_r := a__ratio_r + n__ratio_i;`. A
     fraction becomes a whole number only by a rounding (L1292):
     `w__ratio_i := c__ratio_r.round_toward_zero();`.
   - **Comparing.** `<`, `<=`, `>`, `>=`, `==` and `!=` compare exactly.
   - **Holes.** A hole shows a fraction in lowest terms as
     `numerator/denominator`: `7/3`, `-1/2`, `4/1` (LN-1897). A hole with
     a format doesn't take one yet (L1295).
   - **Units.** A fraction keeps its unit: `+`, `-`, comparing and
     storing need one unit; `*` and `/` a count on one side, and a
     fraction over one of its own unit is a count (L1293).
   - **Ranges.** A store into a fraction's range is checked when the
     program runs, and stops with L1020 outside it, unless the value's
     bounds already fit.
   - **How it runs.** `fractions.rs` rewrites each fraction, before the
     checker, into a `bounded_fraction` record (numerator and denominator
     in lowest terms) and its operators into calls of Lane functions
     written once (`fractions.lane`), which every later pass and engine
     already knows: so the VM and native code agree by construction.
   - Compared: Scheme and Haskell have exact rationals with no bound, so
     their storage grows as they compute; Python's `Fraction` adds
     `limit_denominator`, the same nearest-fraction search, as a call;
     Ada and SPARK have none, and use fixed point with a `delta`; MATLAB's
     `rat` finds a fraction only as a function. Lane bounds the
     denominator in the declaration, so storage is known, and names each
     rounding where it happens.
   - **Not yet:** a fraction as a record's field, an outcome's payload,
     an array's element, at file level, from another module, or
     nullable; fixed point and floats meeting a fraction; products of two
     other units and readings; the built-ins and hole formats; a proven
     build, which refuses the unproved checks inside the fraction
     functions; and 128-bit intermediates, so an exact step past 64 bits
     stops (L1020) though its rounded result would fit (LN-1898).
4. **Floating point** (`_f`), allowed but discouraged (R59): a lint
   warns wherever fixed point or fractions would meet the declared range
   and accuracy (not built). The rules (R116, LN-025, LN-202),
   implemented in stage 0 on the VM and natively:
   - **Format.** IEEE 754 binary64, or binary32 where the unit's recipe
     says so (LN-620): `unit volts float 32;` makes every float in volts
     binary32; a unit with no width (or `float 64`) is binary64, and any
     other width is L0711. Names stay `_f` (R70): the width is the
     unit's, written once, so moving a program to a core with only a
     single-precision unit (a Cortex-M4) changes its recipe, not its
     names. `count` is built in and its floats are binary64, so a
     binary32 program has no dimensionless binary32 float yet (LN-987).
     Every rule below holds at each width, with binary32's 24 bits of
     precision and its limits (about 3.4 * 10^38 at most). Compared: Ada
     declares a type's precision once (`type Volts is digits 6`) and
     the compiler picks the format; MISRA C names the width in a typedef
     (`float32_t`); Rust writes it in the type (`f32`), and C in each
     declaration (`float`). Lane's is the unit's, which every name of it
     already carries.
   - **binary32 and binary64 meet only where a value is stored, and
     visibly.** One operation (`+ - * /`, `compare`) has one width:
     `v__volts_f * gain__count_f` with volts binary32 is L0899. A literal
     or `to_float(n)` takes the width it meets, or the width of where it
     is stored, and rounds once, straight to it, never through binary64
     (whose rounding could land on a binary32 halfway point and round
     again). Stored where binary64 is wanted, a binary32 value widens
     exactly, but not straight from arithmetic: `p__watts_f := v__volts_f
     * i__amps_f;` with watts binary64 would round the product at
     binary32 unseen, so it is L0899 (store it in a binary32 name first,
     or the operands in binary64 names). Stored where binary32 is wanted,
     a binary64 value rounds, so the store names it,
     `v__volts_f := x__volts64_f.round_nearest_even();`, binary32's one
     rounding (L0898 without it, or with another method). Where the
     units' scales differ too, the width changes first and the factor
     applies at the new width: narrowing then a binary32 factor, or
     widening (exact) then a binary64 one. `lane units` lists each such
     store, with both widths. Compared: C widens `float` to `double`
     silently and computes `double d = f * g;` in `float` (MISRA C:2012
     rules 10.3 and 10.6 forbid the narrowing and the widened composite
     expression); Rust refuses to mix `f32` and `f64` and writes `as` both
     ways; Ada's distinct types need a written conversion, which SPARK
     proves can't overflow. Lane allows the one exact case implicitly, as
     R25 does for an exact conversion, and writes the rounding of the
     other.
   - **Literals** (R60): a decimal number and its name, `0.5__count_f`,
     `10_000.25__volts_f` (LN-1144; `0.0f` is zero, bare),
     grouped as R105 says, naming the float nearest its exact decimal
     value (ties to even, one rounding however many digits are written),
     at the width of where it is (binary32 in a binary32 place, LN-620).
     One too large, or so near zero that it would be 0, is L0106. An exponent may follow the fraction (LN-621), its sign always
     written: `6.022e+23__count_f`, `1.0e-300__count_f`; `1.0e300__count_f` is L0106, whose help
     shows both signs, so a dropped `-` can't turn a tiny number into a
     huge one, and only a float takes one (`1.0e+3`, a fixed-point value,
     is L0106). C, Rust and Fortran write `6.022e23` with the sign
     optional, and Ada `6.022E+23` with it optional too (Ada's exponent
     is also allowed on whole literals, `1E6`); Lane keeps the exponent
     on floats, which are approximate anyway, and makes the sign
     mandatory. A float named in another unit is L0712 or L0713, as any
     value of that unit (R108).
   - **Inexact literals are listed, not refused** (LN-624). A literal
     that isn't exact in binary (`0.1f`) is accepted and names the float
     nearest it, and `lane floats <file>` lists each one, in source
     order, with its width and the float it names, its exact decimal:
     `` main.lane:1:29  `0.1f` (binary64) names
     0.1000000000000000055511151231257827021181583404541015625 ``, then
     how many of the file's float literals round. It is a separate
     command beside `lane units`, which lists unit conversions, because
     a literal's rounding has nothing to do with units; both are review
     lists of every rounding the source doesn't spell out (certification
     5.0), and a program with errors lists nothing. Compared: C, Rust,
     Ada and Fortran accept `0.1` silently; GCC and Clang have no
     warning for an inexact literal (`-Wfloat-conversion` covers
     narrowing, not this), Clippy's `excessive_precision` warns only
     when more digits are written than the format holds, and SPARK's
     proofs reason about the rounded value. Lane accepts it, as they do,
     and puts it on a list a reviewer reads.
   - **Arithmetic.** `+ - * /` and negation on two floats, each rounded
     once to nearest even: no fused multiply-add, no flush to zero (a
     tiny result becomes subnormal, then 0). `/` needs no rounding
     method. `rem` and `mod` are whole-number only.
   - **No NaN, no infinity.** A divisor of zero, `0.0f` or `-0.0f`, is
     L1002, and a result too large for its width (binary64, or binary32,
     whose largest is about 3.4 * 10^38) is L1009, the check
     failures of whole numbers; with no NaN or infinity among the
     operands, no other operation can make one. Stage 0 checks every one
     at run time; proving them absent is the prover's (LN-623).
   - **Comparisons.** Only `compare` (R17, R20, 5.6): `==`, `!=`, `<`,
     `<=`, `>`, `>=`, `minimum` and `maximum` on a float are L0881.
     `-0.0f` and `0.0f` overlap.
   - **Conversions** (R25, LN-202). `to_float(n)` makes a float of a
     whole number, in its unit, rounded to nearest even beyond 2^53, and
     `to_float(x)` of a fixed-point value, rounded once from its exact
     value; `to_fixed(y).round_x()` makes a float fixed point (LN-923,
     5.1 above). A
     float becomes a whole number only by one of the five rounding
     methods, `x__metres_f.round_toward_zero()`, in its unit; after a
     division of floats the method rounds the quotient,
     `(d__metres_f / s__metres_f).round_nearest_even()`. One 2^63 or more
     in size is L1009. A float and a whole number never meet in one
     operation (L0834). A float stored at another scale of its unit
     converts (R25, LN-900): it is multiplied by the float nearest the
     exact factor at its width (binary64, or binary32, LN-620), worked
     out once when compiling (one rounding of the fraction, `381/1_250`
     becomes 0.3048), and the product is rounded to nearest even; a
     reading (R101) then adds the float nearest its change of zero, a
     second rounding. That is the one way a float rounds, so the
     conversion is implicit and names no method, and `lane units` lists
     it. Natively it is one `mulsd` (and an `addsd`) by a constant, or
     `mulss` (and `addss`) at binary32. Compared: Ada converts between types
     only through conversion functions the program writes, so each
     factor is the program's own constant; MATLAB's Symbolic Math
     Toolbox gives the exact factor (`unitConversionFactor`) and the
     program multiplies by its double, as Lane does for it. A whole
     array, a set item or map key, and a value that may be null still
     never convert (L0713).
   - **Square root** (LN-906). `square_root(x)` is the float nearest
     the exact root at `x`'s width, as IEEE 754 requires: natively one
     `sqrtsd` (`sqrtss` at binary32), and on the VM worked out in whole
     numbers (`floats::square_root`, `square_root32`), so the bits match
     and depend on no host library. Its unit is the square root of the operand's: each base
     unit's power is halved and the scale's exact root taken
     (`square_metres` gives `metres`, `hectares` gives 100 metres,
     `count` gives `count`). A unit with an odd power, or a scale with no
     exact rational root, has none (L0320), as in Boost.Units and Rust's
     `uom`, which allow only even powers; F# allows fractional powers
     (`m^(1/2)`), which no Lane recipe could name. Units are kept as
     each base unit's whole power and an exact rational scale, so
     halving needs no new representation. Below zero stops with L1110
     (C and Rust give NaN; Ada raises `Argument_Error`); `-0.0` is its
     own root. The check is left out where the operand's form shows it
     never below zero (a square `x * x`, a sum, product or quotient of
     such values, a package constant at least zero, a square root), since
     floats have no ranges yet (LN-623); a proven build refuses any
     other.
   - **Shown** only with a bakery format, in a hole or written by
     `write_output` (LN-960; L0860 without one): the format gives it
     places and names their rounding (`{x__metres_f:two_places}`, 10.3,
     13.2), rounded exactly from its exact decimal value, which every
     binary64 value has (`0.1f` is
     `0.1000000000000000055511151231257827021181583404541015625`, up to
     1077 characters). A format with no `places` shows every one of
     those digits, so nothing is rounded. Zero shows as `0.0` whatever
     its sign.
   - **Natively** every float operation is an SSE2 scalar instruction
     (`addsd`, `subsd`, `mulsd`, `divsd`, `ucomisd`, `cvtsi2sd`,
     `cvttsd2si`), with the control word every process starts with
     (nearest even, no flush to zero); no x87 instruction and no FMA is
     ever emitted, so the bits match the VM's, which uses Rust's `f64` on
     the same instructions. A binary32 float (LN-620) is held in a
     register as the binary64 value equal to it (every binary32 value is
     one), so it is shown, compared and rounded to a whole number as
     binary64 is; each operation narrows its operands to single precision
     (`cvtsd2ss`, exact), computes with the single-precision instruction
     (`addss`, `subss`, `mulss`, `divss`, `sqrtss`, `cvtsi2ss`), and
     widens the result (`cvtss2sd`, exact), the VM's `f32` bits. In
     memory, an array element, a record field or a collection's item, it
     takes 4 bytes, its binary32 bits, as a C `float` does: narrowed when
     stored and widened when loaded, both exact (LN-988). The tests run
     every float program on both and compare the exact decimals
     (`native/agree.rs`, `native/differential.rs` on Windows and Linux),
     and the random programs compute at both widths.
   - **Compared.** C (Annex F) and Rust follow IEEE 754 and let NaN and
     infinity flow on, so a division by zero shows only where the value
     is used; MISRA C:2012 keeps floats but asks for no equality tests
     and for checked arguments; Ada raises `Constraint_Error` on overflow
     where `Machine_Overflows` is true, and SPARK proves it can't happen;
     Fortran stops on overflow and division by zero only with trapping
     turned on. Lane takes Ada's rule, checked at run time on every
     engine and to be proved by the prover, and SPARK's and MISRA's
     distrust of float equality, as an error.
   - **The profile's opt-in** belongs in the bakery, which is being
     redesigned (LN-249), so floats are always on in stage 0 (LN-625).
5. **Exact rationals at compile time**, for constants and conversion
   factors (e.g. ft → m = 381/1_250), rounded once into the target type.

**Writing numbers (R105).** A number is digits, with `_` between
groups so that a dropped or extra digit shows, and one grouping is
allowed: a decimal number of four or more digits groups by threes from
the right (`1_000`, `2_015`, `35_651_584`, `4_294_967_295`), and a
fraction of four or more digits by threes from the point (`0.000_5`,
`0.000_25`), so a decimal of three or fewer digits has no `_` (`999`,
`0.125`) (LN-1402); a hex or binary number of more than four digits
groups by fours (`0xFFFF_FFFF`, `0b1_0100`), and one of four or fewer
has no `_` (`0xFFFF`, `0xFF`). Any other grouping, or a
missing one, is L0107, whose message shows the number as it should be
written. Rust, Java, Swift, and Python allow `_` anywhere between digits
and Ada between any two digits, but none requires it or a grouping, so
`1_0000_0000` and `100000000` are both accepted; C++ uses `'`. Lane
requires the grouping, so every number has one spelling and a misgrouped
one is caught. Messages print numbers grouped too.

**Named numbers (R108, LN-317, LN-1144, implemented in stage 0).** Every
number but `0` carries its name: the unit and representation letter of
a value's name, after `__`. `1__count_i`, `5__metres_i`, `2.5__volts_q`,
`0.5__count_f` (the name replaces a float's `f`), and a raw code in
binary or hex, `0b1111_1111_1111__kilopascals_i` (LN-994). The letter
says the form (L0312): `_i` whole, `_q` fixed point with or without a
fraction, `_f` a float with its fraction shown and an exponent allowed.
`0` is written bare in every form (`0`, `0.0`, `0.0f`). A bare number
other than `0` is L0311, whose help gives the named form from the unit
of where it stands (`5` beside `d__metres_i` is `5__metres_i`, a factor
in `*` or `/` is `__count_i`). A named number stands anywhere a number
does, without a constant: in an expression (`offset__count_i +
3__count_i`), a constant's or variable's value, a range's bounds
(`range 0 .. 120__metres_i`), a size (`[80__count_i]`), an index
(`x[first + 2__count_i]`), a view's start and end, a loop's bound
(`loop_x.restarts() < 10__count_i`), a contract, a proof line, and a
recursion's depth (`-- recursion <= 4__count_i;`). A named whole number
or float is a value of its unit, as a constant of that name is: it
meets only its own unit in `+`, `-`, and comparisons (L0712), and
converts where it is stored (`2__kilometres_i` into metres is 2000); a
named fixed-point number takes its delta from what it meets or where it
is stored, as a bare decimal did, and its unit must be the one there
(L0313), but in `*` and `/` it keeps its unit and takes the delta its
digits give, as a constant of its value would (LN-1400):
`(2.5__volts_q * i__amperes_q).round_nearest_even()` is volts at delta
0.1 times amperes, stored as 25 steps, and the product is rounded once
where it is stored, so `constant GAIN__VOLTS_Q delta 0.1 := 2.5__volts_q;`
is no longer needed. Before, it was a `count` there, which scales, so
any other unit was L0313. A delta from the digits is Ada's reading of a
decimal literal as an exact value of universal type, held at the
precision written; C's `2.5` is a binary double whatever its digits;
Lane keeps the digits exact. A range's bounds are numbers of the value's own unit (L0313).
So renaming a value into a new unit leaves its numbers in the old one,
which the checker refuses, never a number that silently changes its
meaning (`d__metres_i + 1` added one of whatever `d` was; Kennedy).
Written bare, as part of a type or a layout rather than a value: a
fixed-point `delta` (`delta 0.01`, L0312 if named), a recipe's unit
declarations (`equals 1_000 * metres`, `offset 27_315/100`, `float 32`),
an encoding's codes, frame size, and bit places, and the bakery's
settings other than times and starting values (`places: 2,`). Bit
patterns have no unit to carry: a mask's meaning is which bits it
selects, which a name says, so one other than 0 and 1 is a constant's
value (`LOW_BYTE__BITS32 := 0xFF`) and L0851 elsewhere (R108).
Characters and text are not numbers and are written anywhere. Compared:
F# writes the unit on every literal (`1.0<m>`), as Lane does; Ada and C
let a bare literal take any numeric type; MISRA C and JSF AV C++ (rule
151) ask for named constants instead of magic numbers, which a name on
the number itself answers in place. Edge cases, as built: an index's
offset is a count (`x[first + 1__count_i]`), and `index` numbers are
rare (`1__index_i` is a position counted from `first`, LN-1013);
`parse_integer` takes no base.

Why runtime fractions with unbounded denominators aren't used:
denominators grow with every operation, reducing them costs a GCD whose
time depends on the data, and irrational results need rounding anyway.
A fraction with a fixed denominator is fixed point.

### 5.2 Integer ranges and representation (R22, R24, R86, R98)

Every whole number (`_i`, nullable `_i_n`) declares the values it can
hold, after its name and any array sizes:
```
constant GRID_SIZE__COUNT_I := 512;
variable floor__count_i range -10_000 .. 10_000 := 0;
variable grid__count_i[x: 10][y: 10] range 0 .. 9 := { all := 0 };  // each element
variable q__count_i_queue[64] range 0 .. 99 := {};          // every whole number it holds
variable total__count_i range ? := 0;                        // calculated
function lights__count_i(grid__flag[x:][y:]) range 0 .. 1_000_000 {
procedure visit(x__count_i range 0 .. GRID_SIZE__COUNT_I - 1) {
record reindeer { speed__kilometres_per_second_i range 0 .. 999; }
outcome parsed { NUMBER__PARSED gives value__count_i range 0 .. 9, }
```
- **Where ranges are required (decided, implemented in stage 0).**
  Parameters, function results, record fields, outcome payloads, and
  package-level variables declare an explicit range: they are where values
  cross from one part of a program to another. Local variables declare
  one or `range ?`. Constants declare none: their value is their range
  (a local constant's range is calculated from its initializer). Flags,
  characters, text, bit patterns (which have their width), choices,
  records, and named text take none. A collection's range covers every
  whole number it holds: a queue's or set's items, and a map's keys and
  values (one range for both). Bounds are constant expressions, folded
  when compiling, and may be negative. Errors: a missing range (L0720),
  one where none belongs (L0721), bad bounds (L0722). A `.liner`
  repeats its signatures' ranges exactly (L0848); importers see them as
  numbers, so they need none of the package's constants.
- **Units.** A range is in the variable's own unit. A conversion at a
  destination (R25) is checked against the destination's range.
- **Intervals.** Every whole-number expression has an interval: from the
  declared ranges of what it reads (variables, parameters, fields,
  function results), constants' values, and interval arithmetic on `+ - *
  / rem mod`, `minimum`, `maximum`, `absolute_value`, and conversions;
  `.capacity()` and `.used()` from declared sizes, capacities, and named text
  types; `find`, `find_last`, and `index_of` give 0 to the length minus 1;
  `character_code` gives 0 to 127; `loop_x.restarts()` gives 0 to the
  context's pass bound; `parse_integer()` gives any 64-bit number, or
  null for digits that don't fit 64 bits (a value from outside is
  validated where it is stored, R100), and stored straight into a 128-bit
  or 256-bit whole number any number of that width (LN-1571, LN-1940); a division by its rounding (every
  rounding is monotonic, so the bounds are the rounded quotients of the
  corners). Every built-in has an entry (`ranges::builtin_range`, which a
  test holds to `builtins::ALL`): a rule of its own, any 64-bit number
  (`to_fixed(y)` of a float, LN-923), or no whole number; one without an
  entry gives any 64-bit number. A value stored into a declared range
  whose interval isn't known may be any whole number (LN-1342): its store
  is checked, never proved, not even by an inferred invariant. A
  `range ?` tells the two apart (LN-1370): a store of a value that never
  exists (an empty queue's item, a quotient whose divisor is only 0)
  adds nothing to its range, and a store of a value whose interval isn't
  known (a call the ranges know nothing of, a field they can't place)
  means its range can't be worked out, which is L0723.
  Inside an arm,
  its condition narrows the variables (and array elements) it compares
  (`if i < 10` gives `i` at most 9), and so does a guard after it (`leave
  context_x if i >= 10;`), until they are stored again; `x + k < n`
  with a constant `k` narrows `x` too. The same intervals prove the
  overflow, division, and bounds checks absent (5.2a).
- **`range ?` (R98).** A local's range is calculated from every value
  stored in it: its initializer and its assignments.
  The stores are iterated to a fixed point (with widening, then
  narrowing). A store that keeps growing the value is bounded only when
  it is a step, `x + d` or `x - d` (possibly clamped with `minimum` or
  `maximum`), and the number of times it can run is bounded: the product
  of the pass bounds of the restarting contexts around it. A context's
  passes are bounded by a for-each over an array, collection, or named
  text of known size; by `loop_x.restarts() < N` (or `<= N - 1`) on an
  arm or a `restart ... if` guard; or by a counter: an arm or guard `i <
  LIMIT` (or `i > LIMIT`, counting down) where every store of `i` in the
  context steps it by at least 1 and every `restart` comes after such a
  step. The range is then the stored values' hull plus the passes times
  the step. A range that passes 64 bits makes the local a 128-bit one
  (LN-1753), one that passes 128 bits a 256-bit one (LN-1940), and what
  is stored in it is then worked out in that width (LN-1572):
  `variable p__count_i range ? := a__count_i * b__count_i;` holds the
  exact product of any two 64-bit numbers, and `variable q__count_i
  range ? := p__count_i * p__count_i * p__count_i;` the cube of one near
  2^64. Since the types come before the ranges, the ranges name such
  locals with the width each needs, calculating them as if every
  calculation stored into them were exact, and the program is checked
  again from the start with them held that wide, until no local widens
  further (`check_parsed_in`). Otherwise the compiler reports L0723,
  naming the variable, the store that makes the range unbounded, and the
  fix: declare the range, or bound the loop; a range calculated beyond
  what any local can hold, 256 bits, is L0723 too, which names the range
  and the widest. The analysis is sound but simple, and its
  limits are deliberate: relations only as 5.2a's rules find them,
  `-- requires` used only as facts at the function's entry, a for-each over
  an array parameter bounded only when every call of its function passes
  an array of known size (a package's public function has callers outside
  it, so never), multiplicative growth (`x := (x * 10__count_i) + d`) is never
  calculated, and a step inside branches that exclude each other counts
  once per branch. On the Advent of Code solutions, every one of the 122
  locals that use `?` is calculated (138 more declare a range).
- **Run-time checks, until the prover exists.** Every store into a
  ranged whole number (a variable, an array element, a field, a
  parameter, a result, a collection's item or a map's value and key) is
  checked while the program runs, with the same error on the VM and
  natively (L1020: "90 is outside the range 0 to 50 of
  the result of `clamp__count_i`"; natively a compare and a branch each
  way to the shared failure routine). `null` passes. A store the
  intervals prove in range has no check (R100), so a `?` variable's own
  stores are never checked; a store that is always outside is L0724, and
  an array or collection stored whole (assigned, passed, returned) must
  have its range inside the destination's (L0725), since it is not
  checked item by item. On the Advent of Code solutions, 815 of 1,063
  stores are proved and have no check.
- **`lane ranges <file>`** lists every range, declared or calculated
  (with the stores each `?` came from), the width it implies, the `?`
  that couldn't be calculated and why, and every check, kept or omitted.
- **Widths (R86).** A range beyond 64 bits chooses 128 bits (LN-1403),
  one beyond 128 bits chooses 256 (LN-1940): the engines hold such a
  whole number in that many bits, and every other in 64 (`semantics.rs`);
  a calculated range (`range ?`) chooses the same way (LN-1753). The
  widths double, 64, 128, 256, so a value's size and every operation's
  steps are known when compiling: no heap, no loop whose length depends
  on the value (a 256-bit division always shifts all 256 bits). 256 is
  the widest, one constant (`semantics::MAX_BITS`); whether it should be
  wider is LN-2450. Bounds may be any 256-bit numbers; beyond is L0106
  for a literal and L0722 for arithmetic. A fixed-point range's stored
  numbers may go beyond 64 bits too, and are then held in 128 (LN-1573),
  not wider (LN-2451). The intervals themselves are kept in 576 bits
  (`ranges/big.rs`, twice the widest and a word), so a sum or product of
  two 256-bit bounds is exact up to where it saturates (`2^520`, beyond
  any value), as `2^100` was beyond every 64-bit one; a 64-bit
  expression's bound of `2^100` or more counts as unbounded, as before.
  Other languages: C23's `_BitInt(N)` lets the programmer name any width
  up to an implementation's limit (Clang allows 8,388,608 bits) and
  leaves signed overflow undefined; Zig's `i256` is a named type of any
  width with overflow a checked illegal behaviour in safe builds; Rust
  stops at `i128` and leaves wider numbers to crates (`ruint`,
  `primitive-types`, or the heap-allocating `num-bigint`); Ada's range
  types choose a base type from the range, as Lane does, but GNAT's
  widest is `Long_Long_Long_Integer`, 128 bits, and a range beyond it is
  a compile error. Lane keeps Ada's rule (the range chooses, nothing is
  named) with Zig's checked overflow, and a doubling ladder like the
  fixed sizes Rust and Zig compile best, rather than C's any-width
  `_BitInt`. Narrower widths are next: by a fixed rule in the spec, the
  compiler will store a value as signed only if its range includes
  negatives, in the smallest of 8/16/32/64/128/256 bits that holds it;
  `lane ranges` already shows that width ("signed 128" or "signed 256"
  for one beyond 64 or 128 bits).
- Because overflow is ruled out by proof and arithmetic is exact, width
  affects memory and speed, not meaning. The compiler report lists every
  chosen layout.
- **Interface types** (hardware registers, bus messages, file formats,
  shared memory) declare an explicit layout: width, signedness, bit
  position, and byte order. Conversion at the boundary is explicit.
- Internal record fields are reordered to remove padding (R24).
- **Open (review):** freeze widths for calibrated, persisted, or shared
  data; atomicity of shared data whose width exceeds the core's word
  size; smallest width vs. natural word size.

### 5.2a Proving run-time checks absent (R86, R100, R115)

Stage 0 leaves out every run-time check it can prove never fails, by
fixed rules from the source and the declared ranges (R110), the
intervals and, since prover phase 2, the relations below: range checks
(L1020, 5.2), and natively the overflow (L1009), division (L1002), and
bounds checks (L1001: indices, views, and `argument(k)` positions). What
it can't prove stays, and `--checks none` refuses it (R115).

**Which checks a build keeps** is one option, `--checks needed|all|none`,
on `lane check`, `run`, `build`, `timing`, `ir` and `fpga` (LN-1334):

- `needed`, the default, a development build: each check the analysis
  can't prove stays, and the rest are left out, each with its proof.
- `all`: every check stays, whatever the analysis proves (the IR records
  each as kept), and one it proved that fails is a bug in `lane`, not in
  the program (L1090, the audit below). There is no separate audit mode.
- `none`, a proven build: it builds only if every check is proven, and
  lists each one that isn't (L0853). `lane run` and `lane ir` build no
  proven program, so they take `needed` and `all`; `lane check` and
  `lane timing` take `all` as `needed`, since they build nothing.

The options it replaced, `--proven`, `--keep-checks` and
`--audit-checks`, are refused with the new spelling. Compared: GCC and
Clang choose checks by many flags (`-fsanitize=...`, `-ftrapv`), Rust has
a switch per kind (`-C overflow-checks`, `debug-assertions`), and GNAT
suppresses all with `-gnatp`, with GNATprove a separate tool that proves
them absent; Lane has one option, named by what the build keeps. On the
VM, `all` reports a proved check that fails as L1090; natively it keeps
every check, and one that fails reports its own code (LN-2201).

- **How others do it.** SPARK (GNATprove) proves absence of run-time
  errors modularly: each subprogram is proved alone, with its
  precondition assumed and checked at every call, range subtypes as
  invariants, and loop invariants written by the programmer (some
  generated); verification conditions go to SMT solvers through Why3.
  Frama-C's EVA is a whole-program abstract interpreter from the entry
  point: non-relational values (small sets, intervals with congruences)
  by default, relational domains (equalities, octagons, gauges) on
  request, widening with thresholds for loops, and an alarm wherever a
  check can't be proved. Astrée is an abstract interpreter tuned for
  synchronous embedded C: intervals, octagons, filter and decision-tree
  domains, trace partitioning, and widening with thresholds, aimed at
  no false alarms in its domain. All three are sound: a check is
  dropped only when it can't fail.
- **Stage 0's choice: intervals with declared ranges as invariants.**
  The core is EVA's non-relational interval domain, with SPARK's
  modular use of declarations: every declared range (variable,
  parameter, field, result) is an invariant, because every store into
  it is checked or proved (L1020), so a read assumes it, and loops need
  no widening when a counter declares its range. `-- requires` is assumed
  at a function's entry: a development build checks it before the body
  (L1013), and the same intervals show it at each call (below).
  Loops are bounded as in 5.2 (`restarts() < N`, a for-each, a
  counter), not by widening. The sizes of an array parameter come from
  every call of its function (EVA's whole-program view, merged over
  calls). Beside the intervals, relations between values (prover phase
  2, below): `i < n` and `n <= line.capacity()` prove `line[first + i]`, as
  Miné's octagons do in Astrée and EVA, and as SPARK's provers do through
  their verification conditions. No SMT solver: every rule is fixed and
  deterministic (R110), the analysis runs in milliseconds, and every
  proof is a sentence a reader can check.
- **Domain.** An interval `[lo, hi]` of whole numbers, exact (the
  analysis computes in 128 bits, saturating at an "unbounded" bound
  beyond any 64-bit value). At each point a set of facts `subject rel
  bound`, where the subject is a local whole number, an element of a
  local array, or `loop_x.restarts()`, and the bound an expression
  (or an expression plus a constant), and relations `Σ cᵢ·tᵢ + k <= 0`
  between terms (below). Each variable has a congruence. Each array
  dimension has an
  interval of sizes. A relational bound `e <= length(a) + c` is kept as
  `(a, c)`.
- **Transfer functions.** `+ - *` are the interval operations; `/`
  rounds the quotients of the corners (monotone for each sign of the
  divisor); `rem` and `mod` are bounded by the divisor and the
  dividend's sign; unary minus and `absolute_value` negate the bounds;
  `minimum` and `maximum` take the bounds' minimum and maximum; a
  conversion maps both bounds (sorted). A read of a variable is its
  declared range, or its calculated `range ?` (5.2), met with the facts
  about it. A condition `a rel b` adds `a rel b` and `b rel' a` to its
  arm (their negations to the arms after it and to the code after a
  guard), and `x + k rel b` (constant `k`) adds `x rel b - k`. A store
  ends the facts about its variable; a restarting context starts its
  arms without the facts about what it stores; after a context, the
  facts about what is stored on a path that reaches its end are gone (a
  block that always leaves for an outer context, or returns, doesn't
  reach it). Sizes: a declared size is exact; `x[n]` is `n` where it is
  declared; a view's length is its length's interval; an array
  parameter's is the hull of the sizes every call passes, over three
  rounds, when every call is seen and the function isn't a package's
  public one (whose callers are outside); otherwise unknown, which is 0
  to 2^63 - 1 while proving (no array is longer on any engine).
  `argument(k)` is at most 65,536 bytes long (a longer one stops where
  it is read, L1011). Relational: `a.capacity()`, `a.used()`, a constant
  added or taken away, and a local constant holding one are at most
  `length(a) + c`; so is a subject with a fact `subject < bound` (or `<=`)
  whose bound is; a for-each's `restarts()` is at most its array's length
  minus 1; `argument_count()` is the length of the arguments.
- **What each check needs.** Overflow: the result's interval fits 64
  bits (only `MIN / -1` overflows a quotient; only the most negative
  number has no negation). Division: the divisor's interval excludes 0.
  An index: its interval is inside 0 to the dimension's fewest elements
  minus 1, or it is at least 0 and one term of its sum is at most
  `length(a) + c` with the rest adding at most `-1 - c`. A view: its
  start in 0 to the length, and start plus length at most the length,
  the same two ways. `argument(k)`: `k` at least 0 and below
  `argument_count()`. An expression analysed more than once (a
  copy of the same expression) is proved only if every copy is.
- **Relations (prover phase 2, `ranges/relations.rs`).** A relation is
  a linear form over *terms* that is at most 0; a term is a local whole
  number, parameter, or constant, a context's `restarts()`, a local
  array's `.capacity()` or `.used()`, `argument(v).capacity()`, or
  `argument_count()`. Difference bounds (`x - y <= c`) are the common
  case, octagons (`±x ± y <= c`) a special one, and three terms are kept
  too (`start + length <= input.capacity()`). Relations come from a
  condition or guard linear in terms (`first + 2__count_i + 1__count_i < length`); a
  declaration or assignment `x := e` with `e` linear (`x = e`); a
  callee's `-- ensures` after its call, with the arguments put in
  (LN-600: a development build checks it at the callee's `return`, a
  proven build proves it there; SPARK and Frama-C's WP assume a
  postcondition at its call the same way); `t.find(p)` (the match ends
  inside `t`); a for-each's pass number (below its array's length, when
  the loop stores nothing the length reads); a loop's written
  `-- invariant` (checked where its block starts, L1023); and the
  relations every call passes a function. For the last, as for sizes,
  each relation between two of a function's whole-number parameters, a
  parameter and an array parameter's length, or a parameter and
  `argument_count()` that holds at every call (shown there by these same
  rules) holds at its entry, for a function every call of which is seen
  (not a package's public one, not one named as a value), over the same
  three rounds. A store ends every relation that reads what it stores;
  a fact whose bound reads it becomes stale, still bounding an interval
  but no longer a relation. To show `g <= m`, the search eliminates a
  term of `g` with a relation that has it (same sign, a whole multiple):
  `g = (g - λr) + λr <= g - λr`, since `λ >= 0` and `r <= 0`, up to a
  depth of 4 and 600 steps per goal (R110: counts, not time, as SPARK's
  `--steps`), and bounds what is left by intervals. The proof is a sum
  of relations with whole multipliers, Farkas's form; the listing names
  the relations used. DBMs and octagons close their relations instead
  (Floyd-Warshall); the bounded search finds the short chains programs
  write and follows three-term relations octagons can't hold (LN-805).
  The relations prove indices, views (start, end, and a length at least
  0), argument positions, stores into ranges, and contracts at calls and
  at `return`s.
- **Congruences (`ranges/congruence.rs`).** Each whole number also has
  a congruence, `x ≡ r (mod m)` (Granger's domain, which EVA keeps beside
  its intervals): a local's is the join of its stores' to a fixed point
  (`i := 0`, then `i := i + 2__count_i`: even), a parameter's the join of every
  call's argument (when every call is seen), a constant's its value. A
  `rem` or `mod` by a constant that divides the stride is then exact:
  `length rem 2` of an even `length` at least 0 is 0.
- **The exit condition.** A context ends only when no arm is taken, when
  each of its arms restarts it, leaves for an outer one, or returns: then
  after it, each arm's condition is false (the facts of its negation),
  as after a `while` loop, since nothing is stored between the last test
  and the end. A guard written as a context (`start context_long if n >
  LIMIT { return; } end context_long;`) bounds what follows it.
- **Loop invariants inferred (LN-549).** A variable with a declared
  range whose stores, by the closed form `range ?` uses (each step times
  the passes it can run), all stay inside that range needs no check at
  any store: a running sum or a counter bounded by its loop. Where that
  fails for a store kept, the listing and `--checks none` say which loop
  invariant to write.
- **Loop measures (LN-012, LN-548).** A loop of one block that restarts,
  with no bound the ranges find (no for-each, `restarts() < N`, or
  counter), needs `-- decreases`: a warning in a development build, an
  error in a proven one (L0955); a loop of several blocks can't carry the
  line yet (LN-809). A measure is proved when it is a sum of variables
  each of whose stores in the loop moves it down or not at all, one of
  them a counter that moves it on every pass, and it is at least 0
  where the block starts; the listing gives the pass bound for timing
  analysis. Otherwise a development build checks it when it runs (L1024)
  and a proven build refuses it (L0917). A loop's measure is one whole
  number; a list compared in order is a recursion's (LN-990).
- **Recursion measures (LN-065, LN-773; the fixed rules, `ranges.rs`).**
  A recursive routine's measure, one whole number or a list compared in
  order, is proved at least 0 item by item from its parameters' ranges
  and `-- requires`, and smaller at each call of its cycle: each
  difference of caller's item less callee's (arguments put in) is a sum
  whose equal terms cancel, bounded by the intervals at the call, and
  the list is smaller where a difference at least 1 follows differences
  each at least 0 (6.1b). The cycle's depth is proved from a single
  measure's largest start, and a list's from the number of lists below
  its largest start (LN-989, 6.1b). The decision procedure (below) isn't
  asked about measures yet.
- **The decision procedure (prover phase 3, `decide.rs`,
  `ranges/solve.rs`; LN-540).** What the fixed rules leave open at a
  proof line (a callee's `-- requires` at a call, an `-- ensures` at a
  `return`, a loop's written `-- invariant`, a variable's predicate) is
  put to Lane's own procedure as a refutation: the facts known at the
  point and the line denied, as clauses of linear constraints `Σ c·a + k
  <= 0` over *atoms*. An atom is a value the procedure can't take apart,
  named by its text with each callee's parameter replaced by its
  argument: a variable, a length or used size, a call of a pure function
  (R37), a field, an element, a product or quotient of two values, a
  character (its code, 0 to 255), a flag (0 or 1), a choice (its
  member's position). Only locals, constants, choices, and pure calls
  may appear in one, so equal text is one value wherever a fact holds (a
  store ends every fact that reads what it stores). Each atom brings its
  interval from the ranges; a call of a function with an `-- ensures`
  brings that line with its arguments and result put in (as LN-600: a
  development build checks it at the callee's `return`); two calls of
  one function bring Ackermann's clause (some argument differs, or the
  results are equal); `minimum`, `maximum`, and `absolute_value` their
  definitions; a quotient or remainder by a constant above 0, of a value
  at least 0, is exact (`k·q <= a <= k·q + k - 1`). An element store
  `a[i] := v` is a fact until the array, or anything `i` or `v` reads, is
  stored again (not kept when `i` or `v` reads the array itself), and each
  element of `a` a problem names gets McCarthy's read-over-write rules:
  where every position equals the store's it is `v`, where one differs
  it is the element before the store, an atom known only to be in the
  array's declared range (LN-861). Element stores into one array follow one another as a
  chain (up to 8, a count), each read over the one before it, so after
  `a[i] := 3; a[j] := 5;` where `i != j`, `a[i]` is 3; any other store
  into the array, or into what a link's position or value reads, ends
  the chain (LN-2272). An
  imported function's contracts carry the functions of its module they
  call, and those their `-- ensures` call (`contract_fns`, folded by
  `fold_signatures`); in the importer each is its own function of the
  same definition (imported, by whatever name) or, where it has none, a
  name no program can write, with its `-- ensures`: a callee's line
  reaches its calls in a contract whether the importer imports it or not
  (LN-862), and a function of the importer's that shares a module
  function's name is never read for it (LN-2271). Beside the facts of
  5.2a, the ranges keep for it the conditions they can't hold as
  relations (`or`, `!=`, flags, calls, fields), the value a local was
  given (`FULL := groups(kind)`), the members an `on` branch fixes, and
  the relations carried across `x := x + e` (the old `x` written as the
  new one less `e`); a text given a literal has the literal's used size.
  The procedure splits on clauses as DPLL does, with the arithmetic as
  its theory (a clause whose every case is refuted refutes the node; one
  case left is propagated), and refutes each branch by Fourier–Motzkin
  elimination with integer tightening (a constraint whose coefficients
  share a factor is divided by it, its constant rounded up:
  Chvátal–Gomory). Where elimination ends with no refutation, a rational
  solution exists; back substitution, last atom eliminated first, gives
  each atom a whole value between its bounds, the later atoms fixed. If
  every atom gets one, the branch has a whole solution and can't be
  refuted; if an atom has none (its bounds `l'` and `h'` with no whole
  number between), the procedure branches on it, `x <= l - 1` or `x >=
  l` (`l` the least whole number above `l'`), and refutes both cases:
  branch-and-bound. Each branch cuts off the rational point found, and
  the branches on one atom along a path are at different whole numbers
  inside its bounds, so where every atom is bounded the search ends: the
  procedure is exact for whole numbers within its limits (LN-860).
  Numbers have any size, so 128-bit ranges (R86) and the products a sum
  of constraints makes are exact (a number past 1,024 bits, a count,
  leaves its combination out). Every limit is a count (40,000 steps, 600
  tries and branches, 400 constraints, 64 atoms per problem), never a
  time, as SPARK's `--steps`; everything is in a fixed order, so every
  machine gives the same answer (R110). How others do it: Z3 decides
  linear integer arithmetic with a simplex, branch-and-bound, Gomory and
  GCD cuts, and congruence closure in an E-graph, and arrays by
  read-over-write axioms instantiated on demand; CVC5 likewise; Alt-Ergo
  with a simplex and Fourier–Motzkin, and CC(X); the Omega test (Pugh)
  makes Fourier–Motzkin exact by its dark shadow and splinters; Why3 and
  Frama-C's WP hand each condition to such provers (WP's Qed simplifier
  first), and Dafny to Z3; SPARK's proof levels (`--level=0` to `4`)
  choose which provers run and for how many steps. Lane's choice:
  Fourier–Motzkin with tightening, whose every derived constraint is a
  sum with whole multipliers (Farkas) or a tightening, the certificate's
  `sum` and `cut` steps, and branch-and-bound for exactness, whose one
  new step, `branch`, is the excluded middle over whole numbers and needs
  no argument to check. The Omega test's splinters are sound only by the
  Omega theorem, which the checker would have to trust or re-derive; a
  simplex's Gomory cuts need the tableau's rational arithmetic in the
  certificate. The owner may weigh this (LN-2270). It only gates (R110, LN-542): a line it shows
  changes no code; a development build checks every line when it runs
  either way; the line it shows goes into the certificate.
  **Loop invariants** (LN-807) are proved where a loop of one block first
  starts (what is known before it, and its arm's condition) and after
  each `restart` (what is known there, and the condition again), so by
  induction at every start; **predicates** after every store into their
  variable, the variable standing for the value stored. Loops of several
  blocks are LN-865.
- **Checked narrowing (LN-547, `narrow.rs`).** `start context_x on
  narrow(raw to dest) { FITS__NARROWED { ... } TOO_LOW__NARROWED,
  TOO_HIGH__NARROWED { ... } } end context_x;` becomes, before the checks
  are decided, `if raw < LOW { ... } else if raw > HIGH { ... } else {
  dest := raw; ... }` with `dest`'s declared bounds: the compares are the
  validation where an outside value enters (R100), and the store needs no
  check. L0950 to L0954 refuse what can't work.
- **Why it is sound.** Every declared range holds wherever it is read
  (each store is checked or proved; a parameter's at the call; a value
  from outside is checked where it is stored, R100). Each fact holds at
  its point, since it is dropped when its subject may change. Every
  operand natively is the exact value the VM computes, because each
  operation before it either was proved to fit or stops the program
  first; so a native check left out could never have fired, and a check
  the VM makes (bounds, division, ranges) fires with the same error on
  every engine. Every engine computes in 64 bits by the same rules
  (`semantics.rs`, LN-350), so an overflow check native code leaves out
  is one the VM would never fire either. Each relation holds at its
  point: it is made from a condition just tested, a value just stored,
  a check that has just passed (a callee's `-- ensures`, a loop's
  `-- invariant`, a view's length), or every call's arguments, and it
  ends when anything it reads is stored; each elimination step adds a
  non-negative multiple of a relation `<= 0`, which can only raise the
  bound.
- **Audit (`lane run --checks all`, or the environment variable
  `LANE_AUDIT_CHECKS`).** The VM evaluates every check the analysis left
  out: range checks are wrapped as audited checks, and an overflow,
  bounds, view, argument, or division failure where the analysis proved
  that check (the VM checks every one) is reported as
  a soundness failure (L1090), naming the check, what failed, and the
  proof (an index of several dimensions is audited when all its indices
  are proved). Native code is the same with or without the audit. On
  every Advent of Code entry point and the whole test suite run with
  `LANE_AUDIT_CHECKS`, it reports none.
- **Contracts at calls (LN-206, LN-283).** The same intervals show a
  callee's `-- requires` at each call, with each parameter standing for
  its argument as the caller knows it (declared ranges, constants,
  conditions and guards before the call, array sizes), and an
  `-- ensures` at every `return`, with the result standing for the
  value returned. A condition is shown when it holds for every value the
  intervals allow: `and`, `or`, `not`, and comparisons of whole numbers
  (`.capacity()` and `.used()` of an argument included). SPARK proves a
  precondition at each call the same way, as a verification condition;
  Frama-C's WP makes it a goal at the call. A development build keeps the
  callee's check whatever the verdict (12.1); a proven build refuses a
  call not shown (L0909). The relations show what intervals can't (`x
  <= y`, `used <= items.capacity()`), congruences a remainder, and the
  decision procedure the rest it can (above). `lane ranges` lists each
  call and each `-- ensures` with its verdict and reason. A precondition
  not shown at its call is an error in every build (L0909, LN-601): the
  caller guards the call or states what it needs in its own
  `-- requires`. All 134 calls with a `-- requires` in the Advent of
  Code, the coreutils, and the showcase examples are shown (LN-803:
  before phase 3, 38 of 109).
- **Certificates and the checker (LN-321; interim, LN-541).** `lane
  proof <file> --main <procedure>` writes the build's certificate
  (`proofcheck.rs`): the format's version, the SHA-256 of the `lane ir`
  text, the proof rules' version, each whole number's range as the IR
  declares it (a claim), and each left-out check with the prover's
  reason (an obligation). A separate small checker then re-verifies
  them, sharing no analysis with `ranges.rs`: its own intervals over the
  IR's triples, the same everywhere in a function, from constants,
  claims, and arithmetic. It keeps a claim only if every store into its
  slot (declaration, assignment, element store, argument, returned
  value) is checked when it runs or lies inside by its own intervals,
  dropping claims until none fails (the greatest set that holds by
  induction over a run). An obligation it can't show is "not
  re-verified": its domain is smaller than the prover's (no facts from
  conditions, no lengths, no counters, LN-602), which says nothing
  against the proof. On the 50 Advent of Code `solve` entry points it
  re-verifies 708 of 2,374 left-out checks. The owner chose to qualify
  the prover itself (LN-541); the checker is a second look while the
  prover grows, not part of that argument, and reads the IR in memory
  rather than the IR text (LN-603). The relational proofs aren't in the
  certificate yet, so the checker re-verifies the checks they leave out
  only where its intervals can (LN-802). Each proof line the decision
  procedure shows is a `decided` entry: its atoms, the hypotheses its
  proof uses (as clauses, each with where it comes from), the line
  denied, and the proof (`split hK` and its cases; `branch bN c` and its
  two cases, `c` and its denial `-c + 1 <= 0`, which cover every whole
  number; `sN sum(m h, ...)`, `sN cut(x, d)`, and `contradiction x` in
  each case). The checker replays every step in its own exact arithmetic,
  with whole numbers of any size (its own, sharing nothing with the
  prover's), checks each split covers its clause, and makes each branch's
  denial itself; it takes the hypotheses as given (LN-863). The proof
  rules are version 2 (branches, numbers of any size, read-over-write
  hypotheses). On the Advent of Code's `solve`s every decided entry
  replays.
- **Reports.** `lane ranges` lists every overflow, division, bounds, and
  view check of the program with its proof or why it couldn't be
  proved, after the range checks; the native listing (`lane build
  --listing`) gives the same reason for each check it keeps, and
  `--checks none` gives it for each it refuses.
- **Limits (deliberate).** Relations are linear, with whole
  coefficients: no product of two values, and no relation between the
  elements of an array ("sorted" needs quantifiers, LN-551). The search
  is bounded, not closed, and relations made on one path end where two
  paths meet, with no join (LN-805). A result relates to its arguments
  only through a written `-- ensures` (LN-806). The decision procedure is
  complete over the rationals only (LN-860), and sees no store into an
  array (LN-861). Facts don't survive a
  loop head for what the loop stores, and a store in an arm that may
  fall through ends them. The sizes, relations, and congruences from
  callers are merged, not per call (no context sensitivity). `range ?`
  is calculated before the 64-bit assumption about lengths, so a value
  built from an unknown length still needs a declared range (L0723).
- **Conditions always true or false (L0728, LN-1488).** The same facts
  read every condition that chooses a path, where it is tested: an
  arm's (`if`, `else if`, a loop's start line, tested on every pass) and
  a guard's (`leave`, `restart`, `return ... if`), each part of an `and`
  with the parts before it true and of an `or` with them false. A part
  the literals, both sides written the same, a remainder against its
  own divisor (`x rem d` is below `d`), the intervals, or the relations
  settle is dead code (R100), an error. A context's `restarts()` reaches
  one more than its most at a `restart`, so `loop_x.restarts() < N` on
  the loop's own start line is never settled. Unlike the checks above,
  a routine's conditions are read on its own, as GNATprove reads a
  subprogram, by its declared ranges, `-- requires`, and body: the
  sizes and relations found at its calls are left out, and its `range
  ?` locals are calculated again without them, so a test dead only for
  today's callers stays (its fix would be wrong for the next caller). A
  comparison of named constants and literals only is configuration,
  deactivated rather than dead, and is left alone, as GNAT does; a value
  from outside enters with its raw range, so its validation is live.
  Compared: MISRA C rule 14.3 forbids an invariant controlling
  expression; GCC warns only where a type settles it (`-Wtype-limits`)
  and Clang where literals do (`-Wtautological-compare`); Polyspace
  reads whole programs, callers included. Not yet: identical arms, and
  arithmetic that changes nothing (`x * 0`, `x + 0`), LN-1770.
- **Result** (by `lane check --checks none`, summed over the Advent of Code
  solutions' 50 `solve` entry points and over all 35 coreutils tools,
  before and after prover phase 2): Advent of Code 703 checks remain
  unproven (887 before): bounds 170 (297), range 316 (373), overflow 53,
  division 2, and outside the ranges' reach, a collection's room 65,
  text that fits 52, lengths compared at run time 22, shifts 12, bit
  widths 8, and character codes 3. The coreutils keep 4,094 (4,618):
  bounds 2,234 (2,568), range 1,038 (1,205), overflow 325 (348), division
  9, and shifts 289, bit widths 114, and lengths 85. By `lane ranges`,
  which lists each file's own checks, the Advent of Code files keep 148
  of 1,852 overflow, division, and bounds checks (256 before) and 191 of
  1,039 range checks (245); the coreutils files 1,169 of 5,330 (1,336)
  and 513 of 3,400 (610). A failure from outside the program is not a
  check (LN-223): each call of a built-in that stops on one is refused
  once instead (L0872), `argument` in the coreutils (LN-360) and
  `read_file` once per `solve`. No `solve` passes yet (LN-221); the
  reasons left are LN-280 to LN-284 and LN-803 to LN-807.

### 5.3 Exact expressions and overflow (R14)

- Every expression means its exact mathematical value. A
  subexpression's range follows from its operands' ranges.
- Each intermediate is stored at a width chosen by a fixed spec rule,
  at most 64 bits, or 128 or 256 where an operand is a number that wide
  (R86, LN-1403, LN-1940). A subexpression that can't be shown to fit is a
  compile error: there is no wraparound and no saturation. Until the
  prover exists, stage 0 checks it while running instead: every
  intermediate fits its width or stops with L1009, on every engine
  (`semantics.rs`, `semantics::wide`, `semantics::huge`; Ada's rule with
  a 64-bit base range, or 128 or 256 for a range beyond it, where Java
  and Go wrap and C leaves overflow undefined). A 128-bit unit conversion
  is exact inside too, its product in 256 bits (LN-1574), and a 256-bit
  one in 512 (natively five words: the product of a 256-bit number and a
  64-bit factor). `rem` and `mod` always fit
  (`MIN rem -1` is 0); a unit conversion is one operation whose product
  is exact and only its rounded result must fit, and so is a fixed-point
  product converted where it is stored (LN-1746): `(a * b * num + add) /
  den` in 320 bits (`semantics::product_convert`).
- No reassociation: evaluation order is exactly as written.
- **No precedence (R14):** only a chain of one associative operator may
  omit parentheses, `a + b + c`, `p and q and r`, and a chain of `+` and
  `-` in any mix, which reads left to right (LN-1655): `a + b - c`, and
  `a - b - c` is `(a - b) - c`. Every expression means its exact value,
  so `a + b - c` has one value however it is grouped, and left to right
  is how C, Rust, Ada, and Python read `-`; a chain of `+` and `-` is
  where people write precedence-free code anyway (`first + w - 1`).
  Other mixes (`(a * b) / c`, `a + (b * c)`, `(x > 0) and (y > 0)`) and
  chains of `/`, `rem`, `mod`, `-%`, the shifts, and comparisons need
  parentheses (L0301, L0302), each help writing both groupings from the
  line. Each change between `+` and `-` in a chain counts one level of
  nesting (L0120), as the passes read a run of one operator in a loop
  and recurse at a change.
- **Division says how it rounds (R104).** `/` on whole numbers is
  followed by one of R25's five methods unless the compiler proves it
  exact: `(total__count_i / parts__count_i).round_toward_zero()`. Exact
  means a proof a reader can repeat: the divisor is the constant 1 (or
  -1), or both sides are constants (literals, or constants whose value is
  constant arithmetic) and the divisor divides the dividend
  (`constant HALF__COUNT_I := GRID__COUNT_I / 2__count_i;` with an even grid).
  Declared ranges are not used, so a range declared elsewhere never
  decides whether a method is needed, and neither does `range ?`
  arithmetic. A missing method is L0717, whose fix-it rounds toward zero
  (`(x__count_i / 2__count_i).round_toward_zero()`) and names the other four;
  sizes, capacities, constants, and range bounds follow the same rule.
  The method after a parenthesized division belongs to the division (the
  parser makes them one node), so the unit checker and the ranges see
  the rounded quotient; a division whose result is then stored where it
  converts with rounding writes the conversion's method after it (4.5).
  `rem` and `mod` (R64) give the remainder of rounding toward zero and,
  for a positive divisor, toward negative infinity; they need no method.
  Division by zero must be proven impossible (stage 0: L0625 for
  constants, L1002 at run time). A division by a fixed-point value is
  computed at its destination's delta and rounded once (5.1, L0309).
  C, Java, Rust, Swift, Go, and Ada truncate silently, Python's `//`
  floors silently, MATLAB's `idivide` takes the rounding as an option
  (default truncation), and Zig makes signed `/` an error unless the
  program picks `@divTrunc`, `@divFloor`, or `@divExact` (the last
  checked at run time). Lane, like Zig, makes the choice visible, but
  with the conversion's five methods (one way to say rounding), and an
  exact division is one proved when compiling, not checked while
  running.
- **Run time:** the VM divides with
  `semantics::divide` (64-bit operands, rounded as written) or
  `semantics::wide::divide` (128-bit ones) or `semantics::huge::divide`
  (256-bit ones); native code divides 128-bit and 256-bit numbers by
  shifting and subtracting (`wide_runtime.rs`, `huge_runtime.rs`, the quotient
  rounded on its magnitude), and 64-bit ones with `idiv` and
  adjusts the truncated quotient by the remainder's sign against the
  divisor's (and, for nearest, `|r|` against `|d| - |r|`). A remainder
  means a divisor of at least 2, so the adjustment can't overflow.
- **Open:** whether units of intermediate results (m² inside
  `(d * d) / t`) need declared operations, and whether comparisons
  inside `and`/`or` may drop their parentheses.

### 5.4 Accuracy and error tracking (R12)

- Types declare an accuracy, absolute (±0.05 m/s) or relative (±0.1%).
  The compiler tracks worst-case error bounds and the build fails if a
  declared accuracy can't be proven.
- The compiler never changes representations to meet an accuracy. It
  reports where the budget is exceeded, and the programmer fixes the
  types.
- **Open (review consensus):** worst-case propagation diverges in
  feedback loops (filters, integrators). The proposed redesign:
  - prove error per operation;
  - state variables in loops carry a declared error bound, proven by a
    one-step inductive check, like a loop invariant (e.g.
    `0.99·E + q/2 ≤ E`);
  - report measurement uncertainty separately, outside the proof;
  - code generation never depends on the analysis.

### 5.5 Irrational values and math functions

Every runtime value is rational, so irrational results are always
approximations, as in every finite number system.
- **Constants** (π, e, √2) are computed at compile time to any precision
  and rounded once.
- **Built-in functions** (sqrt, sin, cos, atan2, exp, log) each carry an
  accuracy contract, run a fixed number of iterations so timing is
  deterministic, and give bit-identical results on every target.
  Candidate methods: digit-by-digit integer sqrt, CORDIC, range
  reduction with minimax polynomials, and lookup tables with
  interpolation.
- Error through a function = its approximation error plus |f′| × the
  input error. Near singularities (sqrt near 0, asin near ±1) the type
  may need a declared range, or a guarded library form.

### 5.6 Comparing values (R17, R19, R20)

- Exact values use the normal operators `<`, `<=`, `>`, `>=`, `==`,
  `!=`.
- **A nullable value is compared once it is present** (R82, R91, R94):
  null is no value, so it neither equals nor differs from one, and
  `x__count_i_n == 3__count_i` is L0815, whose help gives the one-line form,
  `(x__count_i_n is not null) and (x__count_i_n == 3__count_i)` (the comparison runs
  only when `x` is present, R106), and for `!=` both readings of null:
  `(x is null) or (x != 3)` if it counts as different, `(x is not null)
  and (x != 3)` if not. An array or view that may hold null isn't compared
  whole either. Swift, Kotlin, and C# compare an optional with a value
  (null is unequal to every value), while Rust makes the program write
  `x == Some(3)`; Lane keeps the test written, since a `!=` that is true
  for null would decide silently what absence means, the shorthand R91
  rules out.
- Values that carry error use `compare`, which forces a decision about
  the "too close to call" band:

  | Outcome | Condition |
  |---------|-----------|
  | above | a − err_a > b + err_b |
  | overlap | otherwise |
  | below | a + err_a < b − err_b |

  Example: an overspeed warning puts `overlap` with `above` (warn early);
  permission to proceed puts it with `below` (act only when sure). With
  exact values, `overlap` means equal, which makes `compare` a three-way
  comparison.
- The form (LN-008, implemented in stage 0 on every engine and
  natively): `compare` is a head on a context's start line, as `if`,
  `for` and `on` are, and its arms are `above`, `overlap` and `below`,
  each exactly once (L0880):
  ```
  start context_overspeed on compare(airspeed__knots_f, VNE__KNOTS_F) {
      above, overlap {
          overspeed_warning__flag := true;
          leave context_overspeed;
      }
      below {
          overspeed_warning__flag := false;
          leave context_overspeed;
      }
  } end context_overspeed;
  ```
  It compares two whole numbers or two floats of one unit (L0834,
  L0712), and is written nowhere else (`compare` is a keyword). The arms
  name the members of the language's `compare_outcome` choice, so the
  rest of `on` applies: no `else`, no code after the arms (R100).
- The error bands come from declared accuracies (fixed values that
  appear in the compiler report), never from analysis results. Until
  accuracies are declared (R12, LN-001), no value has a band, and
  `overlap` means equal.

### 5.7 Angles (R18)

Angles have two units, `turns` and `radians`. The standard math library
is written in turns: wraparound at a full circle is free, and angle
arithmetic needs no π. Common fractions of a turn are exact, especially
as `_r` fractions, where 1/360 turn is exact (with 2^n binary fixed
point it isn't). Radians come from a declared conversion whose 2π factor
carries a declared error, so kinematics written in radians still works.

**Wrapping ranges (LN-028; implemented in stage 0, on the VM and
natively, `wrapping.rs`).** A heading, or a free-running hardware timer,
is a point on a circle. `wrapping` after a range's bounds makes the
range a circle of `high - low + 1` values (its modulus; in steps of the
delta for fixed point):
```
variable heading__degrees_i range 0 .. 359__degrees_i wrapping := 0;
variable bearing__degrees_q range 0.0 .. 359.99__degrees_q wrapping delta 0.01 := 0;
variable now__stamp_ticks_i range 0 .. 4_294_967_295__stamp_ticks_i wrapping := 0;

heading__degrees_i := heading__degrees_i +% turn__degrees_i;   // 350 +% 20 is 10
error__degrees_i := shortest_difference(target__degrees_i, heading__degrees_i);
waited__ticks_i := now__stamp_ticks_i -% then__stamp_ticks_i;
bearing__degrees_i := to_plain(heading__degrees_i);
```
- **Where.** On a whole number or a fixed-point value that can't be
  null: a variable, a parameter, a result, a record field, and arrays of
  them (L1280). A circle has 2 to 2^61 values, its bounds inside 64 bits
  (L1281). `wrapping` belongs to the range and comes before a delta
  (L1289). A heading of -180 to 179 is a circle as well as 0 to 359.
- **Arithmetic is R63's `%` operators.** `+%`, `-%`, `*%` take a value
  on the circle and a plain number of the same unit (a count for `*%`),
  or two values on the same circle (L1284), and give the exact result
  brought back onto the circle: `350 +% 20` is 10, `0 -% 90` is 270. So
  every wrap is visible where it happens. Plain `+ - * / rem mod`,
  negation, and the built-ins (`minimum`, `absolute_value`, ...) are
  errors on a wrapping value (L1282), with help that names the `%`
  operator or `to_plain`. Ada's modular types wrap their plain `+`, and
  so do C's unsigned numbers, silently; Rust's `Wrapping<u32>` wraps
  `+` once the type says so; MATLAB's fixed point wraps by an overflow
  setting on the object. Lane writes the wrap in each operator, as for
  bit patterns, and lets the range say the circle, which, unlike Ada's
  `mod 360`, may start anywhere and may be fixed point.
- **No order.** On a circle 350 degrees is both 10 below 0 and 350
  above it, so `<`, `<=`, `>`, `>=`, `compare`, `minimum` and `maximum`
  are L1282. `==` and `!=` are allowed. `shortest_difference(a, b)` is
  the signed shortest way round from `b` to `a`, a plain number from
  `-(M / 2)` to `M - 1 - M / 2` for M values: -180 to 179 for 360
  degrees, and for a 32-bit timer what C writes `(int32_t)(now -
  then)`. "Within 5 degrees" is `absolute_value(shortest_difference(a,
  b)) <= 5__degrees_i`. A half turn exactly is -180, as a signed range of
  -180 to 179 holds it (LN-1893).
- **Into and out of a circle.** A wrapping value leaves its circle only
  where `to_plain(x)` (or `x.to_plain()`) is written: storing it in a
  plain range, passing it to a plain parameter, returning it as a plain
  result, or storing it on another circle is L1283. A plain number
  stored on a circle is a store into a range like any other (5.2):
  proved, or checked when the program runs (L1020); it never wraps, so
  no wrap is hidden either way (LN-1892).
- **Readings (R101).** A timer's count is a reading. On a circle of a
  reading unit, a reading `+%` or `-%` a difference is a reading, and
  `now -% then` of two readings is a difference on the same circle.
  Adding two readings, scaling one with `*%`, or subtracting a reading
  from a plain number is L1288.
- **No checks.** Before the checker, each wrapping operation becomes the
  plain arithmetic it stands for: `a +% b` on `low .. high` is `((a -
  low) + (b mod M)) mod M + low`. Every part's interval fits 64 bits
  (that is why a circle holds at most 2^61 values), so the ranges prove
  it never overflows, the store of the result is proved in range, and
  native code keeps no check (5.2a); `lane ranges` lists them all as
  omitted. The VM and native code run the same plain arithmetic, so they
  agree by construction, and a random sweep in the tests checks both
  against exact arithmetic.
- **Not built.** `*%` on a circle of more than 3_037_000_499 values
  (whose product could pass 64 bits) or on fixed point, whose product
  changes the delta (L1285); the `%` operators and `to_plain` on a whole
  array (L1287); a circle beyond 64 bits, such as a 64-bit timer; and a
  way to bring a plain number onto a circle other than arithmetic with a
  value on it (LN-1892, LN-1894).

### 5.8 Bit patterns and wrapping arithmetic (R61, R63)

Needed for hashes and checksums (MD5, CRC) and registers. Implemented
in stage 0; AoC 2015 day 4 computes MD5 with it. A wrapping hardware
timer or a heading is a wrapping range (5.7), whose arithmetic is
written with the same `%` operators.

```
variable b__bits32 := 0xefcd_ab89;
b__bits32 := b__bits32 +% (sum__bits32 <<% 7);
mix__bits32 := (b__bits32 and c__bits32) or ((not b__bits32) and d__bits32);
```
- One `%` convention: the `%` suffix means "wraps around". `+%` `-%`
  `*%` wrap modulo 2^width, so every wrap is visible where it happens.
  `<<%`/`>>%` are shifts whose bits wrap around, i.e. rotations. Plain
  `<<`/`>>` discard the bits shifted out. C has no rotate operator (it
  is written `(x << n) | (x >> (32 - n))`, undefined when `n` is 0).
- `and`, `or`, `xor`, `not` act per bit on bit patterns and logically
  on flags; mixing them is an error (L0834). `xor` of two flags is true
  when exactly one is, and evaluates both (LN-144). A flag is never
  compared with `==` or `!=` (L0838): `a__flag xor b__flag` says they
  differ, `not (a__flag xor b__flag)` that they are the same, and a
  flag is tested as it is, never against `true` or `false`.
- Literals are hex or binary (R61). They take the width of where they
  are used and must fit. An encoding's raw codes are written the same
  way (LN-985, 5.9). A bit pattern is never written in decimal.
- A whole number is written in decimal, but the whole value of a
  whole-number constant's or variable's declaration may be binary or hex
  when it is a raw code a sender reserves (LN-994): `constant
  OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;` is the whole
  number 4095 in kilopascals, compared with a field as it is. Anywhere
  else (an assignment, an operand, an array's items) a bare binary or
  hex literal is a bit pattern, so storing it in a whole number is L0834;
  named, `0xFFF__kilopascals_i`, it is a whole number anywhere (LN-1395).
  A named one may be up to 2^255 - 1, as a decimal one
  (`0xFFFF_FFFF_FFFF_FFFF__count_i` is 2^64 - 1, held in 128 bits); beyond
  is L0106 (LN-1576, LN-1940). So the base still says what a number is: decimal is
  never bits (a decimal number where a bit pattern is held, passed or
  compared is L0315, whose help writes it in hex, LN-1344), and binary or
  hex in a whole number is a code. A decimal whole number is at most
  2^255 - 1 (LN-1343, LN-1403, LN-1940; one beyond 64 bits is held in
  128 bits, one beyond 128 in 256), or 2^255 straight after a unary `-`
  (the least whole number); beyond,
  it is L0106 when checking, never a stop when the program runs.
- Plain `+`, `-`, `*`, `/` on bit patterns are errors, which prevents
  accidental wrapping.
- Every shift amount is defined: by the width or more gives 0, and rotations use the amount mod width. Only a negative amount is an error (L1015), since amounts are counts.

### 5.9 Bit encodings of records (R23, LN-207; implemented in stage 0 and natively)

A CAN frame, a register, or a packed header is an ordinary record, and
an **encoding** at a boundary says where each field's bits are (option C
of `proposals/bit-packing.md`, decided as LN-273 to LN-279). The record
says nothing about bits; one record may have an encoding at each
boundary, so a gateway decodes from an Intel bus and encodes onto a
Motorola one with one type:
```
// in a .recipe file
unit sixteenth_kilometres_per_hour equals 1/16 * kilometres_per_hour;

record wheel_speed {
    braking__flag;
    direction__wheel_direction_n;
    speed__sixteenth_kilometres_per_hour_i range 0 .. 4095;
}

encoding wheel_speed chassis_can {
    byte[8],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag := bits[first],
    direction__wheel_direction_n := bits[first + 1 .. first + 2],
    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],
    unused := bits[first + 15 .. last],
}

encoding wheel_direction chassis_can {
    STANDSTILL__WHEEL_DIRECTION := 0b00,
    FORWARD__WHEEL_DIRECTION := 0b01,
    REVERSE__WHEEL_DIRECTION := 0b10,
    null := 0b11,
}
```
```
// in a .lane file
constant WHEEL__WHEEL_SPEED := decoded(message__byte, chassis_can);
constant FRAME__BYTE := encoded(WHEEL__WHEEL_SPEED, body_can);
```

**The frame (L0890).** The first three lines say what the frame is,
each once and in this order: its shape, `byte[N]` (1 to 65_536 bytes);
its byte order; and its bit numbering. Lane never assumes either, never
takes the target's, and has no project default (LN-274). They are words
of the encoding, not keywords, spelled as members of the choices
`byte_order` and `bit_numbering` are; declaring those choices in the
language's recipe, so a program can hold the values, is LN-648.

**Positions.** A frame is a run of bits numbered from `first`: position
p is in byte p / 8, at bit p mod 8 counted from the byte's least
significant bit (`ZERO_IS_LEAST_SIGNIFICANT`, as DBC files and most
datasheets count) or from its most significant (`ZERO_IS_MOST_SIGNIFICANT`,
as RFC diagrams count). A field is a run of positions, written as a view
is (R84, R99): `bits[first + 3 .. first + 14]`, `bits[first]`, `bits[last]`,
`bits[first + 15 .. last]`. The byte order says which end of the run is
the field's most significant bit: the last position with
`LEAST_SIGNIFICANT_FIRST`, the first with `MOST_SIGNIFICANT_FIRST`. All
four pairs are allowed (LN-274), and the two mixed ones warn (L0321,
LN-910) once a field is wider than a bit:

| Byte order | Numbering | What it is |
|---|---|---|
| `LEAST_SIGNIFICANT_FIRST` | `ZERO_IS_LEAST_SIGNIFICANT` | Intel order (DBC `@1`): a field crossing bytes has its low byte first |
| `MOST_SIGNIFICANT_FIRST` | `ZERO_IS_MOST_SIGNIFICANT` | Motorola and network order (DBC `@0`, RFC diagrams): its high byte first |
| `LEAST_SIGNIFICANT_FIRST` | `ZERO_IS_MOST_SIGNIFICANT` | a bit stream sent least significant bit first, positions in the order the bits arrive |
| `MOST_SIGNIFICANT_FIRST` | `ZERO_IS_LEAST_SIGNIFICANT` | the same, numbered from each byte's bottom |

In the two mixed pairs a field's bits run against its bytes' own order:
with `LEAST_SIGNIFICANT_FIRST` and `ZERO_IS_MOST_SIGNIFICANT`, a 3-bit
field at `bits[first .. first + 2]` has its least significant bit in byte 0's
top bit, and its most significant in byte 0's bit 5 (LN-644). A frame
meant as Intel or Motorola order that names the other numbering reads
every byte reversed and decodes wrong values with no error, which a
writer from the reference card did (LN-910), so the warning names the
matching numbering. CAN uses only the two matching pairs. Compared:
GNAT makes a record's `Scalar_Storage_Order` and `Bit_Order` agree; a
DBC file can't write a mixed pair at all, since `@0` and `@1` each
fix both; C bit-fields leave both to the compiler.

Positions are Lane's own (LN-275): an Intel DBC start bit is the
position, and a Motorola one, which DBC gives as its most significant
bit numbered from the byte's bottom, is position `((8 * (s / 8)) + 7) -
(s mod 8)` (`4|12@0+` is `bits[first + 3 .. first + 14]`). A DBC importer would
convert (LN-640); a frame mixing Intel and Motorola signals is refused
until a real one needs it.

**Place (L0891).** Every run lies inside the frame; no two lines share a
bit; and every bit is a field's or `unused` (LN-278). `unused` bits
are written 0 by `encoded` and ignored by `decoded`, as DBC's unused bits
and SVD's unused bits want: a receiver that refused a 1 there would
break when the sender adds a signal. A bit that must be checked is a
field the program compares.

**Every field once (L0893).** Each field of the record has exactly one
line, so an encoding can't drop one. A choice field uses the choice's
own encoding at the same boundary, which gives each member its code
(L0836: each code once, and `null := 0b11,` lines for codes that decode
to `null`).

**Raw codes in binary or hex (L0837, LN-985, decided).** A choice's code
at a bit boundary is raw bits, so it is written as bits are: in binary,
which the owner prefers and every help writes, or in hex, never in
decimal: `PARK__GEAR_STATE := 0b00,`, `null := 0b11,`. A decimal code is
L0837, whose help gives the binary form as wide as the encoding's widest
code, so the codes line up with the field's bits, and the hex form. An
`exit_code` encoding is a process status number, not bits, so its codes
are decimal, and binary or hex there is L0837 too. Bit positions and
lengths (`bits[first + 16 .. first + 23]`), a frame's size (`byte[8]`), and an
`offset` are counts and values in the unit, and stay decimal. So the
base of a number says what it is, as a byte's literal is always hex
(LN-919). Compared: DBC value tables and C enums are written in any
base, usually decimal; SVD's enumerated values may be written `0b` or
`#` binary, as datasheets draw them.

**Values against bits (L0892).** A value always fits its bits, and every
raw value decodes (LN-276), so `encoded` loses nothing and `decoded`
can't fail:
- a flag takes one bit; a `byte` 8; a `bits8`, `bits16`, or `bits32` its
  width;
- a whole number (`_i`) takes up to 62 bits, and its declared range is
  exactly what its raw patterns hold: 0 to 2^w - 1, or -2^(w-1) to
  2^(w-1) - 1 with `TWOS_COMPLEMENT__SIGNEDNESS` after its place, each
  moved by an `offset` (the value a raw 0 stands for: a prescaler's
  `offset 1`, a bias). A range with negative values says how they are
  stored, and `UNSIGNED__SIGNEDNESS`, what no word means, isn't written
  (LN-277);
- the scale is the field's unit, never a factor on the line: a field in
  `sixteenth_kilometres_per_hour` holds the raw count, and storing it
  into `kilometres_per_hour` converts as any value does (R25), rounding
  as written into whole km/h;
- a choice's codes fit the bits, and every raw value is a member's code
  or a `null` code, which needs a nullable field.

**No `null` code on a number (LN-647, decided).** DBC signals often
reserve their top code for "not available" (0xFFF in 12 bits). A number
field has no `null` code: it is a plain whole number whose range is
exactly what its bits hold, and the program compares it with the
reserved code where the frame is read and gives its own nullable its
value. A nullable number field (`_i_n`) is L0892, whose help writes the
pattern out for the field:
```
// The record: oil__kilopascals_i range 0 .. 4095;
constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;

function oil__kilopascals_i_n(frame__engine_frame) range 0 .. 4094 {
    return null if frame__engine_frame.oil__kilopascals_i
            == OIL_NOT_AVAILABLE__KILOPASCALS_I;
    return frame__engine_frame.oil__kilopascals_i;
} end oil__kilopascals_i_n;
```
So `decoded` never hides a decision about what a code means, and the
reserved code is written once, in binary, where the program reads it.
The constant is a whole number in the field's unit, written in binary,
as a whole-number constant's value may be (LN-994), so the compare is
plain. Compared: DBC files record the
reserved code only in a comment or a value table, and C code compares
the raw value by hand, as Lane now does. Whether a choice keeps its
`null :=` line is LN-986.

Not built yet: a frame that is one bit pattern (`bits32` for a register,
LN-645), array fields (LN-646), fixed-point numbers and readings, which
wait for their raw form (LN-647), and `lane layout`,
which would draw a frame with both numberings and DBC's start bits
(LN-641). A register's records are encoded as `byte[N]`, least
significant first, and read and written by `read_device` and
`write_device` (11.3).

**`encoded` and `decoded` (L0894, LN-279).** The boundary is named at
each use. `encoded(value, boundary)` gives a `byte` array of the frame's
size; its record's type comes from the value's name (a name, a field, a
call, or a record literal; never a nullable one). `decoded(frame,
boundary)` takes its record's type from where its value goes, as every
value's type comes from a name, so it is the whole value of a
declaration, an assignment, or a `return`. A frame of another length
stops the program at the call (L1013, `` `decoded(..., chassis_can)`
takes a frame of exactly 8 bytes for `wheel_speed` ``).

**What runs.** The compiler writes each call's conversion as an ordinary
Lane function (`bitpack.rs`) before anything else checks the program:
for each field, `to_count` of each byte it touches, divided and taken
`mod` by powers of two and summed; `if` arms for two's complement and
for a choice's codes; a record literal, or a `byte` array built with
`to_byte`, at the end. The checker, the units, the ranges, the VM, and
native code then treat it as the program's own code, so the engines
agree by construction, and `lane ir` shows it. Its tokens all carry the
call's position, so a stop, a listing line, or coverage points at the
call. The ranges prove its arithmetic and its indices; each byte's
`to_byte` keeps its check (LN-642), and `decoded`'s frame length is a
precondition checked when the program runs (LN-643).

Compared:
- **Ada** separates the type from its layout as Lane does (a record
  representation clause, `Speed at 0 range 3 .. 14;`), checks fit and
  overlap, and names the bit numbering (`Bit_Order`); GNAT adds
  `Scalar_Storage_Order` for the byte order. Its mixed pairs follow
  "machine scalar" rules that surprise many users; Lane's one rule (the
  byte order picks the run's significant end) covers all four pairs.
- **C bit-fields** leave the order of fields, crossing a storage unit,
  the signedness of a plain `int` field, and byte order to the compiler,
  so one source gives different frames; MISRA restricts them and
  generated CAN code uses shifts and masks instead, which is what Lane
  generates, from a declared layout.
- **Rust** has no bit-fields; `packed_struct` writes `bit_numbering =
  "msb0"` and `endian` on the struct, as Lane writes both on every
  layout, and `bitfield` crates take positions from macros. Neither
  checks that every raw value means something.
- **Erlang's bit syntax** reads segments in order from the first byte's
  top bit, with signedness and byte order per segment: good for network
  formats, awkward for Intel CAN signals, whose bit 3 is not the fourth
  bit Erlang reads. Lane writes positions, which a reviewer compares
  with the DBC file or the datasheet line by line.

---

## 6. Control flow

### 6.1 Contexts (R7, R8, R39, R46, R47)

One construct replaces loops, blocks, `if`, `while`, and C's "goto
cleanup":

```
start loop_walk if position__count_i < INPUT_LENGTH__COUNT_I {
    constant SYMBOL__CHARACTER := input__text[first + position__count_i];
    position__count_i := position__count_i + 1;
    start context_move if SYMBOL__CHARACTER == "(" {
        floor__count_i := floor__count_i + 1;
        leave context_move;
    } else if SYMBOL__CHARACTER == ")" {
        floor__count_i := floor__count_i - 1;
        leave context_move;
    } else {
        // other characters do not move
        leave context_move;
    } end context_move;
    restart loop_walk;
} end loop_walk;
```

- `start context_x { ... } end context_x;` always runs. With `restart`
  it is an unconditional loop, `start loop_x { ... restart loop_x; }
  end loop_x;`.
- `start context_x if a { ... } end context_x;` is an if. With `restart`
  it is a while loop, `start loop_x if a { ... }`, because arms are
  re-checked on every entry.
- **A loop is named `loop_` (R39, LN-311, LN-1012, LN-1383).** Every
  for-each is a loop, whatever its body, as Ada's and C's `for` is; any
  other context loops when a `restart` names it, from any arm or from a
  context inside it. A loop's name starts with `loop_`, and any other
  context's with `context_`: an `on` or `compare` that looks at its
  value again is a `loop_`. The wrong prefix is L0307, whose help gives
  the right name. A reader sees from the start line whether the block
  can run again, as `loop`, `while` and `for` show it in Ada and C,
  without reading every arm for a `restart`. A for-each whose every path
  leaves or returns reads only its first item: it is still a `loop_`,
  and L0918 warns of it, as a linter flags a C `for` whose body always
  exits.
- `if a { } else if b { } else { }` on the start line is a choice. Arms
  are tried in order and the first true one runs (R55). If none is true
  and there is no `else`, the context is skipped.
- Every arm ends in `leave`, `restart`, or `return`. Falling off the end
  is an error (L0502).
- `leave context_x if cond;` and `restart loop_x if cond;` are
  conditional jumps. Any enclosing context may be named, giving
  multi-level break and continue. `return if cond;` (a procedure) and
  `return value if cond;` (a function) return only when the condition
  holds; they are guards, not the end of a path, so the function still
  ends in a `return`.
- A chain with `else if` ends in `else` (R49). An `else` that only exits
  must say why in a comment.
- Code after an unconditional terminator is unreachable, which is an
  error (L0508).
- Contexts can be left part-way, and earlier assignments stay done, as
  with `break` in C. The prover checks every exit against the context's
  invariants.
- Control flow stays structured (a reducible control-flow graph), which
  helps proofs, MC/DC analysis, and WCET.
- **Termination:** each `restart` must make a declared measure
  decrease, or a maximum restart count must hold. This also bounds WCET.
  A context marked as never-ending has no exit path. The measure is written `-- decreases e;` (LN-012, 6.1b).
- **Retired:** the dispatch-header alternative (all conditions listed
  first, then the named action contexts, like Simulink's If/Switch Case
  Action Subsystems). The owner doesn't want two ways to do the same
  thing (LN-009, wontfix).

### 6.1a For-each and counted loops (R76, R77, R78)

Off-by-one errors come from writing bounds by hand. A for-each context
visits each element, and every context counts its restarts, so neither
needs a hand-written bound:
```
start loop_each for symbol__character in line__text {
    ...
    restart loop_each;
} end loop_each;

start loop_count if loop_count.restarts() < ROUNDS__COUNT_I {
    ...
    restart loop_count;
} end loop_count;
```
- `for x in array` visits each element (a read-only copy). `restart`
  moves to the next element and `leave` stops early. No index is needed,
  so there's no off-by-one.
- `loop_x.restarts()` is how many times the context has restarted,
  starting at 0: the index in a for-each, the pass number in any loop.
  `if loop_x.restarts() < ROUNDS__COUNT_I` runs exactly
  `ROUNDS__COUNT_I` passes. `<=` gets a
  warning, since it runs one extra pass (L0905).
- A for-each's bound is the array's length, which gives its termination
  proof and WCET bound for free.

**Lambdas** (anonymous functions passed as values, as in
`list.filter(x => x > 3)`) are out, and so are built-in aggregate forms
such as `count of x in values where x > 3` (R69). Lambdas need functions
as values, and capturing variables needs hidden storage, which is hard to
analyse statically. Users write ordinary functions.

### 6.1b Problems that are usually recursive (R5)

- **Bounded recursion (LN-065, LN-550; built in stage 0, on the VM and
  natively).** A routine may call itself, directly or through others,
  when every routine of the cycle states its depth and a measure after
  its signature:
  ```lane
  procedure move_tower(disks__count_i range 1 .. 4, from__character,
          to__character, via__character)
  -- recursion <= HANOI_DISKS__COUNT_I;
  -- decreases disks__count_i;
  {
      ...
      move_tower(disks__count_i - 1, from__character, via__character, to__character);
      ...
  } end move_tower;
  ```
  `-- recursion <= N;` says at most `N` calls of the cycle run below the
  first; `-- decreases e;` gives a whole number at least 0 that every
  recursive call makes smaller. The measure may be a list compared in
  order (LN-773), `-- decreases m__count_i, n__count_i;`: each recursive
  call makes the first smaller, or keeps it equal and makes the next
  smaller, and so on, each item at least 0; Ackermann's calls make
  `(m, n)` smaller that way, which one whole number says only with a
  bound on `n` written in (`m * 1001 + n`). Routines that call each other
  share one depth, written on each (L0941), and each has its own
  measure, in its own parameters, with as many items on each (L0999); a
  call compares the callee's measure with the caller's. Without both lines a cycle is refused (L0619, L0940); lines
  on a routine that doesn't recurse are too (L0912). The depth is a
  constant (L0908).
  - **A development build** checks, as each routine of a cycle is
    called, that its measure is at least 0 and, when a routine of its
    cycle called it, smaller than that caller's (L1040; a list item by
    item, the first that differs deciding, all equal failing), and that
    no more than `N` calls of the cycle run below the first (L1041), on
    the VM and natively alike (the IR's `RecursionEnter`, which pops the
    cycle's number of measures; the cycle's state is the calls running
    and the innermost measures, one word each, in static memory, put
    back as each call returns).
  - **A proven build** has none of that code and proves it instead
    (L0917, 12.1): the measure at least 0 from the parameters' declared
    ranges and the `-- requires` lines; smaller at each recursive call,
    by writing the caller's measure less the callee's (with the
    arguments put in) as a sum, where equal terms cancel and the rest is
    bounded by what is known at the call (`n__count_i` less
    `n__count_i - 1__count_i` is 1); and the depth at least the largest value a
    measure of the cycle can start at. A chain of calls whose measures
    shrink and stay at least 0 can't be longer than that largest start,
    so the stack holds. A list is proved item by item, in order: each
    item at least 0 as the routine is called, and at each call the
    first difference (caller's item less callee's) that is at least 1
    must come after differences that are each at least 0 (`m__count_i`
    less `m__count_i` is 0, then `n__count_i` less `n__count_i - 1__count_i` is
    1). A list's depth is the number of lists below its largest start
    (LN-989, decided): every item is at least 0, and when an earlier
    item falls a later one may start again anywhere in its range, so
    each item `k` is bounded by `Hk`, the largest value the ranges give
    it at the entry of any routine of the cycle, and every list in a
    chain is one of `(H1 + 1) * ... * (Hk + 1)`. So a chain holds at
    most `(H1 + 1) * ... * (Hk + 1) - 1` calls below the first, and the
    stated depth must be at least that (L0917 otherwise): for
    Ackermann's `(m, n)` with `m` up to 3 and `n` up to 1000, 4 * 1001 -
    1 = 4,003, what `m * 1001 + n` gave. One measure is the same rule,
    `H1`. `lane build --checks none --listing` shows the bound with each
    `Hk`. It is a bound, not the depth reached (Ackermann's table
    reaches 126), as a single measure's is (LN-774 would tighten both).
  - **The stack** is `N + 1` frames of the cycle's largest frame, above
    the deepest its routines call outside it (13.2, `lane build`'s
    stack report and the target's `stack__kibibytes`, L0888).
  - **Compared.** SPARK allows recursion and proves termination with a
    `Subprogram_Variant` (a list of expressions, compared in order), but
    leaves the stack to a separate tool (GNATstack); Lane states the
    depth where the stack report reads it. MISRA C:2012 rule 17.2 and
    the JSF C++ rules (rule 119) forbid recursion outright, so a C
    program keeps an explicit stack. Ada's Ravenscar profile restricts
    tasking only, and recursion stays allowed and unbounded unless a
    project adds Annex H's `No_Recursion` restriction. Lane takes
    SPARK's variant, a list compared in order (LN-773; Dafny's
    `decreases` compares tuples the same way, padding a shorter one
    with a top value, where Lane asks for as many items on each routine
    of a cycle, as SPARK asks mutually recursive variants to match), and
    adds the depth, so the bound MISRA and JSF want is there without
    banning the recursive form.
- **Explicit stack:** depth-first search, flood fill, tree walks, and
  backtracking use a queue as a stack (`q := q.add(x);`, then `last()`
  and `q := q.without_last();`, R92) and a loop. A mechanical transformation (AoC 2015 day 7 does this).
- **Iterative algorithms:** breadth-first search (queue), bottom-up
  dynamic programming instead of memoized recursion, bottom-up merge
  sort or heap sort instead of quicksort, next-permutation instead of
  recursive permutations.
- **Filter/map/reduce** need no recursion at all: they are loops (a
  for-each with a condition).

### 6.2 Statements (R13, R19, R51)

- `x := expression;` assigns. A lone `=` is an error.
- A change is an assignment, written out: `x := x + 1__count_i;`,
  `x := x - (a - b);`, `x := x * FACTOR__COUNT_I;`. There is no `++`,
  `--`, `+=`, `-=`, `*=`, or `/=` (LN-316): one way to change a value,
  and a line never both changes and uses a variable. Each shortcut is
  a targeted error whose fix-it is the assignment, `n__count_i++;` "Lane
  has no `++`: a change is an assignment" with "write `n__count_i :=
  n__count_i + 1;`" (L0111; `+=` and the others L0110), and the
  statement is read as that assignment, so nothing cascades. Compared:
  C, Java, and JavaScript have both; Go keeps `x++` as a statement and
  has `+=`; Python and Rust have `+=` but no `++`; Ada and Fortran have
  neither, and Ada writes `X := X + 1;` as Lane does. The `1` carries
  its name, as every number but `0` does (R108, LN-317):
  `n__count_i := n__count_i + 1__count_i;`.
- One statement per line. Statements end with `;`. Lines ending in `{`
  or `}` don't.

---

## 7. Functions, procedures, and state

### 7.1 Functions and procedures (R37, R57)

```
function ground_speed__knots_q(true_airspeed__knots_q, wind_speed__knots_q)
-- requires wind_speed__knots_q <= MAX_WIND__KNOTS_Q;
-- ensures ground_speed__knots_q >= true_airspeed__knots_q;
-- derives ground_speed__knots_q from (true_airspeed__knots_q, wind_speed__knots_q);
{
    return true_airspeed__knots_q + wind_speed__knots_q;
} end ground_speed__knots_q;

procedure report(void) {
    write_output("never exceed the limit\n");
    return;
} end report;

procedure copied__cat_status(file__count_i range 0 .. 9_223_372_036_854_775_807) {
    variable read__read_result := read_chunk(file__count_i);
    ...
    return FAILED__CAT_STATUS;
} end copied__cat_status;
```
- **The end** (LN-1653, R39): every function and procedure ends with
  `end`, its own name, and a `;` after its last `}`, as a context ends
  `} end context_x;`. A bare `}` is L0220, whose help gives `} end
  name;`, and another name is L0404, naming the routine the `}` closes.
  Ada ends a subprogram `end Solve;` and checks the name; C, Rust and Go
  end every block with `}` alone, so the end of a long body says nothing
  of what it ends.
- **R66:** a **function**'s name carries its result's unit and stands for
  the result in `ensures` (L0405). Call sites show the unit:
  `speed__knots_q := ground_speed__knots_q(...)`. A separate result name
  (`function result__knots_q name(...)`) gets a targeted error (L0407). It returns exactly one value, writes nothing
  outside itself, reads nothing outside the program, and can't call
  procedures (L0614, L0622). So its result depends on its parameters
  alone: the built-ins that read the outside world (`read_file`,
  `file_length`, `argument_count`, `argument`, `standard_input`) are for
  procedures only (L0622, LN-015, LN-201), and so are those that act on
  it (13.10). A function that needs what was read takes it as a
  parameter (`option__flag(argument(k__count_i))`). A function
  whose name carries a nullable
  unit (`find__position_i_n`) may return `null`.
- **Consequence found in AoC day 3:** names are case-insensitive, so a
  constant holding a function's result can't reuse the function's name
  (`constant STEP_X__COUNT_I := step_x__count_i(...)` collides; R73,
  L0410). The value is named after what it holds. Open: whether to adopt
  a naming convention as well, e.g. verb-first function names
  (`compute_step_x__count_i`).
- A **procedure** may have effects (I/O, reading the world), and may give
  one result (R37, LN-252): its name then carries the result's unit, as
  a function's does (`copied__cat_status`, R66); a procedure whose
  name has no unit gives nothing (`function void` is rejected in favour
  of `procedure`, L0208). A procedure's result is read only as the whole
  value of a declaration, an assignment, or a `return`
  (`variable status__cat_status := copied__cat_status(file__count_i);`,
  `return copied__cat_status(file__count_i);`), never inside a larger
  expression, a condition, or an argument (L0630), so each statement has
  at most one effect and their order is plain. How a converting store
  rounds belongs to the store, so `.round_toward_zero()` may follow the
  call. Its result can't be dropped silently (L0612); `null :=` discards
  it on purpose. Ranges (R22), units (R25), and outcomes (R38) work on it
  as on a function's result; ensures may name it. The built-ins that act
  on the world and give an outcome (`open_file`, `read_chunk`,
  `write_file`, ..., 13.10) are such procedures.
- **Compared:** Nim splits the same way, `func` (no side effects) from
  `proc` (may have them), and both return values; SPARK's functions are
  pure and its procedures return through `out` parameters, which Lane
  doesn't have (parameters are read-only); Ada's functions may have
  effects; C, Rust, and Go have one kind of function. Lane keeps Nim's
  split, and adds the whole-value rule, so an effect never hides inside
  an expression (unlike Nim, where `f(g(), h())` may run two procs in an
  order the reader must know).
- **Parameters** are by-value and read-only (L0606, L0624): a call never
  changes its arguments, so a parameter behaves as a copy, but nothing is
  copied (7.2). An empty
  list is written `(void)`. Every path ends in `return`, even in
  procedures (L0504). Results can't be discarded silently (L0612);
  `null := f(...);` discards one on purpose (L0817 if the right side
  isn't a call that gives a result).
- No overloading (R57), and recursion only bounded (R5, 6.1b).

### 7.2 Results and copies

`grid := step(grid);` is implemented by passing the destination's
address to the function (a result slot, like C's struct return). The
size needs no runtime parameter, since sizes are static. When the
destination is also an argument, as here, the result goes to a temporary
and is copied once, because updating in place would overwrite cells the
function still needs to read. Arguments are passed as read-only
references, never copied: natively by address, and in the VM by
sharing the value (arrays, records, and collections are
reference-counted, and a change copies first only if the value is still
shared, so no program can tell). The compiler report lists every copy.

**`x := x.f(...)` updates `x` in place (LN-312, a language rule).** An
assignment whose right side is a method call on the same variable it
stores into, `q := q.add(item);`, `q := q.without_first();`, changes
that variable where it is, and so does `q := {};` (R121). This is part
of the meaning of the statement, not an optimisation the compiler may
or may not find: no copy of `x` is made, so the stack a program needs
and the time a step takes (O(1) at either end of a queue, O(n) for a
sorted insert, 10.5) follow from the source alone, on every engine and
natively, and a proof of stack use or timing may rely on it. It holds
for the language's collection methods, whose results are the receiver
changed; a user function's result (`grid := grid.step();`) is a new
value, built in a temporary of `x`'s size and copied once, as above, and
the temporary is counted in the function's stack. The statement still
shows the change: a method never changes its receiver otherwise (R85,
R92). Compared: Rust's `&mut self` methods (`v.push(x)`) and C++'s
member functions change the receiver in place but hide the change in a
statement that looks like a call; functional languages (`q =
Queue.snoc q x`) state a new value and leave sharing to the
implementation. Lane writes the assignment, as the functional languages
do, and states the in-place update, as Rust does.

### 7.3 State without globals (R53)

There are no program-wide globals. C's uses of globals each get a
dedicated mechanism:
1. **State between calls:** passed in and returned
   (`state := step(state, input);`). State that lives for the whole
   program is the state a task's step takes and returns (LN-500).
2. **Sharing between tasks and interrupts:** shared values and channels,
   with no protected objects (section 11.1, LN-502).
3. **Tuning values:** the calibration storage class (proposed).
4. **Hardware:** typed register interfaces (section 11.3).

Package-level variables are removed by decision (LN-545), but stage 0
still accepts them until that is built. The `day03` solution uses one,
which records and array results now make unnecessary.

Package-level constants (and, until then, variables) are initialized once, in
declaration order, before the main procedure runs. An initializer may
call functions (`constant SIX__COUNT_I := twice__count_i(3__count_i);`); it has
no caller, so it is no part of the recursion check (L0619). It may use
only values declared above it, directly or through the functions it
calls (L0626), the same on the VM and natively.

### 7.4 Errors and absence (R38, R82)

- No exceptions and no NaN. Absence is explicit: only a nullable value
  (R82) can be null, and the checker accepts its use only where it is
  known to be present (section 8). Faults inside Lane code can't occur
  (absence of runtime errors is proven). Hardware and environment faults
  go to a declared system-level safe-state handler.
- Status and value are tied together in **outcome types** (section 8),
  and a value is readable only in the branch that checked its status.
  Precedent: ARINC 429's Sign/Status Matrix. The rule for choosing:
  a failure is an outcome, and ordinary absence is a nullable value
  (`find` with no match, an empty queue's `first()`).
- Errors don't propagate implicitly. Each caller handles or forwards
  them, explicitly.

### 7.5 Entry points (R45)

A program starts at its main procedure, which the bakery names
(`program head {` with `main: head__head_status,`, 13.2, LN-527, K10);
no procedure is the main one by its name, and packages have none. A program with tasks has no main: its entry points are
the steps its tasks and interrupt handlers name (11.1). `lane run head.lane` starts
where the bakery says; `--main solve` chooses another, and runs a file
the bakery doesn't name (`--start`, its name before K10, is refused
with the new spelling). A program with several starts names each in
its block by a short name (LN-1107): an Advent of Code day is
`program 2026::day07 {` with `main: solve,`, `main_example: example,`
and `test_check: check__verdict,`, so `lane run day07.lane` runs
`solve` and `--main check` runs `check__verdict`, whose name ends in
its status's unit. `--main` takes a start's short name first, then a
procedure's; a short name that is also another routine's name is
L0895, so `--main` never means two things. A `test_` start is a test,
which `lane test` runs (13.2).

Nothing calls the main procedure (LN-1330, L0640): not itself, not
another routine, not through a recursion cycle, as C++ forbids using
`main` (C and Rust let a program call it, and Ada's main subprogram is
an ordinary one). Every start the bakery names is checked when the
program loads, and the one `--main` names when it runs or is built;
the VM and native code refuse IR read back from text that calls it. So
the main procedure runs once and is in no cycle, and its locals are
static memory (LN-1125): native code gives each its own place in
`.bss`, as a module-level value has, and its frame holds only the
small temporaries and what its calls pass; the VM's first frame lives
for the whole run. A program's large tables are its main procedure's
locals, passed down read-only to the routines that fill and read them
(R53, LN-545, LN-400), and the stack holds only the routines it calls:
2015 day 6's two 1000 by 1000 grids, in `solve`, need 320 KiB of stack
natively, not 9 MiB. A main procedure may give the program's status
(R122, 13.10), and may take one parameter, a command declared in a
recipe, which it gets already read and checked (`procedure
head__head_status(arguments__head_command)`, 13.10, LN-198). A project that builds many programs names each main
procedure after its program, with the program's status as its result
(`procedure head__head_status(void)` in `head.lane`, LN-260); one that
can't fail gives its one status too (`true__true_status`), rather than a
differently named `procedure true(void)`. A file with two main
procedures (`test.lane`'s `test` and `[`) has one program block; the
second is still chosen with `--main` (LN-665).

---

## 8. Data types (proposed unless noted)

Choices, records, outcomes, nullable values, `on`, and methods are
implemented in stage 0's checker and VM, and in the native
back end (except nullable text and bit patterns, L0701; layouts in
`language/stage0/src/native/README.md`).

One family, each a generalization of the last:
1. **Choice** (enumeration, R80, implemented):
   ```
   // in a .recipe file
   choice engine_state {
       STOPPED__ENGINE_STATE,
       STARTING__ENGINE_STATE,
       RUNNING__ENGINE_STATE,
   }
   ```
   One member per line with a trailing comma, named `NAME__CHOICE`
   (L0804), numbered 0..n−1 in order, with no manual values. A variable
   names the choice as its unit and takes no representation letter:
   `variable main__engine_state := STOPPED__ENGINE_STATE;`. Only `==`
   and `!=` against the same choice are allowed: no arithmetic, no
   ordering, and no arithmetic as an index; arrays may be indexed by a
   choice itself (R102). A choice declared `ordered choice
   run_status { ... }` also takes `<`, `<=`, `>`, `>=`, `minimum` and
   `maximum` between two of its members, by the order they are listed
   (LN-300), so a status listed best to worst combines two steps with
   `maximum(a__run_status, b__run_status)`. Any other choice refuses
   them (L0810, whose help says to mark it `ordered`), so an order is
   used only where it was declared on purpose. Ada orders every
   enumeration (`'Max`, `<`), C's enums are numbers, and Rust orders an
   enum only where it derives `PartialOrd`, which Lane's `ordered`
   follows. `ordered` marks only a choice (L0251).
2. **Flag:** the standard choice `{ false, true }`. Comparisons produce
   flags, and `and`, `or`, `not` operate on them. `true`/`false` are
   implemented in stage 0.
3. **Outcome** (R38, implemented): a choice whose members may carry a
   value, for a result that may have failed.
   ```
   // in a .recipe file
   outcome airspeed_reading {
       VALID__AIRSPEED_READING gives airspeed__knots_q,
       STALE__AIRSPEED_READING gives age__milliseconds_q,
       FAILED__AIRSPEED_READING,
   }
   ```
   - Members are named like a choice's (`NAME__OUTCOME`, L0804), one per
     line with a trailing comma. Each gives no payload, one
     (`gives value__unit`), or several in parentheses
     (`gives (data__byte[65_536__count_i], size__count_i range 1__count_i .. 65_536__count_i)`, as
     Rust's struct variants and Ada's variant records carry several
     components), each named like a record field, with constant array
     sizes and a whole number's range; a payload can't be plain `text`,
     and each payload has its own name (L0829). A payload may be a
     collection, its capacity fixed in the declaration as a declared
     collection's is (LN-1105), so a parsing function gives "these
     ranges, or malformed" as one result:
     ```
     outcome parsed_ranges {
         RANGES__PARSED_RANGES gives ranges__ip_range_set[1_000__count_i],
         MALFORMED__PARSED_RANGES,
     }
     ```
     `RANGES__PARSED_RANGES(found__ip_range_set)` copies the collection
     into the payload once, as a declaration copies one (more items
     than the capacity stop the program there, L1018); the outcome is
     returned with it, and `on` reads it in its member's branch like
     any payload (`parsed__parsed_ranges.ranges__ip_range_set.used()`,
     passed on, walked by `for`, or copied into a variable). Compared:
     Rust's `Result<BTreeSet<Range>, ParseError>` holds a heap-allocated
     set; Ada's variant record holds a bounded container whose capacity
     is a discriminant fixed in the declaration, as Lane's is. A member
     with several payloads is built with all of them, in order
     (`DATA__READ_RESULT(bytes, n)`, L0830). A variable names the outcome as its unit:
     `reading__airspeed_reading`. Members are global names and names
     ignore case, so a value can't take a member's name: in `outcome
     measured_length { LENGTH__MEASURED_LENGTH gives ..., }`, a parameter
     `length__measured_length` is the member's name, and L0607 (L0604 at
     package level) names the member and its outcome (or choice) instead
     of reporting each use.
   - **Building:** `VALID__AIRSPEED_READING(speed__knots_q)` for a member
     with a payload (stored as a field is, converting units, R25), and
     `FAILED__AIRSPEED_READING` alone for one without (L0830).
   - **Handling** is only with `on`, every member exactly once (R81,
     L0811), over a variable or field (L0812). A payload is readable only
     inside its member's own branch, as a field of that value, until the
     value may be assigned again (the rule for nullable proofs below); in
     a branch shared by several members, or anywhere else, it is L0831,
     and it is read-only:
     ```
     start context_reading on reading__airspeed_reading {
         VALID__AIRSPEED_READING {
             speed__knots_q := reading__airspeed_reading.airspeed__knots_q;
             leave context_reading;
         }
         STALE__AIRSPEED_READING, FAILED__AIRSPEED_READING {
             leave context_reading;
         }
     } end context_reading;
     ```
   - An outcome can't be compared with `==` or `!=` (nor can a record
     holding one), tested with `is null`, made nullable, written, kept in
     a collection, or discarded: a function's outcome result must be used
     (L0612; `null :=` doesn't apply), and a built outcome must be stored,
     returned, or passed on (L0832). Functions return outcomes, records
     and arrays hold them.
   - Size is the tag plus the largest payload, so it is static (a
     collection payload's is its capacity's). Stage 0
     lowers an outcome after checking to a record (the member, then every
     payload, a collection one held whole in the record) and a choice of its members, which every engine and the
     native back end already run, so it doesn't overlap the payloads yet.
   - `parse_integer` stays nullable (10.6): "no digits here" (or digits
     past 64 bits) is absence,
     like `find` with no match, which callers test to classify text (a
     wire name or a number, AoC 2015 day 7); whether that is a failure is
     the caller's to say with its own outcome. A built-in outcome would
     also need a language-defined type and a payload name, which would fix
     the parsed number's unit, which is now taken from where it goes
     (4.3).
4. **Nullable** (R82, R91, R94, implemented): a two-valued outcome
   (present or `null`). Non-nullable is the default. The name says so:
   a final `_n`, always last: after a number's representation letter
   (`best__position_i_n`; `_q_n`, `_r_n`, `_f_n` likewise), after the
   unit or type otherwise (`found__flag_n`, `start__wheel_state_n`); on
   an array's name it makes each element nullable (`signals__count_i_n[729__count_i] := { all := null };`).
   `null` goes only into nullable names (L0813). Tests are
   `x is null` and `x is not null`; `== null` is an error (L0814).
   There is no default for a null value (R91, L0825). Anywhere else (arithmetic, an
   index, a condition, a parameter or name that isn't nullable) a
   nullable value must be **known present** (L0815), which stage 0
   decides with a deliberately simple rule:
   - inside the `not null` branch of `on x`;
   - inside a context arm whose condition proves it: `if x is not null`,
     also through `and` (`if (a is not null) and (b is not null)`), and in
     later arms or `else` after `if x is null { ... }`;
   - on the right of `x is not null and ...` or `x is null or ...`;
   - after `leave context_x if x is null;` (or `restart`, or `return …
     if x is null;`), for the rest
     of the block, since those lines run only when the condition was
     false; also through `or` (`leave context_x if (x is null) or (y is
     null);` proves both);
   - after a store of a value that is never null (`x := 0;`, or a
     declaration with such a value), until the next store (LN-1522), as
     Kotlin's and TypeScript's narrowing by assignment (LN-1540 asks the
     owner);
   - after a context, what every path out of it knows (LN-1522): each
     `leave` of it, with what is known there (a `leave ... if c` adds
     what `c` true proves), and passing it by with no arm taken (an `if`
     with no `else`, with what every condition false proves; a for-each
     whose items run out). So a default is a context that stores it:
     `start context_d if x is null { x := 0; leave context_d; } end
     context_d`, after which `x` is present (L0825 shows this for
     `??`), and a guard inside a nested context counts after it when
     every way out passes the guard (LN-1523). A context that acts as a
     guard is the case with no way out: one arm, no `else`, not a
     for-each, and every path through the arm ends in `return`, in
     leaving or restarting an enclosing context, or in restarting this
     one (which tests the condition again), never in leaving it. The
     lines after it run only when the condition was false, so a guard
     that needs statements first is written as one:
     ```
     start context_stuck if (LEFT__CHIP_VALUES_I_N is null) or (RULE__BOT_RULE_N is null) {
         next__factory.faulty__flag := true;
         return next__factory;
     } end context_stuck;
     // both are present here
     ```

   A proof covers a variable, parameter, or field path
   (`route.best__cost_i_n`), or a map's lookup whose key is one of those
   or a literal (`m[k]`, LN-1520), never an array element or a call
   (copy those into a constant first). A lookup is present after
   `m.contains(k)` is true, after `m[k] is not null` or `on m[k]`, and
   after `m := m.add(k, v);`, and inside a `for k in m` that never
   assigns `m` whole: a store of an item never removes a key, so only
   assigning the whole map, or the key, ends its proof (LN-1541 asks the
   owner). It holds in statement order, at most to the
   end of its block, until the first statement that may assign to that
   variable: an assignment, a method statement `x.f();`, or a nested context with an
   assignment anywhere inside it (for a package-level variable, also a
   call to one of the program's procedures; built-ins such as
   `write_output` write no variables). The proof ends before that statement and stays ended
   to the end of the branch, so none of that statement's reads are
   covered (a nested context may run again after its assignment), except
   the right side of `x := f(x);` and the receiver and arguments of
   `x.f();`, which are evaluated before the store. So a walk is fine:
   `start loop_walk if x is not null { total := total + x; x := next(x);
   restart loop_walk; }`, since `restart` checks the condition again.
   When unsure, the checker rejects the use and says how to check the
   value.

**Acting on a value (`on`, R81, implemented):**
```
start context_apply on kind__gate {
    AND__GATE {
        ...
        leave context_apply;
    }
    OR__GATE, NOT__GATE {
        ...
        leave context_apply;
    }
} end context_apply;

start context_found on best__position_i_n {
    null {
        ...
        leave context_found;
    }
    not null {
        // best__position_i_n is present here
        ...
        leave context_found;
    }
} end context_found;
```
- Over a choice, every member appears exactly once across the branches;
  over a nullable value, `null` and `not null` each appear once. A
  missing, repeated, or foreign case is a compile error that lists them
  (L0811). There is no `else` and no fall-through.
- `on` is a context: each branch ends in `leave`, `restart`, or `return`;
  `restart` evaluates the value again, and `loop_x.restarts()` counts
  the passes.
- Anything else (a plain number, an array) is L0812; over a nullable
  value, the value must be a variable or field path.

**Records (R79, R87, implemented):**
```
// in a .recipe file
record wheel_state {
    speed__metres_per_second_q range 0.0 .. 100.0 delta 0.01;
    brake_pressure__pascals_q range 0.0 .. 10_000.0 delta 0.5;
    history__count_i[8] range 0 .. 9;
}

// in code
variable front_left__wheel_state := wheel_state {
    speed__metres_per_second_q := 0,
    brake_pressure__pascals_q := 0,
    history__count_i := { all := 0 },
};
front_left__wheel_state.speed__metres_per_second_q := 0;
front_left__wheel_state := front_left__wheel_state.braked__wheel_state(BRAKE_PRESSURE__PASCALS_Q);
```
- Records are declared in recipes. Type names are lower case
  (L0906 warns otherwise, LN-1317; no `__`, L0803). Fields are value names of any
  type, including arrays with constant sizes and other records; a record
  may not contain itself (L0803).
- A literal names every field exactly once, one per line, with a
  trailing comma (L0806, L0602, L0603). There are no constructors and no
  defaults: setup logic lives in ordinary functions that return a record.
- Access is `record.field` (L0807); fields are assignable, including
  through arrays
  (`wheels__wheel_state[first + 1__count_i].speed__metres_per_second_q` and
  `trip__route.names__character[city: first + 3__count_i][letter: first]`).
- Records are passed, returned (several results from one function),
  stored in arrays, and compared with `==` and `!=` field by field. A
  record or choice goes only where the same type is expected (L0818).
- A value holding a record is lower case like any variable
  (`front__wheel_state`, R79, LN-003); a capital is the casing warning
  L0902.
- Private fields are those omitted from the package's `.liner`.

**Methods (R85, implemented):** `x.f(args)` means `f(x, args)` for a
user function or procedure whose first parameter takes `x` (the same
record or choice, or the same unit and array shape; L0808), in
expressions only. There is no statement form: `x.f(args);` would change
`x` on a line that shows no assignment, so it is an error whose fix-it
is the assignment `x := x.f(args);` (L0809, R37). A procedure is called
directly, `f(x, args);`. `.capacity()`, `.used()`, and `.restarts()` keep
their meanings. The language-provided
methods of collections (10.5) and text (10.6) use the same call style;
their names (`add`, `find`, ...) are reserved, so no procedure may use
them.

**Object orientation (DO-332):** records, encapsulation, composition,
and type invariants are in. Inheritance, dynamic dispatch, overloading,
hidden constructors and destructors, and exceptions are out. Most
DO-332 object-oriented objectives therefore don't apply.

**No generics (R16):** the language provides containers (arrays, and
the fixed-capacity queue, set, and map of 10.5) and operations on every
numeric type (`minimum`, `maximum`, `absolute_value`, `clamp`).
Algorithms over different record types are written per type.

---

## 9. Memory (R5)

- Every size and capacity is a compile-time constant. There is no heap.
- The maximum stack depth is computed: each routine's frame along the
  deepest chain of calls, and a recursive cycle at its stated depth,
  `N + 1` frames of its largest (6.1b).
- Every variable has a starting value. Text starts as spaces, arrays as
  their fill value.
- The self-hosted compiler will have fixed capacities and report cleanly
  when one is exceeded.

---

## 10. Arrays and text

### 10.1 Arrays (R42, R56, R99)

```
constant SAMPLES__VOLTS_Q[3] delta 0.5 := {
    1.0,
    2.0,
    3.0,
};
variable history__volts_q[64] range 0.0 .. 5.0 delta 0.5 := { all := 0.0 };
constant LABEL__TEXT := "volts";
```
- Explicit size. A declaration with a value gives a complete initializer
  or the fill form `{ all := v }` with any value; a local may have no value (R112). A size (or a collection's capacity) is constant
  arithmetic, folded when checking (L0615): integer literals, constants
  whose value is constant arithmetic, `+ - *`, `/` (exact, or rounded as written, R104), `rem`,
  `mod`, negation, and parentheses, e.g. `ways__count_i[CAPACITY__LITRES_I + 1__litres_i]`
  or `constant SIZE__COUNT_I := CAPACITY__LITRES_I + 1__litres_i;`. A step that
  divides by zero or leaves the 64-bit range is a compile error (L0625). The item count must match the size (L0601). One item
  per line, with a trailing comma (L0602, L0603).
- **A whole array is assigned in the same forms (R113, implemented in
  stage 0, on every engine and natively):** `grid__count_i := { all := 0 };`
  refills every element, and a list (`row__count_i := { a, b, c, };`, one
  item per line) gives each, checked as a declaration's are (L0601,
  L0603, the items' units and ranges, R108's named numbers, and the
  members of an array indexed by a choice, R102). The place is a
  variable, a row of one (`grid__count_i[first + y] := { all := 0 };`), a
  record's array field, or text (`line__text := { all := " " };`); its own
  sizes are the declaration's. A list is built apart before it is
  stored, so its items may read the place. A single value takes no
  braces (L0616), and a collection changes through its methods.
  Compared: C can't assign an array (`memset` or a loop); Ada assigns an
  aggregate, `Grid := (others => (others => 0));`; Rust writes
  `grid = [[0; 10]; 10];` or `grid.fill(0)`. Lane follows Ada: one
  form, the declaration's, for both.
- **A constant takes its size from its value (R109, implemented in
  stage 0, on every engine and natively).** A constant written without
  a size gets the size of its initializer when that is known when
  compiling: a text literal (`LABEL__TEXT` above is `[5]`), a `{ ... }`
  list (a list of text: the longest item), an array declared with a
  size or a row of one, a record field, a view whose length is a
  constant, or a call to a function whose `return`s all give arrays of
  one size known when compiling (`constant HASH__TEXT :=
  keyed_digest_hex__text(...);` is `[32]`, through a package boundary
  too: each function carries its result's size to its importers). The
  size is written into the declaration before checking, so the checker,
  the engines, and native code see a sized constant. When the value's
  size is known only when the program runs (a parameter `x[]`,
  `read_file`, a function returning one, or `return`s of different
  sizes), L0852 says where the size is lost and asks for it to be
  written. A constant in a block whose value is a view holds the view
  (10.4, LN-1103), so it takes the view's lengths even when they are
  known only when the program runs; at module level such a view is
  L0852 too. Variables still write their sizes: a
  variable is a place, sized for what it will hold, not for its first
  value. Compared: C sizes `char s[] = "abc";` from its initializer but
  not from a call; Rust's `const` needs its type written, though `let`
  infers an array's length; Ada's constants take their bounds from the
  initializer (`X : constant String := F (Y);`), call or not; Zig
  infers both. Lane follows Ada for constants, since a constant is its
  value.
- **Anchored positions (R99).** Every index and every view's start is
  written from an anchor, then optionally counts, each after `+` or `-`:
  - `first`, the first position: `x[first]`, `x[first + i]`,
    `grid[y: first + i][x: first + j]`;
  - `last`, the last position, the length of what is indexed minus one:
    `x[last]`, `x[last - 1__count_i]`; in text, the last character in use
    (LN-231). The third anchor before LN-231, `x.size()`, is retired:
    `x[x.used() - 1]` is L0246, whose help gives `x[last]`.

  A context's pass number is a count, not an anchor (LN-316):
  `x[first + loop_walk.restarts()]`, `x[first +
  loop_walk.restarts() + 1]`. `x[loop_walk.restarts()]` is L0827
  ("`loop_walk.restarts()` is a count of passes, not an anchor"),
  whose fix-it adds `first + `, so the reader never needs to know that
  passes count from 0. (It was an anchor before; 82 indices in the
  Advent of Code, coreutils, and test programs gained `first + `.)

  The counts are a chain of `+` and `-`, read left to right (R14,
  LN-1655): `x[first + y + 1__count_i]`, `x[first + w - 1__count_i]`; an
  anchored term in parentheses is the same position, `x[(first + w) -
  1__count_i]`, an index minus a count (LN-1648). A count with another
  operator is in parentheses: `x[first + (y * WIDTH__COUNT_I)]`. A bare number or name is not a position: `x[0]`,
  `x[i]`, and `x[x.capacity() - 1]` are L0827, whose help gives the anchored
  form (`x[first]`, `x[first + i]`, `x[last]`). So there is no 0-or-1
  question, and the reader sees where counting starts. Each dimension
  has its own anchor; `last` is per dimension (`grid[y: last][x: last - 2__count_i]`),
  also of a parameter (its length travels with it), a field
  (`car.history__count_i[last]`), and a call's result
  (`digits__count_i()[last]`). In text `last` is the last character in
  use: positions are only inside the used part (LN-231). A view's start
  is a position, `line__text[first + DATE__COUNT_I .. first + DATE__COUNT_I + DATE_LENGTH__COUNT_I - 1__count_i]`,
  and its length a count.
  An array's size (`variable x[10]`) is a capacity, and a map's key
  (`m["ab"]`) a key: neither has an anchor. `first` and `last` are
  written only inside the brackets they belong to (L0826), and only as
  the anchor, so the count after it holds neither (`x[first + (first +
  w)]` counts from `first` twice and is L0826, whose help is `x[first +
  w]`; L0827's help for `x[w - 1]` is `x[first + w - 1]`, and for `x[i
  + last - 1]` `x[last + i - 1]`, the anchor moved to the front, since
  a chain of `+` and `-` has one value in any order): not as a value
  on their own, not as a view's length (`[first + i .. last]` runs to the
  end), and not on a collection (a map is indexed by key; the first and
  last items are `first()` and `last()`, which stay methods). The unit
  checker treats the anchors as `index` (LN-1013), a reading of `count`,
  so `x[first + distance__metres_i]` is L0712 and `x[first + at__index_i]`
  L0716. Positions that `find` and `index_of` give are `index` values,
  their own anchor (10.6). Out-of-range positions are
  ruled out by proof; stage 0 checks them at run time: a position before
  `first` or after `last` stops with L1001, never wrapping around ("index
  3 is outside 0..2"; for an empty array or view, "index 0 is outside an
  empty array", as Rust's message gives the length rather than an empty
  range). A lint
  (L0907) suggests `x[last - k + 1__count_i]` for `x[first + x.capacity() - k]`.
  `first` is 0 on every engine; each engine reads `last` as `.capacity() - 1`
  of what it indexes, so in stage 0 a call's result is computed once more
  for its length.
- **Indexed by a choice (R102).** A dimension may be a choice instead of
  a size, with one element per member:
  `constant RIGHT_OF__HEADING[heading] := { NORTH__HEADING := EAST__HEADING, ... };`,
  `variable registers__count_i[register] := { all := 0 };`, and in a recipe
  a record field `registers__count_i[register];`. A list names every
  member exactly once, one `MEMBER := value,` per line, in any order; a
  missing, repeated, or foreign member is L0828, which lists them, as
  `on` does (L0811). It is read and written with a value of that choice,
  `x[kind__gate]`; a choice isn't a position, so the anchors of R99
  don't apply, a view takes no range of the dimension (it may index it
  by member), and a choice indexes no other
  array (L0828). `.capacity()` is the number of members, a for-each visits
  the elements in member order, and the array passes to a `name[]`
  parameter like any other. After checking, the dimension becomes the
  number of members and the list is put in member order, so the engines
  and the native back end see a plain array indexed by the member's
  position.
- `samples__volts_q.capacity()` is the array's fixed capacity, written
  without parentheses (R58). A row has one too: `grid[first].capacity()`. It is
  known at compile time for a declared array, and travels with the array
  into a `name[]` parameter, which takes any length (R75).
- **Named dimensions (R56, implemented in stage 0, on every engine and
  natively).** An array of two or more dimensions names them, so rows
  and columns can't be confused:
  ```
  variable grid__flag[x: 140][y: 140] := { all := false };
  grid__flag[x: first + 3][y: first + 5] := true;      // an element
  grid__flag[y: first + 5][x: first + 3] := true;      // the same element
  grid__flag[y: first + 2] := { all := false };        // a column
  grid__flag[x: first + 2]                             // a row
  grid__flag[x: first + 2 .. first + 4]                // three rows
  grid__flag.x.capacity()                                   // a dimension's length
  function lit__count_i(grid__flag[x:][y:]) range 0 .. 19_600 {
  ```
  - **Declarations** name every dimension, one bracket each, `[name:
    size]` (LN-1656); so do record fields (`cells__count_i[x: 10][y: 10];`),
    outcome payloads, and text arrays (`names__character[city: 10][letter: 16]`). A dimension's name is a plain word, not a value's
    name or a keyword (L0634), and is named once (L0635). A
    one-dimensional array names nothing (`line__text[80__count_i]`,
    `row__count_i[]`; a name there is L0638): with one dimension there is
    nothing to confuse, and one spelling is kept. An unnamed or
    positional multi-dimensional declaration (`grid[140][140]`) is
    L0633, with the named form to write. Every dimension in one bracket
    with commas, `grid[x: 140, y: 140]`, the form before LN-1656, is
    L0221, read as if each `,` were `][`, with the new form as its help.
  - **Indices, views, and lengths** name the dimensions they fix or
    narrow, each once, one bracket each, in any order (LN-2600): a
    position drops the dimension, a range keeps part of it, and a
    dimension not named is kept whole. For an array declared `[y:
    ...][x: ...]`, `grid[y: first + i][x: first + j]` and `grid[x: first
    + j][y: first + i]` are one element, `grid[y: first + i]` is a row
    and `grid[x: first + j]` a column. `all` is not written in an index:
    `grid[y: all][x: first + j]` is L0823, whose help drops the bracket,
    and it is read as if the bracket weren't there, so nothing else is
    reported; `[y: first .. last]` is the same error. An unknown
    dimension is L0634 (the message lists the array's names), a
    repeated one L0635, and brackets without names (`grid[i][j]`, a row
    `grid[i]`) L0633 with the named form. A missing dimension can't
    silently pick the wrong element: where one value is wanted, a view
    is already an error of its own. Compared: C, Java and Rust write one
    bracket per dimension (`a[i][j]`, a row `a[i]`) by position and have
    no column view; Fortran, Ada, MATLAB and NumPy put the dimensions in
    one pair with commas (`a(i, j)`, `a[i, j]`), where a column needs a
    whole dimension written by position, `a(:, j)` or `a[:, j]`; xarray's
    `da.isel(x=j)` and Julia's NamedDims (`A[x=j]`) name the dimensions
    they fix, in any order, and keep the rest whole. Lane takes C's
    brackets, xarray's reading of what is left out, and requires the
    names, so a row and a column are each written one way. `grid__flag.capacity()` doesn't say which
    dimension (L0633, which offers `.x.capacity()` and `.y.capacity()`);
    `grid__flag.x` alone is no value (L0634). `last` in a part is that
    dimension's last position, its length less one, read from the
    array's sizes and not from a row the earlier positions pick (LN-430).
  - **The declaration's order is the layout's.** No index depends on
    the order the dimensions are declared in; it fixes how the array is
    laid out in memory, how a nested list fills it (the outer list is the
    first dimension), what a for-each walks (the first dimension, row by
    row), and C interop's layout. Messages show a named index in that
    order. Compared: Ada's named associations (`F (Y => 2, X => 1)`, in
    aggregates and calls), Python's keyword arguments (xarray's
    `da.isel(y=2, x=1)`), and Julia's NamedDims take any order, as Lane
    does; Fortran, C, NumPy, and pandas' `.loc` have one order, by
    position, and no names.
  - **Parameters and arguments.** A parameter names its dimensions
    without sizes, `grid__flag[x:][y:]` (each takes any length, R75; a
    size is L0413, a positional `grid[][]` L0633). An argument names the
    same dimensions in the same order (L0637), as does a whole array
    assigned to another, returned (a function's result takes the names
    of the array it returns), or stored in a record field: a whole array
    keeps its declaration's layout, so a `[y, x]` array passed as `[x,
    y]` would be turned, and the help maps the names in the call,
    `f(grid[x is x][y is y])`, to pass it turned. Whether such an
    argument should be turned without the mapping is LN-2603's
    question.
  - **Mapped in a call (LN-475).** An argument may take the parameter's
    names for its own, every dimension once, in any order:
    `total__count_i(grid__count_i[x is row][y is column])` passes a
    `[x: 4][y: 3]` array to `grid__count_i[row:][column:]`, and
    `[y is row][x is column]` passes it turned, a transpose: natively a
    view with its steps swapped, nothing copied (the VM copies, which a
    read-only parameter can't tell). Only an argument written in the
    call, with every dimension mapped, turns the array (L0639); the VM
    and x86-64 build it, and WebAssembly and Cortex-M refuse it as not
    built yet (L1320, L1300). Anywhere else, or beside a position or a
    range, `x is row` renames a dimension a view keeps whole, its
    brackets in any order and the view in the array's order (LN-596,
    LN-2600, 10.7):
    `other__count_i[row is x][col is y]` is `other__count_i` seen as
    `[x, y]`, so it meets a `[x, y]` array in one array operation, and
    `[row: first][col is y]` keeps one renamed dimension. The array's
    own name comes first, as in a call. One helper now serves `[x, y]` and `[row, column]`
    arrays. Compared: Ada's named associations map a parameter's name to
    an argument, not dimensions; NumPy's `transpose` and Fortran's
    `TRANSPOSE` reorder by position (Fortran's copies); xarray renames
    and transposes by name, as Lane does, but at run time. A view
    keeps the names of the dimensions it keeps (`grid[x: first .. first + 1]` is `x` by `y`); a view of one dimension, a row or a column,
    has no names and passes to a `name[]` parameter. A package's `.liner`
    repeats each parameter's names exactly (L0848). Compared: Fortran's
    assumed-shape `a(:, :)` and Ada's unconstrained `Matrix` match by
    rank only; xarray aligns arguments by name and may broadcast or
    transpose; Lane matches by name and refuses, since turning an array
    is work a reader should see.
  - **How it is built.** `dims.rs` runs first, before every other check:
    it checks every name and rewrites each named index into the
    positional form the rest of the compiler already knew, in
    declaration order with the dimensions not named filled in whole
    (`grid[first + 3__count_i][first + 5__count_i]`, a column
    `grid[all][first + 2__count_i]` inside the compiler, a row
    `grid[first + 2__count_i]` when the whole dimensions come last), so the
    checker, the ranges, every engine (the VM, x86-64, WebAssembly,
    Cortex-M, the FPGA path, C interop) and the IR they read are the same
    for any order the brackets are written in, and messages show those
    positions with their names again, in declaration order. In the
    Advent of Code, coreutils, and native test programs, 31 arrays and 18 parameters name their
    dimensions (`x`/`y`, `row`/`column`, `city`/`letter`,
    `origin`/`destination`, `visited`/`at`, ...).
  - **Storage order (owner prefers compiler-chosen; proposed):** with
    named dimensions and no pointers, the program can't observe memory
    layout, so the compiler may choose the order, as it already reorders
    record fields (R24). Conditions: a documented, deterministic rule
    (e.g. the dimension indexed in the innermost loops is stored
    contiguously); the choice is shown in the layout report and flagged
    when it changes between builds (it affects timing); the programmer
    can pin it (`layout [y, x]`); interface types keep their declared
    layout. Matters most on cached processors (several times faster or
    slower); little on cacheless microcontrollers.
- Whole arrays can be assigned, passed, and returned from functions
  (7.2). So can whole rows of a multi-dimensional array: `grid[y: first + i] := row;`
  needs the row's length (another length stops with L1011),
  and `grid[y: first + i]` is read where an array is read (a `name[]` parameter,
  `write_output`, a for-each, the right of `:=`, `==`, a text method, or a
  view's base). The index is checked as any index is (L1001).
- **Open:** array initializers from function calls, and re-filling an
  array in one statement.

### 10.2 Native multi-dimensional arrays (R33, proposed details)

- Static shapes, checked at compile time: (3×4)·(4×2) gives (3×2), and a
  mismatch is a compile error.
- No implicit broadcasting.
- `*` between arrays is an error, because it is a false friend: matrix
  product in MATLAB, element-wise in NumPy. Operations are spelled out;
  the keywords are open (candidates: `matmul`, `dot`, `cross`,
  `transpose`, element-wise `each`).
- **Units in arrays:** homogeneous arrays first. Mixed-unit matrices
  (state vectors, covariances, where the unit of P[i, j] is unit_i ×
  unit_j, per Hart's *Multidimensional Analysis*) are planned.
- **Reference frames:** vectors carry a frame. Rotations are typed from
  one frame to another, and mixing frames is an error.
- No plain `inverse`. Solving a linear system returns an outcome
  (solved, singular, ...).
- Built-in operations use fixed, reviewed code templates per target.

### 10.3 Text (R21)

- **Text is its own type (LN-195, LN-230):** 7-bit ASCII, a capacity
  declared in brackets (`variable line__text[80__count_i] := "";`), and the
  characters in use, from none to the capacity. Every character in use
  is data, trailing spaces too: `""` is empty text, and `"ab" == "ab "`
  is false. A literal is text whose capacity is its length; a constant
  takes its capacity from its value (R109). Compared: C ends text with a
  NUL byte (a scan, and an overrun when it is missing), Pascal's
  `ShortString` keeps its length in its first byte (at most 255), Ada's
  `Bounded_String` and Rust's `heapless::String<N>` keep a fixed capacity
  and a stored length, as Lane does; Fortran and COBOL pad with blanks,
  as Lane did before.
- **A character array is a plain array** (`row__character[5__count_i]`, a grid
  `keypad__character[row: 5__count_i][column: 5__count_i]`): fully initialized, every
  character data. A literal fills it only at its exact length (L0244);
  `{ all := " " }` fills it. Text has one size, its capacity (L0243): an
  array of texts names a text type (`type room_name is text[80];`,
  `rooms__room_name[100__count_i]`).
- **`.capacity()` and `.used()` (LN-006, LN-231):** a text's capacity,
  and how many characters it holds now, read from where it is kept, so
  in constant time. Positions are only inside the used part: `t[first]`
  to `t[last]`, `last` the last character in use, `t[first + i .. last]`
  a view to the last one, and a for-each visits the characters in use.
  Writing `t[first + i] := c` changes a character in use; past the used
  part is L1001.
- **Text too long for where it is stored (LN-232)** is never cut: a
  literal or other text whose length is known when compiling is L0620;
  otherwise the store is checked when the program runs (L1011, "text of
  12 characters doesn't fit in a text of 8"), and a proven build
  (`--checks none`) lists the check until it is proved. A text's characters
  past its length are 0 wherever it is kept, so two equal texts have
  equal bytes.
- **Building text (LN-234):** text grows by holes, `line__text :=
  "{line__text}{word__text} ";`, with no `add` and no `+`. A character
  array becomes text through a hole, `"{row__character}"` (L0247 where
  it would be stored as text without one); text is stored in a character
  array of its length, and passed to a `name__character[]` parameter as
  its characters. Text is not filled (L0245): it starts from `""` or
  from text.
- **Comparing (LN-233):** text with text compares the characters in use,
  whatever the capacities. A character array compares with an array or
  view of its length only; text with characters compares through a
  window as long as the text (`row__character[first .. first +
  code__text.used() - 1] == code__text`), and another length is L1011.
- **Time depends on the characters in use.** `find`, `==`, a hole and a
  copy touch the used part only; the worst case is the capacity, so a
  timing bound (WCET) stays what it was, and the average gets better.
- **Nullable text (LN-205):** text is one value, so it may be nullable
  as a whole (`label__text_n[16__count_i]`), handled with `on` or a guard (R82).
  An array or a collection is never null as a whole: `_n` on one marks
  its elements (`codes__character_n[16__count_i]` is 16 nullable characters).
- Text and character literals have ten escapes, each one character:
  `\\`, `\"`, `\n` (10), `\t` (9), `\r` (13, so a CRLF line break can
  be named: `symbol__character == "\r"`), and the control characters
  `\a` (alert, 7), `\b` (backspace, 8), `\e` (escape, 27), `\f` (form
  feed, 12), and `\v` (vertical tab, 11) (LN-211); any other is L0103.
  C names the first nine; `\e` is a GCC and Clang extension that Bash,
  GNU `echo -e`, Perl, and Ruby share, and Lane keeps it because 27
  begins every terminal control sequence and has no other name. There
  is no `\xHH`: Rust and Python write every byte that way, which gives a
  second spelling for every character (`\x41` for `A`, `\x0a` for `\n`);
  text is 7-bit ASCII, the control codes that remain are rare, and
  `character_from_code(...)` with a named constant writes them.
- A 1-character literal (`"("`) is a character; stored in text, or
  passed to a `name__text[]` or `name__character[]` parameter
  (`count_of__count_i(line__text, "Y")`), it is a text (or an array) of
  one. So is any other character value, such as `line__text[first +
  3]`. UTF-8 is handled as byte arrays.
- A named text type (`type wire_name is text[2];`, R95, section 4.3)
  fixes a text's capacity once, in the recipe, for keys, fields, and
  arrays of texts. Keys and set items are no longer padded: `"a"` and
  `"a "` are different keys (10.5).
- **How it is built.** In the VM, text is the array of its characters in
  use beside its capacity, so every read sees the used part. Natively,
  text is kept as its length (8 bytes, the widths following from ranges,
  R86, come later), then its characters, the rest of its capacity 0; it
  is read as an array whose length is the stored one, and written by one
  routine that checks the capacity, copies the characters, clears what
  the old text had past the new length, and writes the length. A text
  parameter takes its characters' address, their count, and its
  capacity; a text result's characters go to the caller's storage, of
  the largest `return`'s capacity, and their count comes back in rax. The
  range checker knows a text's length only as at most its capacity,
  since every store changes it, so a position in text is always checked.
- **Text over several lines (LN-343, implemented in stage 0 and
  natively).** Adjacent text literals are joined when compiling, as in
  C, so a long text is written one part per line, in the layout of a
  continued line (R117):
  ```
  constant EXAMPLE__TEXT :=
          "value 5 goes to bot 2\n"
          "bot 2 gives low to bot 1 and high to bot 0\n";
  ```
  The parser joins the parts into one literal, so everything after it
  (sizes, R109; holes; constants) sees one text. Each part is lexed on
  its own: a hole is inside one part, and holes work in every part
  (`"{a__count_i} and\n" "{b__count_i}\n"`). Two literals on one line
  are L0117: that is one literal, so each text keeps one spelling.
  There is no other way to continue a literal: no `\` at a line's end
  and no raw multi-line form. Compared: C and C++ join adjacent
  literals the same way (anywhere, on one line too); Python joins them
  as well and also has `"""..."""`; Rust continues a literal with `\`
  at a line's end, which drops the next line's indentation, or joins
  with `concat!`; Java has `"""` text blocks; Ada joins with `&`. Lane
  takes C's form and refuses its one-line use. The Advent of Code
  examples moved from 500-character lines and `with_line__text` chains
  (2015 days 13 to 16, now gone from `common::parsing`) to such
  constants (20 examples).
- **Holes (LN-253, implemented in stage 0 and natively):** any text
  literal may hold holes, a name in braces whose value is shown there:
  `write_output("Flew {distance__kilometres_i} km\n");`.
  - A hole holds a name (a variable, constant, or parameter), a field
    (`{car.speed__count_i}`), an element (`{grid__character[k]}`), or a
    call (`{total__count_i(xs__count_i)}`), and any of these of one
    another (`{spot__spot(k).x__count_i}`, LN-1240). Inside its brackets
    an index or an argument is any expression (`{xs__count_i[first +
    k__count_i]}`), but no operator stands outside them and no text
    literal inside the braces (L0115): a value that needs an operator is
    a constant first. A call in a hole is a function's, so no effect
    hides in a literal (L0630 for a procedure). Every whole number
    written goes through a hole (LN-292, L0250).
  - With no format, a hole shows a whole number (`_i`, any unit) in
    decimal, with `-` only if it is negative and no grouping; a
    character as it is; text as its characters in use, trailing spaces
    too; and a character array as all of its characters (which is how
    one becomes text, LN-234). A fixed-point value (`_q`) shows its exact
    decimal at its delta (`12.50` at 0.01, 5.1), which has only the
    places the delta needs. These are the only defaults (LN-253). A
    float (`_f`) has none (LN-960): it names a format, in a hole or
    written whole by `write_output`, or the program is L0860. Its exact
    value can run to 1074 places (`0.1f` is 0.1000000000000000055...,
    55 digits), and any shorter text is rounded, so the program says how,
    with `places` and `rounding` (`{x__metres_f:two_places}`, from
    `format two_places {` with `places: 2,` and `rounding: nearest_even,`);
    a format with no `places` shows every digit, when that is wanted.
    Compared: Rust's `{}`, Python's `repr`, Java's `Double.toString` and
    JavaScript show the shortest text that reads back as the same float
    (`0.1`, but `0.30000000000000004` for `0.1 + 0.2`), and C's `%f` six
    places, rounded; each is a hidden rounding rule a reader must know.
    Lane makes the rule visible at the hole. An `_r` number shows as
    `numerator/denominator`, exact (5.1). A byte, a
    bit pattern, a flag, a choice, and a record have none either, and
    are L0860. Flags and choices could have had a default
    (`true`, the member's name), but a flag's `true` rarely says what it
    means to a reader of the output, and a choice member's name is a source
    identifier (`NORTH__HEADING`), so both wait for a format the program
    names, as bytes do (LN-962). An array, a collection, or an outcome
    has no plain form at all: write its items, or `on` its members.
  - **Named formats (LN-237, LN-484, implemented in stage 0 and
    natively).** A hole may name a format after a colon,
    `{total__cents_i:money}`. Formats are declared in the bakery (13.2),
    and a file's holes find them in the bakery of its own project: the
    root's for the program and its `local` packages, a dependency's own
    for that dependency's packages, so a library's output doesn't change
    with whoever builds it, and an importer can't name a dependency's
    formats (LN-526; a name no bakery format has is L0340). The format
    is checked at each hole against its value's kind (L0341): a whole
    number takes every key, but `places` and `rounding` only with a
    `unit` that converts it; a float every key but a `base` other than
    10, and no `unit` yet (L0343, LN-963); a character or text only
    `width` and `align`. Digits are never cut without a named rounding
    (R25): a float with `places` and no `rounding`, or a conversion that
    can need more places than the format has, is L0342. A conversion is
    the one R25 gives the value stored in that unit, `(value * num +
    add) / den`, checked as units are (L0343: a unit no recipe declares,
    another dimension, a reading against a difference).
  - **How a value is shown, the same everywhere.** First its exact
    digits, as text: `-` if it is negative, then its digits in its
    base, and for a float or a converted whole number `.` and the digits
    after it. A float's are its exact binary64 value (every one of up to
    1074 places); a converted number's are the 128-bit quotient's, then
    `places + 1` digits and a final `1` if anything is left over (a
    sticky digit, which keeps exactly half apart from more than half).
    Then the layout: round the decimal digits to `places` by the named
    method (the digit after the last kept one, and whether any later one
    isn't 0, decide it), fill with zeros to `digits`, group by R105,
    sign, and pad to `width`. So `nearest_even` gives 0.12 for 0.125 and
    2.67 for `2.675f`, whose exact value is just below the half. A value
    that rounds to zero shows no `-` (LN-966). The VM runs
    `formats::show`; native code the same steps in runtime routines of
    its own (`native/format_runtime.rs`, emitted only when a program
    uses a format), with no floating-point instruction and no library.
    Compared: C's `printf("%.2f")` and Python's `format(x, ".2f")`
    round correctly to nearest with ties to even and name no other
    method, and depend on the C library (glibc's is exact; older
    Microsoft ones were not); Rust's `{:.2}` is exact, ties to even;
    Java's `DecimalFormat` names its `RoundingMode` (`HALF_EVEN` by
    default) in a pattern, `#,##0.00`, and follows the locale; Ada's
    `Put (X, Fore => 5, Aft => 2, Exp => 0)` names the widths, and
    Ada's `'Image` has none. Lane names the rounding and the layout in
    one place, by key, and never reads a locale.
  - A nullable whole number, fixed-point value, or character in a hole
    with no format shows `null` when it is null (LN-1531, LN-1543), on
    every engine, so a value can be looked at while debugging with no
    check; the literal's length counts the 4 characters. Any other
    nullable value, and one with a format, is shown only where it is
    known present (R82, L0815).
  - `{{` and `}}` write a brace. A literal with holes is never a
    character, even with one hole.
  - **Its length is known when compiling.** Written by `write_output` or
    `write_error`, it is written part by part and needs none. Used as a
    value (stored, passed, compared), it is text of its longest length:
    its characters, each whole number's longest decimal form from its
    range or constant value (20, the widest 64-bit number, with no
    range; 20 more for a 128-bit number, LN-1403), 1 for a character, each text's capacity, and a formatted
    hole's longest layout (its width, if wider: a float's 309 whole
    digits, a converted number's range converted, or 39 digits with no
    range, LN-964): its capacity, holding as many characters as the
    values take (LN-195). With `distance__kilometres_i
    range 0 .. 40_000`,
    `constant LINE__TEXT := "Flew {distance__kilometres_i} km";` is text
    of 13 (R109). Stored where its longest text doesn't fit, or with a
    hole whose length is known only when the program runs (a `name[]`
    parameter), it is L0861. Stored in text of a smaller capacity, it is
    checked when the program runs (LN-232): `line__text :=
    "{line__text}{word__text} ";` builds a line.
  - Compared: Swift's `"\(x)"` and Kotlin's `"$x"` and `"${x + 1}"` mark
    holes inside every literal and take any expression; Python's
    `f"{x}"` takes any expression, but only in an `f` literal; Rust's
    `format!("{x}")` takes only a plain name (not even a field), only in
    the formatting macros. Lane takes the braces and the `{{` escape of
    Rust, Python, and C#, holes in every literal as Swift and Kotlin do,
    and Rust's rule that a hole names a value, widened to what names a
    value without an operator: a field, an element, or a function's
    result (LN-1240), as C#'s interpolation `$"{xs[k]}"` takes them.

### 10.4 Views (R84, implemented in stage 0 and natively)

`line__text[first + DATE__COUNT_I .. first + DATE__COUNT_I + DATE_LENGTH__COUNT_I - 1__count_i]` is a
window of `DATE_LENGTH__COUNT_I` elements starting `DATE__COUNT_I`
after the first position; `line__text[first + DATE__COUNT_I .. last]`
runs to the end (R108 names both numbers). Both ends are positions,
written from an anchor (R99), and both are in the view, as in Ada's
slices (`S (7 .. 13)`) and unlike Rust's `s[6..13]`, which leaves its
end out (LN-010). A view of one element ends where it starts, and an
empty view one before (`[first + i .. first + i - 1__count_i]`); an end
further back, known when compiling, is L0232. The compiler works out
the length, `end - start + 1`, term by term, so what both ends repeat
cancels and `[first + i .. first + i + n - 1__count_i]` has the length `n`
itself. The form before LN-010, `[first + 6__count_i for 7__count_i]` and `[first + 6
for all]`, is L0231, whose help gives the end to write.

**Every array has views (LN-250).** Each dimension a view fixes or
narrows is named (R56, 10.1), in any order: a position drops the
dimension, a range `start .. end` (`.. last` to the end) keeps it, and
a dimension the view doesn't name is kept whole (LN-2600). For
`grid__count_i[y: 4__count_i][x: 6__count_i]` and
`cube__count_i[z: 2__count_i][y: 3__count_i][x: 4__count_i]`:
```
grid__count_i[y: first + i]                                          a row
grid__count_i[y: first + 1][x: first .. first + 2]                   3 elements of a row
grid__count_i[y: first + 2 .. first + 4]                             3 whole rows
grid__count_i[y: first + 2 .. first + 4][x: first + 4 .. first + 8]  a block of 3 rows of 5
grid__count_i[x: first + j]                                          a column
cube__count_i[x: first + 2][z: first + 1]                            a column of one layer
```
There is one way to write each, up to the order of its brackets: `all`
is not written in an index, so `[y: all]` and `[y: first .. last]` are
refused with a help that drops the bracket (L0823), and naming no
dimension but whole ones is the array itself (L0823). On a
one-dimensional array the bracket holds the range alone,
`line__text[first + 6__count_i .. first + 12__count_i]`, and `[all]` is
refused the same way. A dimension the array lacks is L0634; a range of a
dimension indexed by a choice is L0828 (an index by member is
allowed). `last` in a part is that dimension's last position.
Compared: NumPy (`a[2:5, 4:9]`, `a[:, 2]`), Fortran array sections
(`a(3:5, 5:9)`, `a(:, 3)`), Julia, and Rust's ndarray (`s![2..5, 4..9]`,
`s![.., 2]`) all drop a dimension for an index and keep it for a range,
as Lane does, and each writes a whole dimension before another by
position with a short mark (`:`, `..`); xarray (`da.isel(x=2)`) names
the dimensions it fixes and keeps the rest whole, as Lane does with no
mark at all; MATLAB keeps every dimension (`A(:, 3)` is a 4 by 1
matrix), and Ada slices only one-dimensional arrays, so a column needs a
loop. Lane names each dimension in its own bracket, as it indexes, and keeps
Fortran's model of a section, a pointer with a length and a step per
dimension, rather than NumPy's views that outlive the expression.

- **Read where it is written:** as an argument (a parameter with as many
  dimensions with the same names, `block__count_i[y:][x:]` for a block, `name[]` for a column, a
  text method, `write_output`), as the array of a for-each, on the right of `:=`
  to copy into an array of its shape (a view of text is text, as long
  as the view, LN-195), and in `==` / `!=` (equal lengths; text with
  text compares its characters, LN-233), as an operand of an array
  operation or a
  reduction (10.7). Another number of dimensions is L0823 (L0411
  for an argument). It can't be stored in a variable, a field, or a
  module-level constant, returned, or made from a single value (L0823).
- **A constant in a block may hold a view (LN-1103, LN-460):**
  `constant LINE__TEXT := input__text[first + span.start__count_i ..
  first + span.start__count_i + span.length__count_i - 1];` names the
  view for the rest of its block, so a view used twice is written once.
  It has the view's shape: a dimension per range,
  each of the view's length, known when compiling when the bracket's
  length is a constant, otherwise when the program runs, as a `name[]`
  parameter's is; it is read as any read-only array is (indexed,
  `.capacity()`, `.used()`, viewed again, passed, looped over; a held
  view of text is text as long as the view, LN-195). Its brackets
  are worked out and checked once, at the declaration. Its value is a
  snapshot, as every constant's is: the view as it was when the constant
  was declared, whatever the block writes to the array afterwards. When
  the compiler sees that nothing writes the array while the constant is
  in scope (the rest of the block: no assignment to the variable, and,
  for a module-level variable, no call of a procedure; a parameter, a
  constant, a for-each item, or a call's result is never written), it
  reads the array in place and copies nothing, which no program can
  tell apart from a copy. Otherwise the view is copied once, at the
  declaration, into storage as large as the array it views (the
  capacity, since the length is known only when the program runs), so
  stack and timing analyses count it: the native frame holds it, and
  `lane timing` costs the declaration once per element of that
  capacity. `lane ir` says which: `declare_view L3 in place` or
  `declare_view L3 copied (20 elements)`. At module level a view isn't
  held (L0852 says so). Compared: Ada's `Line : String renames Input (A
  .. B);` names a slice read in place, but follows later writes to
  `Input`, as Rust's borrowed `&input[a..b]` would if the borrow checker
  allowed a write meanwhile (it doesn't); C keeps a pointer and a
  length. Lane keeps a constant's meaning (its value never changes) and
  leaves the copy out only where it can't be seen, as a for-each's
  snapshot is.
- **For-each goes row by row:** a for-each over a view visits its first
  dimension in order, as over an array; each item of a block is a row of
  the block (a view of one fewer dimension), so two nested for-eaches
  visit every element, row after row.
- **A view of a variable is a place:** `grid__count_i[y: first + 2 for
  3][x: first + 4 for 5] := { all := 0 };` writes the array's elements in place,
  with the forms of R113: `{ all := v }`, an array or view of the view's
  shape (another length is L1011, a view of text too), or a list when every
  length is a constant (checked as a declaration's list, L0601; otherwise
  L0823). The value is evaluated first, then the view (its brackets
  checked), then the store; a value read from the same array is copied
  apart first, so overlapping views assign as if the value were a copy.
  A view of a parameter or a constant is read-only (L0606), as they are,
  and a view of a call's result is no place (L0823). Writing is allowed
  because the view is a place, not a value: it never outlives the
  statement, so it can't alias anything, exactly as a row `grid[y: first +
  i] := ...;` is; without it, filling a rectangle needs two
  nested loops whose bounds are written by hand, which is what views are
  for (2016 day 8's `rect` is one statement).
- A view of an array of nullable values holds nullable values and is
  read as the array is, by `for` or as an argument to a parameter whose
  elements are nullable (the array itself is never null, as in Swift or
  Kotlin, where a slice of `[Int?]` is `[Int?]`); a nullable text's view
  needs the text checked first.
- **Units and ranges:** a view holds its array's elements, with their
  unit (a column of `grid__metres_i` is metres, L0713 where seconds are
  wanted) and their range (a block of a `range 0 .. 100__count_i` array copied
  whole into a `range 0 .. 5__count_i` one is L0725). Its starts, lengths, and
  indices are counts (L0714).
- **Bounds are checked when the view is made,** bracket by bracket: a
  range's `0 <= start <= n` and `start + length <= n`, an index's `0 <=
  index < n`, otherwise L1001 with the VM's message. A bracket the
  intervals put wholly outside a dimension of known size (a constant
  start past a declared array, a constant length too long for it, a
  length always below 0) would always stop, so it is a check error,
  L0726, as L0724 is for a store (LN-431). Natively, a check
  that a constant proves (a constant start, length, or index in a
  declared array) or that the ranges prove (`lane ranges`: every start
  and length the intervals allow fits the dimension) is left out (R100),
  and `lane build --listing` lists each one kept or left out, with the
  reason. 2015 day 18's 3 by 3 neighbourhoods keep none.
- **An empty view keeps its shape.** A view of no rows still has its
  later dimensions: passed as `grid__count_i[row:][col:]`, its
  `grid__count_i.col.capacity()` is the array's column count, and a column
  of it is empty, not a stop (LN-433). A dimension's length, and `last`
  in a later dimension, are read from the array's sizes, never from a
  row the earlier positions pick, so they are known before any index
  is checked: `g__count_i[row: first + at__count_i][col: last] := v;`
  computes `v` first and checks the bracket as a whole, as with `first`
  (LN-430). Storing a fill into an empty view stores nothing (LN-410).
  Every engine agrees: natively the sizes are held apart from the
  elements, and the VM's empty view of rows keeps the shape of one.
- **Representation:** natively, a view is a pointer, a length per
  dimension, and a step in bytes per dimension, read and written in
  place: nothing is copied to make, pass, or loop over it. A view whose
  only range is its first bracket, of an array laid out row after row,
  is laid out row after row too and keeps the fast paths for whole
  arrays. A parameter that may be passed a block or a column (found by
  following the calls before compiling, since each function is compiled
  once for every caller, R75) takes a step per dimension after its
  lengths; every other parameter keeps the natural layout, so its calls
  and its code are as before. Text is never a column: a column of a
  character array is a character array, and text helpers take text
  (LN-195). In the VM, which keeps an array as rows, a
  view of one dimension is a pointer and a length into its array's
  items; a view of more holds a window of each row it takes, and a
  column holds the element of each row (LN-272), so no row is copied
  and making a column costs its length. An array reached
  through a variable (a name, a row `grid[first + 1__count_i]`, a field, or an
  element of an array field) is viewed in place; a view of a call's
  result views that result. A view stored with `:=` (into an array, a
  field, or a collection) copies only its window. The text helpers
  (10.6) read a view only as far as they need: `find` and `starts_with`
  from its start up to the match.


### 10.5 Collections (R83, R88, R89, R92, R95, implemented in stage 0 and natively)

Collections are ordinary variables. The kind is the last word of the
name, the capacity is in brackets, and they start empty with `{}` (a
queue or set may list its starting items, one per line):
```
variable todo__point_queue[256] := {};
variable seen__point_set[4096] := {};
variable signals__wire_name_to_count_i_map[1024] := {};
```
- **Item types.** The unit before the kind is the item type (`point`, a
  record; `count_i`; `character`; a named text type). A map's key type
  comes before `_to_` and its value type after it; the key is everything
  before the first `_to_`. Items can't be nullable, plain `text`, or
  collections. Set items and map keys must be exact: no `_r` or `_f` (L0821). A
  `_q` is exact, but a collection of `_q` is not built yet (L0310).
- **Declarations** (L0820): exactly one capacity, a positive constant
  (all memory is static); `{}`, the listed items (not for a map), or
  another collection of the same kind (copied; the new one keeps its own
  capacity). A collection is one value: a parameter takes no brackets,
  since the capacity travels with it. An outcome's payload may be a collection, with its capacity (LN-1105, 7.4); otherwise collections can't be record fields
  or array elements yet.
- **Emptying (R121, LN-222).** `q := {};` empties a queue, set, or map,
  which keeps its capacity; it is the one way to, and the one form in
  braces a collection takes after its declaration (a fill or a list of
  items is L0616: add items with the methods). Compared: Rust's
  `v.clear()`, Ada's `Clear (Container)`, and C++'s `c.clear()` are
  methods that change their receiver, which Lane's methods never do
  (R92), and Python's `q = deque()` builds a new one of no capacity;
  Lane's `{}` is the declaration's own form, as `grid := { all := 0 };`
  refills an array (R113).
- **Order (R88).** Sets and maps are always sorted by key: numbers
  numerically, characters and text by ASCII, records field by field in
  declaration order (never memory layout; a null field comes first),
  choices by member order, flags false first, bit patterns by value.
- **A set's own order (R103, L0833).** A set may choose its order after
  its name and capacity:
  ```
  variable common__letter_count_set[26] order (count__count_i descending, letter__character ascending) := {};
  variable seen__count_i_set[100] range 0 .. 999 order (descending) := {};
  ```
  A set of records names every field exactly once, each with `ascending`
  or `descending` (neither is assumed); the first field decides, then
  the next. A set of single values (numbers, characters, a named text
  type, a choice) gives one direction and no field, `order
  (descending)`, since there is no field to name. Writing the default
  (every field ascending in declaration order, or `order (ascending)`) is
  an error, and so is an `order` on a map or a queue. The order applies
  wherever the set is ordered: `first()`, `last()`, `without_first()`,
  `without_last()`, `contains`, `index_of`, and iteration; a
  set read with `first()` is a priority queue in that order (AoC 2016
  day 4: most common letter first, ties alphabetical). It is part of
  the set's type: a set is assigned, copied, passed, or returned only
  where the same order is expected, so a parameter and a function's
  result write it too: `procedure show(tallies__letter_count_set order
  (count__count_i descending, letter__character ascending))`, `function
  top__letter_count_set(...) order (...)`, and a `.liner` repeats it.

- **Methods (R92, L0822).** No method changes its collection: a change
  is an assignment (R37). `q := q.add(x);` puts an item at the end of a
  queue or in its place in a set; adding an item a set already holds
  changes nothing. `first()` / `last()` give the first or last item, a
  nullable result, null when empty; `q := q.without_first();` / `q :=
  q.without_last();` remove it (an empty collection stays empty). First
  is the oldest and last the newest in a queue; in a set or map, first is
  the smallest key and last the largest. **On a map, `first()` and
  `last()` give the value** (the key of the smallest or largest entry is
  found by iterating). `index_of(x)` on
  a set gives the position in sorted order (`_i_n`), or null.
  `contains(x)` gives a flag: whether a set holds the item, or a map the
  key (fitted to its type as `index_of` fits an item; a queue has none).
  `.used()` is the item count and `.capacity()` the capacity (R58).
- **Maps index like arrays:** `m["ab"] := 5__count_i;` inserts or updates, and
  `v__count_i_n := m["ab"];` gives a nullable value, null if the key is
  missing. A map's value is replaced as a whole (`m[k].field := ...` is
  L0822). Keys and items are fitted to their type's capacity, never
  padded: with `wire_name` keys, `m["a"]` and `m["a "]` are two keys
  (LN-195), and a key longer than the capacity stops (L1011).
- **Removing.** There is no general `remove` yet: `without_first()` and
  `without_last()` remove the first or last entry. `remove(key)` is
  planned for maps and sets.
- **No hidden changes.** Reading and removing are two lines:
  `constant NEXT__POINT_N := todo__point_queue.first();`, then
  `todo__point_queue := todo__point_queue.without_first();`. The statement
  `q.add(x);` is an error with the fix-it `q := q.add(x);` (L0809), and
  the old names (`take_first`, `peek_last`, ...) are errors that name
  their replacement (L0822). The assignment needs a variable the code may
  write (L0606, L0614). `null := q.first();` discards nothing (L0817).
- **In place.** `x := x.add(item);`, `x := x.without_first();`, and `x :=
  x.without_last();`, with the same variable on both sides, change `x` in
  place in the VM and natively: nothing can see `x`
  between the read and the store, so the result is the same as storing
  a changed copy, without the copy. Elsewhere (`variable r[8] :=
  q.add(x);`, `total__count_i(q.without_first())`) the method gives a changed copy
  with the receiver's capacity.
- **Iteration.** `start loop_x for item__point in seen__point_set
  {…}` visits the items in sorted order; a queue gives its items oldest
  first; **a map gives its keys in sorted order** (read the value with
  `m[key]`). The items are copied when the context starts, so changing
  the collection inside doesn't change what is visited.
- **Full collections.** Adding to a full collection, storing a new key
  in a full map, or copying a collection into a smaller one stops with
  L1018, standing in for the proof that it can't happen.
- **Implementation.** A queue is a ring buffer of `capacity` slots. A set
  or map is a sorted array searched by binary search: lookups are
  O(log n). The sorted items start at a moving position, so `first()`,
  `last()`, and removing either end in place are O(1), and a set drains
  as a priority queue in linear time. Inserting is O(n): the
  items on the nearer side of the position move one place. Nothing
  hashes, so behaviour is deterministic and the worst case is
  predictable.

### 10.6 Text helpers (R85 call style, implemented in stage 0 and natively)

Language-provided methods on text, a named text type, a view of one, or
a function's result whose name says it is text (`__text`,
`__character`, or a named text type, as in
`decrypted__room_name(R).starts_with("north")`), besides the pattern
searches of 10.6a:
- `t.starts_with(other)` gives a flag;
- `t.find(other)` gives the first position of `other` in `t` (`_i_n`), or
  null;
- `t.find_last(other)` gives the last position of `other` in `t`
  (`_i_n`), or null: `line__text[first .. first + BRACKET__COUNT_I - 1__count_i].find_last("-")`;
- `t.parse_integer()` reads an optional leading sign (`-` or `+`) and
  digits, stopping at the first other character, and gives a nullable
  whole number (null if there are no digits, or if they don't fit 64
  bits: absence, not a failure, section 8, and the same on every engine
  and natively; Rust's `parse` gives an overflow error and C's `strtoll`
  saturates, but a value that isn't one is absent here as no digits
  are). Combined with views it parses inside a line:
  `line__text[COMMA__INDEX_I + 1__count_i .. last].parse_integer()`.

A position that `find`, `find_last`, or `index_of` (10.5) gives is an
`index` (R99, LN-1013), counted from `first`: the match starts at
`t[position]`, so the text after a comma found at `COMMA__INDEX_I` is
`line__text[COMMA__INDEX_I + 1__count_i .. last]`, and how far the comma is from
the start is `COMMA__INDEX_I - first`, a count. On a view, the position
counts from the view's own start, so it is used in the whole text as a
count after the view's start: `t[first + at__count_i + (FOUND__INDEX_I -
first)]`.

`other` is text or a single character (L0824). Every character in use
is data, trailing spaces too: a pattern's trailing spaces are part of it,
so `find(" a ")` doesn't match `" and"` (LN-128), and `t` is searched
to its last character in use. `character_from_code(n)` is the
inverse of `character_code`; codes outside 0..127 stop with L1019.

There is no `split_words`: its result would need a language-defined
record and a capacity chosen for the caller, and `find` with views
covers the AoC uses in a few lines.

### 10.6a Patterns (regular expressions, LN-476, implemented in stage 0 and natively)

Text helpers search text for a POSIX regular expression:
```
constant NUMBER__TEXT := "[0-9]+";
constant FOUND__PATTERN_MATCH_N := line__text.find_extended(NUMBER__TEXT);
constant KEY__PATTERN_MATCH_N := line__text.find_basic("^\\([a-z]*\\)=");
constant TWICE__BACKTRACKED_MATCH :=
        line__text.find_backtracking_basic("\\(..*\\)\\1", 10_000__count_i);
```
- **The syntax is in the name** (LN-1830): `find_basic` reads POSIX
  basic syntax (BRE: `grep`, `sed`, `expr`), `find_extended` extended
  syntax (ERE: `grep -E`, `awk`). Both work in the C locale over 7-bit
  ASCII: `.`, bracket expressions with ranges, the twelve classes
  (`[[:digit:]]`), `[=c=]` and `[.c.]` of one character, `*`, intervals
  (`\{m,n\}` basic, `{m,n}` extended, at most 255), groups (`\(...\)`
  basic, `(...)` extended), `+`, `?` and `|` in extended syntax, and the
  anchors `^` and `$`. A basic `*` first, after `\(` or after a leading
  `^` is a character, and so is a basic `^` or `$` anywhere but at the
  start or end (of the pattern or of a group); an extended `^` and `$`
  are always anchors, and an unmatched `)` is a character, as POSIX
  says. A newline is a character like any other: `^` and `$` are the
  text's ends, and `.` matches it.
- **What POSIX leaves undefined is refused** (L1220, LN-1833): `a**`,
  a repetition with nothing before it (`*a` in extended syntax), an
  empty alternative (`a|`), `\` before a character it gives no meaning
  (`\w`), and GNU's `\+`, `\?` and `\|` in basic syntax, each with a
  message, rather than given one library's meaning. A pattern holds at
  most 9 groups.
- **The pattern is known when compiling** (L1223): a text literal, or
  the name of a constant whose value is one, in the function or at the
  module's level (followed through other constants). It is checked then:
  its syntax (L1220, with the caret on the character where it stops
  being valid, in the literal as written, or in the constant's value), a
  back-reference where the search never backtracks (L1221), and its size
  (L1222). In a literal `\` is written `\\` and a brace `{{`, so the
  extended `[0-9]{3}` is written `"[0-9]{{3}}"` (LN-1835).
- **A match** (LN-1831) is a `pattern_match` of the language's recipe,
  or null when there is none (absence, as for `find`): `at__index_i`,
  its first position, counted from `first` of the text searched (on a
  view, of the view, as for `find`), `length__count_i`, and
  `groups__pattern_span_n[9]`, each group's `pattern_span` (`at__index_i`
  and `length__count_i`) in the order its opening parenthesis comes, null
  for a group that took no part or that the pattern doesn't have. Group
  `k` is `groups__pattern_span_n[first + k - 1]`.
- **Leftmost-longest** (POSIX): the match that starts first, and of
  those the longest, so `"xab".find_extended("a|ab")` is `ab`, where
  Perl, Rust's `regex`, RE2 and Go's `regexp` by default give `a`. The
  groups (LN-1832) are those of the first path, in priority order, that
  gives that match: an alternative before the ones after it, one more
  repetition before one fewer, and the last iteration's text for a
  repeated group. That is RE2's and Go's longest-match mode; POSIX's own
  rule for groups (each in turn the leftmost-longest) differs on rare
  patterns such as `(a|ab)(bc|c)`. A repetition never takes an
  iteration that matches nothing: `(a*)*` on `b` leaves group 1 null.
- **It never backtracks** (owner, LN-476): `find_basic` and
  `find_extended` compile the pattern, when compiling, to a Thompson
  automaton of at most 4096 instructions (an interval is written out,
  `(ab){2,3}` as `abab(ab)?`), and run it thread by thread (a Pike
  machine). The time is the text's length times the program's size, so
  `(a*)*b` on 200,000 `a`s takes milliseconds, and the memory is two
  lists of threads as long as the program, each with its 20 captures.
- **A back-reference needs a backtracking search, asked for by name**
  (LN-1834): `t.find_backtracking_basic(PATTERN, BUDGET__COUNT_I)` and
  `t.find_backtracking_extended(...)` (`\1` to `\9`, POSIX's in basic
  syntax and GNU's in extended) try every path from each start in turn,
  keep the longest match from the first start that has one, and stop
  when the budget of steps runs out. The budget is a whole number known
  when compiling, 1 to 1_048_576 (L1224); every instruction run is a
  step, and each stack entry is pushed by a step, so the budget bounds
  the stack too. The result is an outcome of the language's recipe:
  ```
  outcome backtracked_match {
      FOUND__BACKTRACKED_MATCH gives found__pattern_match,
      NOT_FOUND__BACKTRACKED_MATCH,
      BUDGET_SPENT__BACKTRACKED_MATCH,
  }
  ```
  handled with `on` like any outcome (R38): running out of budget is
  the program's to handle, never a stop. A back-reference to a group
  that took no part matches nothing.
- **How it is built.** `regex/` parses the pattern with a frame per
  open group (no recursion), works out the program's size before
  building it (`((a{255}){255}){255}` is refused, L1222, before any
  memory is taken), and compiles it. The VM runs
  `regex::Program::search` and `search_backtracking`. Natively, the
  program is compiled when compiling and kept in read-only data at each
  call, 32 bytes an instruction, and two runtime routines
  (`native/regex_runtime.rs`, emitted only when a program uses a
  pattern) follow the same steps as the VM's, so the two agree on every
  match, every group, and the step at which a budget runs out. Their
  memory is static (R5): the Pike machine's threads, marks and stack are
  sized by the largest program the code uses, and the backtracking stack
  by the largest budget allowed, 16 bytes a step. `lane timing` (12.3)
  counts a search as its program's size twice for each place in the
  text and its end (each thread is added once and run once), with the
  text as long as its declared size, and a backtracking search as its
  budget of steps.
- **Compared.** RE2, Rust's `regex` and Go's `regexp` never backtrack
  and refuse back-references; they read a Perl-like syntax and find the
  leftmost-first match unless asked for the longest (RE2's
  `longest_match`, Go's `Longest()`, whose groups Lane's follow). GNU's
  regex reads POSIX syntax with its own extensions, finds the
  leftmost-longest match, and backtracks without limit for a
  back-reference. PCRE limits backtracking with a match limit set apart
  from the call. GNAT's `GNAT.Regpat` reads Perl's syntax and
  backtracks, into a program size the caller declares; SPARK code keeps
  to hand-written scanners. Lane takes POSIX's syntax and semantics and
  RE2's automaton, and asks for backtracking by name, with its budget at
  the call.
- **Whether it matches** (LN-1837): `t.matches_basic(P)` and
  `t.matches_extended(P)` give a flag, checked as `find_basic` is. The
  search stops at the first match it finds, without working out the
  longest one or its groups, as `grep` without `-o` needs.
- **A pattern known only when running** (LN-1836), as `grep` and
  `expr :` take theirs from the command line, is compiled by a call that
  can fail:
  ```
  constant RESULT__PATTERN_RESULT := compile_extended(argument(1));
  start context_compiled on RESULT__PATTERN_RESULT {
      COMPILED__PATTERN_RESULT {
          constant P__COMPILED_PATTERN := RESULT__PATTERN_RESULT.compiled__compiled_pattern;
          constant FOUND__PATTERN_MATCH_N := line__text.find_compiled(P__COMPILED_PATTERN);
          ...
      }
      MALFORMED__PATTERN_RESULT {
          // RESULT__PATTERN_RESULT.error__pattern_error, .error_at__index_i
          ...
      }
  } end context_compiled;
  ```
  The four compilers are `compile_basic`, `compile_extended`,
  `compile_backtracking_basic` and `compile_backtracking_extended`
  (LN-2070); they take text or bytes (`argument(k)` is bytes, LN-2071). The first two refuse a
  back-reference (`BACK_REFERENCE__PATTERN_ERROR`), as `find_basic`
  does (L1221); the backtracking two accept it and set the record's
  `back_references__flag`. A malformed pattern gives a member of the
  language's `pattern_error` choice (`BAD_REPETITION`, `BAD_ESCAPE`,
  `TRAILING_BACKSLASH`, `BAD_BACK_REFERENCE`, `UNCLOSED_BRACKET`,
  `UNCLOSED_GROUP`, `UNOPENED_GROUP`, `UNMATCHED_BRACE`, `BAD_INTERVAL`,
  `BAD_RANGE`, `BAD_CLASS`, `BAD_COLLATING`, `EMPTY_ALTERNATIVE`,
  `NOT_ASCII`, `TOO_MANY_GROUPS`, `BACK_REFERENCE`, `TOO_LARGE`, each
  ending `__PATTERN_ERROR`, LN-2073) and the position, counted from `first`, of
  the character where it stops being valid, the same as the caret of
  L1220 for the same pattern written as a literal. A pattern is refused
  for the same reasons, at the same place, whether compiled when
  compiling or when running.
- **The compiled pattern** is a `compiled_pattern` record of the
  language's recipe: `groups__count_i` (0 to 9),
  `back_references__flag`, and `program__byte[131_104]`, the program as
  the searches read it, in the capacity the language fixes: 4096
  instructions of 32 bytes after a 32-byte header, the same limit as a
  pattern known when compiling, so memory stays static (R5), 128 KiB a
  record (LN-2074). The program is exactly the one the compile-time compiler
  makes for the same pattern. A program can only come from a compiler: a
  `compiled_pattern { ... }` literal, or an assignment into one of its
  fields, is refused (L1226, LN-2072); copying a whole record is fine.
- **Its searches** are `t.find_compiled(p)` (a `pattern_match_n`, as
  `find_basic` gives), `t.matches_compiled(p)` (a flag) and
  `t.find_backtracking_compiled(p, BUDGET__COUNT_I)` (a
  `backtracked_match`, the budget as for `find_backtracking_basic`).
  `t` is text, a character or bytes, so `grep` can search a line of any
  bytes: a byte from 128 up matches `.` and a negated bracket
  expression (`[^a]`), as in GNU's C locale, never a character or a
  bracket expression that lists characters (LN-2076). The instruction
  of a bracket expression says so in its operand, so the VM and native
  code agree. `p` is a present `compiled_pattern`
  (L1227). `find_compiled` and `matches_compiled` never backtrack: on a
  program holding a back-reference they stop (L1061, LN-2075), so a program that
  may compile one checks `back_references__flag` and searches with
  `find_backtracking_compiled`. The time is that of a pattern known when
  compiling of the largest size, 4096 instructions, which `lane timing`
  counts.
- **Searching on from a position** (LN-1838, LN-2085):
  `t.find_compiled_from(p, AT__INDEX_I)` and
  `t.find_backtracking_compiled_from(p, BUDGET__COUNT_I, AT__INDEX_I)`
  give the first match that starts at `AT` or after. Positions stay
  `t`'s own, so `^` matches only at `first` and `$` only past `last`,
  as POSIX's `REG_NOTBOL` does from a later start, and the match's
  `at__index_i` is a position in `t`. `AT` runs from `first` to one
  past `last`, where only an empty match can be found; any other start
  stops the program (L1062). This is Rust's `Regex::find_at` and RE2's
  start position, where look-around sees the whole text; GNU's
  `re_search` takes a start in the same way. A view
  (`t[first + k .. last]`) is not the same: its first byte is its own
  start, so `^` matches there. The rule after a match is the caller's
  (LN-2086): search on from its end, and from one past it after an
  empty match, as GNU's `grep -o` does; `sed`'s `s///g` also skips an
  empty match right after the match before it. The searches start at
  the given position on the VM and in native code (the routines take
  it in a register).
- **Searching within a span** (LN-2084, LN-2085):
  `t.find_compiled_within(p, AT__INDEX_I, END__INDEX_I)` and
  `t.find_backtracking_compiled_within(p, BUDGET__COUNT_I, AT__INDEX_I,
  END__INDEX_I)` give the first match that starts at `AT` or after and
  ends at `END` or before. `$` still matches only past `last`, so at a
  cut before `t`'s end it doesn't, as POSIX's `REG_NOTEOL`; `^` keeps
  its rule from a later start. `END` runs from `AT` to one past `last`;
  any other end stops the program (L1063). This is Rust's
  `Input::range` and RE2's `Match` with a start and an end, where the
  anchors see the whole text; GNU's `grep -w` gets the same from a cut
  and `not_eol`. `grep -w` uses it to try a shorter match at the same
  start without `$` matching at the cut. The routines take the cut as
  the length and the text's whole length as where `$` matches.
- **Ignoring case** (LN-1838, LN-2087): `compile_basic_ignoring_case(p)`,
  `compile_extended_ignoring_case(p)`,
  `compile_backtracking_basic_ignoring_case(p)` and
  `compile_backtracking_extended_ignoring_case(p)` compile as the four
  others do, then fold the program, as POSIX's `REG_ICASE` does in the C
  locale: a letter becomes a set of both its cases, a bracket expression
  takes the other case of each letter it holds, a negated one keeps a
  letter out unless it named both cases (`[^a]` matches neither `a` nor
  `A`, as GNU's), and a back-reference's instruction says to compare in
  either case, so `\(a\)\1` matches `aA`. The compile-time compiler
  folds the same way (`Program::folded`), and a test holds the two to the
  same bytes. RE2 and Rust's `regex` take `(?i)` or a builder's
  `case_insensitive`, Go's `regexp` `(?i)`, GNU's `regcomp` the
  `REG_ICASE` flag; Lane has no flags inside a pattern (POSIX syntax has
  none), so the case is the compiler's name.
- **How the run-time compiler is built.** It is Lane code
  (`regex/compiler.lane`), compiled by stage 0 into a program that calls
  one of the compilers, so it runs the same on the VM and natively and
  is checked as any Lane code is (LN-980). It reads the pattern once, a
  frame per open group, with no tree and no recursion, keeping each jump
  relative to its own instruction so a repeated part is copied by
  copying bytes; positions past the capacity are counted but not
  written, so a pattern is refused as too large exactly when the
  compile-time compiler refuses it. A test compiles some 1,500 random
  patterns both ways and compares the bytes. The VM checks a program's
  bytes again before running it (L1060 if they were changed); natively
  the search reads the record's bytes where they are.
- **Compared, when running.** RE2, Rust's `regex` and Go's `regexp`
  compile at run time too, give an error value (`Regexp::new` returns a
  `Result`, Go's `Compile` an `error`) and size the program on the heap,
  with a size limit (RE2's `max_mem`, Rust's `size_limit`); GNU's
  `regcomp` mallocs the program and gives a `REG_` code, which
  `regerror` names. Lane's compilers give an outcome as Rust and Go do,
  with a position as Rust's syntax errors carry (a span), and fix the
  capacity as RE2's limit does, but in static memory.
- **Not built yet:** what `grep`, `sed`, `csplit` and `nl -b p` need
  besides (LN-1838).

---

### 10.7 Array operations (LN-590 to LN-599, implemented in stage 0 and natively)

The operators work on whole arrays and views, one element at a time, so
a loop that does the same to every element is one statement (the design
and its comparisons are in
[the proposal](proposals/array-operations.md)):

```
c__count_i := a__count_i + b__count_i;
hot__flag := temperature__count_i > LIMIT__COUNT_I;
lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + WIDTH__COUNT_I - 1] := not lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + WIDTH__COUNT_I - 1];
constant LIT__COUNT_I := lit__flag.count_of(true);
limited__volts_i := readings__volts_i.each(clamped__volts_i, LIMIT__VOLTS_I);
```

- **The operators (LN-590).** `+ - * /` (with its rounding, R104), `rem`,
  `mod`, the wrapping and bit operators, `and`, `or`, `xor`, `not`,
  unary `-`, and `< <= > >=` work element by element; R14 is unchanged
  (`a + (b * c)`). `==` and `!=` keep their meaning on two arrays: one
  flag for the whole (R19, LN-680), as Ada's `=` and Julia's `==` do,
  where Fortran and NumPy compare element by element; equal elements are
  counted or tested with the reductions. Elements are numbers, flags, or
  bit patterns, present (L0921); text is read and compared whole
  (LN-684). Element types meet the scalar rules (L0834).
- **One shape (LN-591).** The arrays of an operation have the same
  dimension names in the same order (R56, L0637) and the same length in
  each: lengths known when compiling are compared then (L0922), others
  just before the pass (L1011). One single value may stand beside an
  array and stands for every element; nothing else spreads, as in
  Fortran and unlike NumPy.
- **Where it stands.** An operation is never a value by itself: it is
  the right side of `:=` to an array, a row, a field, or a view, a local
  declaration's value, an operand of another, or a reduction's array
  (L0920). Not an argument, a result, a condition, or a package
  constant's value (LN-685); store it first. A single value in it is read
  once, before the pass (LN-689), as Fortran reads its right side first.
- **Overlap (LN-595).** A source that views the target's array at another
  offset is refused (L0923): the result would depend on the order. The
  target itself (`grid := grid + 1__count_i`, read and written in one step), and
  views the constants keep apart, are fine. A single value or a bracket
  that reads the target's elements is refused too (L0924); its lengths
  may be read.
- **Reductions (LN-592, LN-593).** `.sum()`, `.minimum()`, `.maximum()`
  of whole numbers; `.count_of(v)`, `.all_of(v)`, `.any_of(v)` of any
  elements that compare (L0925). They take an array, a row, a field, a
  view, or an operation, in order, first dimension slowest. The names
  are reserved helpers, as `find` is (K18, L0604). `.minimum()` and
  `.maximum()` are nullable (`_i_n`) unless every length is known above 0
  when compiling; a sum and a count of nothing are 0, `.all_of` of
  nothing is true.
- **`.each(f, extra...)` (LN-599).** A function of the program, named,
  not called, pure (R37): its first parameter takes each element, its
  others the extra arguments, passed unchanged to every call (L0926). It
  gives an array of `f`'s results, `f`'s unit and range, and stands where
  an operation stands. No lambdas; no procedures; no built-ins yet
  (LN-687). Compared: Rust's and Python's `map` take a closure; Julia's
  `f.(x)` fuses; Ada and C write the loop.
- **Renaming in a view (LN-596).** `other__count_i[row is x][col is y]`,
  or `[row: first][col is y]`: the dimension is kept whole under its new
  name, the array's own name first as in a call (LN-475, LN-681), its
  brackets in any order (LN-2600) and the view in the array's order; a
  transpose is an argument's alone (L0639). A
  dimension a range keeps can't be renamed yet (LN-682).
- **Units (R96) and ranges (R98).** Each element has the unit rules of
  the scalar operation: a sum of readings is refused (L0716), a
  minimum of readings is a reading, a count is a `count`. Each element's
  range is worked out from the operands' (`0 to 10` plus 1 is `1 to
  11`), and stored into a narrower range keeps a check per element
  (L1020), or is L0724 when always outside. A sum of `n` elements in `lo
  to hi` is `n * lo to n * hi`, a count `0 to n`, a minimum the
  element's range; `n` comes from declared sizes and the lengths callers
  pass (LN-686).
- **How it runs.** After every check, `arrays::lower` turns each
  operation into the loop it stands for, before the IR, so the VM and
  native code run the same loops (13.11). An assignment is one pass over
  the target's elements, each computed and stored in place: no array is
  built for any part of it (R5). A reduction (and an operation inside
  it) becomes a call of a function made for it, whose parameters are the
  arrays and single values it reads; a view is passed in place, as any
  argument. Range checks and conversions on the stored value apply to
  each element. The passes are compiler-inserted code; Taster counts
  them as source statements for now (LN-688).
- **The lints (LN-597, LN-598).** A counted loop (`start c if
  c.restarts() < N`) whose one statement stores elements at the counter
  from elements at the counter is L0927, with the array form in its
  help; a for-each over an array (or nested over its rows) or a counted
  loop that only totals, counts, keeps the largest or smallest, or folds
  flags is L0928. Warnings in every build, never errors, and only for
  loops whose array form gives the same results. Loops counted by a
  variable (`i := i + 1__count_i;`) are not read yet (LN-683). In the Advent of
  Code programs, 2015 day 18 and 2016 day 8 are flagged.

## 11. Concurrency, hardware, and time

### 11.1 Tasks, shared values, and channels (built in stage 0 on the VM)

The owner decided these on 2026-11-26 (LN-500 to LN-512); the design is
in [proposals/concurrency-and-timing.md](proposals/concurrency-and-timing.md).
Stage 0 builds the bakery's tasks and connections, the checks of
section 6 of the proposal, the built-ins, and runs on the VM in logical
time (`tasks.rs`, `tasks/wiring.rs`, `tasks/run.rs`). What is left is
listed at the end.

- **Static tasking**, like Ada's Ravenscar profile: tasks, interrupt
  handlers, shared values, and channels are declared in the bakery, in
  key:value blocks (LN-501, LN-507, 13.2), and exist from start-up. The
  `.lane` code has no task syntax. Each block names the program it
  belongs to (`program: idle_speed,`), so a project holds several
  programs with tasks, two ECUs' for one vehicle, each with names of its
  own (LN-1261).
- **A task is a step** (LN-500): one procedure that takes the old state
  and gives the new, called once per release. Its other parameters are
  its connections, named as the bakery names them. A task with no state
  has a step with no state parameter and no result.

  ```
  procedure moved__throttle_servo(old__throttle_servo,
          demand__percent_i_shared range 0 .. 100,
          faults__fault_event_channel) {
      constant DEMAND__PERCENT_I := latest(demand__percent_i_shared);
      ...
      send(faults__fault_event_channel, LIMITED__FAULT_EVENT);
      return new__throttle_servo;
  } end moved__throttle_servo;
  ```
- **Shared values and channels, no protected objects** (LN-502). A
  connection's name ends with `_shared` or `_channel`, after what it
  carries (LN-512, as `_queue` ends a collection's). A shared value has
  one writer (`publish(x_shared, v);`) and is read with `latest(x_shared)`;
  a channel has one receiver and any senders (`send(c_channel, item);`,
  `received(c_channel)` gives the oldest item or `null`, or the item is
  the step's parameter when the channel releases the task). A connection
  is not a value: it is a procedure's parameter, used by these built-ins
  and passed on to a procedure whose parameter is the same connection,
  never stored, returned, compared, or given to a function (L0854,
  L0855). A whole number it carries has the range every step declares on
  its parameter; the writer proves each value is in it, readers rely on
  it (LN-1263).
- **Logical execution time** (LN-503): a job reads a shared value as it
  was at its release, and what it publishes is seen at its deadline; at
  one instant, publications come before releases. Channels deliver at
  once. A full channel drops its oldest item, and `c_channel.dropped()`
  counts the drops for its senders and receiver (LN-504); `send` gives
  nothing.
- **Time** (LN-509): each program with tasks names its `clock`,
  a unit the recipes declare (a reading, R101), and `release_time()` and
  `clock_time()` give whole numbers in it, counted from start-up. Every
  time in the bakery is a named number, `every: 10__milliseconds_i,`,
  and converts exactly to the clock (LN-1260, L0314).
- **Priorities** are computed from deadlines, the shorter first, every
  interrupt above every task (LN-506); a deadline is at most its period
  or separation (L0863). Two of one class with one deadline are an error
  (L1270) unless the bakery orders them (LN-1512, LN-2160):
  `above: throttle_actuator,` in `idle_control`'s block puts
  `idle_control` first, and three or more of one deadline are a line,
  each above the next. `above` names a task of the same program, class,
  and deadline, with no loop (L1271).
- **The wiring is checked when compiling** (section 6 of the proposal):
  each step's signature against its block (L0859); each shared value
  with exactly one writer and each channel with exactly one receiver,
  followed through the procedures a step passes a connection to (L0856);
  no connection read and never written, or written and never read
  (L0857); what a connection carries, and every starting value, the same
  everywhere (L0858); and no module-level variable in a program with
  tasks (R53, L0864). A connection the world outside writes (a register,
  or on the VM a test program's scenario) is marked `outside: true`
  (LN-1262).
- **Links between programs** (LN-1360). A `link` block joins a shared
  value or channel of one program with tasks to the one of the same
  name in another, a value one ECU sends another over a bus:

  ```
  link demand {
      from: ecus::brake::demand__percent_i_shared,
      to: ecus::engine::demand__percent_i_shared,
      latency: 2__milliseconds_i,
  }
  ```

  Each end is its program's own `shared` or `channel` block (L1360);
  the two have one name, so they agree in kind and in what they carry,
  and the steps of both declare one range, checked by compiling the
  other program too (L1361, LN-2161). The link is the reading end's one
  writer and the writing end's reader, so neither end is `outside` and
  the writer's L0857 is met; nothing else writes the reading end
  (L1362, L0856). `to: outside,` says the world outside the project
  reads it, a frame to an ECU not written in Lane (LN-2163). A value
  arrives `latency` after the writer's publication becomes visible, or
  after an item is sent; the latency is required, never 0, and converts
  exactly to the clock (L0863, LN-2170). A test program of one end may
  run the other beside it, `with: ecus::brake,` (L1363, LN-2164): both
  then run in one logical time, each on a VM of its own, every value
  crossing its link after its latency. Without `with`, the scenario
  plays the other program and writes the reading end. Not built: the
  frame that carries a link (LN-2162), its losses (LN-2165), and a
  reader told that a value stopped arriving (LN-2167).
- **On the VM, driven by a test program** (LN-1265, section 7.2 of the
  proposal). A program with tasks has no main; a test program drives
  it. The bakery declares it with the program it tests and its
  scenario, `program idle_speed_test {` with `tests: idle_speed,` and
  `main: idled,`, and its file is compiled with the tested program's as
  one program (the smallest of R43's variants: a file added, no body
  replaced). The scenario is a procedure whose parameters are the
  connections it feeds, reads, or watches, named and ranged as the
  steps' are:

  ```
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
  } end idled;
  ```

  It is the world outside: it publishes and sends, at once, only to
  `outside` connections. `run_until(t)` runs every instant before `t`,
  a reading of the clock, and the scenario then acts at `t` before
  anything else does (a `t` before now is L0291). `raise(PART)` raises
  an interrupt and `overrun(PART)` makes a task's next job overrun its
  budget, both naming a member of `task_part`; `watch(c)` writes each
  value a connection takes from then on; `latest(x)` reads a shared
  value now, so a scenario can check results and give a status (R122).
  Only the test program's own file calls these (L0865).
  `lane run idle_speed_test.lane` runs the bakery's scenario, and
  `--main faulted` another. Each job is released at its time and run to
  its end, in priority order at one instant, each in no logical time,
  with logical execution time for shared values. An event task takes one
  item per release, at least its separation apart; an interrupt raised
  early waits for its separation. Results don't depend on how long a job
  took, so a host run is evidence about the target's results whenever
  every deadline is met (LN-1266 for channels). SCADE Test scripts a
  scenario in a notation of its own, Simulink Test in a Test Sequence's
  table of steps with `verify`, and VectorCAST in test-case tables; a
  Lane scenario is Lane, checked against the program's types, units, and
  ranges.
- **The health step** (LN-508, section 4.4 of the proposal): a
  `health` block declares an event task on the runtime's own fault
  channel (LN-1300), told of each fault as a `task_fault`, a record the
  language gives a program with tasks: what went wrong
  (`OVERRUN__TASK_FAULT_KIND`, `DROPPED__TASK_FAULT_KIND`,
  `EARLY__TASK_FAULT_KIND`), its source, and when, in the clock's unit
  (LN-1301). The source is a member of `task_part`, a choice the
  compiler makes from the program's bakery: one member per task,
  interrupt, and health step, by its name (`IDLE_CONTROL__TASK_PART`),
  and per channel, by its name's description (`FAULTS__TASK_PART` for
  `faults__fault_event_channel`). Its members are sorted, so reordering
  the bakery changes nothing, and an `on` over a source names every
  part, like any choice's, so a task added to the bakery is a task the
  health step must handle. Two parts that would be one member are L0290. A job that runs past
  its budget is stopped: its task keeps its old state, which met the
  step's `-- requires`, nothing it published is seen (under logical
  execution time a publication waits for the deadline), and what it sent
  stays sent. A channel's first drop (LN-1264) and an interrupt raised
  again while one waits (LN-1267) are faults too. The health step's own
  overrun is written but never told to it, or one that always overruns
  would tell itself forever (LN-2355).

  ```
  procedure handled__health_log(old__health_log, fault__task_fault) {
      variable new__health_log := old__health_log;
      new__health_log.faults__count_i := minimum(old__health_log.faults__count_i + 1,
              SEEN_LIMIT__COUNT_I);
      start context_source on fault__task_fault.source__task_part {
          IDLE_CONTROL__TASK_PART {
              ...
          }
          ...
      } end context_source;
      return new__health_log;
  } end handled__health_log;
  ```
- **On the VM**, which has no real time, a scenario's
  `overrun(IDLE_CONTROL__TASK_PART);` makes that task's next job
  overrun: it runs, then is stopped before it returns, and the fault is
  reported at its release plus its budget (LN-1302). Every job takes no
  logical time; a mode where each takes its budget is not built
  (LN-1266, LN-2353). Every fault is written to the run's output, with
  or without a health step (LN-1303).
- **Timing** (12.3): `lane timing` gives each function's WCET, each
  step's against its budget, and each task's response time against its
  deadline, with the connections between tasks and the steps that read
  the clock (the coupling report, section 5.3 of the proposal, LN-1311).
- **Natively, under Oven** (LN-511, built in part): Lane's own kernel
  comes first, AUTOSAR Classic later. `lane build idle_speed_test.lane`
  compiles a test program's scenario and the program with tasks it
  drives into one x86-64 executable (PE or ELF), and Oven, the kernel
  inside it, runs the tasks in the scenario's logical time exactly as
  the VM does: the executable writes what `lane run` writes, byte for
  byte, and the tests check that for every scenario they run on the VM
  (`native/kernel/tests.rs`), on Windows and through WSL. A program with
  tasks alone has no main, so it is built only through a test program
  (L0701). A test program with `with:` builds both programs into the
  one executable, each with its own Oven, and one `run_until` drives
  every program's instants in the VM's order, the values links carry
  passed on between them after each half of an instant (LN-2247): the
  brake-by-wire example prints the same natively. Device registers are
  simulated as on the VM: a word starting at its reset value, read and
  written whole. What Oven doesn't run yet is refused with L1400
  (LN-2243): a connection that carries an array or text, and watching a
  record that holds one; records, floats and bit patterns are watched
  as the VM writes them, and a link carries a value of any size.
  - **Tables from the bakery, as data** (`native/kernel`): the task
    table (kind, period, offset, deadline, budget, separation, the
    channel that releases it, its member of `task_part`), the priority
    order, the connection table (kind, capacity, starting value), and
    the fault texts. They are the same for every target.
  - **The loop, as generated native code** (`native/codegen/oven.rs`,
    LN-2240): Lane has no module-level state, no value of any
    connection's type, and no call of a step chosen while running, so
    the kernel is generated per program from the tables: one routine
    per task that calls its step, one per connection to publish, send
    and take, and the instant. An instant is what the VM's is: the
    publications whose deadline has come become visible, in the order
    they were made; the faults of jobs stopped at their budget are
    reported; then every job released now runs to its end, highest
    priority first. Then the kernel goes to the next time anything
    happens (a release, a deadline, a fault, a waiting interrupt or
    event once its separation passes): no tick, no table (LN-2244).
  - **The clock is logical** (LN-2241): time moves only at the
    scenario's `run_until`, so nothing depends on the host. The kernel's
    core calls nothing of the host but the program's own output
    routine, so a target's back end can generate the same routines and
    drive them from a hardware timer (SysTick on a Cortex-M). Its queues
    are fixed static memory (LN-2245): running out stops the program
    (L1080 to L1083).
  - **Real time on a host** (LN-2242, LN-2248): `lane build test.lane
    --real-time` paces the same instants by the host's clock: each
    waits until its time comes (no tick: one wait to the next instant),
    and `clock_time()` reads the host's clock. The clock counts
    seconds, milliseconds, microseconds or nanoseconds, known by name
    (L1401). The host calls are a clock layer of three routines (start,
    now, wait until), which a target gives from its timer.
  - **Budgets, one response on every engine** (LN-508, LN-2352): each
    job is measured on the host, and one past its budget is stopped at
    its end, as the VM stops a job a scenario overruns: its task keeps
    its old state, nothing it published is seen, what it sent stays
    sent, the fault is reported at its release plus its budget (with
    how long it ran: "fault: `worker` overran its budget and was
    stopped, after 3130000 ns on the host against 1 microseconds"), and
    the health step is told. A host can't interrupt a job as a target's
    budget timer can, so this is the latest such a timer could stop it;
    the results are those of a stopped job, and the real-time run of a
    scenario writes what the VM writes for the same scenario with
    `overrun` for those jobs (tested). What follows a stop is the health
    step's: the kernel neither stops the task for good nor the system
    (LN-2352). ARINC 653's health monitor hands a process's deadline
    miss to its partition's error handler; OSEK and AUTOSAR OS timing
    protection call a ProtectionHook that answers terminate the task,
    the application, or shut down; Ada's `Ada.Execution_Time.Timers`
    call a handler the program gives, though the Ravenscar profile
    excludes them, so a Ravenscar program checks at the job's end, as
    Lane's host does. Lane's kernel does the one thing every one of
    them does first (stop the job, keep the invariants) and leaves the
    rest to a step the bakery declares.
  - **How others do it.** OSEK and AUTOSAR OS generate a configuration
    (tasks, priorities, alarms, counters) that a kernel written in C
    reads; Oven's tables are that configuration, and a later AUTOSAR
    target would generate it instead. ARINC 653 fixes a major frame of
    partition windows when integrating; Oven's next-event dispatch
    needs no hyperperiod and handles interrupts and event tasks a table
    can't foresee, and a table of partitions is LN-505's second policy.
    Ada's Ravenscar runtimes are written in Ada and wake on one timer
    set to the next release, as Oven does, but run tasks as threads
    with their own stacks; a Lane job runs to its end on one stack, so
    a preemption is a nested call (proposal 7.1). A cyclic executive (or
    a time-triggered architecture's table) is the simplest to certify
    but hard-codes every release; Oven keeps its release times as data
    and computes the order at each instant.
- **A time table of partitions** (LN-505, the ARINC 653 way, LN-2249 to
  LN-2252): the second scheduling policy, with the same steps. A
  `schedule` block gives the program's major frame, which repeats from
  time 0; each `window` block gives a partition one stretch of it; each
  task names its partition, `partition: control,`, and runs by its
  priority inside it:
  ```
  schedule frame { program: sys, major_frame: 20__milliseconds_i, }
  window control_window { program: sys, partition: control,
      offset: 0__milliseconds_i, duration: 10__milliseconds_i, }
  ```
  The table places the releases (LN-2250): every periodic release falls
  in a window of its partition with room for its budget (L1408), so a
  periodic job runs at its release and logical execution time sees what
  it sees under priorities alone. An event task's job waits for a
  window of its partition with room for its budget, as an ARINC 653
  process waits for its partition. Interrupts and the health step are
  above every partition (LN-2251). The checks are L1403 to L1409; the VM
  and Oven run it alike, checked against each other.
  - **How others do it.** ARINC 653 configures a module's major frame
    and, per partition, a list of windows (offset, duration, whether the
    window starts a partition's period); processes released while their
    partition is shut wait for it. Lane keeps the frame and the windows,
    one block each, but refuses a periodic release outside its windows,
    so the table never changes what a step computes. A TTA or
    TTEthernet schedule goes further: every job and every frame on the
    network starts at a fixed time in a cluster cycle, computed offline;
    Lane's windows are coarser, a partition's priorities deciding inside
    each. AUTOSAR OS schedule tables are expiry points on a counter, each
    activating tasks or setting events, with synchronisation to a global
    time; Lane's releases stay the tasks' own periods and offsets, and
    the table only says when each partition may run.
- **On the Cortex-M4, under Oven on SysTick** (LN-2005, LN-2006, built
  in part): `lane build idle_speed_test.lane --target cortex-m4` compiles
  the test program's scenario and the program it drives into one
  bare-metal image whose kernel runs the tasks on the core's own timer
  (`native/thumb/kernel.rs`), from the same tables as on x86-64. Its
  tests run the image in the Unicorn emulator, whose SysTick counts one
  cycle per instruction and takes its exception as the core does, and
  compare its output with the VM's for every scenario the task and
  device tests run (`native/kernel/tests.rs`); the idle speed example
  writes the same, byte for byte.
  - **Time.** SysTick is set to the next thing that happens, an instant
    or the end of the running job's budget (no tick, LN-2244); the kernel
    counts the cycles in 64 bits, and `clock_time()` is that count over
    the cycles in a unit of the clock, from the unit's name and the
    core's speed (168 MHz unless named, L1431, LN-2341). While the
    scenario acts, SysTick is stopped, as a test bench halts a target,
    so `run_until(t)` runs every instant before `t` at its time and the
    scenario acts at `t`, as on the VM.
  - **One job at a time** (LN-2340): at each instant the jobs released
    now run in thread mode, highest priority first, each to its end,
    what is ready read again after each, as on the VM; a release that
    comes during a job waits for it. A job therefore reads every shared
    value as it was at its release with no copies; preemption on the
    NVIC, each job an interrupt handler at its priority on the one
    stack, is the next step, with the LET index switch of proposal 3.5.
  - **Budgets, enforced** (LN-508, LN-2342): before a step is called,
    SysTick is set to the end of its budget. A job still running then is
    stopped by the SysTick handler, which returns through an exception
    frame it builds at the stack pointer saved before the call to the
    kernel's path for a stopped job: its new state and its publications
    dropped, what it sent kept, the fault reported at its release plus
    its budget and told to the health step (not the health step's own,
    LN-2355). A scenario's `overrun` makes the job wait at its end for
    the timer, so the kernel's own enforcement stops it. AUTOSAR OS
    timing protection does the same with a per-task execution budget
    and a ProtectionHook; Ada's `Ada.Execution_Time.Timers`, outside
    Ravenscar, gives the handler to the program; ARINC 653's health
    monitor decides per error level. Lane's response is fixed (LN-508,
    LN-2352) and the health step decides what follows.
  - **Device registers** (LN-2006, LN-561): `read_device` and
    `write_device` are one load or store of the register's width at its
    address; a test image first writes each register's reset value, as
    the device holds it (LN-2345), and a scenario's `write_device` is the
    device's write. The emulator maps the peripheral region as simulated
    registers.
  - **A time table of partitions** (LN-2344) runs as on the VM: an event
    task waits for a window of its partition with room for its budget;
    periodic releases already fall in theirs (L1408).
  - **Values on connections** of any kind: characters, nullable values,
    and records holding arrays and text, kept by their layout and
    watched as the VM writes them (`{1, 2, 3}`, text as its characters
    in use, `null`).
  - Not run yet, refused with L1430 (LN-2343): programs joined by links,
    a channel of nullable items, and a watched value of more than 1,024
    elements (the kernel writes each element by unrolled code).
- **On an FPGA** (13.12), `lane fpga` with no `--top` builds a
  program's periodic and event tasks, interrupts and health step as one
  module:
  each task a process
  started by its release, shared values as registers that follow
  logical execution time, channels as FIFOs, budgets as tick counters
  that stop an overrunning job; its tests match the VM's runs. A program
  with a time table of partitions is refused (L1209, LN-2253): the
  circuit has no windows, and building it as if it ran by priorities
  alone would not be the program.

Not built yet: preemption by priority on a target (LN-2340), with each
job's budget its execution time; Taster's coverage of the coupling
(5.3); a window's end enforced by a target's timer; time tables on an
FPGA (LN-2253); and multicore (3.9),
with data placed per core, cross-core communication only through
deterministic channels, and interference analysis inputs for AMC 20-193
/ AC 20-193.

### 11.2 Calibration (open)

OEM workflows tune parameters while the vehicle runs (XCP, A2L). The
proposal: a `calibration` storage class that is never constant-folded,
whose proofs hold over its whole declared range, with A2L generated from
recipes.

### 11.3 Hardware registers (built in stage 0 on the VM, LN-560 to LN-563)

A program reaches a memory-mapped register through a step's parameter,
as it reaches a shared value. The source never holds an address. The
pieces:
- **The chip's target file (LN-560).** Where each register is belongs
  to the chip, not the program. A target file per chip, in the
  bakery's `key: value` form, says it. `lane import svd chip.svd`
  writes it from the vendor's CMSIS-SVD file, with a recipe of the
  registers' records and encodings, and both are checked in and
  reviewed (R34).
- **The wiring (LN-561).** A program names the target it runs on; the
  target names its chip's file; a `device` block wires one register to
  a step's parameter of the same name, ending `_device` (LN-573).
- **The access (LN-561, LN-562).** `read_device(d)` gives the
  register's read record. `write_device(d, r)` takes its whole write
  record, every field named.

**The target file.** Four kinds of block, read by the bakery's reader
(`devices/target.rs`):

```
chip demo_mcu {
    core: "cortex-m4",
    widest_access__bits: 32,
}

region sram {
    start: 0x2000_0000,
    size__kibibytes: 128,
    writable: true,
    dma: true,
}

peripheral timer1 {
    base: 0x4000_0000,
    description: "General-purpose timer",
}

register timer1_control {
    peripheral: timer1,
    address: 0x4000_0000,
    width__bits: 32,
    access: read_write,
    reset: 0x0000_0000,
    encoding: timer1_control,
    reads: timer1_control,
    writes: timer1_control_setting,
}
```

- `chip` comes once. `widest_access__bits` is the widest load or store
  the core makes at once (32 on a Cortex-M); `core` is optional text.
- `region` is a range of memory: `start`, `size__kibibytes`, and
  `writable`, `cached` and `dma` flags. SVD has no memory map, so
  regions are written by hand from the datasheet. Nothing reads them
  yet (LN-1887).
- `peripheral` has a `base` address and an optional `description`.
- `register` has its `peripheral`, its `address`, its `width__bits`
  (8, 16, 32 or 64), its `access` (`read_write`, `read_only`,
  `write_only`), its `reset` value, its `encoding` (the boundary its
  records are encoded at, 5.9), and `reads` and `writes`, the records a
  read gives and a write takes. Optional: `read_clears: true` (a read
  changes the register, as a FIFO's pop: tools must not read it,
  LN-1880), `set_and_clear: true` (below), and `owner: runtime`.

Addresses and reset values are bit patterns, grouped by fours (R105).
The checks are L1260 (the form: an unknown kind or key, one written
twice, one missing, a value of the wrong kind, no `chip`), L1261 (the
values: a width, an address not aligned to its width or not in its
peripheral, a reset value too wide, `reads` and `writes` that don't
match the access, a register wider than the core's widest access,
`set_and_clear` on a register that can be read) and L1262 (two
registers that overlap, or a name used twice).

**`lane import svd` (L1266).** It reads CMSIS-SVD with a small XML
reader of its own (`devices/xml.rs`; the compiler has no
dependencies), and writes `<chip>.target` and `<chip>.recipe` beside
the SVD file, or into `--out <folder>`. What it does with each part:
- Names become Lane words: `TIMER1` and `CONTROL` give the register
  `timer1_control`; a field `PRESCALE` gives `prescale`.
- Sizes, access and reset values are inherited from the device and the
  peripheral, as SVD says. A peripheral `derivedFrom` another shares
  its records: `timer2_control` reads a `timer1_control`. A register
  array (`dim`) gives one register each, `adc_result0`, `adc_result1`.
- A field of one bit is a flag. A field with enumerated values is a
  choice, nullable (with `null :=` lines) when some codes have no name.
  Any other field is a count with its range, `prescale__count_i range 0
  .. 255__count_i`.
- A field whose write means something else than its read (SVD's
  `modifiedWriteValues`) is a different field in each record: read,
  `pending__flag`; written, `clear_pending__flag`. The write record is
  then named `<register>_setting`. A field read with an effect
  (`readAction`) marks the register `read_clears`.
- Refused, with the SVD file's line: clusters, field arrays, fields
  that overlap or run past the register, and `x` (don't care) bits in a
  value (LN-1878). `set_and_clear` and `owner: runtime` are not in SVD,
  so they are written by hand (LN-1883).

The recipe gives each register's records and encodings: `byte[4]` for
a 32-bit register, least significant byte first, bit 0 the least
significant, so position p is bit p of the word, as the datasheet
numbers it (LN-1874). The recipe for the timer above:

```
record timer1_control_setting {
    enable__flag;
    mode__timer1_control_mode_n;
    prescale__count_i range 0 .. 255__count_i;
    clear_pending__flag;
}

encoding timer1_control_setting timer1_control {
    byte[4],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    enable__flag := bits[first],
    mode__timer1_control_mode_n := bits[first + 1 .. first + 2],
    unused := bits[first + 3 .. first + 7],
    prescale__count_i := bits[first + 8 .. first + 15],
    unused := bits[first + 16 .. first + 30],
    clear_pending__flag := bits[last],
}
```

**The wiring.** In the bakery (13.2):

```
program brake {
    clock: release_microseconds,
    target: brake_ecu,
}

target brake_ecu {
    chip: "chips/demo_mcu.target",
}

device control__timer1_control_device {
    program: brake,
    register: timer1_control,
}
```

`chip` is the target file's path from the project root (LN-1871). A
device's name says the record its register reads, or for a write-only
register the record it takes, as a shared value's name says what it
carries. Checked when the bakery is read (L1263): the program names a
target, the target a chip, the file reads and checks, the register is
in it, it isn't the runtime's (`owner: runtime`, LN-563), and the name
says the right record. Where the program is checked (L1263 too): the
register's records have encodings at its boundary, of its width, least
significant first.

**Reading and writing.** In a step:

```
procedure ticked__count_i(old__count_i range 0 .. 65_535__count_i,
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
```

- A read is the whole value of a declaration, an assignment, or a
  `return`, whose name says the read record, or is discarded on
  purpose, `null := read_device(d);` (the access alone, as a FIFO's
  pop). Anywhere else it is L1264. Two reads of one register are two
  accesses and never assumed equal.
- A write is a statement of its own, and its value is the write record,
  every field named (R87, L0806). Writing the read record back is
  L1264: in the timer it would clear a pending interrupt by accident,
  the classic driver bug (LN-562). Writing a read-only register, or
  reading a write-only one, is L1264.
- A `_device` parameter is used only by these two, or passed to a
  procedure that takes it (L0854, L0855). A procedure may take it by
  another name with the same record, `timer__timer1_control_device`;
  the register is then the step's (LN-1876). A function can't take one.

Before anything else checks the program (`devices/expand.rs`), the read
becomes `decoded(read_device(d)[first .. first + 3__count_i],
timer1_control)` and the write `write_device(d, encoded(value,
timer1_control))`, so the fields are decoded and encoded by the same
generated Lane that `decoded` and `encoded` give (5.9), on every engine.
The inner `read_device` is the access: one load of exactly the
register's width, giving its bytes least significant first; `write_device`
is one store of exactly that width.

**The rules every access follows (proposal 4.3).** One access of the
register's width: never split, merged, widened or removed. Every access
happens once, in source order relative to the others and to `publish`
and `send` (Lane has no optimizer to move them, R110). These are SPARK's
`Volatile`, `Atomic` and `Full_Access_Only` together, on every register,
with no aspect to forget.

**Who uses a register (LN-563, L1265).** One task per register, as one
step writes each shared value: no lock and no blocking. A register the
target marks `set_and_clear: true` (a GPIO set and reset register,
where a write changes only the bits written as 1) may be used by
several tasks. Another task that needs a change sends the owner a
message on a channel. A device no step uses is L0857.

**On the VM.** Each device is a word of simulated memory that starts at
the register's `reset` value. A read gives the word; a write stores it.
A test program's scenario (LN-1265) plays the device: there the roles
turn round, so the scenario's `write_device` takes the read record (what
the program will read next) and its `read_device` gives the write record
(what the program last wrote), LN-1873. `watch(d)` traces each write:

```
0 microseconds: control__timer1_control_device := 0x8000_6303 (the device)
0 microseconds: control__timer1_control_device := 0x8000_6303
```

The first line is the scenario's write, the second the step's. The VM
doesn't model a device's behaviour: a write-1-to-clear bit is stored as
written, and a register that clears on a read doesn't clear (LN-1875).
`lane debug` shows a device as its word in hex.

**Natively.** The instruction selection is built and tested for
x86-64 (`devices/native.rs`: the address into a scratch register, then
one `mov` or `movzx` of the register's width) and for the Cortex-M4
(`native/thumb/device.rs`: the address into r12 with `movw` and `movt`,
then one `ldrb`, `ldrh` or `ldr`, or `strb`, `strh` or `str`), each
checked against a disassembler. An 8-byte register is refused on the
Cortex-M4, whose bus does 32 bits at a time. A device is a task step's
parameter, so a program reaches these accesses through a test program
built with Oven: on x86-64 (11.1) and on the Cortex-M4 under Oven on
SysTick (LN-2005, LN-2006), where the emulator simulates the
registers as peripheral memory and the output is checked against the
VM's.

**Not built yet:** barriers (LN-564); byte swapping for a peripheral of
the other byte order (refused, L1263, LN-1881); `lane build --listing`
showing each access (LN-1882); register models for host tests (proposal
4.7, LN-1875); regions used for placement and DMA (LN-1887); and A2L
(LN-573). Startup code, vector tables, and interrupt controllers are
provided in Lane, by the runtime.

Compared: Ada places a record at an address in source; Lane keeps the
address in the chip's file. svd2rust generates a reader and a writer
type per register and a `modify` that hides the read; Lane has the two
types, and the read-modify-write is written out. C with CMSIS headers
leaves the access width to the compiler; Lane fixes it. Zig turns an
integer into a pointer; Lane has no pointer. AUTOSAR's MCAL hides the
registers behind generated driver tables; Lane's steps see typed records
and the drivers are Lane.

### 11.3a DMA buffers (proposed)

DMA hardware copies data between memory and peripherals (ADC, UART, SPI,
CAN) without the CPU. The program gives it a buffer address and length,
and it signals completion with an interrupt. The problems:
- it needs the buffer's numeric address;
- the hardware writes memory while the program runs, which is a race
  exactly like an ISR;
- cached cores need cache clean/invalidate around transfers, and
  cache-line alignment;
- some RAM can't be reached by DMA (e.g. TCM on Cortex-M7, some AURIX
  regions).

Options:
- **A. Raw address escape hatch:** `address_of(buffer)`, usable only in a
  register write and listed in reports. Ownership is managed by hand, as
  in C.
- **B. DMA buffers as a storage class with ownership (recommended):**
  `dma_buffer adc_buffer of sample__volts_q[64__count_i] in region dma_ram;` A
  built-in `start_transfer` hands the buffer to the hardware. While it
  is owned by hardware, reading it is a compile error. Completion (via a
  channel from the DMA interrupt) hands it back. The primitive passes
  the address and does any cache maintenance internally, so user code
  never sees an address. Prior art: Rust's embedded DMA traits, where
  static buffers move into a transfer and come back on completion.
- **C. Built-in double buffering:** the ADC fills one half while the
  program processes the other; completion hands over the filled half.
  A common case of B.

Decided: **B** (R62). Double buffering is offered as the streaming form
of B rather than forced on every transfer, because forcing it would
double RAM per buffer, add a buffer's worth of latency, and fit one-shot
transfers poorly (SPI command/response, UART messages, flash writes).
The streaming form adds a checked deadline: processing a half must
finish before the other half fills.


### 11.4 Time (proposed)

Built from recipes:
- seconds, milliseconds, ..., hertz;
- instant vs. duration: readings and differences (R101), e.g.
  `unit timestamp_seconds is reading of seconds;`;
- distinct time scales (monotonic, UTC, TAI, GPS) with declared
  conversions, including leap seconds;
- wrapping hardware counters as `bits` types.

Only reading the clock is built in. Timing budgets are not written in
source (LN-510); they are in the bakery, in the same units.

---

## 12. Verification, proofs, and testing

### 12.1 Native formal methods

- **Level 0:** absence of runtime errors (overflow, division by zero,
  range, indexing) is proven from declared ranges. A program without
  that proof doesn't compile.
- **Level 1:** `-- requires` (what the caller guarantees) and
  `-- ensures` (what the function promises, naming its result).
- **Level 2:** loop measures (`-- decreases`) and invariants
  (`-- invariant`), and predicates on variables.
- **Level 3:** ghost code, which exists only for proofs and is erased.
- **The engine** (LN-540, prover proposal 3): relational domains in the
  ranges, then Lane's own decision procedure in Rust, with step limits
  so every machine gets the same answer; an external solver later only
  as a source of hints. A proven build proves every check and every
  proof line written (LN-552); writing a contract is the opt-in.
- **Proof lines (LN-206, built in stage 0).** Formal-methods material
  stands on lines of its own that start with `-- ` first on the line and
  end with `;`, and each line one goes on to starts with `-- ` too (the
  original SPARK's `--#` annotations look; SPARK 2014 and Ada 2012 moved
  contracts into the code as aspects, ACSL puts them in `/*@ */`
  comments, Dafny and Eiffel write them as plain clauses). They are not
  comments: every compiler reads them. After a signature, before `{`:
  `-- requires c;`, `-- ensures c;`, `-- derives x from (a, b);` (SPARK
  2005's form, LN-543; `(void)` for no inputs, a field of a record
  result or parameter as `x.f`), and `-- recursion <= N;` with a
  `-- decreases e;` measure (LN-550). First in a loop's one block:
  `-- decreases e;` and `-- invariant c;`. Right after a variable's
  declaration: `-- invariant c;`, its predicate (LN-546). A routine's
  lines name its parameters, constants, functions (never a procedure:
  L0908), and in `-- ensures` the result; a loop's what is in scope
  where its block starts.
- **What stage 0 does with them.** A development build checks
  `-- requires` on entry (L1013), `-- ensures` at each `return` (L1014),
  a loop's invariant each time its block starts (L1023), its measure
  there (at least 0) and at each `restart` (smaller, L1024), and a
  predicate after every store into its variable (L1025), on the VM and
  natively alike. The ranges show each `-- requires` at each call with
  the arguments put in (5.2a; `lane ranges` lists every call), and each
  `-- ensures` at every `return`. A proven build has no code for proof
  lines and refuses each one not proved (L0917: a loop measure is proved
  when it is a sum of stepped variables, loop invariants and predicates
  by the ranges or the decision procedure, 5.2a); a precondition not
  shown at its call is an error in every build (L0909, LN-601). A
  loop with no bound and no measure is L0955. A recursive routine's
  measure is checked as each routine of its cycle is called (L1040),
  and its depth too (L1041); the ranges prove both for a proven build,
  which refuses what they can't show (L0917, 6.1b).
  `lane flow` derives every routine's flow
  (`flow.rs`): which parameters reach its result, by data or by
  control; a written `-- derives` line must list each (L0914), and one
  it lists but the result doesn't use is a warning (L0915). A proven
  build needs `-- derives` on every public routine of a package it
  compiles (L0916, LN-544).
- **Stage 0 also** checks the bounds, divisions, overflows, and stores
  into ranged whole numbers (L1020) its intervals can't prove (5.2,
  5.2a); a proved one has no check, and `lane run --checks all`
  evaluates the left-out ones on the VM to catch an unsound proof
  (L1090). `lane proof` writes the build's certificate and checks it
  with a separate small checker (5.2a), an interim aid (LN-541).
- **Checked narrowing** (LN-547): `on narrow(raw to dest)`, 5.2a.
- **Decided, not yet built:** `-- invariant` after a declaration and inside a record
  (LN-546); `for all k in a .. b: c` in proof lines only (LN-551). No `assume`
  (LN-017), no `global` (LN-545).

### 12.2 Testing and MC/DC (proposed)

- Requirements-based tests come first, each linked to a requirement ID.
- The tool ("Taster") measures statement, decision, and MC/DC coverage
  at source level, and turns each gap into a question about
  requirements. Per DO-178C 6.4.4.3, a gap is a missing requirement,
  dead code, or deactivated code. **Built in stage 0 on the VM**
  (`lane taste`, certification.md section 7): the definitions of
  certification.md section 1, masking MC/DC with early stopping, the
  vectors that would close each gap, coverage combined across runs in
  `.taste` files, and the inserted checks reported apart. `lane taste
  --native` measures the same on the x86-64 executable: the code
  generator compiles each probe into counters, the executable writes
  them out however it ends, and they merge into the same `.taste` file,
  equal count for count to the VM's (LN-2390). `--object` adds
  object-code branch coverage: each conditional jump of the executable,
  traced through the listing to the source decision, inserted check or
  runtime routine it belongs to, with the jumps no source decision
  accounts for reported apart (LN-2392). A test program's scenario runs
  under Taster too, which then counts the coupling between its tasks
  (LN-2380, certification.md 7.8).
- Generated input vectors (from declared ranges, using the solver) serve
  gap analysis and robustness testing. Expected results come from the
  requirements, entered without seeing the code's output.
- **Random programs (LN-324, implemented in stage 0).** A generator in
  the test suite (`stage0/src/fuzz/`, in the spirit of Csmith and EMI)
  makes a valid Lane program and its recipe from a seed: declarations
  with ranges (some near the range limits and the 64-bit boundaries,
  and some `range ?`), arithmetic and comparisons with R14's
  parentheses, rounded divisions, `rem` and `mod`, contexts with
  `if`/`else if`/`else`, loops bounded by `restarts() <` a constant,
  guards, for-each over arrays and views, one- and two-dimensional
  arrays with anchored indices and views, records, choices with `on`,
  nullables with guards and `on`, bit patterns, text, functions and
  procedures (a routine calls only routines made before it, except
  bounded recursion: a recursive function, a recursive procedure, or
  two functions that call each other, each with its depth and measure,
  6.1b), and `write_output` with holes. Every loop is bounded and
  the work is budgeted, so every program ends. Lane has no undefined
  behaviour and every run-time stop is a coded error, so the engines
  must agree exactly: each program runs on the VM, on the VM with
  `--checks all`'s audit (which must never give L1090), natively on Windows,
  and natively on Linux in WSL, and the standard output, the rendered
  error, and the exit status must match. A disagreement is reduced by
  delta reduction (drop routines, statements, arms, and constants;
  replace expressions by their parts or by `0`, `1`, `false`, `true`)
  while it persists, and saved with its seed in `target/lane-fuzz/`.
  A program the checker rejects is reduced and saved the same way: a
  generator bug, fixed in the generator, or a checker false rejection,
  a finding. What the generator guarantees (LN-1693): it tracks each
  whole-number expression's interval with tight bounds for sums, differences, products, negations,
  `minimum`, `maximum` and `absolute_value`, and for a quotient from the
  corners of its operands (on each side of 0 when the divisor may be
  either sign), and works out, with the engines' own arithmetic
  (`semantics`), every expression the checker folds: literals, module
  constants, capacities, and local constants that fold themselves. So a
  constant's value is never constant arithmetic past 64 bits or a
  division by 0 (L0625), a folded expression's interval is its one
  value, and an argument or a store is never wholly outside its range by
  intervals the generator can see. The checker's intervals are still
  sharper in places (after stores, in loops), so a store or an argument
  it finds always outside its range (L0724), including one in a
  `write_output` hole, is clamped (`minimum(maximum(e, LO), HI)`), and
  a view it finds always past its array (L0726) takes the first element
  of each dimension it indexes and one of each it keeps; both are
  counted, not reported. A seed fixes the generator's choices, not the
  program: another commit's generator or checker makes another program
  from it (LN-2302), so a failure is kept as the program saved with it.
  `cargo test` runs 200 seeds; `LANE_FUZZ_SEEDS=10000` (and
  `LANE_FUZZ_START`) runs more. Every disagreement fails the run: none
  is counted as known (the last three, LN-410, LN-430, and LN-433, are
  fixed). The oracle isn't independent where the engines share code
  (certification.md 5). On 2,000 seeds (about 282,000 lines; 39 minutes
  with 8 threads on a machine running other builds), every program
  checks cleanly (1,674 stores or views repaired in 690 programs) but
  76, which keep a failure the checker finds certain (L0726, L0727,
  LN-1505) and aren't compared; of the 1,924 that run, 54% run to their end and the
  rest stop at a run-time check (L1020 398, L1002 272, L1009 149, L1001
  27, L1017 18, L1015 8, L1040 6); the audit finds no soundness failure,
  and no engine disagrees: all 1,924 build and run natively on Windows
  and on Linux.
- **Test doubles** substitute alternative bodies at the `.liner`
  boundary through a test variant in the bakery. The kind is declared
  and enforced:
  - **stub:** constants or lookups only;
  - **fake:** simplified working code;
  - **mock:** expected calls, checked automatically;
  - **spy:** records calls.

  A double can never be linked into a production build. Syntax is open.
- **Test programs** (built for programs with tasks, 11.1, LN-1265): a
  `program` block with `tests: <program>` compiles its own file with the
  program it tests, and its `main` is a scenario that drives the tasks
  in logical time. It is the one variant built: a file added, no body
  replaced.

### 12.3 Timing analysis (built in stage 0 for one abstract core)

`lane timing prog.lane` (section 4 of the concurrency proposal,
`timing.rs`) computes the worst-case execution time (WCET) of every
function on the shared IR (13.11), for one simple core:
- **Cycles per instruction.** Each IR instruction costs its opcode's
  cycles from a cost table: a simple in-order core with no cache, one
  word a whole number. An instruction whose work grows with what it
  touches (a list, a fill, a collection's method, a text's search, a
  record's fields, a text's holes) costs once per item, by the sizes the
  types give (LN-1305). A 128-bit number's sum, difference or negation
  costs twice its opcode's cycles (two words), and its
  product, quotient, `rem`, `mod` or conversion 128 times, one step per
  bit of the routine it calls (LN-1579).
- **The target gives the model** (LN-510, LN-1306): a bakery `target`
  block says how fast its core is, `cycles_per__microseconds: 100,` (a
  unit of time the recipes declare), and changes any opcode's cycles,
  `cost_div: 40,`. Such a target needs no `system` until Lane has a back
  end for its core. With none, the abstract core runs one cycle per unit
  of the clock (LN-1307). No `.lane` source states a time.
- **Function budgets** (LN-1315): the target block may hold any
  function to a time on its chip, `budget_filtered__rpm_i:
  50__microseconds_i,`, so a library routine has a time on one chip
  without a time in its source. `lane timing` turns the budget into the
  core's cycles (by `cycles_per__<unit>`, or one cycle per unit of the
  clock with no speed), rounded down, and checks the function's WCET
  against it: over it, or with no bound, is L1436, reported as L0874 is
  for a step (a warning, an error with `--checks none`). The name is the
  function's as the table of functions writes it, or its last part
  after the module's; a name no function has is L1437, with the nearest
  name, as L0883 gives the nearest opcode for `cost_`; a unit that
  doesn't convert to the core's is L1438. aiT and OTAWA check a time
  against a WCET too, from an annotation file beside the binary; SPARK
  and Ada state none; Lane keeps the time in the bakery, per chip.
- **Paths.** Every loop is a context a `restart` jumps back to, and every
  other jump goes forward, so a WCET is the longest path: each loop
  counts as its passes times its longest pass, innermost first, and each
  call as the callee's WCET, with an array parameter's length taken from
  the call. A recursive cycle runs at most its stated depth (R5,
  LN-1309).
- **Loop bounds come from the source** (LN-012, LN-1308): a for-each runs
  at most its array's size, `.restarts() < N` at most N passes, a
  counter the ranges follow (5.2) at most its range, an array
  operation's loop the length it walks, and `-- decreases e;` at most the
  largest `e` starts at. A loop with none makes its function's WCET
  unbounded, and `lane timing` names the loop. The analysis is sound: no
  pass costs more than its longest path, none runs more often than its
  bound, and a test runs every example on the VM and checks no run takes
  more cycles than its WCET.
- **Tasks.** For a program with tasks, each step's WCET in the clock's
  unit (rounded up) is checked against its task's budget (L0874), and
  each task's worst-case response time is computed by fixed-priority
  analysis from the budgets, with interrupts first and the blocking of a
  channel with several senders (one `send`, LN-1312), and checked against
  its deadline (L0873). A step with no WCET bound is L0875. Where each
  is reported (LN-1310): `lane timing` gives the full report, each a
  warning, and an error with `--checks none`; `lane check` reports L0875
  alone, since a missing loop bound needs no timing model (a warning,
  and an error with `lane check --checks none`); and a proven build refuses
  all three. `lane build` builds a program with tasks only through a test
  program (L0701), so `lane build --checks none` on the program alone
  reports L0873 to L0875 and L1436 first, with the target's model, then
  that.
- **Windows of a time table** (LN-2252, LN-2253). Under a `schedule`,
  each window is checked against the budgets of every job it may have
  to hold, since the jobs of one window share it: its partition's
  periodic jobs released in it, in the frame where they are most; its
  partition's event jobs that may wait for it, those arriving since the
  partition's last window closed, at most what their channel holds plus
  what arrives in the window; and the interrupts and health step
  released in it, which run above every partition (LN-2251). More than
  the window's length is L1432, reported as L0873 is. An ARINC 653
  integrator makes the same check by hand, or with a tool, when sizing
  each partition's windows; AUTOSAR's timing tools do it per time
  frame. An event task's response, which counts from its release as its
  deadline does, is shown beside its response from the arrival of what
  released it, adding the longest wait for a window of its partition
  with room for its budget (`from arrival`, LN-2253, LN-2349).

```
$ lane timing idle_speed.lane
program idle_speed: target ecu (cycles_per__microseconds: 100, the cost table with 1 opcode changed); times in microseconds

steps (WCET in cycles, and in the clock's unit rounded up)
  step                      task               WCET cycles  WCET  budget  verdict
  tripped                   overspeed_switch   31           1     5       covered
  filtered__speed_filter    speed_input        193          2     40      covered
  ...

tasks, highest priority first
  name               kind       priority  release                  deadline  budget  blocking  response  verdict
  overspeed_switch   interrupt  1         vector exti3, 500 apart  200       5       1         6         met
  ...

function budgets (target ecu, LN-1315)
  function  WCET cycles  budget           budget cycles  verdict
  written   42           20 microseconds  2000           covered
```

Not built: the WCET of the proven build's code (LN-1313), the stack depth, the kernel's own
time (LN-1312), and cores with caches or multicore interference, which
need abstract cache models or measurement (the proposal exports Lane's
loop bounds to such tools instead).

---

## 13. Toolchain, build, and packages

### 13.1 Compilation (R15)

- Lane → intermediate representation → machine code, with no C in
  between. Code generation uses fixed, reviewable templates. The aim is
  traceability: every machine instruction traces to a source line
  (DO-178C 6.4.4.2 for Level A). Optimisations are allowed only when they
  keep that tracing and are documented and verified; the compiler reports
  other opportunities for the programmer to apply in source. Stage 0's
  are the six fixed rules of 13.1a.
- A trace map links each source line to object addresses and
  requirement IDs, plus DWARF debug info. Stage 0 writes the first part:
  `lane build ... --listing <file>` (text or JSON) lists every
  instruction of the executable under its source line, or names it as
  catalogued compiler-inserted code (certification.md 4). `lane build
  --debug-info` writes the debug info, as DWARF 4 from the same tags,
  leaving the code and data the same (13.9). Requirement IDs are still
  to come.
- Dead code is a compile error. The compiler adds none either: no check
  that can't fail and no stop that can't be reached (R100).
- **Proven builds (R115, implemented in stage 0).** A development
  build keeps every run-time check it can't prove away. `lane build
  --checks none` refuses to build while one remains, and lists each: its
  file, line, kind (range, bounds, overflow, division, length, file,
  contract, ...), and why it couldn't be proven, as errors (L0853) for a
  person or, with `--format json`, as JSON diagnostics; `lane check
  --checks none --main <procedure>` reports the same without building.
  "Unproven" is exactly what the listing's catalogue counts as kept
  (`CHK-...` failure paths, and `STOP-...` statements that stop every
  time), except a failure from outside the program (LN-223): an outcome
  (`open_file`, `read_chunk`, `write_file`) hands it to the program,
  which handles it, so it counts as nothing, and a built-in that stops
  the program on one (`read_file`, `file_length`, `argument` past 65,536
  bytes) is refused once per call (L0872), naming the outcome to use
  instead. A proven build also proves every proof line written (LN-552,
  12.1): each `-- requires` at each call it compiles (L0909), each
  `-- ensures`, loop line, and predicate (L0917), and it needs
  `-- derives` on each public routine of a package (L0916). It has no
  code for proof lines (LN-150), so it differs from a development build
  in exactly that: the checks of the proof lines, which a development
  build runs (R110, LN-542); every other instruction is the same. Compared: Ada keeps its checks unless
  `pragma Suppress` removes them unproven, and SPARK proves the absence
  of run-time errors with GNATprove before they may go; Rust keeps
  overflow checks in debug builds and drops them silently in release
  ones. Lane never drops a check silently: a proven build is the
  development build, accepted only when nothing is left to drop.
- Targets, most popular first:
  1. x86-64 (host): Windows and Linux in stage 0 (13.7)
  2. ARM Thumb-2: a bare-metal Cortex-M4 in stage 0, `--target
     cortex-m4` (13.7, LN-1879)
  3. AArch64
  4. TriCore
  5. PowerPC
  6. RISC-V

  WebAssembly is a target too, `wasi-wasm32` in stage 0: `lane build
  --target wasi-wasm32` writes a module for WASI preview 1 that runs
  under wasmtime and in a browser, `lane run --target wasi-wasm32` runs
  it, and a bakery `target` block can name it (13.13). FPGA logic is a target by
  direct synthesis: `lane fpga` writes Verilog for a pure function,
  straight from the IR (13.12, LN-890).
- Self-hosting: Stage 1 is written in Lane and compiled by stage 0.
  Stage 2 must reproduce Stage 1's output byte for byte. Diverse
  double-compiling addresses "trusting trust". The plan, its subset,
  milestones, and estimates are in [self-hosting.md](self-hosting.md);
  milestone 1, the lexer, is built in `language/stage1/` and gives the
  same tokens as stage 0 on every `.lane` file in the repository.

### 13.1a Native optimisation rules (implemented in stage 0)

Native code is the templates of the IR's instructions (13.11) shaped by
six fixed rules, and nothing else (LN-831). Each rule is decided from
the IR and the slots' types alone, the same way for every program, so
the same input gives the same bytes. None changes what a program
computes, the order it evaluates and stores in, or which run-time checks
it keeps: a check is left out only where the IR says so (R100, R110),
and every check the IR keeps is still compiled, in its place. Floats are
not touched: each float operation is the template's SSE2 instruction,
in the source's order (no fused multiply-add, no reassociation). Every
instruction is still listed under the source line it was compiled for
(`lane build --listing`); the rules change which instructions a
template is made of, never where they come from. The VM and native code
must agree on every test program, every Advent of Code day and the
random programs (`native/agree.rs`, `fuzz/`), and the disassembler
(`native/disasm.rs`) decodes every form the rules use.

1. **Scalar locals in registers.** A local slot whose every instruction
   is a `load`, a `store`, a scalar `declare`, or its restart counter's
   reset and step, and whose type is a single value (a whole number,
   float, flag, character, bit pattern, byte or choice), may live in a
   register instead of the frame. Each such slot weighs 16^d for every
   instruction that names it, d being the number of loops (backward
   jumps) around that instruction; the four heaviest get r12, r13, r14
   and r15 in that order, ties going to the lower slot. A function saves
   the ones it uses in its frame on entry and puts them back before it
   returns (`FRAME-ENTER`, `FRAME-EXIT`); a scalar parameter given one
   is loaded into it on entry. No template uses these registers, and the
   routines that do (`read_file`, a collection's search) save them
   first. `low__count_i := low__count_i + 1__count_i;` is then `mov rax,
   r12`, `mov rcx, 0x1`, `add rax, rcx`, `mov r12, rax`, with no memory.
2. **Operands read where they are.** The right operand of a binary
   operator that is a literal, `first`, a package-level constant given by
   a literal (rule 3), or a variable's single value is read straight
   into rcx after the left operand, instead of the left operand waiting
   in a temporary while the right one is evaluated. The order of
   evaluation is unchanged: nothing is evaluated in between. A
   variable's value as an index, or as the value stored into an
   element, is read where it is when the bounds are checked, when it is
   a literal or a local variable: an expression never assigns a local
   variable, so nothing evaluated meanwhile can change it (a procedure
   may assign a package-level variable, which is therefore not read
   late).
3. **Package-level constants given by a literal.** A package-level value
   declared once, with a single literal (a whole number, float, bit
   pattern, flag or character), before the package initialization's
   first call, and stored into nowhere else, is used inside functions as
   the literal itself (`mov rcx, 0x8`), not loaded from static memory.
   The initialization still stores it.
4. **Comparisons jump on their flags.** An arm's condition, a guard, or
   `leave`/`restart ... if` whose condition is a comparison of two
   single values (not floats, records or arrays) jumps on the compare's
   own flags (`cmp rax, rcx` then `jge`), instead of making the flag 0
   or 1 in rax and testing it. For MC/DC on object code
   (certification.md 1), the condition's value point is then the
   compare, and its decision's use the jump right after it.
5. **Array indexing.** When the bytes per step of an indexed dimension
   are known when compiling and are 1, 2, 4 or 8, the element's address
   is one `lea` with that scale (`lea rax, [rbp+rdx*8-0x170]` for an
   array in the frame), not a multiply and an add. When the bounds are
   checked straight after the indices are evaluated (a read, or a store
   whose value is read where it is), the last index stays in rax
   instead of a temporary. A stored element's address waits in r9 while
   the value is checked, not in a temporary.
6. **A shift by a literal.** `x >> 1` and `x << 4`, whose amount is a
   literal, shift by that amount in one instruction (`shr rax, 1`, then
   the width's mask); an amount of the width or more gives 0 with no
   shift. The negative-amount check is still compiled when the IR keeps
   it (LN-832).

What the rules don't do: keep a value in a register across a call (the
caller's are saved by the callee), keep temporaries other than these in
registers, reorder, combine or remove operations, move code out of
loops, unroll, inline, or change the frame's layout beyond the saved
registers. Each would make the listing harder to read against the
source, and none is needed yet (LN-834). Compared: GCC and Clang at
`-O1` already do all six and much more (global register allocation,
common subexpressions, loop transformations), which is why object-code
verification of their output is a project of its own; Ada projects at
DO-178C Level A commonly build with GNAT at `-O0` or `-O1` and verify
the object code against the source by review. CompCert allocates
registers with a verified (translation-validated) allocator. Lane's
rules are closer to `-O0` with a register for each hot variable: small
enough to be reviewed as templates, and each shows in the listing. A
project that wants the templates with none of the rules is a question
for the owner (LN-833).

### 13.2 Build: the bakery (R34, R45)

- A project is a folder with a bakery (manifest) at its root, plus its
  `.recipe` files. `lane build` derives the package graph from explicit
  imports. The bakery is a file named `lane.bakery`, found by searching
  upward from the program's folder. An empty bakery, or one of only
  comments, is valid: every key has a default (zero configuration).
- No build scripts and no code execution at build time. Builds are
  reproducible bit for bit, and input hashes feed the DO-178C
  configuration index.
- **Syntax (LN-520, implemented in stage 0, `bakery.rs`).** Blocks of
  `key: value` pairs, read by Lane's own lexer: a block is its kind, its
  name (none for `limits` and `lints`), and its pairs, one per line, each
  with a comma, the closing `}` on its own line (L0603). A value is text
  in quotes, a whole number, `true` or `false`, or a name. There are no
  expressions and no constants, so the bakery holds data and can't
  become a build script. A misspelt kind or key names the nearest
  (L0883); each value is checked against its key (L0884). The grammar is
  `grammar.md` 5.

  ```
  // lane.bakery: the root of flight_log.

  project flight_log {
      version: "1.4.0",
      lane: "0.0.1",
  }

  // Great-circle distances.
  dependency geodesy {
      version: "2.1.0",
      sha256: "5c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e485c1f0e7a9b3d2e48",
      url: "file:../geodesy",
  }

  // Kept to compare with results certified on 1.9.3 (LN-470).
  dependency geodesy_1_9 {
      copy_of: geodesy,
      version: "1.9.3",
      sha256: "0e3b7712fa58c9d10e3b7712fa58c9d10e3b7712fa58c9d10e3b7712fa58c9d1",
      directory: "vendor/geodesy_1_9",
  }

  format money {
      base: 10,
      places: 2,
      grouped: true,
  }

  // A Linux server: an x86-64 processor, Linux, and ELF files.
  target server {
      system: "linux-x86-64",
      memory__mebibytes: 1_024,
      stack__kibibytes: 8_192,
  }

  program tools::compare_routes {
      main: compare_routes__compare_status,
  }

  limits {
      nesting: 64,
      dimensions: 3,
  }

  lints {
      cyclomatic: 10,
  }
  ```

  Compared: Cargo and Alire write TOML, npm JSON (no comments, every key
  quoted), Go `go.mod` with a tiny grammar of its own, and Zig
  `build.zig.zon`, a subset of Zig read by Zig's own parser. Lane takes
  Zig's one lexer for code and manifest and Go's one shape for
  everything, and keeps Lane's layout rules.
- **`project`** names the project, its `version` (three whole numbers,
  what a dependency on it pins), and `lane`, the exact Lane version it
  is built with (LN-523). Another Lane warns in a development build and
  is refused in a proven one (L0887). Go's `go` line, Cargo's
  `rust-version`, and Zig's `minimum_zig_version` are minimums; Lane's is
  exact, for the configuration index.
- **`dependency`** pins another project by its full, exact `version` and
  its `sha256` (R119, LN-521, LN-522). Its files are copied into this
  project and kept under version control: `dependencies/<name>/` unless
  `directory` says otherwise. **`lane fetch`** is the only step that reads
  from outside the project: it copies each dependency from its `url` (a
  folder, or a `file:` URL, relative to the root; over the network is not
  built yet, LN-661) and writes each hash into the bakery. Every build
  reads the copy, never the network, and checks that its bakery names the
  package and version pinned here (L0885) and that its files hash to the
  pinned hash (L0886). The hash is SHA-256 over the files in the order of
  their paths: each file's path, a zero byte, its length in 8 bytes, and
  its contents, leaving out names that start with `.`, with line ends
  hashed as line feeds so Windows and Linux checkouts agree. There is no
  lock file. Compared: `go mod vendor` and `cargo vendor` copy
  dependencies into the project, and keep hashes in `go.sum` and
  `.cargo-checksum.json`; Zig keeps the hash in the manifest, as Lane
  does, and `zig fetch --save` writes it.
- **One version of each package (LN-470).** A build is flat: every
  dependency of a dependency is pinned in the root bakery too, by the
  name its dependent uses, at the same version; two versions of one
  package are refused with both requirements named (L0847, 13.3). A
  second copy has `copy_of`, the package it copies, and a name and
  folder of its own; it may be edited, so its hash is its own.
- **`format`** declares a named format (LN-236, LN-237), which a hole
  names as `{x:money}` (LN-484, 10.3). Its keys are a closed set, each
  optional with its default; an unknown key is L0883, a wrong value
  L0884:

  | Key | Values | Default |
  |---|---|---|
  | `base` | 2, 8, 10, 16 (hex in lower case; a negative number keeps its `-`, `-ff`); 10 with `places` or `unit` | 10 |
  | `places` | 0 to 18 digits after the point; base 10 only | a float: every digit of its exact value; a whole number: none |
  | `rounding` | R25's five: `toward_negative`, `toward_positive`, `toward_zero`, `away_from_zero`, `nearest_even` | none: required wherever digits are cut (L0342), and refused where nothing can round |
  | `grouped` | `true`: `_` groups (a decimal number of five or more digits by threes, five or more places by threes from the point, hex and binary of more than four digits by fours, octal of five or more by threes); R105's literals group a decimal from four digits, so a four-digit number shown grouped doesn't read back (LN-1430) | `false` |
  | `separator` | what goes between groups, with `grouped: true`: `"_"`, `","`, `"'"`, or `" "`; other than `_`, base 10 only, and the places aren't grouped (LN-961) | `"_"` |
  | `width` | 1 to 1000: the least characters, padded with spaces; nothing is cut | as wide as needed |
  | `align` | `left`, `right` in the `width` (it needs one) | right for a number, left for a character or text |
  | `sign` | `negative` (only `-`), `always` (`+` before zero and positive numbers) | `negative` |
  | `digits` | 1 to 64: the least digits before the point, filled with zeros after the sign | 1 |
  | `unit` | a unit a recipe declares: a whole number converts to it first, exactly or by `rounding` (R25) | the value's own unit |

  `labelled` (the unit's label) waits for unit labels (LN-965). A
  project's formats apply only to its own packages; a dependency's holes
  use its own bakery's (LN-526).

  **The separator (LN-961).** `grouped: true` alone writes `_`,
  `1_234_567.89`, so the text reads back as a Lane literal, but for a
  number of four digits, which it shows as `1234` where R105 writes
  `1_234` (LN-1430). A report
  for people names another: `format report {` with `grouped: true,` and
  `separator: ",",` gives `1,234,567`. The choice is a closed set of
  four, each one ASCII character, chosen for what reports use and what
  can't be mistaken for part of a number: `_` (Lane, Python's `{:_}`),
  `,` (English, Python's `{:,}`), `'` (Swiss, and C++14's digit
  separator), and a space (SI and ISO 80000 write a thin space; a plain
  one is the ASCII stand-in). Refused, by L0884: `.`, since Lane's
  decimal point is always `.` and `1.234` would then read as either a
  thousand and more or one and a fraction; any digit, letter, sign, or
  other character, which could be read as part of the number; text of
  more than one character, or none; a `separator` without `grouped:
  true`, which has nothing to separate; and a separator other than `_`
  with `base` 2, 8, or 16, since hex and binary group by fours with `_`
  only, as Python allows only `_` with `x` and `b`. Other than `_`, the
  places after the point are not grouped (`1,234.56789`), as Python,
  Java and C write them; `_` keeps R105's groups on both sides. No
  locale is read, ever: the separator is in the format, so the text is
  the same on every machine (proposal 2.1). Compared: C's `%'d` and
  Java's `DecimalFormat` take the separator from the locale, a hidden
  global that changes output from one machine to the next; Python names
  it in the format, from two (`,` and `_`); Rust has none; Ada's
  `Put` has none, though its `Text_IO.Editing` pictures can place one.
  Compared: Python's format specification (`{x:>12,.2f}`) and Rust's
  (`{x:>12.2}`) are codes inside the literal; C's `printf` codes are
  positional and unchecked; Java's `DecimalFormat` is a pattern
  (`#,##0.00`) with a `RoundingMode`; Ada's `Put` takes `Fore`, `Aft`,
  and `Exp` as named parameters at each call; Fortran declares a
  labelled `FORMAT` once and names it, as Lane does, with words.
- **`target`** names a `system` (`windows-x86-64`, `linux-x86-64`), its
  static `memory__mebibytes` (1024 by default, at most 1536, the native
  back end's largest object), and its `stack__kibibytes` (LN-524,
  LN-525). `--target server` picks a block by name; `--target
  linux-x86-64` a system with its defaults; without `--target`, the
  first block for the system the compiler runs on, or that system's
  defaults (LN-671). Every array must fit in the target's memory, at 8
  bytes an element (L0871; LN-667 for records and the whole program), and
  `lane build` refuses a program whose computed stack doesn't fit
  (L0888): every routine's frame along the deepest chain of calls, with
  a recursive cycle counted at its stated depth (6.1b). The main
  procedure's locals are not on the stack: nothing calls it (L0640), so
  they are static memory (LN-1125, 7.5).
  A WebAssembly target names `system: "wasi-wasm32",` (LN-2031): the
  program is checked as for the machine running the compiler,
  `memory__mebibytes` bounds the module's memory (L1461), and
  `stack__kibibytes` is the call stack the engine gives the module
  (512 by default, wasmtime's own), which the compiler's bound of the
  module's deepest stack must fit (L1460, LN-2034). `lane build --target
  web` and `lane run --target web` build the module for such a block,
  and `lane run` runs it under a WASI engine with that stack (13.13).
  A target for a chip names its target file instead, `chip:
  "chips/demo_mcu.target",` (a path from the root), and needs no
  `system`; a program names the target it runs on, `target: brake_ecu,`
  in its block, when it has devices (11.3, LN-560, LN-1870). `lane build
  --target brake_ecu` builds for the chip when its core is a Cortex-M4,
  placing the program in the chip's regions; `--target cortex-m4` builds
  for a Cortex-M4 with a default memory map (13.7, LN-2001).
- **Profiles (LN-524):** two only, development (the default) and proven
  (`--checks none`, R115). A profile never changes what a program means, so
  there is no `profile` block. Cargo and Alire allow named profiles that
  change compiler switches; Lane has none to change.
- **`program`** is named by its file's path from the root, with `::`
  between folders (`program tools::compare_routes` is
  `tools/compare_routes.lane`, LN-527), and names its `main` procedure
  (R45, K10), or, for a program with tasks, its `clock` (below). A
  folder or file named by digits alone is a part of the path as it is
  (`program 2026::day07` is `2026/day07.lane`, LN-666): the path names
  files, and the digits are a name there, not a number, so how code
  groups a number's digits doesn't apply to them; `2_015` and `0x7DF`
  are no folder's name.
  **Starts (LN-1107).** A program's other starts have short names:
  `main_<name>: <procedure>,` is a start, and `test_<name>:
  <procedure>,` a start that is a test. `--main <name>` runs the start
  of that name, else the procedure of that name; `main` is what runs
  with no `--main`. A block may name only tests (`test_check:
  check__verdict,`), with no `main`. Each start is a procedure of the
  file where a program may start (L0623), and its short
  name is a word with no unit, no other start's and no other routine's
  (L0884, L0895). An Advent of Code day:

  ```
  program 2026::day07 {
      main: solve,
      main_example: example,
      test_check: check__verdict,
  }
  ```

  **`lane test`** runs the project's tests on the VM: every `test_`
  start, and a test program's `main` and `test_` scenarios (LN-1265).
  A test passes when it ends normally with exit code 0 (its status's
  code, R122, or 0 with no status); each runs in its file's folder
  with no arguments and nothing on standard input, and what it writes
  is shown only when it fails. With no path it runs the whole
  project's, with files or folders only theirs; a path that holds no
  test is an error, so a misspelt one never passes. It exits 1 when a
  test fails. Compared: Cargo builds each `[[bin]]` (found in
  `src/bin/` by default) and `cargo test` runs the `#[test]` functions
  and `tests/` programs it finds by name; Go runs a package's
  `TestXxx` functions from its `_test.go` files; npm runs the one
  command `scripts.test` names; GNAT's project file lists its mains
  (`for Main use (...)`) and tests are a separate harness
  (`gnattest`). Lane takes Cargo's and GNAT's list of programs and
  their starts, written in the build file, and Go's pass-or-fail by
  exit status, but finds nothing by its name: a test is a start the
  bakery calls one, as the main procedure is (R45).
  A test program names the program with tasks it `tests` and its scenario as
  its `main` (`program idle_speed_test {` with `tests: idle_speed,` and
  `main: idled,`, 11.1, LN-1265); it has no clock of its own (L0883),
  and what it tests has one (L0884).
  `lane run`, `check --checks none`, and `build` start there unless `--main`
  says otherwise; a block whose file doesn't exist is L0889. Packages
  have no program block.
  **One program per file (LN-665, decided).** Since a block is named by
  its file, a file holds one program. Two programs that share code are
  two files, and the second imports what it shares from the first,
  whose `.liner` lists it: coreutils' `[`, which no file can be named,
  is `bracket.lane` (`program bracket`, start `bracket__test_status`),
  importing `evaluated__test_status` from `test`, and the build script
  names its executable `[`. (A `file` key that let a block name a file
  other than its own was option (b), not taken: one rule, and a
  program's name always says where it is, as Cargo's `[[bin]]`
  defaults to `src/bin/<name>.rs` and Go's one `main` package per
  folder.)
- **Tasks (LN-500 to LN-512, 11.1).** A program with tasks names its
  `clock` in its block instead of a `main` (its entry points are its
  steps). A project may hold several, two ECUs' programs for one
  vehicle (LN-1261): each `task`, `interrupt`, `health`, `shared`,
  `channel`, and `device` block names the program it belongs to, `program:
  idle_speed,` (a path, `program: ecus::brake,`, for a program in a
  folder), and names are each program's own, so two programs may each
  have a task `sensor`. `lane run`, `lane timing`, and `lane check` take
  the program whose file they are given. A time
  is a named number of a unit the recipes declare that converts exactly
  to the clock's, `every: 10__milliseconds_i,` (LN-1260, L0314, L0863).
  The scheduling words (`task`, `interrupt`, `step`, `initial`,
  `every`, `separation`, `deadline`, `budget`, `vector`, `clock`,
  `core`, `health`) are reserved in the bakery and name no block
  (LN-512); there is no priority to write (LN-506), only `above` for
  two of one deadline (LN-1512), and `core` waits for multicore.

  ```
  program idle_speed {
      clock: release_microseconds,
  }

  // Written by the sensor's hardware: on the VM, by the test program.
  shared raw_speed__rpm_i_shared {
      program: idle_speed,
      initial: 0,
      outside: true,
  }

  channel faults__fault_event_channel {
      program: idle_speed,
      capacity: 4,
  }

  task throttle_actuator {
      program: idle_speed,
      step: moved__throttle_servo,
      initial: SERVO_START__THROTTLE_SERVO,
      every: 10__milliseconds_i,
      offset: 5__milliseconds_i,
      deadline: 10__milliseconds_i,
      budget: 100__microseconds_i,
  }

  task fault_logger {
      program: idle_speed,
      step: logged__fault_log,
      initial: EMPTY__FAULT_LOG,
      on: faults__fault_event_channel,
      separation: 1__milliseconds_i,
      deadline: 1__milliseconds_i,
      budget: 50__microseconds_i,
  }

  interrupt overspeed_switch {
      program: idle_speed,
      step: tripped,
      vector: exti3,
      separation: 500__microseconds_i,
      deadline: 200__microseconds_i,
      budget: 5__microseconds_i,
  }
  ```

  A task is periodic (`every`, first released at `offset`) or released
  `on` a channel, at least `separation` apart; an interrupt has a
  `vector` and a `separation`. Each time is a named number,
  `every: 5__milliseconds_i,`. Each has a `step`, its `initial` state
  if the step has one (a constant of the program, a named whole number,
  `0`, or a flag), a `deadline`, and a `budget`. A `shared` value has its
  `initial`, a `channel` its `capacity` (1 to 65,536); either may be
  `outside: true` (LN-1262). A `health` block, at most one per program,
  declares the health step: an event task's keys but `on`, and the
  `capacity` of its fault channel (LN-1300):

  ```
  health monitor {
      program: idle_speed,
      step: handled__health_log,
      initial: HEALTHY__HEALTH_LOG,
      capacity: 4,
      separation: 1__milliseconds_i,
      deadline: 1__milliseconds_i,
      budget: 20__microseconds_i,
  }
  ```

  The form is L0883, the values L0884 (a block naming no program with a
  `clock`), and the wiring against the program L0856 to L0859 and L0863.

  Others put several ECUs or partitions in one project this way:
  AUTOSAR configures each ECU apart (its own OS tasks and RTE, from an
  ECU extract of the system description, whose mapping assigns each
  software component to an ECU); ARINC 653's configuration nests each
  partition's processes and ports inside its `Partition` and joins ports
  of two partitions in a separate connection table; Simulink keeps one
  model per ECU, referenced from a top model. Lane names the program in
  each block (nesting the blocks was the other option): the bakery keeps
  its one shape, `kind name { key: value, }`, and a block's owner is
  written where the block is, as AUTOSAR's mapping names each
  component's ECU. Each program's connections are its own; one the world
  outside writes is `outside: true`, and one another program writes is
  joined to it by a `link` block (LN-1360), as ARINC 653's connection
  table joins two partitions' ports.
- **Timing (LN-510, 12.3).** A `target` block may give the timing model
  `lane timing` uses: `cycles_per__<unit>`, its core's cycles in one unit
  of time the recipes declare (L0876 if it isn't one; a speed, not a
  time, so its key names the unit, LN-1260), and
  `cost_<opcode>`, any IR opcode's cycles, and `budget_<function>`, a
  time a function must fit on this chip (LN-1315), written as a task's
  budget is, a named number (`budget_filtered__rpm_i: 50__microseconds_i,`;
  the unit in the key, `budget_filtered__rpm_i__microseconds: 50,`, is
  L0314, LN-2354). A target with a timing model needs no `system`: Lane
  analyses it, and `lane build --target` refuses it until Lane has a back
  end for its core (LN-1306).

  ```
  target ecu {
      cycles_per__microseconds: 100,
      cost_div: 40,
      budget_filtered__rpm_i: 50__microseconds_i,
  }
  ```

  A task's budget stays in its block, chip-independent in the sense that
  the kernel enforces it on every target; a function's budget belongs to
  one chip, so it lives in that chip's target block (LN-510), as an
  AUTOSAR timing extension gives a runnable an execution time per ECU
  configuration, not in the component's code.
- **`limits`** sets the parser's `nesting` (256 by default, up to 4096),
  the `operators` in one expression (10,000, up to 100,000), and an
  array's `dimensions` (8, at most 8), for every file of the build
  (LN-525, LN-582; L0120, L0121, L0870). The ceilings are what the
  compiler's own stack holds; more than the defaults is for generated
  code. A dependency's `limits` are ignored, as Cargo ignores a
  dependency's profiles.
- **`lints`** sets the HIS complexity thresholds: `cyclomatic` (10),
  `statements` (50), `parameters` (5), and `context_depth` (4) (LN-528).
  Stage 0 reads them; the lint itself is not built yet (LN-662).
- **Not in the bakery:** recipes (they apply by folder), encodings and
  commands (recipes), and default formats (a plain `{x}` always means
  the same).
- **Migration.** `language/stage0/tools/migrate_bakery.sh` turned the
  comment-only bakeries into this form: it keeps their comments and adds
  a `project` block and, for coreutils, a `program` block per tool. The
  Advent of Code bakery has a block per day (`program 2015::day07 {`),
  with its starts by short name (LN-666, LN-1107), and `new-day.sh`
  adds each new day's.
- Declarative escape hatches, not built yet:
  - variants, by package substitution at `.liner` boundaries (a test
    program, which adds a file to a program with tasks and replaces no
    body, is built: `tests:` below, LN-1265);
  - workspaces;
  - target files (memory map, partitions, timing model).

  Generated sources are produced by an explicit separate step and
  checked in.

### 13.3 Packages and imports (R26, R43)

```
use lib geodesy::distance { great_circle__nautical_miles_q };
use local flight::control::pid { update };
```
- `use` lines come first in a file, before everything else (L0840), so
  there are no conditional imports.
- **Renaming an import (R119, LN-668).** An item may take a new name in
  the importing file: `use local common::parsing { line_length__count_i
  as width__count_i, TEXT_LIMIT__COUNT_I as LIMIT__COUNT_I };`. The new
  name is the item's only name in that file: its old one is not declared
  there (L0605 says what it is imported as), so the file may use it for
  something of its own. `as` renames only the part before `__`, so the
  unit a reader sees is the item's own, and keeps the kind of name, a
  constant's capitals and a routine's lower case; a new name with
  another unit, in the wrong case, or the same as the old is L0260. The
  clash and unused-import rules (L0846, L0845) read the new name. A
  module may rename what it imports too; in the merged program every
  call reaches the one item. A type may be renamed too (LN-1340), `use
  local common::parsing { text_span as span };`, and since its name is in
  every value's name, every routine that gives one, every collection of
  it and every member of a choice, the file then writes the new name in
  all of them: `first__span`, `parsed__span`, `spans__span_queue`,
  `PARK__GEAR` after `gear_state as gear`. Before anything reads the
  file, each such name is mapped back to the type's own name, token by
  token (`type_alias.rs`), so the file is checked, and merged, as if it
  had written the type's own name, and the program has one type with
  one name; the `use` line loses the type's `as`, and so does an item
  whose new name differs only by the type (`parsed__text_span as
  parsed__span`). The type is found in its module's `.liner`, read on
  its own before the module is loaded. A new name with `__`, the type's
  own name, another type's new name, or a type the file's recipes
  declare is L1384. A unit is not renamed (L0260): it is written in
  full, with its letter, in every number's name. Messages about the
  file name the type by its own name (LN-2209). Two versions of one package are LN-470's: a
  second copy is a dependency with `copy_of` under its own name, and
  `as` renames an item the two copies share. `as` is a source
  keyword, reserved everywhere (K11). Rust (`use a::b as c;`), Python
  (`from a import b as c`), and Ada (a renaming declaration, `function
  C renames A.B;`, or for a type a subtype, `subtype Span is
  Parsing.Text_Span;`) rename one item the same way; none of them keeps
  the unit, which Lane's names carry, so none renames anything else
  with a type.
- **A name qualified by its module (LN-006).** In an expression, an
  imported name may follow the path of its module and `::`:
  `parsing::line_length__count_i(line__text)`,
  `common::parsing::TEXT_LIMIT__COUNT_I`, a procedure call
  `parsing::greet();`. The path is the end of the module path of one of
  the file's `use` lines (a library's too: `distance::` or
  `geodesy::distance::`); none is L1381, two are L1382, and the longer
  path tells them apart. The item is still listed on that line, by its
  name in the file (its new name after `as`): otherwise L1383. A
  qualified name means exactly the name alone: the parser keeps the
  item by its own name, and only the path is checked, so the merged
  program and every engine are unchanged. A hole takes no path
  (`{width__count_i}`; LN-2207). The lexer reads `::` with no space as
  one symbol, which `use` paths and the bakery's program paths share.
  Rust (`use common::parsing;` then `parsing::f()`) and Ada (`with
  Parsing;` then `Parsing.F (X)`) import the module and reach any public
  item through it; Lane keeps its list of items (R26), so the path is a
  reminder of where a name comes from, never a way in.
- `lib` and `local` are distinct namespaces. Paths are root-relative:
  `use local flight::control::pid` reads `<root>/flight/control/pid.lane`
  (the body) and `pid.liner` (the spec) from the project root, the
  folder holding the bakery (13.2; none found is L0841, a missing file
  L0842).
- `use lib geodesy::distance` reads the package `distance` of the
  dependency `geodesy`, which the root bakery pins by version and
  content hash (13.2): `distance.lane` and `distance.liner` in its folder
  (`dependencies/geodesy/`). The first word is the dependency's name in
  the bakery, the rest the package's path in it; a name the bakery doesn't
  pin is L0842. Inside a dependency, `use local` reads from the
  dependency's own root, and `use lib` names the root bakery's
  dependencies: a build is flat. A dependency's packages are named
  `geodesy::distance` in messages and in the merged program. The word is
  package (LN-473); the keyword stays `use lib` for now.
- A type or unit that a dependency's signature names is declared in
  the dependency's `.liner`, and the importer lists it (LN-664, below):
  `use lib geodesy::distance { great_circle__nautical_miles_q,
  nautical_miles };`. The importer reads none of the dependency's
  recipes.
- **One version of each package (LN-470, decided).** A program holds one
  version of a package. When two packages need different versions of a
  third, the build stops and names both requirements; nothing is chosen
  silently. The developer resolves it, in this order:
  1. find versions of the two packages whose dependencies agree (often a
     newer release of the one that asks for the older version);
  2. in a pinch, open one of them and change the version it asks for,
     and check that it still builds and passes its tests;
  3. last, vendor a second copy of the third package under another
     name (`dependency geodesy_1_9 {` with `copy_of: geodesy,` and its
     own `directory`), and import that copy by its own name (`use lib
     geodesy_1_9::distance`), so its types are visibly different from the
     first copy's and the two can't be mixed.

  Stage 0 checks it in the bakery (L0847): every dependency a dependency
  pins must be pinned in the root bakery by the same name at the same
  version, and the error names both requirements and these steps.
  Compared: npm installs both versions side by side without saying so;
  Cargo links both and lets their types clash where they meet (`expected
  struct X, found struct X`); Go modules and Maven pick one version for
  the developer; Alire refuses, as Lane does. Lane picks none and hides
  nothing.
- Every imported item is listed: no wildcards (L0840). Each listed item
  must be public, and is imported once (L0843).
- No cycles (L0844 names the cycle, `a.b -> c.d -> a.b`). Unused imports
  are errors (L0845). An imported name may not clash with a name the
  file declares or imports from another package, in any case (L0846).
- Proposed: criticality-aware imports, i.e. no lower-assurance code in
  higher-criticality packages without a justification.
- Each package has a `.liner` spec and a `.lane` body. The spec lists the
  public items: constants with their values (declared only there; the
  body uses them), the signatures of functions and procedures with
  their proof lines (`-- requires`, `-- ensures`, `-- derives`,
  12.1), exactly as the body writes them, and the types and units they
  use (below). A signature without proof
  lines ends with `;`, otherwise its last proof line's `;` ends it:
  ```
  constant LINE_CAPACITY__COUNT_I := 96;
  function digit_value__count_i(symbol__character)
  -- requires (symbol__character >= "0") and (symbol__character <= "9");
  function line_length__count_i(text__text[]);
  ```
  The compiler checks that the body defines every listed function and
  procedure with the same parameters (their dimensions' names too,
  R56) and contracts (L0848). Everything else in the body is private.
  Dependents compile and prove against the spec only: stage 0 checks
  each package once, on its own, and an importer sees only the
  signatures.
- **Shared constants (LN-340).** A `.liner`'s constants are the
  package's public constants: its body and its signatures use them, and
  an importer lists the ones it uses like any other item and uses them
  anywhere a constant goes, in sizes, ranges, and contracts too: `use
  local common::parsing { TEXT_LIMIT__COUNT_I, line_length__count_i };`.
  A constant array keeps its dimensions' names. So a limit that two
  packages or a package and its importers share is written once, in the
  `.liner`. Compared: Ada's package specifications declare public
  constants the same way, and C shares them through a header's
  `#define` or `extern const`. A recipe still can't name a constant, so
  a record's sizes and ranges are still restated where code needs them
  (LN-370).
- **Types across the boundary (LN-664, decided).** A package's `.liner`
  may declare the records, choices, outcomes, named text types, and
  units its public items use, written as in a recipe, and the
  encodings of the choices it declares (below). They are public: the body sees them as it sees its
  recipes', and an importer lists the ones it needs in its `use` line,
  by name, like any other item:
  ```
  // dependencies/geodesy/distance.liner
  unit nautical_miles;
  record fix {
      north__nautical_miles_q range 0.0 .. 10_800.0 delta 0.1;
      east__nautical_miles_q range 0.0 .. 21_600.0 delta 0.1;
  }
  function great_circle__nautical_miles_q(from__fix, to__fix)
          range 0.0 .. 10_800.0 delta 0.1;

  // app/route.lane
  use lib geodesy::distance { great_circle__nautical_miles_q, fix, nautical_miles };
  ```
  An importer then holds the result in its own `leg__nautical_miles_q`
  without reading the package's recipes. It must list every type or
  unit an item it imports names (a signature's parameters and result,
  a constant, a record's fields, an outcome's payloads, the units a
  unit is defined from), or else read the recipe that declares it, so
  both sides mean the same type (L0849, whose help gives the `use` line
  to write, naming the package whose `.liner` declares it even when it
  reaches the importer through another package). A listed type is used
  when a name in the file or an item it imports relies on it, else
  L0845.
  Types are named in values (`leg__nautical_miles_q`), so they can't
  be qualified by package as Ada's `Geodesy.Distance` is: a type name
  means one type in a file. A listed type that a recipe the importer
  reads declares too is L0846, whose help says to drop one declaration
  if they mean the same or rename one if they don't. A package's
  internal types may still come from its own recipes, which only it
  reads; stage 0 merges every package into one program (below), so an
  internal type, or a `.liner` type the program doesn't list, may not
  share a name with one of the program's (L0849).
  Compared: Ada declares a package's public types in its specification,
  as Lane now does in the `.liner`, and qualifies them by package; C
  shares them through a header every user includes; Rust exports them
  with `pub` and the user imports them by path (`use geodesy::Fix;`),
  as Lane's `use` line lists them. Shared types in a package of their
  own (LN-664's option c) still work: a package whose `.liner` holds
  only types, and whose body is empty.
- **A choice's encoding goes with it (LN-1161).** A `.liner` may hold
  the encoding of a choice it declares, beside the choice:
  ```
  // common/answers.liner
  choice verdict {
      PASSED__VERDICT,
      FAILED__VERDICT,
  }
  encoding verdict exit_code {
      PASSED__VERDICT := 0,
      FAILED__VERDICT := 1,
  }
  procedure verdict__verdict(passed__flag);

  // a program
  use local common::answers { verdict__verdict, verdict };
  ```
  An importer that lists the choice gets its encodings with it, so a
  `check` start that gives `verdict` exits with its codes, and a
  program that doesn't import it gets neither (an encoding in a recipe
  at the project root would name a choice some programs don't have).
  Only the package that declares the choice encodes it: an importer's
  recipe that encodes it is L0280, so every program that uses it gets
  the same codes, and a `.liner` encodes only the choices it declares
  (L0280). A record's bit encoding (5.9) stays in a recipe. Compared:
  Ada puts a representation clause in the package specification
  beside its type, and Rust's `#[repr]` sits on the enum, so both travel
  with the type, as this does; C has no encoding apart from the type.
  The Advent of Code project keeps `verdict` and its exit codes in
  `common/answers.liner` this way.
- **Units** come from recipes, or from a `.liner` as above; an imported
  function keeps its units, which are in its names (R66).
- **Running (stage 0).** The program and every package it imports are
  merged into one program: packages first, a package before its importers;
  items the program imports keep their names, and every other package item
  is renamed `package:name` (`common.parsing:helper__count_i`), which no
  Lane name can spell. The VM and the native back end then run one
  ordinary program, and `lane build` links everything into
  one executable. Every span records its source file, so diagnostics at
  compile time and at run time name the right file.
- In practice (AoC, `projects/advent-of-code/`): one `lane.bakery` at the
  top, the shared parsing helpers in `common/parsing.lane` and
  `common/parsing.liner`, and MD5 in `common/md5.lane`, imported by each
  day that uses them (29 helper copies and a second MD5 removed; 2015
  README, finding 40).

### 13.4 Interoperability with C (R35, R54)

**C calls Lane (R54, LN-023; built in stage 0 for x86-64 Windows and
Linux).** A package's `.liner` says what C may call:

```
lane build thermostat.lane --library [--target linux-x86-64] [-o thermostat.o] [--header thermostat.h] [--checks needed|all|none]
lane header thermostat.lane [-o thermostat.h]
```

`--library` checks the package's body with its `.liner`, as `lane
check` does, and writes a relocatable object, an ELF `.o` on Linux or a
COFF `.obj` on Windows, beside the body, and a C header beside the
object (`lane header` writes the header alone). The object holds the
package, Lane's runtime, and one entry point for each routine the
`.liner` lists, in its order; it imports nothing on Linux (system calls)
and only `kernel32` on Windows, and its only global symbols are the
entry points, so nothing else clashes with a name of the C program
(`native/object.rs`, `native/library.rs`, `native/codegen/export.rs`).
`projects/examples/c-interop` is a package, `thermostat`, and a C
program that calls it, `main.c`. `--checks` is as for a program
(LN-1334): `none` is a proven library, built only if every run-time
check the entry points reach is proven (L0853 lists each one that
isn't); the boundary's checks of what C passes stay in every build, as
they are the checks a proof of the body relies on. A proven library
whose entry point has a precondition is refused (L1424): a proven build
proves each `requires` at its calls, and C's calls are proved nowhere
(LN-2337).

- **Names.** Routine `gap__tenths_celsius_i` of package `thermostat` is
  `thermostat_gap__tenths_celsius_i` in C, its unit still in its name;
  record `room_state` is `thermostat_room_state`, member
  `LOW__HEATER_MODE` is `THERMOSTAT_LOW__HEATER_MODE`. The library's own
  names put `__` after the package, `thermostat__init`,
  `THERMOSTAT__OK`, which no Lane name can spell (a Lane name never
  starts with `_`). The package's file name is the prefix (LN-2333);
  `__` inside a name is legal C but reserved in C++ (LN-2326).
- **The calling convention.** Each entry point follows the target's C
  convention (System V on Linux, Microsoft x64 on Windows), saves every
  register that convention says a callee keeps, returns a status
  (`int32_t`), and gives the routine's result, if it has one, through a
  pointer passed last (LN-2321):
  ```c
  thermostat__status thermostat_gap__tenths_celsius_i(const thermostat_room_state *now__room_state, int64_t *result);
  ```
- **Boundary types**, each with a layout both sides agree on:
  | Lane | C |
  |------|---|
  | whole number (`_i`) | `int64_t`, checked against its declared range (LN-2325) |
  | fixed-point number (`_q`) | `int64_t`, its stored whole number of steps of the delta (12.50 m at `delta 0.01` is 1250), checked against its range in steps; the header states the delta and both ranges |
  | float, binary32 float | `double`, `float`, checked finite |
  | flag | `uint8_t`, 0 or 1 |
  | character | `char`, 0 to 127 |
  | bit pattern, byte | `uint8_t` to `uint64_t` |
  | member of a choice | `int32_t`, its position, with a `#define` per member |
  | record | a struct with Lane's own layout (each field at its natural alignment, as C lays it out), passed by `const` pointer; text kept in a record is `struct { int64_t length; char characters[n]; }` |
  | array or text of scalars | `const T *` and an `int64_t` length per dimension |
  | nullable value or record | `const T *`, `NULL` for null; a nullable result is `T *result` and `uint8_t *result_present` (0 for null, with the result all zeroes) |
  | array result of fixed lengths | `T *result`, a buffer C gives of the lengths the header's `#define`s state (`THERMOSTAT_SPREAD__COUNT_I_RESULT_LENGTH`), filled row after row |
  | text result, or an array result whose length is known only when running | `T *result` (`char *` for text), a buffer of the capacity the header states (`..._RESULT_CAPACITY`, the longest `return`), and `int64_t *result_length`, where the length goes |

  The header checks each record's size and every field's offset with
  the C compiler (an array of size -1 if they differ), states each
  value's range or kind in a comment, and copies each routine's Lane
  signature, its ranges and proof lines, above its prototype.
  Collections, 128-bit numbers, arrays of records or texts, named text
  types (LN-2328), and fixed-point numbers whose range or delta isn't
  written in numbers (LN-2327) don't cross yet: a routine that takes or
  gives one is refused (L1421). Nor may a library's routines use the process
  built-ins, whose process belongs to the C program (L1422).
- **Initialization.** `thermostat__init()` sets up the standard handles
  and the static data (the module-level values); every other entry point
  returns `THERMOSTAT__NOT_INITIALISED` until it has run, without running
  anything: calling before initialization is a defined status, never
  undefined behaviour.
- **Incoming values are checked** before any Lane code runs: each
  argument against its type and range, each element of an array and each
  field of a record too, each pointer not null (an array's only if its
  length isn't 0), each length not negative. The first that fails returns
  `THERMOSTAT__BAD_ARGUMENT`, with the C argument's position (1 for the
  first; an array's pointer for the array) in `thermostat__detail()`, and
  the library stays ready (LN-2323). A record (or a nullable value) is
  copied onto Lane's stack field by field over zeroes before it is
  checked, and checked there, so what is checked is what Lane reads, and
  C's padding never reaches Lane, which compares records by their bytes;
  an array is read in place for the call only (LN-2324).
  Lane keeps no pointer into C memory: it has no pointers.
- **A run-time stop** inside a call (a failed check, L10xx) writes its
  message to standard error, as a program's does, and the call returns
  `THERMOSTAT__STOPPED` with the stop's code (1040 for L1040) in
  `thermostat__detail()`. The library is then halted: every call returns
  `THERMOSTAT__HALTED` without running until `thermostat__init()` sets the
  static data up again, since the stop may have left them half changed
  (LN-2322). A failed write to standard output returns
  `THERMOSTAT__OUTPUT_FAILED` the same way. A library never ends the
  process.
- **One call at a time, on Lane's own stack.** An entry point moves the
  library from ready to busy in one atomic compare-and-exchange; a call
  made while another runs (a signal handler, a second thread) returns
  `THERMOSTAT__BUSY` and runs nothing (LN-2332). The call runs on a
  static stack sized from the call graph, as an executable's is (the
  header states its size), so it never depends on the C caller's stack;
  on Windows the thread's stack bounds in its TEB move with it, as a
  fibre library does (LN-2329). What Lane writes to standard output is
  written before the call returns, so its lines and C's keep their order
  when C's are unbuffered.
- **Compared.** Ada exports with `pragma Export (C, ...)` or `with Export,
  Convention => C`, builds a library from a GNAT library project, and
  makes its user call `adainit` (elaboration) first; a call before it
  may find its data not set up. Rust marks each function `#[no_mangle] extern
  "C"`, builds a `staticlib` or `cdylib`, leaves the header to cbindgen,
  and aborts the process when a panic reaches an `extern "C"` function
  (since Rust 1.81; before, undefined behaviour). Zig's `export fn`
  and `zig build-lib` emit a header too. Lane exports what the `.liner` already lists, so the spec
  is the one list of the public interface; it writes the header itself;
  every entry point checks its arguments, its state, and its own
  re-entry; and a stop is a status, never an abort or undefined
  behaviour. It builds an object rather than an archive or a shared
  library (LN-2331), and the Cortex-M4's AAPCS entry points are not built
  yet (LN-2330).
- **Later:** AUTOSAR ARXML generation.

**Lane calls C (deferred):** if adopted, it is opt-in per project,
limited to quarantined packages, declared with full Lane types and
contracts marked as trusted assumptions, validated at runtime on
return, given no pointers into Lane memory, isolated by MPU/partition
where possible, and reported in the build's purity statement.

### 13.5 Diagnostics and AI integration

- Every diagnostic has a stable code, a precise span, and help text, in
  human-readable or JSON form (`--format json`). `lane explain <code>`
  prints the explanation.
- Implemented:
  - targeted errors for keywords from other languages (L0212);
  - errors for every compound assignment, `+=`, `-=`, `*=`, `/=`
    (L0110), and for `++` and `--` (L0111), each with the assignment
    to write;
  - a missing `;` reported at the right line (L0213);
  - follow-on errors suppressed after a syntax error, and after a call
    of an undeclared function (no field or type errors on its result).
- Planned:
  - each code links to a Cookbook page (via LSP `codeDescription.href`);
  - quick fixes;
  - prover counterexamples shown inline;
  - runtime errors that show values and the call stack.
- AI integration:
  - a language reference small enough for an AI context window;
  - an LSP server (`lane lsp`) and an MCP server (`lane mcp`) for check,
    prove, explain, format, test, and recipe/doc lookups;
  - generated `AGENTS.md`/`CLAUDE.md`;
  - `llms.txt`;
  - translation guides that call out false friends.

  Claude first, then others through vendor-neutral standards.

### 13.6 Tools and libraries (R36, R48)

| Role | Name |
|------|------|
| Build file / manifest | bakery |
| Type and unit registry | `.recipe` files |
| Package spec | `.liner` files |
| Documentation | Cookbook |
| Toolchain (idea) | Muffin Man (`muffinman`) |
| Formatter (idea) | Tin |
| Prover (idea) | Proofer |
| Name renderer (idea) | Icing |
| Linter (idea) | Sifter |
| Test / MC/DC tool (coverage built: `lane taste`) | Taster |
| Kernel (built in part: native builds of test programs, LN-511) | Oven |
| Package manager (idea) | Pantry |

Core libraries have plain names: `numerics` (linear algebra, filters,
interpolation, lookup tables; unit- and frame-aware) and `plotting`
(host-side SVG, with axis units from the types). Both are wanted early.

### 13.7 Stage 0 status

`language/stage0` is Rust with zero dependencies:
- **Front end and checker:** names, scopes, contexts, arms, terminators,
  arrays, purity, bounded recursion (6.1b), and layout rules. The parser is recursive
  descent and follows [grammar.md](grammar.md); `tests/grammar.rs` checks
  the grammar and parses every project file with a table-driven LL(1)
  parser built from it. After lowering, one pass (`typed.rs`) resolves
  every name to a symbol and records every expression's static type in a
  table keyed by node (4.8), which the range checker and the lowering
  to the Lane IR read; the typing rules of the operators, storing, and
  the built-ins are pure functions (`types.rs`), tested against the VM's
  operators. Before any of it, `bitpack.rs` checks records' bit
  encodings and writes each `encoded` and `decoded` call as an ordinary
  Lane function (5.9), which everything after checks as the program's
  own code.
- **Lane IR (13.11) and VM (the reference engine):** the program is
  lowered once to one typed, linear IR that every engine consumes: the
  VM runs it, native code compiles it, Taster adds its probes to it, and
  `lane ir file.lane --main <procedure>` prints it. A stack VM runs the
  flat instruction list as it is (MD5: 0.048 ms per hash), and reaches a
  record field by its position, from the field's symbol. `lane run
  file.lane --main <procedure>`. The VM and native code share
  whole-number arithmetic (`semantics.rs`); the VM's values, storing
  rules, operators and built-ins (`value.rs`, `operators.rs`,
  `builtins::run`) are what the typing rules (`types.rs`) are tested
  against.
- **Cross-checking:** every program a test runs on the VM is also built
  as a native executable and run, unless native code doesn't support it
  yet (L0701); output, rendered diagnostics (code, message, line,
  column, help), and exit status must be identical (`native/agree.rs`).
  The differential tests (`native/differential.rs`) also run their
  programs as Linux executables. The tree-walking interpreter that once
  cross-checked the VM shared too much code with it to be independent,
  and was retired (LN-359); an independent reference interpreter may be
  written later from the specification.
- **Limits** (`limits.rs`, checked before anything runs): nesting 256
  levels (L0120; each pair of parentheses or brackets, call, postfix
  step, list, and block; Clang's bracket depth and C++'s recommended
  minimum, where C11 requires 63 parentheses and 127 blocks); a chain of
  one operator is one level however long (LN-474), read in a loop as
  Go's parser does, and its operators, with those of the chains inside
  it, are bounded at 10,000 (L0121), since stage 0 holds it as a tree
  leaning left (C sets no length; javac and CPython can run out of stack
  on a long generated sum); 8 array dimensions (L0870), and 2^27 elements or collection
  items (L0871). The compiler runs on a 256 MiB thread as a backstop,
  and its own arithmetic has overflow checks in release builds.
- **Native back end, phase 1** (`lane build file.lane --main <procedure>
  [--target windows-x86-64|linux-x86-64]`): executables written by Lane
  itself, with no C, linker, or libc (x86-64 encoder; a PE32+ writer
  calling kernel32 only, the default on Windows; and a static ELF64
  writer making Linux system calls directly). The code generator and the
  operating-system-neutral runtime are shared; only the I/O, exit, and
  entry routines differ (`windows.rs`, `linux.rs`). On Linux the program
  runs on its own stack in static memory, sized from the call graph and
  each recursive cycle's stated depth (6.1b).
  It compiles the shared IR, choosing a template for each tree of its
  instructions and reading every lowering decision from it (which checks
  are left out, copies, counters); machine types come from the IR's
  static types and its slots' names (whole numbers are 64-bit with
  overflow checks; see 14x), one
  fixed template per operation shaped by the fixed rules of 13.1a
  (hot scalar locals in registers, compares that jump on their flags,
  scaled indexing), run-time checks with the VM's exact
  error reports, and a stack sized from the call graph. Differential
  tests require identical output, errors, and exit codes to the VM on
  every test program and AoC 2015 day (days 6, 7, and 9 also in their
  versions from before collections and views), on Windows and, through
  WSL when it is installed, on Linux. MD5: about 25x faster
  than the VM (1.5 µs per hash); day 9 (records) about 25x. Design and
  differences:
  `language/stage0/src/native/README.md`.
- **Libraries C calls** (`lane build package.lane --library`, R54,
  LN-023; 13.4): a package's `.liner` routines as entry points with the
  C calling convention of x86-64 Linux (an ELF `.o`) or Windows (a COFF
  `.obj`), a C header with Lane's layouts, ranges and contracts
  (`lane header`), an initialization entry point, every argument
  checked before anything runs, and a stop returned to C as a status.
  Tested by compiling a C program against it with gcc (WSL) and the
  Microsoft C compiler. Not yet: the Cortex-M4 (LN-2330), fixed-point
  arrays of records and named text types (LN-2328).
- **Cortex-M4 target** (`lane build file.lane --main <procedure>
  --target cortex-m4`, or a bakery target whose chip's core is one;
  LN-1879): an ELF32 image for bare metal, from the same IR, with no
  assembler or linker. A vector table, a reset handler that copies
  `.data` and zeroes `.bss`, static memory only, in the chip file's
  flash and RAM regions or a default map (LN-2001), and a stack sized
  from the call graph (L1301 when it doesn't fit), where a recursion
  cycle counts its depth plus one of its largest frame. Whole numbers
  are 64 bits in register pairs, with the VM's checks; calls follow
  AAPCS for scalars (LN-2007, LN-2008). Unit conversions, including
  those that divide, are exact in 128 bits and rounded once; fixed-point
  values show their exact decimal. Nullable scalars and records carry a
  presence byte, and views of elements next to each other are an
  address and lengths, stored into by a copy or a fill. binary32 floats run on the FPU
  (FPv4-SP), with the VM's checks and its exact decimal in holes.
  Output and the exit status go through Arm semihosting, for
  debugging only, and a stop reports the VM's exact
  error there, then waits in a loop with interrupts off (LN-2003). It
  builds a subset (LN-2000) and refuses the rest with L1300, naming
  what; binary64 floats are L1304 (LN-2004). A test program with tasks
  is built with Oven on SysTick, the kernel running one job at a time
  and stopping a job when its budget runs out (11.1, LN-2005). Tests run the stage 0 test programs and a slice of the
  fuzzer's seeds in the Unicorn emulator against the VM, and check the
  encoder against Capstone. Design: `native/README.md`.
- **Run-time checks** standing in for proofs, as listed in 12.1.
- **Coverage, Taster** (R48, 12.2; certification.md sections 1 and 7):
  `lane taste file.lane --main <procedure>` runs on the VM with probes
  added to the shared Lane IR, which is otherwise exactly what native
  code compiles (same output, errors, and exit code as
  `lane run`; about 1.35x the time on 2015 day 18) and reports
  statement, decision (with `on` branches, for-each outcomes, entries,
  and exits), and MC/DC coverage (masking, `and`/`or` stopping early,
  with the vectors that would show each condition not yet shown), per
  source file as written, plus the inserted checks (executed, failed)
  for information. `--save`/`--load` and `lane taste merge` combine
  runs. Measured on the IR, not on the executable: object-code coverage
  later (certification.md 7.2).
- **Ranges** (R22, R98, section 5.2): declared after a whole number's
  name and sizes (`range 0 .. 9__count_i`) or calculated (`range ?`), required at
  boundaries (L0720-L0722), calculated by interval arithmetic with
  narrowing from conditions and pass bounds of loops (L0723), and checked
  where a store can't be proved in range (L1020) on every engine and
  natively; a proved store has no check, and `lane ranges` lists both.
  The same intervals, a relation to array lengths, and array sizes from
  every call prove overflow, division, and bounds checks absent
  natively (5.2a); `--checks all` audits them on the VM. Widths don't
  follow ranges yet (R86).
- **Text holes** (LN-253, 10.3): `"Flew {distance__kilometres_i} km"`
  on every engine and natively; there is no `print` (R120, L0862).
- **Built-ins:** `read_file`, `file_length`, `character_code`,
  `character_from_code`, `minimum`, `maximum`, `absolute_value`,
  `to_bits8/16/32/64`, `to_byte`, `to_count` (of a bit pattern or a
  byte, or of a whole number in any unit, deliberately stripping its
  unit); the text helpers
  `starts_with`, `find`, `find_last`, and `parse_integer` (10.6); and
  the process built-ins (13.10), some still provisional.
- **Units** (R96, R25, R101, sections 4.3 and 4.5): declared in recipes
  (`unit metres;`, `unit metres_per_second is metres / seconds;`,
  `unit feet equals 381/1_250 * metres;`, `unit celsius is reading of kelvin
  offset 27_315/100;`) and checked as dimensions, scales, and readings
  versus differences when compiling (L0710-L0716); a value stored where
  a unit of the same dimension and another scale (or zero) is wanted
  converts there, exactly, implicitly only when the conversion is exact
  and otherwise rounded once as written (`.round_toward_negative()`,
  `.round_toward_positive()`, `.round_toward_zero()`,
  `.round_away_from_zero()`, `.round_nearest_even()`), on every engine
  and natively; whole-number division says how it rounds with the same
  methods unless proved exact (R104, L0717), and long numbers are
  grouped (R105, L0107). `lane units` lists
  the units, every conversion, and every `to_count`. Examples:
  `language/examples/units.lane` and `temperature.lane`.
- **Records, choices, nullable values, `on`, guards, and methods**
  (R79-R85, R91, R94; section 8): in the checker and the VM, with
  the program folder's `.recipe` files read first (section 4.3), and in
  the native back end: records and nullable values are laid out in
  memory and passed by address, choices are their member's position.
  Nullable text and bit patterns are not native yet (L0701). There is no
  null default (R91): `otherwise` is gone, and writing it is L0825.
- **Anchored positions** (R99, 10.1): every index and view start is
  written from `first` or `last`, plus or minus a count,
  checked in the checker (L0827, L0826) and evaluated on every engine
  and natively.
- **Arrays indexed by a choice** (R102, 10.1): declarations and record
  fields, lists naming every member, and choice indices, checked in the
  checker (L0828), lowered to plain arrays, and run on every engine and
  natively.
- **Named text types, views, collections, and text helpers** (R84, R88,
  R92, R95; sections 4.3, 10.4-10.6): in the checker and the VM, with
  the semantics in `collections.rs`, and in the
  native back end (`native/README.md`). A set's own order (R103, L0833)
  is checked in the checker and run on every engine and natively.
- **Outcomes** (R38, section 8): checked in the checker (L0829-L0832),
  lowered to a record and a choice, and run on every engine and
  natively.
- **Imports and packages** (R26, R43, section 13.3): `lane.bakery` marks
  the project root, recipes apply to their folder and below, `use local`
  reads a package's `.liner` and `.lane`, `use lib` a dependency's, each
  package is checked once on its own, and the program and its packages are
  merged into one program for the engines and the native back end
  (`project.rs`; L0840-L0849).
- **The bakery** (R34, R48, section 13.2): read by Lane's lexer
  (`bakery.rs`, L0883, L0884); dependencies' folders, versions, and
  hashes checked on every build (L0885, L0886, L0847); `lane fetch`
  (`fetch.rs`) copies from folders and writes the hashes; targets,
  limits, and program starts feed the build (L0887 to L0889).
- **Value model:** integers (64, 128 or 256 bits, LN-1940), characters, flags, bit patterns,
  nested arrays, records, choice members, collections, and `null`.
  Arrays, records, and collections are shared when copied (`Rc`, copied
  on the first change while shared), so arguments and loads cost a
  reference count (R37, 7.2). An array value may be a window of a
  larger one, which is how a view of one dimension is a pointer and a
  length; a view of more holds a window of each row it takes, and a
  column the element of each row (10.4, LN-272).

- **Not yet:** the prover (LN-080), and bounded fractions (`_r`)
  outside locals, parameters and results (LN-1898). Quantity kinds and declared operations are not part of
  Lane (LN-070, R4).
- **Speed:** a release build is about 5× faster than debug.

### 13.8 Developer experience and targets (owner priority)

Goal: installing and using Lane is easy for junior developers. The model
is the Arduino IDE (pick your board, press Upload), not the maze of
Zephyr-in-VS-Code configuration. Proposed principles:
- **One download, everything included.** Every back end is built into the
  single `lane` tool, so there are no separate cross-compilers, linkers,
  or SDKs to install (a direct benefit of R15/R52). The installer puts
  `lane` on PATH. **`lane preheat`** (R67, implemented) checks the setup
  (installation, PATH, file access, the VM, native executables on this
  machine) and explains each problem and its fix in plain words.
  **`lane help`** (implemented) explains every command, the engines, and
  why there are several targets.
- **Targets are chosen by what you're deploying to, in plain language:**
  "this Windows PC", "a Linux server", "Raspberry Pi Pico", "STM32
  Nucleo-F446RE", "a web browser". The internal triple (architecture,
  OS or bare metal, executable format, calling convention) is shown
  but never required knowledge.
- **`lane targets` explains why there are several**, verbosely: what
  differs between targets (processor instruction set, operating system
  or none, executable file format, how functions call each other),
  which target to use for which job, and what happens if you pick wrong.
  It is backed by a beginner's guide in the docs.
- **The bakery records the target with an explanatory comment**, written
  by `lane new`'s guided setup, so a project is self-describing. Stage 0
  reads `target` blocks (13.2): `--target server` picks one by name, and
  `--target linux-x86-64` a system with its defaults; a block with
  `system: "wasi-wasm32",` is "a web browser or a WASI host", and
  `lane run --target` runs its module under an installed engine (13.13).
- **Build, Run, Upload** are single commands (and buttons in the VS Code
  extension, with a status-bar target picker). Upload flashes boards
  directly over common debug probes later.
- **Errors explain target problems**, e.g. "this program reads a file,
  but the Pico has no file system".

### 13.8a Documentation rules for code (decided, R68)

Comments must not repeat what the code states (sizes, values, names),
because they drift. Tooling: a lint that flags numbers in comments that
match nearby literals or constants, and doc comments that reference
names (`@{LINE_CAPACITY__COUNT_I}`), which Cookbook validates and renders
with the current value.

### 13.8b Standard library (direction)

The usual non-recursive algorithm forms ship with the language:
fixed-capacity queue, set, and map (R92, in stage 0; a queue is also the
stack, and a set the priority queue); breadth-first and depth-first
search with explicit stacks; iterative sorting (merge, heap);
next-permutation; bottom-up dynamic-programming helpers; and line, word,
and number parsing (the AoC findings; `find`, `starts_with`, and
`parse_integer` are in stage 0). With no user generics (R16),
these are language-provided. No lambdas (R69): users write ordinary
functions, and there are no built-in one-off forms such as
`count of … where …`.

### 13.9 Debugging (owner: "a huge value add")

Two ways in, sharing one view of a program: Lane's own debugger, which
knows Lane's types, and debug information in every executable, so the
debuggers people already have step through Lane source too. Lane's own
comes first, and the VS Code extension starts it as its debugger
(decided, LN-1583); both are built.

- **`lane debug --dap` (LN-1584, built):** the compiler speaks the
  Debug Adapter Protocol (DAP) over standard input and output, running
  the program on the VM (`src/debug/`). Any editor with a DAP client
  uses it: VS Code through the Lane extension (a `lane` launch type, F5
  on a `.lane` file), and Neovim, Emacs, Helix and Zed through theirs.
  The launch names the `program`, and may name `main`, `args`, `input`
  (a file read as standard input) and `stopOnEntry`, which stops at the
  main procedure's first statement after the module values are set,
  and `target`, `keepChecks` and `auditChecks`, which load the program
  as `lane run`'s `--target` and `--checks all` do (`keepChecks` the
  checks kept, `auditChecks` the proved ones audited),
  for that session alone (LN-1595). It
  gives breakpoints on a line, stepping a statement at a time (over,
  into, out), pause, the call stack, the locals and module values, and
  any Lane expression in the Debug Console and watches
  (`a__count_i + 1__count_i`, `x__text.used()`, a call of one of the
  program's functions; LN-1591): the debugger puts it, as a statement
  of its own, where the frame is stopped, checks and lowers the program
  so (so it sees the names in scope there, and Lane's rules and their
  codes apply), and runs it on a VM of its own with copies of the
  frame's values, so the program is never changed. It is checked as a
  function's body is, so it calls no procedure and touches nothing
  outside (R37); a check that fails in it is its error, and it stops
  after a million statements. In a module's routine it is checked
  inside the module, so it sees the module's own names (LN-1720); every
  expression is loaded from the files as the launch read them, so
  edits made since don't leak in (LN-1722), and the modules checked
  once are reused for later expressions in the program's own file
  (LN-1721). Hover takes a name, a path (`a.b`, `x[first + 2]`; the
  extension sends the whole path under the mouse, LN-1727), and an
  expression that calls no routine. Copy Value copies every item, up
  to 100,000 (LN-1726). Compared:
  gdb and Delve evaluate their language's expressions with an
  interpreter of their own; Lane's reuses the checker and the VM, so
  an expression means what it means in the program. A local is shown in the block that declares it, once its
  declaration has run (a for-each's item in its loop); one declared with
  no value shows `not assigned yet` until it is stored. A value is shown under its name as written, so its unit
  comes with it, and as a hole writes it (`distance__metres_i =
  1500`), its type beside it (`whole range 0 .. 1000`, `fixed point,
  delta 0.05`); a fixed-point value as its real value, a choice by its
  member, an outcome by its member with its payloads as a call gives
  them (`PAIR__PROBE_READ(3, 4)`, opened into that member's payloads
  only, as an `on` arm sees it, LN-1600), text in quotes, and a record,
  an array or a collection opened field by field and element by
  element. A routine a module value calls shows a `module values`
  frame below it (LN-1701). A run-time check that fails
  stops the program where it failed, with the check's code and message
  as `lane run` writes them; continuing ends it as `lane run` does. The
  program's output goes to the editor's debug console. `lane run` is
  not slowed: the debugging VM is a separate instance of the same loop
  (`run_loop::<true>`). Not yet: `--ir` programs (LN-1594).
  A program with tasks is debugged through a test program that drives
  it (LN-1590; `main` names the scenario): each task is a thread of
  its own, by its Lane name, after the scenario's; a job's frames are
  on its task's thread and the scenario's at the `run_until` that runs
  it. A stop holds logical time, so the run's output is `lane run`'s;
  each stop says when and in whose job, and a `Logical time` scope
  shows the time, each task's next release and state, each shared
  value with what is published and not yet seen, and each channel's
  items. Step Over at a job's last statement goes where logical time
  goes next, the next job of any task or the scenario's next statement
  (LN-1743); Step Out of a job goes back to the scenario. Stepping
  backwards works across jobs, but going back to an earlier job starts
  the run again and replays silently, since a job runs nested in
  `run_until` outside the VM's loop (LN-1741). Compared: Delve shows a
  goroutine per thread and its `next` stays on one goroutine; gdb lets
  other threads run unless `scheduler-locking` is on; a deterministic
  simulator (FoundationDB's, TigerBeetle's) reads in logical-time
  order, which Lane's stepping follows.
  A breakpoint goes on the statements that start on its line. On a
  later line of a statement written over several (a record's field, a
  list's item), it goes where that statement starts, a line or more
  above (decided, LN-1596). On a line no statement starts on and none
  is written over (a blank line, a comment, a context's end, a line of
  a context whose statements are below it), it goes on the next line
  of its routine with a statement, so in a loop it stops each time
  round.
- **Stepping backwards (LN-1585, built):** static memory, no heap, no
  recursion beyond its bound, and a VM that reads its inputs only
  through the process built-ins make a run exact to replay
  (`debug/replay.rs`). The first time through, each built-in that
  touches the outside (opening, reading, writing and closing files,
  `read_file`, `file_length`, `current_folder`) runs and its result is
  recorded; a replay is handed the recorded result and touches nothing,
  so a file is written once and output already shown isn't shown again.
  The VM's state is kept every 10,000 statements (more, as snapshots
  grow), in a budget of 256 MiB (the launch's `stepBackMemory` sets
  another), estimated, over which every other snapshot is dropped
  (LN-1603). `stepBack` goes to the last statement that started
  at this depth or shallower, so it steps back over a call as Step Over
  steps forward over one, and from a routine's first statement out to
  its call (decided, LN-1602 (b); from a failed check, to the statement
  that failed). `stepBackInto`, a request of Lane's own since DAP has
  one step back, goes to the statement that ran just before, wherever
  it is, so into the end of a call that just returned, as gdb's
  `reverse-step` does (LN-1620); the VS Code extension sends it from a
  Step Back Into button beside Step Back. `reverseContinue`
  to the last earlier place a breakpoint set now would stop, or the
  program's start. Both work from a failed check: the question is how a
  value got out of range. Going forward again replays the same run
  until it passes where it had got to. VS Code shows the step-back and
  reverse buttons. `stepBackOut`, also Lane's own, goes back to the
  statement that called the routine the program is in, as gdb's
  `reverse-finish` does, and is refused in the main procedure as
  `reverse-finish` is in the outermost frame (LN-1642; Step Out there
  runs on, LN-1702); the extension's Step Back Out button sends it.
  Stepping back into the module values' code, or from
  a failed check, starts the run again (LN-1601).
- **Debug information in executables (LN-1586, LN-1587, built):**
  `lane build --debug-info` writes the debug information into a file of
  its own beside the executable (decided, LN-1610): `x.pdb` beside
  `x.exe` on Windows, for Visual Studio and WinDbg, and `x.debug` beside
  `x` on Linux, DWARF 4 with the loaded sections' headers as `objcopy
  --only-keep-debug` writes them, for gdb and LLDB. The executable names
  its file by the file's own name, not the folder, so the two move
  together: on Windows a debug directory entry and a CodeView record in
  a section of their own (a mapped page more and four header fields,
  LN-1621); on Linux `.gnu_debuglink` with the file's CRC, section
  headers and `.shstrtab`, none of them loaded. Naming the file costs
  more than a pointer, so it is only written when asked; without the
  flag the executable is the same, byte for byte, and with it the code
  and data are. A build is repeatable: the PDB's identity is a SHA-256
  of both files (though it depends on the build folder, LN-1622).
  `--debug-info=embedded` keeps the DWARF in the executable instead,
  for tools that read it only there, such as board probes' debuggers
  (on Windows those sections are mapped all the same, LN-1611).
  - **DWARF** (`native/dwarf.rs`, `native/codegen/debuginfo.rs`):
    `.debug_abbrev`, `.debug_info`, `.debug_line`, `.debug_ranges`,
    `.debug_aranges`, `.debug_frame` and `.debug_str`; embedded in a PE,
    named through the COFF string table, as MinGW does. The line table
    comes from the tags the listing gives every instruction (13.1):
    each statement's start is a statement row, inserted code counts to
    the statement it serves, and a later line of a statement written
    over several stops where it starts, as in `lane debug` (LN-1596).
    Every routine, the runtime's too, has its frame described, from the
    stack states `native/unwind.rs` works out from the finished code
    (LN-1617), so a backtrace walks from anywhere; a new code shape it
    doesn't know stops a `--debug-info` build (LN-1711). A routine's
    first statement ends its prologue (`prologue_end`, as Clang marks
    it, LN-1731). A routine has its result's type when it gives a whole
    number, a bit pattern, a flag, a character or a choice, so `finish`
    shows the value (LN-1623; not yet floats, records, text or arrays,
    LN-1710). Each routine's parameters and locals and the module
    values have their places and types, each local in a lexical block
    from just after its declaration to its block's end, as `lane debug`
    shows it, and a register parameter in its argument word until the
    prologue has loaded it (LN-1615); a parameter that may be passed a
    block or a column has each dimension's step (`DW_AT_byte_stride`,
    as gfortran describes array sections), which gdb 10 and LLDB don't
    apply (LN-1616, LN-1712): a number's type is named by its unit,
    so the unit shows twice; fixed point is `DW_ATE_signed_fixed` with
    its scale, as GNAT's Ada does, which gdb 11 and later show as real
    values (gdb 10 doesn't, LN-1612); flags, characters, floats, text,
    records, arrays (a length known only when running is an artificial
    variable reading its word, as Clang describes variable-length
    arrays, LN-1734), choices as enumerations, outcomes as a structure
    with the member and a variant part naming it, as Rust and GNAT
    describe enums and variant records, so gdb shows the member and
    only its payloads (LN-1703; LLDB reads variant parts only in Rust's
    compile units, LN-1761), nullables and collections. Checked with gdb 10.2 on Windows (embedded) and LLDB
    22 (LN-1613); LLDB shows no fixed point (LN-1612) and takes an array
    length that is an expression for its size in bytes (LN-1734). No
    Linux debugger yet (LN-1614).
  - **PDB** (`native/pdb.rs`): MSF 7.0, with one module for the
    program; C13 line tables (a PDB keeps one line per address, so the
    rows of LN-1596 are left out, LN-1626); each routine an `S_GPROC32`
    with its frame and its result's type (LN-1623), its scopes as
    `S_BLOCK32`, one per stretch of a scope (LN-1713), the build named
    by `S_BUILDINFO` as MSVC and clang-cl write it (LN-1735), an
    outcome as a union of its member and a structure per member, as
    Rust writes enums without its natvis (LN-1703, LN-1762); each
    routine's code is one stretch, its callees laid out before it, so no
    `S_SEPCODE` is needed (LN-1732; a routine is still compiled at its
    first call, which needs its result's type and stack, and its code is
    then moved before its caller's, as most compilers never interleave
    routines; LN-1780); locals and
    parameters as `S_LOCAL` with the ranges they live in; module values,
    publics, and types in TPI. CodeView has no fixed point, so a
    fixed-point value shows as a structure named by its delta holding
    the stored number (LN-1625). Checked with LLVM's `llvm-pdbutil`,
    `llvm-symbolizer` and `llvm-readobj`, and with LLDB 22, which reads
    PDB (LN-1629): breakpoints, `bt`, values, stepping into calls and
    out work, and `b main` sets one location; Visual Studio and WinDbg
    are unchecked. The executable also gains `.pdata` and
    `.xdata`, the unwind tables Windows debuggers walk the stack by,
    in sections after the image as `.dbgdir` is, so the plain build is
    unchanged (decided, LN-1628 (c)); MSVC, GCC, Clang, Rust and Go
    write them in every Windows build. They are worked out from the
    finished machine code (`native/unwind.rs`), which follows every
    path through each routine and stops the build if the stack moves
    in a way no unwind code says (LN-1632); like MSVC's and Clang's,
    the codes give no reserve after the frame pointer, which LLDB would
    count (LN-1730); a routine in several stretches (the runtime's
    `open`, whose three entries share a body) chains them to its first,
    as MSVC's do. Windows' own `RtlVirtualUnwind`
    walks the tests' programs from every instruction they run. Past
    `main`, r12 to r15 aren't restored (LN-1630). The embedded build
    writes them too, after its DWARF (LN-1633).
  - `lldb_tests.rs` runs LLDB's checks on both builds when LLDB and
    Python 3.11 are here, and says it skipped them when not.

Compared: C and C++ write DWARF or PDB and leave the rest to gdb, LLDB
or Visual Studio, which show C's types; Rust does the same and patches
the display with pretty-printers per debugger, and enums and
collections still show poorly. Ada (GNAT) writes DWARF with Ada's
extensions and gdb has an Ada mode that knows ranges and fixed point,
which took upstream work in gdb. Go has its own debugger, Delve, which
speaks DAP itself (`dlv dap`), so the VS Code extension only starts it;
Python's debugpy does the same. Record and replay exist for native code
as separate tools (rr, WinDbg's Time Travel Debugging), which record
every system call and many instructions at several times the run's
cost; gdb's `record full` logs every instruction and is slower still;
Delve steps back only by driving rr. Lane's VM records only what its
process built-ins bring in, since nothing else can differ. Lane takes Go's
route for its own debugger, because only Lane knows what a unit, a
fixed-point delta, a choice and a failed check mean, and DAP keeps that
out of any one editor; and C's and Ada's for executables, because a
board or a shipped executable is debugged with the tools already there.

### 13.10 The process interface

What a command-line tool needs from its process, added for the coreutils
(`projects/coreutils/`) in the smallest form that fits Lane's rules, on
every engine and natively (Windows and Linux). Each piece is marked
**decided** (the owner chose it) or **provisional** (a placeholder for
the owner to redesign, ideally as the standard library packages of R72;
the proposal in `proposals/text-formatting-and-programs.md`, section 5,
covers them).

- **The start and its status (decided, LN-197, LN-238, LN-255, R37,
  R122):** a program starts with a procedure with no parameters, or
  with one command record (the arguments, below), named by the bakery's
  `program` block or by `--main` (R45). If it gives a result,
  that is the program's status when it ends normally: a member of a
  choice the program declares, saying what each status means, and a
  separate encoding gives each member its exit code (R80), both in a
  recipe:
  ```
  choice head_status {
      SUCCESS__HEAD_STATUS,
      FAILED__HEAD_STATUS,
  }

  encoding head_status exit_code {
      SUCCESS__HEAD_STATUS := 0,
      FAILED__HEAD_STATUS := 1,
  }
  ```
  The start is `procedure head__head_status(void)` and ends with `return
  FAILED__HEAD_STATUS;` to fail. The encoding lists every member once,
  one per line, in any order, each with a whole number in 0 to 255
  (operating systems keep 8 bits); members may share a code, and a
  choice has one encoding at each boundary (L0836). A main procedure
  whose result isn't a choice, or whose choice has no `exit_code`
  encoding, is L0631. A main procedure that gives nothing exits with 0.
  A function can't be the main procedure (L0623): it is pure, so it
  can't read input or write output, and the main procedure is where a
  program's effects begin. A helper that can fail gives
  its status back to its caller as a member of the same choice
  (`procedure copied__cat_status(...)`), which combines them: a status
  listed best to worst and declared `ordered choice` combines two with
  `maximum(status__cat_status, file__cat_status)` (LN-300). There is no built-in exit-status unit,
  and the provisional `set_exit_status`, a hidden program-wide value
  (R53), is gone (L0632 names the replacement). A run-time error still
  exits with 70 (`EX_SOFTWARE`, LN-239) on every engine and natively.
  `lane` itself exits 64 for a wrong command line, 65 for compile
  errors, 66 for a source it can't read, 73 for an output it can't
  write, and 101 for an internal error (BSD's `sysexits.h`, and Rust's
  panic status), so none is a status a program commonly sets (GCC and
  rustc exit 1 on a compile error; a Rust panic exits 101, a Go panic 2;
  `cargo run` and `go run` fold the program's status into their own).
  Every
  engine reads the codes from `start::exit_codes`; natively, the main
  procedure's member indexes a table of the codes in the image's data.
  The encoding's form is decided (LN-301): `encoding <boundary> of
  <Type>`, one line per member written `:=` as a keyed list is (`is`, the
  form before, is L0836 with the fix); the same form gives a record its
  bit layout (5.9). Compared: Ada's representation clause (`for
  head_status use (Success => 0, Failed => 1);`) gives an enumeration its
  outside values in a declaration apart from the type, which is the model
  here (R80); C's `enum { SUCCESS = 0 }` and Rust's `#[repr(u8)] enum
  Status { Success = 0 }` number the type itself, so the numbers become
  part of every use, and C's `int main` and Zig's `u8` main give a bare
  integer. Rust's `main() -> ExitCode` and Ada's
  `Ada.Command_Line.Exit_Status` are a type of their own but still a
  number; Lane's status names what happened, and the number appears once,
  at the boundary. Go and Ada's `Set_Exit_Status` set it from anywhere,
  which Lane doesn't.
- **Bytes (decided, LN-246):** raw data is an array of `byte`, a built-in
  element type: `data__byte[65_536__count_i]`. A byte is a value from 0 to 255,
  not a number to compute with, a bit pattern, or a character (text keeps
  its rule, 7-bit ASCII, R21), so a tool such as `cat` passes any byte
  through. It compares only with another byte, with `==` and `!=`
  (L0835): `b == to_byte("-")`; `to_byte(x)` makes one from a whole
  number in 0..255 (else L1017) or a character, `to_count(b)` gives its
  value (range 0 to 255), and `to_bits8(to_count(b))` its bits; `bits8`
  stays for bit-pattern work (R63). A byte's literal is a bit-pattern
  literal of at most 8 bits, written as a constant's value (R108):
  `constant DASH__BYTE := 0x2d;`, or an item of a constant array of
  bytes; a whole-number literal is not one, and L0835 names the hex form
  (LN-919). A byte is written by `write_output(b)` as itself, data; it
  has no form in a hole (L0860), since a number or a character would
  misread it, so its value is shown as `to_count(b)`, in hex through a
  format with `base: 16` (LN-917, LN-962). Rust and C print a `u8` or
  `unsigned char` as a decimal number, which Lane avoids for raw data;
  Ada's `Stream_Element'Image` is decimal too. Every engine holds a
  byte as an 8-bit pattern, one byte in arrays natively. It replaces the
  provisional `byte_chunk` record. Compared: Rust's `u8`, Go's `byte`,
  and C#'s `byte` are integers with arithmetic; Ada's
  `Stream_Element` is a modular type; Python's `bytes` items are `int`s.
  Lane keeps a byte as data, with arithmetic only on its `to_count`.
- **How a read reports what it filled (decided with LN-246):** a read is
  a procedure that gives an outcome (R37, R38), and its `DATA` member
  carries both the bytes and how many were filled:
  `DATA__READ_RESULT gives (data__byte[65_536], size__count_i range 1 ..
  65_536)`, so a read is used as
  `read__read_result.data__byte[first .. first + read__read_result.size__count_i - 1__count_i]`.
  POSIX's `read`, Rust's `Read::read`, and Go's `Read` fill a buffer the
  caller passes and return the count; Ada's `Read` gives the last index
  filled through an `out` parameter. Lane's parameters are read-only and
  procedures give one value, so the value carries the buffer and the
  count together, as an outcome member with two payloads.
- **Arguments (decided, LN-198, LN-240 to LN-243; built in part):** a
  recipe declares a **command**: the options and positional words a
  program takes. Its main procedure takes it as its one parameter,
  already read and checked, and gives a status:
  ```
  command head_command {
      summary "Print the first 10 lines of each FILE to standard output.";
      usage_status FAILED__HEAD_STATUS;
      option lines__count_i range 0 .. 999_999_999_999_999_999__count_i {
          short "-n";
          long "--lines";
          obsolete "-NUM";
          placeholder "NUM";
          default 10__count_i;
          invalid "invalid number of lines";
          help "print the first NUM lines instead of the first 10";
      }
      option headers__header_mode {
          default BY_COUNT__HEADER_MODE;
          NEVER__HEADER_MODE {
              short "-q";
              long "--quiet";
              help "never print headers giving file names";
          }
      }
      positional files__file_names {
          placeholder "FILE";
          default "-";
      }
  }
  ```
  and `procedure head__head_status(arguments__head_command)` reads
  `arguments__head_command.lines__count_i`. A field's name gives its
  kind: a flag (`__flag`, no value); a whole number with a range, read
  in decimal and checked against it (`invalid` gives GNU's words for one
  that doesn't fit); a choice, whose members list the options that
  choose them, the last one given winning, or the words the option's
  own value names them by (`--to=si`, read as GNU's `argmatch` reads it,
  LN-2154); an outcome whose members each give one word, exactly one of
  whose options must be given (`cut -b | -c | -f`, with `missing` and
  `conflict` in GNU's words, LN-2146); a character (`__character`,
  one ASCII byte) or a named text type (`type label is text[64__count_i];`,
  ASCII, LN-2145); a **word**, a record of a byte array and how many
  bytes are used; a **list** of words, a record of an array of words and
  how many are used (LN-1852); and a list of numbers, a record of an
  array of whole numbers with a range and how many are used. A list
  option takes each time it is given; a list positional takes the words
  left over, and single positionals before and after it are filled from
  the left; `hidden;` leaves a positional out of the usage line; `adds
  "x2" { short "-x"; }` on a list makes `-x` add `x2` to it, in order
  with the option's own values, as `od -x` is `od -t x2` (LN-2155);
  `chooses BYTES__TAIL_UNIT;` on an option also sets the choice field
  with that member, so of `tail -n 5 -c 3` the last says which counts
  (LN-2157). A field
  is given its `default` when absent, or is nullable (`_n`, null when
  absent), or must be given: `missing "..."` names GNU's words when it
  isn't (LN-2144). `bare VALUE;` lets an option's value be left off,
  `--color` or `-w` alone (LN-2143). The words are read as GNU's
  `getopt_long` reads them: `-abc`, `-n5` and `-n 5`; `--lines=5`,
  `--lines 5`, and an unambiguous prefix (`--li`); options anywhere
  before `--`; `-` a word; `obsolete "-NUM"` for `-5`, and for a digit
  in a cluster (`fold -s12`, LN-2125), on an option that may have no
  other name (`fmt -72`, LN-2156); and `-5` a number when no option
  could be it (LN-1861). `options before operands;` stops reading
  options at the first positional word, as GNU's `tr` does, and `options
  none;` reads none, as GNU's `echo` (LN-2140). `unsupported { short
  "-z"; }` names GNU's options not built yet, refused as "not supported
  yet" (LN-2142). A wrong command line is a usage error in GNU's words
  (`head: invalid option -- 'x'`, then `Try 'head --help' for more
  information.`), ending the program with the `usage_status` member;
  the program writes its own with `write_usage_error("...")` (LN-2148).
  Every command but `options none;` has `--help`, in GNU's layout (the
  summary lines, the options, then a `notes { ... }` block), and
  `--version` (the bakery's project name and version, LN-1858); both
  end with the first status member whose exit code is 0 (LN-2141).
  Nothing has a heap (R5), so the sizes are declared: a word longer than
  its record, or one too many for a list, is a usage error (LN-1859).
  The compiler writes the main procedure, in Lane, and renames the
  program's own (`stage0/src/command/`), so every engine runs the same
  code. Problems in a command are L1240 to L1250 and L1252 to L1256. Not built
  yet: fixed-point values (LN-2146).

  Until every tool has a command, two provisional built-ins stay
  (LN-163, LN-1850): `argument_count()` gives how many arguments follow
  the program's name; `argument(position)` gives one as a view of its
  bytes, exactly as long as it is (`byte`; positions count from 0,
  R99's from `first`; a position with no argument stops with L1001, one
  longer than 65_536 bytes with L1011). Like a view (R84), it is read
  where it is written: passed to a `name__byte[]` parameter, written,
  looped over, indexed, viewed (`argument(k)[first + 1__count_i ..
  last]`), or `.capacity()`. Only procedures read them (L0622, LN-015,
  LN-201). `lane run file.lane --main main -- args...` passes the
  arguments to the VM.
- **Output (decided in part, LN-166, LN-244, R120):** `write_output(value)`
  and `write_error(value)` write bytes (a `byte` or `bits8` array, view,
  or value), text (its characters in use; a character array, all of
  them: they write exactly what they are given), or a character, with
  no line break. A whole number is
  written in a hole, in decimal, `write_output("{count__count_i}");`
  (LN-292; the bare number is L0250, whose help writes the hole), so
  every number is written one way. A text literal with holes is written as it is formatted,
  part by part, so it needs no length of its own there:
  `write_output("{count__count_i} lines\n");`. There is no `print`
  (R120): it added a line break and trimmed text's padding, which a hole and
  `\n` now say where they are written. Standard output is buffered;
  standard error is not. A failed write to standard output (the reader
  of a pipe stopped, a full disk), at any write or at the last flush, is
  the outside world's failure, not the program's (LN-166, LN-361): every
  engine stops the program there and exits with status 1, writing
  nothing, as GNU tools do: `lane run` (its code, L1022, is never
  shown), a Windows executable, and a Linux one with `SIGPIPE` ignored.
  With `SIGPIPE` at its default action a Linux executable ends at once
  from the signal, as GNU's do. Compared: Python prints a
  `BrokenPipeError` traceback, Rust's `println!` panics, and Go's
  runtime dies by `SIGPIPE`. A failed write to standard error is
  ignored: there is nowhere left to report it.
- **Input and files (provisional, LN-167, LN-245):** `standard_input()`
  gives the file number of standard input; `open_file(path)` gives an
  `open_result` (`OPENED` with a file number, or `FAILED` with a
  `file_error`: not found, permission denied, a directory, not a
  directory, other, no space left); `read_chunk(file)` gives a
  `read_result` (`DATA` with up to 65_536 bytes and their count, above;
  `ENDED`; or `FAILED` with a `file_error`); `close_file(file)` closes it.
  Failures are outcomes (R38), never crashes. Paths are bytes or text,
  relative to the current folder (unlike `read_file`, relative to the
  program).
- **Writing files (provisional, LN-168):** `create_file(path)` empties a
  file, or creates it, and `append_file(path)` opens one to add to its
  end (creating it if missing); both give an `open_result`, as
  `open_file` does. A created file gets mode 0666 less the umask on
  Linux, as GNU's tools give it. `write_file(file, bytes)` writes bytes,
  text, or a character (not a number: it writes data, not a report) and
  gives a `write_result`: `WRITTEN` once every byte is written, or
  `FAILED` with a `file_error` (`NO_SPACE` for a full disk, as
  `tee /dev/full` meets). On Windows a file to append to is opened as
  Rust's `OpenOptions::append` opens it, so every write goes to the end.
- **The current folder (provisional, LN-169, LN-178, LN-247):**
  `current_folder()` gives a `folder_result`: `FOUND` with the folder's
  full path, `gives (folder__byte[4096], folder_size__count_i range 1 ..
  4096)` (Linux's `PATH_MAX`), or `FAILED` with a `file_error` (the
  folder was removed, or its path is longer). On Linux it is `getcwd`'s
  bytes; on Windows it is `GetCurrentDirectoryW`'s UTF-16, converted to
  UTF-8 by `WideCharToMultiByte`, the form arguments take, so a tool can
  write it, or compare it with an argument, unchanged (a path that isn't
  valid UTF-16 gets replacement characters, and `open_file` still reads
  paths in the ANSI code page). There is no way to change the folder yet
  (`chdir`).
- **Effects (decided, R37):** `open_file`, `create_file`, `append_file`,
  `read_chunk`, `write_file`, and `current_folder` act on, or read, the
  world outside the program, so they are procedures that give a result:
  only procedures call them (L0622), and their result is the whole value
  of a declaration, an assignment, or a `return` (L0630), as for a
  program's own procedures. `read_file`, `file_length`,
  `argument_count`, `argument`, and `standard_input` read the outside
  world and change nothing, so only procedures call them too (L0622,
  LN-015, LN-201), and no proof line does (L0908); in a procedure they
  may stand anywhere in an expression, as a view does
  (`argument(k)[first + 1__count_i .. first + n]`), since no read changes what another
  sees. Nim's `func` and SPARK's functions draw the same line: a
  function reads only its parameters (SPARK's global inputs are named in
  its contract, which Lane has no need of, having no globals, R53).
- **The language's recipe:** `file_error`, `open_result`,
  `read_result`, `write_result`, and `folder_result` are declared in Lane
  in a recipe every program reads first (`process::RECIPE` in stage 0),
  so they are ordinary types to the checker and every engine.
- **Known limits** (LN-167, LN-163, LN-171 to LN-177): a file number is a
  plain whole number (a program could forge one; reading or writing one
  that isn't open gives `FAILED` with `OTHER`); there is no seeking, no
  directories, links, metadata, permissions, environment, signals, or
  time (the blockers in `projects/coreutils/README.md`).

### 13.11 The Lane IR (implemented in stage 0)

One typed, linear intermediate representation sits between the checked
program and every engine (LN-322): `ir/lower.rs` produces it once, after
every lowering decision; the VM runs it (`vm.rs`), native code compiles
it (`native/codegen.rs`), and Taster adds its probes to it
(`ir/probes.rs`). `lane ir file.lane --main <procedure>` prints it
(`ir/print.rs`), the text a listing checker would compare native code
against (LN-323), and whose SHA-256 a proof certificate names (5.2a).
The text is complete and is read back (LN-1129): `lane run --ir
file.ir` runs it on the VM and `lane build --ir file.ir` compiles it,
so a compiler that writes it, stage 1 first (self-hosting.md, section
6), needs no back end of its own, as Pascal-P's P-code and LLVM's
textual IR (read back by `llc`) need none.

**Form.** A program is one flat list of instructions with side tables
(constants, paths, view shapes, label sets, collection kinds,
conversions, range checks, text holes, failures). Every name is a
numbered slot, each carrying its declared name (whose unit gives its
type, R1), static type, and a whole number's range as numbers, declared
or calculated (a function's result's too), which `lane ir` prints and a
certificate claims; control flow is jumps to instruction numbers. A
development build's proof-line checks are `Check` instructions with
their failures (L1013, L1014, L1023 to L1025), each in a statement of its
own; a proven build has none (12.1). It is **stack code**: each instruction pops a fixed number of
values, the ones the instructions before it pushed, and pushes at most
one, and each value is used once. So the same list is also a list of
**triples**: an instruction's operands are the instructions that pushed
them, recovered in one pass (`Program::operands`), and `lane ir` names
each value `%n` after the instruction that gives it. Every instruction
carries its span, the static type of its value (4.8), and a **template
ID**, its opcode and machine type (`add/i64`, `eq/char`, `load/array.char`):
native code has one template per ID (LN-154). `Program::validate` checks
the stack discipline; debug builds check every program they run.

**Decisions it records**, so no engine makes them again:
- each run-time check an instruction carries (a *site*): its kind and
  code, and whether it is kept or left out with the ranges' proof
  (R100), or audited by `--checks all`; view brackets' proofs;
- contexts as jumps: a restart counter only where `.restarts()` is read
  or a for-each walks; no jump after a body that never reaches its end;
  an `on`'s compares for every branch but the last, nothing after them;
  the stop at the end of a function left out when every path returns;
- for-each copies: whether the body may change what it walks;
- which parameters take views with steps of their own (R84);
- declarations: constant sizes and values, set orders, `no_value`;
- text holes, conversions with their rounding, range checks, nullable
  tests (`is null` / `is not null`), outcomes (already records),
  collection operations (`map_load`, `method_in_place`, ...);
- statements and blocks as ranges of instructions (for listing tags,
  coverage, and native code's leaving out what follows a statement that
  always stops), and what was left out (`Omission`).

`--checks all` (on `lane ir`, `run`, `build` and `fpga`) records every check
as kept, whatever the ranges prove: the proved range checks are put in
(`ranges::apply`), every site is kept, and no view bracket is proved.
That is the IR a compiler with no range prover writes, so stage 1's IR
can equal stage 0's before stage 1 ports the ranges (LN-1129). The
ranges still run: their errors, and the ranges they calculate for
`range ?`, are unchanged (LN-1331).

**The text.** `lane ir` writes, in order: a header (`ir 1`, the form's
version; `start`, the main procedure; `exit_codes`, its status's; the
`target` and its stack; each source `file`; each `float32_unit`); the
declared records, choices and text types; the module-level values and
their initialization; each function, with a `gives` line (its type,
where its body starts, its result, its contracts, which parameters take
steps) and its slots, each with its declaration's sizes, constant,
order, range and span; then its instructions. An instruction names its
slots (`L3`, `G0`), its jump target (`-> 12`), its constant (`const
"abc"`; text with room past its characters, `const "ab"[8]`; a
character array, `const ['a','b']`; `const 0x0f`), and its side-table
entries by number (`load_path L3 path#2`, `check failure#4`), with a
note after its span saying in words what they hold. The side tables follow the functions
(`failure#0 L1013 "..." call_site`, `path#2 2 [1] 5:3-5:9 .x@0
5:3-5:11`, ...), then the statements, blocks, omissions, loops and view
proofs. A span is `line:col-end_line:end_col`, with `@file` past the
first file. A name with a space (the lowering's own) is in quotes.

`ir/read.rs` reads it in three steps, each with its error: the form of
each line (L0270); that everything named is there, the code is
well-formed stack code (`Program::validate`), and the main procedure is
a procedure with no parameters (L0271); and that printing the program
read gives the text read, byte for byte (L0272). So the notes, the
`%n` operands and the templates, which the reader skips, are checked
too, and printing a program read back is a fixed point. The text is
read only in the one form `lane ir` writes (`\r\n` line ends excepted):
stage 1's IR is compared with stage 0's line by line, and no second
spelling hides a difference. The tests print and read back the IR of
every program they run and of every project program: the program read
is the one printed, item for item, runs on the VM as the source does,
and builds the same executable, byte for byte (`native/agree.rs`).
Not read back: the source text (a run-time error from `--ir` names the
file and line, with no source line, LN-1333), and a check that each
instruction's type is the one its operation gives (LN-1332).

**Why stack code.** Compared with three-address code (Cooper & Torczon
ch. 5): three-address code names every intermediate value, which an
optimiser and a register allocator need; stack code is denser, simpler
to produce from a tree and to interpret, but hides the expression
structure a code generator selects instructions over. Lane has no
optimiser and no general register allocator (13.1: one fixed template
per operation, shaped only by the fixed rules of 13.1a, whose register
rule needs nothing but the slots): its consumers are an interpreter, which wants stack code
(the VM's own IR was one, and keeps its speed), and a template
selector, which wants trees. Stack code in which each value is used
once is a postfix tree, so it serves both: the VM runs it as it is, and
native code reads it as triples. CompCert's chain makes the same split
at a different point: Cminor and CminorSel keep expression trees for
instruction selection, RTL turns them into three-address code over
pseudo-registers for its optimisations and register allocation, and
LTL, Linear and Mach add locations, linear code and the stack frame.
The Lane IR is between CminorSel and Linear: expression trees (as
postfix code) inside already linear control flow, with frame layout
left to native code, which has no further intermediate language: its
templates go straight to machine code. JVM bytecode and WebAssembly are
typed stack code read the same two ways (interpreted, and rebuilt into
trees by a baseline compiler).

**What is not shared yet.** The VM fits a parameter on entry (a
character as text of one, a named text's length, an exact size), where
native code does it at the call (LN-440). Native code reads what an
instruction gives (a single value, an array, a record, `null`), an
array's element, and every size the IR knows from the IR's static type
(LN-443); three choices of how a value is held are its own and come
from the slot (a nullable proven present read as a single value, a
named text kept whole, a collection's declared order), and a view's
constant length it folds itself. A test build works each answer out the
old way too, from the slots and what was compiled, and stops if the two
differ. It still carries machine types while it emits (LN-382) and lays
out the frame and static memory itself, as it should.

Example (`lane ir day01.lane --main solve`, 2015 day 1):

```
  ; 14:5 start
     11  %11 =    load L0                            : text[10000]          [load/array.char]  ; 14:49-14:60
     12           each_start L3 %11                                         [each_start/array.char]  ; 14:49-14:60
     13           counter_reset L4 -> 15                                    [counter_reset/void]  ; 14:5-31:23
     14           counter_step L4                                           [counter_step/void]  ; 14:5-31:23
     15  %15 =    each_test L3[L4]                   : flag                 [each_test/flag]  ; 14:28-14:45
     16           jump_if_false -> 52 %15                                   [jump_if_false/flag]  ; 14:28-14:45
     17           each_item L5 := L3[L4]                                    [each_item/void]  ; 14:28-14:45
  ...
  ; 16:13 assignment
     22  %22 =    load L1                            : whole                [load/i64]  ; 16:31-16:45
     23  %23 =    const 1                            : whole                [const/i64]  ; 16:48-16:49
     24  %24 =    add %22 %23                        : whole                [add/i64]  {L1009 overflow omitted "the result is -9999 to 10001, inside 64 bits (`lane ranges`)"}  ; 16:31-16:49
     25           store L1 %24                                              [store/i64]  ; 16:13-16:27
  ...
failures
  failure#0 L0504 "`solve` ended without `return`"
```

### 13.12 FPGA synthesis (LN-890, implemented in stage 0)

`lane fpga <file> --top <function> [-o out.v] [--checks none]` writes
synthesizable Verilog-2005 for one pure function, by direct synthesis:
from the Lane IR straight to hardware, with no C and no HLS tool in
between (the owner's decision, LN-890). With no `--top`, on a program
whose bakery block has tasks, it writes one module for the program's
tasks. The mapping in full, what is not built, and the comparison with
Vitis HLS, Intel HLS, Clash, Chisel, Bluespec and VHDL are in
[proposals/fpga-synthesis.md](proposals/fpga-synthesis.md).

```
function scaled__count_i(a__count_i range 0 .. 99__count_i, b__count_i range 1__count_i .. 99__count_i)
        range 0 .. 9_801__count_i {
    return a__count_i * b__count_i;
} end scaled__count_i;
```

becomes a module with `input wire [6:0] a__count_i`, `input wire [6:0]
b__count_i` and `output wire [13:0] scaled__count_i`: every width is the
range's.

- **From the IR** (`src/fpga/`), not the typed tree: the IR is the one
  form every engine reads (13.11), and it holds every decision the
  hardware needs: which checks are kept, each conversion's factor and
  rounding, each slot's range, and the loops. The IR is run with graph
  nodes for values; where paths meet, each slot becomes a multiplexer
  chosen by the paths' conditions; a call is inlined. Two facts the
  ports need are read from the typed tree for now, as the IR lacks
  them: an array parameter's size and a record field's range (LN-2051).
- **Widths.** Every node has an exact interval from its operands' (for
  `+`, `-` and `*` exactly), and its width is the fewest
  two's-complement bits that hold it. Nothing wraps, as nothing does in
  Lane (5.3). A port is unsigned when its range starts at 0 or above
  (`range 0 .. 120` is 7 bits), signed otherwise. A comparison the
  intervals decide is a constant, and a test such as `i < 8` narrows
  `i` on its path, as the ranges do (5.2a). A value beyond 128 bits is
  refused (L1204), and so is a program that holds a 256-bit whole number
  (LN-1940).
- **Numbers.** Whole numbers, fixed point (its stored whole number:
  a delta of 1/2^k rescales with a shift and a rounding step, a decimal
  delta with a constant multiply and divide), flags, characters, bytes,
  bit patterns (wrapping arithmetic, and shifts and rotations by a
  constant), and choices (a member's position). A division by a
  constant needs no divider: a shift for a power of two, otherwise a
  multiply by a constant and a shift, then the rounding's fix-up, as C
  compilers divide. A division by a variable is a combinational
  divider; `--divider serial` makes each one a divider of one bit a
  cycle instead, in states of its own (restoring shift and subtract on
  the magnitudes, then the rounding's fix-up), so `a / b` with `a` in
  `-50 .. 50` takes 6 cycles more (LN-2055). A float is refused
  (L1200), as decided; so are text, collections, outcomes and nullable
  values for now.
- **Records** are a port per field, named `<name>__<field>`: a
  parameter `p__point` gives `p__point__x__count_i` and
  `p__point__y__count_i`, each at its field's width (LN-2052); inside,
  a record is its fields, each its own wire or register.
- **A function with no loop is combinational**: the result follows the
  inputs.
- **A loop is a state machine.** Each loop start (the target of a jump
  back) is a state, and one clock cycle runs one pass: from a state to
  the next loop start, or to the `return`. A called function's loop
  joins the caller's machine, the caller's pending values held in
  registers. Each slot live at a loop start is a register, as wide as
  the union of what is written to it: the segments run again until
  nothing changes, each register starting at 0 and growing to hold what
  the last run wrote; a bound still growing after three runs jumps to
  the slot's declared range (or 64 bits), and later runs narrow it while
  every write still fits (abstract interpretation with widening). The
  module has `clock`, `reset__flag` (synchronous), `start__flag`,
  `busy__flag` and `done__flag`: the inputs are read in the cycle
  `start__flag` is set, `done__flag` is set for one cycle when the
  result is ready, and the result holds until the next `done__flag`.
  `summed__count_i` of the tests takes n + 2 cycles for n passes.
- **Unrolling, only when asked.** `--unroll loop_w` (or `--unroll all`)
  makes the loops of that context name logic for every pass in one
  cycle, with no state; the header lists each loop unrolled and its
  passes. A loop's count must be known when compiling or bounded by the
  widths (a loop to `n__count_i` with `range 0 .. 20__count_i` is 20
  passes, each chosen by `n__count_i`); past 4,096 passes it is refused
  (L1208), as is a name that is no loop (LN-2054).
- **Arrays** local to the function, and module-level constant arrays,
  are register files: one register per element, an index a
  multiplexer, a store an enable per element. A for-each and
  `restarts() < N` loops work over them.
- **Block RAM.** An array of 64 elements or more (`--ram-from <n>`
  moves the line, 0 for none, LN-2053) is block RAM: one read and one
  write a cycle, a synchronous write and a registered read, as Yosys
  infers block RAM. A read's value comes a cycle later, so the pass
  that reads ends there and the next cycle goes on with it; a second
  write, or a read of what this cycle wrote, waits a cycle; a fill (`{
  all := 0 }`) writes an element a cycle in a state of its own. A
  block RAM array copied or compared whole, or made from a list, is
  refused (L1207).
- **Arrays at the ports** (LN-2050). An array parameter needs its size,
  written `-- requires xs__count_i.capacity() == 4__count_i;` (a
  parameter is always `[]`), or it is refused (L1206). It is a memory
  inside the module, loaded before `start__flag` an element a cycle
  through `xs__count_i__address`, `xs__count_i__data` and
  `xs__count_i__write__flag` (ignored while busy); an array result is
  read after `done__flag` through `doubled__count_i__address` in and
  `doubled__count_i__data` out (a cycle late when it is block RAM). The
  memory-style port is Vitis HLS's `ap_memory` and an Avalon-MM slave's
  shape; an AXI wrapper can be generated around it.
- **Run-time checks.** Where the IR keeps a check (division by zero, a
  range, an index, overflow beyond 64 bits, a proof line in a
  development build) and the circuit's intervals can't rule it out, the
  module has a `fault__flag` output: set when a check fails, the result
  then 0. A state machine stops at once with `done__flag`, and
  `fault__flag` stays set until reset (a Lane program stops at a failed
  check, so the hardware does too). A divisor that could be 0 is
  replaced by 1, so no value is ever undefined. A module with no check
  left has no `fault__flag`; `--checks none` builds the program as a proven
  build lowers it and refuses while any check remains (L1205).
- **Tasks** (11.1). `lane fpga sys.lane` with no `--top` builds the
  program's tasks as one module named after the program, with each
  task's step a module of its own (`sensor__step`), built as a function
  is, and run side by side, each its own process:
  - *Time* is `tick__flag`, set for one clock cycle each unit of the
    program's clock (each microsecond for `release_microseconds`); each
    tick is an instant, the first time 0. A release is an enable on the
    one clock, not a clock of its own, as FPGA design wants (LN-2056).
  - *A periodic task* counts ticks to its next release; *an event task*
    starts when its channel holds an item and its separation has passed,
    after any writer of the channel above it in priority is done for the
    instant, as on the VM (LN-506); *an interrupt* starts when
    `<task>__raise__flag` has been set and its separation has passed,
    and raised again while one waits, the two are handled once and the
    health step is told (LN-1267). A job starts in a cycle after the
    tick, so it sees what became visible at that instant.
  - *A step* is a procedure: its state and item are input ports, its
    new state an output; `latest` of a shared value and `release_time()`
    are inputs, held as they were when the job started; each `publish`
    and `send` is an output flag with a value, set in the cycle the job
    makes it.
  - *Shared values* follow logical execution time (LN-503): each is a
    register and an output port with `<name>__new__flag`; what a job
    publishes waits in a register of its task's and becomes visible at
    the job's deadline, counted in ticks. One written from outside is an
    input port.
  - *Channels* are FIFOs of their declared capacity: in one cycle the
    reader takes the oldest item, then each send is put in order, and a
    full FIFO drops its oldest item (LN-504).
  - *Budgets*: a job still running when its budget's ticks run out is
    stopped (its module reset), its task keeps its old state, nothing
    it published becomes visible, and `<task>__overran__flag` is set.
    A step's failed check sets `fault__flag` and stops the system.
  - *The health step* (`health monitor`) is an event task on its fault
    channel, a FIFO of `task_fault` records, a register a field: an
    interrupt raised again, a job stopped at its budget, then a
    channel's first drop, as the VM tells them (LN-508).
  - So the circuit gives the VM's results whenever each job ends within
    the tick it started in; a job still running, or not yet started,
    when the next tick comes sets `<task>__late__flag` (LN-2058).
    A step may hold a block RAM, and its state may be a record of
    single values, a register a field; a shared value may hold such a
    record too, a shared value a field (`spot__spot_shared__x__count_i`),
    seen together; and a channel's item, a FIFO register a field.
    Refused for now (L1209): device registers, a channel two tasks send
    on, an array as a step's state, a shared value or an item, and a
    record from outside (LN-2057). A deadline longer
    than the period never reaches it: the checker refuses one (L0863).
- **Logic depth.** The header estimates the deepest clock cycle's
  logic depth, counted on the graph (a gate or multiplexer 1 level, an
  adder 1 and one per 8 bits of carry, a multiplier 2 and one per 4
  bits, a divider a subtracter and a multiplexer a quotient bit):
  `// Logic depth, estimated: 24 level(s) at most, in
  STATE_LINE31_AT47` for `gcd`. It is a guide to which cycle sets the
  clock, and orders the single functions below as nextpnr does;
  nextpnr's report is the real one, and the estimate is coarse
  (LN-2059).
  Measured with nextpnr 0.11.1 (YoWASP, `pip install --user
  yowasp-nextpnr-ice40 yowasp-nextpnr-ecp5`), on an iCE40 UP5K (HX8K
  for the tasks, which need more pins) and an ECP5 LFE5U-25F:

  | Design | Levels, estimated | iCE40 MHz | ECP5 MHz |
  |---|---|---|---|
  | `gcd`, 6-bit, combinational divider | 24 | 12.8 | 32.0 |
  | `histogram`, 100 bins in block RAM | 20 | 15.9 | 38.8 |
  | `histogram` in registers (`--ram-from 0`) | 119 | 5.3 | 19.0 |
  | `weighted`, a state machine | 13 | 35.0 | 88.8 |
  | `gcd` with `--divider serial` | 11 | 50.3 | 147.2 |
  | `doubled`, arrays at the ports | 10 | 67.1 | 274.7 |
  | sensor and controller (tasks) | 7 | 123.4 | 143.1 |
  | producer and consumer (tasks, a FIFO, a loop) | 15 | 21.9 | 45.7 |

  A task system's estimate is its deepest step module's, in that
  module's header; the top module's own logic (FIFOs, release counters)
  is not counted, which is why the producer and consumer, its FIFO
  logic around a 15-level step, is slower than `weighted`.

- **Report.** `lane fpga --report` runs Yosys and nextpnr when they
  are installed (found as `$LANE_YOSYS`, `$LANE_NEXTPNR_ICE40`,
  `$LANE_NEXTPNR_ECP5`, on the path, or where `pip install --user`
  puts YoWASP's builds) and writes, to standard error, each part's
  LUTs, carries, FFs, block RAM and DSPs and its clock rate, then the
  estimate; without them, the estimate alone (LN-2059). `--part` picks
  the parts: `ice40-up5k`, `ice40-hx8k`, `ecp5-25k`, `ecp5-85k`
  (`ice40-up5k` and `ecp5-25k` without it):

  ```
  Report for `gcd__count_i`:
    ice40-up5k: 102 LUT4, 64 SB_CARRY, 23 FF, 0 block RAM, 0 DSP; 12.78 MHz
    ecp5-25k: 80 LUT4, 51 CCU2C, 23 FF, 0 block RAM, 0 DSP; 31.99 MHz
  ```
- **Clock target.** `--clock 50MHz` (or `20ns`) asks for a clock rate
  on the first `--part` (the UP5K by default). The estimate gives a
  cycle's delay as a fixed part and a part a level, fitted to nextpnr
  (8 ns and 2.9 ns a level on the UP5K, 3 ns and 1.2 ns on an ECP5),
  so 50 MHz allows 4 levels on the UP5K. When the deepest path is a
  divider, the divisions are made serial; then a cycle still too deep
  is split at half its levels, the values its second half needs held in
  registers (`reg_cut...`), each such pass a cycle longer; the header
  and standard error say whether the estimate meets the target and, if
  not, where the deepest path is and what takes most of it. A design
  with no loop that misses gets a clock, `start__flag` and
  `done__flag`, as an HLS tool gives a function a latency; one that
  meets keeps its combinational interface (LN-2061). Measured with
  `--report`:

  | Design | Changed | iCE40 UP5K MHz | ECP5 MHz | UP5K FF |
  |---|---|---|---|---|
  | `weighted` | nothing | 35.0 | 88.8 | 41 |
  | `weighted --clock 25MHz` | 1 cycle split | 34.2 | 86.5 | 50 |
  | `weighted --clock 50MHz` | 4 cycles split | 66.7 | 153.4 | 67 |
  | `weighted --clock 100MHz` | 5 cycles split, still missed | 61.8 | 146.3 | 71 |
  | `gcd` | nothing | 12.8 | 32.0 | 23 |
  | `gcd --clock 25MHz` | the divider made serial | 50.3 | 147.2 | 56 |
  | `graded`, no loop | nothing, combinational | none | none | 0 |
  | `graded --clock 60MHz` | 2 cycles split, a clock given | 71.1 | 231.2 | 45 |

  At 100 MHz the estimate says 59.9 MHz and names the last path, a
  3-by-8-bit multiplication in one cycle. At 60 MHz `graded` (a product,
  a sum and a choice) is estimated at 51 MHz, its last cycle one 12-bit
  adder that can't be split, and nextpnr gives 71. Every split design stays
  under the differential tests, its answers the VM's and its VHDL's
  cycle counts the gates'.
- **VHDL.** `lane fpga --vhdl --top <function>` writes the same graph
  as VHDL-2008: an entity with the same ports, `unsigned` where the
  range starts at 0 or above, `signed` otherwise, `std_logic` for a
  flag; every node a signal, each operation sized by hand (`ext`, `low`)
  as Verilog would size it; the states an enumerated type; block RAM a
  synchronous write and a registered read. Lane's names keep their
  `__` as extended identifiers, `\speed__metres_i\` (LN-2060). A task
  system is VHDL too (`lane fpga <file> --vhdl`), the same circuit, each
  step an entity (LN-2062). Synthesized through GHDL 6.1
  (`ghdl --synth --out=verilog`) and Yosys, the VHDL gives the
  Verilog's circuit within a few cells, block RAM included:

  | Function | Verilog, iCE40 LUT4 / carry / FF | VHDL, iCE40 LUT4 / carry / FF |
  |---|---|---|
  | `gcd`, 6-bit, combinational divider | 102 / 64 / 23 | 65 / 49 / 23 |
  | `gcd` with `--divider serial` | 80 / 28 / 56 | 81 / 28 / 56 |
  | `weighted`, a state machine | 70 / 22 / 41 | 77 / 21 / 41 |
  | `weighted` with `--unroll loop_w` | 35 / 25 / 0 | 35 / 25 / 0 |
  | `histogram`, 100 bins | 329 / 164 / 143, 1 `SB_RAM40_4K` | 331 / 172 / 143, 1 `SB_RAM40_4K` |
  | `doubled`, arrays at the ports | 49 / 2 / 53 | 44 / 2 / 53 |

  GHDL builds the combinational divider smaller than Yosys does.
- **Refused** with a diagnostic naming what isn't supported: a float,
  text, a collection, an outcome or nullable value (L1200); a procedure
  as the top or a call of one outside a task's step, input and output,
  views, whole-array operations other than a fill or `.sum()`, a
  module-level variable, a shift by an amount not known when compiling
  (L1201); a `--top` that isn't a function (L1202); recursion (L1203).
- **Verified** by differential tests (`src/fpga/tests.rs`): each test
  function runs on the VM and as the circuit Yosys synthesizes from the
  Verilog, simulated gate by gate from its BLIF netlist
  (`src/fpga/blif.rs`); every result and every fault must match. The
  tests cover combinational arithmetic with every rounding, signed
  ranges, decimal and binary fixed point, choices and calls, counted,
  for-each and `-- decreases` loops, a call of a looping function
  inside an expression, register files, bit patterns, faults in
  combinational and sequential designs, records and arrays at the
  ports, block RAM (a 100-bin histogram, an 80-element parameter, a
  64-element result), unrolled loops, the serial divider with every
  rounding, and four programs with tasks: a sensor and a controller
  that share values, a producer and a consumer on a channel that fills
  and drops, a health step told of the first drop, and an interrupt
  raised inside its separation, each run by its
  test program's scenario on the VM and tick by tick on the circuit,
  every watched value and the instant it becomes visible matching; and
  a job stopped at its budget when the ticks come too fast. Yosys is YoWASP's build (Yosys 0.72 as
  WebAssembly, `pip install --user yowasp-yosys`, no administrator
  rights), found as `$LANE_YOSYS`, on the path, or in Python's user
  scripts folder; without it the tests say so and pass. Each function
  test also runs the VHDL in GHDL (6.1, the `mcode` build unzipped
  anywhere, found as `$LANE_GHDL` or on the path) and checks it gives
  the gates' results, faults and cycle counts; without GHDL it is
  skipped the same way.
- **Synthesis numbers** (Yosys 0.72: `synth` with generic gates,
  `synth_ice40`, `synth_ecp5`; examples from the tests, 2026-12-25 and
  2026-12-30):

  | Function | Kind | Generic cells (FFs) | iCE40 LUT4 / carry / FF | ECP5 LUT4 / CCU2C / FF / DSP |
  |---|---|---|---|---|
  | `scaled`: 7-bit times 7-bit | comb | 245 (0) | 103 / 8 / 0 | 0 / 0 / 0 / 1 |
  | `mixed`: guard, `if`, a divider, `rem` | comb | 712 (0) | 199 / 90 / 0 | 68 / 62 / 0 / 1 |
  | `stepped`: decimal fixed point, rounded | comb | 1,729 (0) | 718 / 120 / 0 | 21 / 71 / 0 / 6 |
  | `summed`: counted loop, n up to 20 | FSM | 149 (33) | 46 / 22 / 33 | 24 / 13 / 33 / 0 |
  | `gcd`: Euclid, 8-bit, a divider | FSM | 494 (29) | 137 / 102 / 29 | 115 / 80 / 29 / 0 |
  | `gcd`: Euclid, 6-bit, a divider | FSM | 334 (23) | 102 / 64 / 23 | 80 / 51 / 23 / 0 |
  | the same with `--divider serial` | FSM | 296 (56) | 80 / 28 / 56 | 62 / 18 / 56 / 0 |
  | `histogram`: 4-entry register file | FSM | 137 (35) | 68 / 5 / 35 | 74 / 5 / 37 / 1 |
  | `weighted`: for-each over 5 weights | FSM | 215 (41) | 70 / 22 / 41 | 30 / 7 / 41 / 1 |
  | `weighted` with `--unroll loop_w` | comb | 94 (0) | 35 / 25 / 0 | 17 / 17 / 0 / 2 |
  | `doubled`: 4-element array in and out | FSM | (memories) | 49 / 2 / 53 | 70 / 0 / 53 / 0 |

  Block RAM, a histogram of 100 bins over 300 passes:

  | Built as | iCE40 LUT4 / carry / FF / RAM | ECP5 LUT4 / CCU2C / FF / RAM |
  |---|---|---|
  | block RAM (the default) | 329 / 164 / 143 / 1 `SB_RAM40_4K` | 203 / 87 / 125 / 21 `TRELLIS_DPR16X4` |
  | registers (`--ram-from 0`) | 3,169 / 61 / 1,037 / 0 | 5,043 / 31 / 1,037 / 0 |

  ECP5 puts 100 elements of 9 bits in distributed RAM; a 1,024-element
  array is a `DP16KD` block. Tasks, the two programs of the tests:

  | Program | iCE40 LUT4 / carry / FF | ECP5 LUT4 / CCU2C / FF / DSP |
  |---|---|---|
  | sensor and controller, three shared values | 100 / 53 / 118 | 80 / 33 / 117 / 0 |
  | producer and consumer, a FIFO of 2, a loop | 289 / 73 / 110 | 162 / 33 / 110 / 6 |

  The decimal conversion's division by 1,000 is a 24-by-26-bit
  multiply, small on ECP5's multipliers and large in iCE40 LUTs (no
  `-dsp`).
- **Waiting on the owner**, built as the first option meanwhile:
  whether a module with no check left keeps a `fault__flag` (LN-1800),
  what a failed check does (LN-1801), the handshake (LN-1802), a
  choice's encoding (LN-1803), VHDL beside Verilog (LN-1804), the array
  port (LN-2050), record port names (LN-2052), which arrays are block
  RAM (LN-2053), how unrolling and the serial divider are asked for
  (LN-2054, LN-2055), how time reaches a task system (LN-2056), how
  timing is reported (LN-2059), Lane's names in VHDL (LN-2060), and how
  a clock target is met (LN-2061).
- **Not built yet** (LN-1805): outcomes, text, a pipeline that starts
  a new call every cycle (LN-1808), and the tasks L1209 refuses
  (LN-2057).

### 13.13 The WebAssembly target (implemented in stage 0)

`lane build <file.lane> --target wasi-wasm32 [--main <procedure>] [-o
out.wasm]` writes a WebAssembly module, in the binary format, written
directly as the native back end writes executables (R15, R52): no
toolchain, no crate. The module imports WASI preview 1 (`fd_write`,
`proc_exit`) and exports `_start` and its memory, so `wasmtime
hello.wasm` runs it, and so does a browser with a small WASI shim.
`language/stage0/src/wasm/README.md` has the details.

- **The same behaviour as `lane run`.** A module writes the same output
  and the same coded run-time errors, rendered as `lane run` renders
  them, and exits 70 when a check fails. What the back end can't compile
  yet is refused whole (L1320), never compiled wrong. The tests run each
  program on the VM and under wasmtime, and compare: their own
  programs, the shared stage 0 programs, bounded recursion, the
  showcases, and 300 seeds of the random-program generator; and the
  fuzz oracle (`src/fuzz/oracle.rs`) runs every random program under
  wasmtime beside the VM and the native targets (LN-2400).
- **From the IR**, as native code: the same instructions, the same
  checks kept or left out (R100). WebAssembly has no jumps, so the IR's
  jumps become nested `block`s and `loop`s by Ramsey's method ("Beyond
  Relooper", 2022): a loop at each target of a backward jump, a block
  before each place two paths meet. Lane code is reducible by
  construction; anything else is refused (L1321). Compared: Emscripten's
  relooper falls back to a dispatch variable, and Go's port to a jump
  table of resumable blocks; neither is needed here.
- **Values.** Whole numbers, characters, choices and bit patterns are
  `i64`, a flag `i32`, a float `f64` and a binary32 float `f32`. A nullable scalar is two values, the value and a
  presence flag, as Rust passes an `Option` (LN-2032). An array, text or
  record is the address of its object; a nullable one is that address
  and a presence flag, and a variable of the type has its own object, so
  storing into it copies (LN-2038). Compared: Rust's `Option<&T>` uses a
  null address instead of a flag; a copy keeps Lane's rule that a stored
  value doesn't change with what it came from.
- **Text with holes kept as a value** is made by the code that writes
  it out, with the output pointed for the moment at a text object of
  the instruction's own, sized from the text's longest form.
- **Memory is laid out when compiling** (R5): no allocator, no heap, and
  memory can't grow. Each variable that holds an array, text or record
  has its object in static memory, and so does each instruction that
  makes one. A routine that doesn't recurse has one frame at a time, so
  its objects can be static, as the main procedure's are natively
  (LN-1125). Compared: Clang and Rust keep a shadow stack in linear
  memory and a heap from `malloc`; AssemblyScript has a garbage
  collector; Zig's `wasm32-wasi` uses an allocator the program passes.
- **Recursion** (R5) uses WebAssembly's own call stack for scalars, and
  checks each cycle's depth and measures as the VM does. A routine that
  recurses can't yet hold an object of its own (LN-2033).
- **The call stack** is the engine's, so a module can't reserve it. The
  compiler bounds the deepest stack the module can use, from every
  routine's values, every call, and each cycle's stated depth, by a
  stated frame model (`src/wasm/stack.rs`: 64 bytes a frame and 16 a
  value, with room for 16 operands, plus 8 KiB for the runtime and a
  WASI call), writes the bound into the module (a `lane.stack` custom
  section), and refuses a module whose bound passes the stack the
  target gives (L1460): `stack__kibibytes` of its bakery block, or
  wasmtime's default 512 KiB (LN-2034, LN-2401). `lane run --target`
  gives the engine that stack. Compared: Clang, Rust and Emscripten
  size only their shadow stacks in linear memory (`-z stack-size`,
  `STACK_SIZE`) and leave the engine's stack to the engine, where deep
  recursion traps; Lane's recursion is bounded (R5), so its bound can be
  checked before the module runs.
- **Targets** (LN-2031): `--target wasi-wasm32`, or a bakery `target`
  block with `system: "wasi-wasm32",` (13.2), which gives the engine's
  stack and the memory (L1461). `lane run --target wasi-wasm32` builds
  the module and runs it under a WASI engine with the program's folder
  as its own: `LANE_WASM_RUNNER` if set, else the `wasmtime` command,
  else Python's wasmtime bindings running the runner `lane` carries
  (`tools/wasm/run_wasi.py`). Lane carries no engine: the compiler has
  no dependencies (R52), and wasmtime is what the module is built for
  (LN-2402). Compared: `cargo run --target wasm32-wasip1` runs a module
  through a runner named in `.cargo/config.toml`; Zig's `zig build run`
  uses wasmtime when `-fwasmtime` says so.
- **Waiting on the owner**, built as the first option meanwhile: the
  target's name (LN-2030), nullable scalars as two values (LN-2032),
  objects in routines that recurse (LN-2033), 128-bit numbers in memory
  (LN-2036), nullable arrays, text and records (LN-2038), file errors
  (LN-2039), views of parameters (LN-2040), collections (LN-2041).
- **Floats** are WebAssembly's own IEEE 754 instructions, which round
  as the VM's Rust arithmetic does, bit for bit; the checks for an
  infinite result, a zero divisor and a negative root are made where
  the VM makes them. A float in a hole is its exact decimal, and a
  bakery format rounds those digits as `formats::apply` does, by small
  routines the module carries only when a hole needs them (no C
  library, unlike Clang's `printf`).
- **128-bit whole numbers** (LN-1403) are 16 bytes in memory, as
  natively (LN-2036): sums and comparisons inline in two `i64`s,
  products and quotients by routines the module carries when it needs
  them, as Clang calls compiler-rt's `__multi3` and `__divti3`. Unit
  conversions with an offset or a fraction, and fixed-point products
  converted where they are stored (LN-1746), are worked out exactly in
  128 bits by the same routines. `to_fixed` of a float is a small
  routine that rounds as the VM does and reports overflow. A 256-bit
  whole number (LN-1940) is refused by name (L1320), as Cortex-M (L1300)
  and the FPGA (L1204) refuse it.
- **Views** (R84) are copies, each into a buffer of its own with room
  for every element of what it views, so a view reads as any array and
  keeps the elements it was made with, as on the VM (LN-1103). Compared:
  native code reads a view in place when nothing writes the array; a
  Rust or Zig slice is a pointer and a length, and a view of several
  dimensions would need strides in every later read.
- **Files** are read from the folder WASI hands the module, each byte
  checked as it is read, so the VM's stops are kept; a file that can't
  be opened is reported in WASI's words (LN-2039).
- **Text** methods are small routines carried when needed; a view of
  text is text; a named text type is text of its capacity. A view of a
  parameter of unknown length has room for the most any call passes,
  worked out over the whole program (LN-2040). `==` and `/=` of text
  compare lengths, then characters.
- **Queues, sets and maps** are fixed blocks laid out when compiling:
  a 16-byte header holding the count, the capacity and a queue's start,
  then the items, then a map's values. A queue is a ring; a set's items
  and a map's keys are kept sorted and found by binary search, so the
  order is the VM's (LN-2041). A parameter reads the capacity from the
  header.
- **Not built yet** (LN-2035): fractions, conversions of 128-bit
  numbers, module-level nullable objects, some formats, sets with an
  order of their own, arrays of text, arguments and standard input,
  `{ all := ... }` and views of arrays whose size is known only when
  running, and arrays of nullable values. A proven build (`--checks
  none`) lists each check left in the module, as natively, and writes
  it only when none is left (LN-2403).

---

## 14. Project and governance

- **License:** Apache-2.0 (R50).
- **Priority:** standing alone (R52).
- **Repository layout:**
  - `language/docs`: this document and reviews;
  - `language/stage0`: the bootstrap compiler;
  - `language/examples`: example programs;
  - `projects/`: Lane programs (Advent of Code; coreutils later).
- **CI:** builds and tests on Linux, Windows, and macOS, with a format
  check. Issue and PR templates. Commits follow Conventional Commits.
- **Still to do:**
  - create and publish the GitHub repository;
  - badges, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY, CHANGELOG;
  - release binaries;
  - a website (GitHub Pages; later generated by Cookbook);
  - a browser playground.
- **Versioning:** semantic versioning for the toolchain, plus language
  **editions** (e.g. "Lane 2027"). Certified code pins an edition, and
  new editions never change old code's meaning. An edition also pins the
  standard recipe and the lint rules.
- **Migration:** easiest from MISRA C and Simulink/AUTOSAR fixed-point
  code. The work is in supplying units, ranges, and accuracy, which
  migration often exposes as bugs. Back-to-back tests compare old and
  new behaviour within the declared accuracy.
- **Showcase projects:**
  - Advent of Code (2015 practice now; 2026 live from December 1);
  - coreutils (against the GNU test suite, calling Linux system calls
    directly);
  - a Lane RTOS / separation kernel.

---

## 15. Open questions

Each item names its entry in the findings register (`findings.md`). An
item stays here only while its entry is open or needs a decision;
settled points are in the rules above. The numbers are stable, so a
number missing here is a question that is settled.

**From the AoC 2015 samples** (full list with code examples:
`projects/advent-of-code/2015/README.md`, "Findings for the language
design"):
- copying of large arrays, records, and collections through calls: the
  VM shares them, native code copies them (LN-112);
- shared parsing helpers in a standard library (imports exist, R26, and
  the AoC days share theirs in `common/parsing.lane`) (LN-125).

**Data types**
- **Containers** (LN-055, LN-056, LN-057): `queue`, `set`, and `map` are
  decided and in stage 0 (R92, section 10.5). Still open: `remove(key)`
  for sets and maps, collections as record fields and array elements, a
  map literal for pre-filling, and the native layout. Linked lists: not
  planned (a pointer structure; index-based lists in a fixed pool could
  come later if a real need appears).

**Syntax and naming**

0a. **Bounded recursion** (LN-065, LN-550, LN-773): built, 6.1b. Open
    from it: a depth closer to the real one than the measure's largest
    start (LN-774, decision needed).

**Numbers and accuracy**

9. **Floating point:** decided (R59, R116) and built in stage 0 for
   binary64 and binary32 (5.1, LN-620). Still open: a dimensionless
   binary32 float (LN-987), ranges and proofs (LN-623), the bakery opt-in (LN-625),
   the float library (LN-627), error analysis, and the conversion
   built-ins `nearest_fraction(x, tolerance)` /
   `simplify_fraction(f, tolerance)`. (LN-025)
10. **Error tracking redesign** for feedback loops (5.4) (LN-001,
    deferred by the owner).
14. **Wide integers on small processors** (LN-107): a 64-bit (or 128-bit) value on
    an 8- or 16-bit microcontroller is compiled into multi-word
    arithmetic (add-with-carry chains, multiplication and division
    routines), as C compilers do for `uint64_t` on AVR. Slower, but the
    results are identical on every target. Ranges keep most values
    narrow. 128-bit whole numbers are built (LN-1403): on x86-64 a sum is
    `add`/`adc`, a comparison `cmp`/`sbb`, and a product or quotient of
    numbers within 64 bits one `imul` or `idiv`, in a register pair; a
    larger product or quotient and a number's text are routines
    (`wide_runtime.rs`), on numbers kept in memory between operations
    (LN-1577). 256-bit ones are built the same way on x86-64 (LN-1940):
    a sum, a difference and a negation a carry chain four words long and
    a comparison `cmp` and three `sbb`s, inline; a product (sixteen
    `mul`s), a quotient (shift and subtract, all 256 bits), a unit
    conversion, text, parsing and a float are routines
    (`huge_runtime.rs`), as Clang calls library routines for
    `_BitInt(256)`.
14x. Integer width rule (LN-106, LN-026). Direction: width follows from the declared range
    and is identical on every target (unlike C's `int`), so it is not a
    per-project setting, which would also make libraries incompatible.
    Ranges exist (5.2), and choose 128 bits beyond 64 (LN-1403) and 256
    beyond 128 (LN-1940); below
    that, storage doesn't follow them yet: stage 0's engines store every
    other whole number in 64 bits (`semantics.rs`), stopping with an error
    on overflow; narrower widths from ranges are the next step. Open: frozen widths and atomicity for shared or persisted data
    (the hardware and calibration proposal, LN-565 and LN-566).

**Verification**

19a. **Addresses without pointers** (LN-071): DMA buffers and similar need a
    hardware address. Proposal: statically placed buffers, plus one
    restricted, reported built-in for handing an address to a register,
    instead of general pointers or a Rust-style `unsafe`. Its decisions
    are LN-567 and LN-568.

**System**

21. **I/O design** (LN-125): reading lines, parsing numbers, choosing the input
    file from the command line.
22. **Calibration** storage class (LN-024): decided, as the hardware and
    calibration proposal; its decisions are LN-560 to LN-573.
23. **Concurrency and timing architecture** (11.1) (LN-072): decided
    (LN-500 to LN-512) and built on the VM, with the health step and
    timing analysis (12.3); the kernel remains.
25. Sorting arrays and a `remove(key)` for sets and maps (the containers
    themselves are R92) (LN-134, LN-057).
27. A compact language reference (LN-187). The formal grammar is
    written ([grammar.md](grammar.md)); its open points are LN-390 to
    LN-395.
