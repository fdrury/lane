# Lane findings register

Every finding about Lane has one entry here, with a stable ID. A finding
is a problem, a gap, or an open choice, found by writing Lane programs, by
a review, or while designing. Each source keeps its own text and
numbering, and shows the register ID beside each finding.

- **The owner's decision sheet** is [decision-sheet.md](decision-sheet.md):
  every `decision needed` item grouped, with a recommendation each, the
  build list for what is decided, and the decisions to make first. Its
  Part 1 is the list of what must be decided.
- **IDs** are `LN-001`, `LN-002`, and so on, in one series. An ID is never
  reused or renumbered. Entries are grouped by area, but a new finding
  takes the next free number, whatever its area.
- **A new finding gets its ID here first**, then is reported in its
  source (an AoC README, a review, the design notes) with the ID beside
  it.
- **One point, one entry.** When several sources raise the same point,
  the entry lists every source.
- **Statuses:**
  - `open`: a known problem; work can start without an owner decision.
  - `decision needed`: the owner must choose before work can go on.
  - `decided`: the owner has chosen; what remains is building it.
  - `fixed`: done; the entry cites the commit or the rule.
  - `wontfix`: will not change; the entry says why.
  - `duplicate of LN-…`: merged into another entry; the ID still
    resolves.
- **Sources** use short names:
  - "AoC 2015 finding N": `projects/advent-of-code/2015/README.md`;
  - "AoC 2016 finding N", "AoC 2016 pain point N" (its "Top remaining
    pain points"): `projects/advent-of-code/2016/README.md`;
  - "coreutils finding N", "coreutils blocker", "coreutils status":
    `projects/coreutils/README.md`;
  - "review 11-18 #N" (consensus findings), "review 11-18 other",
    "review 11-18 must-have N" (AoC must-haves):
    `review-2026-11-18.md`;
  - "safety scorecard N", "safety risk N", "safety native" (native back
    end and certification), "safety next N" (the three things to settle):
    `review-2026-11-19-safety.md`;
  - "learnability": `review-2026-11-19-learnability.md`;
  - "certification Dn", "certification 4.7 item N", "certification 7.7":
    `certification.md`;
  - "notes Rn status", "notes OQ N" (section 15, open questions),
    "notes 13.10": `design-notes.md`;
  - "showcase pack 1" (`ring-buffer-crc`, `state-machine`, ...): the
    programs under `projects/examples/`, and its README.
  - "stage 1 lexer": the stage 1 lexer in `language/stage1/` and the
    self-hosting plan, [self-hosting.md](self-hosting.md).

## Summary

Counts by area and status, as of this edit (an area is a section of this file, so an entry
sits in the section where it was registered, whatever its ID):

| Area | IDs (lowest to highest) | open | decision needed | decided | fixed | wontfix | deferred | duplicate | Total |
|------|-----|-----:|----------------:|--------:|------:|--------:|---------:|----------:|------:|
| Language design | 001-1944 | 104 | 21 | 63 | 223 | 7 | 1 | 2 | 421 |
| Consistency audit, 2026-11-29 | 987-1144 | 8 | 0 | 2 | 25 | 0 | 0 | 0 | 35 |
| Compiler and checker | 079-1386 | 18 | 0 | 0 | 21 | 0 | 0 | 0 | 39 |
| Engines and native | 106-1182 | 17 | 0 | 1 | 13 | 0 | 0 | 0 | 31 |
| Standard library | 125-139 | 8 | 0 | 1 | 6 | 0 | 0 | 0 | 15 |
| Tooling | 140-1781 | 39 | 1 | 4 | 54 | 0 | 0 | 0 | 98 |
| Certification | 143-162 | 7 | 0 | 7 | 6 | 0 | 0 | 0 | 20 |
| coreutils | 163-1170 | 27 | 0 | 7 | 12 | 0 | 0 | 0 | 46 |
| Random programs | 430-1355 | 2 | 0 | 0 | 5 | 0 | 0 | 0 | 7 |
| Showcase pack 1 | 700-709 | 10 | 0 | 0 | 0 | 0 | 0 | 0 | 10 |
| Showcase comparison | 750-752 | 3 | 0 | 0 | 0 | 0 | 0 | 0 | 3 |
| Native optimisation | 830-1354 | 4 | 0 | 0 | 2 | 1 | 0 | 0 | 7 |
| Reference card | 730-895 | 2 | 0 | 1 | 8 | 0 | 0 | 0 | 11 |
| Array operations | 680-691 | 8 | 0 | 0 | 4 | 0 | 0 | 0 | 12 |
| Publication | 753-1316 | 1 | 0 | 1 | 4 | 0 | 0 | 0 | 6 |
| Bounded recursion | 770-990 | 6 | 1 | 0 | 3 | 0 | 0 | 0 | 10 |
| Documentation | 186-909 | 2 | 0 | 0 | 10 | 0 | 0 | 0 | 12 |
| Fixed point | 920-1346 | 9 | 0 | 0 | 5 | 0 | 0 | 0 | 14 |
| Advent of Code starter kit | 1100-1415 | 3 | 5 | 0 | 7 | 0 | 0 | 0 | 15 |
| Stage 1 | 1120-1417 | 14 | 1 | 1 | 9 | 0 | 0 | 0 | 25 |
| Concurrency build | 1260-2172 | 16 | 18 | 7 | 8 | 0 | 0 | 0 | 49 |
| Text type build | 1200-1210 | 6 | 0 | 2 | 3 | 0 | 0 | 0 | 11 |
| Help audit, 2026-11-30 | 1450-1538 | 6 | 5 | 1 | 51 | 0 | 0 | 0 | 63 |
| Advent of Code 2026 feedback | 1514-1951 | 15 | 9 | 9 | 53 | 1 | 0 | 1 | 88 |
| Device registers build | 1870-1888 | 6 | 10 | 0 | 2 | 0 | 0 | 1 | 19 |
| Declared commands build | 1850-1862 | 4 | 6 | 0 | 3 | 0 | 0 | 0 | 13 |
| FPGA synthesis build | 1800-1809 | 3 | 5 | 0 | 2 | 0 | 0 | 0 | 10 |
| Regular expressions build | 1830-1839 | 1 | 6 | 0 | 2 | 0 | 0 | 1 | 10 |
| Wrapping ranges and bounded fractions build | 1890-1970 | 3 | 9 | 0 | 0 | 0 | 0 | 0 | 12 |
| Coreutils command migration | 2120-2127 | 1 | 5 | 0 | 2 | 0 | 0 | 0 | 8 |
| Run-time patterns build | 2070-2082 | 4 | 9 | 0 | 0 | 0 | 0 | 0 | 13 |
| FPGA phase 2 build | 2050-2063 | 2 | 9 | 0 | 2 | 0 | 0 | 1 | 14 |
| Declared commands, part 2 | 2140-2159 | 6 | 8 | 0 | 6 | 0 | 0 | 0 | 20 |
| Decided features build, 2026-12-30 | 2200-2211 | 2 | 9 | 0 | 1 | 0 | 0 | 0 | 12 |
| Thumb-2 target build | 2000-2009 | 5 | 5 | 0 | 0 | 0 | 0 | 0 | 10 |
| WebAssembly target build | 2030-2042 | 3 | 8 | 0 | 2 | 0 | 0 | 0 | 13 |
| Stage 1 parser build | 2090-2102 | 9 | 1 | 0 | 3 | 0 | 0 | 0 | 13 |
| **Total** | | **384** | **151** | **107** | **557** | **9** | **1** | **6** | **1215** |

Duplicates: LN-626 is a duplicate of LN-960, LN-1319 of LN-470, LN-1839 and LN-1888 of LN-1693, LN-1951 of LN-1944, and LN-2063 of LN-2171. The register's counts are
re-run whenever entries change status in bulk; if the table and the entries
disagree, the entries are right.

The owner's list of what must be decided, grouped, with a recommendation
each, is [decision-sheet.md](decision-sheet.md); it replaces the earlier
"Decisions needed, by impact" list.

### Not in the register

These record what went well, or measurements, and name no problem, so
they have no ID: AoC 2015 findings 9, 24 and 41; AoC 2016 findings 11,
12, 23, 24 and 52; the 2026-11-18 review's "What every reviewer would
keep"; the learnability review's "What is easy and good"; and the safety
review's "Promising" list.

---

## Language design

#### LN-001: Error tracking can't be proved for feedback loops
- Status: open; deferred by the owner (2026-11-20)
- Source: review 11-18 #1; safety scorecard 1; notes OQ 10, R12 status
- Rules: R12

An integrator, filter or PID loop in a never-ending context gains
rounding error every cycle, so worst-case bounds grow without limit and
the build would always fail. That is the core code of the domain.
Proposed: prove per-operation rounding only, give state variables a
declared error invariant, and prototype a PID and a small EKF first.

#### LN-002: A value's type comes from its name
- Status: decided: a value's type and unit come from its name (owner, 2026-11-20)
- Source: review 11-18 #12; safety scorecard 12; learnability (cheat-sheet test, "`__` has no single meaning", the representation letter, simplification 1); notes OQ 3, R1 status; AoC 2015 finding 8
- Rules: R1, R3, R29, R44, R70, R89, R95

Renaming a value can change its type, and most of what a newcomer must
remember is the name grammar (about 18 of 60 rules). `__` means a unit, a
type and unit, or a record type, and the representation letter sits
mid-name in maps. Choices: declare the type and check the name against
it; unit-first naming with an optional type word; or the collection kind
in the declaration word.

#### LN-003: One case rule
- Status: fixed (058b8aa), as decided (owner, 2026-11-25; K2, 2026-11-27): every constant is UPPER, whether known when compiling or worked out while running (the compiler tells them apart); variables, including record variables, are lower case (a capitalized record value is L0902); types kept a capital first letter, named text types included, until LN-1317 made them lower case (60ba3b2, 0c2307a): L0906 now warns on a capital in a type's name
- Source: learnability (case inconsistency, hardest to remember, simplification 2); review 11-18 other (UPPER_CASE for per-iteration values)
- Rules: R28, R31, R79, R93

Capitals are for fixed values (R93), but record types and record
variables are capitalized too (R79). A constant computed on each pass
reads like a compile-time constant, while a for-each item is lower case.
Proposed: UPPER for fixed values, everything else lower.

#### LN-004: Case-insensitive names clash
- Status: decided (owner, 2026-11-25): keep the error; no shadowing
- Source: AoC 2015 findings 18, 27, 35; AoC 2016 findings 45, 51, pain point 5, and its findings' introduction; notes OQ (from the AoC 2015 samples); procedure results (LN-252: `cat`'s `copied__exit_status_i` and its caller's variable); stage 1 lexer, 2026-11-29 (five renames in 1,100 lines: a result named like the function that gives it, `TOKEN__SCAN` from `token__scan`, and a procedure named like a member, `listed__tokens_status` and `LISTED__TOKENS_STATUS`)
- Rules: R28, R73, R97; L0410, L0604, L0607

A module constant `TOTAL__TEASPOONS_I` and a parameter
`total__teaspoons_i` are one name, and so are a function and the local
that holds its result. The messages now say why, once (3123873,
3eb4ce0), but this is still the most common first error of a new day.
To decide: let parameters and locals shadow module constants, or keep
the error.

#### LN-005: Nullable markers and null mechanisms
- Status: fixed (1355b32), as decided (owner, 2026-11-25): one nullable marker, always last after the representation letter (`best__position_i_n`, `found__flag_n`); on an array it marks the elements (`signals__count_i_n[729]`), and a collection takes none (its items can't be nullable). The old `_ni` is L0409, whose help gives the new name; every program and doc is migrated. The one meaning for `null` is not part of this fix
- Source: learnability (`_ni` and `_n`, three null mechanisms, simplification 3); safety risk 1
- Rules: R82, R91, R94

A nullable number has `n` before its letter (`_ni`); anything else a
bare `_n`. `null` is a value, a branch label and a discard target. With
`otherwise` gone (LN-031), `on` and the `is null` guards remain.
Proposed: always a trailing `_n`, and one meaning for `null`.

#### LN-006: `.` has many roles
- Status: fixed (b4881d8, 6f9c7f7, 16bc79d, c99d297, 65e7cec), as decided (owner, 2026-11-25): `.capacity()` and `.used()`, and `::` for module names (`other_module::f(x)`); `::` in `use` paths too, `use local common::parsing` (owner, 2026-11-29). Built (b4881d8, 6f9c7f7): `.capacity()` and `.used()` replace `.length` and `.size()`, which are L0240 and L0241 with the new spelling in their help, and `.used()` of an array is L0242; `::` in `use` paths is built (16bc79d, c99d297): `use local common::parsing`, and the earlier `.` is L0300, whose help gives the path. A name qualified by its module in an expression is built (65e7cec): `parsing::f(x)`, `common::parsing::LIMIT__COUNT_I`, `parsing::greet();`; the path is the end of one imported module's path (L1381 for none, L1382 for two), and the item is on that `use` line by its name in the file (L1383); it means what the name alone means, so the engines are unchanged; the lexer reads `::` with no space as one symbol, in `use` paths and the bakery too. What a qualified name may reach is LN-2206, holes LN-2207, stage 1 LN-2208
- Source: learnability ("`.` has seven roles", hardest to remember, simplification 5)
- Rules: R26, R58, R77, R85

`.` marks fields, methods, module qualifiers, `.length`, `.restarts()`
and named dimensions, and `.length` and `.size()` differ only by their
parentheses. Proposed: `.capacity()` and `.used()`, and `::` for
modules.

#### LN-007: Keywords with more than one meaning
- Status: fixed (be1224e): no binding order for `not`: an operand that starts with `not` in a chain of `and` or `or` is L0301, whose help writes `(not p) and q` or `not (p and q)`; the grammar says so (`NotOperand`, `OtherChain`). The other words went to the keyword review (K1 to K17)
- Source: review 11-18 other; learnability (words with several roles, stale notes)
- Rules: R27, R93

`start`, `gives`, `all`, `each`, `for`, `null` and `not` each have more
than one role, against R27. `out` is still a lexer keyword. `not a and b`
relies on an order nobody wrote.

#### LN-008: `compare`'s syntax is open, and it isn't built
- Status: fixed (7274102, 86689ad): `start context_x on compare(a, b) { above { ... } overlap { ... } below { ... } } end context_x`, on two whole numbers or two floats, each arm once (L0880), on every engine and natively; error bands wait for declared accuracies (R12, LN-001)
- Source: notes R20 status, OQ 6, 13.7; learnability (two dispatch shapes, simplification 6); showcase pack 1
- Rules: R17, R20, R81

The three-way `compare` is decided, but not its syntax, and stage 0
doesn't have it. As sketched it lacks `start`, unlike `on`. Proposed:
`start context_x on compare(a, b) { ... }`, leaving three context heads
(`if`, `for`, `on`).

#### LN-009: The dispatch-header alternative
- Status: wontfix (owner, 2026-11-25): the dispatch-header form is retired; `on` with arms is the one way
- Source: notes R47 status, OQ 7; review 11-18 #5
- Rules: R46, R47, R55

The owner's dispatch-header form is still listed as an alternative to
arms on the `start` line. Decide it, or retire it.

#### LN-010: Views: second meanings, aliasing, timing
- Status: fixed (4430c20, 0150d01): ranges are written `a .. b` everywhere, both ends included: declared ranges (`range 0 .. 120`, `range 0.0 .. 60.0 delta 0.001`), views (`line__text[first + 6 .. first + 12]`, `[first + 6 .. last]` to the end, an empty view ending one before its start) and runs of bits (`bits[first + 3 .. first + 14]`); the parser works out a view's length, `end - start + 1`, term by term (`view_ends.rs`), so the engines and native code are unchanged; `range 0 to 120` is L0230 and `[s for n]` L0231, each with the new form in its help; an end before one before the start is L0232, an end with no anchor L0827, one with two L0826; both lexers read `1..5` as three tokens (LN-1127); every program, test, message, `lane help`, the grammar, the card and the design notes are migrated (decided by the owner, 2026-11-26)
- Source: learnability (simplification 7); safety risk 10
- Rules: R21, R84

`[6 for all]` gives `all` a second meaning ("to the end"); proposed
`[6 for rest]`. Views also raise aliasing with result slots and timing
that depends on text content (against R21), and a column view would
need a stride.

#### LN-011: `count` is overloaded
- Status: fixed (0eb7f65, 3a2ea27): the `index` unit is built (LN-1013). Before: decided (owner, 2026-11-25): add an `index` unit; `count` stays the word for "how many"; nullable results replace sentinels
- Source: learnability ("`count` is overloaded", simplification 8)
- Rules: R44, R99

`count` holds indices, positions, lengths, IDs, and sentinels such as
`NOT_FOUND__COUNT_I := -1`. Proposed: an `index` unit, and nullable
results instead of sentinels.

#### LN-012: A bound on restarting contexts
- Status: decided (owner, 2026-11-25): the bound is written `-- decreases …;`; required in proven builds, a warning in development builds. Built (33bffa6, af42491): the line is read, checked (a whole number, first in a loop's one block), and run by a development build (at least 0 as each pass starts, smaller at each `restart`, L1024); it is required on loops not bounded by construction (L0955, LN-606), and proved when it is a sum of stepped variables; a proven build refuses one not proved (L0917)
- Source: notes OQ 20, R77 status; AoC 2016 finding 22; safety risk 8; certification D7
- Rules: R7, R77

A loop with no variant hung on bad input (2016 day 10), and `.restarts()`
can overflow in a never-ending context, the class of the 787 GCU and
Patriot counter bugs. Proposed: each `restart` must make a declared
variant decrease, and `.restarts()` in a never-ending context needs a
declared bound.

#### LN-013: Declarations come before the guards that make them safe
- Status: fixed via LN-199 (R112, 34ee550)
- Source: AoC 2016 findings 27, 28, the note after 43, pain point 1
- Rules: R82, R97

R97 puts every declaration first, so an initializer can't rely on a
guard. Code opens a context or an `on` only to declare after a guard,
up to eight levels deep, and 2016 day 17 hashes each route before the
guard that skips it. Proposed: let `leave`, `restart` and `return … if`
guards stand among the declarations.

#### LN-014: A value chosen by a condition needs a placeholder
- Status: fixed via LN-199 (R112, 34ee550): `tee` declares `variable open__open_result;` and assigns it in both arms
- Source: coreutils finding 1
- Rules: R97, R100

Every variable is initialized where it is declared, so `tee` writes a
value that is always replaced. Initializing with `create_file` would
have emptied the file before `-a` was read, a real bug. Proposed:
`variable x__t;` with no value when every path assigns it before it is
read (definite assignment, as in Ada, Java and Rust).

#### LN-015: Effects: reading the outside world
- Status: fixed (fc0951f): functions stay pure; `read_file`, `file_length`, `argument_count`, `argument` and `standard_input` are for procedures only, as the file built-ins were (L0622, help "make it a procedure"), and no proof line reads them (L0908); a procedure reads them anywhere in an expression. The coreutils and the AoC day 7 test copies pass what was read as a parameter, or became procedures
- Source: review 11-18 #7; safety scorecard 7; notes OQ 19 and OQ (from the AoC 2015 samples); AoC 2015 finding 21; coreutils finding 2
- Rules: R37, R53, R72; L0622

`read_file` and `file_length` can still be called from functions, so a
"pure" result depends on the file system, while the process built-ins
are for procedures only (L0622). Procedures give no results, so state
that a read changes (a stream's position) can't be put in a helper.
Proposed: an effect class for reads of files, registers and the like,
and user effect functions callable only from procedures.

#### LN-016: Frame contracts (`global`, `depends`)
- Status: decided (owner, 2026-11-26): start the prover, with flow contracts, written `-- derives x from (a, b);` (LN-543); no `global` (LN-545). Built (43de500): every routine's flow is derived, written lines are checked, `lane flow` prints it
- Source: review 11-18 #7; safety scorecard 7; notes OQ 19
- Rules: R53
- Proposal: [prover.md](proposals/prover.md); decisions LN-540 to LN-553

Without frame contracts, a modular proof must assume that every
procedure call changes all the state it can reach. Proposed: SPARK-style
contracts, checked against the `.liner` specs.

#### LN-017: Escape hatches for proof
- Status: decided (owner, 2026-11-26): checked narrowing with an outcome, and per-variable predicates; no `assume`
- Source: review 11-18 #3; safety scorecard 3; notes OQ 16, OQ 17
- Rules: R22, R98, R100

Code driven by input can't be proved without checks, and solvers give
up on nonlinear fixed point. Proposed: a checked `narrow x into T`
outcome (fits, too low, too high), per-variable predicates, and reviewed
`assume … because "…"` lines listed in reports. Ranges on each
declaration (R22) cover part of it.

#### LN-018: Validating outside values where they enter
- Status: decided (owner, 2026-11-26): checked narrowing with an outcome, and per-variable predicates; no `assume`
- Source: notes OQ 18; certification D3; AoC 2015 finding 43
- Rules: R100

R100 makes the validation of values from hardware, files and other
partitions live code. Its form, and how the validated range then counts
as proved, aren't designed. Most checks kept in the AoC days are of this
kind (195 of 621 stores). D3 depends on it.

#### LN-019: The prover must not decide the generated code
- Status: decided (R110): the prover never changes the generated code
- Source: review 11-18 #2; safety scorecard 2; notes OQ 15; certification D3 (c), section 5
- Rules: R34, R100

If widths or kept checks follow the prover's results, the object code
depends on the prover and solver versions. That breaks reproducible
builds and makes the prover a TQL-1 tool. Described but not yet a rule:
code generation uses only declared ranges and fixed rules, and the
prover only accepts or rejects.

#### LN-020: Defensive code and the dead-code rule
- Status: decided (R100)
- Source: review 11-18 #4; safety scorecard 4
- Rules: R49, R100

Plausibility checks against bit flips are provably dead in the abstract
machine. R100 decides it: protection against hardware faults belongs to
the system (ECC, lockstep cores), and validation of outside values is
live code, not defensive code.

#### LN-021: `else if` read as first match
- Status: fixed (R55, de3086a)
- Source: review 11-18 #5; safety scorecard 5
- Rules: R55

Exclusive `else if` arms crashed where C, Ada and Python programmers
expect the first true arm to win. Arms are now evaluated in order, and
the first true arm runs.

#### LN-022: Every loop carried a four-line `else`
- Status: fixed (R49 narrowed, R51, 1b3d15a)
- Source: AoC 2015 finding 2; review 11-18 #6; safety scorecard 6
- Rules: R49, R51

Only a chain with `else if` needs a final `else` now, and `x++;`
exists; 2015 day 5 went from 141 to 108 lines. L0210 (a comment on an
`else` that only exits) is still an error, not a lint.

#### LN-023: C interoperability
- Status: decided (R54; R35 deferred)
- Source: review 11-18 #8; safety scorecard 8; notes OQ 24
- Rules: R35, R54

AUTOSAR calls the application from C, and test harnesses need C. C
calling Lane is decided (R54) and planned; its details (OQ 24) and the
build are still to come. Lane calling C is deferred.

#### LN-024: Calibration parameters
- Status: decided (owner, 2026-11-26): one hardware and calibration proposal (with LN-026 and LN-071); the proposal is written; its decisions are LN-560 to LN-573
- Source: review 11-18 #9; safety scorecard 9; notes OQ 22, 11.2
- Rules: R53
- Proposal: [hardware-and-calibration.md](proposals/hardware-and-calibration.md) 7; decisions LN-569 to LN-573

Parameters tuned while the vehicle runs (XCP, A2L) would break constant
folding and proofs that use constant values. Proposed: a `calibration`
storage class, never folded, proved over its whole declared range, with
A2L generated from recipes.

#### LN-025: Floating-point rules
- Status: fixed for binary64 (7274102, 86689ad): `_f` names, `0.5f` literals, `+ - * /` rounded to nearest even with no FMA and no flush to zero, a zero divisor L1002 and an infinite result L1009, `compare` only (L0881), `to_float` and the five rounding methods, the exact decimal in holes; on the VM and natively with SSE2 scalar instructions, bit for bit (design notes 5.1); binary32 fixed by LN-620 (7f12041), exponents by LN-621 (939d0e7), inexact literals listed by LN-624 (dc3807e), 4-byte binary32 storage natively by LN-988 (7cf72f3). Open parts: LN-622 to LN-623, LN-625 to LN-627, LN-987
- Source: review 11-18 #10; safety scorecard 10, risk 5; notes OQ 9, R59 and R60 status
- Rules: R59, R60

Floats are allowed but discouraged (R59), without the rules the reviews
asked for: NaN and infinity, rounding mode, contraction (FMA),
flush-to-zero, float-to-whole conversion, and `nearest_fraction`.
Proposed: an opt-in profile with binary32 and binary64, nearest-even, no
contraction, no NaN or infinity, `compare` only. Not built.

#### LN-026: Frozen widths and atomic access
- Status: open (owner, 2026-11-26: one hardware and calibration proposal, with LN-024 and LN-071): the proposal is written; its decisions are LN-565 and LN-566
- Source: review 11-18 #11; safety scorecard 11; notes OQ 14x
- Rules: R22, R86
- Proposal: [hardware-and-calibration.md](proposals/hardware-and-calibration.md) 5; decisions LN-565, LN-566

A range change in a recipe can silently resize a value, breaking A2L
types, layouts stored in the field, and debug information. A value that
crosses into 64 bits on a 32-bit core tears under interrupts. Proposed:
freeze the widths of calibrated, measured, persisted or shared data, and
review the layout report as a configuration item.

#### LN-027: Implicit unit conversion
- Status: fixed (R25, a12c3bf, 6dca5d8)
- Source: review 11-18 #13; safety scorecard 13, risk 6
- Rules: R25

A conversion is implicit only when it is exact. One that can round names
its rounding after the value, never converts into a set item or map
key, and is listed by `lane units`.

#### LN-028: Angles and wrapping arithmetic
- Status: fixed (e7e2083): a wrapping range, `range 0 .. 359__degrees_i wrapping` (before any delta), on whole numbers and fixed point; arithmetic only by `+% -% *%` onto the circle, `==` and `!=`, plain arithmetic and orders L1282, `shortest_difference(a, b)`, `to_plain(x)` to leave it (L1283), readings (L1288); lowered to plain arithmetic the ranges prove, so native code has no check; on the VM and natively, with a random sweep and fuzzing; decisions LN-1890 to LN-1893, not built LN-1894
- Source: review 11-18 #14; safety scorecard 14; notes OQ 12
- Rules: R18, R63

Radians now exist beside turns (R18). Still open: wrapping (modular)
arithmetic for headings and timers; wrapping bit patterns cover hashes
only.

#### LN-029: The scope of the plan
- Status: wontfix (R52)
- Source: review 11-18 #15; safety scorecard 15, next 3
- Rules: R52

The reviewers called the plan (a self-hosted compiler, many targets, an
own prover, a WCET tool, an RTOS, qualification) many person-decades,
and asked to defer R90 and record and replay. The owner keeps it:
standing alone takes priority (R52).

#### LN-030: Hidden changes through methods
- Status: fixed (R85, R92, 51fcb70)
- Source: safety risk 4, next 1; learnability (R85 against R37 and R92, simplification 4)
- Rules: R37, R85, R92

`x.f();` and `take_*` changed values with no visible `:=`. A change is
now always written `x := x.f(...);` (the statement form is L0809), and
collection methods never change the collection.

#### LN-031: Defaults that hide absence (`otherwise`)
- Status: fixed (R91, c6ff28a)
- Source: AoC 2015 findings 30, 39; safety risk 1, scorecard 4
- Rules: R82, R91

`find(":") otherwise 0` turned malformed input into a plausible 0. There
is no null default now. The 71 defaults in the AoC days became guards
and outcomes, which exposed four silent bugs.

#### LN-032: `add` on a full collection has no outcome
- Status: decided (owner, 2026-11-26): `add` needs a proof of room, as an index does; no outcome
- Source: safety risk 1, next 1; certification D3
- Rules: R38, R92

Adding to a full queue, set or map stops the program (L1018). A
certified build with no run-time checks (D3) needs either an outcome
(`full`) or a proof that the collection has room.

#### LN-033: Sorted collections: keys, equal items, timing
- Status: decided (owner, 2026-11-26): exact keys only; a heap later; timing documented by capacity; docs advise bucketing or a sorted queue for values that carry error; no tolerance form on `compare` (developers write their own tolerance function)
- Source: safety risk 7
- Rules: R17, R24, R88, R92, R103

Keys that carry error can't use `==` or `<`, a set used as a priority
queue merges equal entries, and insertion cost and WCET aren't stated
as a function of capacity. Proposed: exact keys only, a separate heap,
and stated timing. Items sort by declaration order (R92, R103), not by
R24's reordered layout.

#### LN-034: Array parameters of any length
- Status: decided (owner, 2026-11-26): a proven build needs a stated maximum length on every any-length array parameter (`-- requires x.capacity() <= MAX;`)
- Source: safety risk 9, next 2
- Rules: R75

The proofs and WCET of a function with a `name[]` parameter depend on
its call sites. Proposed: require a maximum length in `requires`.

#### LN-035: No hardware access model
- Status: fixed in part (65077b1): registers are built on the VM (LN-560 to LN-563, design notes 11.3): one access of the register's width, in source order, never merged, split or removed; a read record and a write record, so a write-1-to-clear field is its own field; read-to-clear marked `read_clears`. Still open: barriers (LN-564), unlock sequences, interrupt priorities beyond deadlines, and native code on a bare-metal target (LN-1879)
- Source: review 11-18 other; notes 11.3
- Rules: R53, R62
- Proposal: [hardware-and-calibration.md](proposals/hardware-and-calibration.md) 4; decisions LN-560 to LN-564 (unlock sequences and watchdogs left for later)

Read-to-clear and write-1-to-clear fields, required access width,
barriers, unlock sequences (ENDINIT), interrupt priorities and volatile
access aren't designed yet.

#### LN-036: Automotive topics not covered
- Status: open
- Source: review 11-18 other

E2E protection, freedom from interference, watchdogs, NvM, ECC RAM
initialization, linker sections, and binary delivery with proof
certificates.

#### LN-037: No sample time or multirate typing
- Status: open
- Source: review 11-18 other

The sample time (`dt`) and discretization are the heart of control code,
and nothing in the types carries them.

#### LN-038: No user generics
- Status: wontfix (R16)
- Source: review 11-18 other
- Rules: R16

Without generics, each container or solver is a built-in (a larger
qualified core) or a hand copy. R16 stands: the language provides
fixed-capacity building blocks.

#### LN-039: Parentheses around comparisons inside `and` and `or`
- Status: decided (owner, 2026-11-25): keep the parentheses around comparisons inside `and` and `or`
- Source: review 11-18 other; notes OQ 8
- Rules: R14

"A comparison binds tighter" is the same in every language, so
`(a < b) and (c < d)` could drop its parentheses safely.

#### LN-040: No precedence means deep parentheses
- Status: wontfix (R14)
- Source: AoC 2015 finding 36
- Rules: R14

`((a - b) - (2 * y)) - 1` is the price of having no precedence, which is
a founding rule.

#### LN-041: No conditional expression
- Status: open
- Source: AoC 2015 finding 19; review 11-18 must-have 5
- Rules: R47, R69

Choosing between two values needs a variable, a default and a context.

#### LN-042: `return` had no `if` form
- Status: fixed (R47)
- Source: AoC 2015 findings 5, 19; notes OQ (from the AoC 2015 samples)
- Rules: R47

`return city__count if same__flag;` works now, like `leave … if`.

#### LN-043: Counted loops
- Status: fixed (R76, R77, 5042bb7)
- Source: AoC 2015 finding 15; review 11-18 must-have 5
- Rules: R76, R77

For-each contexts and `context_x.restarts() < N` replace the five-line
counted loop and its off-by-one.

#### LN-044: One result per function
- Status: fixed (R79, R82, R38; fac55de, 2c298c7)
- Source: AoC 2015 findings 1, 12; review 11-18 #7, must-have 2
- Rules: R38, R79, R82

Records, nullable results and outcomes give several results, or "none",
from one function.

#### LN-045: Containers, and maps keyed by text
- Status: fixed (R92, R95, 239de47)
- Source: AoC 2015 finding 10; review 11-18 must-have 4
- Rules: R88, R92, R95

Queues, sets and maps with fixed capacity, and named text types as map
keys, replaced hand-hashed tables and parallel arrays.

#### LN-046: No choice types
- Status: fixed (R80, R81, fac55de)
- Source: AoC 2015 finding 16
- Rules: R80, R81

Choices and `on` replace bare numbers; leaving a member out is L0811.

#### LN-047: Arrays indexed by a choice
- Status: fixed (R102, 32ab584)
- Source: AoC 2015 finding 34; AoC 2016 finding 4
- Rules: R102

Turning tables and register files are constant arrays indexed by a
choice, with no `on`.

#### LN-048: Bit operations
- Status: fixed (R63, e724ac1)
- Source: AoC 2015 finding 6; review 11-18 must-have 7
- Rules: R63

#### LN-049: Sorted sets sorted only smallest first
- Status: fixed (R103, ddef84b)
- Source: AoC 2016 finding 5
- Rules: R103

A set names its own order, so "most common first, ties alphabetical" no
longer stores a negated count.

#### LN-050: Text couldn't be sliced or compared in parts
- Status: fixed (R84, 239de47)
- Source: AoC 2015 finding 11
- Rules: R21, R84

Views, `starts_with`, `find`, and whole-array `:=` and `==` replaced
character-by-character comparison.

#### LN-051: Rows of a 2-D array, and example input
- Status: fixed (86b2804; `\n` in literals)
- Source: AoC 2015 finding 26; AoC 2016 findings 2, 10
- Rules: R42, R84

A row is read where an array is read and assigned whole
(`grid[i] := row;`), and an example input is one literal with `\n`.

#### LN-052: Arrays couldn't be initialized from a call
- Status: fixed (R42)
- Source: AoC 2015 finding 3
- Rules: R42

Every day now declares `input__text[INPUT_CAPACITY__COUNT_I] := read_file(...)`
in one step.

#### LN-053: An array can't be refilled in one statement
- Status: decided via LN-204
- Source: AoC 2015 finding 4
- Rules: R42

`grid__flag := { all true };` is L0201: the fill form is only an
initializer.

#### LN-054: Record literals are long
- Status: open
- Source: AoC 2015 finding 23; showcase pack 1; stage 1 lexer, 2026-11-29 (a step function that changes one field of a four-field state record writes all four, nested records too: `made__scan`, `proof_mark__scan`, `semicolon__scan` in `language/stage1/lexer.lane`; Ada 2022 writes `(S with delta Proof_Open => True)`, Rust `State { proof_open: true, ..s }`)
- Rules: R87

A literal names every field, one per line, so a two-field record takes
four lines. Recipes have no constants, so capacities are repeated by
hand.

#### LN-055: No constant collections
- Status: open
- Source: AoC 2015 finding 28; notes OQ (containers)
- Rules: R83

A fixed table is a `variable` map filled by assignments. Wanted: a
constant collection with a literal.

#### LN-056: Collections can't be fields, elements or payloads
- Status: open
- Source: AoC 2015 finding 40; notes OQ (containers)
- Rules: R38, R92

A record can't hold a collection, so an outcome can't carry "the map, or
the malformed line", and readers that build a collection read their
lines in the procedure instead.

#### LN-057: No `remove(key)` on sets and maps
- Status: open
- Source: notes OQ (containers), OQ 25
- Rules: R92

#### LN-058: A local can't take its argument's shape
- Status: fixed (b66d80b): `variable copy__count_i[same as xs__count_i] range ? := xs__count_i;` declares, in a routine, a copy of an array parameter with its lengths and dimensions' names, in storage of the most the routine's `-- requires` states per dimension (`xs.capacity() <= N`, `< N`, `== N`; `grid.y.capacity()` for a named one) or the parameter's own size, on the VM and natively, Windows and Linux alike; lowered after parsing to a held view (LN-1103) that is always copied. Naming no array parameter, or another starting value, is L0868; a most not stated is L0869. Compared: C99's variable-length arrays size the stack when running (MISRA C rule 18.8 forbids them), Ada sizes a secondary stack when running, SPARK keeps Ada's form; Lane takes Ada's spelling and fixed storage. An array result's size, and a shape with no copy, are LN-1773
- Source: AoC 2016 findings 20, 39; notes OQ 13a; owner, AoC 2026 day 4, 2026-12-25 (LN-1652)
- Rules: R42, R75

A function's locals and result have constant sizes, so 2016 day 8's
screen is always 6 by 50, and day 16's example builds a 35-million
character array to grow "1" into "100". To decide: a local declared as a
copy of an array parameter, and how an array result's size is stated.

#### LN-059: Giving a number its unit takes a constant
- Status: open
- Source: AoC 2015 finding 38; AoC 2016 finding 35
- Rules: R96, R101

A number parsed by hand is a `count`, and giving it a unit takes a
`ONE__X_I` constant (`GROUND + (restarts() * ONE__FLOORS_I)`). Wanted: a
lighter way.

#### LN-060: Guards fit only `leave`, `restart` and `return`
- Status: open
- Source: coreutils finding 6
- Rules: R47, R51

`length__count_i += 1 if not in__flag;` is L0201. Proposed: a trailing
guard on `++`, `--`, `+=` and `-=`.

#### LN-061: No guard form for outcomes
- Status: open
- Source: coreutils finding 4; coreutils third chunk (`sort`: `result is FAILED__WRITE_RESULT` is L0201)
- Rules: R38, R91

Each `write_file` takes ten lines of `on` when most callers only stop or
report. Proposed: `leave context_x if w is FAILED__WRITE_RESULT;`.

#### LN-062: A nullable value can't be compared with a present one
- Status: fixed (bc08b3c, R114), as decided (owner, 2026-11-20): a nullable value is checked against null before it is compared with anything other than null (L0815, whose help writes `(x__count_i_n is not null) and (x__count_i_n == TARGET__COUNT_I)`), and when comparing two nullables both are checked (with only one checked, the other is L0815); `a_nullable_value_is_compared_after_a_test` in `tests_findings_2016.rs`
- Source: AoC 2016 finding 50
- Rules: R82, R91, R94, R106

"Is the operand register c?" is `(x is not null) and (x == C)`, written
out each time. Fix: allow `==` and `!=` between a nullable value and a
present one (a flag, not a default), or name the `and` form in L0815's
help.

#### LN-063: Digit separators
- Status: fixed (R105, bc08b3c)
- Source: AoC 2016 finding 42
- Rules: R105

`4_294_967_295` is to be built. The grouping rule (threes for decimals
of five or more digits, fours for hex and binary) is still to confirm.

#### LN-064: Rounding on whole-number division
- Status: fixed (R104, bc08b3c)
- Source: notes OQ 11, R65 status
- Rules: R25, R65, R104

Division that can leave a remainder names its rounding, as a conversion
does. To be built.

#### LN-065: Bounded recursion syntax
- Status: fixed (b9b48c9): recursion allowed with an explicit maximum depth on a proof line, `-- recursion <= N;` with a `-- decreases` measure, so stack size stays known (owner, 2026-11-25, and LN-550). Built on the VM and natively, with a frame per call: checked when compiling (L0619, L0940, L0941, L0912), when a development build runs (L1040, L1041), and proved for a proven build (L0917); the stack counts `N + 1` frames of the cycle (design notes 6.1b). Follow-ups LN-770 to LN-777
- Source: notes OQ 0a, 0d; showcase pack 1
- Rules: R5

A contract-style line such as `recursion at most 64;`, with a measure
that decreases, settled together with `requires` and `ensures`. Settled
as `-- recursion <= N;` (LN-550).

#### LN-066: Bounded fractions (`_r`)
- Status: fixed (7a19847): bounded fractions as locals, parameters and results: `range LOW .. HIGH denominator D` (L1296, L1297), exact `+ - * /` and comparisons, a store that may not fit names one of the five roundings to the nearest fraction inside the bound (L1291, L1294), whole numbers in exactly and out by a rounding (L1292), holes show `7/3`, units kept (L1293); lowered to a record and Lane functions, so the VM and native code agree; decisions LN-1895 to LN-1897, LN-1899 and LN-1900, not built (with `_q` conversions) LN-1898
- Source: notes OQ 1
- Rules: R70

A value with "resolution 1/10" that can still hold 1/3 exactly. Candidate:
numerator and denominator stored, the denominator bounded, results
rounded to the nearest such fraction.

#### LN-067: Units with SI prefixes
- Status: decided (owner, 2026-11-26): no built-in units and no automatic prefixes; each unit is declared (`unit kilometres equals 1000 * metres;`)
- Source: notes OQ 4
- Rules: R74

Whether prefixed units need explicit renderings.

#### LN-068: Syntax for array operations, variants and test doubles
- Status: decided in part (owner, 2026-11-26); array operations built (f47afdc, 78ec8bb): array operations with a lint that suggests them over element-wise loops (option a); the design is written and its decisions are LN-590 to LN-599; variants in the bakery; test doubles through `.liner` files, called "doubles"
- Source: notes OQ 6, R43 status
- Rules: R34, R43
- Proposal: [array-operations.md](proposals/array-operations.md); decisions LN-590 to LN-599

Substitution at the `.liner` boundary (variants, test doubles) isn't
built, and its syntax, like that of array operations, isn't settled.

#### LN-590: Operators on whole arrays
- Status: fixed (f47afdc): built as recommended: the operators other than `==` and `!=` (LN-680) work element by element on arrays and views, on every engine and natively (design notes 10.7)
- Source: [proposal](proposals/array-operations.md) 2; related LN-068
- Rules: R14, R56, R84

Options: (a) the existing operators work on arrays element by element, and the types decide; (b) a dotted form, `a .+ b`, as in Julia; (c) no operators, named functions only. Recommended: (a); a dotted form is a second spelling.

#### LN-591: Broadcasting
- Status: fixed (f47afdc): built as recommended: a single value beside an array; lengths compared when compiling (L0922) or before the pass (L1011)
- Source: [proposal](proposals/array-operations.md) 2.3; related LN-068
- Rules: R14, R56, R84

Options: (a) a scalar may stand beside an array, and nothing else; (b) nothing, fill with `{ all := ... }` instead; (c) also a lower-dimension array, matched by name. Recommended: (a).

#### LN-592: How reductions are written
- Status: fixed (f47afdc): built as recommended: the six reductions, reserved helper names (K18), ranges from the declarations
- Source: [proposal](proposals/array-operations.md) 3; related LN-068
- Rules: R14, R56, R84

Options: (a) helpers on the array: `.sum()`, `.minimum()`, `.maximum()`, `.count_of(v)`, `.all_of(v)`, `.any_of(v)`; (b) keywords such as `sum of a`. Recommended: (a): no keyword, and it follows `.find()`.

#### LN-593: Reductions of an empty view
- Status: fixed (f47afdc): built as recommended: `.minimum()` and `.maximum()` are `_ni` unless every length is known above 0 when compiling
- Source: [proposal](proposals/array-operations.md) 3.3; related LN-068
- Rules: R14, R56, R84

Options: (a) a nullable result, plain when the length is proven above 0; (b) a proof obligation that the length is above 0; (c) a named default. Recommended: (a).

#### LN-594: Masks and conditional updates
- Status: fixed (f47afdc): built as recommended: no masked form; a conditional update stays a loop, which the lint never flags
- Source: [proposal](proposals/array-operations.md) 4; related LN-068
- Rules: R14, R56, R84

Options: (a) none: conditional updates stay loops, and comparisons give flag arrays; (b) `where` masked assignment, one new keyword; (c) a three-array selection function. Recommended: (a), then revisit after counting masked loops in the Advent of Code programs.

#### LN-595: Overlap of a target view and a source view
- Status: fixed (f47afdc): built as recommended: L0923, and L0924 for a single value read from the target
- Source: [proposal](proposals/array-operations.md) 2.5; related LN-068
- Rules: R14, R56, R84

Options: (a) refuse it unless they are the same view or provably disjoint; (b) allow it, as if the source were copied first (a hidden temporary). Recommended: (a).

#### LN-596: Renaming dimensions in a view: `x is row`
- Status: fixed (f47afdc): built as recommended, with the array's own name first as in a call (LN-681): `other__count_i[row is x, col is y]`; a transpose stays an argument's (L0639); a ranged dimension can't be renamed yet (LN-682)
- Source: [proposal](proposals/array-operations.md) 6.1; related LN-068
- Rules: R14, R56, R84

Options: (a) yes, rename only, same order; (b) no, write the loop; (c) yes, and allow reordering (a transpose). Recommended: (a).

#### LN-597: The lint's level
- Status: fixed (78ec8bb): built as recommended: L0927 and L0928 are warnings in every build; counter-variable loops not read yet (LN-683)
- Source: [proposal](proposals/array-operations.md) 8; related LN-068
- Rules: R14, R56, R84

Options: (a) a warning on by default in development and proven builds, never an error; (b) a note shown only with `lane check --lint`; (c) an error in `--proven` builds. Recommended: (a); it flags only loops whose array form is exact, so it has no silencing.

#### LN-598: Does the lint flag reductions
- Status: fixed (78ec8bb): built as recommended: L0928 for sums, counts, minimum, maximum, all and any
- Source: [proposal](proposals/array-operations.md) 8.3; related LN-068
- Rules: R14, R56, R84

Options: (a) yes, sum, minimum, maximum, count, all and any loops too; (b) element-wise loops only. Recommended: (a).

#### LN-599: A function applied to each element
- Status: fixed (f47afdc): built as decided: `x.each(f, extra...)`, a named pure function of the program, extra arguments passed unchanged to every call, no lambdas or procedures (L0926); built-ins not yet (LN-687)
- Source: [proposal](proposals/array-operations.md) 8.4; related LN-068
- Rules: R14, R56, R84

Options: (a) not now: the loop stays and the lint does not flag it; (b) allow `a := f(b)` for a pure function of one element, and flag loops that do it. Recommended: (a): it opens questions on units of results and on functions with outcomes.

#### LN-069: Units of intermediate results
- Status: wontfix (owner, 2026-11-26): intermediate results need no declared unit; the checker works them out
- Source: notes OQ 13
- Rules: R4, R96

#### LN-070: Domain types, quantity kinds and declared operations
- Status: wontfix (owner, 2026-11-26): telling apart quantities that share a unit is the developer's job, through naming
- Source: notes OQ 13b, R4 status, 13.7
- Rules: R4

Dimensions are checked, but quantity kinds (torque and energy share a
dimension), declared operations and domain types in recipes aren't
designed or built.

#### LN-071: Hardware addresses without pointers
- Status: open (owner, 2026-11-26: one hardware and calibration proposal, with LN-024 and LN-026): the proposal is written; its decisions are LN-567 and LN-568
- Source: notes OQ 19a, R62 status
- Rules: R62
- Proposal: [hardware-and-calibration.md](proposals/hardware-and-calibration.md) 6; decisions LN-567, LN-568

DMA buffers need an address. Proposed: statically placed buffers, and one
restricted, reported built-in that hands an address to a register. The
proposal goes further: DMA streams are channels with a device at one
end, and no Lane code holds an address; the runtime's drivers get them
from tables the build generates.

#### LN-560: Where devices and registers are declared
- Status: fixed (65077b1): built as decided (owner, 2026-11-30, (a)): a target file per chip in the bakery's form (`chip`, `region`, `peripheral`, `register`; L1260 to L1262), written with a recipe of its records by `lane import svd` (L1266), named by a target block's `chip` (LN-1871), which a program names with `target:` (LN-1870); DMA streams are not in it yet (LN-567)
- Source: [proposal](proposals/hardware-and-calibration.md) 4.1; related LN-035, LN-520
- Rules: R34, R48, R53

Options: (a) a target file per chip in the bakery's `key: value` form
(regions, registers with address, encoding, read and write records and
reset value, DMA streams), generated from the vendor's SVD file by
`lane import svd`, checked in and reviewed, and named by the bakery's
`target` block; (b) in each project's bakery; (c) address clauses in
source, as Ada. Recommended: (a): registers belong to the chip, one file
serves every project on it, and no address appears in source.

#### LN-561: How code reaches a register
- Status: fixed (65077b1): built as decided (owner, 2026-11-30, (a), with LN-573's names): a parameter ending `_device`, wired by a bakery `device` block (LN-1872), used only by `read_device` and `write_device` (L0854, L0855, L1264), each one access of the register's width in source order; on the VM, and natively as instruction selection only (LN-1879)
- Source: [proposal](proposals/hardware-and-calibration.md) 4.2, 4.3; related LN-035, LN-512
- Rules: R37, R53, R89

Options: (a) a connection parameter ending `_register`, wired by name in
the bakery, used only by the built-in procedures `read_register` and
`write_register`, each exactly one access of the encoding's width, in
source order, never merged, split or removed; (b) a whole peripheral as
one parameter; (c) registers by name from any procedure. Recommended:
(a) now, (b) later for large peripherals: the registers a step touches
are in its signature.

#### LN-562: Register fields with effects, and read-modify-write
- Status: fixed (65077b1): built as decided (owner, 2026-12-02, (a)): the target file names each register's `reads` and `writes` records; a write takes the whole write record, every field named (L0806), and the read record written back is L1264; `read_clears` is recorded (LN-1880)
- Source: [proposal](proposals/hardware-and-calibration.md) 4.4; related LN-278
- Rules: R87, R100

Options: (a) each register names a read record and a write record (one
record when every field reads and writes alike); access modes follow
from which record holds a field, a "write 1 to clear" bit is a different
field in each, and every write names every field; (b) one record with
built-in access marks on encoding lines, and the compiler writes 0 into
"write 1 to clear" fields of a value that came from a read (as
svd2rust's `modify`); (c) raw `bits32` reads and writes, decoded by hand.
A `read_clears` mark in the target keeps debuggers and calibration tools
from reading registers that change on a read. Recommended: (a): nothing
hidden, no new word.

#### LN-563: Who may use a register
- Status: fixed in part (65077b1): one task per register (L1265, LN-1886), several for a register marked `set_and_clear`, and registers marked `owner: runtime` refused to steps (L1263). Decided (owner, 2026-12-02): one task per pin, as the bakery hands each pin to one task, writes going to the set and clear registers with no lock, and each pin's mode fixed in the bakery at start-up; still to build: pins as their own unit in the bakery, and each pin's mode set at start-up
- Source: [proposal](proposals/hardware-and-calibration.md) 4.5; related LN-502
- Rules: R53

Options: (a) exactly one step per register, except write-only
registers the target marks `set_and_clear` (GPIO set and reset), which
several steps may write; registers marked `owner: runtime` are refused
to steps; (b) any steps, each read-modify-write under a ceiling lock;
(c) one step, no exception. Recommended: (a): no locks, no blocking,
the same rule as one writer per shared value.

#### LN-564: Barriers for register writes
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 4.6
- Rules: R110

Options: (a) the compiler waits for outstanding writes at fixed points
from the target's memory model (after the last register write of an
interrupt step, before a DMA hand-over, at the end of start-up), shown
in the listing, with no barrier built-in in user code; (b) a built-in
`wait_for_writes()` written by the programmer; (c) a barrier after every
register write. Recommended: (a).

#### LN-565: Atomic access between tasks and interrupts
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 5.1, 5.2; related LN-026, LN-502, LN-503
- Rules: R53

Options: (a) no user atomics: each connection kind (shared value,
channel, register, DMA slot, calibration) moves data so it never tears,
the runtime alone uses the core's atomic widths, and a register wider
than one access is refused (a 64-bit counter on a 32-bit core is two
registers read high, low, high); (b) (a) plus built-in atomic counters;
(c) an `atomic` mark on shared values, as Ada. Recommended: (a).

#### LN-566: Frozen layouts for values that cross a boundary
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 5.3; related LN-026, LN-106
- Rules: R22, R24, R86

Options: (a) a checked-in `lane.layout`, written by `lane layout
--freeze`, holding the address, offset, width, signedness, byte order
and range of every value that crosses a boundary without an encoding
(calibration values, DMA items, shared values between cores, later
non-volatile data); a build that would change it stops; its hash is the
layout identifier in data sets and the A2L `EPK`; (b) an encoding for
every such value; (c) a `width` clause on declarations. Recommended: (a).

#### LN-567: DMA as channels with a device at one end
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 6; related LN-071, LN-504, LN-507
- Rules: R37, R62

Options: (a) a DMA stream, declared in the target file, is the sender or
receiver of a channel; a received slot is read in place by one job and
then returns to the device; `send` copies into a free slot and hands it
over; the runtime places slots in DMA-reachable memory, aligns and pads
them to cache lines, and does the cache maintenance and barriers;
streams are `rearmed` (never overwrite a held slot) or `circular`
(protected by the deadline); (b) a buffer connection with
`start_transfer` and a hand-back tracked by flow analysis (R62's first
sketch); (c) a raw address written by the program. Recommended: (a); it
changes R62's wording from "storage class" to "channel slots".

#### LN-568: Hardware addresses in Lane code
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 6.7; related LN-071
- Rules: R15, R62

Options: (a) none: the build writes every address the runtime's drivers
need into a generated package of `bits32` constants that only the
runtime's packages may import, listed in the layout report; (b) a
restricted `address_of(x)` in packages the bakery marks as target
support; (c) `address_of` anywhere, reported. Recommended: (a): no
language feature turns a name into an address.

#### LN-569: How code reads a calibration value
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 7.1; related LN-024, LN-015, LN-502
- Rules: R37, R53, R110

Options: (a) a shared value whose writer is the calibration tool,
declared by a `calibration` block in the bakery, read with `latest()`,
named with `_shared`, and passed on to pure functions as an ordinary
record; (b) a connection kind of its own, ending `_calibration`; (c) a
`calibration` storage class readable anywhere, as C and AUTOSAR.
Recommended: (a): no new source word; (c) breaks function purity.

#### LN-570: How calibration tool writes are applied
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 7.2; related LN-024, LN-503
- Rules: R100

Options: (a) the runtime's XCP server stages a block's writes, checks
every range and the block's `check` function, refuses a bad value with
an XCP error, and applies a good one whole to a RAM page no running job
holds, so a job sees the version current at its release; flash only
when tool writes are off; (b) each write in place under a lock; (c) in
place, unchecked. Also: XCP first, CCP only if a customer needs it.
Recommended: (a).

#### LN-571: What proofs assume about calibration values
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 7.3; related LN-017, LN-024
- Rules: R100, R110

A calibration value is never folded and is proved over its whole
declared range, which becomes its A2L limits. Options: (a) proofs may
also assume the block's `check` function, as a per-variable predicate
(LN-017), since the runtime enforces it on every write and at start-up;
(b) ranges only, with facts across fields checked by each reader.
Recommended: (a).

#### LN-572: A calibration data set that fails at start-up
- Status: decision needed
- Source: [proposal](proposals/hardware-and-calibration.md) 7.4; related LN-024, LN-508
- Rules: R100

The runtime checks the flashed data set's layout identifier, CRC,
ranges and `check` function at start-up, and `lane calibration check`
does the same before loading (DO-178C parameter data, paraphrased in
the proposal). Options for a failure: (a) the steps don't run, the
system stays in its safe state and the health step reports it; (b) run
with the default data set and report; (c) no start-up check.
Recommended: (a).

#### LN-573: A2L generation and the new words
- Status: decided in part (owner, 2026-11-26): the name ending is `_device` (not `_register`, which C gives another meaning); built-ins `read_device`/`write_device`, both built (65077b1); A2L generation still to decide
- Source: [proposal](proposals/hardware-and-calibration.md) 7.5, 10; related LN-512, LN-278
- Rules: R27, R93

Options: (a) `lane calibration a2l` writes the A2L from recipes, the
bakery and `lane.layout` (values, curves, maps and blocks; limits from
ranges; conversions from units; verbal tables from choices; axes from
`axis` blocks; addresses from Lane's own placement; the layout
identifier as `EPK`); one new source word, `register`, only as a name
ending, which needs an R27 exception since C and C++ reserve it with
another meaning; (b) a Lane description and an outside converter; and
`device` instead of `register`. Recommended: (a), or `device` if R27
stays strict.

#### LN-072: Concurrency and timing architecture
- Status: fixed in part (7ad1d00, bfaa10a, 1b05cab, 79cc311, a9391c1): the proposal is written and decided (LN-500 to LN-512); phases 1, 2 and 4 of its section 10 and its section 7.2 are built: tasks on the VM, the health step (LN-1300), WCET of every function, and `lane timing` with response times and the coupling report (LN-1305 to LN-1315); coverage of coupling, the kernel, time tables and multicore remain
- Source: notes OQ 23, R53 status, 11.1; decision sheet group 9
- Rules: R53
- Proposal: [concurrency-and-timing.md](proposals/concurrency-and-timing.md); decisions LN-500 to LN-512

Tasks, channels and protected objects were proposed, not designed. The
proposal makes each task a step procedure called once per release,
declared in the bakery, connected by shared values (one writer, logical
execution time) and channels, with computed priorities, no blocking, and
WCET and response times reported by `lane timing`.

#### LN-500: How a task is written
- Status: fixed in part (7ad1d00, bfaa10a, 1b05cab): decided (owner, 2026-11-26), option (a). Built: a task is a step, its signature checked against its bakery block (L0859), run once per release on the VM in logical time (`lane run --script`); still to build: running steps on a target, under the kernel (LN-511)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.2; related LN-072, LN-012
- Rules: R37, R45, R53

Options: (a) a step: one procedure that takes the task's state and gives
the new state, called by the runtime once per release; (b) a
never-ending loop with a wait for the next release at its head, as in
Ravenscar. Recommended: (a): the state is in the signature, there is no
never-ending loop to bound (LN-012), nothing in user code waits, WCET is
one call, and tests call it directly. It changes R53's wording.

#### LN-501: Where tasks are declared
- Status: fixed in part (7ad1d00, bfaa10a): decided (owner, 2026-11-26), (a), key:value blocks. Built: `task`, `interrupt`, `shared` and `channel` blocks, a program with tasks naming its `clock` (L0883, L0884; LN-1260, LN-1261, LN-1262); still to build: several programs with tasks in one bakery, and `core` (LN-505)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.3; related LN-249
- Rules: R34, R45, R48

Options: (a) in the bakery, with release, deadline, budget, wiring and
core, and no task syntax in `.lane` code; (b) `task` blocks in `.lane`
files, as Ada; (c) a separate system file. Recommended: (a): timing and
wiring are integration choices, as in AUTOSAR and ARINC 653, and it adds
no keyword to code. To fold into the bakery redesign (LN-249).

#### LN-502: How tasks share data
- Status: fixed in part (bfaa10a): decided (owner, 2026-11-26), (a), no protected objects. Built: shared values and channels as step parameters, never values (L0854, L0855), one writer and one receiver (L0856), every connection written and read (L0857), on the VM; still to build: the kernel's buffers and ceiling locks (proposal 7.1)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.4; related LN-072
- Rules: R37, R53

Options: (a) shared values (one writer, the latest value) and channels
(a queue, one receiver), and no protected objects with operations; (b)
(a) plus protected updates, `x_shared := x_shared.f(args);` run under a
lock; (c) channels only, as Go. Recommended: (a): every lock lasts one
copy, so blocking is tiny and deadlock impossible; several writers send
to the owner instead. (b) can be added later.

#### LN-503: When a shared value is seen
- Status: fixed in part (bfaa10a): decided (owner, 2026-11-26), (b). Built: logical execution time for shared values and channels at once, on the VM (LN-1266 for channels' timing); still to build: the kernel's buffers and index switch (proposal 3.5)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.5
- Rules: R53, R110

Options: (a) at once, as Ravenscar; (b) logical execution time for
shared values (read as at the job's release, published at its deadline),
channels at once; (c) LET for channels too. Recommended: (b): results
don't depend on execution times, so the VM, the host and the target
agree, and a job's inputs never change under it. The cost is up to one
deadline of latency.

#### LN-504: A full channel
- Status: fixed in part (bfaa10a): decided (owner, 2026-11-26), (b), the oldest item dropped, keeping the newest, for now; drops counted, readable by sender and receiver (`.dropped()`), health step told on the first drop (note: a fault log then loses its first fault). Built: the drop and `.dropped()`, on the VM; still to build: telling the health step (LN-1264, LN-508)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.4, 4.4
- Rules: R38, R100, R115

Options: (a) `send` gives an outcome, `SENT__SEND_RESULT` or
`FULL__SEND_RESULT`, handled by the sender; (b) drop the oldest item and
count it; (c) prove room from the rates, and `send` gives nothing.
Recommended: (a): a stopped receiver can always fill a channel, so the
branch is live validation at a boundary (R100); `lane timing` still
reports when the rates show room.

#### LN-505: Scheduling
- Status: fixed in part (bfaa10a): decided (owner, 2026-11-26), the ARINC 653 way: fixed priorities first; then a time table of partitions with priorities inside each; same step code under both. Built: fixed priorities on the VM, in logical time; still to build: the kernel, time tables of partitions, and multicore
- Source: [proposal](proposals/concurrency-and-timing.md) 3.8, 3.9
- Rules: R5, R53

Options: (a) fixed priorities, preemptive, only; (b) a static time table
only; (c) fixed priorities now, a time table as a second policy later,
with the same step code under both. One core first; then multicore with
each task on a fixed core and no locks between cores. Recommended: (c).

#### LN-506: Priorities
- Status: fixed (bfaa10a, a9391c1): decided (owner, 2026-11-26), (a). Built: priorities computed from deadlines, the shorter first, two of one deadline ordered in the bakery by `above` (LN-1512, L1270), interrupts above tasks, with each deadline within its period or separation (L0863), used by the VM and printed by `lane timing` with each task's response time (L0873)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.8
- Rules: R34

Options: (a) computed from deadlines (deadline-monotonic), ties in bakery
order, interrupts above tasks, listed by `lane timing`; (b) written in
the bakery; (c) written, with a warning where they differ from (a).
Recommended: (a): the best fixed order when deadlines are at most
periods, one less number to get wrong, and still printed for review.
Ceilings are computed from the wiring in every option.

#### LN-507: Interrupts
- Status: fixed in part (7ad1d00, bfaa10a): decided (owner, 2026-11-26), (a). Built: `interrupt` blocks with a `vector` and a `separation`, raised by a script on the VM, an early raise held until the separation passes; still to build: vectors on a target, and two raises within one separation reported (LN-1267)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.7; related LN-035, LN-071
- Rules: R53, R62

Options: (a) every handler is a step declared in the bakery with its
vector, separation, deadline and budget, and the runtime masks the
source until the separation passes; (b) (a) plus raw handlers outside
the runtime (AUTOSAR category 1) that only touch registers. Recommended:
(a): one kind of handler, always analysed.

#### LN-508: A job that overruns its budget
- Status: fixed in part (79cc311, a9391c1): decided (owner, 2026-11-26): (a) an overrunning job is stopped, its old state kept, and a health step told. Built: a `health` block declares the health step (LN-1300), told of each fault as a `Task_Fault` (LN-1301); on the VM a script's `overrun` line stops a job at its end, its task keeping its old state and its publications never seen, and the fault is reported when its budget runs out (LN-1302); `lane timing` checks each step's WCET against its budget (L0874); still to build: the kernel's budget timer on a target (LN-511)
- Source: [proposal](proposals/concurrency-and-timing.md) 4.4
- Rules: R38, R53

Options: (a) stop it, keep the task's old state, publish nothing, and
send a fault to a health step declared in the bakery; (b) let it finish
and report it late; (c) go to the safe state at once. Recommended: (a):
other tasks keep their deadlines, every invariant still holds, and the
health step can still choose (c).

#### LN-509: What time a step reads
- Status: fixed in part (bfaa10a, a9391c1): decided (owner, 2026-11-26), (b). Built: `release_time()` and `clock_time()`, whole numbers of the bakery's `clock` unit from start-up (LN-1271), on the VM, where `clock_time()` is the release time (LN-1266), and `lane timing` lists each step that reads either, through the procedures it calls (LN-1311); still to build: `clock_time()` on a target (the kernel, LN-511)
- Source: [proposal](proposals/concurrency-and-timing.md) 3.8
- Rules: R96, R101

Options: (a) only `release_time()`, the logical time of the release;
(b) `release_time()` and `clock_time()`, the physical clock, with each
step that reads the clock listed in the coupling report; (c) only the
clock. The bakery names the time unit, a reading from the recipe.
Recommended: (b).

#### LN-510: Timing budgets in source
- Status: fixed in part (7ad1d00, a9391c1): decided (owner, 2026-11-26), no absolute times in `.lane` source (no `within`); task budgets in the bakery, optional per-function budgets in a target block; source holds only chip-independent bounds. Built: budgets per task in the bakery, at most the deadline (L0863), and no `within`; the timing model in a target block, `cycles_per__<unit>` and `cost_<opcode>` (LN-1306); `lane timing` with every function's WCET and each step's against its budget (L0874); still to build: enforcing budgets (the kernel, LN-511), and per-function budgets in a target block (LN-1315)
- Source: [proposal](proposals/concurrency-and-timing.md) 4.3
- Rules: R93, R115; related LN-206

Options: (a) budgets only in the bakery, per task, with every function's
WCET reported by `lane timing`; (b) also a proof line on a function,
`-- within LIMIT;`, which adds the reserved word `within`. Recommended:
(a) now; (b) later, for libraries.

#### LN-511: The runtime
- Status: fixed in part (bfaa10a): decided (owner, 2026-11-26), (c). Built: native code refuses a program with tasks and a job's built-ins (L0701), and the VM runs them; still to build: Lane's own kernel, then AUTOSAR Classic
- Source: [proposal](proposals/concurrency-and-timing.md) 7
- Rules: R15, R52

Options: (a) Lane's own kernel ("Oven"), generated from the bakery and
written in Lane; (b) an existing RTOS or AUTOSAR OS, with Lane generating
its configuration; (c) Lane's own kernel first, and AUTOSAR Classic as a
later target (a step is a runnable). Recommended: (c).

#### LN-512: New reserved words for concurrency
- Status: fixed (7ad1d00, bfaa10a): decided 2026-11-28, option (a). `channel` and `shared` end a connection's name, and the scheduling words are reserved in the bakery, where they name no block; both are current in `KEYWORDS` with their scopes (`name-end`, `bakery`), with no lexer token of their own (LN-1270)
- Source: [proposal](proposals/concurrency-and-timing.md) 9; related LN-314, LN-249
- Rules: R27, R89, R93

Options: (a) `channel` and `shared` in `.lane` source, only as the last
word of a connection's name, like `queue`; bakery words (`task`,
`interrupt`, `step`, `initial`, `every`, `separation`, `deadline`,
`budget`, `vector`, `clock`, `core`) reserved only in the bakery; (b)
other words (`latest` or `sampled`, `mailbox`); (c) no new source words,
connections typed as built-in records with their kind only in the
bakery. Recommended: (a).

#### LN-073: Conflicts between libraries' recipes
- Status: decided (owner, 2026-11-26): two recipes defining one unit differently are a compile error naming both, resolved as LN-470
- Source: notes OQ 26
- Rules: R26, R96

#### LN-074: Named dimensions
- Status: fixed (50d3ba4): every array of two or more dimensions names them in one bracket, `grid__flag[x: 140, y: 140]`; every index and view names every dimension in declaration order (`grid__flag[x: first + 3, y: all]`), a length names its dimension (`grid__flag.x.length`), a parameter `grid__flag[x:, y:]` takes arguments with the same names; L0633-L0638 report missing, unknown, repeated, out-of-order, mismatched, and one-dimensional names; `dims.rs` lowers named indices before checking, so every engine and native code are unchanged (decided by the owner, 2026-11-20)
- Source: notes R56 status
- Rules: R33, R56

Notes 10.1: declaration order only (one spelling, as Fortran; the names a check, as in xarray and Ada), no name on a one-dimensional array, and arguments matched by name and order. Remaining: LN-371 to LN-373.

#### LN-075: Complexity limits
- Status: decided (owner, 2026-11-26): complexity limits by lint, thresholds set in the bakery later
- Source: notes R41 status
- Rules: R41

HIS-style limits on nesting, complexity and size, enforced by the
linter, are proposed.

#### LN-076: A shared module's types must live at the project root
- Status: open
- Source: AoC 2016 finding 49, pain point 4
- Rules: R26, R43; L0849

A type a module's signature names must be in a recipe both the module
and its importer read, so the assembunny types sit in the root recipe
under names that avoid every year's. Proposed: a module exports types
from its own recipe, imported by name.

#### LN-077: Text has no `\b` escape
- Status: open
- Source: coreutils finding 7
- Rules: L0103

`fold` writes `to_bits8(8)` for a backspace. Proposed: `\b`, or a
general `\xHH`.

#### LN-078: Positions counted back from the last item in use
- Status: open
- Source: AoC 2016 finding 51
- Rules: R99

Undoing steps reads
`steps[first + ((count__count_i - 1) - context_steps.restarts())]`; a
`last` anchor doesn't help, since the capacity is past the steps in use.


#### LN-1351: An outcome's set payload can't have its own order
- Status: open
- Source: LN-1105's fix, 2026-11-30
- Rules: R38, R103

A set declared or passed with `order (...)` (R103) has the order as part
of its type, but a payload has no `order` clause: `RANGES__PARSED_RANGES
gives ranges__ip_range_set[1000]` is a set in the default order (R88),
so a set in its own order can't be given that way. Options: (a) a
payload takes `order (...)` after its capacity, as a declaration does;
(b) leave it until a program needs it. Recommended: (b).


#### LN-1352: Where a choice a `.liner` declares may be encoded
- Status: decided (owner, 2026-11-30): (a) only the `.liner`, as built
- Source: LN-1161's fix, 2026-11-30
- Rules: R43, R80, R122

LN-1161 decided that "only the declaring package may encode it". As
built, only the `.liner` that declares the choice may: a recipe that
encodes it is L0280, even one in the package's own folder. A recipe
applies to its folder and every folder below, not to the package's
importers, so an encoding there would reach some programs and not
others (`common/answers.recipe` would reach `common/tests/` but not
`template/`), which is what LN-1161 set out to avoid. Ada's
representation clause sits in the package spec; Rust's `#[repr]` on
the type. Options: (a) only the `.liner`, as built; (b) the `.liner`
or a recipe in the declaring package's own folder. Recommended: (a).

---

#### LN-188: Magic numbers: may expressions contain number literals?
- Status: fixed (0ddc609): R108, number literals only in constant declarations, ranges and sizes, plus `0` and `1` in expressions (L0851)
- Source: owner question, 2026-11-20
- Rules: R14, R98

Should a number like `3` be allowed inside an expression, or only in
constant declarations, ranges and sizes? JSF AV C++ bans most numeric
literals in code; MISRA C does not. Proposal: literals only in constant
declarations, ranges and sizes, plus `0` and `1` in expressions;
character and text literals stay allowed.

#### LN-189: Text as capacity plus stored length, instead of space padding
- Status: fixed (b9c0352, 29a675c), via LN-230: text keeps its characters in use beside its capacity, so `.used()` reads it and trailing spaces are data
- Source: owner question, 2026-11-20; related LN-113, LN-128
- Rules: R21, R58

Text is padded with spaces today, so `.size()` must scan, `find` drops a
pattern's trailing spaces, and `"ab" == "ab "` is true. Compared: C ends
text with a NUL byte (scanning, overrun bugs); Pascal stores the length
in the first byte (max 255); Ada's `Bounded_String` keeps a fixed
capacity and a stored length; Rust keeps a pointer and length. Proposal:
like Ada, store the used length with the text and zero the rest, so
`.size()` is instant and trailing spaces are real characters.

#### LN-190: A division stored where it converts rounds twice
- Status: fixed (bc08b3c), as decided (owner, 2026-11-20): a division stored where it converts names both roundings, one per operation, `(f__feet_i / n__count_i).round_toward_zero().round_nearest_even()`, and the division's alone is L0715; `ranges_and_units_follow_the_rounding` in `tests_numbers.rs`, and `language/examples/units.lane`
- Source: rounding build (bc08b3c), `language/examples/units.lane`; notes open question 11
- Rules: R25, R104

`(d__feet_i / n__count_i).round_toward_zero()` stored as metres also needs
a conversion method, so the value is rounded twice. Open: round once from
the exact quotient, with one method.

#### LN-191: Divisions exact by mathematics still need a method
- Status: open
- Source: rounding build (bc08b3c)
- Rules: R104

The compiler proves exactness only for constants, so 2016 day 15's LCM and
2015 day 25's triangular number need `.round_toward_zero()` although they
never leave a remainder.

#### LN-192: The VM and tree-walker give different columns for L1008
- Status: open
- Source: rounding build (bc08b3c)
- Rules: R100

When an input file is missing, the two engines report L1008 at different
columns. The message is otherwise the same. This was already so before.

#### LN-193: `_n` means different things by shape
- Status: fixed (b9c0352), via LN-005 and LN-205: `_n` on an array or a collection marks its elements, and text, one value, is nullable as a whole; `codes__character_n[16]` is 16 nullable characters
- Source: rounding build (bc08b3c)
- Rules: R82

`name__text_n[20]` is one nullable text, but `xs__count_ni[8]` is an array
of nullable elements. One suffix, two meanings.

#### LN-194: `lane units` and `lane ranges` print numbers without separators
- Status: open
- Source: rounding build (bc08b3c)
- Rules: R105

Tool output prints `× 100 + 27315` instead of the grouped form the
language now requires in source.

#### LN-195: Text as its own type with a stored length; character arrays as plain arrays
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): text (`line__text[80]`, a named text type) is its own type with a capacity and its characters in use, on every engine and natively; a character array is a plain array; the forms whose meaning changed are L0242 to L0247
- Source: owner, 2026-11-20; related LN-113, LN-128, LN-189, LN-193; stage 1 lexer, 2026-11-29 (a padded text can't hold a literal whose value ends in spaces, `"a "`, so a compiler holds literal values as bytes and a length until the stored length is built)
- Rules: R5, R21, R58
- Proposal: [text-formatting-and-programs.md](proposals/text-formatting-and-programs.md), section 1; decisions LN-230 to LN-234

Split today's padded text into two things. **Character arrays** are
ordinary arrays: fully initialized, no padding meaning, compared only
with an array or view of the same length. **Text** is its own type with
a declared capacity and a stored current length (the length field is as
wide as the capacity needs, so there is no 255 limit), compared by its
used characters. Comparing text with a character array needs a window of
the same length.

#### LN-196: Formatting text (like `sprintf`), checked when compiling
- Status: fixed: closed 2026-11-28; named format holes (LN-660, 932681d) are the checked formatting
- Source: owner, 2026-11-20
- Rules: R21, R38, R85
- Proposal: [text-formatting-and-programs.md](proposals/text-formatting-and-programs.md), section 2; decisions LN-235 to LN-237

A way to build text from values. C's `printf` is unchecked and positional;
Rust's `format!` and Zig's formatting are checked when compiling; Swift
and Python put the names inside the text. To design: interpolation such
as `"{distance__kilometres_i} km"`, width and precision options, units
shown or not, and what happens when the result doesn't fit the target's
capacity (an outcome, or a compile error when it can be known).

#### LN-197: The start procedure returns the exit status
- Status: fixed (R37, a7066e0): the start procedure's result is the exit status; a start that gives nothing exits 0; a function can't be the start (L0623); `set_exit_status` is removed (L0632). Since c120c6f the result is a status choice the program declares, with an encoding to exit codes (LN-255, R122)
- Source: owner, 2026-11-20; replaces provisional `set_exit_status` (LN-163-170)
- Rules: R37
- Proposal: [text-formatting-and-programs.md](proposals/text-formatting-and-programs.md), section 3; decisions LN-238 and LN-239

Like C's `int main`, the start procedure would give the exit status as
its result instead of calling `set_exit_status(n)`. Procedures don't
return values today (R37), so this is a single, named exception for the
start procedure.

#### LN-198: Command-line arguments as declared, typed parameters
- Status: fixed in part (a38546c): a `command` in a recipe, read as GNU's `getopt_long` reads the words, by a main procedure the compiler writes in Lane, on every engine (design notes 13.10, L1240 to L1246); `head` and `tee` use it (dc58ea2). Changes from the proposal: LN-1853. Not built: LN-1854. Left: removing `argument_count()` and `argument(k)`, LN-1850. Decisions: LN-1852, LN-1856 to LN-1858, LN-1860, LN-1861
- Source: owner, 2026-11-20; replaces provisional `argument_count()` / `argument(k)` (LN-163-170)
- Rules: R37, R100
- Proposal: [text-formatting-and-programs.md](proposals/text-formatting-and-programs.md), section 4; decisions LN-240 to LN-243

Instead of a count and an array of byte chunks, a program declares the
arguments it accepts (options, flags, defaults, repeated operands) in a
recipe, and the start procedure receives them already parsed, checked
and typed. Usage errors and help text come from the declaration. Rust's
`clap`, Python's `argparse` and Go's `flag` are the models; GNU option
rules (clustering, `--`, `--long=value`) are handled by the runtime.

#### LN-199: Declare now, assign after the guards
- Status: fixed (R112, 34ee550): `variable x__t;` with no value; definite assignment along every path (L0628), constants and module-level variables still need a value (L0629); no store where it is declared natively
- Source: owner, 2026-11-20; resolves LN-013
- Rules: R97

The owner prefers option (b): declare at the top, guard, then assign. To
decide: either declare with a zero placeholder (`:= 0`), or declare with
no value and have the compiler prove it's assigned before it's read
(definite assignment, as in Rust, Java and C#), so no invented value can
ever be read.

#### LN-200: Proving type consistency across module interfaces
- Status: decided (owner, 2026-11-20): the bakery requires full, exact version numbers for every dependency (no "latest", no ranges); `use … { X as Y }` renames freely, e.g. for local consistency
- Source: owner, 2026-11-20; related LN-076
- Rules: R26, R43

Types are private to the module that declares them unless its `.liner`
exports them. To decide: nominal identity (a type is its defining module
plus its name, as in Ada and Rust) checked whenever a `.liner` is
compiled against, with the bakery pinning each module's version so two
programs can't see different definitions.

#### LN-201: Effects: functions must not read the outside world
- Status: fixed (fc0951f): every outside-world built-in, reads included, is procedure-only (L0622); see LN-015
- Source: owner question about LN-015, 2026-11-20
- Rules: R37, R53

`read_file` and `file_length` are built-ins a function can call, although
functions are meant to be pure. Proposal: every outside-world built-in is
procedure-only, as the newer file built-ins already are (L0622); later,
SPARK-style `depends` contracts for hardware registers.

#### LN-202: Floating point without NaN or infinity
- Status: fixed (7274102, 86689ad): no NaN and no infinity (LN-025, LN-251), each checked at run time as whole numbers are (L1002, L1009); nearest even; no fused multiply-add; no flush to zero; float to whole only through the five rounding methods. Proving the checks absent is LN-623
- Source: owner, 2026-11-20; related LN-025
- Rules: R59

Ban NaN and infinity by requiring proof that no operation can produce
them (division by zero, `0 * infinity`, square root of a negative), as is
already required for whole numbers. Outside values are checked where
they enter. Still to confirm: one fixed rounding mode (nearest, ties to
even), no fused multiply-add contraction, no flushing of tiny values to
zero, and float-to-whole conversion only through the five rounding
methods.

#### LN-203: Indentation and line continuation rules
- Status: decided (owner, 2026-11-20): 4 spaces, no tabs, continuation lines indented twice and held there, 90 characters maximum, break before an operator
- Source: owner, 2026-11-20
- Rules: R28, R31

Four spaces per indentation level, no tabs; a continued line is indented
twice (eight spaces) and later continuation lines stay at that level.
Still to decide: the maximum line length, and whether a long expression
breaks before or after its operator.

#### LN-204: Assigning to a whole array at once
- Status: fixed (R113, 34ee550): `grid := { all 0 };` and lists, for arrays of any dimension, rows, record array fields, and text; a collection's `{}` is LN-222. The fill is written `{ all := 0 }` since LN-482
- Source: owner, 2026-11-20; related LN-053
- Rules: R42

`grid := { all 0 };` should refill an array in one statement, without a
loop. Element-wise arithmetic on whole arrays (`grid := grid + 1`) is a
bigger question for the numerics library.

#### LN-205: No collection, array, or text-as-a-whole null
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): text may be nullable as a whole (`label__text_n[16]`, `x__wire_name_n`), keeping its capacity while it holds null; arrays and collections never are; natively a nullable plain text parameter, field, or result is not compiled yet (LN-1205)
- Source: owner, 2026-11-20; resolves LN-193
- Rules: R82

Arrays and collections can be empty and can hold nullable elements, but
are never null as a whole, so `_n` on an array or collection always means
its elements. Text, once its own type (LN-195), is a single value and may
be nullable as a whole.
#### LN-210: A constant computed when the program runs may hold literals
- Status: decided (owner, 2026-11-20): literals are fine in any constant declaration, including constants computed at run time
- Source: R108 build (AoC and coreutils rewrites)
- Rules: R108

R108 allows literals in every constant initializer, so
`constant BASE__COUNT_I := context_pack.restarts() * 4;` names the result
but not the `4`. The rewrites named such numbers by hand where they found
them. Open: should L0851 apply inside an initializer that reads a value
known only when the program runs, keeping literals for constants whose
value is known when compiling?

#### LN-211: Text has no escapes for alert, backspace, escape, form feed, vertical tab
- Status: fixed (34ee550): `\a`, `\b`, `\e`, `\f`, `\v`; `\e` kept though ISO C lacks it (GCC, Clang, Bash, GNU `echo -e`); no `\xHH`, which would give every character a second spelling (`character_from_code` names the rest); coreutils' named codes replaced
- Source: R108 build (coreutils echo, paste, tr, fold)
- Rules: R21, R108

Text literals have only the escapes `\\`, `\"`, `\n`, `\t` and `\r`, so
a byte such as 7 or 27 can't be written as a character and needs a named
code constant (`ALERT_CODE__COUNT_I`). C and GNU tools write `\a`, `\b`,
`\e`, `\f` and `\v`; Rust writes `\x1b`. Proposed: `\x` escapes, or the
five names.

#### LN-212: May a map key or set item be null?
- Status: decided (owner, 2026-11-20): map keys and set items are never nullable
- Source: owner, 2026-11-20
- Rules: R82, R88, R92

A missing entry is already shown by absence, so a null key adds a second
way to say "nothing". Java's `HashMap` allows one null key; `TreeMap` and
Ada's ordered maps don't; Rust allows `Option` keys. Recommendation: keys
and set items are never nullable.

#### LN-230: Text as its own type; character arrays as plain arrays
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): option (a), built on every engine and natively (LN-195)
- Source: [proposal](proposals/text-formatting-and-programs.md) 1.2; related LN-195, LN-189, LN-113, LN-128
- Rules: R21, R58

Options: (a) text is its own type with a capacity and a stored length,
and character arrays are plain arrays; (b) keep padded text and cache
its length; (c) character arrays only, with text in a library.
Recommended: (a), Ada's split with `heapless`'s layout: `.size()`
becomes instant and trailing spaces become data.

#### LN-231: How text is declared and indexed
- Status: fixed (b4881d8, b9c0352, 29a675c), as decided (owner, 2026-11-25): declared `[80]`, `.capacity()` and `.used()`, positions only inside the used part (`last` is the last character in use, and `x[x.used() - 1]` is L0246), text with one size (L0243), an array of texts through a named text type
- Source: [proposal](proposals/text-formatting-and-programs.md) 1.3, 1.6, 1.10
- Rules: R58, R99, R95

Options: (a) the capacity in brackets (`line__text[80]`), `.length` the
capacity and `.size()` the used length as on collections, positions only
inside the used part (`last` is the last character in use, so the
`x.size()` anchor retires), and arrays of texts only through a named
text type; (b) a `capacity N` clause. Recommended: (a).

#### LN-232: Text too long for its destination
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): a literal longer than the text it declares is L0620; any other store is checked when it runs (L1011, never cut) and is a check a proven build lists, unless the stored text's capacity is no larger; a compile error for other lengths known when compiling is LN-1203
- Source: [proposal](proposals/text-formatting-and-programs.md) 1.4, 2.6
- Rules: R16, R22, R115

Options: (a) a compile error when the size is known; otherwise a proof
on `.size()` (a guard narrows it, as for ranges), checked while running
in development builds and refused by `--proven`; (b) a built-in fit
outcome (its payload would need a generic type); (c) truncate.
Recommended: (a).

#### LN-233: Comparing text and character arrays
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): text compares by its characters in use (`"ab" == "ab "` is false), character arrays only at equal lengths (L1011 when it runs; when compiling, LN-1208), and text against characters through a window at equal lengths
- Source: [proposal](proposals/text-formatting-and-programs.md) 1.5
- Rules: R17, R84

Options: (a) text compares by its used characters (different sizes are
unequal); character arrays compare only at equal lengths, proved; text
against characters through a window of the text's size; (b) arrays of
different lengths are simply unequal, as in Ada and Rust. Recommended:
(a).

#### LN-234: Building and converting text
- Status: fixed (b9c0352, 29a675c), as decided (owner, 2026-11-25): text is built with holes, `line__text := "{line__text}{word__text} ";`, checked against the capacity when it runs; a character array becomes text through a hole (LN-1201) and a literal fills one only at its length (L0244); text isn't filled (L0245)
- Source: [proposal](proposals/text-formatting-and-programs.md) 1.8, 1.9
- Rules: R85, R92, R113

Options: (a) `t := t.add(x)` appends (as on a queue), a view shortens,
`to_text(characters)` and `to_characters(text, fill)` convert, and a
literal fills a character array only at its exact length; (b) also a `+`
that joins text. Recommended: (a); `+` stays arithmetic, and holes join
values.

#### LN-235: Holes in text literals
- Status: fixed (b19e94e): option (a), with `{{` and `}}` for braces (the owner's brief, 2026-11-20); design notes 10.3. Widened by LN-1240: a hole also holds a call, an element, or a field of one, with no operator outside its brackets
- Source: [proposal](proposals/text-formatting-and-programs.md) 2.2; related LN-196, LN-1240
- Rules: R13, R97

Options: (a) a hole holds a name or field path only, as in Rust, with
`\{` and `\}` for braces; (b) any expression, as in Python and Swift.
Recommended: (a): every hole names something a reader can find, and no
call hides in a literal.

#### LN-236: Format words
- Status: decided (owner, 2026-11-25): format options are key:value pairs with a numeric base (`base:16`); holes name formats declared in the bakery; the hole syntax for naming a format is open
- Source: [proposal](proposals/text-formatting-and-programs.md) 2.3, 2.4; related LN-196, LN-137
- Rules: R25, R63, R103, R105, R108

Options: (a) words after `as`, in a fixed order: a unit to convert to,
`hex`/`binary`/`octal`, `places N`, a rounding method, `grouped`
[separator] with R105's positions, `signed`, `width N` [`left`, `right`,
`zeros`], `labelled`; numbers in formats count as sizes under R108; (b)
a code mini-language such as `{x:>6.2}`. Recommended: (a).

#### LN-237: Setting formats once for a project
- Status: fixed (7c8c88f; decided by the owner, 2026-11-20): formats are declared in the bakery, and only bakery formats can be used in text holes; the bakery syntax itself is to be revisited (LN-249); built (7c8c88f, LN-660)
- Source: [proposal](proposals/text-formatting-and-programs.md) 2.7; related LN-196; showcase pack 1
- Rules: R43, R53

Options: (a) global defaults in the bakery; (b) a format attached to a
unit or type; (c) named formats declared in a recipe (`format money is
dollars places 2 grouped ",";`) and used by name (`{x as money}`).
Recommended: (c): the line shows which format applies, and recipe
scoping still sets it once.

#### LN-238: The start and its exit status
- Status: fixed (R37, a7066e0): option (B), with the start always a procedure (L0623, L0631)
- Source: [proposal](proposals/text-formatting-and-programs.md) 3.2, 3.3; related LN-197, LN-164, LN-201
- Rules: R37, R45, R53

Options: (A) a single exception: the start procedure may give an exit
status; (B) any procedure may give one result, read only as the whole
value of a declaration, an assignment, or a `return`, and the start is a
function or procedure that may give its status; (C) keep
`set_exit_status`. Recommended: (B): the effectful built-ins already
work this way, and helpers can give back failures instead of setting a
program-wide status.

#### LN-239: Exit status values
- Status: fixed (7afffdf): (a), a run-time stop exits with 70 (`EX_SOFTWARE`) on every engine and natively (LN-358); exit codes in 0 to 255 are checked in the status's encoding (c120c6f), and a start that gives nothing exits 0 (a7066e0)
- Source: [proposal](proposals/text-formatting-and-programs.md) 3.3, 3.6
- Rules: R22, R103, R115

Each exit code in the start's status encoding lies in 0 to 255 (LN-255,
L0836), and a start with no result exits 0. A run-time stop in a development build gives: (a) 70,
`EX_SOFTWARE`; (b) 1, as today, the same as an ordinary failure; (c)
101, as a Rust panic. Recommended: (a).

#### LN-240: Where command-line arguments are declared
- Status: fixed (a38546c): a `command` in a recipe, one record parameter; positional arguments are called `positional` (not "operand"), as decided (owner, 2026-11-25)
- Source: [proposal](proposals/text-formatting-and-programs.md) 4.2, 4.3; related LN-198, LN-163
- Rules: R37, R41, R79, R100

Options: (a) a `command` declaration in a recipe, given to the start as
one record parameter; (b) the same declaration, given as separate
parameters; (c) a `getopt`-like library over raw arguments.
Recommended: (a): one place per option, one parameter, and every use of
outside input visible as a field of the command.

#### LN-241: GNU argument conventions in the runtime
- Status: fixed (a38546c): unambiguous long-option prefixes accepted, as GNU does, as decided (owner, 2026-11-25); clusters, `-n5`, `--lines=5`, `--`, options after positionals, `-` a word, and the negative-number rule (LN-1861)
- Source: [proposal](proposals/text-formatting-and-programs.md) 4.6
- Rules: R72

Clustered flags, `--`, `--name=value`, options after operands, `-` as an
ordinary operand, and `argparse`'s negative-number rule all follow GNU.
Long-name prefixes (`--verb` for `--verbose`): (a) accept them, as GNU
and `argparse` do; (b) exact names only, as `clap` and Go's `flag`.
Recommended: (a), which the coreutils need.

#### LN-242: Arguments of different shapes
- Status: fixed in part (a38546c): one declaration with defaults, nullable fields, lists of words (for queues, LN-1852) and choice options, as decided (owner, 2026-11-25); `bare` and lists of numbers built (7fe660a); outcome options built (54a5d5f); fixed point is not (LN-1854, LN-2146)
- Source: [proposal](proposals/text-formatting-and-programs.md) 4.7, 4.8
- Rules: R57, R80, R82, R38

Options: (a) a default or a nullable field for an optional value, `bare`
for a value that may be left off, queues for repeats, a choice-typed
option for exclusive flags (last wins), an outcome-typed option for
exclusive options with values (only one), and optional operands filled
from the left (`seq`); (b) declared alternative shapes. Recommended:
(a).

#### LN-243: Help, version, and usage errors
- Status: fixed (a38546c): help, version and usage errors generated from the `command` declaration, with a free-text notes block, as decided (owner, 2026-11-26); `write_usage_error` built (7fe660a); `--version`'s form is LN-1858
- Source: [proposal](proposals/text-formatting-and-programs.md) 4.5, 4.8; related LN-185
- Rules: R100

Options: (a) `--help` and `--version` generated from the command and the
bakery, usage errors in GNU's words with the command's `usage_status`,
`write_usage_error` for errors the program finds, and the original word
kept for messages that quote it; (b) each program writes its own.
Recommended: (a).

#### LN-244: Writing to standard output and standard error
- Status: decided in part (owner, 2026-11-20): `print` is removed (it added a newline); output goes through `write_output`. The `print` part is fixed (b19e94e): `print` is L0862, which names `write_output("{x}\n");`; the number form stays for now (LN-292)
- Source: [proposal](proposals/text-formatting-and-programs.md) 5.1; related LN-166
- Rules: R72

Options: (a) keep `write_output` and `write_error` for text, bytes, and
characters, drop their number form (holes format numbers), and retire
`print` for `write_output("{x}\n")`; (b) keep all three as today.
Recommended: (a): one way to write to standard output.

#### LN-245: Files
- Status: decided (owner, 2026-11-25): keep outcomes; an opaque `File` handle; procedures only; paths relative to the current directory; new files 0666 less the umask
- Source: [proposal](proposals/text-formatting-and-programs.md) 5.2; related LN-167, LN-168, LN-201
- Rules: R37, R38

Options: (a) keep the outcomes; an opaque `File` handle, as Ada's
limited private `File_Type`, so a file can't be forged; procedures only;
one path base, the current folder, for `read_file` too; (b) keep plain
file numbers. Recommended: (a).

#### LN-246: Bytes
- Status: fixed (a7066e0): a built-in element type `byte` (0 to 255, compared only with bytes, L0835; `to_byte`, `to_count`); raw data is `data__byte[65_536]`; a read's `DATA` gives the bytes and their count, `gives (data__byte[65_536], size__count_i range 1 to 65_536)`; `argument(k)` is a view of the argument's bytes; `Byte_Chunk` is gone
- Source: [proposal](proposals/text-formatting-and-programs.md) 5.3; related LN-165, LN-170
- Rules: R21, R25, R63

Options: (a) a built-in `bytes` type shaped like text (capacity, stored
length, views, `add`), replacing `Byte_Chunk`; text converts to bytes
exactly, so implicitly, and compares with them; bytes to text is
nullable; (b) keep `Byte_Chunk`. Recommended: (a).

#### LN-247: The current folder, and "folder" or "directory"
- Status: decided (owner, 2026-11-25): UTF-8 for every path on every system; the word is "directory" (`current_directory()`)
- Source: [proposal](proposals/text-formatting-and-programs.md) 5.4; related LN-169
- Rules: R30, R90

Options: (a) keep `current_folder()` as a procedure giving a `path`, and
say "folder" throughout (`IS_A_FOLDER__FILE_ERROR`); (b) say "directory"
throughout, as C, Rust, Python, Go, and Ada do. Recommended: (a).

#### LN-248: New reserved words for formats and commands
- Status: decided (owner, 2026-11-25): no `as` and no format keywords; option names mean something only inside a format
- Source: [proposal](proposals/text-formatting-and-programs.md) 6
- Rules: R27, R93

The proposal reserves about 30 words (`as`, `format`, `hex`, `width`,
`command`, `option`, `operand`, `short`, `long`, ...). Options: (a)
accept them, with `as` for holes; (b) another word than `as`, such as
`shown`; (c) write commands as record literals of a language-provided
type, adding no command keywords. Recommended: (a).

#### LN-249: Bakery syntax needs a redesign
- Status: fixed (c5ed8b8, d0992d0, 2bf9c40): the bakery is option C (LN-520), built in stage 0 (`bakery.rs`, design notes 13.2, grammar.md 5); every project bakery migrated (d0992d0, 3a1f180)
- Source: owner, 2026-11-20
- Rules: R48
- Proposal: [bakery.md](proposals/bakery.md); decisions LN-520 to LN-528, and LN-473

The owner doesn't like the current bakery syntax (formats, versions,
the start). Revisit it as a whole before it grows further.

#### LN-250: Views on every array
- Status: fixed (f9d0330)
- Source: owner, 2026-11-20
- Rules: R84, R113

Views worked on one-dimensional arrays, text and a row of a grid. Now
each bracket is one dimension: an index drops it, a range keeps it, and
dimensions not written are whole, so `grid[first + 2 for 3][first + 4
for 5]` is a block and `grid[all][first + 2]` a column (as in
Fortran, NumPy and Rust's ndarray; design notes 10.4). Blocks pass to
parameters of as many dimensions, loop row by row, copy, compare, and
are places of `:=`. Natively a view is a pointer, a length and a step
per dimension; checks a constant or the ranges prove are left out.
Open parts: LN-270, LN-271, LN-272.

#### LN-251: Infinity allowed, guarded like null
- Status: wontfix (owner, 2026-11-20): no infinity; "no answer yet" is a nullable, bounds are ranges
- Source: owner, 2026-11-20; related LN-202
- Rules: R59, R82, R98, R116

Allow `infinity` and `-infinity` as float values only where a range
includes them (`range 0.0 to infinity`). Operations that could make NaN
from them (`infinity - infinity`, `0 * infinity`, `infinity / infinity`)
need their operands proven finite, by a guard such as `x is finite`, the
same way nullable values are proven present.

#### LN-252: Functions are pure, procedures have effects; both may return
- Status: fixed (R37, a7066e0): a procedure whose name carries a unit gives a result, read only as the whole value of a declaration, an assignment, or a `return` (L0630), never dropped silently (L0612); on every engine and natively
- Source: owner, 2026-11-20
- Rules: R37

With procedures returning values, the split is about effects, not about
returning: a function is pure (same inputs, same answer, no outside
world); a procedure may have effects. Nim's `func` and `proc` work the
same way; SPARK's functions are pure too.
#### LN-220: Native code keeps overflow checks on constant positions
- Status: fixed (11f79d5, notes 5.2a): the operands' intervals prove `first + 1` and every other arithmetic whose result fits 64 bits, so its overflow check is left out
- Source: R115 build (`--proven` counts)
- Rules: R100, R99

`x[first + 1]` has no bounds check natively (a constant position in a
declared array, R100), but the `+` before it keeps its overflow check,
which can never fail. At least 60 of the 2,269 overflow checks the
Advent of Code days and coreutils tools keep are on `first + 1` alone,
and more are on other constant arithmetic (`first + HEIGHT_AT__COUNT_I`
with a constant). Proposed: fold constant arithmetic in an index when
compiling, as sizes already are (L0615).

#### LN-221: No program passes a certified build yet
- Status: open
- Source: R115 build (`lane check --proven --start solve|main` on every Advent of Code day and coreutils tool); range-proof build (11f79d5)
- Rules: R86, R100, R115

0 of 50 Advent of Code `solve` entry points and 2 of 21 coreutils tools
(`true`, `false`) pass. Since the range proofs (notes 5.2a), 2,138 checks
remain, from 5,214: overflow 54 (from 2,251), bounds 727 (from 1,415,
argument positions included), range 526 (from 593), division 7 (from
131), file 350, length 277, full collection 62, text fits 52,
precondition 46, bit width 20, shift 14, character code 3. The most
common reasons left: file checks (LN-223), stores wider than their
destination (LN-281), whole-array lengths (LN-280), indices and views
wider than their array (LN-282), sizes unknown when compiling (LN-283),
and argument positions (LN-284). Full collections are LN-032; contracts
LN-150.

#### LN-222: A collection can't be emptied with `{}` by assignment
- Status: fixed (R121, c120c6f): `q := {};` empties a queue, set, or map, which keeps its capacity, on every engine and natively; a fill or a list in an assignment is still refused (L0616)
- Source: R113 build
- Rules: R92, R113

R113 lets an array take its declaration's forms in an assignment
(`grid := { all 0 };`). A collection's declaration forms, `{}` and a
list of items, are refused in an assignment (L0616), so a queue is
emptied only by assigning another empty collection. Options: allow
`q := {};` and `q := { a, b, };` as in a declaration (Rust's
`v.clear()` and Ada's `Clear` are methods instead), or keep collections
changing only through their methods and a method `.cleared()`.

#### LN-223: Do checks of outside values count against a certified build?
- Status: fixed (729891a): outside-world failures handled through outcomes (`open_file`, `read_chunk`, `write_file`) don't count against `--proven`; a built-in that stops the program on one (`read_file`, `file_length`, and `argument` past 65,536 bytes) is refused once per call (L0872), naming the outcome-giving built-in to use. Proven-build counts: 1,532 unproven checks (was 2,138) and 306 refused calls (`argument` 256, `read_file` 50); the 350 file checks are gone (design notes 5.2a)
- Source: R115 build
- Rules: R100, R115

R100 says a value from outside the program is validated where it
enters, and that validation is live code, not defensive code. Today
`--proven` lists every kept check, including those that validate
outside values and can never be proven: `read_file` stopping when a
file can't be read (350 checks), an argument position past the last
argument (115), and a bit pattern or range check on a value read in.
Options: (a) they count, so a certified program reads files only through
built-ins that give outcomes (`open_file`, LN-167) and handles every
failure; (b) checks at an entry point are listed as validation and
allowed. Recommendation: (a), which keeps "certified" meaning no
inserted stop at all.

#### LN-280: Whole-array length checks are never proved
- Status: open
- Source: range-proof build (`lane check --proven` on every Advent of Code day and coreutils tool)
- Rules: R100, R115

277 of the 2,138 checks left are length checks (L1011): an array stored
or passed whole, or a view stored into a place, compares two lengths
when the program runs. The ranges know both sizes in most of them (two
declared sizes, or a view's length interval against a declared size),
but nothing proves the comparison yet. Proposed: prove it from the
sizes' intervals (notes 5.2a), as an index is.

#### LN-281: Stores wider than their destination's range
- Status: open
- Source: range-proof build
- Rules: R22, R98, R100

435 range checks (L1020) stay because the stored value's interval is
wider than the destination's range, and 91 more because it has no
bound (a value built from a length or a pass count with none). Mostly
a counter stored one past
its declared bound (`k__count_i + 1` may be 1 to 2147483648, but
`k__count_i` holds 0 to 2147483647), and values passed to parameters,
fields, and results with narrower ranges. The guard that keeps the
value in range relates two variables (`k < n` with `n` a variable), or
comes from the loop the store is in, which the intervals don't keep.
Options: declare the ranges the program means (one past the bound
where a counter reaches it), or relational facts between two variables
(octagons; notes 5.2a, limits).

#### LN-282: Indices and views wider than their array
- Status: open
- Source: range-proof build
- Rules: R100

313 bounds checks stay because an index's (or a view's start and
length) interval is wider than the array, with no condition relating it
to the array's length: 186 indices (`word_starts__count_i[first +
word_count__count_i]`, with the count up to 11 in an array of 11), 18
view starts, and 109 view ends (a start and a length that both vary, as
`line__text[first + start__count_i for LENGTH__COUNT_I]`). The
relational bound (notes 5.2a) proves one term against an array's length,
with constant offsets only. Options: a view's start plus its length
against the length as one fact; guards written as the analysis reads
them.

#### LN-283: Array sizes unknown when compiling
- Status: open
- Source: range-proof build
- Rules: R43, R100

253 bounds checks stay because the array's size isn't known when
compiling: views of `argument(k)` (its length is known only as 0 to
65,536), array parameters of a module's public functions (their callers
are outside the module, so their sizes aren't merged from calls), and
views passed on. Options: `requires xs.length >= N` on a public
function, assumed inside it and checked at each call as SPARK does; a
relation for `argument(k)`'s length while `k` isn't stored.

#### LN-284: Argument positions not proved below `argument_count()`
- Status: open
- Source: range-proof build
- Rules: R100; notes 13.10

156 argument position checks (L1001) stay: `argument(k)` with `k` a
parameter (`argument_kind__count_i(position__count_i)`), or a loop
counter whose `k < argument_count()` a store on a path that falls
through ended (`k++` in an inner arm). Options: `requires k <
argument_count()` on the helpers, assumed inside them; keeping a fact
across a store that only moves the counter toward its bound.

#### LN-260: The start's name changes with its result
- Status: fixed (c120c6f): a start is named after its program and gives the program's status, `procedure head__head_status(void)` in `head.lane`, for every coreutils tool (`true__true_status` too, whose one status is success), so `compare.sh` builds each with `--start TOOL__TOOL_status` and no longer searches the source. The bakery names each tool's start too (d0992d0, LN-527), so `lane run head.lane` needs no `--start`. Names ignore case, so a local can't take the start's name (`cut__cut_status` in `cut.lane` became `input__cut_status`), and no member may be `HEAD__HEAD_STATUS`
- Source: LN-197 build (`projects/coreutils/tests/compare.sh`)
- Rules: R37, R45, R66; LN-249

A start that gave the exit status carried its unit in its name
(`main__exit_status_i`), and one that gave nothing didn't (`main`, for
`true` and `echo`). So `--start` differs between tools, and
`compare.sh` finds each tool's start by searching its source. The bakery
naming each program's start (R45, proposal section 3.5) removes the
guess; until then a script must know the start's name.

#### LN-261: A byte and a bit pattern still mix through whole arrays and results
- Status: open
- Source: LN-246 build
- Rules: R63, R100; L0835

The checker keeps bytes apart (L0835) wherever it knows an expression's
unit from a name: a variable, a parameter, an element, a field, or a call
whose name gives a byte. An array passed whole to a `name__bits8[]`
parameter, or a `__bits8` function's result stored in a byte, is not
refused, and every engine holds both as 8-bit patterns, so nothing stops
it when the program runs. Proposed: compare the element units of array
arguments, results, and stores in the checker, as single values are.

#### LN-262: A byte prints as a bit pattern
- Status: fixed (b19e94e): there is no `print` (R120), and a byte in a hole is L0860 (no default format, LN-253); `write_output(b)` writes the byte itself
- Source: LN-246 build
- Rules: R21, R63

`print(b)` on a byte writes `0x41`, as for a `bits8`, because every
engine holds a byte as an 8-bit pattern; `print(to_count(b))` writes
`65`. Options: (a) print a byte in decimal, its value, which needs the
engines to tell a byte from a bit pattern; (b) refuse `print` of a byte
(bytes are written with `write_output`, which writes the byte itself).

#### LN-263: Each `argument(k)` has its own 64 KiB buffer natively
- Status: open
- Source: LN-246 build (`projects/coreutils/tail.lane`)
- Rules: R5, R84

A native `argument(k)` is a view of a copy of the argument in a 64 KiB
buffer of its call site's own (static memory: nothing recurses, and a
view is read where it is written). `tail` has 42 call sites, so 2.6 MiB
of zeroed memory. On Linux the view could point into `argv` itself; on
Windows the arguments could be converted from UTF-16 once, at the first
call, into one buffer sized from the command line (at most 32_767 UTF-16
units, so 96 KiB of UTF-8).

#### LN-253: Plain holes and default formats
- Status: fixed (b19e94e): holes in every text literal (L0115), with defaults for whole numbers, characters and text only; anything else is L0860, which says a bakery format will be needed; on every engine and natively (design notes 10.3)
- Source: owner, 2026-11-20; related LN-235, LN-237
- Rules: R21, R85

A plain hole `{x}` with no format is allowed for whole numbers (decimal),
characters and text. Bytes have no default format: a byte in a hole must
name a bakery format. Other kinds get defaults only if the owner adds them.

#### LN-290: Storing a literal with holes where its longest text may not fit
- Status: fixed (b9c0352, 29a675c): a literal with holes longer than where it is stored is checked when it runs (L1011) and listed by a proven build (LN-232); one whose length is known only when it runs is LN-1207
- Source: LN-253 build
- Rules: R21, R109; proposal 2.6

Used as a value, a literal with holes is text of its longest length.
Stored where that doesn't fit, it is L0861, even when the text it gives
would fit, since text is never cut. The proposal's guarded form (name it
first, then store it only after checking `.size()`) needs the store to
use the text's size, not its capacity, on every engine and natively.

#### LN-292: `write_output` keeps its whole-number form
- Status: fixed (65ed76c), as decided (owner, 2026-11-25): `write_output` and `write_error` of a whole number are L0250, whose help writes the hole (`write_output("{count__count_i}")`), or, for a value with an operator, a constant first; every program is migrated (the projects, the examples, and the Rust test programs), the fuzz generator too. A value whose expression has an error of its own is reported by that error alone
- Source: R120 build; related LN-244
- Rules: R13, R120

LN-244's option (a) drops the number form, since a hole formats numbers.
A hole holds only a name, so a `print` of a call or an expression became
two statements, `write_output(total__count_i(...));` and
`write_output("\n");` (about 55 in the Advent of Code programs and 230
in the test programs). Options: (a) drop the number form, and name each
such value with a constant first; (b) keep it as the way to write a
computed number.

#### LN-293: Flags, choices, bit patterns, records and collections are spelled out
- Status: open (waits for LN-237, LN-249)
- Source: R120 build; stage 1 lexer, 2026-11-29 (`write_bits` in `language/stage1/tokens.lane`, a nibble loop, since `{v:hex}` is L0341 for a `bits64`)
- Rules: R63, R80, R120

None has a default format in a hole (LN-253), so the programs that
printed one now write it out: a context for a flag (`true`, `false`), an
`on` for a choice (its member names), a loop of hex digits for a bit
pattern (`write_hex` in the test programs, `write_word` in AoC 2015 day
4), and loops for arrays and collections. Bakery formats will shorten
them once their syntax is settled.

#### LN-254: `[all]` for a whole dimension of a view
- Status: fixed (R84, c120c6f): `[all]` is a whole dimension in any bracket of a view; `[first for all]` is refused with a message naming `[all]` (L0823), and `[start for all]` (to the end) stays; a last `[all]` is refused, as leaving it out says the same
- Source: owner, 2026-11-20
- Rules: R84

`grid[all][first + x]` is a column; `[first for all]` is no longer written.

#### LN-255: Exit status as a choice each program declares
- Status: fixed (R122, c120c6f): the built-in `exit_status` unit is gone; a recipe declares the status choice and `encoding exit_code of Head_Status { SUCCESS__HEAD_STATUS is 0, ... }` (provisional syntax, LN-301), covering every member once, each in 0 to 255 (L0836); a start whose result isn't such a choice is L0631; every coreutils tool declares its own (`projects/coreutils/status.recipe`), with GNU's exit codes
- Source: owner, 2026-11-20; related LN-197, LN-239
- Rules: R37, R80

The start procedure's result is a choice the program declares, saying what
each status means (`SUCCESS__HEAD_STATUS`, `MISSING_FILE__HEAD_STATUS`),
with an explicit encoding to process exit codes at the boundary (R80:
outside encodings are declared separately). Programs that never exit, such
as embedded tasks, declare none.

#### LN-256: The proof flag's name: `--certified` overstates it
- Status: fixed (7afffdf): the flag is `--proven` in the CLI, help, explanations, docs, and tests
- Source: owner, 2026-11-20
- Rules: R115

DO-178C tools say "certifiable", never "certified": certification belongs to
a whole system. Candidates: `--proven`, `--certifiable`, `--no-runtime-checks`,
`--strict`. (`--pedantic` means strict standard warnings in GCC.)

#### LN-257: Escapes are part of every text literal, not configurable
- Status: decided (owner, 2026-11-20): escapes are fixed in every text literal; `echo -e` interpreting its input is the tool's own job
- Source: owner, 2026-11-20
- Rules: R21, R105

`\n`, `\t`, `\a` and the rest work in every Lane text literal, as in C. A
per-project escape table in the bakery would make the same literal mean
different things in different projects. `echo -e` reading backslashes in
its *input* is the tool's own job, separate from Lane's literals.

#### LN-310: Types from names rule out abstraction
- Status: decided (owner, 2026-11-25): keep names carrying type and unit (LN-002); named ranges and domain types come later as additions
- Source: language-design review (literature), 2026-11-20
- Rules: R1, R16, R70; related LN-002

Parnas's information hiding and Ada's private types: representation and unit live in every client's identifiers, so changing an integer to fixed point renames every use, two quantities in one unit can't be distinct types, and ranges can't be named (the same 64-bit range repeats across coreutils signatures). Recommendation: named domain types in recipes (unit, range, representation) that names are checked against, and unit variables in signatures (erased, one body, so R16's reasons don't apply). The owner decided names carry the type (LN-002); this asks to revisit.

#### LN-311: Any context can loop; mark loops at the head
- Status: decided in principle (owner, 2026-11-20): loops are marked at the head (`loop_` names, built as LN-1012, 3479fe9, 76eb862); the variant goes on its own line, and formal-methods lines (variant, and possibly requires and ensures) are set apart by a prefix such as `-- `; the owner leans to a loop body continuing by itself; revisit later
- Source: language-design review (literature), 2026-11-20
- Rules: R7, R27, R46; related LN-012

`restart` is legal in any arm, so a reader must scan every arm to know whether a context repeats, and `restart` means re-test in one place and next element in a for-each. Recommendation: mark looping contexts at the head with a mandatory variant, allow `restart` only there, and let non-looping arms end implicitly (183 `leave`s in 406 contexts in AoC 2016).

#### LN-312: In-place update is an optimisation, not a rule
- Status: fixed (50d3ba4): `x := x.method(...)` updating `x` in place is stated as a language rule in the design notes (7.2, R85, R92), `lane help`, and L0822; the behaviour already held on every engine and natively (decided by the owner, 2026-11-20)
- Source: language-design review (literature), 2026-11-20
- Rules: R5, R37, R110; related LN-112, LN-263

`x := x.add(...)` runs in place by an optimisation the source doesn't show, so stack and timing claims rest on something hidden. Recommendation: make a checked `x := f(x)` in-place form part of the semantics.

#### LN-313: A module's meaning depends on context outside it
- Status: decided (owner, 2026-11-21): see LN-470 for two versions of one library
- Source: language-design review (literature), 2026-11-20
- Rules: R26, R53; related LN-237, LN-249

Recipes are inherited from parent folders and formats are bakery-only, so a library's holes resolve against whichever bakery builds it, against Ada's rule that a unit depends only on what it imports. Recommendation: formats in recipes or modules; recipes visible only through explicit imports.

#### LN-314: Features are piling up in small rules
- Status: decided (owner, 2026-11-20): write the normative grammar; the owner will review keywords by hand. The grammar is written (`grammar.md`, LN-326); the keyword review is the owner's
- Source: language-design review (literature), 2026-11-20
- Rules: R27; related LN-187, LN-248

About 119 active rules, about 161 diagnostic codes, 58 reserved words plus about 30 proposed (Ada 2012 has 73). Recommendation (Hoare, Wirth): freeze the keyword count, write the formal grammar before adding more, measure rules per feature.

#### LN-315: Outcomes cost enough that programs use sentinels
- Status: decided (owner, 2026-11-20): catch sentinels with a lint, and strict guidance for AI agents
- Source: language-design review (literature), 2026-11-20
- Rules: R38, R82

`tr` codes errors as `problem__count_i range 0 to 7`, `fold`/`cut` use `-1` sentinels, `Escape` uses `256` for none. Recommendation: choices and outcomes declared in modules, and a lint for ranges starting at -1 and integer-coded failure fields.

#### LN-316: "One way to do each thing" still leaks
- Status: fixed (50d3ba4): `++`, `--`, `+=`, and `-=` are removed, each a targeted error whose fix-it is the assignment (L0111, L0110); `restarts()` is no longer an anchor, so `x[ctx.restarts()]` is L0827 with the fix-it `x[first + ctx.restarts()]`; 412 shortcuts in the Lane programs and 72 in the Rust test programs became assignments, and 82 restart indices gained `first + ` (75 and 7) (decided by the owner, 2026-11-20)
- Source: language-design review (literature), 2026-11-20
- Rules: R51, R99; related LN-005, LN-011

`x[ctx.restarts()]` (61) and `x[first + ctx.restarts()]` (23); `x++`, `x += 1` and `x := x + 1`; four ways to prove presence; `argument(k)` takes a bare position. Recommendation: an `index` unit per array and one spelling for the restart anchor.

#### LN-317: The literal `1` and `++` depend on the unit's scale
- Status: fixed (1b81c37, d2bbc26): every number but `0` carries its name (LN-1144). Before: decided (owner, 2026-11-25): only `0` is unitless; every other literal in an expression carries its name, e.g. `1__count_i`
- Source: language-design review (literature), 2026-11-20
- Rules: R4, R108

`d__metres_i++` adds one metre; change the unit to feet and the meaning changes with no error (Kennedy). Recommendation: only `0` takes any unit; `1` and `++` apply only to `count`.

#### LN-318: Steelman and Ravenscar gaps
- Status: open
- Source: language-design review (literature), 2026-11-20
- Rules: R23, R100; related LN-071, LN-080

Concurrency, real-time and calibration are only proposed; bit packing is deferred though interface records (CAN signals) need it; there are no representation clauses; the main safety claim depends on a prover not built yet, while R100 already removes defensive checks.

#### LN-320: No fully typed tree: four places decide types
- Status: fixed in part (ae6875a, c07f9e4): the typing rules are written (notes 4.8); after lowering, `typed.rs` records every expression's and declaration's static type in a table keyed by node, complete for every checked program (tested on every test program and every project program); the operators', storing's and built-ins' rules are pure functions (`types.rs`), tested against the VM's operators; `scalars.rs` applies them with no sample values, and `check.rs` has no `Kind::Plain`; the range checker, the VM and native code read the table. A name with no unit is L0406 (LN-380), so every value's type comes from its name or a literal. Open: native code still carries machine types while emitting (LN-382)
- Source: compiler-construction review (literature), 2026-11-20
- Rules: related LN-080, LN-187

Appel ch. 5, Aho et al. ch. 5-6: semantic analysis should produce one attributed tree. Stage 0 decides types in the checker (some left `Plain`), in `scalars.rs` (by running VM arithmetic on samples), in native code generation (from initializers), and in the VM at run time, so the back end rejects programs the checker accepted (L0701). Recommendation: written typing rules, a type and resolved symbol on every node, and a back end that accepts every checked program.

#### LN-321: Check removal rests on an unverified interval analysis
- Status: open in part: the domain and transfer functions are written (notes 5.2a); the audit runs every left-out check; a certificate per build and an interim checker that shares no analysis with `ranges.rs` are built (43de500, `lane proof`; it re-verifies 708 of 2,374 Advent of Code obligations, LN-602). The owner chose to qualify the prover itself (LN-541)
- Source: compiler-construction review (literature), 2026-11-20
- Rules: R100, R110, R115; related LN-145

Cousot & Cousot interval domains; CompCert's verified-validator pattern. `ranges.rs` widens and narrows with no written soundness argument and no independent check, against notes 12.1 (code generation must not depend on proof results). Recommendation: document the domain and transfer functions; emit a certificate per removed check, re-checked by a small separate tool; a VM audit mode that runs every removed check and reports any that fire, over the whole test corpus.

#### LN-322: The engines share no IR
- Status: fixed (141dcf3, df1c76b, 08b2d23, 3c228ca, d14f204, 6dae88f): one typed, linear IR (notes 13.11), lowered once after every lowering decision (checks kept or left out with their proofs, for-each copies, restart counters, `on` compares, result destinations' facts, steps of views), is run by the VM, compiled by native code (byte-identical output) and probed by Taster; `lane ir` prints it; each engine's own lowering is deleted. What remains engine-specific is LN-440
- Source: compiler-construction review (literature), 2026-11-20
- Rules: related LN-159

Cooper & Torczon ch. 5; CompCert's chain of intermediate languages. The VM has its own IR, native code compiles the AST, and Taster probes the VM's IR, so coverage isn't measured on the executable. Recommendation: one typed linear IR after all lowering decisions, consumed by the VM, native code and Taster; template IDs become (IR opcode, machine type). Keep the tree-walker on the AST as the independent oracle.

#### LN-323: The listing checker would check patterns, not composition
- Status: open
- Source: compiler-construction review (literature), 2026-11-20
- Rules: related LN-153, LN-154

Translation validation (Pnueli et al. 1998; Necula 2000). Patterns like `mov rax,[rbp-X]` accept any X, so a wrong slot or jump target passes; inserted code without its own tag falls into class S. Recommendation: lift machine code back to IR and compare with the compiler's IR dump using slot and label maps; tags produced by each template; cross-check the decoder against XED or llvm-mc in tests (one author, one manual is weak independence).

#### LN-324: Test oracles aren't independent; no random programs
- Status: open in part: a random program generator and differential oracle are built (`stage0/src/fuzz/`, design notes 12.2; findings from LN-430); the oracles still share code (certification.md 5), and the poison value and mutation testing are open
- Source: compiler-construction review (literature), 2026-11-20
- Rules: related LN-080

Csmith (PLDI 2011), EMI (PLDI 2014). The VM shares `Interp::binary` with native code, uses 128-bit integers against native 64-bit, and gets starting values for unassigned variables, so some bugs can't show. Recommendation: a Lane program generator (easier than Csmith: no undefined behaviour), VM integers matching the target, a poison value for unassigned reads, and mutation testing of the checker.

#### LN-325: Lowering passes share one tree; names resolved about six times
- Status: fixed in part (ae6875a, c07f9e4): one pass after lowering (`typed::analyse`) gives every declaration a symbol and every use its symbol; the range checker (no more file, line and column), the VM compiler, native code, and `scalars.rs` read it. Open: the passes on the program as written keep their own scopes (LN-381), and the table is rebuilt after late lowerings and after merging modules (LN-383)
- Source: compiler-construction review (literature), 2026-11-20

Nanopass (Sarkar, Waddell & Dybvig 2004); symbol tables (Appel ch. 5). Several lowerings rewrite one AST type in place with no postcondition checks, six modules keep their own scope tables, and `ranges.rs` binds names by file, line and column. Recommendation: resolve names once to symbol IDs; give each stage its own type or a checker of its postconditions.

#### LN-326: The grammar isn't normative or quite LL(1); stage 1 can't use recursive descent
- Status: fixed in part: the normative EBNF is `grammar.md` (122 productions, 83 of them syntactic; 49 keywords and 29 symbols), and `tests/grammar.rs` checks it: well formed, LL(1) with no conflicts (LN-390), its terminals the lexer's, and all 143 project and example files parsed by a table-driven parser built from it (decided via LN-314, owner, 2026-11-20). Open: LN-391 to LN-393, LN-395, and stage 1's parser
- Source: compiler-construction review (literature), 2026-11-20
- Rules: related LN-187

Wirth, *Compiler Construction*; Aho et al. 4.4.4. The grammar is a comment in `parser.rs`; `null :=` and keyed initializers need two tokens of lookahead; record literals in `start` lines need a context flag; Lane forbids recursion, so the parser can't be ported directly. Recommendation: normative EBNF with FIRST/FOLLOW checked in CI, left-factor the two-token cases, and a table-driven parser with an explicit stack for stage 1.

#### LN-327: The bootstrap fixed point is underspecified
- Status: open
- Source: compiler-construction review (literature), 2026-11-20

GCC's three-stage compare; diverse double-compiling (Wheeler 2009). The notes ask stage 2 to reproduce stage 1 byte for byte, but stage 0 and stage 1 generate different code. Recommendation: require stage 2 and stage 3 to be identical, do diverse double-compiling with the rustc-built stage 0, and fix the Lane subset stage 1 is written in.

#### LN-330: 2015 day 4 hashes the key with its trailing newline
- Status: fixed (484f889): the key is the input's only line, read with the shared `only_line_length__count_ni` (it rejects a missing key, a second line, and a space or control character such as a CRLF's carriage return, as a malformed line 1); 2016 days 5 and 14 use it too, and `--start example` mines "abcdef\n" natively ([AoC example removed], then 6742839)
- Source: Lane code review, 2026-11-20

`2015/day04.lane:28` reads the key with `read_file` and never cuts the newline, so it hashes the key and its newline: the answer is silently wrong. 2016 days 5 and 14 do cut it. Fix: `key[first for line_length__count_i(key)]`.

#### LN-331: 2015 day 13 drops a last line without a newline
- Status: fixed (7215f83): rewritten on `word_start__count_ni`, `number_in_word__count_ni` and the shared line loop, with a `Parsed_Happiness` outcome and the guests in a sorted set; a last line with no newline is read, 0 or 1 guests give 0, and a malformed line (a word out of place, an amount outside 0 to 999, a name over 16 letters, a tenth guest) is reported. `--start check` covers each case
- Source: Lane code review, 2026-11-20

`2015/day13.lane:159` handles a line only when its newline arrives; a probe gave 108 instead of 274. With 0 or 1 guests a precondition fails, and malformed words trap in `digit_value__count_i`. Fix: rewrite on the parsing helpers and handle an unterminated last line.

#### LN-332: 2015 day 7 treats any unknown operator as RSHIFT
- Status: fixed (7215f83): `gate_of__gate_n` gives null for an unknown operator; operands are a wire name (one or two lowercase letters) or digits up to 65535, checked before they are stored, and so is the wire after the arrow. `--start check` reports XOR, a three-letter wire on either side, 65536, -1, ANDY and 12ab as malformed
- Source: Lane code review, 2026-11-20

`2015/day07.lane:56`: `x XOR y -> a` printed 0. A 3-letter wire or a number over 65535 traps with a range error instead of being reported malformed. Fix: a nullable gate lookup, and length and range validation in `connection_of`.

#### LN-333: Malformed input is handled three different ways
- Status: decided (owner, 2026-11-25): one shared line reader (missing final newline and CRLF accepted) and a failure status; it may live in a library
- Source: Lane code review, 2026-11-20
- Rules: R38, R122

12 files report "malformed line N", about 17 return silently with exit 0, and some trap on out-of-range values (2015 day 22 passes up to a million into `range 0 to 100`). Proposal: one policy, a shared line reader that handles a missing final newline and CRLF, reports, and returns a failure status.

The days fixed for LN-330 to LN-332 and LN-420 already agree with each other: they read lines with `line_length__count_i` (a missing final newline is read), report the first bad line with `print_malformed_line` and give no answer, and a single-line key goes through `only_line_length__count_ni`. Still open for the owner: CRLF in multi-line inputs, a failure exit status (a `Day_Status` choice with an `exit_code` encoding, R122), and moving the other days to the same reader.

#### LN-334: `common/md5` states its one-block limit only in prose
- Status: fixed (484f889): `digest_word__bits32`, `key_digest_hex__text` and the private `message_bytes__count_i` require `(key__text.size() + decimal_digits__count_i(number__count_i)) <= BLOCK_TEXT_LIMIT__COUNT_I`, with `decimal_digits__count_i` and `NUMBER_DIGITS__COUNT_I` public; 2015 day 4 and 2016 days 5 and 14 check their key against their largest number and report a malformed line 1 instead
- Source: Lane code review, 2026-11-20
- Rules: R13

`md5.liner:20,31` has no `requires`, so a long key traps on an index inside `message_bytes`. Fix: `requires key.size() + digits <= 55` (named), checked at call sites.

#### LN-335: `head -x` reports an invalid number, not an invalid option
- Status: fixed (ed753df): an unknown option letter is GNU's "invalid option", GNU's other options are refused as not supported, and an unknown long option is "unrecognized"; `compare.sh` checks `-x`, `-yz`, `--bogus`, and an ambiguous `--v`
- Source: Lane code review, 2026-11-20

`coreutils/head.lane:115` treats every `-X` as a line count; GNU says "invalid option". `compare.sh` has no such case.

#### LN-336: The assembunny multiply shortcut can overflow its register range
- Status: fixed (dea80a6): the shortcut returns null, so the loops run as written, when register a would pass 10^9; such a run stops at the `inc` that passes the range, as without the shortcut. 2016 day 23's `--start check_overflow` shows it
- Source: Lane code review, 2026-11-20

`common/assembunny.lane:221`: the product can exceed the ±10^9 register range and trap; the recipe's comment misses it, and Taster shows the shortcut never runs on the examples. Fix: check the bound and fall back to running the loops.

#### LN-337: Small program issues from the code review
- Status: fixed (484f889, 7215f83, dea80a6, f3db71e): 2015 day 7's `example` holds the puzzle's example; 2016 day 5 computes each interesting digest once; the dead `on` in `assembunny.lane` is gone; the stale comment went with the day 13 rewrite; 17 constants lost hand-counted sizes (R109); every line of the 30 files touched is at most 90 characters (R117; long field chains break before `.`, LN-422)
- Source: Lane code review, 2026-11-20

2015 day 7's `example` reads the input file instead of an embedded example; 2016 day 5 computes each interesting digest twice; `assembunny.lane:108-115` holds an `on … null` right after a null guard, which is dead code the checker didn't flag (R100); stale comments say "text has no slices"; constants carry hand-counted sizes despite R109; lines up to 531 characters despite R117.

#### LN-338: coreutils codes kinds and errors as integers, not choices
- Status: fixed in part (ed753df and the third chunk): `common.options` gives an `Option_Match` outcome (no -1 and -2), used by `cut`, `tail`, `head`, `uniq` and the new tools; `head`'s argument kinds are the choice `Head_Argument`, and `uniq`'s the shared `Argument_Kind`; the 14 new tools use choices and outcomes (`Key_Problem`, `Parsed_Key`, `Join_Step`, `Od_Kind`, `Sum_Option`, ...). Left: `cut`'s and `tr`'s failure codes and option positions
- Source: Lane code review, 2026-11-20
- Rules: R38, R80, R102

`head`, `cut`, `tr` and `tail` use numbered argument kinds, option positions and failure codes; `options.liner` returns -1 and -2 sentinels; `coreutils.recipe` declares no choices. Fix: choices, choice-indexed tables, and an outcome for option lookup.

#### LN-339: Duplicated code across AoC and coreutils
- Status: fixed in part (ed753df, the third chunk, 484f889, dea80a6, f3db71e): `DASH__BYTE` and `same_bytes__flag` are in `common.bytes`, and `uniq` reads its long options with `common.options` (so `--cou` works, as in GNU); new shared modules serve the new tools (`common/tabs`, `lines`, `encodings`, `digests`, `sums`). AoC: 2016 day 12 runs on `common/assembunny` (its 250-line interpreter and 50 lines of recipe types are gone, with `finished__bunny_machine` shared with day 23), days 23 and 25 call `print_malformed_line`, days 5 and 14 read their key with `only_line_length__count_ni`, md5 counts digits once (`decimal_digits__count_i`), and 2015 days 2, 5, 8, 13 and 14 use the shared line loop instead of character-by-character ones (LN-420). Left: the loop skeleton each day repeats (LN-421), and the line loop each tool writes (LN-400)
- Source: Lane code review, 2026-11-20
- Rules: R26

23 AoC files hand-write the line loop; 2016 day 12 has its own 250-line assembunny interpreter; two days retype `print_malformed_line`; most tools match long options by hand instead of `common.options`; `DASH__BYTE` is defined in 11 tools; md5's end marker is encoded three times. Long procedures (cut `main` 227 lines).

#### LN-420: Four 2015 days dropped a last line without a newline
- Status: fixed (f3db71e): days 2, 5, 8 and 14 read lines with the shared `line_length__count_i` loop; each `example` ends without a newline and gives the puzzle's answers
- Source: LN-331 fix, 2026-11-21
- Rules: R26; related LN-331, LN-333

Like day 13 (LN-331), they scanned the input a character at a time and handled a line only when its newline arrived, so an unterminated last line was silently left out (day 2's "[AoC example removed]\n[AoC example removed]" gave 58 and 34, not 101 and 48). Day 2 now reads each line as a `Present` record and reports a malformed one; days 5 and 8 report a line longer than their helpers take.

#### LN-421: No way to walk a text's lines
- Status: open
- Source: LN-339 fix, 2026-11-21
- Rules: R26, R84; related LN-339, LN-400

About 30 AoC days repeat the same skeleton: a start position one past the input's capacity, `line_length__count_i` on a view of the rest, a view of the line, and `start := start + (length + 1)`. A helper can't hold it, because the loop's body differs per day and Lane has no closures or iterators. Proposal: a for-each over lines, `start context_lines for line__text in input__text.lines()`, giving views without the line break (`\n` or `\r\n`), which would also settle LN-333's reader.

#### LN-422: R117 doesn't say where a chain of fields breaks
- Status: open
- Source: LN-337 fix, 2026-11-21
- Rules: R117; related LN-203, LN-374

`Current__Bunny_Machine.program__bunny_program.instructions__bunny_instruction[first + POSITION__COUNT_I]` doesn't fit a continuation line at the second indent. Stage 0 accepts a break before `.` (`... .program__bunny_program\n            .instructions__bunny_instruction[...]`), which `common/assembunny.lane` now uses, but R117 names only breaks before an operator. Tin needs a rule: before `.`, or never inside a chain (name a constant instead).

#### LN-340: Recipes can't declare constants
- Status: fixed (50d3ba4): a `.liner` declares public constants that importers list by name like other items (`use local common.parsing { TEXT_LIMIT__COUNT_I, ... };`), in sizes and ranges too, and a constant array keeps its dimensions' names; documented (13.3, `lane help`) and tested across a module boundary. It already worked for 9 constants; the restated record bounds stay until a recipe can name a constant (LN-370) (decided by the owner, 2026-11-20)
- Source: Lane code review, 2026-11-20
- Rules: R26, R79

Limits are restated in modules beside "as in the record" comments in 7 files, because recipes hold types but not constants.

#### LN-341: Built-in ranges have no standard names
- Status: open
- Source: Lane code review, 2026-11-20
- Rules: R22, R98

The file handle range `0 to 9_223_372_036_854_775_807` and argument index `0 to 2_147_483_647` are retyped more than 70 times across 14 tools. Proposal: standard named range types for built-ins.

#### LN-342: A caller's null guard doesn't reach the callee
- Status: open
- Source: Lane code review, 2026-11-20
- Rules: R82, R100, R114

A value proven present by the caller is still nullable inside the callee, leaving branches that can never run (2016 day 21, 2015 day 7), which R100 forbids. Related to `requires` being used as an assumption (LN-321).

#### LN-343: No multi-line text literals
- Status: fixed (50d3ba4): adjacent text literals are joined when compiling, one part per line (two on one line is L0117), holes in any part; 20 Advent of Code examples became such constants and `with_line__text` left `common.parsing` (decided by the owner, 2026-11-20)
- Source: Lane code review, 2026-11-20
- Rules: R21

Examples become 500-character lines or chains of `with_line__text` (2015 day 13). A multi-line literal would remove both.

#### LN-344: Contexts with no condition used only as scope blocks
- Status: open
- Source: Lane code review, 2026-11-20
- Rules: R97, R112

`head.lane:165` and cut's `context_list` exist only to open a new block for declarations; with R112 (declare with no value) they may no longer be needed.

#### LN-345: coreutils can't be measured with Taster
- Status: open
- Source: Lane code review, 2026-11-20
- Rules: related LN-198

Stage 0's `lane taste` passes no arguments, so coreutils' only coverage is `compare.sh` on Linux.

#### LN-350: The VM uses 128-bit whole numbers, native 64-bit; a checked program crashes the VM
- Status: fixed (527f712): every whole number and intermediate is 64-bit on every engine (`semantics.rs`, used by both interpreters, constant folding, the ranges' 64-bit test, and conversions); overflow is L1009 everywhere, and boundary tests run on the VM, the tree-walker, natively, and on Linux
- Source: Rust compiler code review, 2026-11-20
- Rules: R86; related LN-324

`interp.rs:26`, `vm.rs:2293`, `native/codegen.rs:5537`. `(a*a*b) rem c` with `range ?` values near the 64-bit minimum passes `lane check`, panics the VM and tree-walker ("remainder with overflow"), and stops natively with L1009. `differential.rs:585` pins a divergence as expected. Fix: one 64-bit arithmetic module, checked against 64-bit bounds, used by every engine and constant folding.

#### LN-351: Deep nesting overflows the compiler's own stack
- Status: fixed (7afffdf): a nesting limit of 256 (`limits.rs`, L0120: parentheses, brackets, calls, postfix steps, lists, blocks; a chain of one operator is one level, LN-474), with a bound of 10,000 operators deep counting each operator of a chain (L0121) and a 256 MiB compiler thread as backstops; 1,000 nested parentheses are one diagnostic
- Source: Rust compiler code review, 2026-11-20
- Rules: R5

`lane check` crashes (exit 127) on 500 nested parentheses or a 1,000-term sum; the parser and later passes recurse with no depth limit. Fix: a nesting limit with a diagnostic (about 128), plus a large-stack thread as a backstop; the limit also gives the self-hosted compiler its static bound.

#### LN-352: The VM refuses arrays of more than 8 dimensions; other engines accept them
- Status: fixed (c5ed8b8): the checker, the VM, and native code share one limit, 8 at most, which the bakery's `limits` block may lower (`dimensions: 3,`, LN-525); L0870 says when the bakery set it
- Source: Rust compiler code review, 2026-11-20

`vm.rs:32` `MAX_INDICES = 8`; the checker has no limit. Fix: one limit enforced by the checker, or no fixed buffer.

#### LN-353: Array sizes have no upper bound when checking
- Status: fixed (c5ed8b8): an array's elements, at 8 bytes each, must fit in the chosen target's memory (`memory__mebibytes`, 1024 MiB by default, so 2^27 elements; at most 1536), checked when compiling (L0871, LN-525); records' true sizes and the whole program's data are LN-667
- Source: Rust compiler code review, 2026-11-20
- Rules: R5

A `[N][N][N]` array with N = 2^32 checks clean, then the VM aborts on allocation and native reports a misleading message. Fix: a checker diagnostic for the total element count against one shared limit.

#### LN-354: A single value initializing an array passes `lane check`
- Status: fixed (7afffdf): a single value as an array's starting value is L0834
- Source: Rust compiler code review, 2026-11-20

`variable g__count_i[2][2][2] … := ZERO__COUNT_I;` checks clean, then every VM run stops with L1010 and native refuses to build. Fix: the shape check at check time (L0834).

#### LN-355: The tree-walker and VM have drifted, and the tests can't see it
- Status: fixed (729891a): one built-in table and implementation (`builtins::run`, every error at the call) for the VM and the tree-walker; the dual-engine tests compare rendered diagnostics, which found and fixed the `character_from_code` column drift
- Source: Rust compiler code review, 2026-11-20
- Rules: related LN-324

Both implement every built-in separately; a `file_length` error points at different columns. The dual-engine tests compare only error codes, and the engines share `Interp::binary`, so LN-350 isn't caught. Fix: one built-in table; compare rendered diagnostics.

#### LN-356: The compiler's own overflow checks are off in release builds
- Status: fixed (729891a): `overflow-checks = true` for release; the PE and ELF writers report offsets past 4 GiB (`PeError::TooLarge`) and the project loader more than 65,535 files as errors
- Source: Rust compiler code review, 2026-11-20

`Cargo.toml` has no `overflow-checks = true` for release; arithmetic like `pe.rs:186` (u32) and `project.rs:175` (`as u16`) can wrap silently. Fix: enable overflow checks; use `checked_add` and `try_from`.

#### LN-357: Native infers types by evaluating one sample value
- Status: fixed (c07f9e4): native code asks the pure typing rules (`types.rs`) and evaluates no sample value; a declaration's type comes from the type table (`typed.rs`); what it refuses once checked is listed in LN-382
- Source: Rust compiler code review, 2026-11-20
- Rules: related LN-320

`native/codegen.rs:108` and `:5278-5310` decide types from what `Interp::binary` returns on sample values, so build errors depend on sample choice; the checker's types are discarded. Fix: a typed IR from the checker (LN-320, LN-322).

#### LN-358: Smaller compiler issues from the code review
- Status: fixed in part (7afffdf, 729891a): VM fields by a position found when compiling, and the header comment corrected; a bad character poisons its statement (one L0101); `lane` exits 64 (usage), 65 (compile errors), 66 (input unreadable), 70 (a run-time check failed, every engine and natively), 73 (output unwritable), 101 (internal error), or the program's own status; dead code and clippy warnings gone. Open: Taster measures VM instructions; tests read files outside the crate and skip Linux silently; long files and functions
- Source: Rust compiler code review, 2026-11-20

VM fields are looked up by name on every access, and a header comment wrongly says native consumes the VM's IR; cascade suppression is a hard-coded list (`print('é')` reports a wrong argument-count error before the lexer error); compile errors, run-time errors and a program status of 1 all exit 1; dead code and 12 clippy warnings; Taster measures VM instructions, not native code; tests read files outside the crate and skip Linux silently without WSL. Files over 6,000 lines (`check.rs`, `native/codegen.rs`) and functions over 400 lines should be split.

#### LN-359: Prepare the Rust compiler's structure for self-hosting
- Status: decided in part (owner, 2026-11-20): retire the tree-walker for now; an independent reference interpreter may come later from the spec. The tree-walker part is fixed (6ab97e1): `--engine tree` is gone, the shared value code is in `value.rs` and `operators.rs`, and every program the tests run on the VM also runs natively where native code supports it (`native/agree.rs`). Open: the arena, interned names, work stacks, and 64-bit bounds
- Source: Rust compiler code review, 2026-11-20
- Rules: R5, R16

Lane has no unbounded recursion (only to a stated depth, LN-065), no unbounded allocation and nothing wider than 64 bits. Proposal: index-based AST arena, interned names, explicit work stacks with depth limits, no `Rc`/closures/`dyn`; redesign `ranges.rs` (`INF = 1<<100`) and `units.rs` (`Ratio` in i128) as saturating 64-bit bounds with an explicit unbounded flag. Retire the tree-walker or make it an independent specification interpreter.

#### LN-206: Formal-methods lines set apart from code
- Status: fixed (33bffa6, 43de500): proof lines start with `-- ` first on a line and end at `;`, each line they go on to starting with `-- ` too; `-- requires`, `-- ensures`, `-- decreases`, `-- invariant`, `-- recursion <= N;`, and `-- derives x from (a, b);` are lexed, parsed, and checked by every pass, and a development build runs them on the VM and natively (design notes 12.1; grammar.md 4.2, 4.3). Decided by the owner, 2026-11-21
- Source: owner, 2026-11-20; related LN-311
- Rules: R13

The owner suggests formal-methods annotations (loop variants, and maybe
`requires`/`ensures`) sit on their own lines with a distinct prefix such as
`-- `, so proof material reads apart from the code. The original SPARK did
this with `--#` annotation comments; SPARK 2014 moved to aspects in the code.

#### LN-207: Bit packing for interface records
- Status: fixed (3bedb54): option C built as decided (LN-273 to LN-279); design notes 5.9, L0890 to L0894; what is left is LN-640 to LN-652
- Source: owner, 2026-11-20; related LN-318
- Rules: R23, R24, R80
- Proposal: [bit-packing.md](proposals/bit-packing.md); decisions LN-273 to LN-279

Specifying bits is optional on a record field, not a new kind of record.
The owner prefers syntax close to `this.bits[0 to 11] := message`, made
consistent with Lane's views. Byte order (most or least significant byte
first) and bit numbering must be explicit. To iterate a few times.

#### LN-273: Bit packing: which syntax
- Status: fixed (3bedb54): option C, a bit encoding of an ordinary record, built (design notes 5.9); the wordy constants as declared values for autocomplete is LN-648
- Source: [proposal](proposals/bit-packing.md) 3, 5.1; related LN-207, LN-301
- Rules: R23, R80, R84, R122

Options: (a) bit views in code (`frame__byte.bits(order,
numbering)[first + 3 for 12]`), with no declarations; (b) placement on
the fields of a record (`speed__... is bits[first + 3 for 12];`), one
layout per record; (c) a bit encoding of an ordinary record, in the form
of R122's `encoding exit_code of ...`, one per boundary, so one record
can have an Intel and a Motorola layout. Also: whether bit views come
later for layouts that depend on values (IPv4 options). Recommended:
(c), with views deferred.

#### LN-274: How byte order and bit numbering are spelled and paired
- Status: fixed (3bedb54): byte order and bit numbering are the first lines of every layout (L0890), all four pairs allowed; the meaning of the two mixed pairs is LN-644
- Source: [proposal](proposals/bit-packing.md) 4.1, 4.2, 4.4; related LN-207
- Rules: R27, R93, R96

Options: (a) the values of two built-in choices,
`LEAST_SIGNIFICANT_FIRST__BYTE_ORDER` or `MOST_SIGNIFICANT_FIRST__BYTE_ORDER`
and `ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING` or
`ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING`, both required on every layout,
with only the two pairs where a field is a run of consecutive positions
(Intel, Motorola) allowed; (b) the same with all four pairs; (c) new
keywords; (d) one word per pair. No project default and never the
target's order. Recommended: (a).

#### LN-275: DBC Motorola start bits and mixed-order frames
- Status: fixed (3bedb54): Lane's own positions, mixed-order frames refused (one byte order per layout); the DBC importer is LN-640 and `lane layout` LN-641
- Source: [proposal](proposals/bit-packing.md) 4.3, 4.4; related LN-207
- Rules: R84, R99

DBC numbers every bit from the least significant bit of its byte and
gives a Motorola signal's most significant bit, so a signal Lane writes
`bits[first + 3 for 12]` is `4|12@0+` in DBC. Options: (a) Lane's
positions only, a DBC importer converts, and `lane layout` shows the DBC
start bit beside each field; (b) also accept DBC's numbering in an
encoding. Frames that mix Intel and Motorola signals: refuse them, or
allow a per-field order whose positions count in its own numbering.
Recommended: (a), and refuse mixed frames until a real one needs them.

#### LN-276: Raw values with no meaning when decoding
- Status: fixed (3bedb54): every raw value of every field decodes, checked when compiling (L0892), with `null := 3,` in a choice's encoding; a number's "not available" code is LN-647
- Source: [proposal](proposals/bit-packing.md) 3.3 (cover check); related LN-207, LN-018
- Rules: R38, R82, R100

Options: (a) every raw pattern of every field must decode to a value in
the field's range, a member, or `null` in a nullable field (`null is 3`
in a choice's encoding), checked when compiling, so `decoded` never
fails and needs no check when the program runs; (b) `decoded` gives an
outcome naming the field that failed. Also: how a number's "not
available" code (DBC's 0xFFF) is written on its line. Recommended: (a).

#### LN-277: Signedness, scale and offset of packed fields
- Status: fixed (3bedb54): scale through the unit, `offset` for a bias, `TWOS_COMPLEMENT__SIGNEDNESS` after a signed field's place, `UNSIGNED__SIGNEDNESS` never written (L0892)
- Source: [proposal](proposals/bit-packing.md) 3.1, 3.3; related LN-207, LN-070
- Rules: R25, R27, R101, R103

Options: (a) the scale only through the field's unit
(`unit sixteenth_kilometres_per_hour equals 1/16 kilometres_per_hour;`),
a physical offset through a reading unit, `offset` on a field line only
for a bias (a prescaler's "+ 1"), and `TWOS_COMPLEMENT__SIGNEDNESS` on
the line of a field whose range has negative values (unsigned written
nowhere); (b) `scale` and `offset` clauses on each field line, as DBC
writes them. Whether `offset` on a field line keeps one meaning with a
reading's `offset` (R27). Recommended: (a).

#### LN-278: Unused and fixed bits
- Status: decided (owner, 2026-11-27): unused bits are written `unused` (K1); 0 when encoding, ignored when decoding
- Source: [proposal](proposals/bit-packing.md) 3.6; related LN-207, LN-035
- Rules: R100

Options: (a) every bit of a layout is a field or a fixed value, with no
gaps or overlaps; `0 is bits[first + 15 for all]` writes 0 and ignores
the bits when read; bits that must be checked are fields of a bit
pattern the program compares; (b) unlisted bits are reserved; (c) a
separate form for must-be-zero bits that `decoded` checks. Also: SVD's
"preserve when written" for registers. Recommended: (a).

#### LN-279: The conversion built-ins, the frame's shape, and arrays
- Status: fixed (3bedb54): `encoded(value, boundary)` and `decoded(frame, boundary)`, the boundary named at each use, the shape on the first line (L0894); array fields are LN-646, and a choice's codes shared between boundaries LN-652
- Source: [proposal](proposals/bit-packing.md) 3.4, 3.5; related LN-207, LN-301, LN-035
- Rules: R16, R56, R80, R122

Options: (a) `encoded(value, boundary)` and `decoded(frame, boundary)`,
the shape (`byte[8]`, `bits32`) on the encoding's first line, and an
array field split evenly over its run in the order of its named
dimensions; (b) each boundary declared once, in the bakery or an
interface (LN-301), with its shape and order. Also: whether a choice's
codes can be shared between boundaries rather than repeated per bus.
Register access (volatile, width, order, read-modify-write, fields that
clear) stays with LN-035. Recommended: (a) for now, (b) once LN-301 is
settled.

#### LN-640: A DBC importer that writes recipes
- Status: open
- Source: track C build (bit encodings); decision sheet build list 33; related LN-275
- Rules: R23, R80

A CAN database (`.dbc`) lists each frame's signals with their start
bit, length, order (`@1` Intel, `@0` Motorola), sign, factor, offset,
and value tables. An importer would write the matching recipe: a record
per frame, a unit per factor (`unit sixteenth_kilometres_per_hour
equals 1/16 * kilometres_per_hour;`), a choice and its encoding per
value table, and the bit encoding, converting Motorola start bits to
Lane's positions (`8 * (s / 8) + 7 - s mod 8`). Out of scope for the
compiler: a separate tool package, as `svd2rust` is for SVD.

#### LN-641: No `lane layout` to draw a bit encoding
- Status: open
- Source: track C build; decided in LN-275
- Rules: R23

LN-275 decided that `lane layout <recipe>` draws each bit encoding as a
table of bytes and bits, with the field in each bit, both numberings,
and the DBC start bit beside each field, so a reviewer can compare it
with the DBC file. Not built yet; the encoding itself is the only view.

#### LN-642: `to_byte` always keeps its check, even when the value is proved in 0 to 255
- Status: open
- Source: track C build (`encoded`'s listing)
- Rules: R100, R115

`to_byte(x)` stops the program when `x` is outside 0 to 255 (L1017),
and the check is kept even when the ranges prove `x` fits: the IR
records it as kept without asking them (`ir/lower.rs`, `site_kind`).
Every byte `encoded` writes is a sum of fields' bits proved to fit, yet
each keeps a check, so `lane build --proven` refuses any program that
calls `encoded`. The same holds for `to_bits8` and its kin. Suggested
fix: ask the ranges for an `Obligation::Fits` on the argument, as an
overflow check does.

#### LN-643: `decoded`'s frame length is checked when the program runs
- Status: open
- Source: track C build
- Rules: R75, R100; related LN-150

`decoded(frame, boundary)` requires a frame of exactly the encoding's
size; the function written for it states this as a precondition, which
stage 0 checks when the program runs (L1013, reported at the call).
When the frame's size is known when compiling (`variable
frame__byte[8]`, a view `[first + k for 8]`), the check could be proved
and left out; contracts aren't proved yet (LN-150), so `lane build
--proven` refuses every `decoded`.

#### LN-644: What the two mixed byte-order and numbering pairs mean
- Status: fixed: decided 2026-11-28, option (a), as built
- Source: track C build; LN-274 allowed all four pairs
- Rules: R23

LN-274 allows all four pairs; the proposal only defined the two
matching ones (Intel, Motorola). Built: one rule for all four. The
numbering says where each position is in its byte; the byte order says
which end of a field's run is its most significant bit. So with
`LEAST_SIGNIFICANT_FIRST` and `ZERO_IS_MOST_SIGNIFICANT`, a 3-bit field
at `bits[first for 3]` holding 0b001 sets byte 0's top bit (0x80): its
bits run against the byte's own order, as in a bit stream sent least
significant bit first. Compared: Ada keeps a mixed field's bits in the
byte's own order and moves only whole bytes ("machine scalars"), and
`packed_struct` reverses only bytes too; Erlang reverses only whole
bytes (`little`). Options: (a) keep the built rule, one rule for four
pairs; (b) Ada's: in a mixed pair a field keeps each byte's own bit
order, and the byte order only orders bytes, so a field within one byte
reads the same in all four pairs; (c) refuse the mixed pairs again.
Recommended: (a), unless a real format needs (b).

#### LN-645: A frame that is one bit pattern (`bits32`, a register) isn't built
- Status: open
- Source: track C build; proposal 3.4 (c), LN-279
- Rules: R23, R63; related LN-035

The proposal's register example is `encoding timer_register of
Timer_Control { bits32, ... }`: `encoded` gives a `bits32` and
`decoded` takes one. Only frames of bytes (`byte[N]`) are built, and
`bits32` as a shape is L0890 with the fix `byte[4]`. Open: whether a
word's positions count from its least significant bit whatever the byte
order (the register reading), and how a register declaration binds an
address to the encoding (LN-035).

#### LN-646: Array fields can't be placed in bits
- Status: open
- Source: track C build; LN-279
- Rules: R23, R56

LN-279's option (a) splits an array field evenly over its run, in the
order of its named dimensions (four wheel speeds of 12 bits in 48).
Not built: an array field is L0892.

#### LN-647: A number's "not available" code, fixed-point numbers, and readings in bits
- Status: fixed (738fd19), as decided 2026-11-28: no `null` on a number field. A field is a plain whole number whose range is exactly what its bits hold (0 to 4_095 for 12 bits); the program checks the reserved code itself and sets its own nullable explicitly, and a `_ni` field's L0892 help writes that pattern out (on the reference card's bit encodings too). Fixed-point and offset readings stay refused until their raw form is designed. Raw codes are binary or hex (LN-985). Whether a choice keeps `null := …` is LN-986; a whole-number constant written in binary is LN-994. The CAN showcase has no such field
- Source: track C build; LN-276 left the spelling open
- Rules: R23, R82, R101

DBC signals often reserve their top code for "not available" (0xFFF in
12 bits). A nullable choice field has `null := 3,` in its choice's
encoding, but a whole number has no place to say which raw value means
`null`, so nullable numbers (`_ni`) can't be placed (L0892), and a
number's range must cover every raw value exactly. Options: (a) a word
on the field's line, `speed__x_ni := bits[first + 3 for 12] null
4_095,`; (b) every raw value outside the declared range decodes to
`null`, and `null` encodes as the largest raw value; (c) keep refusing.
Fixed-point fields (`_q`, a scale that isn't a unit) and readings (a
temperature with an offset, R101) are refused too, until their raw form
is settled. Recommended: (a), explicit and checked.

#### LN-648: The order, numbering, and signedness words aren't declared choices
- Status: open
- Source: track C build; LN-273 (autocomplete wanted), LN-274
- Rules: R93, R96

`LEAST_SIGNIFICANT_FIRST__BYTE_ORDER`, the two numberings, and
`TWOS_COMPLEMENT__SIGNEDNESS` are words an encoding reads, spelled as
members of choices `Byte_Order`, `Bit_Numbering`, and `Signedness`
would be; those choices aren't declared in the language's recipe, so
an editor can't offer them and a program can't hold one. Declaring
them is cheap; it waits for a use in code.

#### LN-649: Whole numbers wider than 62 bits can't be placed
- Status: open
- Source: track C build; related LN-459
- Rules: R22, R86

A whole-number field takes at most 62 bits (L0892), so the powers of
two that pick its bytes apart stay inside 64-bit whole numbers. CAN
allows 64-bit signals; they need unsigned or wide arithmetic (LN-459),
or a `bits64` field (refused for now: `to_count` of a `bits64` may not
fit).

#### LN-650: `decoded` is only the whole value of a declaration, an assignment, or a `return`
- Status: open
- Source: track C build
- Rules: R1, R37; related LN-279

`decoded` takes its record's type from where its value goes, so it is
written only where a name says that type (L0894). A record literal's
field (`Gateway { wheel__wheel_speed := decoded(...), }`) and an
argument also name it, and could be allowed; so could a type written at
the call, which LN-279 rejected for naming the boundary only.

#### LN-651: Code written for `encoded` and `decoded` shares the call's position
- Status: open
- Source: track C build
- Rules: R100; certification 4.1

Each call's conversion is a Lane function the compiler writes
(`bitpack.rs`), every token at the call's span, so a stop points at the
call. In turn, `lane build --listing`, `lane taste` coverage, and the
ranges' proofs see one position for the whole function: proofs at one
position merge (a check is left out only if every one there is proved),
and coverage of its branches is reported on the call's line. A
traceability rule for compiler-written code (certification 4.1) would
say how it is shown.

#### LN-652: A choice's codes are written again at every boundary
- Status: open
- Source: track C build; LN-279's open question
- Rules: R80

A record placed on two buses needs its choices' encodings at both
(`encoding chassis_can of Wheel_Direction { ... }` and `encoding body_can
of Wheel_Direction { ... }`), even when the codes are the same, and
nothing keeps them in step. Options: (a) keep one per boundary; (b)
name another boundary's encoding (`encoding body_can of Wheel_Direction
is chassis_can;`); (c) codes on the record's line. LN-301 left the word
order and boundary declarations open too.

#### LN-360: `argument` stops on a long argument, and has no outcome form
- Status: open
- Source: LN-223 build (`lane check --proven` on the coreutils)
- Rules: R100, R115; related LN-223, LN-240

`argument(position)` stops the program (L1011) when an argument is longer
than 65,536 bytes. A proven build refuses it (L0872) as it refuses
`read_file`, but there is nothing to use instead: no built-in gives an
argument as an outcome. All 256 refused `argument` calls are in the
coreutils (and 278 more in its third chunk's 14 tools), so no tool can
pass `--proven` until there is one. Options: (a) an outcome,
`ARGUMENT__ARGUMENT_RESULT gives (text__byte[65_536], size__count_i ...)` and `TOO_LONG__ARGUMENT_RESULT`; (b) arguments
declared with a maximum length where the start declares them (LN-240),
checked once at entry as validation (R100).

#### LN-361: A failed write to standard output differs between the VM and native code
- Status: fixed (399cd16): (a), as decided in LN-166: a failed write to standard output, at any write or at the last flush, stops the program with status 1 and writes nothing on every engine: `lane run` (L1022 is never shown), Windows executables (which ignored the failure before), and Linux ones with `SIGPIPE` ignored; with `SIGPIPE` at its default, Linux ends the program by the signal, as GNU tools; tested through a closed pipe on all three
- Source: LN-358 build (exit statuses)
- Rules: R100

When standard output can't be written (a closed pipe with `SIGPIPE`
ignored, a full disk), the VM stops with L1022 and `lane run` now exits
70; a native program exits silently with 1, as GNU tools do (and on Linux
dies by `SIGPIPE` by default). Options: (a) the VM exits 1 silently too,
treating it as the outside world's failure, not a check; (b) natively,
write L1022's message and exit 70; (c) make it an outcome of
`write_output`.

#### LN-370: A recipe can't name a constant, so record bounds are restated
- Status: open
- Source: LN-340 build; stage 1 lexer, 2026-11-29 (`stage1.recipe` restates the lexer's 1 MiB source limit and the keyword count in every record bound)
- Rules: R26, R43, R79; related LN-340, LN-076

`.liner` constants are shared (LN-340), but a record's sizes and ranges
are written in a recipe, which holds no constants and reads none, so code
restates them beside "as in the record" comments: 2016 days 8, 11, 12,
13, 15, 17, 21, and 22, and `common/assembunny`. Options: (a) a recipe
may name the constants of a `.liner` it lists; (b) constants in recipes;
(c) records declared in a module's `.liner`, with LN-076.

#### LN-371: A later dimension's length reads the first row
- Status: open
- Source: LN-074 build
- Rules: R56, R58, R99

`grid__flag.y.length` and `last` in a later dimension are read as the
length of `grid__flag[first]` on every engine (as `grid[first].length`
was), so on an array with no rows (a `[x:, y:]` parameter given a view of
0 rows) they stop with L1001 instead of giving the length. The VM keeps an
array as rows and has no shape for an empty one; native code has every
length. Fix: every engine carries each dimension's length.

#### LN-372: A function over arrays is written for one set of dimension names
- Status: fixed (b65a091) as decided (owner, 2026-11-21): dimension names in a call use `x is row` (LN-475), so one helper serves `[x, y]` and `[row, column]` arrays
- Source: LN-074 build
- Rules: R16, R56, R75

An argument names its parameter's dimensions, in order (L0637), so a
helper serving `[x, y]` and `[row, column]` arrays needs two copies, or
one caller renames its declaration. Options: (a) keep it: the names are
part of the type, as units are; (b) rename at the call, `f(grid as [x:,
y:])`, visibly; (c) a parameter declares positions only and the names are
checked where it is indexed.

#### LN-373: Named dimensions are lowered before checking
- Status: open
- Source: LN-074 build
- Rules: R56; related LN-320

`dims.rs` checks the names and rewrites each named index into positions
before the checker runs, so later passes see no names: their messages
rebuild them from a side table (`dims::show_named`), and the run-time
messages show positions (`the view [3 for 2] goes past the end of an
array of 4`). One typed tree (LN-320) would keep the names to the end.

#### LN-374: Removing `++` and `+=` lengthened lines past 90 characters
- Status: open
- Source: LN-316 build
- Rules: R117

`x := x + 1;` repeats the place, so 130 rewritten lines in the Advent of
Code, coreutils, and native test programs are now longer than 90
characters (72 of their originals already were), such as
`brightness__count_i[x: first + x__count_i, y: first + y__count_i] :=
...`. The formatter (Tin) would break them before an operator; until it
exists they are left as written.

#### LN-390: A unit conversion writes two expressions side by side
- Status: fixed (05b448c) as decided (owner, 2026-11-21): a conversion is written `unit feet equals 381/1250 * metres;`: the factor is an operand or a fraction of two (`Factor` in `grammar.md`), and `*` starts the units; the old form and `2 - metres` are refused where the `*` belongs; the grammar has no LL(1) conflict left, and `tests/grammar.rs` lists none; every recipe, test, and current document is rewritten
- Source: grammar check (LN-326), 2026-11-21
- Rules: R25, R96; related LN-326, LN-370

`unit feet equals 381/1250 metres;` is `"equals" Expression [ Expression
]`, so every token that can start an expression can also follow one.
This one production causes all four of the grammar's LL(1) conflicts
(`grammar.md` 6.1): `-` after an operand, `(` after a name or a method,
and a second text literal. Both parsers take the longer form, so `unit
feet equals 2 - metres;` reads `2 - metres` as the factor and the
checker reports the units missing. Options: (a) `unit feet equals
381/1250 * metres;`, one expression that the checker splits into the
number and the units, as it already checks each; (b) a literal factor,
`whole_number [ "/" whole_number ] | decimal_number`, since recipes have
no constants (LN-370); (c) keep it, with the four conflicts resolved by
the longer match.

#### LN-391: A record literal can't stand in a start line or a range
- Status: open
- Source: compiler-construction review (literature), 2026-11-20 (LN-326); grammar check, 2026-11-21
- Rules: R22, R46, R76, R81, R87

In `start context_x if a {` the `{` opens the block, so after `if`,
`else if`, `on`, `for ... in`, and `range` the parser keeps a flag
(`no_record`) that stops `name {` being read as a record literal; inside
parentheses, brackets, and arguments one may stand. `grammar.md` states
this without a flag: six header productions (`HeaderExpression` to
`HeaderAtom`) repeat the expression productions without a record literal
at the top level, so the grammar is LL(1) here, at the cost of 6 of its
82 syntactic productions. Remaining: the parser (and stage 1's
table-driven one) follows the separate productions. No syntax change is
needed; one that marked a record literal before its `{` would remove the
six productions.

#### LN-392: A named dimension and an index both start `[ name`
- Status: open
- Source: grammar check (LN-326), 2026-11-21
- Rules: R56, R99, R102

`grid__flag[x: first + 3, y: last]` and `line__text[line__text.size()]`
(or a size `[LIMIT__COUNT_I]`, or a choice index `[kind__gate]`) both
start with `[` and a name, so the parser looks at the third token for
`:` (`at_named_bracket`). `grammar.md` left-factors `Sizes` and
`Bracket`: the first item is read as an expression, then `:` or not, and
later dimensions start `name :`. Remaining: the parser decides as the
grammar does, and checks that the expression before `:` is a plain word
(L0634, which `dimension_name` reports today). `ParameterShape` needs no
change: `]` or a name follows its `[`.

#### LN-393: A keyed list item and a plain one both start `{ name`
- Status: open
- Source: compiler-construction review (literature), 2026-11-20 (LN-326); grammar check, 2026-11-21
- Rules: R42, R102

`{ NORTH__HEADING := EAST__HEADING, ... }` and `{ a__count_i, ... }`
need a second token to tell apart, and the parser peeks at it for every
item. `grammar.md` left-factors `ListBody`: the first item is read as an
expression, then `:=` or `,` decides, and every later item is keyed or
plain to match, so "all keyed or none" (L0828) is part of the grammar.
Remaining: the parser decides on one token and checks that the first
key is a bare name.

#### LN-394: Lists have three rules for a trailing comma
- Status: fixed (c41d811, 4acfb6f): option (a), as decided (owner, 2026-11-21): a trailing comma before the `)` of parameters or arguments is L0216; `grammar.md` writes both lists `X { "," X }`, which needs no left-factoring
- Source: grammar check (LN-326), 2026-11-21
- Rules: R26, R42, R80; related LN-326

Members and items need a comma after every one, the last too (choices,
outcomes, encodings, list initializers, record literals: L0602); a `use`
list forbids a trailing one (L0840); parameters and arguments allow one
but don't need it, so `f(a, b)` and `f(a, b,)` are two spellings of one
call. The optional comma is also the only list that needed
left-factoring (`Parameter [ "," [ ParameterList ] ]`). No Advent of Code
or coreutils file writes one. Options: (a) forbid it in parameters and
arguments, as in `use` lists, whose items share a line; (b) keep the
three rules.

#### LN-395: The parser peeks two tokens where the grammar needs one
- Status: open
- Source: compiler-construction review (literature), 2026-11-20 (LN-326); grammar check, 2026-11-21
- Rules: related LN-326, LN-392, LN-393

The parser looks at a second token for `null :=` (a discarded result),
`is reading` (a reading scale), `[all]` and `x: all`, `[name :`
(LN-392), and a keyed first item (LN-393). `grammar.md` decides each on
one token: no other statement starts with `null`, and `reading` and
`all` start no expression. The review counted `null :=` as needing two
tokens; in the grammar it doesn't. Remaining: the parser decides as the
grammar does, keeping its messages (the hints for words from other
languages may still peek, since they only choose a message), so that
stage 1 can use the table-driven parser LN-326 recommends.

#### LN-380: Most certain type errors still wait for run time
- Status: fixed (b8e3d9c) as decided (owner, 2026-11-21): it was not enforced (`variable x := 1;` checked); now a value's name with no unit is L0406 (variables, constants, parameters, for-each items, record fields, outcome payloads), so the example no longer checks. No project file had one; two old test programs (`native/testdata`) named their gate and action numbers `__count_i`
- Source: LN-320 build
- Rules: R100; related LN-320

The type table knows every type, but `lane check` reports a type error
(L0834, L0835) only where the names' units and the literals decide it,
as before: `variable x := 1; x := "a";` checks, `lane run` stops at it
with L1010 (exit 70), and `lane build` refuses it. Reporting every
certain error when checking turns those programs from "checks, fails
when run" into "doesn't check". Options: (a) report all of them (L0834);
(b) keep the current line.

#### LN-381: Names are still resolved in the checker and other passes of the written program
- Status: open
- Source: LN-325 build
- Rules: related LN-325, LN-373

`typed.rs` resolves the lowered program once, and the range checker, the
VM compiler and native code read it. Passes on the program as written
keep scope tables of their own: `check.rs` (it reports on outcomes and
choice-indexed arrays, which lowering removes), `definite.rs`,
`sizes.rs`, `dims.rs`, the range checker's bound validator (constants by
name), and `units.rs`, which also keeps the conversions it finds by the
expression's address. Fix: lower after resolving, or resolve the written
program first and keep node numbers through the lowerings (with LN-373).

#### LN-382: Native code still carries machine types while it emits, and refuses some checked programs
- Status: open; native code now compiles the shared IR (3c228ca), which gives every instruction its static type and every slot its name and type, and reads its shapes, array elements and sizes from those types (LN-443); it still carries machine types while it emits, and refuses the programs listed below. Narrowed on 2026-11-29: nullable bit patterns (94274f9), returns of different lengths (0bfe907), `ensures` on array, record and collection results (79ba816), `read_file` into a view (1b7a139), fractions (2f45be0)
- Source: LN-357 build
- Rules: related LN-322, LN-357

Native code reads names, declaration types and the operators' rules from
the type table, with no sample values, but still passes each value's
machine type up from what it compiled, and compiles a function when a
call first needs its result, so the order of functions in the executable
follows the calls. What it still refuses (L0701) once checked is
unimplemented features: nullable plain text (`name__text_n[20]`,
LN-118); an array result whose size is known only when running (a
parameter returned whole, `return t__text;`); a hole of text with steps
of its own (a column) whose length is known only when running;
assigning a view part of the same array when the array's size isn't
known when compiling; `argument` in a recursive routine (LN-777); text
that isn't a literal where bytes are held (LN-1181); very large frames
or arrays. The rest are defensive and can't be reached by a checked
program. Fix: the shared IR (LN-322).

No longer refused: `_q` numbers and decimal literals (LN-108); `_r`
fractions, held as whole numbers on every engine until bounded
fractions are built (LN-066, 2f45be0); nullable bit
patterns (LN-118, 94274f9); collections of every item type the
checker allows (it refuses nullable items and plain text, L0821);
`ensures` on a function with an array, record or collection result
(79ba816); `return`s of different lengths (LN-452,
0bfe907); `read_file` into a view laid out as one row
(1b7a139). `write_output` of an array of numbers (L0834), a
module-level value read by a function before it is declared (L0626)
and the start's own errors (L0623) are refused by `lane check` and on
every engine.

#### LN-383: The type table is built again after late lowerings and after merging modules
- Status: open
- Source: LN-320 build

`typed::analyse` runs once before the range checker, again on the final
program (range checks and starting values are added after it), and again
on the merged program of a project (each module was analysed alone and
its items are renamed). The analysis is the same each time, but the
lowerings after it don't keep the table up to date. Fix: give range
checks and starting values their node and type as they are made, and
merge the modules' tables.

#### LN-470: Two versions of one library: the compiler refuses, and a vendored copy resolves it
- Status: fixed (c5ed8b8): two versions of one package are refused when the bakery is read (L0847), naming both requirements and the three steps; a second copy is a dependency with `copy_of` and its own name and folder, imported by that name (`use lib geodesy_1_9.distance`), with its own hash. A build is flat: every dependency of a dependency is pinned in the root bakery (LN-672). Renaming an imported item with `as` is LN-668
- Source: owner, 2026-11-21
- Rules: R26, R119; related LN-313

npm-style coexistence, but never silent. When two libraries need different versions of a third, the compiler stops and tells the developer to find versions with compatible dependencies. In a pinch the developer opens one library and changes its dependency version. A second copy of a library goes under a different folder name and is imported `as` a different name, so its types are visibly different from the first copy's. The docs must walk developers through this.

#### LN-471: `count` is not built in; the docs recommend it for a unitless value
- Status: decided (owner, 2026-11-21): `count` ships as the language's one built-in unitless unit, so built-ins like `.size()` and `find` have a unit; docs also recommend the name for plain values (read as a return to R96 as first written)
- Source: owner, 2026-11-21
- Rules: R96; related LN-317

Like C's `int i`, `count` is a name the docs suggest, not a type the language ships. Open: built-ins that return a plain number (`.size()`, `find`, `index_of`, `restarts()`, `character_code`) need some unit. Options: a unit named in the language's own recipe, as `exit_status` once was; or each project declares a dimensionless unit and built-ins use it.

#### LN-472: Showcase programs queue; Advent of Code and coreutils paused
- Status: decided
- Source: owner, 2026-11-21

Paused to save effort: Advent of Code (2015 and 2016 done) and coreutils (48 tools). Queue, in no order: Tokeneer (the public SPARK case study), a PID controller, a Kalman filter, CAN frame decoding, a state machine, a ring buffer and CRC, a Computer Language Benchmarks Game subset (n-body, spectral-norm, mandelbrot, fannkuch-redux, fasta), Rosetta Code tasks, Project Euler.

Pack 1 is in `projects/examples/`: a ring buffer and CRC, a state machine, Project Euler 1 to 10, ten Rosetta Code tasks, and fannkuch-redux; its findings are LN-700 to LN-709. Still queued: Tokeneer, a PID controller, a Kalman filter, CAN frame decoding, and the other Benchmarks Game programs.

#### LN-473: Library and module wording
- Status: decided (owner, 2026-11-26): one word, "package" (as Ada: a `.liner` spec and a `.lane` body); "library" and "module" are dropped. Diagnostics and the bakery say package (c5ed8b8); the keyword stays `use lib`, and messages about one `.liner` and `.lane` pair still say module
- Source: owner, 2026-11-21
- Rules: R26, R43

Today a module is one `.lane` and `.liner` pair, and `use lib` names something published and pinned by the bakery. Options: keep both words (module = one pair, library = a published set of modules), or use one word. Either way a library's own name must not contain `lib` or `library`, and the `use lib` keyword may need a new word.

Proposal: [bakery.md](proposals/bakery.md) 5. Recommended: the one word is **module** (what `use` imports, as today); a dependency is another **project** (a directory with its own bakery and version); "library" is dropped; `use lib` becomes `use pinned`, so the keyword count is unchanged.

#### LN-474: Nesting depth counts nesting, not the length of a chain
- Status: fixed (4692dbe): a chain of one operator is one level of nesting (L0120), read in a loop; a 1,000-term sum checks and runs on every engine. Stage 0 still holds a chain as a tree leaning left, so its operators, with those of the chains inside it, are bounded at 10,000 (L0121, `limits::MAX_CHAIN`), and the range checker proves a chain's checks in linear time
- Source: owner, 2026-11-21
- Rules: R14

A real nesting level (parentheses, blocks) beyond the limit means split the expression into named intermediates. A chain of one associative operator (`a + b + c + …`) is flat, so it should not count as nesting; generated code with a long sum is the case that could need it. Fix the parser to count only real nesting.

#### LN-475: Syntax for mapping dimension names in a call
- Status: fixed (b65a091, e5dbe09) as decided (owner, 2026-11-21), the `is` form: `total__count_i(grid__count_i[x is row, y is column])` maps every dimension of an argument to the parameter's names, once each, written in any order; an order other than the array's is a transpose (`Transposed`, IR `Transpose`), natively a view with its dimensions and steps swapped (the callee takes steps), on the VM a copy; a mapping only as an argument, and only with other mappings (L0639); `grammar.md` reads `is` and a name in `NullTest` and later mappings in `Bracket`, still LL(1); tested on the VM, Windows, and Linux; the same form in a view is LN-596
- Source: owner, 2026-11-21
- Rules: R56; related LN-372

Sketch: `total__count_i(grid[x is row, y is column])`, using `is` (or `equals`). Any order would allow a transpose, which is a view with swapped steps, never a copy.

#### LN-476: Regular expressions
- Status: fixed in part (abf3bbd): decided (owner, 2026-11-21): POSIX basic and extended syntax; matching never backtracks by default; a back-reference is a compile error pointing to an explicit backtracking function with a step budget that returns an outcome when the budget runs out. Built (design notes 10.6a): `find_basic` and `find_extended` (a Pike machine, leftmost-longest, static memory), `find_backtracking_basic` and `find_backtracking_extended` (a step budget, the `backtracked_match` outcome), patterns known when compiling checked then (L1220 to L1224), on the VM and natively, timed by `lane timing`; patterns known only when running built as LN-1836 (0d1e8d9); the shape questions are LN-1830 to LN-1835 and LN-2070 to LN-2076
- Source: owner, 2026-11-21
- Rules: related LN-180

Needed for `expr :`, and later `grep` and `sed`. Safety constraints: a non-backtracking matcher (no exponential time) with memory bounded by the pattern, patterns known when compiling checked then. Owner to choose the comparison semantics. Options: POSIX basic and extended syntax (GNU compatibility), or a smaller Lane-own pattern syntax.

#### LN-480: One-page Lane reference card
- Status: fixed (cfe05a2): [reference-card.md](reference-card.md); `language/stage0/tests/reference_card.rs` checks every code block on it with `lane check`, as one project, and runs its complete program; its length is LN-735
- Source: owner, 2026-11-21; related LN-472, LN-314
- Rules: R27

A single page: the few rules, one worked example per construct, and the
common errors with their fixes. For people, and as the first thing any AI
model reads before writing Lane. Also the base for trying cheaper models on
the showcase programs. Writing it found LN-730 to LN-735.

#### LN-481: A small model that writes Lane programs
- Status: open (idea from the owner, 2026-11-21)
- Source: owner, 2026-11-21
- Rules: R110

Train or tune a small language model to solve algorithm tasks in Lane. It
needs a corpus of correct programs, and the compiler, `lane taste` and the
random program generator can check its output.

#### LN-482: Keyed fills: `{ all := value }`, with `all` first for the rest
- Status: fixed (a1b1128): `{ all := value }` in declarations and assignments (`{ all value }` is L0233, whose help gives the new form); an array indexed by a choice may start its list with `all := value,` and name only the members that differ, each at most once (L0828), which `check::lower_choice_arrays` fills in member order, on every engine and natively; `all` not first, or `{ all := value, }`, is L0234; every program, test, message, the grammar, the card and the design notes are migrated (decided by the owner, 2026-11-26)
- Source: owner, 2026-11-26
- Rules: R42, R102

Fills use the keyed form `{ all := false }`. `all` may be combined with
specific keys, and then it comes first: `{ all := 0, NORTH__HEADING := 5 }`
means every position is 0 except the ones named after it. Only that order
is allowed (one way), and a key named twice is an error.

#### LN-483: One return point, after guards
- Status: decided (owner, 2026-11-26)
- Source: owner, 2026-11-26
- Rules: R97, R112

A function or procedure may return early only through guards
(`return … if …;`) before its main logic, and otherwise has one final
`return`. No `return` from inside nested contexts. Compare JSF AV rule 113
(single exit) and MISRA C:2012 Rule 15.5 (advisory).

#### LN-484: A hole names a bakery format with a colon
- Status: fixed (7c8c88f; decided by the owner, 2026-11-26): built as LN-660 says
- Source: owner, 2026-11-26
- Rules: R21; related LN-236, LN-237

`{TOTAL__DOLLARS_Q:money}`; a plain `{x}` uses the default for whole
numbers, characters and text.

#### LN-520: The bakery's syntax
- Status: fixed (c5ed8b8, d0992d0): option C, blocks of `key: value` with a space after the colon, read by Lane's lexer (`bakery.rs`, L0883, L0884, grammar.md 5); tasks will use the same form (LN-663)
- Source: [proposal](proposals/bakery.md) 3, 4; LN-249
- Rules: R34, R48, R93; related LN-236, LN-248, LN-484

Options, each shown as one complete bakery in the proposal: (a) Lane's
record bodies, `format money { places__count_i := 2, }`, with typed keys
and choice members as values; (b) plain lines like `go.mod`, `format
money base:10 places:2 grouped:true`, with its own lexer; (c) blocks of
`key: value`, `format money { base: 10, places: 2, grouped: true, }`:
the decided format form (LN-236) for every block, read by Lane's lexer,
one pair per line with a comma (L0602, L0603), and a key whose value has
a unit naming it (`memory__mebibytes`). Recommended: (c). It is the
owner's format form, one grammar, data only, and room to grow. Also:
the formatter writes `base: 10`, as named dimensions do, where the
owner wrote `base:10`.

#### LN-521: Where a dependency's files live, and how they arrive
- Status: fixed (c5ed8b8): each dependency is a folder in the project, `dependencies/<name>/` unless `directory` says otherwise; `lane fetch` copies it from the `url` in the bakery (a folder or a `file:` URL) and every build reads only the copy (L0885). Fetching over the network is LN-661
- Source: [proposal](proposals/bakery.md) 2, 6
- Rules: R34, R119; related LN-140, LN-470

Recommended: every dependency is a directory in the project,
`dependencies/<name>/` unless `directory` says otherwise, filled by an
explicit `lane fetch` and kept under version control; a build never uses
the network. A second copy (LN-470) is a dependency with `copy_of`,
which may be edited, so its hash is its own. Still open: where `lane
fetch` gets a dependency (a URL in the bakery, a registry, or a local
path). Compared: Zig names a URL and a hash; Go and Cargo use a
registry; `go mod vendor` and `cargo vendor` copy into the project.

#### LN-522: Content hashes in the bakery, not a lock file
- Status: fixed (c5ed8b8): `sha256` beside each version, written by `lane fetch` and checked on every build (L0886): SHA-256 over the files in path order (path, a zero byte, length, contents), names starting with `.` left out, line ends hashed as line feeds so Windows and Linux checkouts agree; no lock file
- Source: [proposal](proposals/bakery.md) 1.6, 6
- Rules: R34, R119; notes 13.3

The bakery pins each dependency by version and content hash (13.3).
Recommended: the hash sits in the bakery beside the version
(`sha256: "..."`), written by `lane fetch` and checked by every build,
SHA-256 over the dependency's files in a fixed order; no lock file.
Cargo, Go, Alire and npm keep hashes in a second file; Zig keeps them in
the manifest.

#### LN-523: Pinning the Lane version
- Status: fixed (c5ed8b8): `project { lane: "0.0.1", }`; another Lane is a warning in development and an error in a proven build (L0887). Every project bakery pins it (d0992d0, 3a1f180)
- Source: [proposal](proposals/bakery.md) 2, 6
- Rules: R34; notes 13.2

Bit-for-bit builds and the DO-178C configuration index need the exact
compiler. Recommended: `project` names the exact Lane version (`lane:
"0.3.0"`); another version warns in a development build and refuses a
proven one. Compared: Go's `go` and `toolchain` lines, Cargo's
`rust-version`, Zig's `minimum_zig_version` (all minimums).

#### LN-524: Build profiles
- Status: fixed (c5ed8b8): two profiles, development and proven (`--proven`), with no `profile` block (a `profile` block is L0883 and says why); `--target server` picks a bakery `target` block, `--target linux-x86-64` a system's defaults, on `check`, `run`, and `build`. Which target applies without `--target` is LN-671
- Source: [proposal](proposals/bakery.md) 2, 6
- Rules: R34, R115; related LN-256

Recommended: two profiles only, `development` (the default) and `proven`
(selected by `--proven`). A profile sets the target and whether lints
warn or fail, and never what a program means (no conditional
compilation, R34). Compared: Cargo and Alire allow named profiles that
change compiler switches.

#### LN-525: Memory and array limits from the target
- Status: fixed (c5ed8b8): a `target` gives `memory__mebibytes` (1024 by default, at most 1536) and `stack__kibibytes`; every array must fit in the memory (L0871), and `lane build` refuses a program whose computed stack doesn't fit (L0888); `limits` sets `nesting` (up to 4096), `operators` (up to 100,000, LN-582), and `dimensions` (at most 8), fed to `Parser::with_max_nesting`, the operator limit, and the checker. Records' true sizes and the whole program's data are LN-667
- Source: [proposal](proposals/bakery.md) 2, 6
- Rules: R5; related LN-352, LN-353, LN-474

Recommended: a target gives its static memory and stack
(`memory__mebibytes`, `stack__kibibytes`), with defaults for each built-in
target; every array must fit in that memory, which replaces the fixed
2^27 elements (L0871); the whole program's data and its computed stack
must fit too. The dimension limit is set in `limits` (`dimensions`, at
most 8), and the engines size their index buffers from the most a
program uses. `limits` also sets the parser's nesting limit (`nesting`,
256 by default, raised only for generated code) through
`Parser::with_max_nesting`.

#### LN-526: Formats belong to the project that declares them
- Status: fixed (7c8c88f; decided by the owner, 2026-11-26): a project's formats apply only to its own packages; a dependency's holes use its own bakery. Built (c5ed8b8, 7c8c88f): each package's holes find their formats in its own bakery, and an importer can't name a dependency's (L0340)
- Source: [proposal](proposals/bakery.md) 6
- Rules: R43, R53; related LN-237, LN-313, LN-484

A dependency's holes must not resolve against whichever bakery builds
it (LN-313). Recommended: a project's formats apply only to its own
modules, and a dependency's holes use its own bakery's formats. An
importer can't use a dependency's formats for now.

#### LN-527: Naming a program and its file
- Status: fixed (c5ed8b8, d0992d0): `program tools::compare_routes { start: ..., }` names `tools/compare_routes.lane` (L0889 if missing); `lane run`, `check --proven`, and `build` start there unless `--start` says otherwise. coreutils and the showcase examples have a block per program. Two programs in one file are LN-665, Advent of Code's folders and several starts LN-666, `--version` LN-669
- Source: [proposal](proposals/bakery.md) 3, 6
- Rules: R45, R122; related LN-243, LN-260

Recommended: a program block is named by its root-relative path, which
gives its file (`program tools.compare_routes` reads
`tools/compare_routes.lane`), as `use local` does, so there is no
`source` key; its `start` names the procedure; `--version` prints the
project's version. A project of many programs (coreutils) then has one
three-line block per program.

#### LN-528: Complexity metrics and their defaults
- Status: decided (owner, 2026-11-26): HIS defaults (cyclomatic 10, statements 50, parameters 5, context depth 4), changeable in `lints`; warnings in development, errors in proven. Built so far (c5ed8b8): the `lints` block is read and checked; the lint is LN-662
- Source: [proposal](proposals/bakery.md) 2, 6
- Rules: R41; related LN-075, LN-474

LN-075 decided a lint with thresholds in the bakery. Recommended: HIS's
metrics and limits as the defaults (cyclomatic complexity 10, statements
50, parameters 5, context depth 4), each changeable in the `lints` block,
reported as warnings in a development build and errors in a proven one.
The parser's nesting limit (LN-474) is separate.

#### LN-540: The prover's engine
- Status: decided (owner, 2026-11-26): (b) relational domains plus Lane's own decision procedure in Rust, with step limits; an external solver later only as hints. Built: the relations (prover phase 2, af42491) and the decision procedure (prover phase 3: `decide.rs`, `ranges/solve.rs`, notes 5.2a); what it leaves is LN-860 to LN-867
- Source: [proposal](proposals/prover.md) 3; related LN-016, LN-080
- Rules: R15, R52, R110

Stage 0 has no external dependencies, so an SMT solver can't be linked.
Options: (a) relational domains (octagons, congruences) added to the
interval analysis only; (b) (a) plus Lane's own decision procedure in
Rust (linear whole-number arithmetic, pure calls, arrays); (c) (b) plus
an external solver whose proofs a checker re-checks. Recommended: (b)
now, with step limits so every machine gets the same answer; (c) later,
only as a source of hints that count once Lane turns them into
certificates.

#### LN-541: Proof certificates and the independent checker
- Status: decided (owner, 2026-11-26): (c) qualify the prover itself; a separate checker may be used temporarily to get moving. The interim checker is built (43de500, `lane proof`, notes 5.2a), and documented as interim
- Source: [proposal](proposals/prover.md) 5; related LN-321, LN-151
- Rules: R110, R115

Options: (a) a certificate per obligation, re-checked by a separate
small checker that rebuilds each condition from the IR and replays the
proof; (b) the checker takes the prover's conditions as given and checks
only the arithmetic; (c) no checker, qualify the prover. Recommended:
(a): only the checker (about 4,000 to 5,000 lines, no search) needs
qualifying, TQL-5, or TQL-4 if proof replaces tests.

#### LN-542: What the prover may change in the code
- Status: decided (owner, 2026-11-26): (a) relational domains are fixed rules applied in every build; the decision procedure only accepts or rejects; a proven build emits no checks. Built in part (43de500): a proven build has no code for proof lines, the one way it differs from a development build (notes 13.1)
- Source: [proposal](proposals/prover.md) 3.6; related LN-019, LN-145
- Rules: R100, R110, R115

Options: (a) the relational domains join the fixed rules (a development
build leaves out what they prove), the decision procedure only accepts
or rejects, and a proven build emits no checks by rule; (b) only today's
intervals are fixed rules; (c) a development build leaves out whatever
the prover proves. Recommended: (a). (c) breaks R110. The cost: a proven
build may differ from the development build in the checks only the
decision procedure proved and in the proof lines a development build
runs, which the listing shows.

#### LN-543: How `depends` is written
- Status: fixed (33bffa6, 43de500): `-- derives x from (a, b);`, a field as `x.f`, `(void)` for no inputs, checked against the derived flow (L0913 to L0915). Decided by the owner, 2026-11-26: (c), as SPARK 2005
- Source: [proposal](proposals/prover.md) 4.6; related LN-016
- Rules: R27, R93

Options: (a) `-- depends x on (a, b);`; (b) `-- depends x from (a, b);`;
(c) SPARK 2005's `-- derives x from (a, b);`. Recommended: (a), plain
English in the owner's word, though `on` gets a second meaning (R27);
`(void)` for no inputs, and a record result may be split by field.

#### LN-544: Where `depends` is required
- Status: fixed (43de500): derived for every routine and printed by `lane flow`; a proven build refuses a public routine of a module it compiles without the line (L0916). Decided by the owner, 2026-11-26: (b)
- Source: [proposal](proposals/prover.md) 4.6
- Rules: R43, R115

Options: (a) nowhere, always derived and reported; (b) on a module's
public functions and procedures, in proven builds; (c) everywhere, in
proven builds. Recommended: (b). The flow of every function is derived
anyway and printed in the coupling report.

#### LN-545: No `global` contract
- Status: decided (owner, 2026-11-26): (a) no `global`; package-level variables are removed
- Source: [proposal](proposals/prover.md) 1.4, 4.6; related LN-016
- Rules: R37, R53

Parameters are read-only and there are no program-wide globals, so a
signature is the whole frame, except for the module-level variables
stage 0 still accepts. Options: (a) no `global`: module-level variables
go; (b) a `-- global` line naming them. Recommended: (a).

#### LN-546: Where predicates go, and their word
- Status: decided (owner, 2026-11-27): (b) `-- invariant` after a declaration and inside a record; not on units
- Source: [proposal](proposals/prover.md) 1.3, 4.7; related LN-017
- Rules: R22, R88

Options: (a) `-- invariant` after a declaration only; (b) also inside a
record in its recipe, for relations between fields; (c) (b) and on
units. The word: `invariant` for values and loops alike, or `always` for
values. Recommended: (b) with `invariant`. A type covers many
predicates already: a set is sorted by construction (R88), a range
bounds, a choice enumerates.

#### LN-547: How checked narrowing is written
- Status: fixed (af42491): `start context_x on narrow(raw to dest) { FITS__NARROWED ... TOO_LOW__NARROWED, TOO_HIGH__NARROWED ... }` becomes the compares and the store it stands for on every engine, the store with no check (`narrow.rs`, L0950 to L0954, notes 5.2a); `INVALID__NARROWED` is LN-800, converting units LN-801, the listing's mark LN-808. Decided by the owner, 2026-11-27: (a) with `to` (K9), range from the destination's declaration
- Source: [proposal](proposals/prover.md) 4.8; related LN-017, LN-018
- Rules: R38, R81, R100, R112

Options: (a) `start context_x on narrow(raw into dest) { FITS__NARROWED
... TOO_LOW__NARROWED, TOO_HIGH__NARROWED ... }`, the target being the
destination's declared range and `-- invariant` (`INVALID__NARROWED`
then too); (b) `on narrow(raw, 0 .. 120)` with the value in a payload;
(c) store the outcome first, then `on`. Recommended: (a): the range is
written once, where the value lives. `into` is a new word; `to` could
serve if LN-010 retires it.

#### LN-548: Which loops need `-- decreases`
- Status: decided (owner, 2026-11-26): (b) `-- decreases` only on loops not bounded by construction
- Source: [proposal](proposals/prover.md) 4.3; related LN-012
- Rules: R77

Options: (a) every loop; (b) only loops not bounded by construction (a
for-each and `if loop_x.restarts() < N` show their bound). Recommended:
(b), with the listing showing every loop's derived bound.

#### LN-549: Loop invariants
- Status: decided (owner, 2026-11-26): (a) loop invariants inferred; written only where the prover asks. Built in part (af42491): the bound of a running sum or counter with a declared range is inferred from its stores and the passes around them, and the listing and `--proven` ask for an invariant where that fails; a written one is a fact where its block starts; proving written ones is LN-807
- Source: [proposal](proposals/prover.md) 4.4
- Rules: R7

Options: (a) inferred, and `-- invariant` written only where the prover
asks, with what it inferred shown; (b) always written; (c) never
written. Recommended: (a). With no `assume`, (c) leaves running sums
unprovable.

#### LN-550: The recursion line
- Status: fixed (b9b48c9): (a) `-- recursion <= N;`, decided by the owner, 2026-11-26; built with recursion (LN-065)
- Source: [proposal](proposals/prover.md) 4.5; related LN-065
- Rules: R5

Options: (a) `-- recursion <= N;` with a `-- decreases` measure; (b)
`-- recursion at most N;`; (c) no line, the measure's range alone.
Recommended: (a): one new word, and the depth the stack report uses is
written where a reader looks.

#### LN-551: Quantifiers in proof lines
- Status: decided (owner, 2026-11-26): (a) `for all k in a .. b: c` in proof lines only
- Source: [proposal](proposals/prover.md) 4.9
- Rules: R69

"Sorted" for an array needs a quantifier. Options: (a) `for all k in a
.. b: c` in proof lines only, limited to the decidable array property
fragment; (b) none. Recommended: (a), late (phase 4).

#### LN-552: What a proven build must prove
- Status: fixed (43de500): a proven build refuses each proof line not proved (L0909, L0916, L0917) beside each unproven check (L0853). Decided by the owner, 2026-11-26: (a)
- Source: [proposal](proposals/prover.md) 4.10, 6; related LN-150
- Rules: R115

Options: (a) every run-time check and every proof line written; writing
a contract is the opt-in; (b) proof levels per module set in the
bakery, as SPARK's stone to platinum. Recommended: (a).

#### LN-553: Order of the prover's work
- Status: decided (owner, 2026-11-26): owner has no preference on order and approved starting all phases
- Source: [proposal](proposals/prover.md) 6; related LN-080, LN-221
- Rules: R115

Options: (a) phase 1, proof lines, contracts at calls, and the checker
for today's proofs; phase 2, relations, narrowing, flow,
`decreases`; phase 3, the decision procedure, contracts, predicates;
phase 4, quantifiers, floats, solver hints; (b) contracts first; (c)
relations first, certificates later. Recommended: (a). Phases 1 to 3:
about 60 to 95 agent hours and 150 to 235 million tokens.

#### LN-600: An `-- ensures` isn't assumed after its call
- Status: fixed (af42491): after `x := f(args)`, each `-- ensures` that compares `f`'s result with an expression of its parameters is a relation of `x` and the arguments (notes 5.2a); `common.parsing`'s `line_length` ensures its result is at most the text's length
- Source: prover phase 1, 2026-11-27; [proposal](proposals/prover.md) 1.2
- Rules: R110, R115; related LN-283

The ranges show a callee's `-- requires` at each call, but don't yet use
its `-- ensures` after the call to narrow the result. It is sound to:
a development build checks the ensures before returning, and a proven
build proves it. SPARK and Frama-C's WP both assume a callee's
postcondition at the call. Proposed: meet the result's interval with
each `-- ensures` that compares the result with an expression of the
arguments.

#### LN-601: A call whose precondition isn't shown, in a development build
- Status: fixed (prover phase 3): a precondition not shown at its call is an error in every build (L0909, from the ranges, notes 5.2a). Decided by the owner, 2026-11-27: avoid run-time checks; build prover phase 2 (relations) so preconditions can be shown, then make an unshown precondition a compile error in every build. After phase 2, 48 calls were left (LN-803); after phase 3 and the guards and contracts it asked for, none in the Advent of Code, the coreutils, and the showcase examples
- Source: prover phase 1, 2026-11-27
- Rules: R100, R115; related LN-206

The ranges show 27 of 75 preconditions at their calls in the Advent of
Code and coreutils programs (`lane ranges`). For the other 48, a
development build keeps the callee's run-time check (L1013) and only a
proven build refuses the call (L0909). Options: (a) as built: R115's
split, the check stays until proved; (b) a warning at the call in a
development build too; (c) an error in every build, so callers add
guards now. SPARK reports an unproved precondition only when proving;
Ada checks it at run time; Eiffel too. Recommended: (a), with (b)
behind a bakery setting if the owner wants the nudge.

#### LN-602: The interim checker's domain is small
- Status: open
- Source: prover phase 1, 2026-11-27; notes 5.2a
- Rules: related LN-321, LN-541

The certificate checker re-verifies 708 of the 2,374 checks the 50
Advent of Code builds leave out. Its intervals are the same everywhere
in a function, from constants, claimed ranges, and arithmetic: no facts
from conditions and guards, no lengths, no restart counters, no record
fields, so it also drops claims whose stores rely on them. Proposed:
facts from the jumps' conditions on straight-line code, then lengths as
values, as the relational domains arrive (phase 2).

#### LN-603: The checker reads the IR in memory
- Status: open
- Source: prover phase 1, 2026-11-27; [proposal](proposals/prover.md) 5.3
- Rules: related LN-541

The certificate names the SHA-256 of the `lane ir` text, but the
checker reads the IR's data structures in memory, shared with the
compiler. An independent checker would read the text, as the proposal
says. Lower priority since the owner chose to qualify the prover
(LN-541): the checker is a development aid.

#### LN-604: A loop's proof lines need a loop of one block
- Status: open; L0955 asks for a measure only on loops of one block (LN-809)
- Source: prover phase 1, 2026-11-27
- Rules: R7, R47; related LN-012, LN-549

`-- decreases` and `-- invariant` stand first in the one block of a
context that restarts (L0910). A loop of several arms (`if ... else
if ... else`) can't carry them, since which pass a measure belongs to
would be unclear. Options: (a) as built; (b) lines after `start
context_x`, before its first arm, holding for the context as a whole.
SPARK and Dafny put the variant and invariant inside the loop body;
Lane's arms re-check on each pass, so (b) is the closer fit.

#### LN-605: Flow after an early exit is coarse
- Status: open
- Source: prover phase 1, 2026-11-27; `flow.rs`
- Rules: related LN-543

`flow.rs` makes everything after a `leave`, `restart`, or `return`
depend on its condition, anywhere later in the routine. That is sound
but wider than SPARK's flow analysis, which uses post-dominators: a
`leave` at the end of a loop then marks every later value as depending
on the loop's exit condition. A written `-- derives` line may have to
list an input the reviewer would not expect. Proposed: control
dependence by post-dominators on the IR, with the certificates' flow.

#### LN-606: `-- decreases` not yet required where loops aren't bounded
- Status: fixed (af42491): a loop of one block that restarts with no bound the ranges find and no measure is a warning in a development build and an error in a proven one (L0955); a measure that is a sum of stepped variables is proved, with its pass bound; the 171 loops of the corpus that need one are LN-804
- Source: prover phase 1, 2026-11-27
- Rules: R77; related LN-012, LN-548

LN-012 and LN-548 decided the line is required on loops not bounded by
construction in proven builds, with a warning in development builds.
Stage 0 reads, checks, and runs the line, but doesn't yet find the loops
that need one, which the pass bounds of 5.2 already compute.

#### LN-607: No module routine writes `-- derives` yet
- Status: open
- Source: prover phase 1, 2026-11-27
- Rules: R43, R115; related LN-544, LN-221

A proven build needs `-- derives` on every public routine of a module
it compiles (L0916), and none of the Advent of Code or coreutils common
modules writes one, so each build that imports one gets L0916 too. They
add to the reasons no build passes yet (LN-221). `lane flow` prints the
lines to write.

#### LN-800: Narrowing into a variable with a predicate
- Status: open
- Source: prover phase 2, 2026-11-27; [proposal](proposals/prover.md) 4.8
- Rules: R81, R100; related LN-546, LN-547

`on narrow(raw to dest)` is built for a destination with a declared
range. A destination with an `-- invariant` line needs a fourth outcome,
`INVALID__NARROWED`, for a value in range that breaks the predicate, and
that waits for predicates to be proved (phase 3). Until then such a
narrowing is refused (L0951). Ada's `Dynamic_Predicate` subtypes give the
same split: a membership test checks the range and the predicate
together.

#### LN-801: Narrowing that converts units
- Status: open
- Source: prover phase 2, 2026-11-27
- Rules: R25, R101; related LN-547

The value and the destination must be whole numbers of one unit (L0953):
the destination's bounds are compared with the value as it is. A
narrowing from `raw__millimetres_i` into `travel__metres_i` would compare
after converting (R25), which needs the conversion's rounding to be part
of the outcome (a value that rounds into range). Proposed: narrow into a
destination of the value's own unit, then store it into the other, as
now, until a program needs more.

#### LN-802: The relational proofs aren't in the certificate
- Status: open
- Source: prover phase 2, 2026-11-27; notes 5.2a
- Rules: R110; related LN-541, LN-602

The relational rules (difference bounds and longer linear relations,
relations from callers, a callee's `-- ensures` after its call,
congruences, the exit condition after a loop, inferred loop invariants,
loop measures) leave out checks in every build, but the certificate
still holds only claims and obligations with the prover's reason as a
comment, and the interim checker re-verifies an obligation only by its
own intervals. Each relational proof is a sum of relations with whole
multipliers, Farkas's form, so it maps onto the certificate's `sum(...)`
step (prover proposal 5.2); the relations themselves need the checker to
rebuild facts from conditions, which is LN-602. Lower priority while the
prover itself is what gets qualified (LN-541).

#### LN-803: Preconditions still not shown after the relations
- Status: fixed (prover phase 3): all 134 calls with a `-- requires` in the Advent of Code, the coreutils, and the showcase examples are shown (101, 26, and 7), by the decision procedure, the relations it brought, and guards and contracts written in the callers; LN-601's error is on
- Source: prover phase 2, 2026-11-27 (LN-601's measurement)
- Rules: R100, R115; related LN-601

LN-601 asked for phase 2 first, then an unshown precondition as a
compile error in every build if few were left. Measured again before
prover phase 3 (`lane ranges` on every file of the Advent of Code, its
`common` modules, the coreutils and their `common` modules, and the
showcase examples): 109 calls pass a function with a `-- requires`
(the coreutils' `common` modules write some now), 38 shown and 71 not:
54 of 90 in the Advent of Code and the examples, 17 of 19 in the
coreutils. A development build keeps R115's split (the callee checks it
when it runs; a proven build refuses the call, L0909).

The 71, sorted by what each needs:

| Needs | Advent of Code and examples | coreutils | Total |
|---|---:|---:|---:|
| a guard or contract written in the caller | 7 | 7 | 14 |
| a relation the phase 2 rules don't make | 31 | 6 | 37 |
| the decision procedure | 13 | 4 | 17 |
| a quantifier (phase 4) | 3 | 0 | 3 |

- **A guard or contract in the caller (14).** Nothing in the caller
  implies the line: the key's size passed to the MD5 helpers with no
  `-- requires` on the function that passes it (2015 day 4; 2016 days 5
  and 14), `md5_digest`'s words with no length line, a reversal's `x <=
  y` read from the input (2016 day 21), a block whose length depends on
  the digest's kind (`compressed`, 5), a group cut short whose size
  needs a loop invariant (`encodings`), and a digest's size against its
  kind (`sums`).
- **A relation the rules don't make (37).** The facts are there but
  the rules don't read them: `.size()` of a parameter of a named text
  type (`password.size() > 0` under the same `-- requires`, 2016 day 21,
  13), the used size of a literal (`"abcde"`, 5) or of a local holding
  one, characters compared with literals (`"i" >= "a"`, 3), a module's
  constant the caller doesn't import (`KEYED_LIMIT`, 5), a record's
  field under a guard or the same `-- requires` (`Ring.held < CAPACITY`,
  4), an array parameter's length fixed by a `-- requires` with `and`
  (`block.length == 64`, 5), and the length of a function's array
  result (1).
- **The decision procedure (17).** The facts are there, but showing the
  line needs a call, a product, or a flag treated as a value equal to
  itself wherever it appears with equal arguments, or a callee's
  `-- ensures` read where its call is a condition: the same
  `key.size() + decimal_digits(n) <= LIMIT` as the caller's own line
  (2), `width * height <= CAPACITY` under the same line or a guard (2),
  `characters.length <= characters_per_group(kind)` with `FULL :=
  characters_per_group(kind)` (4), a flag `not Route.last` tested before
  the call (1), and calls under a flag function whose body implies the
  line (`is_digit`, `passcode`, `row`, `running`, 8).
- **A quantifier (3).** Every character of a text is a letter or a hex
  digit (2015 day 11, 2016 day 14): "for all k" (LN-551).

What closed them (prover phase 3):
- **The decision procedure (`decide.rs`, `ranges/solve.rs`)** took the
  17 of its own and most of the 37 missing relations at once: a call, a
  field, a product, or a `.size()` is an atom equal to itself; a flag
  function's `-- ensures` is read where its call is a condition; a
  choice's `on` branch fixes it; a local given a value (`FULL :=
  groups(kind)`) equals it; and a literal's used size is its length.
  Two rules came to the relations: an imported function's contracts
  carry its module's constants as numbers, and its calls the callee's
  declared range (`fold_signatures`); and a function's array result has
  its length (`result_dims`).
- **Contracts written** (the 14, and 8 calls the procedure needed a line
  for): `-- ensures` on the flag functions that guard calls (`is_digit`,
  `passcode`, `row`, `running`, `wide_kind`), on `block_size`,
  `characters_per_group`, and `hex_length`; `-- requires` on the key's
  size where the MD5 helpers are called (2015 day 4; 2016 days 5 and
  14, with the key limited to 42 characters, 55 less the 13 digits a
  number may have), on `md5_digest`, and on `compressed` (its block is
  its kind's size).
- **Guards and validation written** (the 3 quantifiers and 5 others):
  2015 day 11 checks its input is lowercase letters, and converts only
  letters; 2016 day 14 skips a run of a character that isn't a hex
  digit; 2016 day 21 returns at a reversal with `x > y` and at a
  password of size 0; `encodings` tests a short group's size; and
  `sums` takes a digest's size from its kind, but BLAKE2b's. Six of
  these never fire, and say so: a quantifier would show them dead
  (LN-864).

Before and after, `lane ranges` (every file): the Advent of Code 32 of
83 calls shown, then 101 of 101; the coreutils 2 of 19, then 26 of 26;
the examples 4 of 7, then 7 of 7. `lane check --proven`: L0909 47 in
the Advent of Code's 50 `solve`s and 99 in the 35 coreutils tools,
then none.

#### LN-804: Loops with no bound and no measure
- Status: open
- Source: prover phase 2, 2026-11-27 (L0955)
- Rules: R77; related LN-012, LN-548, LN-606

A development build now warns of each loop of one block that restarts
with no bound the ranges find and no `-- decreases` line (L0955), and a
proven build refuses it. The Advent of Code, its common modules, the
coreutils and the showcase examples have 171 such loops: reading until
the input ends, searches until a queue empties, digit loops (`n := n /
10`), Euclid's algorithm. Each needs its measure written, or its loop
bounded (a for-each, `restarts() < N`, a counter). Proposed: write them
program by program, as LN-607 does for `-- derives`.

#### LN-805: The relational search is bounded, not closed
- Status: open
- Source: prover phase 2, 2026-11-27; notes 5.2a
- Rules: R110

The relations are used by a search that eliminates one term at a time,
up to 4 deep and 600 steps per goal. Difference-bound matrices and Miné's
octagons close their relations instead (Floyd-Warshall, cubic in the
number of values), which finds every chain of differences; Astrée keeps
the cost down by packing variables. The search also follows relations
of three terms (`start + length <= input.length`), which octagons can't
hold. Relations are kept along a path only: where two paths meet (after
a context), a relation one of them made is dropped, with no join, so
`if a < b { m := a } else { m := b }` doesn't give `m <= b`. Proposed:
a join of relations at the end of a context, when a program needs it.

#### LN-806: Results relate to arguments only through written `-- ensures`
- Status: open
- Source: prover phase 2, 2026-11-27
- Rules: R37; related LN-600, LN-803

A caller learns how a result relates to the arguments only from the
callee's `-- ensures` (LN-600), as with SPARK and Frama-C's WP. Frama-C's
EVA instead analyses each call with the caller's values, with no
contract. The relations a function's body shows at every `return`
(`line_length <= text.length`) could be inferred as a summary for
callers in the same program, as the relations from callers are inferred
for its parameters. Proposed: keep writing `-- ensures` (it documents
the function, and crosses modules), and infer summaries only if writing
them proves a burden.

#### LN-807: Written loop invariants are assumed, not yet proved
- Status: fixed in part (prover phase 3): a loop of one block entered by one arm (or a plain block) has each written invariant proved where the block first starts and after each `restart`, by the ranges or the decision procedure (notes 5.2a); a proven build no longer refuses one so proved. Loops of several blocks, and invariants that need values from before a pass the stores don't carry, are LN-865
- Source: prover phase 2, 2026-11-27
- Rules: R110, R115; related LN-549, LN-552

A loop's `-- invariant` is a fact where its block starts: a development
build checks it there (L1023), so the ranges may use it. A proven build
still refuses it (L0917): proving it is kept at every `restart` needs
the values before and after a pass (verification conditions, phase 3).
Running sums and counters need no written invariant: their bound is
inferred (LN-549), and the listing asks for one only where inference
fails.

#### LN-808: The listing doesn't mark a narrowing as validation
- Status: open
- Source: prover phase 2, 2026-11-27; [proposal](proposals/prover.md) 4.8
- Rules: R100; related LN-018

A narrowing becomes two compares and a store before the checks are
decided, so `lane build --listing` shows ordinary branches where the
proposal wants "validation of a value from outside" marked, for the
reports R100 asks for. Proposed: keep the narrowing's span on the
compares and name it in the listing.

#### LN-809: A loop of several blocks can't carry a measure
- Status: open
- Source: prover phase 2, 2026-11-27
- Rules: R77; related LN-604, LN-804

`-- decreases` goes in a loop of one block (L0910, LN-604), so a context
`on` a value that restarts, or one of several arms, can't take one, and
L0955 doesn't ask for it there. The coreutils' read loops (`on
read_chunk(...) { DATA__READ_RESULT { ... restart } ... }`) are of this
kind. LN-604's option (b), lines before the first arm for the context
as a whole, would let them carry one.

#### LN-860: The decision procedure is complete over the rationals only
- Status: open
- Source: prover phase 3, 2026-11-27; `decide.rs`
- Rules: R110; related LN-540

Fourier–Motzkin elimination with integer tightening refutes every set of
linear constraints with no rational solution, and some with a rational
but no whole one (`2x = 1`). The Omega test (Pugh) is exact for whole
numbers by adding the dark shadow and splinters; Z3 uses a simplex with
branch-and-bound and cuts. Where only those would refute a branch, the
procedure answers "not shown", never a wrong "shown". Numbers stay
below 2^96 (a combination past that is left out), where the proposal
planned big whole numbers. Proposed: the dark shadow and splinters when
a program needs them; big numbers if a contract's constants grow.

#### LN-861: Arrays after a store aren't read over the write
- Status: open
- Source: prover phase 3, 2026-11-27; `decide.rs`, `ranges/solve.rs`
- Rules: related LN-540, LN-551

`decide::read_over_write` gives an element after a store its clauses
(the stored value at that position, the old one elsewhere), but the
ranges end every fact about an array at a store into it, so the
procedure never sees a store to reason across. No precondition in the
corpus needed it. Proposed: keep the store as a fact (the array, the
position, the value) until the array is stored again, when a program
needs it.

#### LN-862: An imported function's `-- ensures` reaches only the functions imported
- Status: open
- Source: prover phase 3, 2026-11-27; `ranges.rs` (`fold_signatures`)
- Rules: R43; related LN-600, LN-806

A callee's line may call a function of its module that the caller
doesn't import (`decimal_digits` in `digest_word`'s `-- requires`). Its
declared range now goes with the call (a range check that can't fail),
but its `-- ensures` lines don't: only the functions a program imports
bring theirs. Proposed: carry the `-- ensures` of the functions an
imported contract calls along with it, as the ranges are.

#### LN-863: The checker takes a decided line's hypotheses as given
- Status: open
- Source: prover phase 3, 2026-11-27; `proofcheck.rs`
- Rules: related LN-541, LN-602, LN-802

A `decided` entry of the certificate holds the hypotheses the procedure
used, as clauses, with where each comes from, and its proof; the
checker replays the proof in its own arithmetic and checks each split
covers its clause, but doesn't rebuild the hypotheses from the IR (the
conditions, stores, and contracts on the path), nor check that the
denied goal is the line's denial. So a replay shows the arithmetic
right, not that the facts are the program's: LN-541's option (b), as an
interim aid. Proposed: with LN-602, rebuild the facts from the IR.

#### LN-864: Guards that never fire, written so the prover can show a call
- Status: open
- Source: prover phase 3, 2026-11-27 (LN-803)
- Rules: R100; related LN-551, LN-601

Six guards written for LN-803 never fire: 2016 day 14 skips a run of a
character that isn't a hex digit, though a hash holds only hex digits;
2016 day 21 returns at a reversal with `x > y`, though every step fits
the password, and at a password of size 0 (three places), though a step
moves letters and drops none; `encodings` tests that a short group is
shorter than a full one, which it always is. Each says so in a comment.
R100 calls a check that can't fire dead code; these are dead only by
facts about every element of a text ("all hex digits", "a step fits"),
which need quantifiers (LN-551, phase 4) or record predicates (LN-546).
Proposed: remove each when the prover can show what it guards.

#### LN-865: Loop invariants need a loop of one block, and values stores keep
- Status: open
- Source: prover phase 3, 2026-11-27 (LN-807)
- Rules: R110, R115; related LN-604, LN-809

A written loop invariant is proved where the loop's one block first
starts and after each `restart`. A loop of several arms, a for-each, or
an `on` that restarts isn't proved yet (LN-604, LN-809). Across a store,
the facts about the variable stored end, except across `x := x + e` (`e`
linear, not reading `x`), whose relations are carried with the old `x`
written as the new one less `e` (`Bound::Moved`, read by the procedure
only). Verification conditions over the IR with each store's old value
named (SPARK's `'Loop_Entry` and Why3's labels) would carry the rest.

#### LN-866: Tests of the run-time precondition check need the error turned off
- Status: open
- Source: prover phase 3, 2026-11-27 (LN-601)
- Rules: R110; related LN-542

A development build still checks each `-- requires` when its callee runs
(L1013, R110: a proof changes no code), but L0909 now refuses any call
whose precondition isn't shown, so no program can reach that check
unless a proof is wrong. The tests that make it fire (a module's error,
a record's contract, a bitpack frame of the wrong length) turn L0909 off
on their thread (`ranges::allow_unshown_here`, test builds only).
Options: (a) as built; (b) drop the run-time check once the prover is
qualified (LN-541), as SPARK drops checks it proves; (c) keep it and
audit it as `--audit-checks` does the others.

#### LN-867: A bitpack frame's length is a precondition every caller must show
- Status: open
- Source: prover phase 3, 2026-11-27 (LN-601)
- Rules: R38; related LN-207, LN-601

`decoded(frame, codec)` requires a frame of exactly the codec's bytes; a
frame of another length used to stop at the call (L1013), and is now
refused when compiling where the frame's length isn't shown (L0909). A
frame read from outside the program needs its length checked first, as
validation (R100). Options: (a) as built; (b) an outcome for a frame of
the wrong length, as checked narrowing has (LN-547).

#### LN-582: The operators-per-expression limit is a bakery setting
- Status: fixed (c5ed8b8): `limits { operators: 20_000, }`, from 1 to 100,000 (L0121, LN-525)
- Source: batch 1 (L0121), owner 2026-11-26
- Rules: R5; related LN-474, LN-525

L0121 caps one expression at 10,000 operators, a backstop for the
compiler's own stack. Like the nesting limit, it is a default that the
bakery's `limits` block may override (`operators: 20000,`), for
generated code.

#### LN-583: Quantum computing as a future package
- Status: deferred (owner, 2026-11-26)
- Source: owner, 2026-11-26

A quantum package (gates, a device connection, measurement giving flags,
many shots) driven from classical Lane, as Q#, Qiskit and OpenQASM do.
The one language change it needs is a move-only kind of value that is
never copied and is used up exactly once (qubits cannot be cloned), as
in Silq. Lane's static sizes and bounded loops already fit fixed
circuits. The prover would cover only the classical parts; claims about
probabilities are out of its scope. Gates run backwards would want an
inverse form (Q#'s `Adjoint`).

#### LN-620: binary32 has no spelling
- Status: fixed (7f12041), decided 2026-11-28, option (a): `unit volts float 32;` makes every float in volts binary32 and names stay `_f`; each operation rounds once at binary32 (Rust's `f32` on the VM, SSE single-precision instructions natively); a literal and `to_float(n)` round once, straight to the width they meet or are stored at; the widths never meet in one operation (L0899); stored as binary64 a binary32 value widens exactly, but not straight from arithmetic (L0899); stored as binary32 a binary64 value names `.round_nearest_even()` (L0898); a conversion changes width first and applies the factor at the new width; overflow at binary32's limits is L1009 and `square_root` works at 32 bits. Open: no dimensionless binary32 float (LN-987); binary32 takes 4 bytes in memory natively since LN-988 (7cf72f3)
- Source: float profile build (track B), 2026-11-27; related LN-025
- Rules: R59, R70

The float profile has binary64 and binary32 (LN-025), but a number's
name ends in one representation letter (R70), and `_f` is the only one
for floats, so a name can't say which format it holds. Stage 0 builds
binary64 only. Example: a Cortex-M4 has a single-precision unit only, so
`voltage__volts_f` there would want binary32. Options: (a) declare the
width once per unit in a recipe (`unit volts float 32;`), names staying
`_f`, as Ada declares precision on a type (`type Volts is digits 6`) and
MISRA C names it in a typedef (`float32_t`); (b) a second letter, `_s`
for single; (c) a width after the letter (`_f32`, as Rust's `f32`),
which breaks the one-letter rule. Recommended: (a): one place to change
when moving to another core, and the name stays readable.

#### LN-621: Float literals have no exponent
- Status: fixed (939d0e7), decided 2026-11-28, option (a): `6.022e+23f` and `1.0e-300f` name the binary64 value nearest their exact decimal, one rounding; a missing sign (`1.0e300f`) is L0106, whose help shows both signs; an exponent on anything but a float is L0106; the decimal part groups as R105 says
- Source: float profile build (track B), 2026-11-27; related R60, R105
- Rules: R60, R105

`1.0e300f` can't be written, so 10^300 takes 301 digits and the
smallest subnormal over 1000. Options: (a) an exponent after the
fraction, `6.022e23f` (C, Rust, Fortran's `6.022e23`, Ada's
`6.022E+23`), the digits grouped as R105 says; (b) none: such constants
are computed by arithmetic from shorter ones. Recommended: (a), with the
exponent's sign always written (`1.0e+300f`) so a lost `-` shows.

#### LN-622: Converting a float between units
- Status: fixed by LN-900: option (a), implicit, rounded to nearest even, listed by `lane units`
- Source: float profile build (track B), 2026-11-27; related R25
- Rules: R25, R59

A whole number stored at another scale of its unit converts exactly or
names its rounding (R25). A float conversion always rounds, once, to
nearest even, so stage 0 refuses it (L0882): `f__feet_f :=
d__metres_f;` is an error. Options: (a) implicit, rounded to nearest
even (the one float rounding), listed by `lane units`; (b) written,
`d__metres_f.converted()`, so each rounding shows; (c) keep refusing.
Ada converts only through written functions; Rust and C have no units;
Fortran's units libraries multiply implicitly. Recommended: (a), since
there is only one way it can round, and `lane units` already lists every
conversion for review.

#### LN-623: Floats have no range, and their checks aren't proved
- Status: open
- Source: float profile build (track B), 2026-11-27; related LN-025, LN-553
- Rules: R22, R115, R116

A float takes no `range` (L0721), so the ranges prove nothing about it,
and every float division keeps its zero check and every operation its
overflow check, on every engine (`native/codegen/floats.rs` never leaves
one out). LN-025 asks for them to be proved absent as whole numbers'
are. Wanted: a range on a float (`range -1000.0f to 1000.0f`), interval
arithmetic with outward rounding in the ranges (as SPARK's float proofs
and Frama-C's do), and the prover's float phase (LN-553 phase 4).

#### LN-624: A float literal that isn't exact in binary
- Status: fixed (dc3807e), decided 2026-11-28, option (c): `lane floats <file>` lists each float literal of the file that isn't exact in binary, in source order, with its width and the float it names, its exact decimal (`0.1f` (binary64) names 0.1000000000000000055511151231257827021181583404541015625), then how many round; nothing is refused; a separate command beside `lane units`, since a literal's rounding isn't a unit's
- Source: float profile build (track B), 2026-11-27; related R25, R60
- Rules: R25, R60

`0.1f` is accepted and names 0.1000000000000000055511151231257827...,
the nearest binary64 value, as in C, Rust, Ada and Fortran. R25 makes
every other rounding visible. Options: (a) accept it, as now; (b) a
warning on a literal that isn't exact, silenced by writing its exact
decimal; (c) `lane units`-style listing of each rounded literal for
review. Recommended: (c): nothing is refused, and a reviewer sees each.

#### LN-625: The float profile's opt-in waits for the bakery
- Status: open (waits for LN-249)
- Source: float profile build (track B), 2026-11-27; related LN-025, LN-249
- Rules: R48, R59

LN-025 makes floats an opt-in profile, switched on in the bakery. The
bakery's syntax is being redesigned (LN-249, proposal bakery.md), so
stage 0 has no switch and floats are always on. Proposed: one line in
the redesigned bakery's program or package block (`profiles: floats,`),
and L-coded errors for `_f` names in a program without it, as SPARK's
`pragma Profile` and MISRA's deviation records switch rules per unit.

#### LN-626: How a float shows with no format
- Status: duplicate of LN-960 (the question, asked again once formats were built)
- Source: float profile build (track B), 2026-11-27; related LN-196, LN-237, LN-253
- Rules: R25, R59

Holes show a value with no format only where its plain form can't
mislead (LN-253); formats come from the bakery (LN-237), not built.
Stage 0 shows a float as (a) its exact decimal: `0.5`, `3.0`, and for
`0.1f`, `0.1000000000000000055511151231257827021181583404541015625`, up
to 1077 characters; nothing is rounded, so R25 needs no method. Other
options: (b) the shortest decimal that reads back as the same float,
`0.1` (Rust, Python, Java); (c) six places, `0.100000` (C's `%f`); (d)
no default, L0860 as for `_q`. Ada's `Float'Image` gives
` 1.00000E-01`, Fortran's list-directed output is the compiler's choice.
Recommended: (a), as built: exact, the same on every engine, and short
for the values a program usually shows (halves, quarters, whole
numbers); rounded forms with `places N` and a rounding method when
formats exist.

#### LN-627: No float library
- Status: open in part: `square_root` is built (LN-906); `absolute_value` of a float and the turns library are not
- Source: float profile build (track B), 2026-11-27; related LN-025, R18
- Rules: R16, R59

Stage 0 has `to_float` and the five rounding methods only: no absolute
value, square root, or minimum and maximum of floats (those compare,
L0881), and no trigonometry in turns (R18). Square root of a negative is
the one other way to NaN, so it is checked (or proved) as division by
zero is. Wanted: `absolute_value` on floats, `square_root` (SSE2's
`sqrtsd`, correctly rounded, so every engine agrees), and the turns
library of 5.7, whose results are not correctly rounded in any
language's library, so Lane would ship its own, with a documented error
bound (as CORE-MATH and CRlibm do).

#### LN-758: Checker passes recurse once per operator in a chain
- Status: fixed (6aec0c6, f62c1f9): every pass reads a chain of one operator in a loop, and the compiler's stack is 64 MiB (release) and 256 MiB (debug)
- Source: LN-754 fix review, 2026-11-27
- Rules: R5; related LN-474, LN-582, LN-754, LN-835

Stage 0 holds a chain (`a + b + ...`) as a tree leaning left, and the
checker, the unit checker, and some thirty other passes recursed once per
operator, so a 100,000-term chain needed about 250 MiB of stack in release
and 1.3 GiB in debug (LN-754 reserved 1 GiB and 4 GiB; a 4 GiB stack may
fail to start on a small Linux machine). The parser already read a chain in
a loop.

Now `Expr::chain`, `operands` and `chain_mut` (`ast.rs`) give a pass a
chain's left operand and its operators from the bottom up, and each pass
that recursed down the left side reads a chain that way: the checker
(array operations too), the unit checker, the typer and its numbering, the
range prover (`eval` goes up from the highest operator it already worked
out, so its memo still holds) and its congruences, the dimension, size,
literal, scalar, definite-assignment, flow and array-lowering passes, the
IR, native code (compiling an operator on the value of the one below it),
and the text of an expression in a message. The tree walker (`walk.rs`)
takes a chain apart and puts it back from the left end, each operator
keeping its allocation; `Expr`'s `Clone` and `Drop` are loops too. Each
pass visits the same operators in the same order as before, so the
diagnostics, the IR, and the native code are unchanged (a program with
100,000 or 20,000 operators of each kind builds to the same bytes as
before). A 100,000-term chain needs under 256 KiB in both builds, run or
built; `tests_limits.rs` checks 9,000 operators of each chaining kind on
4 MiB, where the old recursion overflowed.

Not changed: the taster's decision shapes (`ir/probes.rs`) and the fuzzer
build trees from a chain and still recurse. What the stack must hold now
is nesting, not chains: LN-835.

#### LN-890: Compiling Lane to FPGA logic (high-level synthesis)
- Status: fixed (2514524): `lane fpga <file> --top <function>` writes Verilog-2005 from the IR for a pure function: exact widths from ranges, whole numbers, fixed point, flags, bit patterns and choices; combinational logic for a function with no loop, a state machine with a start/done handshake for loops, register files for arrays, and a `fault__flag` output for each check the IR keeps; floats and other unsupported constructs refused (L1200 to L1205); verified against the VM on the Yosys netlist (design notes 13.12); still open: unrolling, block RAM, tasks and channels (LN-1805) and the owner's choices LN-1800 to LN-1804; earlier: decided (owner, 2026-11-28): target FPGA by direct synthesis (not HLS-ready C); floats banned on the FPGA target at first; fixed point first; attempt when weekly tokens are left over
- Source: owner, 2026-11-27
- Rules: R5, R98; related LN-108, LN-072, LN-583

Lane's rules are close to what high-level synthesis needs: static memory,
fixed array sizes, bounded loops and recursion, no pointers, and ranges
that give every value an exact bit width (`range 0 .. 120` is 7 bits).
Tasks map to parallel hardware processes and channels to FIFOs. Floats
are costly in logic; fixed point (`_q`, LN-108) suits it. Compare Vitis
HLS and Intel HLS (C/C++ subsets), Clash (Haskell), Chisel (Scala),
Bluespec, and VHDL's Ada heritage. Cheapest first step: emit HLS-ready C
from the IR; a direct VHDL/Verilog back end is much larger. Hardware
certification is DO-254 (airborne) and ISO 26262 part 5; HLS tools are
rarely qualified, so output would need verification as hardware.

#### LN-910: Reference card, section 9, bit numbering
- Status: fixed (de6dfaf): section 9 pairs each byte order with its bit numbering and warns of a mixed pair (L0321); earlier: fixed (3c0761d): a mixed byte order and bit numbering warns (L0321), and `lane explain L0321` gives both conventions and a DBC Motorola start bit's position
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

The card lists `ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING` and `ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING` but never says what `bits[first + k for n]` counts for each, or which one a big-endian frame needs. The wrong pairing gives wrong values with no error (see above).

Card: section 9 should say CAN pairs `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT` (Intel, DBC `@1`) and `MOST_SIGNIFICANT_FIRST` with `ZERO_IS_MOST_SIGNIFICANT` (Motorola, DBC `@0`, positions from byte 0's top bit).

#### LN-911: Reference card, section 9, unused bits
- Status: fixed (de6dfaf): section 9 says every bit not in a field needs `unused := bits[...]` (L0891); earlier: annotated: the compiler is right (every bit is a field's or `unused`, LN-278); only the card is wrong
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

"every other bit is `unused`" is wrong for the compiler, which requires `unused := bits[...]` (L0891). The card's own example has that line, so the two statements disagree.

Card: section 9 should say every bit not in a field needs its own `unused := bits[...]` line (L0891).

#### LN-912: Reference card, section 9, signed fields
- Status: fixed (de6dfaf): section 9 shows `TWOS_COMPLEMENT__SIGNEDNESS`; earlier: annotated: the compiler is right; the card is silent
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

Nothing about signedness. The compiler needs `TWOS_COMPLEMENT__SIGNEDNESS` (L0892).

Card: section 9 should say a field whose range has negative values writes `TWOS_COMPLEMENT__SIGNEDNESS` after its place (L0892).

#### LN-913: Reference card, section 9, offsets
- Status: fixed (de6dfaf): section 9 shows `offset N`; earlier: annotated: the compiler is right (the value is the raw bits plus the offset, after two's complement); the card is silent
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

Nothing about an offset in a bit run. `offset 40` means raw + 40 and is accepted, but the card does not say so.

Card: section 9 should say `bits[...] offset N` decodes the raw value plus N and encodes the value minus N.

#### LN-914: Reference card, section 9, choice fields
- Status: fixed (de6dfaf): section 9 shows a choice field's encoding at the frame's name; earlier: annotated: the compiler is right; the card gives no syntax
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

"A choice field needs the choice's own encoding at the same boundary" gives no syntax. The name must match the frame's encoding (L0893).

Card: section 9 should show a choice field's encoding at the same boundary, `encoding engine_can of Gear_State { PARK__GEAR_STATE := 0, ... }` (L0893).

#### LN-915: Reference card, section 9 and section 4, a raw value that decodes to no member
- Status: fixed (de6dfaf): section 9 shows a nullable field with `null := 3,`; earlier: annotated: the compiler is right; the card is silent
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

Not covered at all. The answer (a nullable field, `_n`, and `null := 3,` in the choice's encoding) comes from the error L0892, not the card.

Card: section 9 should say a raw value that is no member needs a nullable field (`gear__gear_state_n`) and `null := 3,` in the choice's encoding (L0892).

#### LN-916: Reference card, section 4, `to_count`
- Status: fixed (f40b7f2): the checker typed each built-in's result but applied the engines' argument rule (`types::builtin`) to only a few; it now applies it to every built-in, so `to_bits8(b__byte)` is L0835 when checking; on the card too (de6dfaf): section 4 says `to_count` takes a byte, and not `to_bits8(byte)`
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

The card says `to_count(b)` converts a bit pattern. It does not say that `to_count(byte)` works, and `to_bits8` is not named anywhere. The composition `to_count(to_bits8(byte))` passes the checker and fails at run time (L1010), so the checker's static typing does not catch it.

Card: section 4 should say `to_count(b)` gives a byte's value and `to_bits8(to_count(b))` its bits.

#### LN-917: Reference card, section 8, printing
- Status: fixed (b044db8): a byte still has no form in a hole (raw data, L0860), and its help now says `write_output(b)` writes the byte itself and `to_count(b)` gives its value, which a base-16 format shows (LN-962); on the card too (de6dfaf): section 8 shows a byte through `to_count` and a base-16 format
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

"bytes have no plain form yet (L0860)" and nothing else. A hex dump of a frame needs a helper: `to_count(b)`, a division, a `rem`, and a character table. The card does not show a pattern for it.

Card: section 8 should show a byte shown in hex: `to_count(b)` into a whole number, then a hole with a base-16 format.

#### LN-918: Reference card, section 4 and section 2, rational unit factors
- Status: fixed (de6dfaf): section 1 shows a fractional factor, `equals 1/100 * metres`; earlier: annotated: the compiler is right; the card shows only a whole factor
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

The card gives only `unit kilometres equals 1000 * metres;`. I wanted `unit quarter_revolutions_per_minute equals 1/4 * revolutions_per_minute;`, which the compiler accepted. The fractional form is not on the card.

Card: section 4 should show a fractional factor, `unit feet equals 381/1250 * metres;`, and say the factor is a number times the unit (LN-905).

#### LN-919: Reference card, section 3, byte literals
- Status: fixed (b044db8): a byte's literal is a bit-pattern literal of at most 8 bits, as a constant's value (R108); a whole-number literal where a byte is held (L0835) now names the hex form; on the card too (de6dfaf): section 2 says a byte's literal is hex
- Source: Haiku showcase writer (CAN decoding), 2026-11-27; projects/examples/can-decoding/WRITING-LOG.md
- Rules: related LN-480

Card section 2 says numbers other than constants' values are errors
(L0851). Hex byte values in a constant array worked, but the card does
not say so.

Card: section 3 should say a byte is written in hex as a constant's value (`constant DASH__BYTE := 0x2D;`) or a constant array's item, never in decimal.

#### LN-960: What a float hole with no format shows
- Status: fixed (9369d09), option (c), decided 2026-11-28: a float in a hole, or written whole by `write_output`, names a format, or it is L0860, as an `_r` number is; the help and `lane explain L0860` show `format two_places` (`places: 2`, `rounding: nearest_even`), and a format with no `places` shows every digit. A fixed-point value (`_q`) keeps its plain form, its exact decimal at its delta, which has only the places the delta needs (it takes no format yet, LN-931)
- Source: named formats build (LN-660), 2026-11-28; LN-903; supersedes LN-626
- Rules: R25, R59; related LN-253, LN-484

Today `{x__metres_f}` shows the float's exact binary64 value, every digit:
`0.1f` shows as `0.1000000000000000055511151231257827021181583404541015625`.
That is exact and the same on every engine, but unfriendly, and it is
the one plain default that is longer than the value a person wrote. Now
that a format can say `places: 2` and `rounding: nearest_even`, the plain
form need not carry precision. Options:
(a) keep the exact value;
(b) the shortest decimal text that reads back as the same float (`0.1`,
`2.675`, `1e300` written out as `1` and 300 zeros, `0.30000000000000004` for
`0.1f + 0.2f`), as Rust's `{}`, Python's `repr`, Java's
`Double.toString` and JavaScript do, with Ryu or Grisu. It is a function
of the binary64 value alone, so every engine gives the same text, and it
can be worked out with integers in the runtime as the exact value is;
(c) no plain form: a float needs a format, as `_q` does (L0860).
Recommended: (b). It is what a reader expects, it loses nothing (the
text reads back exactly), and a format is there when the digits matter.
It changes the output of every program that shows a float in a plain
hole: the stage 0 tests of floats (`tests_floats.rs`) and the float
examples of the card. The showcase programs now use formats, so their
output stays.

#### LN-961: The separator a grouped number uses
- Status: fixed (3fa59ed), option (b), decided 2026-11-28: `separator` is `"_"` (the default), `","`, `"'"`, or `" "`, with `grouped: true`; `"."` (the decimal point), any other character, a separator without `grouped`, and one other than `_` outside base 10 are L0884; other than `_`, the places aren't grouped, as Python, Java and C write them; no locale is read (design notes 13.2)
- Source: named formats build (LN-660), 2026-11-28
- Rules: R105; related LN-236

`grouped: true` writes R105's `_`: `1_234_567.89`, and a number of four or
fewer digits has none (`1234`). The text then reads back as a Lane
literal and doesn't depend on a locale. Options: (a) `_` only, as
built; (b) a `separator` key (`separator: ","`), still with no locale,
for reports read by people; (c) `,` by default. C's `%'d` and Java's
`DecimalFormat` follow the locale; Python's `{:,}` and `{:_}` name the
separator in the format; Rust has none. Recommended: (a) now, (b) when a
program needs commas: a locale is a hidden global (proposal 2.1).

#### LN-962: Formats don't show flags, choices, bit patterns, bytes, or fractions yet
- Status: open
- Source: named formats build (LN-660), 2026-11-28; LN-917
- Rules: R63, R80; related LN-253, LN-108

A format shows a whole number, a float, a character, or text; any other
kind is L0341, and with no format L0860. A bit pattern needs only what
exists (`base: 16`, `digits: 8`); a byte the same, once it is a number
to show (today `to_count(b)` first, then a hex format, which is the
pattern LN-917 asks the card to show). A flag and a choice need words of
their own (`true: "on"`, or a member's label), which is a design of its
own. Fixed point (`_q`) takes the converted path of `formats::raw_ratio`
when LN-108 is built, with `places` and `rounding` as for a converted
whole number.

#### LN-963: A format can't convert a float to another unit
- Status: open
- Source: named formats build (LN-660), 2026-11-28
- Rules: R25, R59; related LN-622, L0882

`unit: feet` converts a whole number exactly before it is shown; a float
with such a format is L0343, as a float stored in another unit is L0882,
until float conversions are decided (LN-622). A float would always round
at the conversion, then again at `places`.

#### LN-964: A converted hole with no range is counted at 39 digits
- Status: open
- Source: named formats build (LN-660), 2026-11-28
- Rules: R21, R109

A literal with holes used as a value has its longest length worked out
when compiling (LN-253). A whole number shown in another unit counts its
range converted (cents up to 100_000_000 are at most `1_000_000.00` in
dollars). With no range, or a factor the recipes don't give yet, it
counts a 128-bit quotient, 39 digits, so storing it needs a long text.

#### LN-965: A format can't show a unit's label
- Status: open
- Source: named formats build (LN-660), 2026-11-28
- Rules: R96; related LN-236, LN-067

The bakery's first format keys had `labelled` (the unit's label after
the number, `837 ft`), `signed`, and `align: zeros`. Recipes have no
labels for units yet, so `labelled` had nothing to show and is gone;
`sign: always` and `digits` replace the other two. A label belongs to
the unit in its recipe (`label "ft"`, proposal 2.4), and could come back
as a key when units have labels.

#### LN-966: A value that rounds to zero shows no minus sign
- Status: fixed: decided 2026-11-28, option (a), `0.00`, which is what stage 0 builds
- Source: named formats build (LN-660), 2026-11-28
- Rules: R25

`-0.001` at 2 places shows as (a) `0.00`, as built, and `-0.0` as `0.0`;
or (b) `-0.00`, as C's `printf`, Python, Rust, and Java do, keeping the
sign of the value before rounding. Recommended: (a): the text shows the
rounded number, and a reader takes `-0.00` for a different number from
`0.00`; `toward_negative` still shows `-0.01`.

#### LN-967: A width known only when the program runs can't be written
- Status: open
- Source: named formats build (LN-660), 2026-11-28; proposal 2.4, 2.8
- Rules: R43, R53; related LN-237

`wc` lines its columns up to the widest count, known only when it runs;
the proposal let a hole's `width` be a name for it. A bakery format's
`width` is a number, and a hole adds nothing to its format, so such a
column is padded by hand. Options: (a) a hole may add a width from a
name, `{n:column(width__count_i)}`; (b) a library routine that pads
text; (c) leave it to the program. Python's `{n:>{w}}` and C's `%*d` take
the width as an argument; Rust's `{n:>w$}` names it.

#### LN-940: `write_output` of a flag or a wide bit pattern passed check
- Status: fixed (feb6654)
- Source: checking LN-916 against the compiler, 2026-11-28
- Rules: R100; related LN-916, LN-380

`write_output(f__flag)` and `write_output(m__bits16)` passed `lane check`
and stopped at run time with L1010: a write takes bytes (`byte` or
`bits8`), text, a character, or a number. The checker now reports a flag
or a bit pattern wider than 8 bits given to `write_output` or
`write_error` (L0834), as it does other built-ins' arguments (LN-916).

#### LN-941: A square root's operand is proved at least zero only by its form
- Status: open
- Source: building LN-906, 2026-11-28
- Rules: R100, R115; related LN-623

Floats have no ranges (LN-623), so `square_root`'s check (L1110) is left
out only where the operand's form shows it never below zero: a square, a
sum, product or quotient of such values, a module constant at least
zero, or another square root. A local constant, a guard (`if x > 0.0f`
through `compare`), or a parameter's contract doesn't count, so a proven
build refuses those. Ranges for floats would cover all of them.

#### LN-942: The Kalman filter showcase predates `square_root`
- Status: open
- Source: building LN-906, 2026-11-28
- Rules: none

`projects/examples/kalman-filter` computes its root-mean-square error with
a hand-written Newton's method (`root__metres_f`, a fixed number of steps from a
guess of one metre), as the writer had no square root (LN-906). It still
runs; a later pass of the showcase can call `square_root`, whose result
is correctly rounded where the loop's is not guaranteed to be.

#### LN-980: A nullable choice dispatches on the VM but not natively
- Status: fixed (f2ede60; fuzz ed9bb85; a checked program native refuses fails the tests, 88b8054)
- Source: Haiku rerun from the updated reference card, 2026-11-28; projects/examples/can-decoding/WRITING-LOG-2.md
- Rules: R27; related LN-443

Dispatching on a nullable choice held in a constant runs under `lane run` but `lane build` refuses it (L0701); a nested `on` over it fails with L0811. Only a `variable` assigned inside the `not null` arm works on both engines. Every program that checks must build natively the same way (VM and native agree, R110).

#### LN-981: Misleading message for a start procedure named like a function
- Status: fixed (ae3c40f)
- Source: Haiku rerun from the updated reference card, 2026-11-28; projects/examples/pid-controller/WRITING-LOG-2.md
- Rules: related LN-243, K10

A start procedure that gives nothing, named `cruise__report`, gets L0409 suggesting `__report_i`; the rule is that such a start is named plain `report` (and K10 renames the entry point `main`). The message should state the naming rule.

#### LN-982: Names that differ only in case clash without a hint
- Status: fixed (4bb3832)
- Source: Haiku rerun from the updated reference card, 2026-11-28; projects/examples/kalman-filter/WRITING-LOG-2.md
- Rules: R3; related LN-003

`SEED__COUNT_I` (constant) and `seed__count_i` (variable) clash because names ignore case, but L0604/L0607 give no hint of that. Add the reason to the message.

#### LN-983: Reference card gaps found by the rerun
- Status: fixed (05cf1a9)
- Source: Haiku rerun from the updated reference card, 2026-11-28; projects/examples/kalman-filter/WRITING-LOG-2.md
- Rules: related LN-480

The card does not state: the no-result start procedure name; L0508 (code after a context whose arms all return); whether a float local may be declared with no value; whether float record fields and file-level variables need ranges, with an example of a file-level variable; that `use local` imports `.liner` constants; how to dispatch on a nullable choice; what encoding writes to `unused` bits.

#### LN-984: Writing an array of numbers passed the check and stopped when run
- Status: fixed (659b8ce)
- Source: fixing LN-980, 2026-11-28
- Rules: R100; L0834

`write_output` of an array of whole numbers passed `lane check`, then
stopped on both engines. It is a check error now (L0834).

#### LN-985: Raw codes in an encoding are written in binary or hex
- Status: fixed (fc3f0e6, f041d50): a decimal code at a bit boundary is L0837, whose help gives the binary form as wide as the encoding's widest code, then hex; an `exit_code` encoding stays decimal (binary or hex there is L0837 too); positions, lengths, `byte[N]`, and `offset` stay decimal. Migrated: the CAN showcase, the reference card, the design notes, and the compiler's tests; no coreutils or Advent of Code program had a raw code
- Source: owner, discussing LN-647, 2026-11-28
- Rules: R61, R23; related LN-919, LN-647

A bit-pattern literal is already hex or binary (R61), and a byte's
literal too (LN-919), but an encoding's raw codes are decimal:
`PARK__GEAR_STATE := 0,` and `null := 3,`. The owner bans base 10 for
raw bit values: a choice member's code is written `0b00` or `0x0`, and
hints and the formatter suggest binary first (the owner's preference).
Bit positions and lengths (`bits[first + 16 for 8]`) and an `offset`
are counts and values in the unit, not raw bits, and stay decimal. An
`exit_code` encoding is a process status number, not bits, and stays
decimal.

#### LN-986: Whether a choice field keeps `null :=` for a code with no member
- Status: decided (owner, 2026-11-29): (a) a choice field keeps `null :=`; with L0836 every raw code is a member's code or a `null` code, so decoding never meets a code with no meaning
- Source: owner, discussing LN-647, 2026-11-28
- Rules: R23, R82

LN-647 decided that a number field has no `null` code: the program
checks a reserved code itself. A choice field still has one:
`null := 0b11,` in the gear's encoding decodes raw 3 to `null`. For the
owner's reading of LN-647 to hold everywhere, a choice could drop it
too, but a choice has no plain number for the program to check by
hand: a raw code with no member would have to be a decode failure, or
the field read as a raw whole number and turned into the choice by the
program. Options: (a) keep `null :=` on choices; (b) drop it: a code
with no member makes decoding the frame fail, as an outcome; (c) drop
it: read such a field as a whole number and convert it by hand.

#### LN-994: A reserved raw code can't be a whole number written in binary
- Status: fixed (77832ef); decided (owner, 2026-11-29): (a), widened: a whole-number constant or variable may take a binary or hex literal (`constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;`), and the compare with a field is plain. Built: the parser reads a binary or hex literal as a whole number where it is the whole value of an `_i` constant's or variable's declaration (beyond 2^63 - 1 is L0106); elsewhere it stays a bit pattern (L0834, whose help says where a whole number takes one), and a bit pattern is still never decimal (LN-985); L0892's help, the design notes, card, grammar, `lane help` and a stage 1 lexer test follow. Where else it may stand is LN-1344
- Source: building LN-647, 2026-11-28
- Rules: R61, R105; related LN-647, LN-985

LN-647's pattern compares a whole-number field with the code its sender
reserves for "not available", written in binary (`0b1111_1111_1111`).
A `0b` or `0x` literal is always a bit pattern, so a whole-number
constant can't take one (`constant OIL_NOT_AVAILABLE__KILOPASCALS_I :=
0b1111_1111_1111;` is L0834), and the compare goes through `to_count`
on both sides: `to_count(frame__engine_frame.oil__kilopascals_i) ==
to_count(OIL_NOT_AVAILABLE__BITS16)`. It works on every engine, but
reads as a conversion where it is a compare. Options: (a) a whole-number
constant may take a binary or hex value when it stands for a raw code
(`constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;`), and
the compare is plain; (b) keep the `to_count` form, which says that the
code is bits. Recommended: (a), the owner's wording of LN-647, and the
literal still says it is a raw pattern.

#### LN-1240: Writing a computed number takes a context of five lines
- Status: fixed (65ed76c); decided (owner, 2026-11-29): option (a), a hole holds a call, an element, or a field of one (`"{total__count_i(xs__count_i)}"`, `"{grid__character[first + k]}"`, `"{spot__spot(k).x__count_i}"`), any expression inside its brackets, no operator outside them and no text literal (L0115). Both lexers take it as written and the parser reads it; on the VM and natively (`holes_hold_calls_elements_and_fields`); the fuzz generator writes calls and elements in holes; the LN-292 migration's contexts became one-line writes where a hole holds the value
- Source: LN-292 build, 2026-11-29
- Rules: R97, R120; related LN-292, LN-004

A hole holds only a name (L0115), and declarations come first in every
block (R97), so a number computed mid-block is written by opening a
context for its constant, which must end with `leave` (L0502):
`start context_shown { constant SHOWN__COUNT_I := totals__count_i[first];
write_output("{SHOWN__COUNT_I}\n"); leave context_shown; } end
context_shown`, five lines where `write_output(totals__count_i[first]);`
was one. LN-292's migration wrote 63 such sites in the projects and
about 250 in the test programs. C's `printf("%d\n", f(x))` and Rust's
`println!("{}", f(x))` format an expression in place; Ada's `Put(F(X))`
writes it. Options: (a) a hole may hold a call, an element, or a field
of one (`"{totals__count_i[first]}"`), still no operators; (b) a
constant may be declared mid-block when nothing before it in the block
reads it; (c) keep it. Recommended: (a), which keeps one way to write a
number and keeps arithmetic out of text.

#### LN-1241: L0250's help can write a lowered call the program never wrote
- Status: open
- Source: LN-292 build, 2026-11-29 (the fuzz generator, seed 59)
- Rules: R120; related LN-292

`write_output(to_count(encoded(r__frame_data, wire)[first]));` is L0250,
and its help says to write `"{to_count(encoded_wire_1__byte(r__frame_data)[first])}"`:
the scalars pass sees the program after `encoded` is lowered to a
generated function, and the help shows the lowered call. The fix the
help gives does not check. Expected: the help shows the expression as
written (from the source text, as L0827's fix-its quote it), or the
check runs before lowering.

#### LN-1317: Type names are lower case
- Status: fixed (60ba3b2, 0c2307a), as decided (owner, 2026-11-30): a capital in a type's name is L0906, a warning whose help gives the lower-case name; the language's own types (`task_fault`, `task_part`, `task_fault_kind`, `file_error`, `open_result`, `compare_outcome`, ...), `lane start`'s suggested status, the fuzz generator's types, and every program, test, `.liner`, recipe and current doc are lower case; R31, R79, R93, LN-003, the grammar, the card, the design notes, `lane help` and `lane explain` say so. Editors colour a type's name where it is declared (LN-1380); a capital where a type is used is not warned (LN-1386)
- Source: owner, 2026-11-30, on LN-003
- Rules: R31, R93; LN-003, L0906

LN-003's option A carried "types keep a capital first letter" inside
the case rule, so the capital was never asked about on its own. A type
is a unit, units are lower case, a type already appears in lower case
in every value's name (`front__wheel_state`), and a declaration stands
out by its keyword (`record wheel_state {`). Lane ignores case, so
`Wheel_State` and `wheel_state` were already one name; only L0906
enforced the capital. Decided: type names are lower case, records,
choices, outcomes and named text types alike. To build: L0906 warns on
a capital in a type's name instead, R31, R93, the grammar, the card and
the design notes say so, and every program is migrated (a mechanical
rename, run on Haiku). Constants and choice members stay UPPER.

#### LN-1319: Renaming a whole package, for two versions of one package
- Status: duplicate of LN-470 (owner, 2026-11-21; built c5ed8b8): two versions of one package are refused when the bakery is read (L0847); a second copy is a dependency with `copy_of`, its own name and folder, imported by that name, and `as` (LN-1011) renames a clashing item
- Source: owner, 2026-11-30, on LN-1011
- Rules: R119; LN-1011, LN-668

LN-1011 lets a `use` line rename an item (`{ text_span as span }`).
Using two versions of one package at once needs the package itself to
have two names, which is the bakery's job, since the bakery pins each
dependency's version. Cargo does this in `Cargo.toml`
(`parser_v1 = { package = "parser", version = "1.0.0" }`), and the code
then says `use parser_v1::...`. Go gives a major version its own path
(`example.com/parser/v2`). Ada and C have no versions in the language.
Options: (a) a bakery dependency may give the package a local name, as
Cargo does; (b) one version of each package per program, as Go does
within a major version. A safety argument for (b): two versions of one
library in one image need two reviews and can disagree. Recommended:
(b) now, (a) only if a real need appears.


#### LN-1340: Renaming a type with `as`
- Status: fixed (65e7cec), as decided (owner, 2026-12-02, (b)): a type a module's `.liner` declares may be renamed with `as` on its `use` line, `{ text_span as span }`, and every name of the importing file whose unit is the type (values, nullable ones, collections' items, keys and values, routines, choice members, and the type's name alone) is written with the new name and mapped back to the type's own name, token by token, before the file is checked and merged (`type_alias.rs`); the `use` line loses the type's `as`, and an item's `as` that differs only by the type; on the VM and natively. A new name with `__`, the same as the old, another type's new name, or a type the file's recipes declare is L1384; a unit is still not renamed (L0260). Messages name the type by its own name (LN-2209); a module's `.liner` names it so too (LN-2210)
- Source: building LN-668, 2026-11-30
- Rules: R119, R31; LN-1011, LN-1317, LN-470

LN-1011's example renames a type (`{ text_span as span }`), but a type's
name is in the name of every value of it (`first__text_span`), every
routine that gives one (`parsed__text_span`), and every member of a
choice (`PARK__GEAR_STATE`). Renaming one in a file would rename all of
those there, and the merged program would need the two names mapped
back to one type. Stage 0 renames functions, procedures and constants,
and refuses a type with L0260. Options: (a) keep refusing: a type is
imported by its own name; (b) rename it, and with it every name in the
importing file whose unit is the type (`x__span`, `parsed__span` after
`parsed__text_span as parsed__span`, choice members), each mapped back
to the type's own name before the program is merged; (c) allow it only
for a record or text type, never a choice, whose members carry the name.
Rust renames a type freely (`use a::Text_Span as Span;`), since its
names don't carry types; Ada renames with a subtype (`subtype Span is
Parsing.Text_Span;`). Recommended: (a) for now, (b) once LN-1317's lower
case type names are built, if a clash between two packages' type names
appears.

#### LN-1344: Where a whole number may be written in binary or hex
- Status: fixed (4e07916, 32ba7e5), as decided (owner, 2026-12-02): a whole-number literal where a bit pattern is held, passed or compared is L0315, whose help writes it in hex (two's complement for a negative one) and names a constant for it outside a constant's value (L0851); `lane explain L0315`; no program wrote one (the checker already refused them as L0834), so none was migrated; a named binary or hex number is a whole number anywhere (LN-1395)
- Source: building LN-994, 2026-11-30
- Rules: R61, R105, R108; LN-994, LN-985

LN-994 lets "a whole-number constant or variable" take a binary or hex
literal. Built as the safest reading: the literal is the whole value of
the declaration of one `_i` constant or variable
(`constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;`). A
variable's value other than 0 or 1 is still named by a constant (R108,
L0851, shown as written). Not built: an assignment (`x__count_i :=
0x1;`), an array's items (`constant CODES__COUNT_I[2] := { 0b01, 0b10,
};`), a range's bounds (`range 0 .. 0xFFF`), and an operand; each stays
a bit pattern (L0834). Options: (a) as built; (b) also a constant
array's items, for a table of raw codes; (c) anywhere a whole number is
written. C, Rust and Ada write any integer in any base, so the base says
nothing there. Recommended: (a), and (b) when a table of codes appears.

#### LN-1345: Where `as` is a keyword
- Status: decided (owner, 2026-11-30): (a) as built, a source keyword reserved in every file, which is K11's rule
- Source: building LN-668, 2026-11-30
- Rules: R93, K11; LN-668

K11 reserves a word everywhere in its own kind of text. `as` is used
only on a `use` line, which isn't a kind of text of its own, so it was
built as a source keyword, reserved in every `.lane`, `.liner`,
`.recipe` and bakery file, in both lexers and the editor grammars. No
tracked program used it as a name. Options: (a) as built; (b) a new
scope, the `use` line, where it is a keyword and a name elsewhere.
Recommended: (a): one more reserved word costs nothing, and a scope of
one line would be the only one smaller than a file.

#### LN-1347: What a new name on a `use` line may be
- Status: decided (owner, 2026-12-02): (a) as built, the unit and the case kept
- Source: building LN-668, 2026-11-30
- Rules: R3, R119, R31; LN-668

Lane's names carry their units, so `as` could rename a value into a
wrong unit: `distance__metres_i as distance__feet_i` would let a file
read metres as feet. Built: a new name keeps the part after `__` (a
procedure with no result has none), keeps a constant's capitals and a
routine's lower case, and differs from the old (each L0260). Options:
(a) as built; (b) any name, the unit checked where it is used.
Recommended: (a): the unit is the item's, not the importer's choice.

#### LN-1381: The hardware proposal names a register's encoding after its record
- Status: open
- Source: building LN-1317, 2026-11-30
- Rules: R28, R80; LN-1317

`proposals/hardware-and-calibration.md` writes `encoding Timer_Control
timer_control {`: the record and the encoding it is read through had
one name, since names ignore case, and the capital hid it. With type
names lower case it reads `encoding timer_control timer_control {`.
Expected: the encoding names the register or the bus
(`timer_control_register`), as `chassis_can` does for a bus.

#### LN-1382: `::` in a `use` path is two `:` tokens
- Status: decided (owner left it to me, 2026-12-02): (a) as built, two `:` tokens, until expressions use `::`, then (b)
- Source: building LN-006 and LN-1001, 2026-11-30
- Rules: R26; LN-006, LN-527

Built: the parser reads `::` in a `use` path as two `:` tokens with no
space between them, as the bakery already reads a program's path
(`tools::compare_routes`), so neither lexer changed and stage 1 still
agrees with stage 0 token for token. `common: :parsing` is L0300.
Options: (a) as built; (b) a `::` token in both lexers, as Rust and C++
lex it, so a path is one token stream without a spacing rule, at the
cost of a new token kind in stage 0, stage 1 and the editors.
Recommended: (a) until expressions use `::` (`other_module::f(x)`,
LN-006), then (b).

#### LN-1383: A for-each that never restarts is a `context_`
- Status: fixed (59baa81, 711ad6f), as decided (owner, 2026-11-30): (b) every for-each is a `loop_`, whatever its body, as C's and Ada's `for` is always a loop; the wrong prefix is L0307, and a for-each that never restarts is L0918, a warning, since it reads one item. R39, the grammar, the card, `lane help` and `lane explain` say so; the one program it changed is coreutils `join` (LN-1431); old logs keep `context_` (LN-1432)
- Source: building LN-1012, 2026-11-30
- Rules: R39, R76; LN-311, LN-1012

Built: a context loops when a `restart` names it, so a for-each whose
every path leaves or returns runs at most once (on the first item) and
is named `context_`. The `for` on its start line says it iterates, but
it doesn't. Options: (a) as built: the name says whether the block can
run again; (b) every for-each is `loop_`, whatever its body. Ada's and
C's `for` is always a loop, and one that always exits is a mistake a
lint flags. Recommended: (a), and a lint for a for-each that never
restarts, since it reads one item.

#### LN-1385: A value whose description is `loop` or `context`
- Status: decided (owner, 2026-11-30): (a) as built
- Source: building LN-1012, 2026-11-30 (`coreutils/tsort.lane`'s `loop__count_i`)
- Rules: R39; LN-1012, L0402

The prefixes `loop_` and `context_` are reserved for contexts (L0402).
`tsort` names a value `loop__count_i`, whose description is the word
`loop` and whose `__` starts the unit, so it has no prefix `loop_`.
Built: a name whose prefix word is followed by a second `_` is not a
context's prefix, `loop__count_i` and `context__count_i` alike (the
latter was L0402 before). Options: (a) as built; (b) refuse both, and
rename `tsort`'s value. Recommended: (a).

#### LN-1390: Where `first` and `last` may stand, now that they are positions
- Status: decision needed (built as: `first` anywhere, `last` only inside an index or a view)
- Source: building LN-1013, 2026-11-30
- Rules: R99, R101; LN-1013, L0826

With `index` built in (LN-1013), `first` and `last` are positions, and
a program needs a position's count from the start: `line_length` returns
where its newline is as a length. Built: `first` stands anywhere, the
first position of every array, so `NEWLINE__INDEX_I - first` is a count
and `first + loop_x.restarts()` an index; `last` stays inside an index
or a view (L0826), since it is the last position of the array indexed.
Options: (a) as built; (b) `first` only in brackets too, and
`to_count(x__index_i)` for the count, which `lane units` lists as a unit
stripped; (c) a method, `x.position_of(...)`. Ada writes `A'First` and
`A'Last` with the array named, and C and Rust have no anchor at all.
Recommended: (a): `at - first` is checked (an index minus an index),
and `to_count` would hide the unit.

#### LN-1391: Which counts became positions
- Status: decision needed (built as: what `find`, `find_last` and `index_of` give, and the names and results that hold it)
- Source: migrating the programs to LN-1013, 2026-11-30
- Rules: R44, R99; LN-1013, LN-011

LN-1013 makes `index` the unit of a position. Built and migrated: the
results of `find`, `find_last` and `index_of`, and every constant,
variable and function result that holds one (`word_start__index_i_n`
in the Advent of Code parsing helpers). A loop's offset walked from
`first` (`input__text[first + start__count_i .. last]`) stays a count:
it is how many characters lie before the position, and `first +
start__count_i` is the index, a reading plus a difference as R101
says. Options: (a) as built; (b) every value used only after `first +`
becomes an index, written `x[start__index_i]`, which rewrites most
loops that walk text. Recommended: (a), which changes no subscript
that was right.

#### LN-1392: A position `find` gives in a view is a position in the view
- Status: decided (owner, 2026-12-02): a position `find` gives in a view is a position in the view, since a view is a copy, not a window on the original; how the checker keeps one array's positions from indexing another is LN-1510
- Source: migrating the programs to LN-1013, 2026-11-30
- Rules: R99, R101; LN-1013

`line__text[first + at__count_i .. last].find(": ")` is an `index` of
the view, counted from the view's start, so in `line__text` it is
`first + at__count_i + (FOUND__INDEX_I - first)`. Both are `index` to
the checker, which can't tell one array's positions from another's, so
`line__text[FOUND__INDEX_I]` checks and reads the wrong character. Ada
gives a slice the bounds of the array it is cut from, so a position
found in it is a position of the whole; that would change what `find`
gives on a view. Open: what the language does about it.

#### LN-1393: A size carries its name too
- Status: decision needed (built as: every size and capacity is named in `count`, `[80__count_i]`)
- Source: building LN-1144, 2026-11-30
- Rules: R108; LN-1144, LN-317

LN-1144 says `0` is the only bare number "in every use", and names the
numbers in declarations, range bounds included; it doesn't name sizes.
Built: a size is a number like any other, so it carries its name, and
a size is how many, a `count`: `variable line__text[80__count_i] :=
"";`, `type log_line is text[12__count_i];`, `[x: 10__count_i, y:
10__count_i]`. A size in another unit is L0714. Options: (a) as built;
(b) sizes bare, since a size is always a count and no rename can change
its meaning (`line__text[80]`). Ada and C write sizes bare; F# has no
sized arrays in its types. Recommended: (a), the rule read as written:
one rule ("only `0` is bare") is easier to teach and to scan for than a
rule with places, and a size named by a constant is unchanged.

#### LN-1394: The numbers that stay bare
- Status: decision needed (built as: a fixed-point `delta`, a recipe's unit declarations and encodings, and the bakery's settings other than times and starting values)
- Source: building LN-1144, 2026-11-30
- Rules: R108, R25, R101; LN-1144, LN-108, LN-1260

Some numbers are not a value of a unit, but part of a type or a layout.
Built bare: a fixed-point `delta` (`range 0 .. 60.0__metres_per_second_q
delta 0.001`; a named delta is L0312), a recipe's unit declarations
(`unit kilometres equals 1000 * metres;`, `offset 27_315/100`, `float
32`), an encoding's codes, frame size, and bit places (`bits[first + 3
.. first + 14]`, `:= 0b01`, `:= 1` for an exit code), and the bakery's
settings (`places: 2,`, `width: 9,`, `capacity: 4,`,
`cycles_per__microseconds: 100,`, `memory__mebibytes: 64,`).
Options: (a) as built; (b) name a delta in its value's unit (`delta
0.01__volts_q`), since a rename to millivolts changes the step; (c)
name the encodings' and the bakery's numbers in `count`. Recommended:
(a) for now; (b) is worth a look when fixed point has more users.

#### LN-1395: Bit patterns and binary or hex whole numbers, named
- Status: fixed (4e07916, 32ba7e5), with LN-1344: a bit pattern only in hex or binary (L0315); a named binary or hex number stays a whole number anywhere, at most 2^63 - 1 (LN-1576)
- Source: building LN-1144, 2026-11-30
- Rules: R61, R105, R108; LN-994, LN-1344, LN-985

A bit pattern (`0xFF` into `bits32`) has no unit, so it can't carry a
name; it keeps R108's old rule: written as a constant's value, and only
`0x0` and `0x1` in an expression (L0851). A raw code (LN-994) is a whole
number of a unit, so it carries its name: `constant
OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111__kilopascals_i;`,
one token, read as the whole number 4095 (at most 2^63 - 1, L0106; a
letter other than `_i` is L0312). Since the name says it is a whole
number, it stands anywhere a named number does, which answers LN-1344
with its option (c); a bare `0x...` is always a bit pattern, and one
written bare as a whole number's value (`variable code__count_i := 0xFFF;`,
LN-994 as it was built) is L0311, whose help names it, `0xFFF__count_i`.
Options:
(a) as built; (b) a named binary or hex number only as a declaration's
whole value, LN-1344's (a). Recommended: (a): the name removes the
doubt LN-1344 was about.

#### LN-1396: `0` is bare in every form, and a named zero is allowed
- Status: decision needed (built as: `0`, `0.0`, `0.0f` and `-0` are bare; `0__metres_i` is allowed too)
- Source: building LN-1144, 2026-11-30
- Rules: R108, R59; LN-1144

`0` takes any unit, as every unit's zero is the same number (a
reading's zero, `0__celsius_i`, is not: it is a reading's own). Built: a
number whose digits are all zero is bare in any form, a float's `0.0f`
and a fixed-point `0.0` too, and naming it is allowed. Options: (a) as
built; (b) `0.0f` named too (`0.0__volts_f`), so a float's zero says its
width; (c) a named zero refused as noise. Recommended: (a).

#### LN-1397: A named number stored into another unit converts
- Status: decision needed (built as: a named whole number or float is a value of its unit, so stored into another scale it converts, `2__kilometres_i` into metres is 2000)
- Source: building LN-1144, 2026-11-30
- Rules: R4, R25, R108; LN-1144

A named number is a value of its unit, as a constant named in it is. In
`+`, `-`, and comparisons it meets only its own unit (L0712), so a rename
is refused there; stored, it converts as R25 says (`d__metres_i :=
2__kilometres_i;` stores 2000, exactly). A named fixed-point number
takes its delta from where it stands and must be in that unit (L0313).
Options: (a) as built; (b) a named number is never converted: storing
one into another scale is an error, so a rename shows at every store
too. Recommended: (a), which treats a number as Lane treats a value;
(b) if a converting store is judged a place a rename can hide.

#### LN-1398: A named number's name ignores case
- Status: decision needed (built as: `5__METRES_I` is `5__metres_i`)
- Source: building LN-1144, 2026-11-30
- Rules: R28; LN-1144

Names ignore case (R28), so a named number's name does too, and the
listings show it in small letters. Options: (a) as built; (b) small
letters only, as a value's unit is written (L0902 warns on a capital).
Recommended: (b), when the case warnings are next looked at.

#### LN-1399: A position written as a number
- Status: decided (owner, 2026-12-02): (b) an `index` number is refused everywhere but `0`; a position is always `first` plus a count; not built (the owner may add to it)
- Source: building LN-1013 and LN-1144, 2026-11-30
- Rules: R99; LN-1013, LN-1144

LN-1144 names `1__index_i`. A position written as a number brings back
the 0-or-1 question R99 removed: is `3__index_i` the third or the
fourth? Built: allowed as a value (`variable at__index_i range ? :=
3__index_i;`), counted from `first`, and refused in brackets
(`x[3__index_i]` is L0827, whose help writes `x[first + 3__count_i]`).
Options: (a) as built; (b) an `index` number is refused everywhere but
`0`, and a position is always `first` plus a count. Recommended: (b),
which keeps R99's rule whole.

#### LN-1400: A named fixed-point number in a product is a `count`
- Status: fixed (65e7cec), as decided (owner, 2026-12-02): a named fixed-point number in `*` or `/` keeps its unit, at the delta its digits give (`2.5__volts_q` is volts at delta 0.1), stored as that many steps, as a constant of its value would be; the product is rounded once where it is stored, and its unit is checked there; on the VM and natively. Whether zeros after the point count is LN-2211
- Source: building LN-1144, 2026-11-30
- Rules: R108; LN-108, LN-1144

A fixed-point literal takes its delta from what it meets (LN-108); in
`*` and `/` it scales, so it is a `count` there, and `2.5__volts_q *
i__amps_q` is L0313. A product of fixed-point values of two units goes
through a constant (`constant GAIN__VOLTS_Q delta 0.01 :=
2.5__volts_q;`). Open: give a named fixed-point number in a product its
unit and a delta of its own (its digits'), as a constant would have.

#### LN-1401: Notepad++ colours a named number whole
- Status: decided (owner, 2026-12-02): accepted as is
- Source: building LN-1144, 2026-11-30
- Rules: LN-1144

The TextMate and vim grammars colour a named number's parts as a name's
(the number, `__`, its unit, its letter). A Notepad++ user-defined
language can't split a number: its number extras let the name follow
the digits, so `5__metres_i` is one number, and a glued suffix such as
`3ab`, which the compiler refuses (L0106), is coloured as a number too.

#### LN-1402: A four-digit number takes `_` too
- Status: fixed (c4ef9cc, 2fa5916), as decided (owner, 2026-11-30, on LN-1105's `1_000`): L0107 both ways, its help, `lane explain`, `lane help`, R105, the grammar, the card and the editors' README; numbers the compiler writes as source (bit-packing literals, a unit's factor in `lane units` and conversion messages, a bakery time's help) group as R105 does; every program, recipe, module and bakery migrated by a script from L0107's messages, and no `.expected` or `.answer` file changed. The editors colour any grouping and leave R105 to the compiler, so they needed no change; the stage 1 lexer checks no grouping, so neither did it. A grouped format's output is LN-1430; old logs are LN-1432
- Source: owner, 2026-11-30
- Rules: R105; LN-063, L0107

R105 grouped a decimal number by threes from five digits, so `1_000`
was L0107 and `1000` was required. Decided: from four digits,
`1_000__count_i`, `9_999__count_i`, `2_015__count_i`; `999` stays as it
is. A fraction's digits group from four too (`0.000_5`). Hex and binary
numbers keep their rule (more than four digits, by fours). To build:
L0107 both ways, its help, R105, the grammar, the card, the editors'
colouring, and every program migrated by the compiler's help.

#### LN-1403: Whole numbers wider than 64 bits
- Status: fixed (f23a3a5, e316704, bffcb34, 32ba7e5), as decided (owner, 2026-12-02, (a)): a range beyond 64 bits holds 128 bits on the VM and natively, with every operator and its overflow check, division by each rounding, `rem`, `mod`, comparisons, holes, `parse_integer()` stored into 128 bits, literals up to 2^127 - 1, constants, arrays, records, collections, nullable values, widening and checked narrowing (L0866 elsewhere), the ranges in 256 bits, `lane ir` and its reader, the agreement tests, the fuzzer, and Project Euler 48 and 97 as a demo; the choices the owner might question are LN-1570 to LN-1577, the gaps left LN-1578 and LN-1579
- Source: owner, 2026-11-30, on LN-1343
- Rules: R6, R61, R105; LN-1343

A whole number (`_i`) is held in 64 bits on every engine, so the
largest is 9_223_372_036_854_775_807, and a literal beyond it is L0106
(LN-1343). The owner asks whether Lane can have 128-bit numbers. Since
a range already says how big a value gets (5.2), the Lane way is for a
range beyond 64 bits to choose 128 bits, as Ada lets a range choose
its type, rather than a new letter or type name. C has
`__int128` as an extension and C23's `_BitInt(128)`; Rust has
`i128`/`u128`; Zig any width. Cost: both engines, every operator's
overflow check, division, text holes and parsing at 128 bits; x86-64
does it with register pairs. Options: (a) a range beyond 64 bits gives
128 bits; (b) a `_w` (wide) letter; (c) keep 64 bits.

#### LN-1430: A grouped format still groups from five digits
- Status: decision needed (built as: unchanged, `grouped: true` groups a decimal from five digits)
- Source: building LN-1402, 2026-11-30
- Rules: R105; LN-961, LN-1402

LN-1402 moved R105's literals to group from four digits (`1_234`), but
a bakery format's `grouped: true` still groups a decimal number from
five digits and its places from five, on both engines (`formats.rs`,
`native/format_runtime.rs`). So `{n__count_i:grouped}` of 1234 prints
`1234`, which no longer reads back as a Lane literal, though the format
was made to (LN-961: "the text reads back as a Lane literal"). Left
alone so that no program's output changes tonight; no tracked program
prints a four-digit number through a grouped format (number-formats
groups only its prices, the smallest shown 49.99), so changing it would
change no `.expected` file. Options: (a) as built, output groups from
five; (b) output follows R105, from four, in the VM's `formats.rs` and
the native runtime's two thresholds (whole digits and places). Python's
`{:_}` and `{:,}` group from four (`1_234`, `1,234`), as do Java's
`DecimalFormat("#,###")` and C's `%'d` in an English locale; Rust has
no grouping. Recommended: (b), so a grouped number always reads back.

#### LN-1431: coreutils `join` reads one option letter with a for-each
- Status: decision needed (built as: renamed `loop_letters`, L0918 kept as a warning)
- Source: building LN-1383, 2026-11-30
- Rules: R39, R76; LN-1383, L0918

`join.lane`'s `context_letters` was a for-each over an option word's
letters that every path leaves: an option letter of `join` always takes
a value (`-a1`, `-t,`), so only the first letter is read. LN-1383 makes
it `loop_letters`, and L0918 warns that it reads one item; `lane check`
of `join.lane` now shows that one warning, its only one besides L0955.
Options: (a) as built, keep the for-each and the warning; (b) read the
letter without a loop (`argument(k__count_i)[first + 1__count_i]`,
which the size check before it already guards), so `join` has no
warning. Rust's Clippy has the same lint, `never_loop`, deny by default,
and its fix is (b); C compilers say nothing, and a reviewer flags it.
Recommended: (b).

#### LN-1432: Historical logs keep the old spellings
- Status: decision needed (built as: not migrated)
- Source: building LN-1383 and LN-1402, 2026-11-30
- Rules: R39, R105; LN-1383, LN-1402

LN-1383 and LN-1402 migrated every program, recipe, module, bakery,
the design notes, grammar, card, proposals, `lane help` and `lane
explain`, and the Rust tests' Lane sources. Left as written: the Advent
of Code READMEs' findings (2015 item 15's `start context_rows for`,
2016 item 47's `start context_legs for`), the projects' WRITING-LOG
files and decision-sheet.md, which quote code as it was when written
(`unit kilometres equals 1000 * metres;`), as the register itself does.
Options: (a) as built, a log keeps what was written then, as git
history does; (b) migrate their code too, so no quoted code is refused
today. A changelog in Rust's or Python's repository keeps the old
syntax it quotes. Recommended: (a).

#### LN-1570: A `range ?` local takes 128 bits from what is stored in it
- Status: decided (owner, 2026-12-25): (a) as built
- Source: building LN-1403, 2026-12-02
- Rules: R86, R98; LN-1403

A `range ?` local's range is calculated after the types are known, so
its width can't come from its range. Built: it holds 128 bits when any
value stored in it (its starting value or an assignment) is a 128-bit
number (`variable total__count_i range ? := 0;` then `total__count_i :=
n__count_i * 100_000_000_000_000_000_000__count_i;`); the types are
worked out again until no more such locals are found. Options: (a) as
built; (b) only its starting value decides, and a 128-bit store into a
64-bit `?` local is an error asking for a declared range; (c) a 128-bit
local always declares its range. Rust and Zig infer a `let`'s type from
its uses; Ada declares every object's type. Recommended: (a), the `?`
rule already reads every store.

#### LN-1571: `parse_integer()` gives 128 bits only where it is stored into 128 bits
- Status: decision needed (owner, 2026-12-25: leans to (b), always 128 bits, for seamlessness, noting (a)'s narrowing check is needed anyway)
- Source: building LN-1403, 2026-12-02
- Rules: R86, R100; LN-1403

`t.parse_integer()` gives a nullable 64-bit number, null beyond 64 bits.
Built: stored straight into a 128-bit whole number (a declaration's
value, an assignment, a `return` from a 128-bit function), it parses
128 bits, null beyond; anywhere else it parses 64 bits as before, so no
program changes. Options: (a) as built, the destination choosing, as
Rust's `s.parse::<i128>()` takes its type from where it is used; (b)
always 128 bits, narrowed where stored (every `range ?` holding one
would become 128 bits); (c) a second built-in for 128 bits.
Recommended: (a).

#### LN-1572: A 64-bit number widens silently where it meets a 128-bit one
- Status: fixed (23e0deb): arithmetic on 64-bit numbers whose result goes straight into a 128-bit name (a declaration's value, an assignment, a `return` from a 128-bit function, an argument for a 128-bit parameter) is done in 128 bits, on both engines and in the ranges (decided by the owner, 2026-12-25: (c))
- Source: building LN-1403, 2026-12-02
- Rules: R86, R14; LN-1403

Built: `a + b` with one 128-bit operand is done in 128 bits, the other
widened exactly; so are comparisons, `minimum` and `maximum`, and a
64-bit value stored where 128 bits are held. A 64-bit operation stays
64 bits, so `a__count_i * b__count_i` of two 64-bit numbers overflows
at 64 bits even when stored into a 128-bit name: one operand must be
128 bits first (stored in a 128-bit name). Options: (a) as built (C's
usual conversions and Zig's peer types, exact here); (b) an explicit
widening everywhere, as Rust's `i128::from(x)` and Ada's type
conversion; (c) (a), plus widening a 64-bit operation whose result is
stored straight into 128 bits. Recommended: (a); (c) hides where the
width changes. Built (c): `variable p__count_i range 0 .. MAX__COUNT_I
:= a__count_i * b__count_i;` of two 64-bit maxima gives their exact
128-bit product. The whole arithmetic tree of the stored value widens
(LN-1745), and `parse_integer` in it parses 128 bits (LN-1571).

#### LN-1745: How far a 128-bit destination widens the arithmetic stored into it
- Status: decided (owner, 2026-12-29): (a), the whole calculation stored into a 128-bit name is done in 128 bits; built (23e0deb)
- Source: building LN-1572, 2026-12-25
- Rules: R86; LN-1572

LN-1572 (c) does a 64-bit operation in 128 bits when its result goes
straight into a 128-bit name. Built: every operation of the stored
value widens, nested ones too: in `p__count_i := (a__count_i *
a__count_i) * a__count_i;` the inner product is 128 bits as well, so no
step overflows at 64 bits; so does a unit conversion in it; an argument
of a call inside it does not (the callee's parameter decides). Options:
(a) the whole tree, as built, so a nested step never overflows where
the outer one wouldn't; (b) only the outermost operation, so
`(a * a) * a` still stops at 64 bits in its inner product (closer to C,
where only the operands' types decide, but a surprise beside (c)'s
rule). Recommended: (a).

#### LN-1753: A `range ?` local holding a 64-bit product beyond 64 bits is L0723
- Status: fixed (8250b96): a `range ?` local whose calculated range passes 64 bits and fits 128 holds 128 bits, and the whole calculation stored into it is done in 128 (LN-1572, LN-1745), on both engines; one calculated beyond 128 bits is L0723 (decided by the owner, 2026-12-29: (b))
- Source: building LN-1573, 2026-12-25
- Rules: R86, R98; LN-1570, LN-1572

A `range ?` local takes 128 bits when a 128-bit value is stored in it
(LN-1570), and LN-1572 widens 64-bit arithmetic stored into a 128-bit
name. Neither covers `variable p__count_i range ? := a__count_i *
b__count_i;` with `a` and `b` 64 bits wide whose product may pass 2^63:
the product is 64-bit arithmetic, so its range is unbounded for 64 bits
and the local is L0723 ("wider than 64 bits"), while a declared 128-bit
range would take it exactly. Options: (a) as now: declare the range;
(b) a `range ?` local whose calculated range passes 64 bits becomes 128
bits, and the arithmetic stored into it widens as LN-1572 does.
Recommended: (b), which completes LN-1570 and LN-1572 together. Built
(b): the types come before the ranges, so the ranges calculate a 64-bit
`range ?` local that fails again with every calculation exact and name
those whose range fits 128 bits (`Report::widen`), and the program is
checked again from the start with them held in 128 bits
(`check_parsed_in`); `p__count_i` above holds the exact product of any
two 64-bit numbers, a running total of such products in a bounded loop
works too, and a local computed from one takes 128 bits (LN-1570).
Stored into a declared 64-bit range it is checked there (L1020), and
where only 64 bits will do (an index) it is L0866, as any 128-bit value.
A range calculated beyond 128 bits is L0723, naming the range (LN-1940).

#### LN-1573: A fixed-point value stays within 64 bits
- Status: fixed (a3da725): a fixed-point range beyond 64 bits of steps is held in 128 bits on both engines: stored, summed, compared, rescaled (a conversion, exact in 256 bits, LN-1574), shown, made a float and range-checked (decided by the owner, 2026-12-25: (b))
- Source: building LN-1403, 2026-12-02
- Rules: R86; LN-108, LN-1403

A fixed-point value (`_q`) is held as its stored whole number. Built: a
fixed-point range whose stored numbers go beyond 64 bits stays an error
(L0305 at its delta, or L0722), so 128 bits are for whole numbers
(`_i`) only. Options: (a) as built; (b) 128-bit fixed point, which
needs its products and quotients rescaled in 256 bits. Recommended: (a)
until a program needs it. Built (b): `variable total__metres_q range
0.0 .. 1_000_000_000_000_000_000_000.0__metres_q delta 0.01 := 0;` holds
10^23 steps in 128 bits; `{total__metres_q}` shows
`617283945061728394506.25` on both engines; a product or quotient
rescales exactly (LN-1746).

#### LN-1940: A 128-bit `range ?` local whose calculated range passes 128 bits
- Status: decision needed (built as (a))
- Source: building LN-1753, 2026-12-29
- Rules: R86, R98; LN-1570, LN-1753

A 64-bit `range ?` local whose calculated range passes 64 bits was
L0723; one held in 128 bits (LN-1570) had no such limit: with `a` and
`b` declared 128 bits wide, `variable p__count_i range ? := a__count_i *
b__count_i;` compiled, and stopped at run time (L1009) when a product
passed 128 bits. Built: (a) one rule at both widths, so a range
calculated beyond 128 bits is L0723 ("the calculated range of
`p__count_i`, 0 to ..., is wider than 128 bits"), and a program that
compiled before may now need a declared range there (its stores are then
checked, L1020, and the arithmetic stops past 128 bits, L1009). Options:
(a) as built; (b) as before for a 128-bit local: no limit on its range,
a value past 128 bits stops when the program runs. Ada declares every
object's range; SPARK proves no overflow when compiling. Recommended:
(a), one rule for both widths, found when compiling.

#### LN-1941: A fixed-point bound written as a decimal whose digits pass 128 bits is "not a number"
- Status: open
- Source: building LN-1746, 2026-12-29
- Rules: R70, R108; LN-108, LN-1573

`range -85_000_000_000_000_000_000_000_000_000_000_000_000.0__count_q ..
85_000_000_000_000_000_000_000_000_000_000_000_000.0__count_q delta 0.5`
is L0305 ("it isn't a number") and L0722, though 8.5 × 10^37 at delta
0.5 is 1.7 × 10^38 steps, within 128 bits: `fixed::exact` reads the
decimal's digits with its fraction (`850...0` over 10) as one 128-bit
number, which overflows. Written whole (`85_000_..._000__count_q`) it
works. Fix: read the whole and fractional parts apart, so any bound whose
steps fit 128 bits is read, and say a number too large is too large.

#### LN-1942: L0723's "wider than 64 bits" showed the range as "-unbounded to unbounded"
- Status: fixed (8250b96): the range calculated is shown, taken before the local is marked unbounded
- Source: building LN-1753, 2026-12-29
- Rules: R98

`variable p__count_i range ? := a__count_i * b__count_i;` with a product
below 2^100 said "the calculated range of `p__count_i`, -unbounded to
unbounded, is wider than 64 bits": the message was written after the
failure had made the range unbounded. It shows the range calculated now
(with LN-1753 such a local holds 128 bits; the message is for a range
beyond what a local holds).

#### LN-1943: A 64-bit value converted into a 128-bit name stopped on the VM but not natively
- Status: fixed (8250b96): the VM converts a 64-bit value in 128 bits where the conversion's type is 128 bits (`WideConvert`, as `WideBinary`), as native code does
- Source: building LN-1746, 2026-12-29
- Rules: R25, R86; LN-1572, LN-1574

`variable m__metres_i range 0 ..
90_000_000_000_000_000_000_000__metres_i := k__kilometres_i;` with `k`
64 bits wide and 8 × 10^18: LN-1572 types the conversion 128 bits, and
native code did it in 128 bits (8 × 10^21), but the VM converted a 64-bit
value in 64 bits and stopped with L1009, so the engines disagreed. No
test converted a 64-bit value straight into 128 bits; one does now.

#### LN-1944: The stage 1 lexer drops the name of a fraction number such as `1__count_r`
- Status: fixed (3c3fe60): the stage 1 lexer takes `_r` after a number with no exponent, a decimal token with a point and a whole one without, as stage 0 does; difftest.sh matches every file, and `tests/late-keywords.lane` uses both forms
- Source: the lexer difftest while building LN-1753, 2026-12-29 (main c4eb080 gives the same result)
- Rules: LN-066, LN-1128

`bash language/stage1/difftest.sh` reports
`language/stage1/tests/named-literals.lane` different on both engines:
stage 0 lexes `1__count_r` (line 9) as `int 1 count_r`, but the stage 1
lexer gives `int 1` with no name. Bounded fractions (LN-066, 7a19847)
taught stage 0's lexer that a `_r` name is a fraction number that keeps
its name. The stage 1 lexer (`language/stage1/lexer.lane`) was not taught
the same, and the file is not in the difftest's known differences. Fix: the
stage 1 number scanner treats `_r` the same way stage 0 does.

#### LN-1746: A 128-bit fixed-point product must fit 128 bits before it is rescaled
- Status: fixed (8250b96): a fixed-point product converted where it is stored is one operation, `(a * b * num + add) / den` exact inside (five words) and rounded once, so only the result must fit, at 64 bits and 128, on the VM (`semantics::product_convert`) and natively (one `imul` and the inline conversion when the product fits 64 bits, else the routine `product_convert`) (decided by the owner, 2026-12-29: (b))
- Source: building LN-1573, 2026-12-25
- Rules: R86, R70; LN-108, LN-1573, LN-1574

`(a__count_q * b__count_q).round_nearest_even()` is the product of the
stored numbers, then a conversion to the destination's delta. Built: as
at 64 bits, every intermediate fits its width (R86), so the product of
two 128-bit stored numbers must fit 128 bits (else L1009), and the
rescaling is exact inside in 256 bits (LN-1574). Options: (a) as built,
the same rule as 64-bit fixed point; (b) the product and its rescaling
fused, exact in 384 bits, so only the rounded result must fit, as Ada's
fixed-point multiply gives a `universal_fixed` converted once (and GCC's
`_Fract` arithmetic widens internally). Recommended: (a); (b) changes
the 64-bit rule too, for consistency. Built (b): a new instruction,
`product_convert`, takes the two stored numbers and the conversion; only
the product straight inside the conversion is fused (in `(a * b) + (c *
d)` each product is an intermediate that fits its width). At delta
0.001, `(a__count_q * b__count_q).round_nearest_even()` of
2_000_000_000.5 and 1_999_999_999.5 into delta 0.5 gives
4000000000000000000.0 (it stopped with L1009); every rounding agrees
with exact fractions, at 64 bits and 128, on both engines.

#### LN-1574: A 128-bit unit conversion's product must fit 128 bits
- Status: fixed (f7e2c89): a 128-bit conversion `(x * num + add) / den` is exact inside, its product in 256 bits, rounded once; only the result must fit 128 bits, on the VM (`semantics::wide::convert`) and natively (`wide_runtime.rs`, `convert`) (decided by the owner, 2026-12-25: (b))
- Source: building LN-1403, 2026-12-02
- Rules: R25, R101; LN-1403

A 64-bit conversion `(x * num + add) / den` is exact inside: its product
fits 128 bits, and only its rounded result must fit 64. Built: a 128-bit
value's product and sum must fit 128 bits too, or it stops with L1009
("arithmetic overflow converting ..."), on both engines. Options: (a) as
built; (b) exact inside in 256 bits, as the 64-bit one is in 128, which
needs a 256-bit routine natively. Recommended: (a); a unit's factor is
small next to 2^127.

#### LN-1575: A 128-bit number where 64 bits are needed is an error, not a checked narrowing
- Status: fixed (92f1a11): `to_float` of a 128-bit number (and of a 128-bit fixed-point value, a3da725) rounds once to the nearest float, ties to even, on both engines; anywhere else a 64-bit number is needed it stays L0866 (decided by the owner, 2026-12-25: (c))
- Source: building LN-1403, 2026-12-02
- Rules: R86, R100; LN-1403, L0866

Built: a 128-bit number narrows to 64 bits only where it is stored into
a declared range of 64 bits, which is checked (L1020) or proved; as an
index or a view's bracket, an array's size, a shift's amount, the value
an `on` chooses by, a recursion's measure, the argument of a built-in
other than `minimum`, `maximum`, `absolute_value`, `to_count` and
`compare` (`to_float`, `character_from_code`, `to_bits64` ...), a hole
with a bakery format, or in an array operation, it is L0866, whose help
says to store it in a 64-bit name first. Options: (a) as built; (b) a
narrowing checked where it is used (L1009), as Zig's `@intCast` checks
(C's `_BitInt` narrows silently); (c) (a), with `to_float` of a 128-bit
number allowed (rounded to nearest). Rust and Ada need an explicit
conversion. Recommended: (a), and (c) when a program needs it.

#### LN-1576: A named binary or hex whole number stays within 64 bits
- Status: fixed (1e96adb): a named hex or binary whole number may be up to 2^127 - 1 (`0xFFFF_FFFF_FFFF_FFFF__count_i` is 2^64 - 1, held in 128 bits), in stage 0 and the stage 1 lexer, which computes it in a 128-bit whole number (decided by the owner, 2026-12-25: (b))
- Source: building LN-1403, 2026-12-02
- Rules: R61, R105; LN-994, LN-1395, LN-1403

A decimal whole number may now be up to 2^127 - 1. Built: one written in
binary or hex and named (`0xFFF__kilopascals_i`) is still at most
2^63 - 1 (L0106), since the lexer gives its value in decimal, and the
stage 1 lexer (`lexer.lane`), which must agree token for token, holds
it in a `bits64`. Options: (a) as built; (b) up to 2^127 - 1 like a
decimal one, the stage 1 lexer computing it in a 128-bit whole number.
A raw code wider than 64 bits is rare, and a 128-bit pattern has no type
(`bits128` isn't built). Recommended: (a) until `bits128` is decided.

#### LN-1577: Native code keeps a 128-bit number in memory, not in a register pair
- Status: fixed (d0cceb8): each 128-bit operation is worked out in a register pair: a comparison, `minimum`, `maximum` and a range check with `cmp`/`sbb` (or `xor`/`or`), a product of numbers within 64 bits with one `imul`, a quotient toward zero or `rem` of such numbers by a positive divisor with one `idiv`, beside the `add`/`adc` already inline; the rest still call routines, and values stay in frame temporaries between operations (LN-1748) (decided by the owner, 2026-12-25: (b))
- Source: building LN-1403, 2026-12-02
- Rules: R86, 13.1a; LN-1403

Built: natively a 128-bit number lives in memory, as a record does
(`AggKind::Wide`), so every place that holds records holds it (arrays,
fields, collections, parameters by address, results through a slot);
each value an operation gives goes to a frame temporary; `+`, `-` and
negation are written in place, and `*`, `/`, `rem`, `mod`, comparison,
text and parsing call routines (`wide_runtime.rs`; division shifts and
subtracts, 128 steps). Options: (a) as built, simple and shared with
records; (b) rdx:rax register pairs and inline `mul`/`div` where they
suffice, as GCC and Clang do for `__int128`, faster but touching every
template that moves a value. Recommended: (a) until a program's speed
asks for (b). Built: the inline forms above, each checked exactly as the
routines it bypasses (a product of two numbers within 64 bits always
fits 128; an `idiv` by a positive divisor never overflows), and the
comparison routine, now unused, is gone; the agreement test
`products_quotients_and_comparisons_agree_inline_and_in_routines` runs
each edge both ways on both engines.

#### LN-1748: Native 128-bit values go to frame temporaries between operations
- Status: open
- Source: building LN-1577, 2026-12-25
- Rules: R86, 13.1a; LN-1577

LN-1577 works each 128-bit operation out in a register pair, but every
value it gives is still stored to a new frame temporary and read back by
the next operation (`wide_value`, `wide_obj`), where GCC and Clang keep
an `__int128` in rdx:rax (or another pair) across a whole expression.
So `a * b + c` stores the product and loads it again. To do, when a
program's native speed asks for it: give the templates a register-pair
result (as `expr` gives rax for 64 bits), spilling only where a call or
a record copy needs memory.

#### LN-1578: The certificate checker verifies no claim about a 128-bit number
- Status: open
- Source: building LN-1403, 2026-12-02
- Rules: R115; LN-1403

`proofcheck.rs`, the independent checker of `--proven` certificates,
keeps its intervals in `i128` up to 2^100. It treats a 128-bit value as
anything, so a claim about one (a range, an overflow check left out) is
counted as not re-verified, never wrongly verified. The ranges keep
their bounds in 256 bits (`ranges/big.rs`); the relations
(`relations.rs`), the congruences and the decision procedure
(`solve.rs`) use no bound beyond 2^100 or 128 bits, so they prove less
about such values, but nothing wrong. To do: 256-bit intervals in the
checker too.

#### LN-1579: The timing analysis counts a 128-bit operation as a 64-bit one
- Status: open
- Source: building LN-1403, 2026-12-02
- Rules: 12.3; LN-1403

`lane timing` costs each IR instruction by its opcode for one abstract
core; a 128-bit multiplication or division calls a routine of up to 128
steps, which the cost table doesn't know. A program with tasks that
computes in 128 bits gets an estimate below its real time. To do: cost
the 128-bit routines (or refuse 128-bit arithmetic in a task's step).

#### LN-1580: A row of a constant array, passed with its dimensions named, isn't built natively
- Status: open
- Source: fuzzing while building LN-1403 (seed 1793 of seeds 1000 to 4999), 2026-12-02
- Rules: R84, R56

`f2__count_i(x, H24__COUNT_I[row: first, col: all])`, a row of a 2-D
constant array passed to a `name[]` parameter, runs on the VM, and the
native back end refuses it (L0701: "argument 2 of `f2__count_i` is a
view with steps of its own, which this parameter wasn't compiled to
take"): the calls followed to find the parameters that take views with
steps (`FuncInfo::strided`) miss this one. Found with the main branch's
compiler too, so not from 128-bit numbers. To do: find the cause, and
keep the program as a test.

#### LN-1581: Seeds from 1000 on leave failures the checker refuses
- Status: open
- Source: fuzzing while building LN-1403, 2026-12-02
- Rules: LN-1505

`fuzz::random_programs_agree_on_every_engine` runs seeds 0 to 199. Run
for seeds 1000 to 4999, seven programs are refused when checking:
constant arithmetic that leaves 64 bits or divides by zero (L0625: seeds
1131, 1781, 2234) and a store always outside its range (L0724: seeds
1589, 1745, 3955, 4626). The main branch's compiler at 72f5103 refuses them too: the generator, not
the compiler, as in LN-1505. To do: repair them as LN-1505 says.

#### LN-1582: The VM runs 64-bit code about 4% slower since a value may hold 128 bits
- Status: fixed (93474f8, 9fdc6ea, 1013393): the VM chooses 128-bit forms of `Binary`, `Negate` and `CallBuiltin` when it loads the code, so a 64-bit operation asks no question of width; `minimum`, `maximum`, `absolute_value`, division, `rem`, `mod`, shifts and rotations of 64-bit values run on the fast path; an array's dimensions are counted only for a failing index's message
- Source: comparing Advent of Code 2015 day 4 on the VM with main's compiler while building LN-1403, 2026-12-03
- Rules: LN-1403

The VM's value may now be a 128-bit number, so an operation the fast
path doesn't take looks up its width, a store of a whole number takes
either form, and a range check compares in 128 bits. Mining 49,043 MD5
hashes of 2015 day 4 on the VM takes about 3.45 s against main's 3.3 s
(about 4%; it was 10% before the 128-bit handling moved off the fast
path in ff7c20a, when the whole example took 714 s against 603 s, both beside
other runs).
Native code is unchanged: a 64-bit range compiles as before. To do,
when a program's VM speed matters: separate 128-bit opcodes chosen when
lowering, so a 64-bit operation carries no width at all.

Built: the separate opcodes (`Op::WideBinary`, `Op::WideNegate`,
`Op::WideBuiltin`) are chosen when the VM loads a program (`vm::quickened`)
rather than when lowering, so native code, the IR printer and reader,
and the proof checker never see them. Measured the same way, CPU seconds,
the least of 15 runs taken in turn, on a machine shared with other work:
mining 2015 day 4 (MD5, from 560,000) takes 3.17 s with the compiler
before 128-bit numbers, 3.19 s at 4ac9744 (the 4% no longer shows),
3.34 s with main at 3ce5633 (its count of an array's dimensions on every
index, LN-1482, cost about 4%) and 3.27 s on this branch; a loop of
64-bit `mod`, division, negation, `maximum` and `absolute_value` (3
million passes) takes 1.28 s, 1.34 s, 1.41 s and 0.83 s. A built-in call
off the fast path still allocates for its arguments (LN-1749).

#### LN-1749: A VM built-in call allocates a vector for its arguments
- Status: open
- Source: measuring LN-1582, 2026-12-25
- Rules: LN-1582

`Vm::builtin` takes its arguments with `stack.split_off`, a new vector
on the heap for every call of a built-in the fast path doesn't take
(`character_code`, `to_count`, `to_bits32`, text and collection
built-ins), where the VM's operators work on the stack in place. To do,
when a program's VM speed matters: pass `builtins::run` a slice of the
stack and truncate it after, as `fast_builtin` does for `minimum`,
`maximum` and `absolute_value`.

## Consistency audit, 2026-11-29

A check of every doc, the compiler's texts, and the programs against
each other and against the R-table. The programs are clean: `lane
check` passes on all 147 `.lane` files under `projects/` and
`language/examples/` with no naming diagnostic (only `mistakes.lane`,
meant to fail, fails). The problems are in the docs and in the
compiler's own texts. Line numbers are as of commit 9586b6b.

#### LN-1000: The docs give `_ni` as the nullable marker after LN-005 chose one marker last
- Status: fixed (1355b32): LN-005 is built; R82, 4.1, the grammar, the card, `lane help` and the editor grammars give `_i_n`, and L0409's help gives the new name instead of garbling it
- Source: consistency audit, 2026-11-29
- Rules: R82, R70; LN-005, LN-193

LN-005 (decided 2026-11-25) puts one nullable marker last, after the
representation letter (`count_i_n`, `knots_q_n`, `found__flag_n`). It is
not built, and the docs state the old form as the rule without saying
the decision is pending: R82 (design-notes.md:185), 4.1
(design-notes.md:236-238), grammar.md:292 (`unit_part`), and
reference-card.md:99-100, with `_ni` in the card's code at 136, 436-437,
531-538 and 596. `lane help` ("VALUES THAT MAY BE MISSING",
help.rs:388-390) teaches `_ni` too. L0409 rejects the new form, and its
fix-it garbles it: for `n__count_i_n` it suggests `__count_i_ni`. Two
older texts already use the new form, which the compiler rejects:
decision-sheet.md:120 (`speed__metres_i_n`) and
review-2026-11-19-learnability.md:78 (`best__count_i_n`).

#### LN-1001: `.length`, `.size()` and padded text are stated as current after LN-006 and LN-230 to LN-233
- Status: fixed (b4881d8, 1416b3e, 16bc79d, c99d297): R21, R58, R75, R99, 10.3, the card, grammar.md and `lane help` say what is built, and the 3.1 rows are gone; `::` in `use` paths, as the owner chose (2026-11-29), is built and written in R26, R43, grammar.md `ModulePath`, the card and `lane help`: `use local common::parsing`, with the earlier `.` L0300
- Source: consistency audit, 2026-11-29
- Rules: R21, R26, R43, R58, R75, R99; LN-006, LN-189, LN-195, LN-230 to LN-233

LN-006 (2026-11-25) chose `.capacity()` and `.used()`, and `::` for
module names. LN-230 to LN-233 made text its own type with a stored
length, compared by its used characters. None of it is built, and the
spec states the old design as the rule:
- R21 (design-notes.md:124): padded, "compares only at equal lengths".
- R58 (:161) and R75 (:178): `.length` and `.size()`.
- R99 (:202): `x.size()` is an anchor.
- 10.3 (:2722-2749).
- reference-card.md:161.
- R26 (:129), R43 (:146) and grammar.md `ModulePath` (:330) use `.`
  between module names, not `::`. LN-006's status doesn't say whether
  `::` replaces `.` in `use local common.parsing`, which the bakery
  already writes as `tools::compare_routes` (L0889).

Documentation pass (e3ae886, d837166, f9a9625). Done: design-notes.md 3.1 lists
the decision, and the statuses of R21, R58, R75, R99, R26 and R43 say it is
decided and not yet built; section 15 no longer lists it as open. Remains:
the old text of R-rule bodies, 10.3, the card at :161, grammar.md
`ModulePath`, and `lane help`.

#### LN-1002: Ranges and views are written with `to` and `for` after LN-010 chose `a .. b`
- Status: fixed with LN-010 (4430c20): R22, R23, R84, the grammar, the card's code, `lane help` and the lexer's comment on `to` give `a .. b`
- Source: consistency audit, 2026-11-29
- Rules: R22, R23, R84; LN-010, K9

LN-010 (2026-11-26) writes ranges `a .. b` everywhere, "in views and in
declared ranges". K9 (keyword-review.md:355) then reused `to` for
`narrow(raw to dest)` because `..` frees it. In the compiler, `..` is
L0201. The docs give `to` and `for` as the rule:
- R22 (design-notes.md:125), R23 (:126) and R84 (:187).
- grammar.md:371, 726-730 and 817.
- reference-card.md:155, and every range in the card's code.
- `lane help` "RANGES OF WHOLE NUMBERS" (help.rs).
- The lexer's comment on `to` (lexer.rs:220-221) calls it "the word
  ranges no longer need".

Documentation pass (e3ae886). Done: 3.1 and the statuses of R22, R23 and R84
say ranges written `a .. b` are decided and not yet built. Remains: the
range forms in grammar.md, the card's code, `lane help`, and the lexer's
comment on `to` (stage 0 source, left for the compiler work).

#### LN-1003: Fills are written `{ all v }` after LN-482 chose `{ all := v }`
- Status: fixed with LN-482 (a1b1128): the compiler, R42, R56, R113, grammar.md `ListBody`, the card, the design notes, `lane help` and every program write `{ all := v }`; LN-204 points at LN-482
- Source: consistency audit, 2026-11-29
- Rules: R42, R56, R113; LN-482, LN-204

LN-482 (2026-11-26) chose keyed fills, `{ all := value }`. The compiler
rejects that form (L0201), and the docs give the old one:
- R42 (design-notes.md:145), R56 (:159) and R113 (:216).
- design-notes.md:1060 and :2305.
- grammar.md:406-409 (`ListBody`).
- reference-card.md:160 and its code.
- keyword-review.md section 1 (`all` row) and K13 already write
  `{ all := 0 }`.

LN-204 is still "fixed" with `{ all 0 }` and doesn't point at LN-482.

Documentation pass (e3ae886). Done: 3.1 and the statuses of R42, R56 and R113 say
`{ all := v }` is decided and not yet built. Remains: grammar.md
`ListBody`, the card, design-notes.md's examples of `{ all v }`,
`lane help`, and LN-204's pointer to LN-482.

#### LN-1004: The grammar and the card give `not` a binding order that LN-007 removed
- Status: fixed (e3ae886, d837166, be1224e)
- Source: consistency audit, 2026-11-29
- Rules: R14; LN-007

LN-007 (2026-11-25): "no binding order for `not` either: parentheses
whenever `not` is combined with `and` or `or`". The compiler still
accepts `not p and q`. The docs describe a tight-binding `not`:
grammar.md:625-627 (`Unary`) and reference-card.md:214 ("`not x` and
`-x` apply to the one operand after them").

Documentation pass (e3ae886, d837166). Done: 3.1, R14's status and the card say
the decision is parentheses whenever `not` meets `and` or `or`, not yet
built. Remains: grammar.md `Unary`, and the compiler still accepts `not p
and q`.

Stage 0 pass (be1224e). Done: `not p and q` is L0301; grammar.md's
`Expression`, `Chain`, `OtherChain`, `NotOperand` and `PlainOperand` (and
their header forms) say an operand of `and` or `or` doesn't start with
`not`; R14 and the card say it is built.

#### LN-1005: Returns inside nested contexts are shown as normal after LN-483
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R7, R9, R47; LN-483

LN-483 (2026-11-26) chose one return point, after the guards. It is not
built, and nothing in the spec mentions it:
- R7 (design-notes.md:110), R9 (:112) and R47 (:150) list `return` as
  an ordinary way to end an arm.
- reference-card.md:186-195: `clamped__metres_f` returns from inside
  the arms of an `on compare`.
- reference-card.md:332: "or `return`".

Documentation pass (e3ae886). Done: 3.1 and the statuses of R7, R9 and R47 say
one return point is decided and not yet built. Remains: the card's
example at :186-195 and its "or `return`" at :332.

#### LN-1006: Package-level variables are presented as part of the language after LN-545 removed them
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R22, R53; LN-545

LN-545 (2026-11-26): "no `global`; package-level variables are
removed". The compiler accepts them; its L0911 explanation and `lane flow` say
they are "being removed" (diag.rs:1486, flow.rs:849). The docs teach them as current:
- R22 (design-notes.md:125): "module-level variables declare it
  explicitly".
- design-notes.md:636-637 (4.7), :1070 and 7.3 (:2166).
- grammar.md:333 and :340-341 (`ModuleVariable`).
- reference-card.md:126-127 and :156-158: "A file-level `variable` ...
  any procedure may assign it".
- `lane explain L0607`: "including global names".

Documentation pass (a3c597e, e3ae886). Done: 3.1, R22's status and 7.3 say
package-level variables are removed by decision and not yet built, and
R53 no longer points at them. Remains: 4.7 (:636-637), grammar.md
`ModuleVariable`, the card's :126-127 and :156-158, and `lane explain
L0607` (stage 0 source).

#### LN-1007: The rule for literals in expressions is stated as it was before LN-317
- Status: fixed (1b81c37): R108, the card, `lane help` and the programs follow LN-317 and LN-1144. Before: open
- Source: consistency audit, 2026-11-29
- Rules: R108; LN-317, LN-188

LN-317 (2026-11-25): "only `0` is unitless; every other literal in an
expression carries its name, e.g. `1__count_i`". R108
(design-notes.md:211), reference-card.md:109 and `lane help` ("NUMBERS
HAVE NAMES") still allow bare `1`, `-1` and `1.0f`. design-notes.md:2042-2044
calls LN-317 open. `proposals/array-operations.md`:38-39 follows LN-317.

Documentation pass (e3ae886, f9a9625). Done: 3.1, R108's status and 5.x's
sentence on `1` say every literal but `0` carrying its name is decided and
not yet built. Remains: the card's :109, `lane help` ("NUMBERS HAVE
NAMES"), and the programs' bare `1`.

#### LN-1008: The case rules contradict each other across R31, R79, R93, LN-003, the card and the compiler
- Status: fixed (058b8aa): R31, R79, R93, R95, 4.2, section 8, the grammar, the card and the compiler give LN-003's rule; record values are lower everywhere, and named text types are Capitalized_Words (L0906 warns, L0819 no longer refuses capitals); R31 and the grammar cite L0906; the decision sheet notes that K2 superseded its answer
- Source: consistency audit, 2026-11-29
- Rules: R31, R79, R80, R93; LN-003, K2; L0819, L0901, L0902, L0906

**Record variables.**
- R31 (design-notes.md:134): constants UPPER, "everything else lower
  snake_case".
- R93 (:196): "Capitals are reserved for fixed values".
- R79 (:182), 4.1 (:243) and section 8 (:2407-2421): a record variable
  is written with capitals, `Front__Wheel_State`.
- LN-003 (decided 2026-11-25) and K2: every constant UPPER; variables,
  record variables included, lower case.
- reference-card.md:103: "a record value *may* be `Here__Point`".
- The compiler accepts both, warns on neither, and its own L0409 help
  shows `front__wheel_state`.
- The programs split about 1,994 lower against 1,602 capitalized, and
  the docs mix both in one example (design-notes.md:2399-2405,
  grammar.md:467-468, reference-card.md:504-506).
- A capitalized nullable record has no documented spelling:
  `Q__Point_n` warns L0902, while `Gift__Compound_Reading_N` passes
  (2015 day16.lane:68).

**Type names.**
- reference-card.md:104 and LN-003: types are `Capitalized_Words`.
- The compiler requires named text types in lower case (L0819), as
  R95's `type wire_name` and every recipe write them.
- keyword-review.md:35 shows `type Name is text[40];`, which L0819
  rejects.

**Rules and codes the docs leave out.** L0906 (records, choices and
outcomes Capitalized) is in no R-rule, and grammar.md:271-273 cites
only L0901 and L0902.

decision-sheet.md:81-97 records LN-003's answer as "A", which is UPPER
only for compile-time constants. LN-003's status and K2 say every
constant is UPPER. K2 (2026-11-27) is the latest.

#### LN-1009: The concurrency text predates the decisions LN-500 to LN-511
- Status: fixed (f9a9625, a3c597e, e3ae886)
- Source: consistency audit, 2026-11-29
- Rules: R53; LN-500 to LN-511, LN-072

- R53 (design-notes.md:156) and 7.3 (:2158-2162) keep state "in locals
  of a task's never-ending top-level context" and share it through
  "channels or protected objects". LN-500 made a task a step procedure,
  and LN-502 refused protected objects.
- 11.1 (:3243-3268) is headed "Tasks, channels, and protected objects
  (proposed)". It describes fixed priorities and leaves logical time to
  the owner, which LN-503, LN-505 and LN-506 decided.
- 11.4 (:3336) and 12.3 (:3475) use `within`, which LN-510 refused.
- `proposals/concurrency-and-timing.md`:3 says "Nothing here is decided
  or built".

Fixed (a3c597e, e3ae886, f9a9625): R53, 7.3, 11.1 (now "Tasks, channels, and shared
values (decided, not yet built)"), 11.4 and 12.3 give the decisions of LN-500
to LN-511 and no longer mention protected objects or `within`; the
proposal's status line says decided, not built.

#### LN-1010: Keyword-review answers K5, K6, K10 and K11 are not in the register, and the docs give the old forms
- Status: fixed: K10 (LN-1140, 6f89c65), K5 (LN-1141, a8f444c), K6 (LN-1142, 3658d12) and K11 (LN-1143, a67cccc) are registered and built
- Source: consistency audit, 2026-11-29
- Rules: R23, R45, R80, R93, R122; K5, K6, K10, K11; LN-301, LN-527

The owner answered these on 2026-11-27 (keyword-review.md:272-394).
None has a findings entry or a build, and the docs give the old forms:
- **K5**: `encoding Head_Status exit_code { ... }`, type first, no
  `of`. Still `encoding exit_code of Head_Status` in R23
  (design-notes.md:126), R80 (:183) and R122 (:225), grammar.md:781,
  reference-card.md:54 and 460-467, `lane help`, and the lexer's comment
  on `encoding`. LN-301 is "fixed" with the old order.
- **K6**: retire `out`. It is still in `KEYWORDS` (lexer.rs:181) and in
  grammar.md:154-157 (`reserved_word`).
- **K10** (fixed, LN-1140): the entry point is `main`, with the bakery key `main:`. R45
  (:148), reference-card.md:23, 88 and 592, the bakery (`start:`,
  LN-527, built a few hours before K10) and `lane help` say `start`.
- **K11**: words are reserved only in their own kind of file. R93 (:196)
  and grammar.md:141 say every keyword is reserved everywhere. The
  proof-line words are reserved everywhere in `KEYWORDS`. LN-512
  (2026-11-28) applies K11 to the concurrency words.

keyword-review.md section 1 also still reads as the current word list,
and is out of date:
- it counts 61 words, and the lexer has 62;
- it says `compare` is "Not built", and `lib` "not implemented yet";
- it shows an encoding member as `NAME is 0` and a bit field as `0 is
  bits[...]`, where both are written `:=` now (L0836).

Documentation pass (e3ae886, f9a9625). Done: 3.1 lists K5, K6 and K11 as decided
and not yet built, R93's status says so, and keyword-review.md section 1
counts 62 words, lists `delta`, and no longer says `compare` or `lib` is
unbuilt. Remains: the encoding word order in R23, R80, R122, grammar.md,
the card, `lane help` and the lexer's comment; `out` in `KEYWORDS`; K10
(`main`), which belongs to the naming work; LN-301's status.

#### LN-1011: Whether `as` exists: R119 renames imports with it, LN-248 refused the word
- Status: fixed (69ec387), built as LN-668 (functions, procedures and constants; a type is LN-1340); decided (owner, 2026-11-30): (a) an imported item may be renamed with `as` on its `use` line (`use local common::parsing { text_span as span };`); LN-248 refused `as` only in holes. Two versions of one package are already settled by LN-470: refused, or a second copy under its own name via `copy_of`; `as` resolves a name the two copies share
- Source: consistency audit, 2026-11-29
- Rules: R27, R119; LN-200, LN-248, LN-668, K15

Two readings:
- **(a) `as` renames imports.** LN-200 (2026-11-20) says "`use … { X
  as Y }` renames freely". R119 (design-notes.md:222) says so too, and
  LN-668 (open) is to build it.
- **(b) There is no `as`.** LN-248 (2026-11-25): "no `as` and no format
  keywords". keyword-review.md section 4 lists "`as` and the format
  words: refused (LN-248)". K15(b) dismisses `x as row` because "`as`
  was rejected".

LN-248 was asked about formats, so (b) may mean only "no `as` in
holes". The register should say which.

#### LN-1012: Whether loops are named `loop_`: R39 requires `context_`, the prover proposal writes `loop_`
- Status: fixed (3479fe9, 76eb862), as decided (owner, 2026-11-29): (a) a context that loops is named `loop_` (`loop_find`); a context that doesn't loop keeps `context_`. A context loops when a `restart` names it, from any of its arms or from a context inside it, whatever its form (`if`, a plain block, a for-each, `on`); the wrong prefix is L0307, whose help gives the right name, and neither prefix is L0401. R39, R77, 6.1, the grammar, the card, `lane help`, `lane explain`, the editors, and the prover, concurrency, hardware and array-operations proposals say so; every program is migrated. Open choices: LN-1383 (a for-each that never restarts) and LN-1385 (`loop__count_i`); `.restarts()` of a context that doesn't loop is LN-1384
- Source: consistency audit, 2026-11-29
- Rules: R7, R39; LN-311

Two readings:
- **(a) Loops are named `loop_`.** LN-311 is "decided in principle
  (2026-11-20): loops are marked at the head (`loop_` names) ...
  revisit later". `proposals/prover.md` is marked decided and built,
  yet :49 lists "looping contexts named `loop_` (LN-311)" and its code
  uses `loop_add` (:504-508), `loop_euclid` (:537-543) and `loop_x`
  (:554, :1258). L0401 rejects these.
- **(b) Every context is named `context_`.** R39 (design-notes.md:142),
  decided and implemented, says so, and so does the compiler.
  `proposals/array-operations.md`:46 keeps `context_` "if LN-311's
  `loop_` names are built".

`loop_` also appears in code in:
- `proposals/concurrency-and-timing.md`:36, 360, 447 and 819;
- `proposals/hardware-and-calibration.md`:956, 1144 and 1225;
- decision-sheet.md:266, as `loop_find` with the old `-- variant`.

#### LN-1013: An `index` unit (LN-011) against `count` as the one built-in unitless unit (LN-471)
- Status: fixed (0eb7f65, 3a2ea27): `index` is a built-in reading of `count`; `first`, `last`, `find`, `find_last` and `index_of` give one, and a position held in an `index` value is its own anchor (`x[at__index_i + 1__count_i]`); `first` stands anywhere (LN-1390); every found position is held in an `__index_i` name (LN-1391). Before: decided (owner, 2026-11-29): (b) two built-in units: `count`, a difference (how many), and `index`, an absolute position; as R101's readings and differences, index minus index gives a count, index plus or minus a count gives an index, and index plus index is an error
- Source: consistency audit, 2026-11-29
- Rules: R44, R96, R99; LN-011, LN-471

Two readings:
- **(a) `count` is the only built-in unitless unit.** LN-471
  (2026-11-21) ships `count` as "the language's one built-in unitless
  unit, so built-ins like `.size()` and `find` have a unit". R96
  (design-notes.md:199) lists the built-in units with no `index`.
- **(b) There is also an `index` unit.** LN-011 (2026-11-25, sheet
  answer B) adds an `index` unit for positions, so `find` and
  `index_of` would give it, and it would have to be built in.

R44 (:147) and R99 (:202) still give positions in `count`. `index`
is L0710 today.

#### LN-1014: R4 requires declared operations, but its tracking entry LN-070 is wontfix
- Status: decided (owner, 2026-11-30): (b) as built: units are checked by their dimensions automatically, and a result must land in a declared unit; declared operations and quantity kinds are not part of Lane (LN-070), and R4 is rewritten to say so
- Source: consistency audit, 2026-11-29
- Rules: R4; LN-070

Two readings:
- **(a) Declared operations are still to come.** R4
  (design-notes.md:107) is "Decided": arithmetic between types must be
  declared (`distance / duration gives speed`), and an undeclared
  operation is a compile error. Its status says "declared operations
  and quantity kinds not yet (LN-070)".
- **(b) Declared operations are dropped.** LN-070 is "wontfix
  (2026-11-26): telling apart quantities that share a unit is the
  developer's job, through naming". That would retire declared
  operations, and with them R4's first half.

Section 15 item 13b (:4678-4682) still lists LN-070 as open.

#### LN-1015: R-table statuses cite settled entries as still open
- Status: fixed (a3c597e, 9abf66c)
- Source: consistency audit, 2026-11-29
- Rules: R1, R20, R41, R47, R70, R77; LN-002, LN-008, LN-009, LN-012, LN-066, LN-075

- R1 (design-notes.md:104) says "exact name grammar open (LN-002)", and
  4.1 (:257-261) has an "Open:" paragraph. LN-002 was decided
  2026-11-20. The module doc in names.rs:3-6 gives a third version:
  "the last word before `__` is the recipe type", with a singular unit
  `metre_per_second`, against 4.1, R44 and R74.
- R41 (:144) says "Proposed (LN-075)". LN-075 and LN-528 are decided,
  and the `lints` block is read.
- R47 (:150) says "The dispatch-header alternative is open (LN-009)",
  and so does 6.1 (design-notes.md:1927-1929). LN-009 is wontfix (retired).
- R77 (:180) says "the bound for never-ending contexts is open
  (question 20) (LN-012)". 6.1 (:1922-1926) says "Variant syntax is
  open". LN-012 is decided and built (`-- decreases`, L0955).
- R70 (:173) says "Decided; implemented" for all four letters, but
  `_r` is not built (reference-card.md:99, design-notes.md:693; LN-066
  is decided "build"). The compiler accepts `_r` names and arithmetic
  with no error: `variable g__count_r := 0; g__count_r := g__count_r +
  1;` checks and runs, with no rational semantics. Only a hole refuses
  it (L0860).
- R20 (:123) is implemented, but the lexer's comment on `compare`
  (lexer.rs:275) says "the construct is not implemented in stage 0
  yet".

Documentation pass (a3c597e). Done: R1, R41, R47, R70 and R77, 4.1's "Open:"
paragraph, and 6.1 now say what is built, decided or retired. R70 says
`_r` is decided and not built. Remains (stage 0 source): the module doc in
names.rs:3-6, and the lexer's comment on `compare` (lexer.rs:275).

Stage 0 pass (9abf66c). Done: names.rs's module doc follows 4.1
(plural units, the letter, `_n` last, a collection's kind), and the
lexer's comment on `compare` gives the `on compare(a, b)` head.

#### LN-1016: Section 15 and 6.1 of the design notes list settled questions as open
- Status: fixed (a3c597e, e3ae886, f9a9625)
- Source: consistency audit, 2026-11-29
- Rules: R12, R59; related LN-186

Section 15 (design-notes.md:4604-4724) lists as open what the register
has settled:
- **Opening list.**
  - `return … if` (LN-042, fixed).
  - "the stage 0 VM copies each argument" (LN-112), where 13.7 says it
    shares them.
  - Case-insensitive collisions (LN-004, decided).
  - `read_file` treated as pure (LN-015, decided).
- **Numbered items.**
  - Item 1: LN-066, decided "build".
  - Item 3: LN-002, decided.
  - Item 4: LN-067, decided.
  - Item 7: LN-009, wontfix.
  - Item 8: LN-039, decided.
  - Item 9: "the default shown form (LN-626)", now a duplicate of the
    fixed LN-960.
  - Item 11: LN-190, decided as R111.
  - Item 12: LN-028, decided.
  - Item 13a: LN-058, decided.
  - Item 13b: LN-070, wontfix; see LN-1014.
  - Items 15-19: LN-019, LN-017, LN-018, LN-015 and LN-016, all decided.
  - Item 20: "Mandatory `variant`" (LN-012), decided and built as
    `-- decreases`; `variant` is the superseded word.
  - Item 26: LN-073, decided.
- **Elsewhere in the design notes.**
  - 6.1 (:1922-1929) has the variant and the dispatch header, as in
    LN-1015.
  - 12.1 (:3402) leaves LN-546 and LN-551 open, but both are decided.
  - :4387 says "LN-198 proposes", but LN-198 is decided.

LN-186 ("stale text in the design notes", open) names some of these.

Fixed (a3c597e, e3ae886, f9a9625): section 15 now holds only questions whose entry is
open or needs a decision (it keeps its item numbers, so references hold);
6.1, 12.1 and the other places named above say what is decided.

#### LN-1017: Certification section 6 lists decided questions as open decisions
- Status: fixed (8e35926, d837166)
- Source: consistency audit, 2026-11-29
- Rules: R106; LN-143, LN-144, LN-146 to LN-151, LN-012

certification.md:974-1072 ("Open decisions for the owner") still lists
D2 and D4 to D9 as open:
- D2 to D9 are decided (LN-144, LN-146 to LN-149, LN-151), and D8
  (LN-150) is fixed.
- D2's text recommends (a), but LN-144 decided otherwise.
- D4's text recommends (a), but LN-146 chose "both".
- D7 (:1050-1058) says the bound is "not built", but LN-012 is built.

certification.md:452 also describes R51 as "changes only as
statements". R51 is retired: the shortcuts are gone, not confined to
statements. :453 and :546 cite L0114, which is retired, as a live
control.

Fixed (8e35926, d837166): certification.md section 6 is now "Decisions the owner
has made", D1 to D9 each with what was chosen; the references to open
questions 15, 18 and 20 are gone; R51 is described as retired and L0114 is
no longer cited; section 7 says which of D2 it follows.

#### LN-1018: The card and the design notes say what the compiler doesn't do, on effects and on flags
- Status: fixed (e3ae886, d837166, fc0951f, fe94f98)
- Source: consistency audit, 2026-11-29
- Rules: R37, R63, R17; LN-015, LN-201, LN-144

**Effects.** LN-015 and LN-201 (2026-11-26) decided that every
outside-world built-in, reads included, is procedure-only. The docs
disagree with each other and with the compiler:
- reference-card.md:432 says "Only procedures read input". The compiler
  accepts `read_file`, `file_length` and `argument_count` in a function.
- design-notes.md:4395-4396 says functions may call `argument`.

**Flags.** LN-144 (2026-11-25) decided that `xor` works on flags, and
that `==` and `!=` between flags, or against `true` or `false`, are
errors.
- design-notes.md:1651 says `xor` acts logically on flags.
- reference-card.md:225 says "not `xor` of flags, L0834", which is what
  the compiler does.
- The compiler accepts `p__flag == true`.

**Set keys.** design-notes.md:3014-3016 says set items and map keys
can't be `_q` (L0821). The compiler and L0821's own message refuse only
`_r` and `_f`, as LN-033 ("exact keys only") implies: `_q` is exact,
and a `_q` collection gets L0310, "not yet".

Documentation pass (e3ae886, d837166). Done: the card and notes say reads are
procedure-only by decision and stage 0 still accepts them in functions; `xor` on
flags and `==` are described as decided and not yet built; set keys say `_q`
is exact (L0310 for a `_q` collection). Remains: the compiler accepts
`read_file`, `file_length` and `argument_count` in a function, `p__flag ==
true`, and refuses `xor` on flags (stage 0 source).

Stage 0 pass. Effects: fixed (fc0951f): a read in a function is L0622,
and the card and notes say so. Flags: fixed (fe94f98): `xor` of flags
works, `p__flag == true` and `a__flag != b__flag` are L0838, and R19, 4.8,
5.8 and the card say so. Remains: nothing on effects or flags; set keys
were fixed in the documentation pass.

#### LN-1019: R42 says every array declaration has an initializer; R112, 4.7 and the compiler allow none
- Status: fixed (e3ae886, f9a9625)
- Source: consistency audit, 2026-11-29
- Rules: R42, R112

R42 (design-notes.md:145) says an array declaration gives "an explicit
size and a complete initializer", and 10.1 (:2476) says the same. R112
(:215) and 4.7 (:638-641) allow a local "with sizes" and no value, and
`variable a__count_i[3] range 0 to 9;` checks clean.

Fixed (e3ae886, f9a9625): R42 and 10.1 say a declaration with a value gives a
complete initializer, and a local may have no value (R112).

#### LN-1020: Design-note examples the compiler rejects: `_q` values with no delta, and others
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R22, R85, R108; L0303, L0720, L0809, L0851, L0406, L0819, L0821

- 4.7 (design-notes.md:631-632): `constant VNE_AIRSPEED__KNOTS_Q :=
  250;` and `variable indicated_airspeed__knots_q := 0;` have no delta
  (L0303), and the variable has no range (L0720).
- 10.1 (:2473): `variable history__volts_q[64] := { all 0 };` has no
  delta.
- Section 8 (:2391-2405):
  - `record Wheel_State` has `_q` fields with no delta and
    `history__count_i[8]` with no range;
  - `:= 3` breaks R108 (L0851);
  - `Front_Left__Wheel_State.braked__wheel_state(2000);` is the method
    statement R85 forbids (L0809).
- decision-sheet.md:518-519 and keyword-review.md:260, 263 and 341-343:
  collections of plain `text` (`names__text_queue`,
  `files__text_queue`, `commands__text_channel`) are L0821, "text needs
  a length".
- keyword-review.md:35: `type Name is text[40];` is L0819.
- editors/README.md:33: `INPUT_CAPACITY` has no unit (L0406). Line 21
  of the same file has `INPUT_CAPACITY__COUNT_I`.

Documentation pass (e3ae886, f9a9625). Done: the `_q` examples in 4.7 and 10.1, the
record in section 8 (deltas, ranges, no method statement, no bare `3`),
keyword-review.md:35 (`type name is text[40];`) and editors/README.md:33.
Remains: the collections of plain `text` in decision-sheet.md:518-519 and
keyword-review.md:260, 263 and 341-343, which are quoted in options.

#### LN-1021: Diagnostic codes the docs and `lane explain` describe that no check emits, and one emitted with no explanation
- Status: fixed (d837166, 9abf66c)
- Source: consistency audit, 2026-11-29
- Rules: R47, R67; L0503, L0955, L1005, L1007

- **L0955** is emitted (ranges.rs:6307, native/certify.rs:410), and
  reference-card.md:368, design-notes.md:1301 and :3385 cite it. It has
  no entry in `EXPLANATIONS`, so `lane explain L0955` answers "unknown
  error code" and exits 64.
- **L0503** ("Branch can fall off its end") is cited by
  reference-card.md:332. No check emits it: an arm of `if` or `on` that
  falls off its end gives L0502.
- **L1005** ("No guard true (run time)") is never emitted. Its
  explanation calls a context where no arm is true an error, but R47
  says such a context is skipped.
- **L1007** ("Input too large (run time)") is never emitted.

Documentation pass (d837166). Done: the card no longer cites L0503 and the
notes say L0502 only. Remains (stage 0 source): an `EXPLANATIONS` entry for
L0955, and L1005 and L1007, which no check emits.

Stage 0 pass (9abf66c). Done: `lane explain L0955` explains a loop
with no bound and no measure. L1005 is kept and documented: it names the
stop after an `on`, which the back end leaves out and a native listing
lists among the omitted checks; its text now says an `if` context with no
true arm is skipped (R47). L1007 is removed: a file too long for its
array stops with L0620.

#### LN-1022: Stale or wrong compiler texts: `lane help`, `lane explain`, messages and comments
- Status: open: only L0409's list of names with no letter remains (naming code, left to the rename)
- Source: consistency audit, 2026-11-29
- Rules: R26, R74, R75, R86, R13; L0101, L0413, L0720, L1012

- **`lane help`**, help.rs:69: "Whole numbers are 64-bit in a native
  program (the VM uses 128 bits)". R86 says every engine holds 64 bits,
  and the VM stops a 64-bit overflow with L1009.
- **`lane explain` texts.**
  - L0413 (diag.rs:516) suggests `requires name.length == 16;` without
    `-- `, a form the compiler rejects (L0217). R75 writes `-- requires`.
  - L1012 (diag.rs:1376-1378) says "the stage 0 interpreter handles
    whole numbers only. Fixed-point support comes with recipe files",
    but fixed point is built.
  - L0101 (diag.rs:223) writes the unit `__microsecond` in the
    singular, against R74.
  - L0413, L0905, L1005 and L1090 have runs of spaces in mid-sentence,
    where a line was continued without a trailing `\`.
  - L0409 lists flags, characters, text and bit patterns as taking no
    letter. R70 adds records and choices, and the compiler also treats
    `byte` so; R70 leaves `byte` out.
- **Messages.** L0720 calls a fixed-point value "a whole number"
  (ranges.rs:5746): "`indicated_airspeed__knots_q` is a whole number, so
  a module-level variable declares its range".
- **A comment on `lib`.** lexer.rs:246 says `lib` is "not supported
  yet", and R26 says `lib` imports are built. The comment on `compare`
  is in LN-1015.

Stage 0 pass (9abf66c). Done: `lane help` says whole numbers are 64
bits on the VM too (L1009); L0413 writes `-- requires`; L1012 says a
decimal is fixed point or a float and the checker refuses it elsewhere
(L0305); L0101 writes `__microseconds`; L0413, L0905, L1005 and L1090
have no runs of spaces; L0720 calls a `_q` name a fixed-point number;
the lexer's comment on `lib` says it is built. Remains: L0409's list,
which lives in the naming code.

#### LN-1023: Superseded text in the Advent of Code README and the proposals' status lines
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R101, R122; LN-096, LN-230 to LN-248, LN-500 to LN-511, LN-573

**Advent of Code 2016.** projects/advent-of-code/2016/README.md:53 and
:62 describe the units as `floor_numbers is point of floors` and
`ip_addresses is point of addresses`. The recipes say `is reading of`,
and `is point of` is L0850.

**Proposals' status lines.**
- `proposals/text-formatting-and-programs.md`:3 says "Nothing here is
  decided or built". LN-230 to LN-248 are decided, and holes and formats
  are built.
- `proposals/concurrency-and-timing.md`:3 says the same, and LN-500 to
  LN-511 are decided (see LN-1009).
- `proposals/array-operations.md`:6 pointed at "LN-680 to LN-692",
  but there is no LN-692 (corrected to LN-691 in the audit's commit). It
  also says "The decisions it asks for are at the end", although they
  are decided.

**Superseded names in the proposals.**
- `proposals/hardware-and-calibration.md`:509, 534, 569-592, 628 and
  1452 name devices `control__timer_control_register`. LN-573 chose the
  ending `_device`.
- `proposals/text-formatting-and-programs.md`:926, 976, 995, 1008,
  1023-1039, 1199 and 1368 give start procedures a `__count_i` status
  (`head_status__count_i`). R122 makes a status a choice.

Documentation pass (f9a9625). Done: the 2016 README says `is reading of`;
the status lines of the text-formatting and concurrency proposals say what
is decided; the hardware proposal says `_device` (LN-573). Remains: the
text-formatting proposal's examples still give start procedures a
`__count_i` status (a note at its top says R122 replaces it).

#### LN-1024: The findings register's summary is out of date
- Status: fixed (ea81536)
- Source: consistency audit, 2026-11-29
- Rules: none

**The summary table.** findings.md:51-73 says "the total row is
current": 537 entries, 215 open, 61 decision needed, 88 decided, 166
fixed, 7 wontfix. The register holds 606 entries before this section:
- 231 open;
- 16 decision needed;
- 128 decided;
- 221 fixed;
- 8 wontfix;
- 1 deferred;
- 1 duplicate.

"No entry is a duplicate yet" (:75) is false: LN-626 is a duplicate of
LN-960.

**"Decisions needed, by impact"** (:77-140) lists 60 entries, and none
of them is still `decision needed`: 40 are decided, 13 fixed, 3
wontfix, and 4 open.

**Duplicates not marked.**
- LN-180 (open, "Regular expressions", a coreutils blocker) is the
  point LN-476 decided.
- LN-015 and LN-201 have the same title, point and decision.
- LN-195 and LN-230 have the same decision text.

Fixed (ea81536): the summary is recounted from the entries, as a table by area and status, and the stale "by impact" list is gone (decision-sheet.md is the list). The three duplicate pairs named above (LN-180 and LN-476, LN-015 and LN-201, LN-195 and LN-230) are noted here and are still marked as they were: LN-180 stays open until regular expressions are built, and the other pairs carry the same decision.

#### LN-1025: The hardware proposal's bit encoding still writes raw codes in decimal after LN-985
- Status: fixed (f9a9625)
- Source: consistency audit, 2026-11-29
- Rules: R23, R61, R80; LN-985

LN-985 (fixed, fc3f0e6) writes a bit encoding's raw codes in binary or
hex, and the design notes, the card and the grammar now follow it.
`proposals/hardware-and-calibration.md`:436-441, `encoding
timer_control of Timer_Mode`, still writes `ONE_SHOT__TIMER_MODE := 0,`
to `null := 3,`, which the compiler now rejects.

Fixed (f9a9625): the hardware proposal writes the raw codes in binary.

#### LN-1026: "module" and "library" wording remains after LN-473 chose "package"
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R26, R43; LN-473

LN-473 (2026-11-26) chose one word, "package", and dropped "library"
and "module". The old words remain:
- R26 (design-notes.md:129) and R43 (:146);
- the 13.3 heading, "Modules and imports" (:3843);
- about 56 more uses in the design notes and 7 in grammar.md;
- `lane help`'s "MODULES" section.

Documentation pass (8e35926). Done: "module" and "library" are now "package" in
the design notes (including the 13 heading), grammar.md prose, the card,
certification.md, self-hosting.md, keyword-review.md and the proposals
except bakery.md. Remains: `proposals/bakery.md` section 5 (it argues for
"module"), decision-sheet.md, the reviews and findings text, the READMEs
under projects/ and language/stage0/src/native/, the grammar's
`ModulePath` and `ModuleVariable` names, and `lane help`'s "MODULES".

#### LN-1027: The bakery's built-in keys are names that break R70 and R96
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R70, R96; 4.1

`memory__mebibytes` and `stack__kibibytes` are numbers with no
representation letter, in units no recipe declares, though R96 says Lane
ships none. The compiler hard-codes them (bakery.rs:714, :718), beside
plain keys such as `places`, `width` and `nesting`. They appear at:
- design-notes.md:108, :2007, :3680-3681 and :3785-3786;
- grammar.md:925;
- `proposals/bakery.md`:236, 545-553, 634 and 682.

`proposals/hardware-and-calibration.md` adds `size__kibibytes`,
`size__bytes`, `offset__bytes` and `width__bits` in the same style.

#### LN-1028: Rule text and the card use placeholder names and prose formulas that break the rules
- Status: open
- Source: consistency audit, 2026-11-29
- Rules: R1, R14, R74, R80; LN-480

**Placeholder names.** The R-table and the card write sketches with
bare names that L0406 would reject, and never say that these are
placeholders:
- in the R-table, 35 instances, for example `q := q.add(x);` (R92),
  `grid := step(grid);` (R37) and `(x > LIMIT)` (R106);
- in the card, 64 instances, for example `m[key] := v;`,
  `grid := grid + 1;` and `x.f(a);`.

A card-only writer took the card's `x__x` pattern for a name, and got L0409
(`projects/examples/pid-controller/WRITING-LOG-2.md`:20).

**Shortened members.** reference-card.md:480-482 and
design-notes.md:1711-1729 shorten choice members to
`LEAST_SIGNIFICANT_FIRST` and `ZERO_IS_LEAST_SIGNIFICANT`.

**A formula that breaks R14.** reference-card.md:483 and
`lane explain L0321` write the DBC position as
`8 * (s / 8) + 7 - s mod 8`, which mixes operators without
parentheses.

**Units.** R74's one plural spelling per unit isn't checked:
- the recipes declare singular units, `unit id;`
  (advent-of-code/2016/aoc2016.recipe:6) and `unit code;`
  (2015/aoc2015.recipe:29);
- the PID recipes spell "per metre(s)" two ways, `newtons_per_metre`
  and `newtons_per_metres_per_second` (pid_controller.recipe:9-11).

Documentation pass (e3ae886, f9a9625). Done: the R-table and the card say their
bare-name sketches are placeholders; the DBC formula is parenthesized in the
notes and the card. Remains: `lane explain L0321`'s formula (stage 0
source), the shortened member names in prose, and the unit spellings in the
recipes.

Stage 0 pass (9abf66c). Done: `lane explain L0321` writes the card's
`((8 * (s / 8)) + 7) - (s mod 8)`. Remains: the shortened member names in
prose, and the unit spellings in the recipes.

#### LN-987: A binary32 program has no dimensionless binary32 float
- Status: decided (owner, 2026-11-29): (a) a recipe may give `count` alone a width, `unit count float 32;`, for every file that reads it; to be stated in the docs (design notes 4.3 and 5.1, the card)
- Source: building LN-620, 2026-11-28
- Rules: R59, R74, R96; related LN-620, LN-901

A float's width is its unit's (`unit volts float 32;`, LN-620), but
`count` is built in and no recipe declares it, so a `count` float is
always binary64. A dimensionless unit of its own (`unit gain is count
float 32;`) is a second spelling of `count` (L0711, R74). So a binary32
program can't name a plain binary32 number: `v__volts_f * GAIN__COUNT_F`
mixes binary32 and binary64 (L0899), and a quotient of two binary32
values in one unit, which is `count` (LN-901), can't be stored without
the binary32-into-binary64 rule refusing it. A literal still works
(`v__volts_f * 0.5f` takes binary32), and so does a scaled unit
(`unit percent equals 1/100 * count float 32;`). Options: (a) a recipe
may give `count` alone a width, `unit count float 32;`, for every file
that reads it; (b) allow a dimensionless unit that differs from `count`
only in width (`unit gain is count float 32;`), an exception to R74;
(c) a `count` float takes the width of what it meets, as a literal
does, which a stored value can't, since its width must be known where
it is stored. Ada gives each type its own precision, so a dimensionless
`type Gain is digits 6` is ordinary; C and Rust have no units.
Recommended: (a): one place, as LN-620 intends.

#### LN-1140: The entry point is the main procedure, `main:` in the bakery (K10)
- Status: fixed (6f89c65): a program block's key is `main:` (`start:` is L0883 with the new key in its help); the command line's flag is `--main` (`--start` exits 64 and names it); messages, `lane help`, `lane explain`, R45 and the docs say "main procedure"; every bakery, script and program comment is migrated
- Source: keyword review K10 (owner, 2026-11-27); consistency audit (LN-1010)
- Rules: R45, R27; LN-527, LN-007

`start` had two meanings: it opens a context, and it named a program's
entry point (the "start procedure", the bakery key `start:`). K10 keeps
`start` and `end` for contexts and calls the entry point the main
procedure, with the bakery key `main:` (`main: run__flight_log`), as C,
Rust and Ada call theirs `main`. Unlike C, no procedure is the main one
by its name: the bakery or the command line names it, so a project of
many programs (coreutils) keeps one main procedure per file, each named
after its program.

K10 doesn't say what the command line's `--start` becomes. It is built
as `--main`, so that the flag and the bakery key are one word, and the
old flag is refused rather than kept as a second spelling (R27). The
owner may prefer another flag.

#### LN-1141: An encoding names its type first (K5)
- Status: fixed (a8f444c, 9bbadda): `encoding Head_Status exit_code { ... }` and `encoding Wheel_Speed chassis_can { ... }`, the type first and no `of`; the order before, `encoding exit_code of Head_Status`, is L0235, whose help gives the new order; every recipe, test program, `lane help`, R23, R80, R122, the grammar, the card and the lexer's comments are migrated; LN-301 is superseded
- Source: keyword review K5 (owner, 2026-11-27); consistency audit (LN-1010)
- Rules: R23, R27, R80, R122; LN-301, LN-207

LN-301 built the encoding as `encoding exit_code of Head_Status`, and left
the word order open. K5 chose the type first, with no `of`, so `of` keeps
one meaning (`reading of`, R27). The use site, `encoded(value,
exit_code)`, still names the boundary last. Ada names the type first too
(`for Head_Status use (Success => 0);`); C and Rust number the enum
itself.

#### LN-1143: Words are reserved only in their own kind of text (K11)
- Status: fixed (a67cccc): `KEYWORDS` gives each word a scope (`lane keywords` prints it): the proof-line words (`requires`, `ensures`, `decreases`, `invariant`, `recursion`, `derives`, `from`) are keywords only inside a proof line, in stage 0's and stage 1's lexers, and names elsewhere (a record may be called `Invariant`; `requires` before a signature's `{` without `-- ` is still L0217); the bakery's scheduling words and `channel` and `shared` are listed as planned with their scopes (LN-512); VS Code and Vim colour proof words only in proof lines (Notepad++ can't); R93, grammar.md (`source_keyword`, `proof_keyword`) and the editors follow
- Source: keyword review K11 (owner, 2026-11-27); LN-512; consistency audit (LN-1010)
- Rules: R27, R93; LN-206, LN-512, LN-096

R93 reserved every keyword everywhere. K11 chose (b): each word is
reserved everywhere in its own kind of text, and a name elsewhere, as
SPARK's aspect names (`Pre`, `Post`) and Frama-C's ACSL words are words
only in their annotations. Rust's and Python's soft keywords differ: they
depend on the place in the grammar, not on a kind of text the reader sees
at a glance. A proof line is marked by its `-- `, so the lexer knows
which words are live. K11 also names command words reserved only inside a
`command`; commands are not built (LN-248), so there are none yet.

#### LN-1144: Does a named literal replace only `1`, or let any number into an expression?
- Status: fixed (1b81c37, d2bbc26): a bare number but `0` is L0311, whose help gives the named form from the unit of where it stands; a named number is one token, its letter its form (L0312), a value of its unit anywhere, range bounds and sizes included (L0313, LN-1393); a delta, units, encodings and bakery settings stay bare (LN-1394); every program, test program and current code block renamed by the compiler. Before: decided (owner, 2026-11-29 and 2026-11-30, confirmed): `0` is the only bare number, in every use, and `1` carries its name like any other (`1__count_i`, `1__index_i`, LN-1013); a named number may stand in an expression without a constant (`offset__count_i + 3__count_i`), since a number with its unit is no longer magic; and the numbers in declarations carry their names too, range bounds included (`constant LIMIT__METRES_I := 5__metres_i;`, `range 0 .. 120__metres_i`), so renaming a name to a new unit leaves a number in the old unit that the checker refuses, not one that silently changes meaning
- Source: planning LN-317's build, 2026-11-29
- Rules: R108; LN-317, LN-1007, LN-1131, LN-731, LN-928

R108 lets only `0`, `1` and `-1` into an expression; every other number
is a named constant (`constant STEP__METRES_I := 5;`). LN-317 decided
that every literal but `0` carries its name (`1__count_i`), but not
whether that also lifts R108's limit:
- (a) Only `1` and `-1` change: `x__metres_i + 1__metres_i`,
  `-1__count_i`. Every other number is still a named constant, so
  `x__count_i + 2__count_i` is L0851 as `x__count_i + 2` is today.
- (b) Any number may appear once it carries its name:
  `offset__count_i + 3__count_i`, `limit__volts_q := 4.5__volts_q;`.
  R108 then limits only bare numbers. LN-1131's lexer offsets (three
  constants that are all 2) would become `2__count_i`.

Either way: constant declarations, ranges, sizes and format places stay
bare (`constant MAX__COUNT_I := 120;`, `range 0 .. 120`, LN-210); a
fixed-point or float literal is spelled `1__volts_q` and
`1.0__volts_f` (the name replaces the `f` suffix); `0` stays bare for
every type.

Elsewhere: F# requires the unit on every literal
(`1.0<m>`), Ada lets a bare literal take any numeric type, and MISRA C
and the Power of Ten ask for named constants instead of magic numbers,
as R108 does. Recommended: (a). It keeps R108's rule that a number with
a meaning gets a name, and LN-317's point (a `1` that silently meant a
metre or a foot) is answered either way.

#### LN-1142: `out` is retired (K6)
- Status: fixed (3658d12): `out` is no longer in `KEYWORDS` (61 words), so it is an ordinary word; the parser still explains `in` or `out` before a parameter name (L0624); the stage 1 lexer's table, the editor grammars, grammar.md and keyword-review.md follow
- Source: keyword review K6 (owner, 2026-11-27); consistency audit (LN-1010)
- Rules: R27, R37, R93; LN-007

`out` had no meaning: it was reserved only so that `procedure f(out x)`
got a clear error. A word with no meaning breaks R27's "one meaning per
word", so K6 retires it. Ada keeps `in`, `out` and `in out` as modes; C#
has `out`; C and Rust have neither, and Lane's parameters are always
read-only copies (R37).

## Compiler and checker


#### LN-300: Choices have no order for `minimum` and `maximum`
- Status: fixed (65ed76c), as decided (owner, 2026-11-25): written `ordered choice Gear { ... }`; `ordered` is a keyword only where types are declared, in recipes and `.liner` specs (a new K11 scope, `declarations`, which `lane keywords` prints), and a name in a program. Two members of one ordered choice take `<`, `<=`, `>`, `>=`, `minimum` and `maximum` by declaration order, on the VM and natively; any other choice is L0810, whose help writes `ordered choice X { ... }`; two different choices are L0810; `ordered record` is L0251. The coreutils statuses that were combined by order are ordered, listed best to worst, and their 14 `worse__...` helpers are gone for `maximum` (`Numfmt_Status` lists INVALID before FAILED; its exit codes are unchanged). Tests `ordered_choices_run_natively`, `only_an_ordered_choice_orders`; the fuzz generator writes ordered choices and compares them
- Source: LN-255 build (`projects/coreutils/`)
- Rules: R80, R88

A tool that runs several steps fails if any step failed. With a whole
number it took `maximum(status, step)`; with a status choice, `maximum`
refuses the choice (L0810), so nine coreutils each declare the same
helper, `function worse__cat_status(a__cat_status, b__cat_status)`,
built from `==` and `or`. Options: (a) `minimum` and `maximum` (and `<`)
on two members of one choice, by member order, as sets already sort
choices (R88), so a status lists its members from best to worst; (b)
keep choices unordered, as Ada's `'Max` orders enumerations but C's
switch-only enums don't, and keep the helpers; (c) a standard library
function per status. Recommended: (a), declaring the order on purpose.

#### LN-301: The encoding syntax for a choice's outside values
- Status: fixed (3bedb54), superseded by K5 (LN-1141): built as `encoding <boundary> of <Type>`, lines written `:=` (`is` is L0836 with the fix); `status.recipe` migrated; any boundary other than `exit_code` is a bit encoding's. K5 put the type first, `encoding Head_Status exit_code`, and the order below is L0235
- Source: LN-255 build
- Rules: R80, R96, R122

Built: `encoding exit_code of Head_Status { SUCCESS__HEAD_STATUS is 0,
FAILED__HEAD_STATUS is 1, }` in a recipe, one member per line, every
member once, values as written numbers (recipes have no constants),
`exit_code` the one boundary. Compared: Ada declares the values apart
from the type (`for Head_Status use (Success => 0, Failed => 1);`),
which this follows (R80); C (`enum { SUCCESS = 0 }`) and Rust
(`#[repr(u8)] enum Status { Success = 0 }`) number the type itself. Open,
for when recipe and bakery syntax are revisited: the word order (`as
exit_code`), whether the bakery or an interface declares boundaries, other
boundaries (wire formats, register fields, R80's "interfaces"), and
named values in recipes.

#### LN-079: Names without `__` skip the type rules
- Status: open
- Source: learnability (error-message table); safety risk 3, scorecard 12, next 2
- Rules: R1, R2, R70

`variable steps := 5;` is accepted, with no type, unit or representation
letter. Proposed: refuse a name with no type (R2).

#### LN-080: The prover isn't built
- Status: open; phase 1 of the [prover plan](proposals/prover.md) is built (33bffa6, 43de500): proof lines, contracts shown at calls by the intervals, flow contracts, proven builds that refuse unproved proof lines, and certificates
- Source: notes 13.7, 12.1; review 11-18 #3; certification D3
- Rules: R22, R100
- Proposal: [prover.md](proposals/prover.md); decisions LN-540 to LN-553

Range, index, division and overflow obligations are checked at run time
in stage 0. Until the prover discharges them, no AoC program is proved,
and stage 0 builds are development builds.

#### LN-081: An intermediate beyond 64 bits passes the checker
- Status: open
- Source: AoC 2016 finding 32; safety risk 3, next 2
- Rules: R14, R22, R86

`lane ranges` shows an intermediate up to 10^19, the VM and the
tree-walker give the exact answer, and native code stops with L1009.
5.3 says such a subexpression is a compile error. The spec, the VM
(128-bit) and native code (64-bit) mean three things by a whole number.

#### LN-082: A run-time constant can't declare a range
- Status: open
- Source: AoC 2016 finding 33
- Rules: R22, R98

`constant LENGTH__COUNT_I range 0 to 55 := message__text.size();` is
L0721, and `range ?` doesn't read `requires`, so a `variable` repeats the
precondition.

#### LN-083: `range ?` gives up on totals over input
- Status: open
- Source: AoC 2015 finding 42; AoC 2016 findings 36, 44
- Rules: R98

83 of 190 locals don't calculate: mostly running totals in loops over
input whose length isn't known when compiling, and hand-written number
parsers. Relations between two values (`n - p`, `LOW - next` inside
`if LOW > next`) aren't used, so checks stay where values are large.

#### LN-084: A narrower parameter range is checked only at run time
- Status: open
- Source: coreutils finding 8
- Rules: R22, R98

`fold` passes a column `0 to COLUMN_LIMIT` to a parameter
`0 to COLUMN_LIMIT - 8` with no report when compiling. Proposed: report
the narrowing at the call, or ask for a proof.

#### LN-085: A guard narrows a variable, not a field
- Status: open
- Source: AoC 2016 finding 31
- Rules: R22

After a guard on `y__operand_n.value__count_i`, storing it in a narrower
field keeps a run-time check. Proposed: narrow a field of a constant or
parameter as a variable is narrowed.

#### LN-086: Guards that can never fire
- Status: open
- Source: AoC 2015 finding 29; AoC 2016 findings 41, 51, pain point 2
- Rules: R82, R92, R100

A map read for a key from the same map, `index_of` after `add`,
`first()` after `size() > 1`, and `find` already checked in another
function all stay nullable. The guards they need never fire, which R100
forbids in spirit, and they keep decision and MC/DC coverage below 100%.

#### LN-087: A store in an arm doesn't carry past the context
- Status: open
- Source: AoC 2016 finding 34
- Rules: R82

An arm that fills a missing value ("get or insert") leaves the variable
nullable after the context (L0815).

#### LN-088: A context arm that always returns proved nothing
- Status: fixed (R82, ddef84b)
- Source: AoC 2016 finding 19
- Rules: R82

A context with one arm that never leaves to the lines after it now
proves its condition false, like a guard.

#### LN-089: A nullable choice proved present can't be acted on
- Status: fixed (f2ede60)
- Source: AoC 2016 finding 30
- Rules: R81, R82; L0811, L0701

After a guard, `on` over the value is still L0811, whose help gives the
same error, and a non-nullable copy checks and runs but doesn't build
natively (L0701).

#### LN-090: A view of an array of nullable values is refused
- Status: fixed (bc08b3c)
- Source: AoC 2016 finding 47
- Rules: R82, R84

The elements may be null, not the array, but any view of it is L0815.

#### LN-091: L0827's help writes `first` twice
- Status: fixed (bc08b3c)
- Source: AoC 2016 finding 46
- Rules: R99; L0826, L0827

The suggested index counts the anchor twice, and the checker accepts it
because `first` is 0. Fix: suggest `first + (width__count_i - 1)`, and
make `first` inside the term L0826.

#### LN-092: A text constant from a call needs its size written
- Status: fixed (0ddc609): R109, a constant takes its size from its value (L0852 when it is known only when the program runs)
- Source: AoC 2016 finding 43
- Rules: R42; L0609

The function's result has a fixed size, but the constant must repeat
it, and the help suggests a literal.

#### LN-093: A record named `…_Set` reads as a collection
- Status: open
- Source: coreutils finding 5
- Rules: R89; L0807, L0821

The messages never name the clash with the collection suffix. Proposed:
refuse such a record name where the recipe declares it, naming R89.

#### LN-094: No unused-variable diagnostic; module-level variables accepted
- Status: open
- Source: certification 3.6
- Rules: R53

#### LN-095: Stage 0 has three rounding names, R25 has five
- Status: fixed (bc08b3c)
- Source: notes R25 status, 4.5, 13.7; commit 683f659
- Rules: R25

R25 names five directions (`round_toward_negative` and so on); stage 0
and sections 4.5 and 13.7 still use `round_down`, `round_up` and
`round_nearest`.

#### LN-096: `point`, `of` and `offset` aren't reserved yet
- Status: fixed (0ddc609): R101's keyword is `reading`; `reading`, `of` and `offset` are reserved everywhere, and `is point of` is L0850
- Source: notes R93 status
- Rules: R93

#### LN-097: A text helper on a call's result was refused
- Status: fixed (86b2804)
- Source: AoC 2016 finding 3
- Rules: R85

#### LN-098: Follow-on errors after a misspelt function
- Status: fixed (86b2804)
- Source: AoC 2016 finding 9

#### LN-099: An outcome member took the name of a value
- Status: fixed (ddef84b)
- Source: AoC 2016 finding 18
- Rules: R28, R38

The clash is now one error naming the member.

#### LN-100: Gaps found by AoC 2015 days 11-18
- Status: fixed (25900b3, 4a2cb66, 3123873)
- Source: AoC 2015 finding 32

Null proofs in statement order, row views read in place, one error for a
name clash, constant arithmetic in sizes, 2-D text lists padded alike on
both engines, and targeted help.

#### LN-101: Gaps found by AoC 2015 days 19-25
- Status: fixed (3eb4ce0)
- Source: AoC 2015 finding 36

A character passed as text, a leading `+` in `parse_integer`, module
constants that call functions, one error per case clash, and
`leave … if x is null;` proving `x` present.

#### LN-102: Messages for newcomer mistakes
- Status: fixed (1b3d15a, fac55de, 239de47)
- Source: review 11-18 other; learnability (error-message table)

Targeted errors for other languages' keywords (L0212), `*=`, misused
`++`, nullables, views, methods and collection names; L0405's help now
suggests `digit_value__count_i`.

#### LN-103: Run-time errors show no values or call stack
- Status: open
- Source: review 11-18 other; notes 13.5

#### LN-104: Units weren't checked
- Status: fixed (R96, 28bdb09, f1d5e13)
- Source: AoC 2015 findings 7, 31, 37; AoC 2016 findings 13-16; review 11-18 #12; safety next 2
- Rules: R96, R101

Units are checked from recipes. The checker found mismatches in nine
2015 days and four kinds in 2016 (units used for positions or counts, an
ID used as a rotation), all fixed in the programs.

#### LN-105: Ranges exposed unchecked input in the AoC days
- Status: fixed (3099d8e, 1553050)
- Source: AoC 2015 finding 44; AoC 2016 findings 25, 26
- Rules: R22, R98

Overflows, negative spans and walks off the grid that went on silently
are now malformed lines or L1020 stops.

#### LN-271: The dimensions of a stored array aren't checked
- Status: open
- Source: LN-250 build
- Rules: R75, R84, R113

`variable block__count_i[2][2] := row__count_i;` (a one-dimensional
array into a two-dimensional one) passes the checker and runs on the
tree-walker and the VM, which hold the row; the native back end refuses
to build it (L0701). An argument's dimensions are checked (L0411), and a
view's now are where it is stored (L0823), but not a whole array's in a
declaration or an assignment. Proposed: the same check for every array
value, L0823's message without the view.

#### LN-291: A hole's length comes from declared ranges only
- Status: open
- Source: LN-253 build
- Rules: R22, R98, R109

A literal's longest length is worked out before ranges are calculated
(`sizes.rs` runs before `ranges.rs`), so a whole number with `range ?`,
or none, counts 20 characters (the widest 64-bit number), and
`variable status__text[8] := "{n}"` is refused for a counter declared
`range ?` even if it never passes 99. Calculated ranges could narrow it.

#### LN-580: A constant index past a declared array checks cleanly, where a view past it is L0726
- Status: open
- Source: batch 1 build (LN-431)
- Rules: R99, R100; related LN-431

A view bracket the intervals put wholly outside a dimension of known
size is now L0726 when checking, but a plain index is not: with
`constant FIVE__COUNT_I := 5;`, `xs__count_i[first + FIVE__COUNT_I]` of
a 2-element array checks cleanly and stops at run time (L1001), and so
does the first position of a view that indexes it
(`grid__count_i[x: first + ROWS__COUNT_I, y: first for PAIR__COUNT_I]`,
which lowers to an index of a row). Suggested fix: the same error for
an index certain to be outside its dimension, after the tests that
use constant indices to reach the run-time check move to variables.


#### LN-1350: A collection of nullable items with a range gets L0721 beside L0821
- Status: open
- Source: LN-1105's fix, 2026-11-30
- Rules: R82, R92

`variable s__count_i_n_set[4] range 0 .. 9 := {};` reports L0821 (items
can't be nullable) and then L0721, "`s__count_i_n_set` isn't a whole
number, so it takes no range", which is a cascade: the range suits a set
of whole numbers, and the one mistake is the `_n`. Fix: L0721 says
nothing when L0821 has already refused the item type.


#### LN-1353: L0852's message named a view to the end with `for all`
- Status: fixed (51882b2): the message says "a view `.. last` runs to the end of its array", and that a constant inside a function or procedure may hold it (LN-1103)
- Source: LN-1103's fix, 2026-11-30
- Rules: R84, R109; related LN-010

The message for `constant TAIL__TEXT := GREETING__TEXT[first + 1 .. last];`
said "a view `for all` runs to the end of its array", the spelling LN-010
replaced with `.. last`.

---

#### LN-1342: A whole-number built-in the ranges didn't list kept no range check where it was stored
- Status: fixed (395b5af, 80a02c6)
- Source: building LN-923, 2026-11-30
- Rules: R22, R100; LN-923, LN-549

The range checker's interval of a built-in's result (`ranges.rs`,
`call_iv`) listed each whole-number built-in; one it didn't list fell to
`fn_result`, which gave no interval, and a store of a value with no
interval was taken as proved, so it kept no range check. An invariant
inferred for a declared range (LN-549) passed over such a store too.
Building LN-923, `to_fixed(y)` of a float stored `51.00` into a name of
range `-50.0 .. 50.0` until it was given the whole 64-bit interval.
Every built-in was listed, so no program was wrong, but a new one would
have stored unchecked. Fixed: every built-in has an entry in
`ranges::builtin_range` (a rule of its own, any 64-bit number, or no
whole number), one without an entry gives any 64-bit number, and a test
walks `builtins::ALL` (and checks that one the operators type as a
whole number isn't marked as giving none). A single value stored into a
declared range whose interval isn't known is checked, never proved,
inferred invariants included. The audit found no built-in giving a
whole number without a rule: `to_bits8` to `to_bits64`, `to_byte`,
`character_from_code`, `compare`, the float conversions, `read_file`,
`argument`, and the file and connection procedures give no whole
number; `to_fixed` of a whole number is removed by the unit checker.
The test caught the scenario built-ins main added meanwhile
(`run_until`, `raise`, `overrun`, `watch`, LN-1265), which give
nothing (80a02c6).
`lane ranges` on every tracked program is unchanged. A `range ?` can
still pass over a store with no interval (LN-1370).

#### LN-1343: A decimal literal beyond a whole number checked clean and stopped when run
- Status: fixed (c5566e7)
- Source: building LN-994, 2026-11-30
- Rules: R100; L0106, L1009

`constant BIG__COUNT_I := 9_999_999_999_999_999_999;` passed `lane
check`, and `lane run` stopped with L1009 every time. A binary or hex
whole number beyond 2^63 - 1 is L0106 when checking (LN-994). Fixed: the
parser checks a decimal one the same way: at most 2^63 - 1, or 2^63
straight after a unary `-` (the least whole number); beyond, it is
L0106 (`` `9_999_999_999_999_999_999` is beyond the largest whole
number ``, with the 64-bit range in the help). A range bound beyond 64
bits is now L0106 too, where it was L0722. Neither lexer changes, so
the stage 1 token listings still match.

#### LN-1370: A `range ?` passes over a store whose interval isn't known
- Status: fixed (7c915e4), as decided (owner, 2026-11-30): the point of `?` is that its range is an error if it can't be worked out, so `ranges.rs` tells an unknown value from an empty one (`unknown`, beside `eval`), and a `range ?` stored from an unknown value is L0723; one stored from a value that never exists (an empty queue's item, a quotient by a `?` that is only 0) adds nothing, as before; since LN-1487, that quotient's division is L0727 itself. No tracked program changed. A store into a declared range keeps LN-1342's rule, any whole number for either
- Source: fixing LN-1342, 2026-11-30
- Rules: R22, R98, R100; LN-1342

The range checker's interval of an expression (`ranges.rs`, `eval`) is
`None` for three things: `null`, a value that never exists (an empty
queue's item, a quotient whose divisor is always 0), and a value it
knows nothing of (a call `fn_result` doesn't know). A store into a
declared range now treats `None` other than `null` as any whole number
and keeps its check (LN-1342), which costs nothing where no value
exists. A `range ?` can't do the same, since there the first two must
stay empty: treating them as unknown made several tests' programs
L0723 (empty queues and maps, a quotient by a `?` that is only 0). So a
`range ?` passes over a store it knows nothing of, and its range may
miss that store's values. No tracked program has one (a probe found
none), and every built-in now has an interval. Suggested fix: give `eval` an
unknown distinct from empty, so a `?` stored from an unknown value is
L0723.

#### LN-1384: `.restarts()` of a context that doesn't loop is always 0
- Status: open
- Source: building LN-1012, 2026-11-30
- Rules: R77; LN-1012

Every context has `.restarts()`, but one that no `restart` names, a
`context_`, never restarts, so `context_x.restarts()` is always 0 and
reads as a mistake: a loop's name copied, or a `restart` left out.
Expected: a lint where `.restarts()` names a `context_`.

#### LN-1386: A capital where a type is used is not warned
- Status: open
- Source: building LN-1317, 2026-11-30
- Rules: R31; LN-1317, L0906

L0906 warns on a capital in a type's name where it is declared. Where
a type is used, a record literal `Point { ... }`, a `use` list, an
`encoding` line or a choice-indexed size `[Heading]`, a capital is the
same name and is not warned, so a program can keep the old spelling.
Expected: L0906 on every written type name, until the formatter writes
each name in its one case (R28).

## Engines and native

#### LN-106: Widths don't follow ranges yet
- Status: open
- Source: notes R86 and R22 status, OQ 14x, 5.2
- Rules: R22, R86

Every whole number is 64-bit natively and 128-bit in the VM.

#### LN-107: Wide integers on small processors
- Status: open
- Source: notes OQ 14
- Rules: R86

The direction is set (multi-word arithmetic, identical results on every
target); nothing is built.

#### LN-108: Fixed point (`_q`) isn't built
- Status: fixed: `_q` values with a declared delta (decimal or binary), exact arithmetic at one delta, products and quotients rounded once where stored, conversions between deltas and units, exact decimals in holes and range-check messages, on the VM and natively (notes 5.1; L0303-L0310). What remains is LN-920 to LN-931
- Source: notes 13.7
- Rules: R70

#### LN-109: The VM's memory per element
- Status: open
- Source: AoC 2015 finding 20; AoC 2016 finding 39, pain point 3
- Rules: R86

Every value is a 32-byte cell: 493 MB for 16 MB of digits (2015 day 10),
1.64 GB for 2016 day 16. Wanted: flags, characters and small ranged
numbers stored at their width, and a report of memory per array.

#### LN-110: An empty collection costs its capacity in the VM
- Status: open
- Source: AoC 2016 finding 40, pain point 3
- Rules: R92

A function that declares a 4,000,000-item queue takes 41 ms a call.
Proposed: let storage grow up to the capacity, which stays a limit.

#### LN-111: Native result slots aren't shared
- Status: open
- Source: AoC 2016 finding 39

Each call's result has its own stack slot, so five 35 MB results give a
244 MB stack though no two are alive at once.

#### LN-112: Large arrays and records copied through calls
- Status: open
- Source: AoC 2015 findings 13, 34; AoC 2016 days 21-25 times, pain point 3; notes OQ (from the AoC 2015 samples)
- Rules: R37

The VM shares arrays, records and collections (c14fe23), but native
code copies them: 2016 day 25 copies its 64-instruction computer each
step (410 ns an instruction, against day 12's 51 ns). Since 2016 day
12 moved to the shared computer (LN-339) it pays the same: 6.7 s
natively against 1.5 s, and 165 s in the VM against 87 s. Proposed:
read-only references for arguments and results, and an in-place
`x := f(x)`.

#### LN-113: `.size()` reads the whole text each time
- Status: fixed (b9c0352, 29a675c): text keeps its length beside its characters (LN-195), so `.used()` reads it, in constant time on every engine
- Source: AoC 2016 finding 48, pain point 3
- Rules: R21, R58

`.size()` reads like `.length` but scans N characters; reading it once
made 2016 day 24 19 to 45 times faster. Proposed: keep a text's used
length beside it, or a lint for `.size()` in a loop that doesn't change
the text.

#### LN-114: A line loop copied the rest of the input
- Status: fixed (R84, ddef84b)
- Source: AoC 2016 finding 17
- Rules: R84

A view is a pointer and a length on every engine.

#### LN-115: Removing the smallest item shifted the whole set
- Status: fixed (3eb4ce0)
- Source: AoC 2015 finding 33
- Rules: R92

#### LN-116: Speed for AoC
- Status: fixed (27991f2, e956b15, 0e0c217)
- Source: review 11-18 other, must-have 1

A slot-resolved VM, a release build and native executables.

#### LN-117: A number past 64 bits in the input crashes natively
- Status: fixed (bc08b3c): `parse_integer` gives null past 64 bits on every engine
- Source: AoC 2016 finding 38
- Rules: R100

`parse_integer()` gives a value in the VM and stops with L1009 natively,
so validation where the value enters can't help. Proposed: null for
digits that don't fit 64 bits, on every engine.

#### LN-118: Nullable text and bit patterns don't build natively
- Status: open; nullable bit patterns build natively (94274f9): a bit pattern and a presence byte, as a nullable number; nullable plain text (`name__text_n[20]`) still doesn't
- Source: AoC 2016 note after finding 43, pain point 4; notes 13.7
- Rules: R82; L0701

#### LN-119: Native gaps found by coreutils
- Status: fixed (33172f2)
- Source: coreutils finding 9
- Rules: L0701

A for-each over a view of an array the body changes, and a hex literal
passed as a `bits8` argument, don't compile natively, though the VM runs
both.

#### LN-120: A 2-D character array listed as texts didn't build natively
- Status: fixed (86b2804)
- Source: AoC 2016 finding 1
- Rules: R42

#### LN-121: Type errors known when compiling became native stops
- Status: fixed (R100, c08bef2)
- Source: safety risk 2; certification 3.6
- Rules: R100; L0834

A type error certain from the program is a check error (L0834); any
other is a native build error, never a compiled stop.

#### LN-122: Some stops decided when compiling are still compiled
- Status: open
- Source: certification 4.6, 4.7 item 7; safety risk 2
- Rules: R100; L0620, L1011

A length or size known not to fit (L1011, L0620, a literal beyond 64
bits) still compiles to a stop. They should be check errors.

#### LN-123: Stack margins are asserted, not derived
- Status: open
- Source: safety native
- Rules: R5

`OS_STACK_BYTES` and `STACK_BYTES` are fixed numbers, not derived.

#### LN-124: Optimisation and template code
- Status: decided (notes 13.1)
- Source: review 11-18 other
- Rules: R15

Template code may cost two to five times `-O2`. Decided: optimisations
are allowed only when they keep the tracing to source and are documented
and verified; the compiler reports other opportunities.

#### LN-270: Text helpers on a column aren't compiled natively
- Status: fixed (29a675c): a column of characters is a character array, not text (LN-195), and the text helpers take text, so there is nothing to compile; the checker refuses a helper on one
- Source: LN-250 build
- Rules: R84, R85, R95

A column of a character grid (`lines__text[all][first + 2]`)
is text with a step between its characters. The tree-walker and the VM
run `find`, `starts_with`, `find_last`, `parse_integer`, `.size()`, and
a store into a named text type on it, but natively those read
characters side by side, so the build stops (L0701), also for a function
whose text parameter may be passed a column. Options: gather the column
into room as long as the longest column the program can make (every
array's size is known when compiling), or give the text routines a step.

#### LN-272: A column copies its elements in the tree-walker and the VM
- Status: open
- Source: LN-250 build
- Rules: R84

Natively a view is a pointer with a length and a step per dimension.
The tree-walker and the VM keep an array as rows, so a view of more than
one dimension holds a window of each row it takes, and a column holds
the element of each row: no row is copied, but making a column costs its
length, not a constant. A dimension after an empty one has no length
there (its rows aren't kept), so a bracket of it can only be empty;
natively it is checked against its declared size. Options: flat arrays
with steps in the engines too, or keep rows (the engines are the
reference, not the fast path).

#### LN-294: Writing a column is not compiled natively
- Status: open
- Source: R120 build; related LN-270
- Rules: R84

`write_output(lines__text[all][first + 1])` (a view with steps of its
own) is L0701 natively; the tree-walker and the VM write it. `print`
showed one natively through its own display routine, removed with it.
A text hole of a column, or of a row of a block, is copied together
first, so `write_output("{row__text}")` in a loop over a block works.

#### LN-440: The VM fits and checks parameters on entry; native code at the call
- Status: open
- Source: LN-322 build
- Rules: R21, R75, R95; related LN-322

The one piece of lowering the engines still do apart. The IR fits a
parameter on the callee's entry (`CharAsText`, `FitText`,
`CheckParamLen`), which the VM runs; native code skips them and does the
same at each call (a character as text of one, a named text fitted once
every argument is known, an exact size checked when compiling or
refused). The errors are the same (each at the call). Fix: lower the
fits and checks to the call, after the arguments, so both engines run
the same instructions.

#### LN-441: Native statement templates rely on the IR's layout, unchecked
- Status: open
- Source: LN-322 build
- Rules: related LN-322, LN-323

Native code compiles a for-each's item from rcx, still holding the
counter its test compared (the lowering always puts `EachItem` right
after the test's jump), and finds a context's body by the statement that
owns the block. Tests pin both (every project program builds
byte-identically), but `Program::validate` checks only the stack
discipline. Fix: validate these layout rules too, or make the item's
template reload the counter (one instruction).

#### LN-442: Two IR facts exist only for native code's choices by syntax
- Status: open
- Source: LN-322 build
- Rules: R85; related LN-322

A call records whether it was written as a method (`x.f()`), because
native code passes a result destination for `f(x)` but not for `x.f()`
in an assignment or a `return`; and each path step records its span, for
native code's messages. The first is a decision by syntax, not by type.
Fix: decide result destinations in the lowering from the types alone
(this changes some executables' bytes, so it waits for its own change).

#### LN-443: Native code works out shapes and types again instead of reading the IR's
- Status: fixed (c077958): `shape`, `array_ty` and `path_ty` read the IR's static type of the instruction: what it gives, an array's element, and every size the IR knows; where the type doesn't settle how native code holds a value (a nullable proven present, a named text kept whole, a collection's declared order) or the IR leaves a size to run time that native code folds (a view's constant length), the slot or the fold says. Every test build works each answer out the old way too (`derived_shape`, `derived_array_ty`, `derived_path_ty`) and stops if they differ; they agree on every test, including the Advent of Code days built natively. LN-382 stays open: native code still carries machine types while it emits
- Source: LN-322 build
- Rules: related LN-382

`shape`, `array_ty` and `path_ty` in `native/codegen` derive what a tree
gives from the slots' names and what was compiled, while the IR already
records each instruction's static type. They agree on every test and
project program, but nothing checks it. Fix: read the IR's types, with a
debug check against the old derivation while it is removed (LN-382).

#### LN-444: The IR lists every function; native code compiles what the start reaches, in call order
- Status: open
- Source: LN-322 build
- Rules: related LN-323

`lane ir` prints the module-level code and every function in source
order; native code compiles only the functions the start reaches, each
the first time a call needs it (sometimes inside another function, with
a jump over it). A listing checker (LN-323) must match functions by
name, not by position. Fix: print the IR in the order native code
compiles it, or record that order in the listing.

#### LN-988: A binary32 float takes 8 bytes natively
- Status: fixed (7cf72f3): in memory (an element, a field, a nullable value, a collection's item) a binary32 float is its 4 bytes, narrowed when stored and widened when loaded (`cvtsd2ss`, `cvtss2sd`, both exact), so an array is laid out as a C `float[]`; in a register it is still the binary64 value equal to it
- Source: building LN-620, 2026-11-28
- Rules: R59, R86; related LN-620, LN-106

Native code holds a binary32 float as the binary64 value equal to it,
in 8 bytes, so it is stored, shown, compared and rounded to a whole
number by binary64's code, and only its arithmetic narrows to single
precision and back (exactly). The bits match the VM's, but an array of
binary32 values takes twice the memory a C `float[]` does, and a
target with a single-precision unit only (a Cortex-M4) would need the
4-byte form. Fix: hold a binary32 float in 4 bytes (`movss`, `movd`),
widening it where it is shown, compared or rounded, as the stored width
of a whole number will follow its range (R86, LN-106).

#### LN-1180: The VM didn't size a bit-pattern literal passed, assigned or returned
- Status: fixed (24392cc): the lowering gives such a literal the width of the parameter, the name or the result it goes to, as a declaration does
- Source: building LN-118, 2026-11-29
- Rules: R100, R21; related LN-119

`show(0x1)` with `procedure show(b__bits8)` ran natively (the literal
takes its parameter's width, LN-119), but on the VM the parameter held
the literal unsized, so `not b__bits8` stopped with L1010 ("invalid
operand: a bit pattern") where native code printed 254. Storing a
literal into a nullable bit pattern that held null, or returning one,
did the same. A checked program must give the same output on every
engine.

#### LN-1181: Text that isn't a literal, where bytes are held, runs on the VM but doesn't build
- Status: open
- Source: building LN-405, 2026-11-29
- Rules: R21, R100; related LN-405, LN-246

`constant T__TEXT := "abc"; show(T__TEXT);` with `procedure
show(data__byte[])` passes `lane check`; the VM passes the characters
as they are, so `data__byte.length` works but `to_count(b__byte)` of an
element stops with L1010, and `variable d__byte[2] := "xy";` stops with
L1010 when it runs. `lane build` refuses both (L0701). Suggested fix:
refuse text where bytes are held in `lane check`, except a literal
(LN-405), or convert it on every engine.

#### LN-1182: Arrays of floats compared with `==` pass `lane check`
- Status: open; natively narrowed (7cf72f3): the build stops with the VM's L1010
- Source: building LN-988, 2026-11-29
- Rules: R17, R20, R100; L0834; related LN-025

`xs__volts_f == ys__volts_f` on two float arrays passes `lane check`,
though a float is compared only with `compare` (R20): the VM stops with
L1010 at the first element, and native code compared the bytes and went
on. A build now stops with the VM's L1010, as for any type error
certain from types. Remains: `lane check` should refuse it (L0834), and
records with a float field compared with `==` still compare their bytes
natively, where the VM stops at the first float field both hold.

---

## Standard library

#### LN-125: No standard-library modules yet
- Status: open
- Source: notes R72 status, OQ 21, OQ (from the AoC 2015 samples); AoC 2015 finding 14; review 11-18 must-have 3
- Rules: R72

`write_output`, `read_file` and the text helpers are built-ins; R72 wants them
in modules a program imports. Reading lines, parsing numbers and
choosing the input file from the command line aren't designed.

#### LN-126: Helpers copied between programs
- Status: fixed (R26, 2c298c7, 1278e14)
- Source: AoC 2015 findings 14, 25, 39, 40
- Rules: R26, R43

The shared helpers and MD5 are modules; 29 copies went.

#### LN-127: Numbers in aligned columns
- Status: open
- Source: AoC 2016 finding 6

`parse_integer` gives null at a leading space, so each number needs two
loops. Proposed: skip leading spaces, or `t.find_not(" ")`.

#### LN-128: `find` drops a pattern's trailing spaces silently
- Status: fixed (b9c0352, 29a675c): every character in use is data (LN-195), so a pattern's trailing spaces are part of it and `find(" a ")` no longer matches `" and"`
- Source: AoC 2016 finding 29
- Rules: R21

`find(" a ")` also matches `" and"`. Proposed: a warning for a pattern
with trailing spaces, or a pattern that keeps them.

#### LN-129: CRLF input
- Status: open
- Source: AoC 2015 finding 36; AoC 2016 finding 51; owner, AoC 2026 day 3, 2026-12-25 (the right-hand grid corners were `\r`, LN-1661)

A Windows line ending stops with L1011 or makes line 1 malformed.
Wanted: a line helper that drops `\r`.

#### LN-130: No `\r` or `\t` escape
- Status: fixed (ddef84b)
- Source: AoC 2016 finding 21
- Rules: L0103

#### LN-131: No search from the end
- Status: fixed (86b2804)
- Source: AoC 2016 finding 7

`t.find_last(other)`.

#### LN-132: Set membership read indirectly
- Status: fixed (R92, 86b2804)
- Source: AoC 2016 finding 8
- Rules: R92

`s.contains(x)` and `m.contains(key)`.

#### LN-133: No character from a code
- Status: fixed
- Source: AoC 2015 finding 22

`character_from_code` is a built-in.

#### LN-134: No way to sort an array
- Status: open
- Source: AoC 2016 finding 27; review 11-18 must-have 6; notes OQ 25, 13.8b
- Rules: R16, R88

A sorted set merges equal items, so 2016 day 11 wrote an insertion sort.
Wanted: a language-provided `sorted()`.

#### LN-135: Next-permutation and search helpers
- Status: open
- Source: AoC 2015 finding 17; notes 13.8b
- Rules: R5, R16

A queue now serves as the stack (R92). Still wanted: `next_permutation`,
and a stated pattern for turning depth-first recursion into a context
with a stack.

#### LN-136: gcd, lcm and powmod
- Status: open
- Source: review 11-18 must-have 8

#### LN-137: Formatting and asserts
- Status: open
- Source: review 11-18 must-have 9

#### LN-138: Big integers
- Status: open
- Source: review 11-18 must-have 10

Low priority.

#### LN-139: A state machine library
- Status: decided (R107, 683f659)
- Rules: R107

The design is to come.

---

## Tooling

#### LN-140: Pinned libraries (`use lib`)
- Status: fixed (c5ed8b8): `use lib geodesy.distance` imports from a dependency the root bakery pins, read from its folder in the project (design notes 13.3); a name the bakery doesn't pin is L0842
- Source: notes R26 status, 13.7
- Rules: R26

#### LN-141: The Lane Plain English checker
- Status: decided (R90)
- Source: notes R90 status
- Rules: R90

Not built.

#### LN-142: The comment lint and checked doc references
- Status: decided (R68)
- Source: notes R68 status, 13.8a
- Rules: R68

The tooling is planned.

#### LN-1583: How Lane is debugged, and whether VS Code gets a Lane debugger
- Status: decided (owner, 2026-12-06): (a), Lane's own debugger first, `lane debug --dap`, which the VS Code extension starts (built, LN-1584); debug information in executables follows (LN-1586, LN-1587)
- Source: the owner's request to start the debugger, 2026-12-06
- Rules: R15; notes 13.9

Design notes 13.9 planned only debug information, so gdb, LLDB and the
Windows debuggers step through Lane source, showing what DWARF can say.
Options: (a) Lane's own debugger first, `lane debug --dap` on the VM,
which the VS Code extension starts (Go's Delve route), then debug
information in executables; (b) debug information only, and VS Code
debugs through CodeLLDB or the C/C++ extension (the C and Rust route);
(c) both at once. Recommended: (a), since only Lane's own debugger can
show units, fixed-point values, choices and failed checks as Lane means
them, and step backwards cheaply; (b) is still needed for boards and
shipped executables, so it follows.

#### LN-1584: No debugger for a Lane program
- Status: fixed (34c5b6c, 66f3b7b): `lane debug --dap` runs a program on the VM under any DAP client, with breakpoints, stepping by statement, the stack, values as written, and a stop at a failed check; the VS Code extension starts it (a `lane` debug type, F5); what remains is LN-1590 to LN-1596
- Source: notes 13.9; the owner, 2026-12-06
- Rules: R15; related LN-1583

`lane run` reports a failed check with its line and ends; nothing lets
a person stop a program, step it, or look at its values. To do: a
Debug Adapter Protocol server in the compiler, on the VM (breakpoints,
stepping by statement, the call stack, locals and module values shown
with their units and real values, a stop at a failed check), and a
`lane` debug type in the VS Code extension that starts it.

#### LN-1585: No stepping backwards
- Status: fixed (e5c49cd): stepBack and reverseContinue on the VM: inputs from outside recorded and replayed, snapshots every 10,000 statements in a 256 MiB budget, output and file writes once, and from a failed check too; what remains is LN-1601 to LN-1603
- Source: notes 13.9
- Rules: related LN-1584

A Lane run is deterministic given its inputs, and its memory is static,
so recording the inputs and a snapshot every so often lets a debugger
step back by replaying. To do after LN-1584: DAP's `stepBack` and
`reverseContinue` on the VM. Compared: rr and WinDbg's Time Travel
Debugging do this for native code by recording system calls and
instructions, at a cost of several times the run; Lane's VM needs only
its process built-ins recorded.

#### LN-1586: Executables have no DWARF
- Status: fixed (f7a07fd, 26f0e0f): `lane build --debug-info` writes DWARF 4 (lines, routines, frames, values and their types, fixed point as `DW_ATE_signed_fixed`) into sections the code and data never change for; gdb 10.2 steps Lane source on Windows; what remains is LN-1610 to LN-1619, and PDB, LN-1587
- Source: notes 13.1, 13.9
- Rules: R15; related LN-152

The listing ties every instruction to its source line, but the
executables carry none of it, so gdb and LLDB show only addresses. To
do: DWARF line tables, then functions, variable locations, and types
(units in the names, fixed point through `DW_AT_small`), in the ELF
and the PE executables.

#### LN-1587: Windows executables have no PDB
- Status: fixed (dbc45cf, 1036feb, 0aeb5b5): `lane build --debug-info` writes `x.pdb` beside `x.exe` (MSF 7.0: lines, routines, locals as `S_LOCAL` with their ranges, globals, publics and types), named by a debug directory entry and a CodeView record; checked with `llvm-pdbutil`, `llvm-symbolizer` and `llvm-readobj`, not yet with a debugger that reads PDB (LN-1629)
- Source: notes 13.9
- Rules: related LN-1586

Visual Studio, WinDbg and VS Code's C/C++ debugger read PDB (CodeView),
not DWARF. To do after LN-1586: a PDB beside each Windows executable.

#### LN-1590: A program with tasks can't be debugged
- Status: fixed (2026-12-25, 8e09e8f): a test program that drives tasks is debugged through its scenario: a thread per task, each job's frames on its task's thread, logical time held at a stop and shown in a scope of its own, and stepping back across jobs (by replay from the start, LN-1741)
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-1265, LN-1584

`lane debug --dap` refuses a program with tasks and a test program that
drives one: its steps run in logical time from the scenario's
`run_until` (`tasks::run`), which calls the VM once per job, and the
debugger has no view yet of which task and job a stop is in. To do: a
DAP thread per task, each job's frames under its task, and a stop that
holds logical time.

#### LN-1591: The debugger shows names and paths, not expressions
- Status: fixed (2026-12-25, b290d07): `evaluate` takes any Lane expression in the Debug Console and watches (hover: names, paths, and expressions that call no routine), checked where the frame is and run on a VM of its own
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-1584

`evaluate` (hover, the Debug Console, a watch) takes a local or module
value's name, or a path into one, `probe__probe.level__metres_q` or
`counts__count_i[first + 2]`; anything else is refused. An expression
(`a__count_i + 1__count_i`, `x__text.used()`, `grid__count_i[last]`)
needs the checker and the VM on a statement the debugger makes up,
checked against the frame's names. Compared: Delve and gdb evaluate
their language's expressions, and calls only when asked.

#### LN-1592: A value declared with no value shows a starting value before it is assigned
- Status: fixed (e5c49cd): a variable declared with no value shows `not assigned yet` until its first store
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: R112; related LN-1584

The engines give a variable declared with no value (R112) a starting
value nobody reads (`definite::lower`), and the VM keeps no record of
which have been assigned since, so the debugger shows that value (0,
an empty text, the first member) where it should say `not assigned
yet`. To do: a bit per such slot, set by the debugging loop's stores
only, or the definite-assignment analysis's answer at each statement.

#### LN-1593: A local of a block that has ended is still shown
- Status: fixed (e5c49cd): locals show only in the block that declares them, after the declaration; a for-each's item only in its loop
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-1584

The debugger shows a frame's parameters and each local declared before
the statement it is at, by position. A local of a context or an `on`
branch the frame has left is still listed, with its last value, though
its name means nothing there. The IR records each block's instructions
(`Program::blocks`) but not which slots it declares. To do: each slot's
block in the IR, and a local shown only inside it.

#### LN-1594: The IR keeps no fixed-point delta, so the debugger reads deltas from the source
- Status: open
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-108, LN-1584

A fixed-point value is a whole number in the IR, and its delta is only
in the checked program (each declaration's, parameter's and record
field's `delta`). The debugger finds them there by where each name is
written (`debug/values.rs`), so a value shows its real value, but a
for-each item over a fixed-point array and an outcome's fixed-point
payload show their stored whole numbers, and a program read back from
IR text (`lane run --ir`) can't be debugged at all. A record field has
no static type in the IR either, so its type shows as its value's kind
(`whole`, with no range). To do: each slot's and field's delta and type
in the IR.

#### LN-1595: The debugger takes no `--target` or `--keep-checks`
- Status: fixed (2026-12-25, fe30c30): the launch's `target`, `keepChecks` and `auditChecks`, for that session alone
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-524, LN-1129

`lane debug --dap` loads a program as `lane run` does with no options:
the bakery's first target, and only the checks the ranges can't prove.
`lane run --target`, `--keep-checks` and `--audit-checks` have no launch
fields yet, so a check left out because it was proved can't stop the
program in the debugger, and a target's limits can't be chosen.

#### LN-1596: A breakpoint inside a statement written over several lines moves past it
- Status: fixed: decided (owner, 2026-12-06) (b), the statement the line is inside, when no statement is inside that one; a line of a context with no statement of its own still goes to the next statement, which runs each time round (`debug::statements_at`)
- Source: building `lane debug --dap` (LN-1584), 2026-12-06
- Rules: related LN-1584

A breakpoint goes on the statements that start on its line, or else on
the next line of its routine where one starts. On the second line of a
statement written over several (a record literal's field, a list's
item, a long condition), that is the statement after it, which may be
far below. Options: (a) as built; (b) the statement the line is inside,
which has started already when the program gets there, so the stop is
at its start, above the line asked for; (c) refuse the line. gdb and
Delve take (a) for a line with no code of its own; most editors' users
expect (b).

#### LN-1600: The debugger shows an outcome as the record it is lowered to
- Status: fixed (2026-12-25, fe30c30): an outcome shows by its member, its payloads as a call gives them, opened into that member's payloads only
- Source: building stepping backwards in `lane debug --dap` (LN-1585), 2026-12-11
- Rules: related LN-1584, LN-1594

An outcome (`write_result`, `read_result`, a program's own) is a record
in the VM, its member in a hidden first field, and the debugger shows
that record: `write_result { member__write_result member :=
WRITTEN__WRITE_RESULT, write_error__file_error := null }` where Lane
writes `WRITTEN__WRITE_RESULT`, with the other members' payloads as
nulls beside it. To do: show an outcome by its member, opened into the
member's payload only, as an `on` arm sees it.

#### LN-1601: Stepping back to the module values' code starts the run again
- Status: open
- Source: building stepping backwards in `lane debug --dap` (LN-1585), 2026-12-11
- Rules: related LN-1585

The VM runs the code that gives module values theirs and the main
procedure as two separate runs of its loop, so a snapshot of one can't
be put back while the other runs. Going back from the main procedure to
a statement of the module values' code, or going back at all from a
failed check (whose loop has already ended), starts the run again in a
new VM, hands it the files the first opened, and replays silently: the
module values' code from its start, then the main procedure from the
snapshot. It is exact, but costs a replay of the module values' code,
which no snapshot shortens. To do, if a program's module values ever
take long to compute: run both parts in one loop when debugging.

#### LN-1602: Stepping back from the statement after a call goes into the call
- Status: fixed: decided (owner, 2026-12-11) (b), Step Back goes to the statement before at this depth or shallower, stepping back over a call as F10 steps over one; a separate step back into, (c), is LN-1620
- Source: building stepping backwards in `lane debug --dap` (LN-1585), 2026-12-11
- Rules: related LN-1585

DAP has one `stepBack` request and VS Code one Step Back button. Built
as asked: it goes to the statement that started just before, wherever
it is, so from the line after `x := f(1);` it lands on `f`'s `return`,
not on the call. Options: (a) as built, the mirror of Step Into; (b)
the statement before at this depth or shallower, the mirror of Step
Over (F10), so a call is stepped back over in one press; (c) (b) for
the button, (a) when the client asks for `instruction` granularity.
gdb's `record` has both, `reverse-step` (a) and `reverse-next` (b);
Delve has `rev step` and `rev next` the same way; WinDbg's Time Travel
Debugging has `t-` (a) and `p-` (b). Recommended (a) until a person
says the button should step over: reverse-continue and a breakpoint
already step back over a call.

#### LN-1603: Stepping back's memory budget is fixed and estimated
- Status: open
- Source: building stepping backwards in `lane debug --dap` (LN-1585), 2026-12-11
- Rules: related LN-1585

The snapshots and the recorded inputs are kept within 256 MiB
(`debug::replay::BUDGET`), estimated by counting the VM values the
snapshots keep that no other shares, at a value's size each, and the
bytes recorded. Over it, every other snapshot is dropped and they are
taken half as often, so stepping back stays possible but replays
further. The recorded inputs are never dropped: a program that reads
more than the budget from files keeps them all. Nothing in the launch
sets the budget. To do, if a program needs it: a `stepBackMemory`
launch field, and a measure of the real allocation.

On branch `vmdebug` (fe30c30): the `stepBackMemory` launch field (MiB,
1 to 65,536, 256 without it) sets the budget for its session, and the
VS Code extension offers it. The size is still the estimate above, not
measured: a record's or an array's own header, a vector's spare
capacity and the frames aren't counted, so the memory used is somewhat
more than the budget says. Measuring it would take a counting global
allocator, which would slow `lane run` too, or the process's own
memory figures, which count everything else the debugger holds.
#### LN-1610: Where debug information goes: asked for, always, or in a file of its own
- Status: fixed (d5552a9, dbc45cf): decided (owner, 2026-12-11) (c), in a file of its own beside the executable, written only with `--debug-info` (c2), since naming it costs more than a pointer (Windows: a debug directory entry and a CodeView record in a section of their own, a mapped page more and four header fields, LN-1621; Linux: `.gnu_debuglink`, `.shstrtab` and section headers, none loaded); `x.pdb` on Windows, `x.debug` on Linux; `--debug-info=embedded` keeps DWARF in the executable for tools that read it only there (board probes)
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: R15, R110; related LN-1586, LN-1587

`lane build` writes DWARF only when asked (`--debug-info`), into the
executable, after every byte that is loaded. For example, `lane build
day07.lane` then `gdb day07.exe` shows addresses only; with
`--debug-info`, Lane lines and values. Options: (a) as built: only when
asked, in the executable (C's `gcc -g`, GNAT's `-g`); (b) always for a
development build, left out of a proven one or with a `--strip` flag
(Go writes it always and `go build -ldflags="-s -w"` strips it; Rust's
debug profile has it and its release profile doesn't); (c) in a file of
its own beside the executable, which the executable names
(`.gnu_debuglink` on Linux, a PDB on Windows, LN-1587; Rust's
`split-debuginfo`), so the executable shipped is the same file whether
or not it is debugged. Recommended: (a) until PDB is built, since the
code and data are the same either way, so a person debugs the bytes
they ship; then (c) for Windows, whose debuggers want a separate file
anyway (LN-1611). Built: (a).

#### LN-1611: Windows maps the debug sections, and the header page changes
- Status: open: only `--debug-info=embedded` now; the separate file maps no debug section (LN-1610), and what it changes in the header is LN-1621
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: R110; related LN-1586, LN-1610

PE has no section the loader skips: `IMAGE_SCN_MEM_DISCARDABLE` matters
only to drivers, so Windows maps the debug sections too, read-only,
after `.bss`, as it maps MinGW's. The image's own sections keep their
bytes and addresses (`dwarf_tests.rs` checks it), but the header page,
which is mapped, differs in four fields: the number of sections, the
place of the string table that holds their long names, the image's
size, and, when the section table outgrows 512 bytes of headers (a
program with no `.data`), the headers' size, which moves each section
512 bytes on in the file, never in memory. On Linux nothing loaded
changes. Compared: MinGW's executables are the same; MSVC keeps debug
information out of the image, in a PDB named by a debug directory
entry, which is itself loaded data. To do, if the header page must be
the same too: the file of its own (LN-1610 (c)).

#### LN-1612: gdb before 11 doesn't show fixed-point values
- Status: open
- Source: checking `lane build --debug-info` with gdb 10.2, 2026-12-11
- Rules: related LN-108, LN-1586

A fixed-point value is described as `DW_ATE_signed_fixed` with its
delta (`DW_AT_binary_scale`, `DW_AT_decimal_scale`, or `DW_AT_small`
with GNAT's numerator and denominator), which gdb reads from version 11
(2021) and shows as the real value. gdb 10.2, the one here (bundled
with Inkscape), doesn't know the encoding and prints the type's name
instead: `level__metres_q = metres_q`, and the same for a record's
fixed-point field. LLDB has no fixed-point types in its C type system,
and couldn't be run here (LN-1613). To do: check with gdb 11 or later;
if LLDB shows nothing, describe the stored whole number beside the
value.

#### LN-1613: LLDB could not be run
- Status: fixed (2026-12-25, a4d1621): LLDB 22.1.2 runs with Python 3.11 from uv; the README's checks ran on `values`, `fails` and `temperature`, both builds, and `lldb_tests.rs` runs them when LLDB is here; what it found is LN-1730 to LN-1736
- Source: checking `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: related LN-1586

The LLVM `lldb.exe` here stops as it starts: `error: unable to find
'python311.dll'`; the machine has Python 3.14 only, and running LLDB
with a downloaded Python 3.11 was not allowed. So nothing was checked
with LLDB. LLVM's own DWARF readers were: `llvm-symbolizer` maps an
address to its Lane routine and line (`bumped__count_i`,
`fails.lane:2:53`), and `llvm-objdump --dwarf=frames` decodes every
FDE. Also unchecked with LLDB: the rows of no length that put a
breakpoint on a later line of a statement where the statement starts
(LN-1596), which LLDB may fold into the statement's own row. To do:
the README's checks under LLDB (`lldb -b -o "b main.lane:31" -o run -o
bt -o "frame variable"`), with Python 3.11 installed.

#### LN-1614: No debugger checked the Linux executables
- Status: open
- Source: checking `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: related LN-1586

WSL here has binutils but no gdb or LLDB, and installing one needs
sudo's password. The ELF's debug information was checked by
`readelf --debug-dump=info,frames-interp` and `objdump
--dwarf=decodedline` (no warnings, the same rows and frames as the
Windows executable's), and by the crate's own decoder, and the
executable runs under WSL with the same output. To do: the gdb session
of the README on Linux.

#### LN-1615: A local shows before its statement runs and after its block ends
- Status: fixed (2026-12-25, 7aba6ea): a lexical block per point where locals are declared, each local in scope from just after its declaration to its block's end, and a register parameter's location list; `S_BLOCK32` in the PDB where a scope is one stretch (LN-1713)
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: related LN-1592, LN-1593

Each local is described in one place for its whole routine, which is
true of the code (a frame slot is never reused, and a home register is
its slot's for the whole routine), but with no lexical blocks and no
location ranges, so gdb shows a local before its declaration has run
(in a home register, whatever was there: `next__count_i = 9` before
its statement), and after its block has ended, as the VM's debugger
does (LN-1592, LN-1593). A parameter held in a register is described
in it from the routine's first instruction, though the prologue loads
it there; a breakpoint by routine name stops after the prologue, so
this shows only when stepping by instruction. To do: a
`DW_TAG_lexical_block` per context and branch with its code's ranges
(as C compilers write at `-O0`), and a location list for each local
from its declaration's code on (as GCC and Clang write at `-O1`).

#### LN-1616: A parameter passed a block or a column is described without its steps
- Status: fixed (2026-12-25, 7aba6ea): each dimension's `DW_AT_byte_stride` reads its step word; gdb 10.2 and LLDB 22 don't apply it, so they still show the wrong elements (LN-1712)
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: R84; related LN-1586

A parameter that may be passed a view with steps of its own (a block or
a column) takes a step in bytes per dimension (`views.rs`), but its
array type is described laid out row after row, so a debugger shows
the wrong elements of such an argument. To do: each dimension's
`DW_AT_byte_stride`, an expression reading its step word, which gdb
reads (as for Fortran's array sections).

#### LN-1617: Most runtime routines have no frame description
- Status: fixed (2026-12-25, 7aba6ea): `.debug_frame` for every routine, the runtime's too, from the stack states `unwind.rs` works out, on Windows and Linux
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: related LN-1586

`fail` and `fail_bounds`, where every failed check goes, are described,
so `break fail` then `bt` shows the check's routine, its line and
values, and its callers (`#1 bumped__count_i (start__count_i=9,
step__count_i=2) at fails.lane:2`); the entry point ends every
backtrace. The other runtime routines (output, number formatting, the
text helpers, the process built-ins, the generated set and map
routines) are named but not described, so a backtrace from inside one
(an interrupt, a breakpoint on it, `stepi`) relies on the debugger's
guess, which gdb gets right only at a routine's first instruction.
`next` and `step` go over them, since a call is stepped over from its
first instruction. To do: each routine's stack changes (`push`, `pop`,
`sub rsp`, `add rsp`) recorded as it is emitted, as `fail`'s are.

#### LN-1618: The debug information names the build folder
- Status: open
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: R110; related LN-1610

The compile unit names the folder the build ran in (`DW_AT_comp_dir`)
and each source file by its absolute path, so debuggers find the
sources from anywhere, as C compilers do; but two builds of the same
program in different folders then differ in their debug sections
(never in their code or data). Compared: GCC and Clang map prefixes
away (`-fdebug-prefix-map`), Rust has `--remap-path-prefix`, Go writes
paths as `go build -trimpath` asks. To do, if reproducible debug
information matters: a prefix to map, or paths relative to the
bakery's folder.

#### LN-1619: `lane build --ir --debug-info` describes fixed-point values as whole numbers
- Status: open
- Source: building `lane build --debug-info` (LN-1586), 2026-12-11
- Rules: related LN-1594

The deltas come from the checked program (`debug::values::Dens`), as
the VM's debugger reads them, since the IR keeps none (LN-1594). A
build from IR text has no checked program, so its fixed-point values
are described as their stored whole numbers. To do: with LN-1594, each
slot's and field's delta in the IR.

#### LN-1620: No step back into a call
- Status: fixed (2026-12-12, cdf6da0, 109fbe7): `stepBackInto` in `lane debug --dap`, sent by a Step Back Into button in the VS Code extension
- Source: the owner's question on LN-1602, 2026-12-11
- Rules: related LN-1585, LN-1602

Step Back steps back over a call (LN-1602 (b)), so from the line after
`far__metres_i := twice__metres_i(distance__metres_i);` it goes to that
line, not into `twice__metres_i`. DAP has one `stepBack` request and
VS Code one button for it, but VS Code lets an extension add buttons
to the debug toolbar (the `debug/toolBar` menu) and send its adapter a
request of its own (`DebugSession.customRequest`). To do: a "Step Back
Into" button in the Lane extension, shown only while debugging Lane,
sending `stepBackInto`, which `lane debug --dap` answers as the
statement that ran just before, wherever it is (as built before
LN-1602). Another editor's DAP client can send the same request.
Compared: gdb (`reverse-step`), Delve (`rev step`) and WinDbg (`t-`)
have it as a command of its own.

#### LN-1621: With a PDB, the Windows executable maps one more page, and its headers differ
- Status: open
- Source: building the PDB (LN-1587, LN-1610 (c)), 2026-12-12
- Rules: R110; related LN-1610, LN-1611

`lane build x.lane --debug-info` writes `x.pdb`, and `x.exe` names it
the way MSVC's `/DEBUG` does: a debug directory entry (data directory
6) and a CodeView record (`RSDS`, the GUID, the age and `x.pdb`), 63
bytes in a section of their own, `.dbgdir`, after `.bss`. The code and
data are the same bytes at the same addresses as without the flag
(`pdb_tests.rs` checks every other byte), but the debug directory must
be in the image, so Windows maps one more page, and the header page
differs in the number of sections, `SizeOfInitializedData`,
`SizeOfImage`, data directory 6 and the new section header; when the
section table outgrows 512 bytes of headers (a program with no `.data`)
`SizeOfHeaders` too, which moves each section 512 bytes on in the file,
never in memory. For example, `values.exe` is 5,120 bytes without the
flag and 6,144 with it. On Linux nothing loaded changes: only the ELF
header's three section-header fields, and `.gnu_debuglink` and the
section headers after the last loaded page (8,199 bytes becomes 12,744).
Compared: MSVC, Clang and Rust write the same entry in `.rdata`, which
is loaded anyway; Lane keeps it out of `.rdata` so that the data's
bytes and addresses don't move. Without `--debug-info`, the executable
is the same bytes as before.

#### LN-1622: The executable's pointer to its debug file depends on the build folder
- Status: open
- Source: building the PDB (LN-1587, LN-1610 (c)), 2026-12-12
- Rules: R110; related LN-1618, LN-1621

The PDB's GUID is the start of a SHA-256 of the executable and the PDB
(with the GUID left zero), so the same program built twice in the same
folder gives the same two files (`pdb_tests.rs` checks it). But the PDB
names each source file by its absolute path, as the DWARF does
(LN-1618), so the same program built in another folder gets another
GUID: 16 bytes of `x.exe`'s `.dbgdir` differ, and that section is mapped
(LN-1621). On Linux, `.gnu_debuglink`'s CRC-32 of the `.debug` file
differs the same way (4 bytes, not loaded). For example, `values.lane`
built in `f1\` and in `f2\` gives executables that differ in those 16
bytes only. Compared: MSVC takes the GUID at random unless `/Brepro`,
which hashes as Lane does; Clang and Rust hash too, and map paths away
with `-fdebug-prefix-map` and `--remap-path-prefix`. To do: with
LN-1618's paths relative to the bakery's folder, the GUID depends on
the program only.

#### LN-1623: Routines are described as returning nothing
- Status: fixed (2026-12-25, 7aba6ea): a routine giving a whole number, bit pattern, flag, character or choice has its result's type in the DWARF and the PDB (gdb's `finish` shows `Value returned is $1 = 300`); floats, records, text and arrays not yet (LN-1710)
- Source: building the PDB (LN-1587), 2026-12-12
- Rules: related LN-1586

The plain description the DWARF and the PDB are written from
(`codegen/debuginfo.rs`) has a routine's parameters but not its result,
so the DWARF's routines have no `DW_AT_type` and the PDB's procedure
types return `void`. For example, stepping out of
`twice__metres_i` (gdb's `finish`, Visual Studio's Step Out), a
debugger can't show the 300 it returns. To do: the result's type in the
description, from the checked routine, and in both formats.

#### LN-1624: The PDB gives no length to arrays whose length is known only when running
- Status: open
- Source: building the PDB (LN-1587), 2026-12-12
- Rules: related LN-1616

CodeView's array type (`LF_ARRAY`) has a fixed size in bytes, and no way
to read a count from memory, as DWARF's `DW_AT_count` expression does.
So an array parameter (its length in a word beside its address) is a
pointer to its first element, a text parameter a pointer to its first
character (not ended by a zero, so a debugger may show characters past
its end), and a collection's items a pointer to the first. For
example, `total__count_i`'s parameter `counts__count_i` shows as
`int64*` and its first element, 4, not `{4, 5, 6}`. Stored text, whose capacity is known, is described
whole: its length, then its characters to its capacity. Compared: C
arrays passed to a function are pointers in both formats; Rust's
slices are a structure of a pointer and a length, which Visual Studio
shows as an array through a `.natvis` file Rust ships beside its PDBs.
To do: a `.natvis` description for Lane's arrays, texts and
collections, put in the PDB as the linker's `/NATVIS` option does, if a Windows
debugger is checked (LN-1629).

#### LN-1625: Fixed point has no CodeView type
- Status: open
- Source: building the PDB (LN-1587), 2026-12-12
- Rules: related LN-108, LN-1612

CodeView has no fixed-point type (DWARF's `DW_ATE_signed_fixed`
has no counterpart), so a fixed-point value in the PDB is a structure
named by its delta holding its stored whole number:
`level__metres_q` (2.35, delta 0.05) is `fixed_delta_0_05 { stored =
47 }`, and a delta of 1/3 gives `fixed_delta_1_over_3`. Compared:
GNAT on Windows writes DWARF only, so Ada's fixed point has never had a
CodeView form; C and Rust have no fixed point. To do: a `.natvis`
entry per delta, showing `stored * delta` (LN-1624).

#### LN-1626: A PDB has one line per address, so a statement's later lines have no rows
- Status: open
- Source: building the PDB (LN-1587), 2026-12-12
- Rules: related LN-1596

A `DEBUG_S_LINES` block maps each address to one line, so the rows of
no length that the DWARF gives a statement's later lines (LN-1596) are
dropped, and at an address with two rows the last is kept. For
example, a breakpoint on the second line of a statement written over
two lines can't be set there, and a debugger moves it to the next line
that has code of its own. Code with
no line (`fail`'s, the entry point's) is CodeView's hidden line
0xF00F00, which `llvm-symbolizer` prints as line 15732480. Compared:
MSVC and Clang's CodeView do the same.

#### LN-1627: `llvm-symbolizer` names the wrong routine in a routine's later stretch
- Status: fixed (2026-12-12, 0e79f8c; owner decided (b)); since e48b508 (2026-12-25) no routine is split, so neither `S_SEPCODE` nor the extra publics are written
- Source: checking the PDB with `llvm-symbolizer` (LN-1587), 2026-12-12
- Rules: related LN-1587

A routine compiled in the middle of another (`twice__metres_i` inside
`main`'s code) splits it into stretches; the PDB describes `main` as
an `S_GPROC32` for its first stretch and an `S_SEPCODE` for each later
one, as MSVC does for code moved by profile-guided optimisation. The
lines are right, but `llvm-symbolizer` ignores `S_SEPCODE` and takes
the routine before the address: `0x140001C14` is `values.lane:35`
named `twice__metres_i`, not `main`. Options: (a) as built, right for
debuggers that read `S_SEPCODE` (Visual Studio, WinDbg; unchecked,
LN-1629); (b) also a public symbol named `main` at each later stretch,
which LLVM's tools fall back to; (c) each later stretch its own
`S_GPROC32`, named `main.part1` (as GCC names `main.cold` and Clang
`main.cold.1`), which every reader understands but which names a
routine that the program doesn't have. Compared: MSVC uses
`S_SEPCODE`; GCC and Clang split cold code into routines of their own;
Rust (LLVM) does the same as Clang. Recommended: (b), which changes
only the PDB; (c) if a Windows debugger also gets it wrong.

#### LN-1628: No `.pdata` or `.xdata`, so Windows debuggers may not walk Lane's stack
- Status: fixed (2026-12-12, 718f9a3): decided (owner) (c); `.pdata` and `.xdata` only with `--debug-info`, worked out from the machine code (`native/unwind.rs`), in sections after the image; Windows' own `RtlVirtualUnwind` walks `values` and `fails` from every instruction run (`unwind_tests.rs`)
- Source: building the PDB (LN-1587), 2026-12-12
- Rules: R110; related LN-1617

Windows x64 debuggers walk the stack from each routine's unwind
information (`.pdata` and `.xdata`), not from frame pointers, and a
routine with none is taken as a leaf (its return address at `rsp`).
Lane writes none, so a backtrace stopped inside a Lane routine after
its prologue is probably wrong past the first frame (unchecked: no PDB
debugger ran, LN-1629). Lane's own routines keep an rbp chain (`push
rbp; mov rbp, rsp; sub rsp, N`), but the runtime's don't (`start`:
`sub rsp, 0x28`; `fail`: `push rbx; push rsi; sub rsp, N`). For example,
`bt` stopped in `twice__metres_i` should show `main` then `start`.
Options: (a) as built; (b) `.pdata` and `.xdata` in every Windows
build, which changes the plain executable and also gives crash dumps
and profilers their stacks; (c) only with `--debug-info`, in sections
after the image as `.dbgdir` is, so the code and data stay the same.
Compared: MSVC, MinGW's GCC, Clang and Rust write `.pdata` and
`.xdata` in every x64 Windows executable, and recent Go releases do too.
Recommended: (c) now, since it keeps LN-1610's promise that a build
without the flag is unchanged; (b) when a Windows tool other than a
debugger needs it.

#### LN-1629: No debugger that reads PDB was run
- Status: fixed (2026-12-25, a4d1621): LLDB reads the PDB (its native reader): breakpoints, `bt` to `start`, values and stepping work, with the gaps in LN-1732, LN-1733 and LN-1735; Visual Studio, WinDbg and VS Code's C/C++ debugger still unchecked
- Source: checking the PDB (LN-1587), 2026-12-12
- Rules: related LN-1587, LN-1613

There is no Visual Studio, WinDbg or cdb here, LLDB stops as it starts
(LN-1613), and the MinGW gdb reads only DWARF, so a `--debug-info`
build on Windows has no debugger here; `--debug-info=embedded` is the
build for that gdb (checked: `break values.lane:5`, `bt`, `info
locals`, `finish`). The PDB was checked by LLVM's readers:
`llvm-pdbutil dump --all` reads every stream with no warning (`values`,
`fails` and 50 Advent of Code programs), `llvm-pdbutil pretty -native`
lists the types and symbols, `llvm-symbolizer --obj=x.exe` maps each
statement's address to `x.lane:LINE`, and `llvm-readobj
--coff-debug-directory` reads the record; and by the crate's own
reader (`pdb_tests.rs`), which shares no code with `pdb.rs`. To do:
the README's checks in Visual Studio or WinDbg (a
breakpoint on `values.lane:5`, then `k` and `dv`), and in VS Code's C/C++ debugger.

#### LN-1630: Windows can't restore r12 to r15 past the main procedure
- Status: open
- Source: building `.pdata` and `.xdata` (LN-1628), 2026-12-12
- Rules: related LN-1125, LN-1617

Every other routine saves the kept registers it uses on its stack
(`mov [rbp-8], r12`), which an unwind code describes, but the main
procedure keeps its caller's r12 to r15 in static memory (LN-1125),
and no unwind code can say "this register is at a fixed address". So
a debugger walking the stack out of `main` shows `start`'s r12 to r15
as `main`'s own values, not `start`'s. For example, in the test that
has Windows walk `values`' stack, `start`'s r12 came out 0x96 where
it was 0, and the test compares only rbp and the return address past
`main`. The return addresses, rbp, and so the backtrace itself are
right; only those four registers in the outer frame are wrong, and
nothing in a Lane program reads them there. The DWARF doesn't describe
them either (`.debug_frame` has no rule for them in `main`). Options:
(a) as built; (b) the main procedure saves them on its stack like any
other routine, which changes the code (and so every plain build).
Compared: MSVC, GCC, Clang and Rust always save kept registers on the
stack in the prologue, where unwind codes describe them; Go's own
calling convention leaves every general register to the caller to
save, so it has almost none to describe. Recommended: (a), unless a debugger user needs `start`'s
registers.

#### LN-1631: The PDB names `main` three times in its public symbols
- Status: fixed (2026-12-25, e48b508): with each routine one stretch, the PDB has one public per routine and `b main` sets one location
- Source: the public symbols at later stretches (LN-1627 (b)), 2026-12-12
- Rules: related LN-1627, LN-1629

For LN-1627, each later stretch of a split routine has an `S_PUB32`
of its own, named after the routine, so `values`' PDB has three
publics named `main` (at `0001:2732`, `0001:3092` and `0001:3246`).
`llvm-symbolizer` now names `0x140001C14` `main`, as it should, and
`llvm-pdbutil` reads the table without a warning. But a debugger that
looks a name up among the publics may find three: WinDbg's `x
values!main` may list three addresses, and `bp main` may ask which
(unchecked: no PDB debugger ran, LN-1629). The `S_GPROC32` for `main`
is still one, and debuggers usually look names up there first.
Options: (a) as built; (b) LN-1627's (c) instead, a routine of its
own per stretch (`main.part1`), whose names are all different.
Compared: MSVC writes one public per routine and leaves split code to
`S_SEPCODE`; GCC and Clang name each split piece differently
(`main.cold`, `main.cold.1`), so neither has two symbols of one name.
Recommended: (a) until a Windows debugger has been tried (LN-1629).

#### LN-1632: The unwind tables are worked out from the machine code, so a new code shape stops a `--debug-info` build
- Status: open
- Source: building `.pdata` and `.xdata` (LN-1628), 2026-12-12
- Rules: R110; related LN-1628

`unwind.rs` decodes the finished code, follows every path from each
routine's entry, and works out each instruction's stack state; a move
of `rsp` or `rbp` that no unwind code describes (an `and rsp, -16`,
say, or a reserve of a size known only when running) stops the build
with L0701, and only with `--debug-info`, since a plain build writes
no tables. So a code generator change that a plain build accepts can
fail the debug build until `unwind.rs` learns the shape. A model of
Windows' unwinder checks every instruction reached against the
tables, and Windows itself walked the stack at the first run of each
instruction of `values` and `fails` (`unwind_tests.rs`); the other
programs' tables are checked by the model only, and an instruction
reached a second time, from a deeper stack, isn't walked again. A
Lane prologue (`push rbp; mov rbp, rsp; sub rsp, N`, then the saves
below rbp) is described as the equivalent `push rbp; sub rsp, 16F;
lea rbp, [rsp+16F]`, with no code for the rest of the reserve (LN-1730),
because Windows counts saved registers up from `rsp` or from the
frame's base, never down from `rbp`; the codes describe the same frame,
not the same instructions. Since LN-1617 the DWARF's frame descriptions
come from the same analysis, so a new code shape stops every
`--debug-info` build (LN-1711).
Options: (a) as built; (b) the code generator also says, as it emits
each prologue instruction, which unwind code it is (as `.seh_pushreg`
does), and `unwind.rs` checks one against the other. Compared: MSVC,
GCC (`.seh_pushreg`, `.seh_stackalloc`, `.seh_setframe`), Clang and
Rust (through LLVM) write the codes as they emit the prologue, and
trust it; Go's linker writes them from the stack-pointer changes it
records for each instruction. Recommended: (a), since working them out
from the bytes checks the code generator rather than trusting it. A
sweep of the projects (coreutils, Advent of Code, the examples) built
every program that builds without the flag with it too, once two
things it first stopped on were fixed: the model read a large frame's
size (a code's second slot) as a code of its own (AoC 2016 day 21 and
three others), and the runtime's `open` has three entries (reading,
writing, appending) that share one body (seven coreutils).

#### LN-1633: `--debug-info=embedded` writes no `.pdata` or `.xdata`
- Status: fixed (2026-12-25, 9a378d6): the embedded build writes `.pdata` and `.xdata` after its DWARF sections
- Source: building `.pdata` and `.xdata` (LN-1628), 2026-12-12
- Rules: related LN-1611, LN-1628

Only `--debug-info`, the PDB build, writes the unwind tables. The
embedded build is for MinGW's gdb, which walks the stack from the
DWARF's `.debug_frame`, and that describes Lane's routines and `fail`
but not the other runtime routines (LN-1617); where the DWARF has
nothing, gdb can read the image's unwind tables, which the embedded
build doesn't have.
Options: (a) as built; (b) the embedded build writes them too, after
its DWARF sections, which changes nothing else. Compared: MinGW's GCC
and Clang write `.pdata` and `.xdata` in every x64 executable,
whether or not it has DWARF too.
Recommended: (b), which costs little, when someone uses the embedded
build on Windows.

#### LN-1640: `lane help` and the editors' READMEs said built debugging was not built
- Status: fixed (07b5c3b, 109fbe7): `lane help` says the debugger steps backwards, over a call and into one; the VS Code README sends an executable to gdb and the other debuggers with what has been checked, and `editors/README.md` names `stepBackInto` for other DAP clients
- Source: building Step Back Into (LN-1620), 2026-12-12
- Rules: related LN-1585, LN-1586, LN-1620

`lane help`'s `debug --dap` paragraph ended "Stepping backwards is not
built yet (LN-1585)" after it was built, and the VS Code README's
Debugging section said an executable `lane build` makes "carries no
debug information yet (LN-1586)" after `--debug-info` was built. Each
was written when it was true and not changed when the work landed in
another file. Compared: Rust and Go keep their help in the code that
parses the flags, so a flag can't be added without its help, but a
paragraph about what a command does still goes stale the same way;
nothing here checks that a "not built yet" names a finding still open.
To do, if it happens again: a test that every "not built yet (LN-n)"
in `help.rs` and the READMEs names a finding whose status is open.

#### LN-1641: A client can't tell that `lane debug` answers `stepBackInto`
- Status: open
- Source: building Step Back Into (LN-1620), 2026-12-12
- Rules: related LN-1620

`stepBackInto` is a request of Lane's own: DAP has no way to say an
adapter answers a request DAP doesn't define, and the `initialize`
response lists only DAP's capabilities (`supportsStepBack`). So the
VS Code extension shows its Step Back Into button whenever a Lane
session is stopped, and with a `lane` older than this build the button
gets "`stepBackInto` is not supported" as an error message; another
editor's DAP client has to be set up by hand to send it. Options: (a)
as built, the extension and `lane` go together; (b) a capability of
Lane's own in the `initialize` response, `supportsStepBackInto: true`
(DAP clients keep capabilities they don't know), which the extension
reads with a debug adapter tracker (`registerDebugAdapterTrackerFactory`)
and turns into a context key for the button's `when`. Compared: Delve's
DAP server and debugpy answer requests of their own (debugpy's
`pydevdSystemInfo`, Delve's commands through `evaluate` in the
REPL) without announcing them, and their editors' extensions assume the
version they ship with, as (a) does. Recommended: (a) while the
extension and the compiler are in one repository and built together;
(b) once the extension is published on its own.

#### LN-1642: No step back out of a routine
- Status: fixed (2026-12-25, fe30c30, 807aa5b): `stepBackOut` in `lane debug --dap`, sent by a Step Back Out button in the VS Code extension; refused in the main procedure
- Source: building Step Back Into (LN-1620), 2026-12-12
- Rules: related LN-1585, LN-1602, LN-1620

Stepping backwards has Step Back (over a call), Step Back Into (into
one) and Reverse Continue, but nothing goes back to the call of the
routine the program is in from the middle of it: from the fifth
statement of `twice__metres_i`, getting to the line that called it
takes five Step Backs, or a breakpoint on the caller's line and Reverse
Continue. Step Back from a routine's first statement already goes out
to its call (LN-1602 (b)), so the place to stop at is known: the
position of the last statement started at the caller's depth, which the
session keeps (`latest`). Compared: gdb has `reverse-finish`, WinDbg's
Time Travel Debugging `g-u`, and Delve `rev stepout`; DAP has no
request for it, so it would be another request of Lane's own,
`stepBackOut`, and another button in the extension, as Step Back Into
is.

#### LN-1700: Step Out from a routine a module value calls runs to the end
- Status: fixed (fe30c30): such a routine is one level deeper than the module values' code (`debug::level`), as a routine the main procedure calls is one deeper than it
- Source: building Step Back Out (LN-1642), 2026-12-25
- Rules: related LN-1584, LN-1602, LN-1642

The debugger counted how deep the program is by its routines running,
with the module values' code at the main procedure's level, 1. A
routine that code calls (`constant BASE__COUNT_I :=
doubled__count_i(4__count_i);`) was then at level 1 too, so Step Out
from it waited for a statement shallower than 1, which never comes, and
ran on to the next breakpoint or the end; Step Over in it stopped at the
module values' next statement as if it were in the same routine; and
Step Back Out had no caller to go to. Now that code is level 1 and a
routine it calls level 2. Compared: gdb, Delve and debugpy step by
frames, and a static initializer's call (C++'s, Go's `init`) has its
caller's frame below it, so Step Out returns to it.

#### LN-1701: A routine a module value calls shows no caller in the call stack
- Status: fixed (fe30c30): below it, a `module values` frame at the call (`debug::frames_of`)
- Source: building Step Back Out (LN-1642), 2026-12-25
- Rules: related LN-1584, LN-1700

Stopped in a routine that the module values' code called, the call
stack showed that routine alone: the code that gives module values
theirs has no frame in the VM, so nothing showed where the call was
made or that the main procedure hadn't started. It is now shown below
the routine as `module values`, at the call, with the module values to
look at. Compared: gdb shows a C++ static initializer's caller as
`__static_initialization_and_destruction_0` and the runtime's frames
below it; Delve shows a Go package's `init` with the runtime's frames
below it.

#### LN-1702: Step Out in the main procedure runs on; Step Back Out there is refused
- Status: open
- Source: building Step Back Out (LN-1642), 2026-12-25
- Rules: related LN-1584, LN-1642

In the main procedure, which nothing called, Step Back Out is refused
with a message, as gdb's `reverse-finish` is in the outermost frame.
Step Out there runs on to the next breakpoint or the end, as debugpy's
and VS Code's JavaScript debugger's do; gdb's `finish` refuses it
instead ("not meaningful in the outermost frame"). For example, stopped
on `main`'s third statement, Shift+F11 ends the program, while Step
Back Out says no and stays. Options: (a) as built, each as its nearest
model does; (b) both refused in the main procedure, as gdb does; (c)
both go to an end: Step Out to the program's end, Step Back Out to its
start, as Reverse Continue with no breakpoint goes to the start.
Recommended: (a), since a person pressing Shift+F11 in VS Code expects
the run to go on, and going back to the start is already Reverse
Continue's.

#### LN-1703: gdb and Windows debuggers show an outcome as the record it is lowered to
- Status: fixed (2026-12-25, 4aadb71): in DWARF a structure holding the member and a variant part naming it, which gdb shows as `lane debug` does; in the PDB a union of the member and a structure per member; LLDB reads DWARF variant parts only in Rust's compile units, so it shows the member without its payloads (LN-1761)
- Source: building LN-1600 in `lane debug`, 2026-12-25
- Rules: related LN-1586, LN-1587, LN-1600

`lane debug` now shows an outcome by its member, opened into that
member's payloads only (LN-1600). The debug information `lane build
--debug-info` writes describes the record an outcome is lowered to
(`outcomes.rs`), as for any record (`native/codegen/debuginfo.rs` has no
case for outcomes), so gdb shows `write_result` as a structure whose
first field is the hidden `member__write_result member` and then every
member's payloads, the others' empty beside the one that counts. Read
from the code, not tried in gdb. Options: (a) as built; (b) in DWARF,
a variant part (`DW_TAG_variant_part` with the member field as its
discriminant, a `DW_TAG_variant` per member holding its payloads), which
is how Rust describes its enums and gdb and LLDB show them by their
variant; PDB has no variant, so there a union of one structure per
member, as Rust writes for Windows, which Visual Studio shows with all
members unless a natvis file picks one. Recommended: (b) once outcomes
overlap their payloads (the planned tag plus largest payload), since
the layout and the description should change together.

#### LN-1720: An expression isn't evaluated in a routine of another file
- Status: fixed (2026-12-25, 13fc0f2): an expression in a module's routine is checked inside the module, so it sees the module's names
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: R26; related LN-1584, LN-1591

`evaluate` checks an expression by copying the stopped routine, with the
expression put in it, into the program's own file (`debug/eval.rs`).
A routine of a module the program imports (`use local
common::parsing`) is checked in its own file, with that file's private
names, so the copy can't go in the program's file: in such a frame a
name or a path still shows (it is read from the frame), but any other
expression is refused with this ID. To do: give the copy to the
module's own check (`project.rs` loads each module through its own
parse, where a splice like `load_spliced`'s would go). Compared: gdb,
LLDB and Delve evaluate in any frame with the scope its debug
information describes, whichever file the function is in; debugpy
evaluates in the frame's own globals and locals.

#### LN-1721: Each new expression, and each new place, checks the whole program again
- Status: fixed (2026-12-25, 0f0a2e3): the modules checked for the first expression are reused by later ones in the program's own file (about 135 ms to 60 ms on 2016 day 21, release); what is left is checking the program's own file whole, and a module's frame still checks the modules again
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: related LN-1591

An expression is checked and lowered with the whole program around it,
once per expression and statement (kept, 64 at most); the same
expression at the same statement then runs at once. On 2015 day 2 (140
lines and a module), with a debug build of the compiler, the first
evaluate took about 0.65 s and the second 0.3 ms; a release build is
faster, not measured. A watch is checked again at every statement the
program stops at, so with several watches each step waits for each.
The place matters to the check (the names in scope, what is assigned
there (R112), which nullable values are known present), so the key
can't simply drop it. Options: (a) as built; (b) check only the copied
routine against the program already checked, which needs the checker
to take one routine at a time; (c) key by what the check depends on
(the names in scope, their assignment and presence) rather than the
statement. Compared: LLDB compiles each expression with Clang, which
is known to take noticeable time too; Delve's own evaluator and
Python's `compile` take an expression alone and are quick.

Measured on 2016 day 21 (541 lines, importing `common::parsing`, 399
lines) with release builds, 2026-12-25, seven runs each on a busy
machine, medians (fastest in brackets): an expression after the first,
at the same place or a new one, took about 135 ms (72 to 88 ms) and now
takes about 60 ms (36 to 43 ms); the first expression after the launch
about 150 ms (100 ms), now about 100 ms (68 ms). Two things changed:
the files the launch read are kept (LN-1722), so the bakery's checks
(each program block's file, each dependency's hash) and the recipes no
longer touch the disk, which was a fifth to a quarter of the time; and
the modules are checked once, for the first expression, and taken as
checked by each later one whose routine isn't in a module
(`project::Kept`), since an expression in the program's own file
changes no module. What is left is the program's own file, checked and
lowered whole: about 35 to 55 ms of the 60, most of it the range
analysis. An expression in a routine of a module (LN-1720) checks the
modules again, as that module changes: about twice the time. Going
further is (b), a checker that takes one routine at a time.

#### LN-1722: `evaluate` reads the modules, recipes and bakery from disk again
- Status: fixed (2026-12-25, 13fc0f2): `lane debug` keeps every answer the launch's load got from the file system (`project::Reads`) and loads each expression from them
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: related LN-1591

The program's own file is checked as it was at the launch, but its
modules, recipes and bakery are read again each time an expression is
checked. If one was edited after the launch, the expression is checked
against the edited text while the program runs the old one: a record
may have a field the running value hasn't, and a call of a module's
function runs its new code. To do: keep every source the launch read
(`Sources` has them) and load the expression's program from those.
Compared: gdb, LLDB and Delve read the debug information written when
the program was built, which can't change under them.

#### LN-1723: A procedure can't be called from `evaluate`, even when asked
- Status: open
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: R37; related LN-1585, LN-1591

An evaluated expression is checked as a function's body is (R37): it
may call the program's functions, which change nothing, but a procedure
or a built-in that reads or writes outside the program is refused
(L0622). So `shout()` or `parsed__entry_n(line__text)`, if that one is a
procedure, can't be tried from the Debug Console. Options: (a) as
built; (b) a word that asks for it, as Delve's `call`, which runs the
procedure on the evaluate's own VM: its output shown in the Debug
Console, its file built-ins refused, its changes to module values
thrown away; (c) run it in the program, as gdb's `call` and debugpy
do, changing the program's state, which a replay (LN-1585) could not
repeat. Compared: gdb, LLDB and debugpy run any call, side effects
included; Delve evaluates without calls unless asked with `call`.
Recommended: (a), or (b) if it is wanted; not (c).

#### LN-1724: The limit on an evaluation's steps is fixed
- Status: open
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: related LN-1591

An evaluation stops after 1,000,000 statements (`eval::STEPS`), so a
loop that doesn't end can't hold up the debugger. It can't be changed
from the launch, and a statement that is one built-in over a large
array counts as one, so the limit bounds statements, not time.
Options: (a) as built; (b) a launch field (`evaluateSteps`); (c) a
limit on time as well. Compared: LLDB's `expression` takes a timeout
(`--timeout`); debugpy warns when an evaluation runs for more than a few
seconds (`PYDEVD_WARN_EVALUATION_TIMEOUT`) and goes on waiting; gdb has
no limit, and a call is interrupted with Ctrl-C.

#### LN-1725: A view or an array operation can't be evaluated
- Status: open
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: R84; related LN-590, LN-1591

An evaluated expression follows the program's rules, so a view is read
only where it is written (L0823) and an array operation is never a
value by itself (L0920): `counts__count_i[first .. first + 1__count_i]`
and `xs__count_i + ys__count_i` are refused, though seeing part of an
array, or two added element by element, is a common thing to ask a
debugger. Options: (a) as built, the program's rules; (b) the debugger
gives such an expression a place to be stored, as `variable x := ...;`
would, and shows the copy. Compared: gdb shows part of an array with
`@` (`*a@3`), and Delve and debugpy take slices (`a[1:3]`).

#### LN-1726: Copy Value copies the summary of an array
- Status: fixed (2026-12-25, aef9090): `supportsClipboardContext`, and Copy Value gives every item, up to 100,000 in a value
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: related LN-1584, LN-1591

The variables view and `evaluate` show an array or a collection on one
line, cut after 8 items (`{0, 1, 2, 3, 4, 5, 6, 7, ... (10 items)}`).
`lane debug` doesn't say it answers DAP's `clipboard` context
(`supportsClipboardContext`), so VS Code's Copy Value copies that line,
not the value. To do: announce the capability and answer `clipboard`
with every item. Compared: debugpy announces the `clipboard` context
and answers it without the cutting its variables view does.

#### LN-1727: Hovering a path's field shows nothing
- Status: fixed (2026-12-25, 8888e51): the extension's `EvaluatableExpressionProvider` sends the whole path under the mouse
- Source: building expressions in `evaluate` (LN-1591), 2026-12-25
- Rules: related LN-1584, LN-1591

VS Code's hover sends the word under the mouse, so hovering
`level__metres_q` in `sample__probe.level__metres_q` asks for
`level__metres_q`, which is not a value there; a path or an expression
shows only when it is selected first. The extension has no
`EvaluatableExpressionProvider`, VS Code's way for a language's
extension to say what expression is under the mouse, which would send
the whole path the word is part of. Compared: without one, VS Code takes
the word by the language's word pattern, as here; the extensions of
languages with member access (`a.b.c`) supply one so a hover over `c`
shows `a.b.c`.

#### LN-1710: A routine that gives a float, a record, text or an array has no result type
- Status: open
- Source: describing routines' results (LN-1623), 2026-12-25
- Rules: related LN-1623

A routine's result type is now described (DWARF's `DW_AT_type`, the
return type of the PDB's procedure type) only where the code leaves the
result where a debugger looks for one: a whole number, a bit pattern,
a flag, a character or a choice, in rax. A float is in rax too, as its
bits, but the x64 conventions (Windows' and System V's), and so gdb,
LLDB and Visual Studio, take a float result from xmm0. A record, a
nullable value, text, an array or a collection is written where the
caller says (an address in an argument word), and both conventions also
give that address back in rax, which Lane's code doesn't. Described
anyway, `finish` would show a wrong value (a float read from xmm0, a
record read from whatever address rax holds), so such a routine is
described as giving nothing: gdb's `finish` shows no value, and `ptype`
says `void`. Options: (a) as built; (b) each `return` also copies a
float into xmm0 and an aggregate result's address into rax, an
instruction per return, which changes the code of every build, plain
ones too; (c) describe the result as a variable of the routine where it
is being built, as Go describes its results (`~r0`), so it shows among
the locals before the return but not as `finish`'s value. Compared: C, C++, Rust and Ada
(GNAT) follow the platform's convention, so their results are where
debuggers look; Go's own register convention isn't the platform's, and
Delve reads results from Go's description of them, (c). Recommended:
(a), unless floats or records are often stepped out of.

#### LN-1711: The call frame information is worked out from the machine code, so a new code shape stops every `--debug-info` build
- Status: open
- Source: describing every routine's frame (LN-1617), 2026-12-25
- Rules: R110; related LN-1617, LN-1632

`.debug_frame` now comes from the analysis `unwind.rs` makes the
Windows tables from: every path from each routine's entry is followed,
and each instruction's stack state becomes a rule for the CFA and the
saved registers, for every routine, the runtime's included. So what
LN-1632 says of the PDB build now holds for every `--debug-info` build:
on Linux, and with `--debug-info=embedded` on Windows, a move of rsp or
rbp the analysis doesn't know (an `and rsp, -16`, a reserve of a size
known only when running) stops the build with L0701, where before Lane
routines' frames were recorded as their prologues were emitted and the
rest of the runtime was left undescribed. The analysis needed one
change for Linux: the runtime keeps `/proc/self/exe` among its code,
after `read_file`, which the old decode, every byte from the first,
read as instructions and stopped on; now only what control reaches
from the routines' entries is decoded. The entry point isn't followed
(on Linux it moves rsp to a stack of its own with `lea`); it is the
outermost frame. A sweep built each of the 108 programs of the projects
(Advent of Code 2015, 2016 and 2026, coreutils, the examples) that
builds without the flag, for both targets, with `--debug-info` and with
`--debug-info=embedded` (432 builds), and none stopped. Options: (a) as
built; (b) a routine the analysis can't follow is left undescribed,
with a warning, rather than stopping the build; (c) LN-1632's (b): the
code generator says what each instruction does to the stack as it
emits it, and the analysis checks one against the other. Compared: GCC
and Clang write CFI directives (`.cfi_def_cfa_offset`, `.cfi_offset`)
as they emit each prologue and epilogue instruction, and the assembler
trusts them; Rust's come from LLVM the same way; Go's linker works out
each instruction's CFA from the stack adjustments the compiler recorded
for it, much as here but from the compiler's record, not the bytes.
Recommended: (a), as for LN-1632, since a table worked out from the
bytes checks the code generator rather than trusting it.

#### LN-1712: gdb 10 and LLDB show a block or column parameter as if laid out row after row
- Status: open
- Source: describing views' steps (LN-1616), 2026-12-25
- Rules: R84; related LN-1616

A parameter that may be passed a block or a column now has each
dimension's `DW_AT_byte_stride`, an expression that reads its step word
(`DW_OP_breg6 40; DW_OP_deref`), as DWARF 4 allows on a subrange and as
gfortran describes an array section. gdb 10.2 evaluates the steps (the
resolved type of `block__count_i` is 96 bytes long, 2 rows of 48) but
its C printing and indexing step by the element's size, so in
`total__count_i` the block `{{12, 13, 14}, {22, 23, 24}}` of a 4 by 6
grid prints as `{{12, 13, 14}, {15, 20, 21}}`, and
`block__count_i[1][2]` as 21, not 24; the column `{2, 12, 22, 32}`
prints as `{2, 3, 4, 5}`. LLDB 22.1 ignores the steps too, and reads
the block as `long long[3][3]`, its counts wrong as well. The VM's
debugger, `lane debug`, shows them right. gdb's Fortran mode is what
uses steps; whether a newer gdb does in C wasn't checked (only gdb 10.2
runs here). Options: (a) as built, DWARF that says the right thing,
which these debuggers don't apply; (b) describe such a parameter as a
structure of its first element's address, its lengths and its steps,
which every debugger shows truthfully, though not as an array; (c) a
pretty-printer for gdb and LLDB (Python) for Lane's views, shipped with
the compiler, as Rust ships printers for its slices and vectors.
Compared: gfortran and flang describe assumed-shape arrays this way and
rely on gdb's Fortran support; C has no arrays with steps; Rust's
`ndarray` views are shown through pretty-printers. Recommended: (a),
and try a newer gdb before (b) or (c).

#### LN-1713: In the PDB, a scope in several stretches has no `S_BLOCK32`
- Status: fixed (2026-12-25, 9f04d49): each stretch of such a scope is an `S_BLOCK32` of its own holding the scope's locals there, as C's sibling blocks are
- Source: describing locals' scopes (LN-1615), 2026-12-25
- Rules: related LN-1615, LN-1629

CodeView's lexical block, `S_BLOCK32`, is one stretch of code. A Lane
local's scope is often several: its block's code, and the failure path
of each check made there, which is at the end of the routine; a
routine compiled in the middle splits it again. Such a scope gets no
`S_BLOCK32`: its locals are written in the scope around it, each with
`S_DEFRANGE_...` records over its own scope's stretches only, as Clang
does with a block it can't describe in one range. So a Windows debugger
may list such a local outside its scope, with no value there (Visual
Studio says a variable with no range there is optimized away), where
gdb, reading DWARF's range lists, doesn't list it. A static local (the
main procedure's) is an `S_LDATA32`, which has no ranges, so
outside an `S_BLOCK32` it is listed everywhere in its routine, as
before: in `values`, `main` has two routines compiled in its middle, so
none of its scopes is one stretch, and all its locals are listed from
its first line. Options: (a) as built; (b) an `S_BLOCK32` for a
scope's first stretch, its locals described past it by their ranges
alone; (c) failure paths kept beside their checks rather than at the
routine's end, which changes the code. Compared: MSVC's C++ blocks are
one stretch each, since it keeps a block's code together; Clang writes
`S_BLOCK32` only for a block in one range, as here. Unchecked: no
debugger that reads PDB runs here (LN-1629). Recommended: (a) until a
Windows debugger is tried.

#### LN-1714: CodeView has no array steps
- Status: open
- Source: describing views' steps (LN-1616), 2026-12-25
- Rules: R84; related LN-1616, LN-1624

CodeView's array type, `LF_ARRAY`, is an element type, an index type
and a size in bytes: it has no stride per dimension, and no length read
from memory either (LN-1624). So a parameter that may be passed a block
or a column is, as any array parameter of a length known only when
running, a pointer to its first element (`block__count_i` is
`__int64*` in `llvm-pdbutil`), which is right for that element and
says nothing of the rest. Compared: C has no arrays with steps, so MSVC
never needs them; Rust shows its slices in Visual Studio through a
`.natvis` file, which can compute each element's address from the
first's and a step. To do, with LN-1624: a `.natvis` view of Lane's
arrays that reads each dimension's length and step from its argument
words, if a Windows debugger is checked (LN-1629).

#### LN-1730: LLDB read a Lane routine's unwind codes with its frame too large, so `bt` stopped or skipped `start`
- Status: fixed (2026-12-25, a4d1621): the reserve after `mov rbp, rsp` has no unwind code (`unwind.rs`); Windows' own `RtlVirtualUnwind` still walks `values` and `fails` from every instruction they run (`unwind_tests.rs`), and LLDB's `bt` reaches `start` (`lldb_tests.rs`)
- Source: running LLDB 22.1.2 on `--debug-info` builds (LN-1613, LN-1629), 2026-12-25
- Rules: R110; related LN-1628, LN-1632

The unwind codes described a Lane prologue as `push rbp; sub rsp, 16F;
lea rbp, [rsp+16F]; sub rsp, N-16F` (LN-1632). Windows takes no notice
of a reserve after `UWOP_SET_FPREG`: it sets rsp from rbp there,
whatever the codes after it did. LLDB's reader of `.pdata` and `.xdata`
adds every reserve to the frame's size, so past the `sub rsp` it looked
for the return address and the saved registers N-16F bytes too high.
For example, stopped at `values.lane:5` in `twice__metres_i`, `bt`
showed that one frame (the caller's address came out 0) and `thread
step-out` said "Could not create return address breakpoint"; stopped in
`fail` in `fails`, `bt` went from `main` straight to
`kernel32.dll`BaseThreadInitThunk`, without `start`. Now `bt` shows
`twice__metres_i`, `main at values.lane:35`, `start + 64`, then
Windows' own two frames, and step-out works. Compared: MSVC and Clang
reserve the whole frame before setting the frame pointer (clang-cl 22
with frame pointers writes `PUSH_NONVOL rbp; ALLOC_LARGE 368;
SET_FPREG 0x80`), so neither writes a reserve after `UWOP_SET_FPREG`
and LLDB never meets one; Rust goes through LLVM and does the same.

#### LN-1731: LLDB put a breakpoint on a routine at its first statement written over several lines
- Status: fixed (2026-12-25, a4d1621): each Lane routine's first statement row is `prologue_end` (`dwarf.rs`), as Clang marks it
- Source: running LLDB 22.1.2 on `--debug-info=embedded` builds (LN-1613), 2026-12-25
- Rules: related LN-1596

LLDB keeps one row of a line table per address. Where two rows share
one, it keeps the second and marks it the end of the prologue (a rule
its source gives for GCC's tables), and with no `prologue_end` in
the table it takes that mark for the end, if it is among the routine's
first six rows. The rows of no length that LN-1596 gives a statement's
later lines share the statement's address, so `b main` in `values`'
DWARF build stopped at `main + 91 at values.lane:22`, the record
written over lines 22 to 25, after the four statements of lines 18 to
21 had run. Now it stops at `main + 39 at values.lane:18:5`. The PDB
build stopped at line 18 already: CodeView has no rows of no length
(LN-1626). Compared: Clang writes `prologue_end` on the first row after
each prologue; GCC writes a row at a routine's start and another past
its prologue, which share an address only when the prologue is empty,
the case LLDB's rule is for.

#### LN-1732: LLDB's PDB reader skips `S_SEPCODE`, so a routine's later stretches belong to no routine
- Status: fixed (2026-12-25, e48b508): each routine's code is one stretch, callees before callers, so there is no `S_SEPCODE` for LLDB to skip: values in all of `main`, no phantom frame, `step` into calls
- Source: running LLDB 22.1.2 on `--debug-info` builds (LN-1629), 2026-12-25
- Rules: related LN-1627, LN-1631

A routine compiled in the middle of another (`twice__metres_i` in
`values`' `main`, `bumped__count_i` in `fails`' `main`) splits it into
stretches, and the PDB describes each later one with `S_SEPCODE`
(LN-1627). LLDB's native PDB reader takes no notice of `S_SEPCODE`: its
`main` covers the first stretch only (`image dump symfile`: `ranges =
[0x140001aac-0x140001bdc)`), and an address in a later stretch has the
public symbol of LN-1627 (b) and its line but no routine. So, in a later
stretch (all of `fails`' `main` after its prologue): `frame variable`
shows nothing, not even the values in r12 to r15 (`small__count_i`);
`b main` sets three locations (LN-1631), the later two at `main + 27`
and `main + 40` with no line shown, so a run stops in `main` three
times; `step` on a call (`values.lane:36`) goes to the next stretch
(`main at values.lane:36` again) and not into `total__count_i`; and
`bt` has a frame that isn't there (`frame #1: 0x0000000000000096`
before `start + 64`; `finish` then says the return address 0x96 isn't
code), because for the frame it stopped in LLDB reads the stretch's
instructions as a routine's entry and doesn't use its `.pdata` entry,
which is right (`image show-unwind`: CFA = rbp + 16) and which it does
use for the frames above. The DWARF build has none of this: one
subprogram with `DW_AT_ranges`, whose twelve values LLDB lists at
either later stretch. Options: (a) as built; (b) LN-1627's (c), each
later stretch an `S_GPROC32` of its own (`main.part1`) with the
routine's values described again, which LLDB reads as a routine
(unchecked whether its `bt` from there is then right: it may still read
the stretch as an entry); (c) no routine compiled in the middle of
another, which changes the code of every plain build. Compared: MSVC
writes `S_SEPCODE` only for code that profile-guided optimisation
moves; GCC and Clang make split code a routine of its own
(`main.cold`), which every reader understands, and Rust does as Clang.

#### LN-1733: LLDB shows none of the main procedure's values in static memory from the PDB, and from DWARF only with `-g`
- Status: open
- Source: running LLDB 22.1.2 on `--debug-info` builds (LN-1629), 2026-12-25
- Rules: related LN-1125

The main procedure keeps its values in static memory (LN-1125), but for
those in r12 to r15: an `S_LDATA32` inside its `S_GPROC32` in the PDB,
a variable at a `DW_OP_addr` in DWARF, as C describes a function's
`static` values. LLDB's PDB reader shows no `S_LDATA32` inside a
procedure: in `values` at line 34, `frame variable` (and `frame
variable -g -s`) lists `distance__metres_i` and the three fixed-point
values, and `frame variable sample__probe` says "use of undeclared
identifier". It does the same to C: clang-cl 22's `static long long
kept;` in a function isn't shown either. From DWARF, LLDB lists them
only with `frame variable -g` (as STATIC), or by name; plain `frame
variable` shows the four in registers. gdb's `info locals` lists them
all. Options: (a) as built; (b) in the PDB, each also as a module-level
`S_LDATA32`, which LLDB shows with `-g` (a name could then be both a
module value's and the main procedure's); (c) the main procedure's
values in its frame, as every other routine's (LN-1125's question, and
a change to the code). Compared: C's `static` values in a function
have the same gap in LLDB's PDB reader; Rust has no such values (its
statics are module items).

#### LN-1734: LLDB takes an array's length given as an expression for the expression's size
- Status: fixed (2026-12-25, 32adb67): a count known only when running names an artificial variable that reads the length word, as Clang describes variable-length arrays; LLDB shows the right length, but only one such dimension (LN-1760)
- Source: running LLDB 22.1.2 on `--debug-info=embedded` builds (LN-1613), 2026-12-25
- Rules: related LN-1616, LN-1624

In DWARF, an array whose length is known only when running (an array
parameter, text's characters in use) has a `DW_AT_count` that is an
expression reading its length word. LLDB doesn't evaluate it: it takes
the expression's length in bytes for the count. A parameter passed five
counts shows `(long long[3]) counts__count_i = ([0] = 7, [1] = 7,
[2] = 7)` (`DW_OP_breg6`, an offset, `DW_OP_deref`: three bytes);
`greeting__text[16__count_i]` holding "hello there" shows `(unsigned
char[10]) greeting__text = "hello ther"` (`DW_OP_addr` and its 8 bytes,
`DW_OP_deref`: ten), and the text passed on `words__text="hel"`.
`values`' `counts__count_i` came out right only because it has three.
gdb evaluates the expression. Options: (a) as built, right in gdb and
wrong in LLDB; (b) each such count a reference to an artificial
variable whose place is the length word, as Clang describes a C
variable-length array (`DW_AT_count` naming `__vla_expr0`), which LLDB
reads (by the variable's name, in the frame) and gdb too; the variable
then also shows in `frame variable`, under a name to choose. Compared:
Clang's form for C99's arrays is (b); Rust's slices are a structure of
a pointer and a length, which LLDB shows through Rust's own formatters.

#### LN-1735: The PDB's compile unit has no source file for LLDB
- Status: fixed (2026-12-25, 9459bd6): `S_BUILDINFO` with an `LF_BUILDINFO` in IPI; LLDB names the compile unit's file and dumps its line table
- Source: running LLDB 22.1.2 on `--debug-info` builds (LN-1629), 2026-12-25
- Rules: related LN-1587

LLDB's native PDB reader takes a module's source file from its build
information: an `S_BUILDINFO` in the module's symbols naming an
`LF_BUILDINFO` in IPI, whose folder and file are `LF_STRING_ID`s. Lane's
PDB has none (its IPI is empty), so LLDB's compile unit has `file =
""`: `image dump line-table values.lane` says "No source filenames
matched", and `image lookup -v` shows `CompileUnit: id = {0x00000000},
file = ""`. Breakpoints by file and line, and the source shown at a
stop, are right: they come from the lines' own file table. Compared:
MSVC and Clang write `S_BUILDINFO` in every module (clang-cl 22: the
folder, the compiler, `c.c`, the PDB and the command line), and LLDB
names that unit `c.c`. To do: the three IPI records and the
`S_BUILDINFO`, with the IPI hash stream hashing them.

#### LN-1736: LLDB moves a breakpoint on a statement's later line to the next statement
- Status: open
- Source: running LLDB 22.1.2 on `--debug-info=embedded` builds (LN-1613), 2026-12-25
- Rules: related LN-1596, LN-1626

LLDB keeps one row per address (LN-1731), so it drops the rows of no
length that LN-1596 (b) gives a statement's later lines, and `b
values.lane:23`, inside the record written over lines 22 to 25,
resolves to `main + 143 at values.lane:26:5`, the next statement, in
the DWARF build as in the PDB build (LN-1626). gdb stops where the
statement starts. Options: (a) as built: gdb gets LN-1596's (b), LLDB
its (a); (b) no rows of no length, and gdb does as LLDB does; nothing
else in a line table gives an address a second line. Compared: GCC and Clang
write no rows of no length; a C statement's later line has rows only
for code of its own (an argument computed there), so a breakpoint on it
stops in the middle of the statement in both debuggers, or at the next
line with code.

#### LN-1740: A test program's tested file is named by its canonical path
- Status: fixed (2026-12-25, c6f8171): the tested file is named from the folder as given, not its canonical path; the debugger's workaround is gone
- Source: building task debugging (LN-1590), 2026-12-25
- Rules: related LN-1265, LN-1590

`project::load_spliced` reads the program a test program tests from
the bakery's folder joined to that program's file, and the folder it
uses is the canonical one (`Loader::root`'s second half). On Windows a
canonical path is a verbatim one, `\\?\C:\tmp\x\sys.lane`, and that is
the name `Sources` keeps for the file: `lane run`'s messages about it
show `--> \\?\C:\tmp\x\sys.lane:15:14`, and `lane debug` sent it as a
frame's source, which matched no editor's path, so a breakpoint in a
step was refused as "not part of the program". `lane debug` now names
such a path as an editor does (`debug::absolute`); the loader should
name the file from the folder as shown (the pair's first half), as it
names the test program's own file. Compared: rustc, Clang and GCC write
a path as it was given, and canonicalize only to compare two.

#### LN-1741: Going back to an earlier job starts the run again
- Status: open
- Source: building task debugging (LN-1590), 2026-12-25
- Rules: related LN-1585, LN-1590, LN-1603

A job runs inside the scenario's `run_until`: `tasks::run::instant`
calls `Vm::call_step` for each job, so the job's loop is a Rust call
nested in the scenario's, and where the scheduler is (which instant,
which tasks have run at it) is on the Rust stack, in neither the VM's
state nor the system's (`Live`). A snapshot can only be put back in the
stretch it was taken in (`debug/replay.rs`): within the job, or the part
of the scenario, the program is in, stepping back restores in place;
further back, the run starts again and runs silently to the snapshot's
stretch, as long as running to there took. The idle speed example's
100 ms is nothing, but a minute of a 1 kHz task is 60,000 jobs to run
through again on each such step. Options: (a) as built; (b) the
scheduler as part of the VM's loop: `run_until` keeps its place in
`Live` and calls a job's step as an ordinary VM call that returns to
it, so a job's frames are frames like any other and a snapshot of the
VM and `Live` is put back anywhere, at the cost of a scheduler step in
the loop that runs programs with tasks (not those without, LN-1582).
Compared: rr and WinDbg's Time Travel Debugging go back to any
checkpoint in about the same time wherever it is (rr's are forked
processes); gdb's `record full` undoes recorded changes one by one;
deterministic simulators (FoundationDB's simulation, TigerBeetle's
VOPR) replay from the seed to the point, as (a) does.

#### LN-1742: The Logical time scope shows a connection's values without their type
- Status: fixed (2026-12-25, 2975a1b): each connection shows with its item's type, and records open with their fields' types and real values
- Source: building task debugging (LN-1590), 2026-12-25
- Rules: related LN-1272, LN-1590

`lane debug`'s `Logical time` scope shows each shared value and each
channel's items as `values::show` would, with no delta and no type: a
fixed-point shared value shows its stored whole number of steps, as a
watched one does in a run's output (LN-1272), and the type column says
only `shared value` or `channel, capacity 4, 0 dropped`. The system
keeps a connection's range (`ConnPlan::range`) but not its type, which
only a step's or the scenario's parameter names. To do: each
connection's type from a parameter that takes it, shown as a local of
that type is. Compared: Delve shows a channel's buffered items with
their element type, and gdb shows a C variable's type with its value.
Built on the debugpolish branch: the type comes from a routine's
parameter that names the connection, and the scope says `shared value
of record probe` or `channel of whole range 0 .. 100, capacity 4, 0
dropped`, with the values at the delta that parameter declares and a
record opening into its fields with their types. A connection's item
can't itself be fixed point (a `_q` connection takes no delta, L0303),
so stored steps could show only through a record's field, which already
showed its real value; what was missing was the type.

#### LN-1743: Step Over at a job's end goes to whatever runs next
- Status: open (built as (a); for the owner to decide)
- Source: building task debugging (LN-1590), 2026-12-25
- Rules: related LN-1590, LN-1602

In `lane debug`, Step Over at a job's last statement goes where logical
time goes next: the next job's first statement, of whichever task, at
this instant or a later one, or the scenario's statement after its
`run_until` if no job runs before that. The stop is then on another
thread. Step Out of a job goes back to the scenario after its
`run_until`, and a step asked on an idle task's thread goes to that
task's next job. Options: (a) as built: a job takes no logical time
and what runs next is fixed, so the next job is the run's next
statement, as the next line is after a call returns; (b) the same
task's next job, the others run without stopping; (c) back to the
scenario, as Step Out does. Compared: Delve's `next` stays on the
goroutine it started on and lets others run, which is (b); gdb with
`set scheduler-locking step` keeps other threads still while stepping,
and by default lets them run; a deterministic simulator's log is in
logical-time order, as (a) steps. (b) and (c) are each one request
away under (a): Step Over on the idle task's thread, and Step Out.

#### LN-1760: LLDB shows one dimension of an array whose counts are known only when running
- Status: open
- Source: building LN-1734, 2026-12-25
- Rules: related LN-1616, LN-1712, LN-1734

LN-1734 gives each count known only when running an artificial variable
that `DW_AT_count` names, as Clang does for a C variable-length array.
LLDB 22 reads such a count only for one dimension (its own comment:
"Only 1-dimensional arrays are supported"): it takes the last
dimension's count for the first and leaves the inner rows of unknown
length, so `views`' block parameter, two rows of three, shows `(long
long[][]) block__count_i = ([0] = long long[] @ 0x..., [1] = ..., [2] =
...)`, rows as addresses. Before LN-1734 it took each count as the
expression's length in bytes, three here, and showed nine numbers,
`long long[3][3]`, which were wrong too. gdb 10.2 shows the block as
before, `{{12, 13, 14}, {15, 20, 21}}`. A C array `int a[n][m]` shows
the same way in LLDB. Options: (a) as built; (b) a parameter of two or
more such dimensions described as a pointer to its first element, as
the PDB does (LN-1624), which LLDB shows with `parray`; (c) a fix in
LLDB. Recommended: (a): the description is right, and gdb reads it.

#### LN-1761: LLDB drops an outcome's variant part in DWARF
- Status: open (built as (a); for the owner to decide)
- Source: building LN-1703, 2026-12-25
- Rules: related LN-1600, LN-1703

An outcome in DWARF is now a structure of its member and a variant part
with a variant per member holding that member's payloads (LN-1703).
gdb 10.2 shows the variant in use alone: `span__probe_read = {member =
PAIR__PROBE_READ, PAIR__PROBE_READ = {low__count_i = 3, high__count_i =
4}}`. LLDB 22 reads a variant part only in a compile unit whose
language is Rust and otherwise skips it, so it shows `(probe_read)
span__probe_read = (member = PAIR__PROBE_READ)` and no payload, and `p
span__probe_read.PAIR__PROBE_READ.low__count_i` fails. Before, it showed
the record with every member's payloads. (With the member inside the
variant part, as Rust writes it, LLDB showed `{}`; it is outside, as
GNAT writes an Ada discriminant.) Options: (a) as built: gdb by member,
LLDB the member only; (b) the record again: both show every payload,
neither by member; (c) a union of one structure per member, as in the
PDB: both show every member's structure; (d) a Python formatter for
LLDB shipped with Lane, as Rust ships `rust-lldb`; (e) a change to
LLDB to read variant parts in any language. Compared: Rust's enums show
by variant in LLDB through the Rust language plugin and its
formatters; a C compile unit has neither. Recommended: (a), with (d)
if LLDB users need the payloads.

#### LN-1762: Windows debuggers show every member's structure of an outcome
- Status: open
- Source: building LN-1703, 2026-12-25
- Rules: related LN-1600, LN-1703

CodeView has no variant, so in the PDB an outcome is a union of its
member and a structure per member holding that member's payloads
(LN-1703). LLDB shows `member = PAIR__PROBE_READ`, `LEVEL__PROBE_READ
= {level__metres_q = (stored = 0)}`, `PAIR__PROBE_READ = (low__count_i
= 3, high__count_i = 4)`, `MISSING__PROBE_READ = {}`; Visual Studio and
WinDbg would show the same union (unchecked: neither runs here).
`lane debug` shows `PAIR__PROBE_READ(3, 4)`. Options: (a) as built;
(b) a natvis file per program, embedded in the PDB as lld-link's
`/NATVIS` embeds one (the injected sources), whose entry for each
outcome shows the member and, by `Condition` on it, that member's
structure alone, as Rust's `enum2$` entries do. Compared: Rust writes
enums for Windows as such a union and embeds natvis files in every
PDB; C and C++ unions show every member. Recommended: (b) once Visual
Studio or WinDbg can be tried, since a natvis entry can't be checked
here.

#### LN-1763: gdb lists the variables a length is read through
- Status: open (built as (a); for the owner to decide)
- Source: building LN-1734, 2026-12-25
- Rules: related LN-1734

A count known only when running is now an artificial variable named
after its value: `counts__count_i__length`, or `block__count_i__length_0`
and `__length_1` for several (LN-1734, whose name was left to choose).
LLDB doesn't list them in `frame variable`; gdb 10.2's `info locals`
does (`counts__count_i__length = 5`, `greeting__text__length = 11`),
as it lists Clang's `__vla_expr0`. LLDB finds the variable by its name
in the frame, so the name must be one a C expression can name, and
unique in its routine. Options: (a) as built; (b) a name a Lane value
can't have, such as `__length_counts__count_i` (a Lane name doesn't
start with `_`), so it can't be read as a program's own; (c) Clang's
`__vla_expr0`, numbered per routine, which says nothing of its array.
Recommended: (a) or (b); (a) reads as the array's length.

#### LN-1764: The PDB's build information has no command line
- Status: open (built as (a); for the owner to decide)
- Source: building LN-1735, 2026-12-25
- Rules: related LN-1622, LN-1735

`S_BUILDINFO`'s `LF_BUILDINFO` names the build's folder, the tool, the
source file, the PDB and the command line (LN-1735). The tool is
written `lane`, not the path of the compiler that ran, and the command
line is empty, as clang-cl writes it with `-gno-codeview-command-line`;
LLDB reads only the folder and the file. Options: (a) as built; (b) the
compiler's path and the `lane build` arguments, as MSVC and clang-cl
write by default, which makes the PDB, and through its GUID the
executable, differ with the install folder and with the arguments (`-o`
paths), as LN-1622 found for the build folder. Recommended: (a), for
repeatable builds.

#### LN-660: Holes that name a bakery format are not built
- Status: fixed (7c8c88f): `{x:money}` names a format of the bakery of the file's own project (L0340), checked against the value's kind (L0341, L0342) and its unit (L0343), and shown the same on the VM and natively (`formats.rs`, `native/format_runtime.rs`); the keys are design notes 13.2's
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R21, R43, R53; related LN-236, LN-237, LN-484, LN-526

The bakery's `format` blocks are read and checked (`unit`, `base`,
`places`, `rounding`, `grouped`, `signed`, `width`, `align`,
`labelled`; L0884), and each bakery's formats are kept apart (LN-526),
but no hole can name one yet: `{TOTAL__DOLLARS_Q:money}` (LN-484)
needs the lexer to read `:` in a hole, the checker to find the format
in the bakery of the file's own package, and every engine to apply it.
Until then a value with no plain form is still L0860.

#### LN-661: `lane fetch` over the network
- Status: open (deferred)
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R34; related LN-521, LN-522

`lane fetch` copies a dependency from a folder or a `file:` URL. An
`https:` URL (or a registry, or a version control URL) is refused with
this ID; a copy put in the folder by hand is hashed. Downloading needs
an HTTP client and an archive reader in a compiler with no
dependencies, and a decision on what is fetched (an archive, or a
repository at a tag). Compared: Zig downloads a tarball and checks its
hash; Go fetches module zips through a proxy; Cargo uses a registry.

#### LN-662: The complexity lint is not built
- Status: open
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R41; related LN-075, LN-528

The `lints` block is read and checked (`cyclomatic`, `statements`,
`parameters`, `context_depth`, each 1 to 10,000, with HIS's defaults),
but nothing measures a procedure against them yet. When it is built,
its warnings on the Advent of Code and coreutils programs will need a
pass of their own.

#### LN-663: Tasks and interrupts in the bakery are not built
- Status: fixed (7ad1d00, bfaa10a): tasks, interrupts, shared values and channels are bakery blocks, checked against the program (LN-500 to LN-512)
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R34; related LN-520, the concurrency and timing proposal

The concurrency proposal puts tasks, interrupts, and their timing in the
bakery, in the same `key: value` form (LN-520). They are left out of
this build: a `task`, `interrupt`, `channel`, `partition`, or `schedule`
block is L0883, whose help names this ID.

#### LN-664: A dependency's types and units can't reach an importer
- Status: fixed (9558acf), option (b): a module's `.liner` declares the records, choices, outcomes, text types, and units its items use; an importer lists them in its `use` line (`use lib geodesy.distance { great_circle__nautical_miles_q, nautical_miles };`) and must list every one an imported item names unless a recipe it reads declares it (L0849); a listed type its own recipes declare too is L0846
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R43, R96; related L0849, LN-526

A type or unit that an imported signature names must come from a recipe
the importer reads too (L0849). Recipes apply by folder, and a
dependency's are in its own folder, which an importer outside it never
reads, so a dependency can export only functions over built-in types:
`great_circle__nautical_miles_q` from `geodesy` is L0849. Options: (a)
an importer reads the recipes of the packages it imports from, and their
types are named by package (Ada's `Geodesy.Distance_Type`); (b) a
package's `.liner` may declare the types its signatures use, as Ada's
package specifications do; (c) shared types live in a package of their
own that every side imports. Recommended: (b), which keeps a package's
public face in its `.liner`.

#### LN-665: Two programs from one file
- Status: fixed (584d8c4), option (a): one program per file; `[` is `bracket.lane` (`program bracket`), importing `evaluated__test_status` from `test` (`test.liner`); `compare.sh` builds every tool from its bakery block, with no `--start`, and still names the executable `[`
- Source: bakery build (d0992d0), 2026-11-27
- Rules: R45; related LN-527

A program block is named by its file's path (LN-527), so a file has one
program. coreutils' `test.lane` is two: `test` (`test__test_status`)
and `[` (`bracket__test_status`). Its block names `test`; `[` is still
built with `--start`. Options: (a) one program per file, so `[` moves
to `bracket.lane`, which imports the shared code; (b) a block may name
its file with a `file` key when its name differs. Recommended: (a),
which keeps one rule. (`[` isn't a name either, so its executable is
named by the build script.)

#### LN-666: Advent of Code programs can't be named in the bakery
- Status: decision needed (built as (b), bec0961): a part of a program's path may be digits alone, `program 2026::day07 {`, and each day's several starts have short names (LN-1107)
- Source: bakery build (d0992d0), 2026-11-27
- Rules: R45; related LN-527

The Advent of Code days sit in folders named `2015` and `2016`, which
are not names, so `program 2015::day01` can't be written; and each day
has several starts (`solve`, `example`, `check`), where a program block
has one. The Advent of Code bakery has a `project` block and no program
blocks, and every day is run with `--start`. Options: (a) folders named
`year_2015`; (b) path parts may start with a digit in the bakery only;
(c) leave practice projects on `--start`. Recommended: (c) for the
several starts, and (a) if the days are to be programs.

Built as (b), since LN-1107 needs each day to have a block: renaming the
folders would leave every owner's untracked `input_dayNN.txt` behind in
the old ones, and tomorrow's days go in `2026/`. A part is digits as
written (`2_015` and `0x7DF` name no folder), and a path names files,
so how code groups a number's digits doesn't apply: the bakery drops a
lexer diagnostic at such a part (L0107 now; LN-1402's `_` in four-digit
numbers, once built, would otherwise refuse `2015`). Cargo's `[[bin]]`
and GNAT's `for Main use` name programs by file path, digits and all.

#### LN-667: An array's memory counts 8 bytes an element
- Status: open
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R5; related LN-353, LN-525

LN-525 says every array, and the whole program's data and computed
stack, must fit in the target's memory. Stage 0 checks each array alone,
counting 8 bytes an element (the largest scalar), so a record element
can take more than it counts and a byte or character element less; the
module-level data is not summed. The stack is checked against
`stack__kibibytes` by `lane build` (L0888). Fix: size each element from
its type, as the native back end does, and sum the module-level arrays.

#### LN-668: Renaming an imported item with `as`
- Status: fixed (69ec387), decided as LN-1011 (a): `use local common.parsing { line_length__count_i as width__count_i };` gives an imported function, procedure, or constant its only name in the importing file, in modules too, on the VM and natively; the old name is undeclared there (L0605 says what it is imported as); a new name keeps the unit and the case and renames something (L0260, LN-1347); a type is refused (L0260, LN-1340); `as` is a source keyword in both lexers, `lane keywords` and the editor grammars
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R119; related LN-470, L0846

R119 allows `use lib geodesy_1_9.distance { great_circle__nautical_miles_q
as old_great_circle__nautical_miles_q }`. It is not built, so two copies
of a package can't both give the same name to one file (L0846); the
second copy must be edited to export another name.

#### LN-669: `--version` from the bakery's version
- Status: fixed (a38546c): a command's `--version` writes the program's name, the project's name, and its `version` (`head (coreutils) 0.0.1`); the form is LN-1858
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R100; related LN-243, LN-527

The `project` block's `version` is read and checked, and a dependency's
is compared with its pin, but a program's generated `--version` (LN-243)
waits for the `command` declaration.

#### LN-670: The bakery's block and key order
- Status: open
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R11, R117; related LN-520

The proposal (4, item 6) has the formatter put blocks in a fixed order
(project, dependency, format, target, program, lints, limits) and the
keys of each block too. Stage 0 has no formatter and checks no order,
only that each kind and key is written once.

#### LN-671: Which target a build uses without `--target`
- Status: fixed: decided 2026-11-28, option (a), as built
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R34; related LN-524

Built: the bakery's first `target` block for the system the compiler
runs on, or else that system's defaults (memory 1024 MiB). So a project
with `target pc { system: "windows-x86-64", memory__mebibytes: 512, }`
is checked against 512 MiB on Windows without `--target`. Options: (a)
as built; (b) always the system's defaults, the bakery's blocks only by
name; (c) a block marked as the default. Cargo and Zig default to the
host; Alire has no targets. Recommended: (a).

#### LN-672: A build is flat
- Status: fixed: decided 2026-11-28, option (a), as built
- Source: bakery build (c5ed8b8), 2026-11-27
- Rules: R119; related LN-470, LN-521

Built: every dependency of a dependency is pinned in the root bakery
too, by the name its dependent uses, at the same version (L0885, L0847),
and `use lib` inside a dependency names the root's dependencies. So one
folder per package, one hash each, and LN-470's one version falls out.
Options: (a) as built, as Go and Alire flatten; (b) each dependency
carries its own `dependencies/` folder, as npm nests. Recommended: (a).

---

#### LN-1380: Editors tell a type's name only where it is declared
- Status: decided (owner, 2026-11-30): accepted as built; colouring a type only where it is declared may read better
- Source: building LN-1317, 2026-11-30
- Rules: R31; LN-1317

The VS Code and Vim grammars coloured a type by its capitals. With type
names lower case they colour one after `record`, `choice`, `outcome`,
`type` and `encoding`; in a record literal (`point { ... }`), a `use`
list or a choice-indexed size it reads as a plain name, as a unit does
in a value's name. Notepad++ never coloured types. Expected, if the
colour matters: the literal's form (`name {` after `:=`) and the `use`
list, which a regex can see.

#### LN-1750: An expression couldn't be evaluated in a routine whose body rests on its `-- requires`
- Status: fixed (13fc0f2): the copy keeps its `-- requires`
- Source: measuring LN-1721 on 2016 day 21, 2026-12-25
- Rules: R37; related LN-1591, LN-1720

`evaluate` checks an expression in a copy of the stopped routine
(`debug/eval.rs`), and the copy dropped all its contracts, `-- requires`
among them. A `-- requires` is what the body may assume, so a check in
the body that rests on it failed in the copy: in 2016 day 21's
`run_scramble`, whose `-- requires` says both passwords hold letters,
every expression was refused with the L0909 of a call further down
(`after_steps__password` needs `password__password.used() > 0`), however
simple the expression. The copy now keeps its `-- requires` and drops
only what is checked at its callers or its end (`-- ensures`, its
recursion's measure), since it is never called. Compared: gdb, LLDB and
Delve evaluate against debug information and never check the frame's
routine again, so they have no such step to get wrong; Lane's evaluate
does, because it reuses the checker (LN-1591).

#### LN-1751: A step's connection parameter showed its number as its value
- Status: fixed (2975a1b): shown as the connection
- Source: building LN-1742, 2026-12-25
- Rules: related LN-1590, LN-1742

A connection is passed to a step, a scenario or a procedure as its
number in the running system (`tasks::run`), so `lane debug`'s Locals
showed `speed__rpm_i_shared = 1`, typed `shared of whole range 0 ..
9000`, which reads as a speed of 1 rpm; evaluating the name gave the
same. A connection parameter is now shown as the `Logical time` scope
shows the connection: a shared value's value and what is published and
not seen yet, or a channel's items, with its item's type (LN-1742).
Compared: Delve shows a Go channel parameter as the channel, with its
buffer and length, not as the pointer it is passed by; gdb shows a C
handle as the number it is, which is why programs that pass handles
add pretty-printers.

#### LN-1752: `evaluate` checked an expression for the default target, not the launch's
- Status: fixed (13fc0f2): checked with the launch's options
- Source: building LN-1722, 2026-12-25
- Rules: related LN-524, LN-1591, LN-1595

A launch may name a `target` (LN-1595), whose memory limit the program
is checked against, but `evaluate` loaded each expression's program with
no target (`debug/eval.rs`), so with a bakery whose first target for
this system differs from the one launched, an expression was checked
against other limits than the running program, and could be refused
where the program's own code was accepted, or the other way round. The
launch's options are now kept with what it read (LN-1722) and used for
every expression. Compared: gdb and LLDB evaluate against the debug
information of the build they are attached to, so the target can't
differ.

#### LN-1780: Each offset recorded while compiling a routine must move with its code
- Status: open
- Source: laying out each routine's code as one stretch (LN-1732 (c)), 2026-12-25
- Rules: related LN-1627, LN-1631, LN-1732, LN-444

A routine is still compiled at its first call, in the middle of its
caller, because the call needs what only compiling the callee finds
(its result's type and capacity, its stack, its parameters); when it
ends, its code moves to just before its caller's (`Asm::end_routine`).
The encoder moves what it keeps (instruction starts, label and symbol
references, bound labels), and the code generator moves the offsets it
recorded for the debug information: the caller's own state
(`FnState::moved`: its prologue, epilogues, failure paths, the
instructions reached, the parameters loaded), the routines finished
inside the moved one (`RoutineRecord::moved`) and the statements'
starts. An offset kept anywhere else, and not added there, would still
point where the code was before it moved. The code would stay right,
since every jump, call and data reference goes through a label or a
symbol the encoder moves, but the debug information or the listing
would be wrong for each routine compiled at a call. A debug check
catches two routines' code overlapping, not a wrong offset inside one;
the listing and debug-information tests compare against the code for
`values`, `fails` and the projects they build. Options: (a) as built;
(b) the offsets kept relative to the routine's start, so nothing
recorded inside a routine moves; (c) each routine compiled into a code
buffer of its own and placed when the program is finished. Compared:
GCC and Clang compile and emit one function at a time, since a C call
needs only the callee's declaration, not facts from compiling it; Rust
(LLVM) and Ada (GNAT, through GCC) do the same; Cranelift compiles each
function into its own buffer, and Go's linker lays out functions the
compiler built apart, which is (c). Recommended: (a) while the recorded
offsets are this few; (c) if routines are ever compiled in parallel.

#### LN-1781: The front end takes about a minute on one 328-line test program
- Status: open
- Source: running the native tests for LN-1780, 2026-12-25
- Rules: related LN-1780

`shared::AOC_2016_FIXES` in `main.rs` (the fixes found writing AoC
2016 days 1 to 5: 328 lines, of which `main` is 240) takes a release
build of 36a698b 52 s for `lane check`, 68 s for `lane ir`, 49 s for
`lane flow` and 54 s for `lane build`, on a machine running other work
too; the 115 programs of the projects that build natively took 3.5
minutes all together, for both targets, plain and with `--debug-info`,
8 at a time. So `differential::aoc_2016_fixes_match_the_vm` takes 529 s
on its own in a debug build, the longest of `cargo test` by far, on
main as with LN-1780's change. Every command is slow, so it is in what they share, the
checker or something before it; which pass, and what in `main` makes
it slow, isn't known. Options: (a) as it is; (b) find the pass, by
timing each on this program, and make it linear in the length of a
routine. Compared: rustc (`-Z time-passes`) and GCC (`-ftime-report`)
report each pass's time, which is how such a pass is found; Lane has
no such report (`lane timing` is the program's timing, not the
compiler's). Recommended: (b).

## Certification

#### LN-143: Do `and` and `or` stop early? (D1)
- Status: decided (R106, 683f659)
- Source: certification D1
- Rules: R106

Yes: left to right, stopping once the result is known; coverage is
masking MC/DC.

#### LN-144: `xor`, `==` and `!=` on flags (D2)
- Status: fixed (fe94f98): `xor` works on flags, on every engine and natively; `==` and `!=` with a flag on either side, two flags or a flag and `true` or `false`, are L0838, whose help writes `p`, `not p`, `a xor b` or `not (a xor b)`. The coreutils, AoC 2016 day 18 and a Taster test now write `xor`
- Source: certification D2, 3.6, section 7; AoC 2016 finding 37
- Rules: R63, R106

`xor` on two flags passed the checker and then stopped on every engine;
it is now refused when checking (L0834, c08bef2), though the notes allow
it. Recommended: (a) `xor` works on flags, and `==` and `!=` between
flags count as Boolean operators (Taster already counts them so).

#### LN-145: Must every inserted check be removable by proof? (D3)
- Status: fixed (R115, 34ee550): `lane build --proven` and `lane check --proven --start` refuse while any check the listing keeps remains, and list each (L0853), human or JSON; today's counts are LN-221
- Source: certification D3, 4.6, 4.7 item 7; safety risk 2, native, next 1
- Rules: R100

Recommended: (a) a certified build has no run-time checks; one the
prover can't discharge is a compile error. The alternative keeps checks
in flight code, routed to a declared safe-state handler, with branches
no test can take. Needs LN-080, LN-032 and LN-018.

#### LN-146: The source for traceability once modules are merged (D4)
- Status: decided (owner, 2026-11-26): requirements trace to both the files as written and the merged program
- Source: certification D4

Recommended: (a) the files as written. Stage 0 already follows it.

#### LN-147: Coverage of shared branches, `compare` and choice tables (D5)
- Status: decided (owner, 2026-11-26): every member listed on a shared branch must be exercised; a project may opt into per-entry coverage of tables in the bakery
- Source: certification D5, 7.7

Recommended: (b) each member once at Level A. Taster counts it for `on`,
but not yet for choice-indexed tables or `compare`.

#### LN-148: A flag computed with operators and used later (D6)
- Status: decided (owner, 2026-11-26): a stored condition counts where computed and again where it steers
- Source: certification D6

Recommended: (a) counted where it is written, and again where it steers
control flow.

#### LN-149: Restart counters (D7)
- Status: decided (owner, 2026-11-26): a restart counter only where `.restarts()` is read
- Source: certification D7
- Rules: R77

Recommended: (b) a counter only where `.restarts()` is read. Native code
follows it; the bound for never-ending contexts is LN-012.

#### LN-150: Contracts in certified builds (D8)
- Status: fixed (43de500): a proven build has no code for proof lines and refuses each one not proved (L0909, L0917). Decided by the owner, 2026-11-26: contracts are proof obligations only in proven builds, no code
- Source: certification D8

Recommended: (a) proof obligations only, no code.

#### LN-151: Packaging the qualified tools (D9)
- Status: decided (owner, 2026-11-26): qualified tools ship as a second small executable in the same download (also lets a project substitute other qualified tools)
- Source: certification D9, 7.7

Recommended: (b) the qualified functions as a second small executable in
the same download.

#### LN-152: No object-code listing
- Status: fixed (c08bef2)
- Source: safety native

`lane build --listing` lists every instruction under its source line or
a catalogued piece of inserted code, snapshots (for-each copies)
included.

#### LN-153: The listing checker
- Status: open
- Source: certification 4.7 item 1; safety native

The listing is written from the compiler's own tags; only the decoding
is independent. A separate, qualified checker must confirm each
instruction against its template.

#### LN-154: Template IDs per source operation
- Status: fixed (141dcf3): every IR instruction has a template ID, its opcode and machine type (`add/i64`, `store_index/char`), shown by `lane ir`; native code has one template per ID (notes 13.11). Tagging each listed instruction with its ID is part of LN-323
- Source: certification 4.7 item 2

#### LN-155: The condition table for Taster
- Status: open
- Source: certification 4.7 item 3

#### LN-156: The published catalogue and the runtime's evidence
- Status: open
- Source: certification 4.7 item 4; safety native

Requirements, tests and object-level MC/DC per catalogue entry and per
runtime routine; the runtime is target software that needs its own
evidence.

#### LN-157: Data and the memory map aren't listed
- Status: open
- Source: certification 4.7 item 5

#### LN-158: Hashes of the sources and toolchain in the listing
- Status: open
- Source: certification 4.7 item 6

#### LN-159: Taster measures the VM, not the executable
- Status: fixed in part (d14f204): Taster measures the shared IR, which without its probes is exactly what native code compiles (a test checks it on every project program); object-code coverage (the templates' own branches, the runtime) is still not measured (certification 7.2, 7.7)
- Source: certification 7.7

#### LN-160: Requirement IDs and the test harness
- Status: open
- Source: certification 7.7

Taster can't yet refuse a test without a requirement ID (F04, F11).

#### LN-161: Taster recognizes flags by form, not by type
- Status: open
- Source: certification 7.7

#### LN-162: Claims about the certification process
- Status: decided (certification section 5)
- Source: review 11-18 other

Test generation and developer contracts aren't independence, and a
prover that reduces testing is TQL-4. Section 5 sets each tool's level;
the compiler is verified per build, not qualified.

---

## coreutils

The process interface (notes 13.10) was added for coreutils in the
smallest form that fits Lane's rules. Each piece is a placeholder for the
owner to redesign, ideally as standard-library modules (R72), so each is
`decision needed`.

#### LN-163: Program arguments (provisional)
- Status: decided (owner, 2026-11-26): `argument_count()` and `argument(k)` are removed once `command` exists; raw-word tools use a positional queue of remaining words. `command` is built (a38546c) and a command with no options reads its words raw (LN-1862); the removal is the step left, LN-1850
- Source: notes 13.10; coreutils status, blockers note
- Rules: R45, R72

`argument_count()` and `argument(position)` are built-ins rather than a
parameter of the start, so any procedure can read them. `argument(k)` is
a view of the argument's bytes (`byte`, LN-246); one longer than 65_536
bytes stops with L1011.

#### LN-164: The exit status (provisional)
- Status: fixed via LN-197 (a7066e0)
- Source: notes 13.10
- Rules: R7, R37

`set_exit_status(status)` sets the status for a normal end, so every
path still ends in `return`. A run-time error always exits with 1.

#### LN-165: Raw bytes as a `Byte_Chunk` (provisional)
- Status: fixed via LN-246 (a7066e0)
- Source: notes 13.10; coreutils finding 3, blockers note
- Rules: R21, R84

Arguments and reads come as fixed 64 KiB chunks of `bits8`, and every
use repeats `[first for NAME.size__count_i]`. Suggested: a view of the
used part.

#### LN-166: Standard output and standard error (provisional)
- Status: fixed (399cd16) as decided (owner, 2026-11-25): a failed write is the outside world's failure: every engine exits 1 quietly, as GNU tools do (LN-361)
- Source: notes 13.10

`write_output` and `write_error` write exactly what they are given. A
closed pipe stops `lane run` with L1022 and ends a Linux executable by
`SIGPIPE`'s default action.

#### LN-167: Reading files and standard input (provisional)
- Status: decided (owner, 2026-11-25): keep outcomes; an opaque `File` handle; procedures only; paths relative to the current directory; new files 0666 less the umask
- Source: notes 13.10; coreutils blockers note
- Rules: R38

`open_file`, `read_chunk` and `close_file` give outcomes. A file number
is a plain whole number a program could forge, and paths are relative to
the current folder, unlike `read_file`'s.

#### LN-168: Writing files (provisional)
- Status: decided (owner, 2026-11-25): keep outcomes; an opaque `File` handle; procedures only; paths relative to the current directory; new files 0666 less the umask
- Source: notes 13.10
- Rules: R37, R38

`create_file`, `append_file` and `write_file` give outcomes; a created
file gets mode 0666 less the umask.

#### LN-169: The current folder (provisional)
- Status: decided (owner, 2026-11-25): UTF-8 for every path on every system; the word is "directory" (`current_directory()`)
- Source: notes 13.10

`current_folder()` gives the path as bytes; on Windows it is converted
from UTF-16 to UTF-8, while `open_file` reads paths in the ANSI code
page.

#### LN-170: UTF-8 and multibyte text
- Status: decided (owner, 2026-11-25): start designing UTF-8 text now that the text type is decided
- Source: coreutils blocker; notes 13.10
- Rules: R21

Text is 7-bit ASCII, and tools see bytes. Blocks `wc -m`, `cut -c` and
`fold` by character, `tr` classes beyond ASCII, and quoting of non-ASCII
names.

#### LN-171: Directories
- Status: open
- Source: coreutils blocker

Listing, walking, creating and removing; blocks `ls`, `du`, `mkdir`,
`rm -r`, `cp -r`, `mv`.

#### LN-172: File metadata
- Status: open
- Source: coreutils blocker

Type, size, times, owner, links, inode; blocks `ls -l`, `stat`, `du`,
`test`, `touch`, `tail -f`, and "input file is output file" in `cat`.

#### LN-173: File modes, links, renaming and removing
- Status: open
- Source: coreutils blocker

Blocks `cp`, `mv`, `ln`, `rm`, `truncate`, `dd`.

#### LN-174: Permissions and ownership
- Status: open
- Source: coreutils blocker

Blocks `chmod`, `chown`, `id`, `whoami`, `mkdir -m`.

#### LN-175: Time
- Status: open
- Source: coreutils blocker

Clock, time zones, formatting and sleeping; blocks `date`, `sleep`,
`timeout`, `touch`.

#### LN-176: Signals
- Status: open
- Source: coreutils blocker

Handling, sending and default actions; `yes` relies on `SIGPIPE`'s
default action today.

#### LN-177: Environment and running programs
- Status: open
- Source: coreutils blocker, status (`pwd -L`)

Blocks `env`, `printenv`, `nohup`, `timeout`, `pwd -L` and
`POSIXLY_CORRECT`.

#### LN-178: Changing the current folder and resolving paths
- Status: open
- Source: coreutils blocker; notes 13.10

Blocks `realpath`, `readlink -f`, `env -C`.

#### LN-179: Locales
- Status: open
- Source: coreutils blocker

Messages, collation and number formats; blocks `sort`, `comm`, `join`,
`numfmt`, and messages outside the C locale.

#### LN-180: Regular expressions
- Status: open; the matcher is built (LN-476, abf3bbd), and patterns known only when running (LN-1836, 0d1e8d9); `expr :` and `match` use them (a776058); `csplit`, `nl -b p` and `tac -r` can now be built on them; what `grep` and `sed` need besides is LN-1838
- Source: coreutils blocker

Blocks `csplit`, `expr`, `nl -b p`, `tac -r`.

#### LN-181: Sorting input larger than static memory
- Status: decided (owner, 2026-11-25): keep static memory (R5); each tool declares its limit; an external merge sort is a later library
- Source: coreutils blocker
- Rules: R5

`sort`, `tsort` and `shuf` need temporary files and merging, under a
no-heap rule. `sort` now sorts in memory, up to 16 MiB and 1_048_576
lines of static memory (about 40 MiB with its line tables), and beyond
them stops with a message and status 2; the external merge is what is
left.

#### LN-182: Decimal numbers
- Status: open
- Source: coreutils blocker
- Rules: R59, R70

Blocks `seq` with fractions, `printf %f`, `sleep 0.5`; waits for fixed
point (LN-108) or floats (LN-025).

#### LN-183: Seeking and positioned reads
- Status: open
- Source: coreutils blocker

`tail` reads a whole file and keeps its end in a 1 MiB ring; also blocks
`tac`, `dd skip=`, `split -n`.

#### LN-184: Larger or growable static buffers
- Status: decided (owner, 2026-11-25): keep static memory (R5); each tool declares its limit; an external merge sort is a later library
- Source: coreutils blocker
- Rules: R5

A held line, field or set is limited to what a tool declares (lines over
64 KiB in `uniq`, ends over 1 MiB in `tail`, more than 32 files in
`paste`), and R5 forbids a heap.

#### LN-185: No `--help` or `--version`
- Status: fixed in part (dc58ea2): `head` and `tee` declare their commands and have both; the other tools wait for theirs (LN-1850)
- Source: coreutils status, "What the GNU test suite would take"

GNU's tests check that both exist and exit 0.

#### LN-400: A procedure can't fill its caller's buffer, so readers and writers can't be helpers
- Status: open
- Source: coreutils third chunk (`sort -o`, `comm`, `join`, `md5sum -c`); showcase pack 1; stage 1 lexer, 2026-11-29 (a compiler phase can't fill the token or node array its caller holds, so the lexer is a pure step function and the start procedure owns every table and the loop; the parser and checker will have to be written the same way, see self-hosting.md section 4 and LN-1125)
- Rules: R37, R53, 7.2; related LN-312, LN-015

Parameters are read-only (R37), so a helper can't add bytes to a
buffer its caller holds. `sort` first wrote `procedure
buffered__count_i(file__count_i ..., buffer__byte[], held__count_i ...,
bytes__byte[])`, which compiled and wrote zeros: the bytes were never
copied in, and nothing can copy them. Returning the state instead
(`reader := next_line(reader);`, a 64 KiB chunk and a 64 KiB line)
copies it once per line, since the in-place rule of 7.2 covers only the
collections' methods. So `comm` and `join` write their reading once,
inline, and drive the rest as a state machine (`Join_Step`, 11 steps,
with a pending-read flag); `common/sums` (`-c`) copies `uniq`'s
chunk-and-line code by hand; and `sort` copies into its `-o` buffer in
the caller. Suggested fix: (a) extend the in-place rule (LN-312) to
`x := x.f(...)` for a user procedure or function whose result is its
receiver's type, so state records update where they are; or (b)
standard-library streams: a buffered writer and a line reader that keep
each file's state and give a line as an outcome (R72).

The fourth chunk adds more (LN-450 on): `pr` turns GNU's
`getc`/`ungetc` loops into a 9-state machine (`Pr_Step`) with its
refills inline; `fmt`, whose fmt.c reads bytes in four functions, into
one procedure that feeds each byte to 8 states in 3 phases
(`Fmt_State`, `Fmt_Phase`); `tsort` keeps Knuth's balanced-tree
insertion (about 150 lines) inline in its byte loop, since it changes
nine arrays its caller holds and returning them would copy about 40 MB
per token; and a BLAKE2b mix written as a function giving back the 16
working words made `b2sum` take 6.1 s for 50 MB, against 2.0 s inline
(GNU: 0.07 s).

#### LN-401: A guarded statement's own value can't use what its guard proves
- Status: open
- Source: coreutils third chunk (`sort`)
- Rules: R82, R91, R114

`return FAILED__PARSED_KEY(ORDERING__KEY_PROBLEM, at__count_i +
unsupported__count_ni) if unsupported__count_ni is not null;` is L0815
("may be null"): the guard proves `unsupported__count_ni` present for the
statements after it, but not inside the statement it guards. `sort`
writes a one-arm context instead (`start context_unsupported if
unsupported__count_ni is not null { return ...; } end
context_unsupported`). Suggested fix: a guard `if C` proves C inside the
statement it ends, as it does after it.

#### LN-402: Clashes of case-insensitive names don't name the other declaration
- Status: open
- Source: coreutils third chunk (`sort`, `expand`, `split`); showcase pack 1
- Rules: R31, R73, R80; related LN-004

Names ignore case, so `function key_limit__count_i(...)` clashes with
`constant KEY_LIMIT__COUNT_I`, `procedure parsed__parsed_tabs(...)` with
the member `PARSED__PARSED_TABS` of `Parsed_Tabs`, and `constant
SIZE__PARSED_SIZE := ...` with the member `SIZE__PARSED_SIZE`. L0604
("is already declared") points only at the second name, and says
neither what it clashes with nor where; L0607 names the member, but the
natural names for an outcome's value and its procedure are taken by its
members. Suggested fix: name the other declaration and its line in
L0604; give naming guidance for outcome members (`OK__PARSED_SIZE`) and
results (verb-first procedures, `read_tabs__parsed_tabs`).

The fourth chunk meets it again: `block_bytes__count_i` and
`BLOCK_BYTES__COUNT_I`, `wide__flag` and `WIDE__FLAG`,
`line_cost__count_i` and `LINE_COST__COUNT_I`, and a constant
`BITS__TAG_BITS` against the member of that name; `expr` and `test` meet
LN-004 nine times (a function and the constant holding its result,
`inner__flag` and `INNER__FLAG`).

#### LN-403: A fill value inside a procedure counts as a number in an expression
- Status: open
- Source: coreutils third chunk (`od`, `common/digests`)
- Rules: R42, R108

`constant OUTER__BYTE[4] := { all 0x20 };` is accepted at module level,
but the same fill in a procedure, `variable text__byte[4] := { all 0x20
};`, is L0851 ("`0x20` is a number in an expression: name it"), while
`{ all 0x00 }` passes. `od` fills with `{ all 0x0 }` and writes its
padding bytes in a loop; `common/digests` names a `SPACE__BYTE`.
Suggested fix: a declaration's fill value is part of the declaration
(R108 allows literals there), wherever the declaration is.

#### LN-404: An outcome's payload names are shared by all its members
- Status: open
- Source: coreutils third chunk (`split`)
- Rules: R38, R80

`outcome Parsed_Size { SIZE__PARSED_SIZE gives (size__count_i ...,
overflowed__flag), INVALID__PARSED_SIZE gives overflowed__flag, }` is
L0829 ("`Parsed_Size` already gives `overflowed__flag`"), though each
payload is read only in its own member's arm, so the two can't be
confused. `split` renamed one `digits_overflowed__flag`. Suggested fix:
scope payload names to their member, or say in L0829's help why they
must differ.

#### LN-405: Natively, a text literal can't be passed where bytes are expected
- Status: fixed (a09a2c0): a text literal passed to a `name__byte[]` parameter is lowered as its bytes, so every engine holds bytes, and `""` is the empty byte array; `split` passes `""`. A text name passed there is LN-1181
- Source: coreutils third chunk (`split`)
- Rules: R21, notes 13.10 (bytes); related LN-119

A text literal passed to a `name__byte[]` parameter runs on the VM, but
`lane build` refuses it (L0701, "a character[0] ... holds a bits8
pattern[]"), so `split` writes an empty byte view as `DASH__BYTE[first
for 0]`. Suggested fix: accept an ASCII text literal where bytes are
expected on every engine (the built-ins `write_output` and `write_file`
already take text), or refuse it in `lane check` too, and give an empty
byte array a literal.

#### LN-406: No wide multiplication, so a product modulo N is slow and `factor` stops at 2^62
- Status: open
- Source: coreutils third chunk (`factor`)
- Rules: R14, R86

Every intermediate must fit 64 bits (R86), so `(a * b) mod m` for `m`
near 2^62 can't be written: `factor` builds it by doubling and adding,
62 steps a product, and refuses numbers over 2^62 - 1 (GNU factors any
size). Suggested fix: a built-in `product_mod(a, b, m)` with a 128-bit
intermediate, proved in range by its result (`0 to m - 1`), or a
`bits64` widening multiply giving two words.

#### LN-407: A call that gives a choice can't be compared with `==`
- Status: fixed (afef061)
- Source: coreutils third chunk (`comm`)
- Rules: R80, R81

`start context_same if order__byte_order(a__byte, b__byte) ==
SAME__BYTE_ORDER {` is L0810, "can't compare a `Byte_Order` choice with
a `Byte_Order` choice", which contradicts itself: R80 allows `==` within
one choice, and a constant holding the call's result compares fine.
Suggested fix: allow `==` and `!=` on a call whose result is a choice,
or at least say that the call is the problem.

#### LN-408: Natively, a nullable proven present by a context can't be stored
- Status: fixed (ed0475e)
- Source: coreutils third chunk (`comm`)
- Rules: R82, R100; related LN-119

In `start context_read if read__count_ni is not null { constant
SIDE__COUNT_I := read__count_ni; ...`, `lane check` and the VM accept
the store, but `lane build` gives L0701 ("can't hold this value").
`comm` keeps a flag and a plain variable instead of a nullable.
Suggested fix: narrow a value proven present natively, as the checker
does.

The random programs (LN-430 on) meet it in every form: a variable or a
constant initialized from a nullable proven present by a guard or an
`on` branch, a list item (L0701, "array items are single values"), and a
fill (`{ all n__count_ni }`, "fill values are single values"); 175 of
10,000 programs aren't built natively for these.

`pr` meets it on a record's field: inside a `not null` arm,
`Options__Pr_Options.page_length__count_i := VALUE__COUNT_NI;` is L0701
natively, even when the nullable is a constant; assigning it to a plain
variable first builds.

#### LN-409: A choice's outside names are written twice, with nothing to keep them in step
- Status: open
- Source: coreutils third chunk (`md5sum`, `sort`, `uniq`)
- Rules: R80, R102; related LN-301, LN-338

A tool's long options are a text of names for `common.options`
(`LONG_NAMES__TEXT := "check ignore-missing quiet ..."`) beside a table
from each position to a choice member (`LONG_OPTIONS__SUM_OPTION[12] := {
CHECK__SUM_OPTION, ... }`) or to a letter (`sort`'s `LONG_LETTERS__TEXT
:= "b????????k??n..."`), and nothing checks that the two stay in the same
order. Suggested fix: a text encoding of a choice, as `exit_code` is a
number encoding (R80, R122): `encoding long_name of Sum_Option {
CHECK__SUM_OPTION is "check", ... }`, which `common.options` could read
to give the member itself.

#### LN-410: The VM stops on a fill assigned to an empty view
- Status: fixed (21ab598): a fill stored into an empty view stores nothing on every engine (`value::filled_like`); a differential test runs it on the VM, Windows, and Linux, and the random programs count it no more
- Source: coreutils third chunk (`od` on `lane run`)
- Rules: R84, R113; related LN-119

`data__byte[first + AT__COUNT_I for width__count_i] := { all 0x0 };`
runs natively for any width, but when `width__count_i` is 0 the VM stops
with L1010, "cannot store a bit pattern where a array is held" (exit
70), whose words don't fit the cause. `od` padded its last block this
way, so every `od` run on the VM stopped; it now pads only a padding of
some bytes. Suggested fix: a fill of an empty view stores nothing on
every engine, and a differential test for it.

The random programs (LN-430 on) find it too, as a VM stop where native
code goes on (16 of 10,000 programs, among them seeds 135, 958 and
961):
`g__count_i[row: first for 3, col: first for 0] := { all 0 };`.

#### LN-450: Every text literal has holes, even a constant used as data
- Status: open
- Source: coreutils fourth chunk (`basenc`)
- Rules: R21, R120 (10.3)

Z85's alphabet holds `{` and `}`, but a constant holding it,
`"...()[]{}@%$#"`, is L0115 ("an empty hole `{}`"): every text literal
is read for holes, so `common/encodings` writes `"...()[]{{}}@%$#"`,
which reads wrong as data and has to be counted by hand where it is
indexed. Holes matter only where a text is formatted for output.
Suggested fix: holes only in a literal that is written (`write_output`,
`write_error`) or marked for formatting, or a raw literal for data.

#### LN-451: A constant can't be declared after statements
- Status: open
- Source: coreutils fourth chunk (`basenc`, `seq`)
- Rules: R97, R112; related LN-013, LN-344

`constant GOT__COUNT_I := decoded__decoded_group.count__count_i;` after
a call in the same block is L0627, so `common/encodings` declares
`variable got__count_i range 0 to 5;` at the top of the block (R112) and
assigns it later, which loses the constant and repeats the range; `seq`
opens a context only to declare what follows its zero-increment check
(LN-344). Suggested fix: a `constant` anywhere before its first use in
its block, or `constant X;` assigned once later (R112 for constants).

#### LN-452: Natively, a function's returns must have one form
- Status: fixed (0bfe907): a one-dimensional array result whose `return`s differ in length is held natively in room for the longest, and the function gives the length it returned; a bit-pattern literal returned takes the result's width on every engine (LN-1180)
- Source: coreutils fourth chunk (`b2sum`, `numfmt`)
- Rules: R61, R109; related LN-119, LN-405

`function names__text(sized__flag) { return B__TEXT if sized__flag;
return A__TEXT; }` passes `lane check` and runs on the VM, but `lane
build` gives L0701 ("returns a character[4] here but a character[11]
elsewhere"); `common/sums` keeps one long-options text for every digest
tool instead, with `b2sum`'s `length` last. Likewise a function giving a
byte can't `return 0x00;` beside other returns (L0701, "returns a
bit-pattern literal here but a bits8 pattern elsewhere"); `numfmt`
writes `return to_byte(0);`. Suggested fix: a text result is a view on
every engine, and a bit literal takes the type of the function's
result; or refuse both in `lane check` in the same words.

#### LN-453: R117 doesn't say where a signature, an index, or an argument list breaks
- Status: open
- Source: coreutils fourth chunk (`expr`, `test`, `fmt`, `pr`, `printf`, `seq`, `numfmt`)
- Rules: R117; related LN-422

The fourth chunk's tools keep to 90 columns by hand, and about 600
lines had to be broken (180 in `expr` and `test`, 140 in `printf` and
`seq`, 130 in `fmt`, 40 in `pr`). With long names, deep nesting (`fmt`'s
machine is six contexts deep), and record fields
(`Options__Pr_Options.body_lines__count_i`,
`Options__Numfmt_Options.invalid__numfmt_invalid`; `numfmt` had 261
lines over 90 columns, broken by a throwaway script), most breaks fall
where R117
says nothing: in a signature before `range`, in a view before `for`,
before or after `:=` (the tools do both), after `(` or `[`
(`held__fmt_paragraph.periods__flag[` then `first + COUNT__COUNT_I]`),
and between arguments. Suggested fix: name these break points in R117
for Tin, as LN-422 asks for `.`; or a short local alias for a field or a
view; and move Tin up, since every author breaks lines differently.

#### LN-454: An exhaustive `on` makes a helper handle members it never receives
- Status: open
- Source: coreutils fourth chunk (`fmt`)
- Rules: R38, R100

`refused_width__fmt_status(parsed__parsed_width)` is called only for a
refused width, but its `on` must still have an arm for
`WIDTH__PARSED_WIDTH`, which can't arrive: dead code, which R100 forbids
in spirit. Suggested fix: a parameter typed as a subset of an outcome's
members, or a `requires` that the checker uses to drop the arm.

#### LN-455: `xor` on a flag field still passes `lane check`
- Status: fixed (fe94f98): `xor` of two flags works on every engine (LN-144), and `test` writes `read__test_value.value__flag xor negate__flag`
- Source: coreutils fourth chunk (`test`)
- Rules: R63, R100; L0834, L1010; related LN-144

LN-144 made `xor` on two flags L0834 when checking, but
`read__test_value.value__flag xor negate__flag` (a record's field and a
local) checks clean, then stops `lane run` with L1010 ("`xor` needs bit
patterns, found a condition"); two local flag constants do get L0834.
`test` writes `!=`. Suggested fix: decide LN-144 (a); until then, base
L0834 on the operands' types, so every `xor` of flags is caught.

#### LN-456: Recursive grammars become hand-written stack machines
- Status: open: bounded recursion is built (LN-065), so `expr` and `test` could now recurse with a stated depth; they aren't rewritten yet
- Source: coreutils fourth chunk (`expr`, `test`); showcase pack 1
- Rules: R5; notes 6.1b

GNU's `expr` parses with eight small mutually recursive functions
(`eval`, `eval1` to `eval7`) and `test` with five; with no recursion
(R5) they became explicit stack machines of about 230 and 130 lines,
with a depth limit (16384), the hardest new code to review. Suggested
fix: document the pattern in 6.1b (a stack of pending operators and a
state per level of the grammar) with these two tools as the worked
example, and consider a library for operator-precedence parsing.

#### LN-457: A null guard is dropped in a whole context that assigns the nullable later
- Status: open
- Source: coreutils fourth chunk (`seq`)
- Rules: R82; related LN-087

`return ... if seen__count_ni is null;`, then `start context_x if c {
kept := seen__count_ni; seen__count_ni := f(); ... }` is L0815 at `kept
:= seen__count_ni`, though the context never restarts and the
assignment comes after the read. Suggested fix: drop the proof only
from the assignment on, or, for a context that restarts, at the
restart.

#### LN-458: `range ?` can't bound a counter whose context starts on an `or`
- Status: open
- Source: coreutils fourth chunk (`seq`)
- Rules: R98

`start context_walk if ((step > 0) and (at <= last)) or ((step < 0) and
(at >= last))`, with `at := at + step` inside, gives L0723 for
`variable at__count_i range ?;`, while two contexts, one per direction,
are accepted (`seq` keeps two). Suggested fix: bound the counter when
every disjunct bounds it.

#### LN-459: No unsigned or wide 64-bit arithmetic
- Status: open
- Source: coreutils fourth chunk (`printf`, `numfmt`; `od` before them)
- Rules: R63, R86, R116; related LN-182, LN-406

`printf %u` and `%x` of a negative number write it modulo 2^64 (up to
18446744073709551615), past every whole-number range (R86), and
`bits64` has no `<` or `/` (R63), so `common/formats` keeps the value
as two 32-bit halves and divides by hand, as `od` already does.
`numfmt` goes further: GNU computes in C's 80-bit `long double`,
whose rounding shows (`--to=iec 3804640965202595021` is `3.3E`, where
exact arithmetic gives `3.4E`), so about 700 of its 2500 lines are a
wide-number and soft-float layer on 16-bit limbs that repeats each of
GNU's `long double` steps; even the planned `_f` floats (R116) wouldn't
reproduce them. Suggested fix: unsigned comparison and division on
`bits64` and a widening multiply giving two words (LN-406), or a
standard-library wide-number module, and built-ins writing a bit
pattern in decimal or hex.

#### LN-460: A view can't be chosen by a condition
- Status: fixed (51882b2, with LN-1103): a constant in a block holds a view, so each arm names its view once and the code after it reads the constant; a conditional view expression is not needed
- Source: coreutils fourth chunk (`numfmt`)
- Rules: R84

A view is read where it is written (R84), so a constant can't hold
"the rest of the suffix, or else the rest of the line" for the code
after it: `field__numfmt_status` calls `number__numfmt_status` twice,
once in each arm, with the two views. Suggested fix: a constant that
holds a view for the rest of its block (the view's array outlives it),
or a conditional view expression.

---

#### LN-1170: `tail` with no arguments stops instead of reading standard input
- Status: fixed (7018882): the length is read once an argument is known to exist; `compare.sh` has `tail_no_arguments`
- Source: building LN-015, 2026-11-29
- Rules: R100; L1001

`older_form__flag` in `projects/coreutils/tail.lane` declares
`constant SIZE__COUNT_I := argument(0).length;` before it returns false
for no arguments, so `printf 'a
b
' | lane run tail.lane` stops with
L1001 ("argument 0 doesn't exist") where GNU's `tail` prints both lines.
It was so before LN-015 made the routine a procedure; `compare.sh` has no
case with no arguments. Suggested fix: read the length only once an
argument is known to exist (a block of its own after the test, or a
guard at the call), and add a `tail_no_arguments` case.

## Random programs

Found by the program generator (`stage0/src/fuzz/`, design notes 12.2),
which runs each generated program on the VM, on the VM with
`--audit-checks`, and natively on Windows and on Linux. Each entry gives
a reduced program, the engines that disagree, and the behaviour
expected. Source: "random programs, seed N".

#### LN-430: With `last` in a later dimension, the VM checks an earlier position too soon, at the wrong place
- Status: fixed (21ab598): `last` in a later dimension, and a later dimension's `.length`, are a `DimLength` (`dims.rs`), read from the array's sizes on every engine (IR `LengthDim`), never from a row the earlier positions pick; the value is computed first and the bracket checked whole, as with `first`, on the VM, Windows, and Linux
- Source: random programs, 18 of 10,000, among them seeds 66, 136, 428 and 462
- Rules: R56, R99; related LN-119

```
constant FIVE__COUNT_I := 5;
procedure main(void) {
    variable g__count_i[row: 3, col: 2] range 0 to 9 := { all 0 };
    variable at__count_i range 0 to 9 := FIVE__COUNT_I;
    variable zero__count_i range 0 to 9 := 0;
    g__count_i[row: first + at__count_i, col: last] := 1 rem zero__count_i;
    return;
}
```

The VM stops with L1001, "index 5 is outside 0..2", at `col` (columns
42 to 44, the later dimension's name), before it computes the value.
Native code on Windows and Linux computes the value first and stops
with L1002 (division by zero) at `1 rem zero__count_i`; with a value
that doesn't stop, it reports the L1001 at the whole bracket (column 5).
With `col: first` instead of `col: last`, the VM agrees with native code
on both. Expected: one order and one place on every engine; the VM
seems to check the earlier positions while it works out `last`. A read,
`write_output(g__count_i[row: first + at__count_i, col: last]);`, shows
the same place mismatch. The oracle counts this entry rather than
failing on it (`known_one` in `fuzz/mod.rs`).

#### LN-431: A view's constant length past its array checks cleanly; natively its for-each won't build
- Status: fixed (21ab598): a view bracket the intervals put wholly outside a dimension of known size is L0726 when checking, as L0724 is for a store, so no engine meets it; the random programs repair one as they clamp a store
- Source: random programs, seed 474
- Rules: R84, R100; related LN-119

```
constant LONG__COUNT_I := 2_147_483_647;
procedure main(void) {
    variable xs__count_i[2] range 0 to 9 := { all 1 };
    start context_each for item__count_i in xs__count_i[first for LONG__COUNT_I] {
        xs__count_i[first] := item__count_i;
        restart context_each;
    } end context_each
    return;
}
```

`lane check` accepts it; the VM stops with L1001, "the view [0 for
2147483647] goes past the end of an array of 2"; `lane build` refuses
it with L0701, "this function's locals are too large for the native
back end", because a for-each whose body changes the array copies the
view, sized by its length. Without the store in the body it builds and
stops as the VM does. Expected: a view whose constant start and length
are past a declared array is certain to stop, so a check error (as
L0724 is for a store); and natively, the same stop as on the VM rather
than a refused build.

#### LN-432: L0823's two messages on a whole one-dimensional view point at each other
- Status: open
- Source: random programs (a generator bug, found as a check error)
- Rules: R84; related LN-010

For a parameter `values__count_i[]`, the argument
`xs__count_i[first for all]` gets two L0823 errors: "a whole dimension
of a view is written `[all]`, not `[first for all]`" and "a whole
dimension at the end of a view adds nothing". Following the first gives
`xs__count_i[all]`, which gets the second. Expected: one error, whose
help says to pass `xs__count_i` itself (a view of every whole dimension
is the array, as the two-dimensional message, "every dimension is
whole: this is the array itself", already says).

#### LN-433: A grid parameter with no rows loses its columns
- Status: fixed (21ab598): a view of no rows keeps its later dimensions on the VM too (an empty array of rows holds the shape of one, `Arr::empty_like`), and a dimension's length is read from the sizes (`DimLength`, LN-430): `.col.length` is 2 and the column is empty on every engine
- Source: random programs, 5 of 10,000, among them seeds 1051 and 9691
- Rules: R56, R58, R84; related LN-119, LN-410

```
constant THREE__COUNT_I := 3;
function count__count_i(column__count_i[] range 0 to 9) range 0 to 9 {
    return column__count_i.length;
}
function columns__count_i(grid__count_i[row:, col:] range 0 to 9) range 0 to 9 {
    return grid__count_i.col.length;
}
function column_count__count_i(grid__count_i[row:, col:] range 0 to 9) range 0 to 9 {
    return count__count_i(grid__count_i[row: all, col: first]);
}
procedure main(void) {
    variable g__count_i[row: 3, col: 2] range 0 to 9 := { all 1 };
    write_output(column_count__count_i(g__count_i[row: first + THREE__COUNT_I for all, col: all]));
    write_output(columns__count_i(g__count_i[row: first + THREE__COUNT_I for all, col: all]));
    return;
}
```

The argument is a view of no rows and two columns. Taking its first
column (`[row: all, col: first]`, an empty column) stops the VM with
L1001, "index 0 is outside an empty array"; native code on Windows and
Linux gives the empty column, and the first call writes `0`. The same
column of the local view, `g__count_i[row: first + THREE__COUNT_I for
all, col: first]`, works on every engine. `grid__count_i.col.length`
stops every engine with the same L1001, the VM marking the whole
`grid__count_i.col.length` and native code only `grid__count_i`, so the
reports differ too. Expected: a grid with no rows keeps its column
count: `.col.length` is 2 and the column is empty, on every engine, as
for a view of a local array. Because the stop is shared, the oracle sees
only its place; a bug in shared code passes it (certification.md 5).

#### LN-581: The random programs never map an argument's dimensions
- Status: open
- Source: batch 1 build (LN-475)
- Rules: R56, R84; related LN-433, LN-475

The generator writes no `grid[x is row, y is column]` argument, so
transposes (`Transposed`, a view with swapped steps natively, a copy on
the VM) are tested only by the hand-written programs in `tests_dims.rs`
and `native::differential`. Building LN-475 met one disagreement those
programs then caught: the VM's transposed copy of a view with no
columns lost the shape LN-433 keeps, so the turned argument's later
dimension had length 0 on the VM and 3 natively; the copy now keeps it
(`value::transposed`, `TURNED_EMPTY_VIEW`). Suggested fix: generate
mapped arguments, among them of empty views.

#### LN-653: A named index inside what `last` indexes stopped the compiler
- Status: fixed (8d56fe0): `dims::resolve` lowers the copy `last` reads; `tests_bitpack::a_named_index_inside_what_last_indexes_is_lowered`
- Source: random programs, seed 455, once the generator indexed `encoded(...)` with `last` (track C)
- Rules: R56, R99

`last` is the last position of what it indexes, so the parser gives it
a copy of that expression to read its length. `dims::resolve` skipped
the copy, taking it to hold nothing written, so in
`to_count(encoded(Frame_Data { f__count_i := g[row: first, col: first],
}, wire)[last])` the named index in the copy reached the definite
assignment pass unlowered, and `lane check` stopped with an internal
error. Any call or record literal indexed with `last` and holding a
named index did the same. The same run showed the generator writing a
record literal as text inside a call, out of reach of its repairs; it
now encodes variables only.


#### LN-1355: The program generator could divide the least whole number by -1 in constants
- Status: fixed (2de1d72): a division whose dividend may be the least whole number and whose divisor may be -1, both constants, divides by 1 instead
- Source: LN-1103's fix (the fuzz generator's held views moved its stream), 2026-11-30
- Rules: R86, R108

Seed 155 wrote `write_output` of `(K52__COUNT_I / (-1)).round_away_from_zero()`
with `K52__COUNT_I` the least 64-bit whole number. The checker folds
constant arithmetic and reports the quotient past 64 bits (L0625), so
the program was rejected instead of run. The generator keeps its other
constants clear of folding (a local constant is retried until it isn't
constant arithmetic); a division of two constants wasn't.

---

## Showcase pack 1

The first showcase programs of LN-472, in `projects/examples/`: a ring
buffer with CRC-32 and CRC-16/CCITT-FALSE, a pedestrian crossing state
machine, Project Euler 1 to 10, ten Rosetta Code tasks, and
fannkuch-redux. All five run the same on the VM and natively, each
checked against an expected output. Points they meet again that already
have entries: record literals one field per line (LN-054: the crossing
script's 40 steps take 160 lines), `compare` not built (LN-008: the
crossing's timer and binary search write the three ways as `if`, `else
if`, `else`), a user function's result copying a whole record
(LN-400: each byte pushed copies the ring buffer), a constant clashing
with a function in another case (LN-402: `HEX_DIGITS__TEXT` against
`hex_digits__text`, `GCD__COUNT_I` against `gcd__count_i`), and
bit patterns and choices needing a format in a hole (LN-237, LN-459:
the CRC program writes its own hex digits, the crossing its own name
tables). Hanoi and Ackermann kept explicit stacks until bounded
recursion was built (LN-065); they recurse now.

#### LN-700: A choice's members can't be walked through or counted
- Status: open
- Source: showcase pack 1 (`state-machine`)
- Rules: R76, R80, R102

The crossing's coverage check visits every state with every event, so
it lists the members again by hand, and nothing checks the list is
complete; the number of transitions is a hand-written 24:
```
constant ALL_STATES__CROSSING_STATE[6] := {
    CARS_GREEN__CROSSING_STATE,
    ...
};
constant TRANSITIONS__COUNT_I := 24;
```
A seventh state would compile and be missed by the check. Compared: Ada
has `for S in State loop`, `State'First`, `State'Last` and
`State'Pos`; C adds a `STATE_COUNT` member by convention and loops to
it; Rust needs a hand-written array or a derive crate (`strum`'s
`EnumIter`). Suggested fix: a for-each over a choice itself (`start
context_x for state__crossing_state in Crossing_State`), in member
order, and the member count as a constant expression usable in sizes
(`Crossing_State.length`).

#### LN-701: Conversions between bit widths, characters and bytes go through a number
- Status: open
- Source: showcase pack 1 (`ring-buffer-crc`)
- Rules: R63, notes 13.10 (bytes); related LN-405

Widening a 16-bit CRC to show it with a 32-bit helper, and putting a
character into a byte ring, each take two conversions:
```
to_bits32(to_count(crc__bits16))
to_byte(character_code(message__text[first + sent__count_i]))
```
Compared: C widens `uint16_t` to `uint32_t` implicitly and converts
`char` freely; Ada converts between modular types with
`Unsigned_32 (X)` and gets a character's code with `Character'Pos`;
Rust has the lossless `u32::from(x)` and `c as u8` or `s.as_bytes()`.
Suggested fix: let `to_bits32` and the others take a narrower bit
pattern or a byte directly (zero-extending; a wider one stays an
error), and give `to_byte` a character, so a lossless conversion is one
call.

#### LN-702: A count-down loop's counter must hold one past its last value
- Status: open
- Source: showcase pack 1 (`project-euler`, problem 4)
- Rules: R22, R77; related LN-010 (`a .. b`)

`restarts()` counts only up, so a loop over the factors 999 down to 100
keeps its own counter, whose range must include 99, the value after the
last pass, which is never a factor:
```
variable a__count_i range 99 to LARGEST_FACTOR__COUNT_I := LARGEST_FACTOR__COUNT_I;
start context_a if a__count_i >= SMALLEST_FACTOR__COUNT_I {
    ...
    a__count_i := a__count_i - 1;
```
The alternative, `LARGEST - context_a.restarts()`, puts the arithmetic
in every use. Compared: Ada's `for A in reverse 100 .. 999 loop` gives
`A` exactly the loop's range; Rust's `for a in (100..=999).rev()` too;
C's `for (a = 999; a >= 100; a--)` has Lane's problem (and with
`unsigned` and 0, a wrap-around). Suggested fix: with the decided `a ..
b` ranges, a for-each over a range in either direction (`for
a__count_i in 999 .. 100 descending`), whose item has the range's
bounds and no value outside them.

#### LN-703: A division known to be exact still names a rounding
- Status: open
- Source: showcase pack 1 (`project-euler` problems 3 and 5, `rosetta-code` LCM)
- Rules: R65, R104

A factor is divided out only after `rem` shows it divides, and an LCM
divides by a GCD, which divides by definition, yet each says how it
rounds:
```
start context_divide if (rest__count_i rem factor__count_i) == 0 {
    rest__count_i := (rest__count_i / factor__count_i).round_toward_zero();
```
The rounding a reader sees there is never used, and nothing checks that
the division is exact. Compared: C, Rust and Ada truncate silently, so
the same line hides the same assumption. Suggested fix: an exact
division, `(a / b).exact()`, which the prover must show leaves no
remainder (directly after a `rem ... == 0` test it can) and a
development build checks, as a sixth form beside the five roundings.

#### LN-704: A range can't be bounded by a parameter's length
- Status: open
- Source: showcase pack 1 (`ring-buffer-crc`)
- Rules: R22, R75; related LN-034

A function taking any message counts the bytes it has sent, and that
count can't exceed the message's length, but the range can't say so:
`variable sent__count_i range 0 to message__text.length := 0;` is
L0722 ("a range bound must be a constant"). The function now invents a
limit, `MESSAGE_LIMIT__COUNT_I := 64`, and a `requires` on the message,
so it refuses longer messages it could handle. Compared: Ada declares
`Sent : Natural range 0 .. Message'Length;` with a bound fixed when the
call starts; Rust and C use a machine-width index and check (or don't)
at each access. Suggested fix: allow `x.length` of a `name[]`
parameter as a range bound, fixed at the call, with the width taken
from the stated maximum length LN-034 requires.

#### LN-705: A table of short texts needs a named text type per width
- Status: open
- Source: showcase pack 1 (`state-machine`, `rosetta-code`)
- Rules: R21, R95, R102

The crossing's trace names each state and event, and the Roman
numerals need their symbols ("M", "CM", ...). Each table needs its own
named text type in a recipe, at the longest name's width:
```
type state_name is text[11];
type event_name is text[10];
type roman_symbol is text[2];
```
Changing a name to a longer one means changing the recipe too.
Compared: C writes `const char *names[] = {"green", ...};`, Rust
`&[&str]`, both of any lengths; Ada has the same fixed-width problem and
uses `access constant String` or `Unbounded_String`. Suggested fix:
let a constant array of text take its element width from its longest
literal, as R109 does for one text (`constant NAMES__TEXT[Crossing_State]
:= { ... };`), with no recipe type.

#### LN-706: R108 makes constants that only restate a number
- Status: open
- Source: showcase pack 1 (`project-euler`, `rosetta-code`, `benchmarks-game`)
- Rules: R108; related LN-188

Where the number is the meaning, its name can only repeat it:
`THREE__COUNT_I := 3` and `FIVE__COUNT_I := 5` (Problem 1 is about
multiples of 3 and 5), `EVEN__COUNT_I := 2` for `n rem 2` (twice),
`HALVES__COUNT_I := 2` for a binary search's middle, `DOUBLED__COUNT_I
:= 2` in the Luhn test: six of the pack's 52 numeric constants,
against 46 that name a real quantity (a limit, a published check
value). Compared: MISRA C has no such rule; JSF AV C++ Rule 151 asks for
symbolic values, as Lane does; Ada, Rust and SPARK leave it to style.
Suggested fix: keep R108, and add a few
built-in names for the arithmetic idioms (`is_even(n)`, `half(n)`
with its rounding, `twice(n)`), or allow `2` beside `0` and `1`.

#### LN-707: A program that can't fail still declares a status choice
- Status: open
- Source: showcase pack 1 (`project-euler`, `rosetta-code`)
- Rules: R45, R122; related LN-260

The start-naming convention (`procedure project_euler__project_euler_status(void)`)
gives every start a status, so a program that only prints declares a
choice of one member and its encoding, eight lines of recipe to exit
with 0:
```
choice Project_Euler_Status {
    ANSWERED__PROJECT_EULER_STATUS,
}
encoding exit_code of Project_Euler_Status { ANSWERED__PROJECT_EULER_STATUS is 0, }
```
Compared: C's `int main` returns 0, Rust's `fn main()` and an Ada main
procedure exit with success by default. Suggested fix: once the bakery
names each start (R45), drop the convention, so a start that can't fail
is a plain `procedure name(void)`, which R122 already allows.

#### LN-708: Native fannkuch-redux is 2 times slower than C and Rust
- Status: open (halved by LN-831; LN-834 lists the rest)
- Source: showcase pack 1 (`benchmarks-game`); `projects/examples/COMPARISON.md`
- Rules: R86, R100; notes 13.7, 13.1a

fannkuch-redux for 10 elements (3.6 million permutations), release
build, minimum of 5 runs: 0.45 s natively (Linux program; 0.56 s as a
Windows .exe), 34 s on the VM, 0.19 s for the same algorithm in C
(`gcc -O2`), 0.17 s in Ada (GNAT `-O2`, checks on) and 0.19 s in Rust
(`rustc -O`, bounds checks on). At 11 elements: 6.0 s, 2.8 s, 2.2 s and
2.4 s. Before the fixed optimisation rules of design notes 13.1a
(LN-831) native code took 0.90 s and 13.4 s, about 4.7 times C: the
templates kept every value in memory (LN-830). The listing keeps only 13
checks (9 of them bounds checks in the inner loops), and Rust and Ada
keep theirs too, so the gap is the code itself; what is left of it is
LN-834. Measure: `projects/examples/comparison/` at 10 and 11 elements.

#### LN-709: Reacting to a pair of choices needs nested `on`s
- Status: open
- Source: showcase pack 1 (`state-machine`)
- Rules: R81

The crossing's transitions depend on a state and an event, so each of
the 6 states holds an `on` over the 4 events. A lamp fault does the same
in five states, and is written five times:
```
LAMP_FAULT__CROSSING_EVENT {
    return entered__crossing(FAULT__CROSSING_STATE, false);
}
```
Compared: Rust matches a pair, `match (state, event) { (_, LampFault)
=> ..., (Green, Tick) => ... }`, but its `_` hides a state added later;
Ada's `case` takes one value, so it nests as Lane does; C nests
`switch`. Suggested fix: `on` over several values, each branch listing
member tuples and every tuple covered exactly once, with a member list
allowed in each position and no wildcard (`(CARS_GREEN, CARS_AMBER,
WALK, WALK_ENDING, ALL_RED) LAMP_FAULT { ... }`), so adding a member
still fails to compile until it is handled.

---

## Showcase comparison

Found while measuring the showcase programs against C, Rust and Ada
(`projects/examples/COMPARISON.md`). LN-708 holds the fannkuch figures.

#### LN-750: A bit-by-bit CRC-32 is 5.5 times slower than C
- Status: open (halved by LN-831; LN-834 lists the rest)
- Source: showcase comparison (`ring-buffer-crc`, scratch `comparison/lane_crc10mb`)
- Rules: R86; related LN-708, LN-830 to LN-834

CRC-32 of 10 MB, a byte at a time and a bit at a time as `crc.lane`
does it: 0.48 s natively (Linux program; 0.60 s as a Windows .exe), 19 s
on the VM, 0.087 s in C (`gcc -O2`), 0.090 s in Ada (GNAT `-O2`) and
0.030 s in Rust (`rustc -O`, which unrolls the 8 steps; mostly process
start). Before the rules of design notes 13.1a it took 0.92 s, about 12
ns for each of the 80 million bit steps; now about 6 ns, where C takes
about 1.1 ns. The bit's value and the restart counter are in registers
now (LN-831), so what is left is the arm that depends on the data (a
branch mispredicted half the time, where C has no branch), the call per
byte with its arguments in memory, and the shift's check (LN-832,
LN-834). Suggested next: arguments in registers (LN-834), and treating
a short counted `restarts()` loop with a constant limit as a known
count.

#### LN-751: Lane solutions run 1.1 to 2.2 times longer than C and Rust, and much longer for the shortest tasks
- Status: open
- Source: showcase comparison (`rosetta-code`, `project-euler`)
- Rules: R5, R97, R105, R108; related LN-043, LN-705, LN-707

Non-blank, non-comment lines for the 10 Project Euler problems: Lane
190, C 99, Rust 86. For the 12 Rosetta tasks: Lane 277, C 242, Rust 237,
Ada 386 (the first entries on the site, which differ in what they do).
The extra lines come from: a counted loop that takes `start`, a
`restarts()` test, `restart` and `end` (4 lines where C's `for` takes
1); declarations first in every block (R97, L0627), which forces a
nested context before a late constant (needed in the CRC scratch
program); `leave` in every branch of a `start ... if/else`; and ranges on every variable and parameter (which C and Rust
leave out, and which are the point). Lane is shorter than C and Ada for
binary search (22 against 49), because its `on null` and ranges take
the place of an error return and a test. Suggested fix: not a change to
the rules; a library of the idioms in the Rosetta tasks (`sum of`, a
counted loop over a range) would give the most, and LN-707 removes 8
lines of recipe from every program that cannot fail.

#### LN-752: The VM is 180 times slower than C on fannkuch-redux
- Status: open
- Source: showcase comparison (`benchmarks-game`)
- Rules: R86, R100; related LN-708

`lane run` of fannkuch-redux for 10 elements takes 34 s (minimum of 5;
every run 34 to 36 s), against 0.83 s natively and 0.19 s in C. At 11
elements the VM would take about 8 minutes, so it was not run. The VM
is the check engine and the oracle (R100), so correctness is what
matters, but the first run of an Advent of Code day goes through it, and
a day that takes a second in C takes minutes there. Suggested fix: run
`lane run` through the native back end when the program uses nothing
the VM alone offers (the differential tests already compare the two),
or make the VM's dispatch cheaper; decide which after LN-708.

---

## Native optimisation

Found while making native code faster under fixed rules (design notes
13.1a; `projects/examples/COMPARISON.md`, section 1).

#### LN-830: Native code spent its time moving values through the frame
- Status: fixed (13.1a; 1f3a73d, fa78b59); LN-834 lists what is left
- Source: native optimisation (profile of `comparison/lane_fannkuch10` and `lane_crc10mb`)
- Rules: R15, R110; related LN-708, LN-750

Read from the listings of the two benchmarks' hot loops, since the
templates make every instruction visible. Before the rules, a template
computed in rax and sent every intermediate to a frame slot: a binary
operator stored its left operand, evaluated the right one, moved it to
rcx and loaded the left one back; every variable and restart counter
was a load and a store; a module-level constant was a load from static
memory; a condition became 0 or 1 (`setl`, `movzx`) and was then
tested; an element's address was a move, a multiply by the element's
size and an add (6 instructions); and a shift by 1 went through the
general shift-amount template with two jumps. CRC-32's bit step (the
`context_bit` arms and the `context_bits` test) was 49 instructions, 18
of them touching memory, each one a store-to-load round trip on the
critical path; fannkuch's innermost loop (`context_reverse`) was 91
instructions, 46 touching memory. The checks themselves were cheap: the
listing kept 2 bounds checks in that loop, and the bit step one shift
check per arm. After the rules the bit step is 23 instructions with
none touching memory, and the reverse loop 44 with 8 (the 4 array
accesses, and 2 indices that wait while another element is read).

#### LN-831: Fixed optimisation rules for native code
- Status: fixed (1f3a73d, fa78b59)
- Source: native optimisation; LN-124; related LN-708, LN-750
- Rules: R15, R100, R110; notes 13.1, 13.1a

Six rules, each a fixed choice of template from what the IR says (design
notes 13.1a): the four heaviest scalar locals of a function in r12 to
r15 (weighted by the loops around their uses); a right operand that is
a literal, a literal constant or a variable read straight into rcx; a
module-level constant given by a literal used as an immediate; a
comparison as a condition jumping on its flags; an element's address
with a step of 1, 2, 4 or 8 bytes as one scaled `lea`; a shift by a
literal as one instruction. No check is removed (R110), floats are not
touched, every instruction stays under its source line, and the
disassembler decodes the one new form (`[base+index*scale+disp]`). Native
code is now 2.0 to 2.5 times faster on fannkuch-redux at N = 10 and 1.8 to 1.9
times faster on the CRC (Linux programs, minimum of 5;
`projects/examples/COMPARISON.md`). Compared: GCC and Clang do all of
these at `-O1`; CompCert allocates registers with a validated allocator;
Rust's debug builds keep every value in memory, as Lane did.

#### LN-832: A shift by a literal keeps its negative-amount check
- Status: open
- Source: native optimisation (`lane_crc10mb`, `crc.lane` lines 26 and 29)
- Rules: R100, R110; related LN-831

`value__bits32 >> 1` keeps L1015 ("shift amount is negative") in the IR
(`{L1015 shift kept}` in `lane ir`), so native code still tests `rcx`
for a sign it can never have. R110 forbids the back end from dropping
it; the ranges (5.2a) know the amount is exactly 1. Suggested fix: the
lowering's shift site takes the amount's interval as the index and
division sites do, and leaves the check out, with the proof, when the
interval is not negative; for a literal that is the literal itself.
Compared: C leaves a negative shift undefined, Rust checks it in debug
builds only, Ada has no such operator (`Shift_Right` takes a
`Natural`).

#### LN-833: Should a project be able to build with no optimisation rules?
- Status: wontfix (owner, 2026-11-27): no `optimise: none` setting for now
- Source: native optimisation (asked for as an option, not built)
- Rules: R34, R15; notes 13.1a, 13.2

The rules of 13.1a are fixed and listed, but a certification plan might
still want object code that is one template per instruction and
nothing else, so that the review needs no rule. The question is whether
the bakery should offer that: for example `optimise: none` (the
templates alone) against `optimise: basic` (the rules, the default).
Against: R34 says no option changes generated code, and a second code
shape doubles what the templates' tests must cover. For: it costs one
flag in code generation, and a project could verify with the plain
form and fly the same source built either way. Compared: GNAT's `-O0`
is what many Level A projects fly; GCC's flags are per project; Rust's
profiles do the same. A plain choice: keep one form (today), or add the
setting (then R34 needs an exception).

#### LN-834: What native code still costs against C
- Status: open
- Source: native optimisation (the benchmarks after LN-831)
- Rules: R15, R110; related LN-708, LN-750

After LN-831, fannkuch-redux at N = 10 is 2.1 to 2.3 times C's time and the
CRC 5.5 times. From the listings, what is left, largest first:
(1) a bit step whose arm depends on the data mispredicts half the time;
C compiles the same `if` into a mask and an `xor` with no branch; (2) a
call passes its arguments through memory (stored at `[rsp]`, loaded by
the callee, which saves and restores the registers it uses): CRC calls
`crc32_after__bits32` 10 million times; (3) a right operand that is not
a leaf still waits in a frame slot, as do indices when another element
is read before the bounds check; (4) only four locals get registers,
and never a for-each's counter or item or an `on` value (their
instructions aren't the plain ones of rule 1); (5) small template costs:
`first + x` adds 0, a compare with a literal loads it into rcx first,
`leave` then `restart` is a jump to a jump. Suggested next steps, each a
fixed rule like those of 13.1a: arguments of scalar parameters in
registers; for-each counters in registers; literal operands as
immediates (`cmp rax, 8`). Branch-free arms would change the code's
shape against the source and are not suggested.

#### LN-835: A debug build needs 80 to 128 MiB of stack for 4096 levels of nesting
- Status: open
- Source: LN-758 (measuring what the compiler's stack must hold)
- Rules: R5; related LN-351, LN-754, LN-758

With chains read in a loop (LN-758), the bakery's nesting ceiling (4096,
`limits::NESTING_CEILING`) decides the compiler's stack. Each level of
parentheses or calls recurses through the parser: `chain`, `operand`,
`unary`, `primary`, `primary_base`, `inner_expr`, `expr`, `nested`, about
17 KiB a level in a debug build (no inlining, every local in a slot of its
own) after LN-758 split the largest arms out of `primary` and
`primary_base`, 34 KiB before. 4096 parentheses need about 80 MiB in a
debug build and under 32 MiB in release; 4096 nested calls, which every
pass recurses into too, need 128 MiB in debug and under 32 MiB in release.
`COMPILER_STACK` is 64 MiB (release) and 256 MiB (debug). Options: split
more of the parser's and the passes' functions so a level costs a small
frame (one function per arm); grow the stack in chunks as rustc (`stacker`) and Clang
do, which stage 0, with no dependencies, would write itself; or leave it,
since only `cargo test` runs a debug build.


#### LN-1354: A held view is copied when its block writes any part of its array
- Status: open
- Source: LN-1103's fix, 2026-11-30
- Rules: R84, R100

A constant holding a view (LN-1103) is read in place only when nothing
in the rest of its block assigns the viewed variable at all (or, for a
module-level array, calls a procedure). An assignment to elements the
view doesn't cover, or to a field beside the viewed array, still makes
the copy, as large as the array. Natively that is frame storage and a
copy loop nothing needs. Fix, when a program needs it: compare the
places written with the view's brackets, as the ranges compare indices
(R100), and leave the copy out when they can't meet.

---

## Reference card

Found while writing `reference-card.md` (LN-480) and checking every
code block on it with `lane check`, as a small model would meet them.

#### LN-730: `lane check` passes `_q` and `_r` values that no engine runs
- Status: fixed (7a19847): `_q` runs on every engine (LN-108), and so does `_r` (LN-066); an `_r` declaration without its range and denominator is L1296
- Source: reference card (LN-480)
- Rules: R70, R86; related LN-066

`constant HALF__COUNT_Q := 0.5;` and `variable x__count_q :=
HALF__COUNT_Q;` check with no error. Then `lane run` stops on the
literal with L1012 ("decimal numbers are not supported by the stage 0
interpreter yet"), and `lane build` refuses with L0701. The design notes
(4.8) say no engine supports `_q` or `_r`. A model told that a program
which passes `lane check` is correct is misled, so the card has to say
"not built". Compared: GNAT reports a construct it doesn't implement
when compiling, and so does rustc for an unstable feature. Suggested
fix: report L0701 from `lane check` too, since every engine lacks it.

#### LN-731: A typed literal `1__count_i` gives three errors, one asking for `1_cou_nti`
- Status: fixed (4940e76, 1b81c37): a named number is one token now (LN-1144), and the L0106 that said it wasn't built is gone; a bare number is L0311, whose help names it. Before: fixed (4940e76): a number followed by `__` and a letter is one L0106, "`1__count_i` is a named literal, decided but not built yet (LN-317, LN-1144)", whose help writes `x__count_i + 1` for `0` and `1` and a named constant for any other number; the token is the number alone and its L0851 is dropped; stage 1 lists it the same (`tests/named-literals.lane`); test `a_named_literal_is_one_l0106`
- Source: reference card (LN-480); related LN-317
- Rules: R105, R108

LN-317 decided that a literal in an expression carries its name
(`x__count_i + 1__count_i`), but it isn't built. Written today it gives
L0106 ("numbers cannot have suffixes"), then L0107 ("`1__count_i` is
grouped wrongly: write `1_cou_nti`"), then L0851 for `1_cou_nti`. The
second and third regroup the letters as if they were digits. Suggested
fix: L0106 alone, saying typed literals are decided and not built yet,
and what to write today (`x__count_i + 1`).

#### LN-732: `xor` of two flags is still an error, with help about run time
- Status: fixed (fe94f98): `xor` of two flags works (LN-144); the card's `(p and (not q))` is still right, and `p != q` is L0838, whose help writes `p xor q`
- Source: reference card (LN-480); related LN-144, LN-455
- Rules: R63, R91

LN-144 decided that `xor` works on flags, but `p__flag xor q__flag` is
still L0834 ("`xor` needs bit patterns, found a condition"), whose help
reads "this would stop the program every time it runs here (L1010 or
L1017 in `lane run`), so it is reported now". It doesn't say what to
write. So the card teaches `(p and (not q)) or ((not p) and q)`, which
stays correct once LN-144 is built, and avoids `p != q`, which LN-144
makes an error. Suggested fix: build LN-144; until then, a help that
gives that form.

#### LN-733: A length in a hole gives two or three errors, one asking for what was written
- Status: open
- Source: reference card (LN-480)
- Rules: R56, R120; related LN-253

`write_output("{grid__count_i.x.length} columns\n");` gives L0860
("`length` can't be shown in a hole: its name has no unit"), L0634
("`grid__count_i.x` is a dimension, and a dimension has only a length",
with the help "write `grid__count_i.x.length`", which is what was
written), and L0807 (no field `length`). `{line__text.length}` gives
L0860 and L0807 ("`line__text` is a array of `__text` values, not a
record"). A hole holds a name or a field path (L0115), and `.length` is
neither. Suggested fix: one error, "a hole names a value: store
`grid__count_i.x.length` in a constant first".

#### LN-734: The design notes list `clamp`, which isn't built
- Status: open
- Source: reference card (LN-480); related LN-186
- Rules: R16

Section 8 of the design notes ("No generics") lists `minimum`,
`maximum`, `absolute_value`, and `clamp` as operations on every numeric
type. `clamp(x__count_i, 0, LIMIT__COUNT_I)` is L0605 ("`clamp` is not
declared"), so the card lists the other three and writes
`minimum(maximum(x, 0), LIMIT)`. Fix: build `clamp`, or drop it from the
notes.

#### LN-735: The reference card needs about 480 lines, not 400
- Status: decided 2026-11-28, option (a): the card keeps its checked code; it is about 550 lines now
- Source: reference card (LN-480)

The brief for the card (a project's four kinds of files, names,
declarations, expressions, arrays, contexts, functions and procedures,
input and output, bit encodings, a complete program, and the ten most
common errors), each with code that passes `lane check`, fills about
480 lines of at most about 90 characters, against a target of 250 to
400; about 300 of them are code. Options: (a) keep about 480; (b) turn
the input and output and the bit-encoding examples into prose, about 40
lines fewer, whose forms are then checked only by hand; (c) a page of
rules and a second page of examples. Recommended: (a), since a model
copies checked code more reliably than it follows prose.

#### LN-891: The card lists `minimum`, `maximum` and `absolute_value` without float rules
- Status: fixed (de6dfaf): section 4 says floats take no `minimum`, `maximum`, or `absolute_value`, with a clamp written as `on compare`
- Source: reference card (LN-480), written into a PID controller (`projects/examples/pid-controller/WRITING-LOG.md`)
- Rules: L0881, L0834

Section 4 lists `minimum`, `maximum` and `absolute_value` as built-ins, and says floats are compared only with `compare`. A float clamp written `minimum(maximum(x, 0.0f), LIMIT)` gets L0881 for each call, since `minimum` and `maximum` of a float count as comparisons, and `absolute_value` of a float gets L0834. The card should say these three are for whole numbers, and show a float clamp written with `compare`.

#### LN-892: The card does not give the text a float hole shows
- Status: fixed (7c8c88f, the card's section 8): a plain float hole shows its exact value, and a bakery format its places and rounding; on the card too (de6dfaf): the card's section 8 gives it too
- Source: reference card (LN-480), PID controller log
- Rules: none

Section 8 says a hole shows a float, but gives no format: decimals, leading zero, sign. The PID controller did not use a float hole. It rounds to hundredths and prints each part as a whole number, so the output does not depend on a format nobody documented. A writer needs the format, or a statement that holes are not for output.

#### LN-893: The card does not say how a float becomes a plain count
- Status: fixed (de6dfaf): section 4 shows a float scaled by a `count` constant, rounded, and `to_count`, and says rounding keeps the unit
- Source: reference card (LN-480), PID controller log
- Rules: L0713, L0851

Section 4 says `to_count(x)` strips a unit and that a float meets a whole number through a rounding method. It does not say that rounding keeps the unit (`(seconds * 100.0f).round_nearest_even()` is still seconds, L0713), or how to scale a float by a plain number, since a literal like `100.0f` must be named (L0851). What worked: `constant CENTIS__COUNT_F := 100.0f;` then `to_count((x * CENTIS__COUNT_F).round_nearest_even())`. Section 4 should show this pattern, and list which rounding methods apply to floats.

#### LN-894: The card does not cover `lane build` or the executable
- Status: fixed (de6dfaf): the card's head covers `lane build f.lane [-o out]` and the executable
- Source: reference card (LN-480), PID controller log
- Rules: none

Section 1 covers only `lane run`. `lane build f.lane --start proc` writes `f.exe` beside the source (`-o` names it), and the card says nothing of this. The PID controller gave the same bytes from `lane run` and from its executable, but a writer who needs a native program must find `lane help` first.

#### LN-895: The card does not say that units cancel in a product or quotient
- Status: fixed (de6dfaf): section 4 says units cancel in a product or quotient
- Source: reference card (LN-480), PID controller log
- Rules: none

Section 4 says `*` and `/` combine units. It does not say they cancel: `((TARGET - speed) * dt) / TIME_CONSTANT` checks as metres per second, with the seconds cancelling, and a `unit` line may use a product (`unit newton_seconds_per_metres_per_second is (newtons * seconds) / metres_per_second;`). The card should state the cancelling, with one example, since most physics code depends on it.

---

## Array operations

Found while building LN-590 to LN-599 (track E, design notes 10.7).

#### LN-680: `==` and `!=` on two arrays stay one flag for the whole
- Status: fixed (f47afdc): built so; the owner may revisit
- Source: building LN-590
- Rules: R19, R21

The proposal lists "the comparisons" among the element-wise operators.
`==` and `!=` already compare two whole arrays, views, and texts and give
one flag (`line__text == "abc"`); making them element-wise would change
every text comparison. So `<`, `<=`, `>`, `>=` work element by element,
and `==`, `!=` keep their meaning. Compared: Ada's `=` on arrays and
Julia's `==` give one Boolean (Julia's `.==` is element-wise); Fortran's
and NumPy's `==` are element-wise, with `all(...)` for the whole.
Equal elements are counted or tested with `.count_of(v)`, `.all_of(v)`,
`.any_of(v)`.

#### LN-681: Which name comes first in `x is row`
- Status: fixed (f47afdc): a view writes the array's own name first, as a call does (LN-475); the proposal's text is corrected
- Source: proposal 6.1; LN-475
- Rules: R56, R27

The proposal's 6.1 read `other[x is row]` as "`row` is called `x`" (new
name first), while the built mapping in a call (LN-475) reads
`grid[x is row]` as "`x` is passed as `row`" (own name first). Two
readings of one bracket form would break R27 (one meaning per word), so
a view follows the call: `other__count_i[row is x, col is y]`.

#### LN-682: A dimension a range keeps can't be renamed
- Status: open
- Source: building LN-596
- Rules: R56, R84

`x is row` keeps the dimension whole. `[row is x: first + 1 for 2]` has
no syntax, so a part of an array of other names can't meet an operation
whose arrays are named `[x, y]` without a copy. Options: a range after
the new name (`row is x: first + 1 for 2`), or a view of a renamed view.

#### LN-683: The lints read for-each and `.restarts()` loops only
- Status: open
- Source: building LN-597, LN-598; Advent of Code
- Rules: R7, R77

L0927 and L0928 flag for-each reductions (nested over rows too) and
loops counted by `c.restarts() < N`. Most Advent of Code loops count with
a variable (`x__count_i := x__count_i + 1;` before `restart`), whose
start and step need the declaration read with the loop, and 2-D counted
nests; those aren't read yet, so 2015 day 18 and 2016 day 8 are the only
loops flagged there. A masked update (`if` on each element) is never
flagged until LN-594 changes.

#### LN-684: Text is not worked on element by element
- Status: fixed (f47afdc): built so
- Source: building LN-590
- Rules: R21

An array of characters is text, compared and copied whole (R21);
`line__text < other__text` and `line__text + 1` stay errors, as before.
An operator works on arrays of numbers, flags, bit patterns, and bytes.

#### LN-685: No array operation as a module constant's value
- Status: open
- Source: building LN-590
- Rules: R5, R109

`constant B__COUNT_I[2] := A__COUNT_I + 1;` at the top of a file is
L0920: the operation becomes a pass, and a pass runs inside a routine.
Reductions work there (they become calls). Options: fold constant
operations when compiling (as sizes are, L0615), or run the pass in the
module's initializer.

#### LN-686: A reduction over an array of unknown length has no bound
- Status: open
- Source: building LN-592; proposal 3.2
- Rules: R98; related LN-034

A sum's range is the element range times the number of elements, from
the declared sizes and the lengths callers pass (`ranges.rs`). For a
parameter `a[]` whose callers aren't all known (a module's public
function), the count is unbounded, so the sum has no range and a store
of it keeps a run-time check. The proposal asks for a declared maximum
length (LN-034), not built.

#### LN-687: `.each` doesn't take a built-in
- Status: open
- Source: building LN-599
- Rules: R37

`x.each(absolute_value)` is L0926: `each` applies a function of the
program, whose parameters and unit the checks read. Built-ins have no
declared parameters. Options: allow the pure built-ins of one number
(`absolute_value`, `to_count`), or keep writing a one-line function.

#### LN-688: The compiler's passes counted as source code
- Status: open
- Source: building LN-590; proposal 9.1; certification 1.6
- Rules: R115

An array operation becomes a loop before the IR, so Taster counts its
pass's conditions as source decisions on the operation's line, and a
`--proven` build lists the pass's shape checks and per-element checks as
kept unless the ranges prove them. Certification 1.6 treats such code as
compiler-inserted: verified once at object level, not covered per
operation. Mark the pass's statements as inserted in the IR, and record
the bounds of its positions as proved by construction.

#### LN-689: An operation reads its single values once, before the pass
- Status: fixed (f47afdc): built so
- Source: building LN-590
- Rules: R5, R37

In `c__count_i := a__count_i - b__count_i.sum();` the single value
`b__count_i.sum()` is computed once, into a constant, before any element
is written, as Fortran evaluates the right side first; per element it
would cost a pass per element. It is computed even when the target is
empty, so a stop in it (a division by zero) stops the program then.
A single value that reads the target's elements is refused (L0924).

#### LN-690: `.each` with a function that gives an array
- Status: open
- Source: building LN-599
- Rules: R37

`x.each(f)` where `f` returns an array isn't refused when checking: the
checker doesn't know a function's result shape. The pass stores an
array into an element and stops at run time. Refuse it (L0926) once
function results carry their shape to the checker (as `sizes.rs` knows).

#### LN-691: An operand that is a call is called for each element
- Status: open
- Source: building LN-590
- Rules: R5

`c__count_i := f__count_i(x) + 1;` where `f` gives an array calls `f` once
per element (its result is indexed in the pass): correct, since `f` is
pure, but slow. The proposal says an argument is stored first; the same
rule for an operand (L0920 with "store it first"), or one call into the
target before the pass, would fix it.

---

## Publication

Found while preparing the split into four published repositories
(`tools/publish.sh`, 2026-11-27).

#### LN-753: Array operations fail IR validation (`pops 1 of 0`)
- Status: fixed (e98109e): the IR check reads a failure as an expression
- Source: publication prep, `cargo test` on `main` at 3b3aaf1

Four tests failed in a debug build: `tests_arrays::operators_work_element_by_element`,
`tests_arrays::shapes_must_match`, `native::agree::tests::array_operations_run_natively`
and `native::differential::array_operations_match_the_vm`. Each stopped at the
IR check in `main.rs` (`ir.validate()`, a `debug_assert`, so release builds
passed): an instruction popped a value the stack didn't hold
(`329: pops 1 of 0`, `29: pops 1 of 0`).

The instruction was the `pop` after an array operation's shape check
(`start c if len != got { stop } end c`, L1011): `fail`, then `pop`. The
lowering, `effect`, `operands`, the VM and native code all read `fail` as
an expression that stands for a value it never gives, and native code
compiles the check through the `pop`; only `validate` ended the block at
`fail` and checked what follows against an empty stack. It now follows
the same stack, so the dead code after a failure is still checked.
`tests_arrays::array_operations_lower_to_well_formed_stack_code` checks
the arrays' IR, with and without Taster's probes, in every build.

#### LN-754: `limits_up_to_the_ceilings_hold` overflows the stack on Windows
- Status: fixed (a192c61): the compiler's stack is sized for the ceilings in each build
- Source: publication prep, `cargo test` on `main` at 3b3aaf1 (Windows, debug build)

`tests/bakery.rs`: `lane run` of 4090 nested parentheses and a
99_990-term sum, the bakery's ceilings, overflowed the compiler's own
256 MiB stack (`thread 'lane' has overflowed its stack`, exit 0xC00000FD)
in the debug build on Windows, so the ceilings in `limits.rs` didn't hold
there.

The sum overflowed, not the parentheses. Stage 0 holds a chain as a tree
leaning left, and the checker and the unit checker recurse once per
operator: about 2.5 KiB of stack a level in a release build and 13.6 KiB
in a debug build. At the ceiling that is about 250 MiB (2% under the
stack, so release builds barely held) and 1.3 GiB; 4096 parentheses need
20 MiB and 140 MiB. The compiler's thread now reserves 1 GiB in a release
build and 4 GiB in a debug build (`COMPILER_STACK`, main.rs), committed
only as touched. LN-758 then read chains in a loop in every pass, and the
stack came down to 64 MiB (release) and 256 MiB (debug).

#### LN-755: The reference card still writes contracts without `-- `
- Status: fixed (d4631d1): the card's contracts are proof lines
- Source: publication prep, `cargo test` on `main` at 3b3aaf1

`tests/reference_card.rs` fails: the card's fifth code block writes
`requires ...;` and `ensures ...;` as plain lines, which prover phase 1
made proof lines (`-- requires ...;`, L0217, LN-206).

#### LN-756: The coreutils name GNU's source files and internal functions
- Status: decided (owner, 2026-11-27): lane-coreutils is GPL-3.0-or-later, treated as a derivative of GNU coreutils; the GNU-faithful fmt and tsort stay (2,090/2,090); the clean-room base64/base32/basenc decoders are kept
- Source: publication prep (the `lane-coreutils` README's provenance statement)

The published coreutils README says the tools are independent
reimplementations from GNU's documented behaviour, not derived from GNU's
source (GPL-3.0; the repository is Apache-2.0). But comments and the
README name GNU's sources and internals: `fmt.lane` ("GNU's fmt.c,
followed exactly"), `tsort.lane` ("from its tsort.c"), `common/tabs.liner`
(`expand-common.c`), `common/encodings.lane` (`decode_4`, `decode_8`), and
the README (`strintcmp`, `last_component`, `quotef`). The owner should
confirm how those tools were written before publishing. If GNU's source
was read to write them, the statement is wrong and those tools need a
clean-room rewrite from the manual and black-box comparison; if not, the
comments should say "matches GNU's behaviour" without naming its files.

#### LN-757: Advent of Code example inputs in the public `lane` repository
- Status: fixed (fac9481, d86b510, f65f926, 79118e4) as decided (owner, 2026-11-27, option (a)): the examples, their answers, and the five older day versions the differential tests ran moved to `projects/advent-of-code/testdata` (private); the compiler's tests read them from there and skip with a note when the project is absent, as the other project tests do; `tools/publish.sh` drops the old paths from the `lane` mirror's history and scrubs the inline examples from old `.rs` and `.md` text with `tools/publish-scrub.txt`
- Source: publication prep (audit of the `lane` mirror)

Advent of Code asks that puzzle text and inputs not be redistributed, and
its solutions go to the private `lane-advent-of-code`. But the compiler's
tests carried the 2015 puzzles' example inputs with the puzzles' published
answers (`src/main.rs`, `src/native/differential.rs`), five older day
solutions and a recipe in `src/native/testdata/`, and one example key in
this file (LN-330). Now `testdata/examples/<name>.example` and `.answer`
hold each input and answer, `testdata/flat/` and `testdata/records/` the
older versions, and the tests have no puzzle text. The scrub list has no
comment lines on purpose: git filter-repo reads every line as text to
replace. The audit of the rebuilt mirror's `git log -p --all` for every
moved line finds only generic strings (`"abc"`, `malformed line`) and
Lane's own invented inputs; the mirror's tests pass with the Advent of
Code tests skipped.

---

#### LN-1316: Help language models learn Lane (the owner's to do)
- Status: open
- Source: owner, 2026-11-30
- Rules: none

Models learn a language from public text crawled before their training
cutoff, so the lag is months. What helps most, roughly in order:
1. Plenty of public, idiomatic code under a clear license: the `lane`,
   `lane-coreutils` and `lane-examples` repos, and the owner's public
   Advent of Code 2026 repo, each with a README that says what Lane is.
2. A crawlable documentation site (GitHub Pages is enough) with a short
   tutorial, the reference card, and an `llms.txt` at its root that
   points to them.
3. Lane solutions on rosettacode.org, which is heavily scraped and puts
   each task beside other languages' solutions.
4. Posts and discussion: a launch post, Hacker News, the relevant
   subreddits, a blog post per design idea (units in names, the
   bakery, tasks).
5. A Wikipedia article waits for independent coverage (articles,
   talks, papers by others); one written by the language's author is
   likely to be deleted.


## Bounded recursion

Found while building bounded recursion (LN-065, LN-550), 2026-11-27.

#### LN-770: A `!=` guard doesn't narrow a range at its end
- Status: open
- Source: bounded recursion, 2026-11-27
- Rules: R22, R98; related LN-065

After `return 1 if n__count_i == 0;`, `n__count_i` in 0 to 20 is still
0 to 20 to the ranges, so the recursive call's `n__count_i - 1` keeps a
range check (L1020) that a proven build refuses (L0853). Writing the
guard as `n__count_i < 1` narrows it. Suggested fix: a `!=` fact that
equals an end of the interval moves that end by one (Frama-C's Eva and
SPARK's flow both narrow so); Rel today has no `!=`.

#### LN-771: Native code doesn't compile a recursive function that returns an array or a collection
- Status: open
- Source: bounded recursion, 2026-11-27
- Rules: R5, R109; related LN-065

A recursive call needs its result's type before the routine is
compiled; native code takes it from the name (a record or nullable
value) or the static type (a single value). An array or collection
result is sized from the routine's `return`s, so the build stops with
L0701 and the program runs on the VM only. Suggested fix: size the
result from its declaration (`sizes.rs`) before compiling the body.

#### LN-772: A loop's `-- decreases` wasn't compiled natively
- Status: fixed (a692ee9)
- Source: bounded recursion, 2026-11-27
- Rules: R77; related LN-012

A loop's measure keeps its value as the pass starts in a slot of its
own (an IR `Set`), which native code refused as an internal store
(L0701), so a program with a loop measure ran on the VM only. Native
code now keeps the slot in the frame, and the measure tests agree on
both engines.

#### LN-773: A measure is one whole number; Ackermann needs a pair
- Status: fixed (da4991e), decided 2026-11-28, option (b) spelled as a list, `-- decreases m__count_i, n__count_i;`: a development build checks the list in order as each call enters, on the VM and natively (L1040); the ranges prove each item at least 0 and the list smaller in order at each call; every routine of a cycle states as many measures (L0999); Ackermann (`rosetta-code`) states its pair, with its output unchanged. Open: what depth a list proves (LN-989; a proven build refuses such a cycle's depth until then), a loop's list (LN-990)
- Source: bounded recursion, 2026-11-27; showcase pack 1 (`rosetta-code`)
- Rules: R5; related LN-065, LN-550

Ackermann's calls make `(m, n)` smaller in order: `m` falls, or `m`
stays and `n` falls. With one number, the showcase writes
`m * (VALUE_LIMIT + 1) + n`, which is right only because `n` is
bounded, and needs a constant to say so. Options: (a) keep one number;
(b) a list compared in order, `-- decreases m__count_i, n__count_i;`,
as SPARK's `Subprogram_Variant` and Dafny's `decreases` allow; C and
Rust have neither. Recommended: (b), when a second real case appears.

#### LN-774: A cycle's depth must cover the measure's largest start, far above the real depth
- Status: decision needed
- Source: bounded recursion, 2026-11-27; showcase pack 1 (`rosetta-code`)
- Rules: R5; related LN-065, LN-773

A proven build shows the depth from the measure: a chain whose measure
shrinks and stays at least 0 is no longer than its largest start. For
Ackermann that is 4,003, while the calls nest at most 126 deep for the
table it prints, so the stack reserves 4,004 frames, about 30 times
what it uses. Options: (a) keep the rule; (b) let a smaller stated depth
stand where the prover shows it another way (the measure falling by
more than 1 per call, or the arguments' ranges at the calls); (c) keep
the run-time depth check (L1041) in a proven build for such cycles.
Recommended: (a) now, (b) with the decision procedure (prover phase 3).
For a list of measures (LN-773) the largest start is a list, and how
deep a chain of calls under it can go needs a rule of its own: LN-989.
Ackermann now states its pair, and the overestimate is unchanged.

#### LN-775: The flow of a recursive routine isn't found by a fixed point
- Status: open
- Source: bounded recursion, 2026-11-27
- Rules: R27; related LN-543, LN-065

`flow.rs` derives a routine's flow by walking its body, and a call of a
routine it is already walking (a recursive call) takes that routine's
written `-- derives` line, or every argument when there is none. That
is safe, but can say a result depends on a parameter it doesn't, so a
written `-- derives` line that leaves it out is refused (L0914).
Suggested fix: iterate the cycle's flows to a fixed point, as SPARK's
flow analysis does for mutually recursive subprograms.

#### LN-776: A recursion deeper than its depth is reported at the measure
- Status: open
- Source: bounded recursion, 2026-11-27
- Rules: R5; related LN-065

L1041 points at the `-- decreases` line, where the routine's entry
check is, not at `-- recursion <= N;`, which it is about (the message
names the depth). Suggested fix: give each failure of `RecursionEnter`
its own position.

#### LN-777: `argument(k)` in a recursive routine isn't compiled natively
- Status: open
- Source: bounded recursion, 2026-11-27
- Rules: R5, R84; related LN-065

Native code copies `argument(k)` into one buffer per call site in
static memory, which is safe only while the call site can't run again
before its view is read. In a recursive routine a recursive call can,
so native code refuses it (L0701) and the program runs on the VM.
Suggested fix: a buffer per call in the frame, sized by the longest
argument (a bound the bakery would state), or a copy into the caller's
storage.

#### LN-989: What depth a list of measures proves
- Status: fixed (781f5c7); decided (owner, 2026-11-30): (a) the compiler works out the depth bound from the measure's ranges. Built: a proven build shows a cycle's stated depth covers `(H1 + 1) * ... * (Hk + 1) - 1`, each `Hk` the largest value the ranges give item k at the entry of any routine of the cycle (4 * 1001 - 1 = 4,003 for Ackermann's `(m, n)`); a smaller depth, an item with no upper bound, or lists of different lengths stay L0917
- Source: building LN-773, 2026-11-28
- Rules: R5, R110; related LN-773, LN-774

A proven build shows a cycle's stated depth from its measure: a chain
of calls whose measure shrinks and stays at least 0 is no longer than
the measure's largest start (LN-774). A list compared in order
(`-- decreases m__count_i, n__count_i;`, LN-773) has no single largest
start: when `m` falls, `n` may start again anywhere in its range, so
the chain is bounded only by how many lists lie below the largest start,
which needs each later item's largest value at every call, not only at
the first. Stage 0 proves the list smaller at each call and each item
at least 0, but leaves such a cycle's depth unproven, so a proven build
refuses it (L0917); a development build checks the depth when it runs
(L1041). Options: (a) the number of lists below the largest start, each
later item bounded by the largest value the ranges give it anywhere in
the cycle: for `(m, n)` with `m` up to 3 and `n` up to 1000 that is
3 * 1001 + 1000 = 4,003, what Ackermann's `m * 1001 + n` stated before;
(b) keep the run-time depth check (L1041) in a proven build for a cycle
with a list (LN-774's option (c)); (c) a proven build accepts only one
whole number as a measure, and a list stays a development build's.
SPARK proves the variant decreases but leaves the stack to GNATstack,
which needs a bound written by hand for recursion; Dafny proves only
termination. Recommended: (a), the rule a single measure already
follows, with LN-774's tighter depth to come for both.

#### LN-990: A loop's measure is one whole number
- Status: open
- Source: building LN-773, 2026-11-28
- Rules: R77; related LN-012, LN-548, LN-773

A recursive routine's `-- decreases` may now be a list compared in
order (LN-773), but a loop's is one expression: `-- decreases n__count_i,
k__count_i;` first in a loop block is a syntax error asking for `;`.
SPARK's `Loop_Variant` takes several expressions compared in order, as
its `Subprogram_Variant` does, and Dafny's loop `decreases` takes a
tuple. A nested search whose outer index falls while the inner one
restarts needs one today (`outer * WIDTH + inner`), with a bound
written in. Suggested fix: allow the list in a loop's line, checked at
each `restart` as a recursion's is at each call (L1024) and proved item
by item.

---

## Documentation

#### LN-186: Stale text in the design notes
- Status: open
- Source: review 11-18 #16; safety scorecard 16 and its list of contradictions, next 3; learnability (stale notes)
- Rules: R65, R104

Most of the reviewers' list was cleaned up (bf78c85 and later). Still
stale: R65's status and OQ 11 call division rounding open (R104 decided
it); 4.5 and 13.7 use the old rounding names (LN-095); the open
questions from the AoC 2015 samples still list `return … if` (LN-042)
and say the VM copies each argument (it shares them, 13.7).

Documentation pass (a3c597e): the section 15 items named in LN-1016 are
gone.

#### LN-187: No normative specification or formal grammar
- Status: open in part: the formal grammar is written and normative (`grammar.md`, LN-326); a normative specification of the meaning is not
- Source: review 11-18 #15, #16; safety native, next 3; notes OQ 27; certification section 5

The design notes describe the language, but no normative specification
or formal grammar exists, so the VM is not an independent oracle and
there is no qualification baseline.

#### LN-900: The card says a stored value converts between units; floats do not
- Status: fixed (707f506): a float converts between scales of its unit, times the binary64 nearest the factor; on the card too (de6dfaf): section 4 says a float converts between scales with no method
- Source: kalman-filter WRITING-LOG.md (reference card section 4); L0882

Section 4 says a value stored into another unit of its kind converts. For
floats it does not: `metres` into `centimetres` gives L0882 "a float doesn't
convert between units yet".

Card: section 4 should say a float converts as a whole number does, rounded to nearest even, with no method written.

#### LN-901: No count-free scale for floats; a ratio has no name
- Status: fixed (b173c62): `count` already scaled any unit, floats and whole numbers; now tested on both engines, documented, and L0710 points a `ratio` name to `count`; on the card too (de6dfaf): section 2 says a pure number is named in `count`, and `count` scales any unit
- Source: kalman-filter WRITING-LOG.md (card section 2 and 4); L0713

A float can be scaled only by a constant, and a constant carries a unit from
its name. The quotient of two equal units is reported as `count`, and
`metres * count` is not `metres`. So halving or any pure scale needs a declared
compound unit, and the card does not say so. The kalman filter avoided both
by reshaping its formulas.

Card: section 2 or 4 should say a plain number is named in `count` (`constant HALF__COUNT_F := 0.5f;`), that `count * metres` is metres, and that `metres / metres` is `count`.

#### LN-902: A float local declared with no value passes check and fails at run time
- Status: fixed (6ae0366): definite assignment (L0628) already covered every kind, floats included; the lowering gave a float declared with no value the whole number 0 as its unread starting value, which a float can't be stored over, so it stopped at the first assignment; floats now start at 0.0; on the card too (de6dfaf): section 3 says a local may start with no value, floats at 0.0
- Source: kalman-filter WRITING-LOG.md; L1010 at run time

`variable measured__metres_f;` (card section 3, L0628) passes `lane check`,
then `lane run` fails with L1010 "cannot store a float where a number is held".
Initialising to `0.0f` fixes it.

Card: section 3 is right as it stands once this is fixed: a local may start with no value, of any kind.

#### LN-903: Float holes print the full binary64 expansion
- Status: fixed (7c8c88f): a bakery format gives a float its places and rounding (`places: 2`, `rounding: nearest_even`), rounded exactly; what a plain hole shows is LN-960; on the card too (de6dfaf): section 8 says to give floats a format
- Source: kalman-filter WRITING-LOG.md (card section 8)

The card says a hole shows a float but gives no format. The output is the
exact binary value, about 45 digits. Whole-number holes are the only readable form.

#### LN-904: Entry procedure naming rule is not in the card
- Status: fixed (de6dfaf): section 1 gives the start's naming rule (a status choice, or no unit; the program's file)
- Source: kalman-filter WRITING-LOG.md (card section 1); L0409, L0506, L0818

The card's example works only because the choice name matches the procedure's
suffix. A void start named `x__x` is read as a number name. Neither rule is stated.

#### LN-905: Conversion factor must be an exact fraction
- Status: fixed (de6dfaf): section 1 says a conversion factor is an exact fraction (`1/100 * metres`, not `metres / 100`)
- Source: kalman-filter WRITING-LOG.md (card section 4); L0711

The card shows `unit kilometres equals 1000 * metres;`. `metres / 100` gives L0711;
`1/100 * metres` is accepted. The rule is not stated.

#### LN-906: No square root built-in
- Status: fixed (7dd1edd): `square_root(x)` of a float, correctly rounded (sqrtsd natively, whole-number arithmetic on the VM), in the square root of its unit (L0320), below zero L1110; on the card too (de6dfaf): section 4 lists `square_root`
- Source: kalman-filter WRITING-LOG.md (card section 4, built-ins)

The built-ins are minimum, maximum, absolute_value and the character functions.
Newton's method had to be written by hand.

Card: section 4's built-ins should list `square_root(x)` for floats, with `square_metres` giving `metres`.

#### LN-907: The card does not say what an `if` with no `else` does on false
- Status: fixed (de6dfaf): section 6 says an `if` with no `else` skips to the context's end when false
- Source: kalman-filter WRITING-LOG.md (card section 6)

The false path goes to the context's end. The state-machine example shows the
pattern; the card does not state it.

#### LN-908: "A literal takes the unit of where it goes" is vague
- Status: fixed (de6dfaf): section 2 says a literal takes the unit of where it goes, with `(F + F) - 1.0f` as the example
- Source: kalman-filter WRITING-LOG.md (card section 2)

`(F + F) - 1.0f` works when `F` is `count`, but the card does not say the literal
can take that unit.

#### LN-909: The liner must repeat body parameter names exactly
- Status: fixed (de6dfaf): section 1 says the body repeats the liner's parameter names (L0848); the common-mistakes table lists it
- Source: kalman-filter WRITING-LOG.md (card section 1); L0848

The card says the body "repeats each signature exactly", and it does. The
writer forgot to rename the liner signature when renaming the body, which gave
L0848. The card is right; this entry records the gap in the writer's habit only.

## Fixed point

Found while building fixed point (LN-108), 2026-11-28.

#### LN-920: A fixed-point product must fit 64 bits before it is rounded
- Status: open
- Source: building LN-108
- Rules: R86; related LN-108

`(a * b).round_nearest_even()` multiplies the stored steps exactly, then
converts the product to the destination's delta. The product is an
intermediate, so it must fit 64 bits (L1009) even when the rounded result
would: two values of 2^31 steps each (Q31 at full scale) overflow. A unit
conversion is already one operation exact in 128 bits; a fused
multiply-and-rescale would lift the limit. Compared: MATLAB keeps a full
precision product (word lengths add), Rust's `fixed` widens inside
`mul`, TR 18037 leaves it to the implementation, and the AUTOSAR IFX
library names a 32×32→32 multiply with a shift.

#### LN-921: Collections don't hold fixed point
- Status: open
- Source: building LN-108
- Rules: R92; related LN-108

A queue, set, or map of `_q` values is L0310: a collection declares one
range for everything it holds, and no delta. Proposed: the delta after
the range, as for arrays (`q__volts_q_queue[8] range 0.0 to 5.0 delta
0.01`). Fixed point is exact, so it could be a key too.

#### LN-922: Bit encodings don't take fixed-point fields
- Status: open
- Source: building LN-108; related LN-207, LN-913
- Rules: R23

A CAN signal is a raw whole number times a factor plus an offset
(DBC). A `_q` field whose delta is the factor (`0.05`) would decode to
its physical value directly, the offset as a reading's (R101). Today an
encoding's fields are whole numbers, so a program scales them by hand.

#### LN-923: No conversion between fixed point and floats
- Status: fixed (b668985); decided (owner, 2026-11-30): option A of the proposal, `to_float(v__volts_q)` and `to_fixed(model__volts_f).round_nearest_even()`; a `to_fixed` without its rounding named is an error. Built: `to_float(x)` of a `_q` value is the exact `k / N` rounded once to nearest even (binary32 in a binary32 unit); `to_fixed(y).round_x()` of a float is `y * N` rounded once by the method, worked out exactly in whole numbers on the VM and natively (`floats::fixed_to_float`, `floats::to_fixed`, tested against `y`'s exact decimal); no method is L0715, a call that isn't the whole value stored in a `_q` name is L0261, a change of unit in the same step L0262, a result past 64 bits L1009 and past the destination's range L1020; tests on every engine (`tests_fixed`, `native/agree.rs`), and the random programs convert both ways. Choices left: LN-1346
- Source: building LN-108
- Rules: R59, R116; related LN-622

`to_float` and `to_count` take whole numbers (L0308), so a `_q` value
reaches a float only through a whole number. Wanted: `to_float(x__q)`
rounding once to nearest even, and a float to `_q` by a rounding method
at the destination's delta, as a float to a whole number. Ada converts
between fixed and float with an explicit type conversion; MATLAB's
`fi` casts with a rounding method.

#### LN-924: A quotient by a fixed-point value must be stored whole
- Status: open
- Source: building LN-108
- Rules: R104

`(a / b).round_x()` with `b` fixed point takes its delta from its
destination, so it is the whole value stored (L0309): `(a / b).round_x()
+ c` needs a named constant first. Explicit, but one line longer in
every filter. An inline form naming the delta was not designed.

#### LN-925: `lane units` shows a fixed-point conversion's factor on steps
- Status: open
- Source: building LN-108
- Rules: R25

A conversion from delta 0.001 to delta 0.01 of one unit shows `× 1/10`,
the factor on stored steps, beside `metres at delta 0.001` and `metres
at delta 0.01`. The physical factor (1) and the change of delta would
read better apart.

#### LN-926: A fixed-point range's bounds are numbers or constants only
- Status: open
- Source: building LN-108
- Rules: R22

A `_q` range bound is a number or a `_q` constant (maybe negated) of the
same delta (L0305); arithmetic on constants (`LIMIT__VOLTS_Q - MARGIN__VOLTS_Q`),
which whole-number ranges allow, is refused, since the bound's steps must
be known before the ranges fold it.

#### LN-927: `lane ranges` shows a fixed-point range in steps
- Status: open
- Source: building LN-108
- Rules: R98

The ranges work on stored steps, so `lane ranges` lists `0 to 12000`
for `range 0.0 to 120.0 delta 0.01`, and the width it implies. The run
time message shows decimals (L1020); the listing should too.

#### LN-928: `1` in fixed-point arithmetic means one unit, not one step
- Status: fixed (1b81c37): the `1` carries its name, `1__volts_q`, so one volt is written as one volt (LN-1144). Before: open
- Source: building LN-108; related LN-317
- Rules: R108

A literal takes the unit and delta of where it goes, so `x__volts_q + 1`
adds 1.00 V (100 steps at delta 0.01), as `x__metres_i + 1` adds a metre.
LN-317 decided that every literal but `0` will carry its name
(`1__volts_q`), which would make this visible; until typed literals are
built the rule is the whole numbers'.

#### LN-929: A fixed-point value converts to a whole number without a method when exact
- Status: fixed (f8e021c), decided 2026-11-28: a fixed-point value stored into a whole number names a rounding method even when the conversion is exact, or it is L0715, whose help names all five (each gives the same value there); `lane units` lists it as exact with its method named. An exact change of delta within fixed point stays implicit. The fixed-point PID showcase never leaves fixed point for a whole number, so it is unchanged
- Source: building LN-108
- Rules: R25

`x__kilovolts_q` at delta 0.001 is a whole number of volts, so storing it
in `n__volts_i` is an exact conversion, implicit by R25. A float always
needs a rounding method to become a whole number. Should leaving fixed
point always name one, for the reader, even when nothing rounds?

#### LN-930: A fixed-point hole with no known range is 64 characters as text
- Status: open
- Source: building LN-108
- Rules: R21; related LN-253

Used as a value, a literal with holes is text of its longest length. A
`_q` hole whose range isn't known when its length is worked out (a field,
a `range ?` local) counts the longest any delta allows, 64 characters
(`fixed::SHOWN_MAX`); a declared range gives its own length.

#### LN-931: A fixed-point hole takes no bakery format
- Status: open
- Source: building LN-108, rebased onto named formats (LN-484)
- Rules: related LN-484, LN-108

`{x__volts_q:money}` is L0310: a format sees a whole number, and a
fixed-point value's stored steps would show as that number. The format's
conversion (`unit`, `places`, `rounding`) already shows a whole number as
a ratio (`formats::raw_ratio`), so a delta 1/N could join it as one more
factor, and the literal's length would count the delta's places.

---

#### LN-1341: A hole holding `to_float(x)` named no float format
- Status: fixed (b668985)
- Source: building LN-923, 2026-11-30
- Rules: LN-1240, LN-960

A hole may hold a call (LN-1240), and a float names a format (LN-960),
but `"{to_float(x__volts_q):exact}"` was L0341, "a format doesn't suit
the value": the checker gave a built-in's result no unit, so it wasn't
known to be a float. `to_float(x)` is now a float in its argument's
unit, so a hole of it takes a float's format.

#### LN-1346: `lane units` doesn't list conversions between fixed point and floats
- Status: fixed (65e7cec), as decided (owner, 2026-12-02, (b)): `lane units` lists, in source order, each `to_float` (its unit, the delta, binary64 or binary32, and exact while its steps fit 53 or 24 bits when the delta is binary, else rounded once to nearest even) and each `to_fixed` (its method, its destination and the destination's delta), after the unit conversions; read from the program as lowered, where both have names of their own. Whether to work out exactness from the value's range is LN-2204
- Source: building LN-923, 2026-11-30
- Rules: R25; LN-923

The proposal (question 2) suggested `lane units` list which conversions
between fixed point and floats are exact, as it lists unit conversions.
Built as: not listed; `to_count` stays the only deliberate conversion
it lists. Options: (a) as built; (b) list each `to_float(x)` (exact when
the delta is binary and the steps fit 53 bits, else rounded to nearest
even) and each `to_fixed(y)` (with its method and the destination's
delta). Recommended: (b), a small change to the listing, so a reviewer
finds every place a float meets fixed point.

## Advent of Code starter kit

Found while building the Advent of Code 2026 starter kit
(`projects/advent-of-code/template/`, `common/parsing`, `common/grid`,
`common/answers`, `tools/new-day.sh`; see
`projects/advent-of-code/STARTER.md`), 2026-11-29, with the release
`lane.exe` of 2026-11-28 20:54. Points it met again that already have
entries: declarations before the guards that make them safe (LN-013:
the breadth-first search of `y2016_day24` wraps a constant in a block of
its own after the `return if`), running totals that don't calculate (a
loop's sum needs the answer's range written out), text padded with
spaces (LN-189, LN-230: `.size()` of a line that ends in spaces is
short, so a line's length is its view's `.length`), text of different
lengths stopping `==` (L1011; LN-233, decided, would make them unequal),
no assert (LN-137: a `check` start is a status choice, its `exit_code`
encoding and compare procedures, in `common.answers`), no nullable
collection (LN-205), no generics (LN-038: two list records of two
capacities), and a parameter clashing with a constant in another case
(LN-004: `grid__text` against `GRID__TEXT`).

#### LN-1100: The kit's types sit in a root recipe because `lane.exe` predates LN-664
- Status: fixed (f077811): the records and `Grid_Direction` are in `common/parsing.liner` and `common/grid.liner`, and each program lists the types it uses; `parsing.recipe` is gone. `Verdict` and its exit codes stay in a root recipe, `answers.recipe`, since a `.liner` can't hold an encoding (LN-1161). The kit needs a `lane` built with LN-664 and LN-1101
- Source: AoC starter kit, 2026-11-29
- Rules: R43, R96; related LN-664

The release `lane.exe` (2026-11-28 20:54) was built before LN-664
(9558acf, 22:38), so a `.liner` still refuses `record`, `choice` and
`outcome` (L0848), although the reference card shows `outcome Parsed_Leg`
in `legs.liner`. The kit's records (`Text_Span`, `Span_List`,
`Field_List`, `Number_List`, `Grid_Shape`, `Grid_Point`), the
`Grid_Direction` and `Verdict` choices and `Verdict`'s exit codes are in
`projects/advent-of-code/parsing.recipe`, which every program of the
project reads, as `assembunny.recipe` is. To do before December 1:
rebuild `lane.exe`, then move these types into `common/parsing.liner`,
`common/grid.liner` and `common/answers.liner`, and list them in each
day's `use` line.

#### LN-1101: A choice-indexed constant array in a `.liner` loses its choice index
- Status: fixed (55a0a0e): a public constant keeps the choice its spec writes as a dimension, so an importer indexes it by the choice; the importer must import the choice (L0849); `common.grid` gives `STEP_X__COUNT_I` and `STEP_Y__COUNT_I` tables in place of its two step functions (d0cde41)
- Source: AoC starter kit, 2026-11-29
- Rules: R102

```lane
// grid.liner
constant STEP_X__COUNT_I[Grid_Direction] := {
    NORTH__GRID_DIRECTION := 0,
    EAST__GRID_DIRECTION := 1,
    ...
};
```

An importer's `STEP_X__COUNT_I[WEST__GRID_DIRECTION]` is L0828 ("indexed
by position, and this is a `Grid_Direction` choice"): the imported
constant arrives as a plain array. In the declaring file the same table
works (`RIGHT_OF__GRID_DIRECTION` in `grid.lane`, `RIGHT_OF__HEADING` in
2016's day 1). `common.grid` exports `step_x__count_i(direction)` and
`step_y__count_i(direction)` functions instead of the two tables. Ada and
Rust keep an array's index type across a package or crate boundary.

#### LN-1102: A `-- decreases` line that reads `.restarts()` crashes the compiler
- Status: fixed (3e6d14d): a proof line that reads `.restarts()` gives its loop a counter, as a statement does; at a `restart`, a measure that reads its loop's counter is the next pass's, with the counter already stepped. A proven build still refuses such a measure (L0917): LN-1160
- Source: AoC starter kit, 2026-11-29
- Rules: R7; related LN-548

```lane
constant LIMIT__COUNT_I := 10;
procedure solve(void) {
    variable left__count_i range 0 to LIMIT__COUNT_I := LIMIT__COUNT_I;
    start context_loop {
        -- decreases LIMIT__COUNT_I - context_loop.restarts();
        return if left__count_i == 0;
        left__count_i := left__count_i - 1;
        restart context_loop;
    } end context_loop
}
```

`lane check` passes it; `lane run` panics at `src\vm.rs:128` and `lane
build` at `src\native\codegen\stmts.rs:171`, both "index out of bounds:
the len is 2 but the index is 4294967295", an internal compiler error.
A breadth-first search has no counter of its own, so `.restarts()` is the
natural measure; `y2016_day24` counts its passes in a variable instead.
Expected: the measure is read like any other, or L0955's help says which
names a measure may read.

#### LN-1103: A span can't stand for its text, so each use repeats the whole view
- Status: fixed (51882b2, with 2de1d72 after rebasing onto text as its own type): a constant in a block holds a view for the rest of the block (sizes.rs gives it one size per dimension the view keeps, those known only when running left to the view); its brackets are worked out and checked once, at the declaration, and its value is the view as it was then. The lowering looks at the rest of the block: when nothing writes the viewed array (no assignment to it, and for a module-level one no procedure call) it declares `declare_view L.. in place`, read in place natively through its own pointer and length slots; otherwise `declare_view L.. copied (n elements)`, copied once into frame storage of the viewed array's capacity, which the native stack and `lane timing` (one `declare_view` cost per element) count. L0823 and L0852 say where a view may be held; tests in `tests_views.rs` run on the VM and natively (agree.rs), with a write after the view is taken, an in-place view shown by `lane ir`, and the stack and WCET of a copy; the fuzz generator writes held views; see design notes 10.4
- Source: AoC starter kit, 2026-11-29
- Rules: R84; related LN-460

A helper can't give a view, so `lines_of__span_list_n` gives spans
(start and length), and every use writes the view out again:

```lane
total__count_i := total__count_i + line_value__count_i(input__text[
        first + line__text_span.start__count_i for line__text_span.length__count_i]);
```

A view can't be named either (L0823), so each line goes straight into a
function call, and 2016 day 3's part 2 writes three such views, each
two lines long, for its three lines. This was the most awkward part of
the parsing code. Compared: Ada names a slice with `renames`
(`Line : String renames Input (A .. B);`), checked once and read in place;
Rust names a borrowed slice (`let line = &input[a..b];`); C keeps a
pointer and a length. Options: (a) a constant may hold a view for the
rest of its block, read where it is used, as Ada's `renames` (LN-460's
fix too): `constant LINE__TEXT := input__text[first + s.start__count_i
for s.length__count_i];`; (b) a built-in that takes a span record,
`input__text.part(line__text_span)`, valid wherever a view is; (c) both.
Recommended: (a), which needs no new type and settles LN-460 as well.

#### LN-1104: No indexable list with a used count; `[last]` of a hand-made one reads its capacity's end
- Status: decision needed
- Source: AoC starter kit, 2026-11-29
- Rules: R16, R92; related LN-038

A queue knows how many items it holds, but isn't indexed (L0822), and a
day needs "line k" or "the third number". So the kit's lists are
records of an array and a count (`Span_List`, `Field_List`,
`Number_List`), and every loop writes `spans__text_span[first for
count__count_i]`. Writing `LINES__SPAN_LIST_N.spans__text_span[last]` for
the last line compiles and reads slot 10000, an empty span: the kit's own
test did it before it was caught. Compared: Ada's
`Ada.Containers.Bounded_Vectors` and Rust's `heapless::Vec` are a fixed
capacity with a length, indexed only below the length; C keeps an array
and a length by hand, as the kit does. Options: (a) a built-in list kind,
`spans__text_span_list[10_000]`, indexed from `first` below `.size()`,
`last` its last item, `for` over its items, `add` stopping when full as a
queue's does (L1018); (b) let a queue be indexed. Recommended: (a); it is
one of R16's fixed-capacity building blocks, and the kit's two list
records and their two `with_...` functions would go.

#### LN-1105: A parsing function can't give "a collection, or malformed"
- Status: fixed (aa0bdbf, with 2de1d72): (a) an outcome's payload may be a collection, with its one capacity in brackets as a declared collection writes it (`RANGES__PARSED_RANGES gives ranges__ip_range_set[1000],`; the example's `1_000` is L0107, since four digits take no `_`, R105); building the member copies the collection in (L1018 past the capacity), the outcome is returned with it, and `on` reads it in its branch like any payload, on the VM and natively (the lowered record holds the collection's block whole), across a module boundary too; (b) a collection is never null and holds no null items, as the code always had it: L0409 now says so, its help gives the name without `_n` and an outcome for "a collection, or malformed", and R82 says `_n` marks an array's elements only; tests in `tests_outcomes.rs` and `tests/modules.rs`
- Source: AoC starter kit, 2026-11-29
- Rules: R82; related LN-205

2016 day 20 wanted `ranges_of(input)` giving its ranges as a sorted set,
or nothing when a line is malformed. Collections are never null (LN-205),
and an outcome's payload can't be a collection (L0829), so the demo
parses and walks the ranges in one function. Writing
`ranges_of__ip_range_set_n` gets L0409 with the help "a nullable number
puts `n` before its representation letter: `__ip_range_set_ni`", which
is wrong advice: a set is no number, and `_ni` doesn't fix it. Options:
(a) an outcome's payload may be a collection; (b) L0409 says collections
are never null and points to an outcome or a flag. Recommended: (b) now,
and (a) with it, since an outcome is the R38 way to report a malformed
input.

#### LN-1106: A guard on a record field doesn't show a `requires` on it
- Status: fixed (21568b9): a whole-number field read through a callee's parameter has its declared range at the call, so `return null if x.count__count_i == 10_000;` shows `x.count__count_i < 10_000` by the decision procedure; the kit's `>=` guards still work and STARTER.md no longer lists the trap
- Source: AoC starter kit, 2026-11-29
- Rules: R100; related LN-601

```lane
return null if lines__span_list.count__count_i == LINE_CAPACITY__COUNT_I;
lines__span_list := lines__span_list.with_span__span_list(start__count_i, end__count_i);
// with_span__span_list requires List__Span_List.count__count_i < LINE_CAPACITY__COUNT_I
```

L0909: "the ranges give no interval for `List__Span_List.count__count_i`".
The field is declared `range 0 to 10_000`, and with `!= 10_000` that gives
`< 10_000`, but the prover doesn't read a field's declared range, so the
kit writes `>=` in every such guard. Expected: a field's declared range is
a fact, as a local's is.

#### LN-1107: A `check` start that gives a status must be called `check__verdict`
- Status: fixed (bec0961, 4c07fb1): (c) and (d), decided by the owner 2026-11-30: a program's bakery block names its other starts by short name, `main_example: example,` and the test `test_check: check__verdict,`, so `lane run day07.lane --main check` runs `check__verdict` (L0895); `lane test` runs every `test_` start and each test program's scenarios. The form is LN-1410, what `lane test` runs LN-1411 to LN-1413
- Source: AoC starter kit, 2026-11-29
- Rules: R45, R122; related LN-666

A start that sets the exit code gives a status choice, so its name ends
in the status's unit (L0409): `lane run day07.lane --start
check__verdict`, where `solve` and `example` are one word. A day's three
starts can't be named in the bakery (LN-666), so the owner types the
long one every day. Options: (a) `--start check` also finds a start
named `check__...` when exactly one exists; (b) keep the rule; the
template and `tools/new-day.sh` print the command. Recommended: (a), for
`--start` only, since the name in the source stays exact.

Built: (c) and (d). Each Advent of Code day has a block, and
`new-day.sh` adds the new day's:

```
program 2026::day07 {
    main: solve,
    main_example: example,
    test_check: check__verdict,
}
```

so a day runs with `lane run day07.lane` (its `solve`), `--main
example`, `--main check`, and `lane test` (every check in the project:
the day's, the helpers' and the demos'), where the owner typed `--main
solve` and `--main check__verdict`. The procedure keeps its full name,
and the bakery says which short name runs it.

#### LN-1108: `.size()` on the whole input in a line loop is 250 times slower than a view
- Status: open
- Source: AoC starter kit, 2026-11-29
- Rules: R21; related LN-189, LN-230

`.size()` scans the text for its last character that isn't a space
(LN-189), so a helper that takes the whole input and a position, and
calls `.size()` on each line, scans the whole capacity per line: 10000
lines in a 400000-character text took 15 s in the VM, 0.6 s with the
size passed in instead, and 0.06 s through `line_length__count_i(
input__text[first + start for all])`. The kit calls `.size()` once per text and passes views. LN-230's
stored length (decided) fixes it; this measures how much it matters to
any text loop.

#### LN-1410: How the bakery names a program's starts
- Status: decision needed (built as (a), bec0961)
- Source: building LN-1107, 2026-11-30
- Rules: R34, R45; LN-527, LN-1107

A program's block names its other starts by keys with a prefix, as a
target's `cost_<opcode>` does: `main_example: example,` is a start run
with `--main example`, and `test_check: check__verdict,` a start that is
a test, run with `--main check` and by `lane test`. `--main` takes a
start's short name first, else a procedure's name; a short name that is
also another routine's name is L0895, so `--main` never means two
things, and a short name has no `__` (L0884). A block may name tests
alone, with no `main` (`common/tests/grid_check`). Options: (a) prefixed
keys, built: the bakery's grammar is unchanged, and a day is four
lines; (b) a block per start, `start check {` with `program:
2026::day07,`, `main: check__verdict,` and `test: true,`, which says
"start" where it is declared, as tasks name their program, but takes
three blocks a day; (c) `--test` instead of `--main` for a test, so a
short name says what kind of start it is. Elsewhere: Cargo lists
`[[bin]]` and `[[test]]` targets by name and path, npm names scripts,
GNAT's project file lists mains. I recommend (a).

#### LN-1411: What `lane test` runs, and where
- Status: decision needed (built as: the VM, the whole project, bec0961)
- Source: building LN-1107, 2026-11-30
- Rules: R34; LN-1107, LN-1265

`lane test` runs each test on the VM, as `lane run` does, in its file's
folder, with no arguments and nothing on standard input; it shows a
test's output only when it fails, prints one line per test (`ok` or
`FAILED`, then the file and `--main <name>`, a command that reruns it)
and a count, and exits 1 when one fails. With no path it runs the whole
project's tests, from any folder in it (as `cargo test` does); with
paths, only the tests of the programs in those files and folders, and a
path that holds no test is an error (exit 64), so a misspelt path never
passes. Open: (a) the VM only, built; (b) natively too, `lane test
--native` or both engines by default, since the engines must agree (a
test that builds natively needs a target and a temporary executable,
and reads its files beside the executable, so its folder); (c) Go's
default, the current folder's tests only. I recommend (a) now and (b)
as a named mode once the owner says which is the default (LN-1334's
"every mode has a name").

#### LN-1412: A test program's scenario is a test without a `test_` key
- Status: decision needed (built as: its `main` is a test, bec0961)
- Source: building LN-1107, 2026-11-30
- Rules: R45; LN-1265, LN-1363

A test program (`tests: idle_speed,`) exists to test, so `lane test`
runs its `main`, its scenario, and each `test_` start
(`test_faulted: faulted,` in idle speed's bakery). An ordinary program's
`main` is never a test: coreutils' tools would read standard input.
Options: (a) built; (b) every test named with `test_`, a test program's
scenario too (`main: idled,` and `test_idled: idled,`), so a test is
always written as one. I recommend (a): a test program's block already
says it tests.

#### LN-1413: A test that gives no status passes unless it stops
- Status: decision needed (built as: allowed, bec0961)
- Source: building LN-1107, 2026-11-30
- Rules: R122; LN-1265

A test passes when it ends normally with exit code 0: a status whose
exit code is 0, or no status and no failed run-time check. Idle speed's
two scenarios give none, so they pass unless they stop; what they print
is compared with `idle_speed.expected` only by stage 0's own test.
Options: (a) built; (b) a test must give a status (L0895 otherwise), so
it can fail by saying so; (c) a test names the output it must print,
`expected_faulted: "idle_speed_faults.expected",`, which `lane test`
compares, as the coreutils' and stage 1's scripts do. I recommend (c)
for scenarios, which print a trace, and (b) otherwise.

#### LN-1414: A program's block can't name a file with a capital in its name
- Status: open
- Source: building LN-1107, 2026-11-30
- Rules: R28, R45; LN-527

A bakery block's name is lowercased as it is read, as names ignore case
(R28), and its file is that path: `program template::dayNN` names
`template/daynn.lane`, which a case-sensitive file system (Linux) doesn't
find, so the template, `template/dayNN.lane`, has no block and `lane
test` doesn't check that it runs (`template/demo/run.sh` checks its four
demos, and each new day's check is a test). Expected: the path keeps
its case for the file and compares names ignoring it, or a program's
file name is lower case (L0889 saying so).

#### LN-1415: The 2015 and 2016 days have no tests
- Status: open
- Source: building LN-1107, 2026-11-30
- Rules: R122; LN-1107

Their `example` and `check` starts print the answers for the puzzles'
examples and give no status, so they are `main_example` and `main_check`
starts, not tests, and `lane test` runs only the helpers' checks, the
demos' and each 2026 day's. Expected: each day's example answers in a
`check__verdict` start, as the template has, named `test_check`.

---

## Stage 1

Found while writing milestone 1 of self-hosting, the lexer in Lane
(`language/stage1/`, plan in [self-hosting.md](self-hosting.md)). Points
the register already held got this source added instead of a new ID:
LN-004 (a result can't be named like its function), LN-054 (changing one
field rebuilds the record), LN-195 (padded text loses trailing spaces),
LN-293 (a bit pattern has no hex form), LN-370 (a recipe can't name a
constant), and LN-400 (a procedure can't fill its caller's array).

#### LN-1120: Stage 0 can't show its tokens or syntax tree, so each stage 1 milestone needs its own oracle
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R15; related LN-359

Each stage 1 milestone is tested by comparing its result with stage 0's
on every file (self-hosting.md, section 8). Stage 0 is a binary crate
with no library, and prints neither tokens nor a syntax tree (it prints
the IR, `lane ir`). For the lexer, `language/stage1/stage0-tokens`
compiles `lexer.rs` and `span.rs` by path, unchanged, with a small
stand-in for `diag.rs`. That works only because `lexer.rs` uses nothing
else of stage 0; `parser.rs` reaches `ast.rs`, `limits.rs`, `diag.rs`
and more, and the next new import in `lexer.rs` breaks the trick.
Proposed: `lane tokens file.lane` (the listing `tokens.lane` prints,
section 5 of the plan) and `lane syntax file.lane` (the tree as an
S-expression), each also as JSON; or a `lib.rs` so tools can link stage
0's front end. Go has `go/scanner` and `go/parser` as libraries; rustc
has `-Z unpretty=ast-tree`; GNAT has `-gnatdt` for its tree.
`lane syntax` is built (LN-2091, 3c3fe60); `lane tokens` is not, so the
lexer's test still uses `stage0-tokens`.

#### LN-1121: A choice-indexed constant array names every member, with no `others`
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R102

`SPELLINGS__SPELLING[Token_Kind]` in `tokens.lane` gives each of the 45
token kinds its spelling, one `MEMBER := value,` per line (L0828), and
11 of them are the empty text: only the 34 symbols have one. Ada's
aggregate ends `others => ""`; C's designated initializers leave the
rest zero; Rust has no such array and writes a `match`. An `others` line
would keep the rule that every member is accounted for, in one line.

#### LN-1122: Every fixed capacity is checked and reported by hand
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R5, R92; related LN-032, LN-184, LN-1104

The lexer has three limits (1 MiB of source, 262_144 tokens, 65_536
comment lines). Each needs a test before its store, a message naming the
limit, and a status, written out at each place (`lexed__tokens_status`
in `tokens.lane`); without them the store stops the program with L1001,
which names an index rather than the limit the input passed. Stage 1
will have about thirty tables (self-hosting.md, section 4). Proposed:
one diagnostic shape for "the input has more X than the limit N", with
its own code, and a standard way to write the check once per table;
whether the limits come from the bakery is LN-184's question.

#### LN-1123: A brace as a character is `"{{"`, so byte tests read as two braces
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R21; related LN-253, LN-261

A lexer compares bytes with characters: `code == character_code("{{")`,
`byte == to_byte("}}")`. A character literal is a text literal, where a
brace is written twice because of holes, so the code says `{{` where it
means one `{`, in 12 places in `lexer.lane` and `tokens.lane`. Rust
writes `b'{'`, C and Ada `'{'`: a character literal has its own quote
and no holes. Proposed: a character literal with no holes (`'{'`), or
no holes in a literal of one character.

#### LN-1124: A proven build can't use a view parameter's length, so the lexer has 75 unproven checks
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R86, R115; related LN-549, LN-552

`lane check --proven --start tokens__tokens_status tokens.lane` reports
75 errors. 24 are bounds checks on `source__byte[]`, whose size "isn't
known when compiling", although each index is guarded by
`at__count_i < source__byte.length` or comes from `code_at__count_i`,
which gives -1 past the end; 6 are loop measures not proved yet (L0917);
most of the rest are cursor fields one past their range after `+ 1`,
where the loop's guard bounds them. So stage 1 can be built only as a
development build, which runs every check. Proposed: the prover takes a
guard on `x.length` as a fact about a view parameter's length, as SPARK
does for an index guarded by `I in X'Range`.

#### LN-1125: With no package-level variables, a compiler's tables are one start procedure's locals
- Status: fixed (8695226): (a), decided by the owner 2026-11-30: nothing calls the main procedure (LN-1330), so native code gives each of its locals and temporaries a place in `.bss`, as a module-level value has, and its frame holds only small temporaries and what its calls pass; on the VM its frame is the first and lives for the whole run. 2015 day 6 needs 320 KiB of stack, not 9 MiB; 2016 day 7 320 KiB. The stage 1 lexer's tables are still a called procedure's locals (LN-1417)
- Source: stage 1 lexer, 2026-11-29
- Rules: R5, R53; related LN-545, LN-400, LN-1006

Package-level variables are removed (LN-545), and a procedure can't fill
its caller's array (LN-400), so every table a phase writes must be a
local of the one procedure that runs the phases, passed down read-only.
The lexer's driver alone holds 1 MiB of source and 262_144 tokens: its
native build has a 20 MiB stack (`stack 20416 KiB`). A whole compiler
needs syntax nodes, names, types, and IR too, about 100 MiB
(self-hosting.md, section 4), all in that procedure's frame. The start
procedure runs once and nothing recurses into it, so its frame could be
static memory by rule. Options: (a) say that the start procedure's
locals are static memory, sized like any static data; (b) a declared
table, a variable that only the start procedure and the routines it
names may write; (c) keep the stack, sized from the call graph (L0888)
as now. I recommend (a): no new syntax, and the listing shows each
table's size.

#### LN-1126: Reading a whole file named at run time takes a 30-line loop
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R5; related LN-400, LN-223

`read_file` takes a literal path next to the program and stops the
program if the file is missing, so a compiler reads its input with
`open_file`, then `read_chunk` into a 64 KiB result, copied into its own
array through a view, a chunk at a time, with a limit test and three
failure arms (`listed__tokens_status` in `tokens.lane`). Every tool that
reads a named file writes this loop (coreutils `cat`, `sort`, `sums`).
Proposed: a built-in outcome that reads a whole file into an array the
caller names, with `TOO_LARGE`, `FAILED`, and the count, as Ada's `Read`
gives the last index filled.

#### LN-1127: `..` ranges change both lexers: `1..5` lexes as `1.` and `.5` today
- Status: fixed with LN-010 (4430c20): in both lexers a `.` followed by `.` ends the number, and `..` is one token; `language/stage1/tests/edges.lane` holds the cases, and the difftest matches on every file
- Source: stage 1 lexer, 2026-11-29
- Rules: R22, R105

Stage 0's number rule takes a `.` after digits as a decimal point and
reports L0106 when no digit follows, so `1..5` is `1.` (an error), then
`.5`. The stage 1 lexer copies that exactly. When `..` ranges are built,
both lexers need the same new rule: a `.` followed by `.` ends the
number. `language/stage1/difftest.sh` will show any difference.

#### LN-1128: Stage 0 copies an unclosed hole as UTF-8 characters but other text byte by byte
- Status: fixed (e641243): an unclosed hole's inside is copied byte by byte, as the rest of the literal; the difftest lists no known difference, and all 167 files match on both engines once LN-1163's suffix is fixed too
- Source: stage 1 lexer, 2026-11-29
- Rules: R21; related LN-358

Inside a text literal, `lexer.rs` adds each source byte as one character
(`value.push(b as char)`), but a hole with no closing `}` adds its
inside with `value.push_str(inner)`, as UTF-8 characters. So an `é` in
the source is two characters (0xC3, 0xA9) in plain text and one (0xE9)
in an unclosed hole. Both are already errors (L0101, L0115), so no
program runs with either value, but the token's value depends on the
path. The stage 1 lexer keeps bytes everywhere; the difftest lists
`tests/open-hole-utf8.lane` as this known difference. Fix: add the
inside byte by byte, as the rest of the literal is.

#### LN-1129: Stage 0 can print its IR but not read it, which the first stage 1 target needs
- Status: fixed (301b293, 90f3261): `lane ir` writes the complete IR text (`-o file.ir`), `lane run --ir` and `lane build --ir` read it back (L0270 to L0272), and `--keep-checks` keeps every run-time check; open questions are LN-1331 to LN-1335
- Source: stage 1 lexer, 2026-11-29; self-hosting.md, section 6
- Rules: R15, R52; related LN-322, LN-323

The plan recommends that stage 1 first writes the Lane IR as text, which
stage 0's VM and native back end then run and build (self-hosting.md,
section 6). Stage 0 has `lane ir` to print the IR, but nothing reads it
back, and the text summarizes some side tables. Two stage 0 changes are
needed: (1) a complete, re-readable IR text, with `lane build --ir
file.ir` and `lane run --ir file.ir`; (2) a mode that keeps every
run-time check, so stage 1's IR can match stage 0's before stage 1 has a
range prover (today the IR records which checks the ranges left out).
Pascal-P did the same with P-code, and LLVM's textual IR is read back by
`llc`. To decide: whether stage 0 takes these two changes.

#### LN-1130: No unit tests below a whole program
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R43; related LN-068, notes 12.2

`bits_value__bits64` or `hole_named__flag` can be tested only through
a program and its output: the lexer's tests are files the whole lexer
reads (`language/stage1/tests/`). A compiler of 30_000 lines needs tests
of its functions alone. Doubles through `.liner` files are decided but
not built (LN-068), and section 12.2 of the design notes is a proposal.
Rust has `#[test]`, Go `_test.go` files, Ada AUnit; the smallest form for
Lane is a test procedure the bakery names, run by `lane test`.

#### LN-1131: Small lookahead offsets get names that are all 2
- Status: open
- Source: stage 1 lexer, 2026-11-29
- Rules: R108; related LN-317

Only `0`, `1`, and `-1` appear in expressions, so the lexer names
`BITS_PREFIX__COUNT_I`, `PROOF_MARK_LENGTH__COUNT_I`, and
`THIRD_BYTE__COUNT_I`, each 2, and builds `TWO__CURSOR` as one step past
`ONE__CURSOR`. The names say why, but in a lexer offsets of 2 and 3
bytes are the grammar itself, and three names for one small number are
noise. Typed literals (LN-317, `2__count_i`) may answer it, if a typed
literal may appear in an expression.

#### LN-1160: A loop measure that reads `.restarts()` isn't proved
- Status: open
- Source: LN-1102's fix, 2026-11-29
- Rules: R7, R100; related LN-548

`-- decreases LIMIT__COUNT_I - context_loop.restarts();` runs in a
development build since LN-1102, but a proven build refuses it (L0917):
the ranges prove a measure only when it is a sum of variables each
stepped toward 0 (`measure_proof` in `ranges/relations.rs`), and a
counter is not a variable there. A counter steps up by exactly 1 on
every `restart`, so `N - c.restarts()` always shrinks; what remains is
showing it at least 0 where the block starts, which needs a bound on the
passes, the thing the measure is meant to give. SPARK's `Loop_Variant`
accepts any discrete expression and proves it from the loop's own
facts. Options: (a) the ranges treat `.restarts()` as a counter that
moves the measure down by 1 on every pass, and prove the lower bound
from a written invariant; (b) leave it, and L0917's help says a measure
over `.restarts()` runs only in a development build.

#### LN-1161: A `.liner` can't hold an encoding, so a module's status choice stays in a recipe
- Status: fixed (1559f17, with 2de1d72): (a) a `.liner` may hold the encoding of a choice it declares; it comes with the choice to every importer that lists the choice, a `.liner` encodes only its own choices, and no other file encodes such a choice (L0280); `Verdict` and its exit codes moved from `projects/advent-of-code/answers.recipe`, now removed, into `common/answers.liner`, and the programs that give `Verdict` list it in their `use` lines; `common/tests/run.sh` and `template/demo/run.sh` pass; tests in `tests/modules.rs`
- Source: LN-1100's fix, 2026-11-29
- Rules: R43, R122; related LN-664

`common.answers` gives `verdict__verdict`, the status of every `check`
start, and a start's status needs `encoding exit_code of Verdict` (R122).
A `.liner` holds records, choices and outcomes since LN-664, but not
encodings (L0848: "encodings go in recipes"), and an encoding in a root
recipe that names a choice from a `.liner` would break every program
that doesn't import the choice. So `Verdict` and its encoding stay in
`projects/advent-of-code/answers.recipe`, which every program reads. Ada
puts a representation clause in the package spec beside its type, and
Rust's `#[repr]` sits on the enum, so both travel with the type. Options:
(a) a `.liner` may hold an encoding of a choice it declares, imported
with the choice; (b) keep encodings in recipes, and a status choice a
module gives stays in a recipe at the project root, as now.

#### LN-1162: A recipe that names a module's type makes every program in its folder import it
- Status: open
- Source: LN-1100's fix, 2026-11-29
- Rules: R43, R80; related LN-664

`template/demo/demo.recipe` declares `record Maze_Step {
point__grid_point; ... }` for 2016 day 24. With `Grid_Point` in
`common/grid.liner`, a program that reads the recipe and doesn't import
`Grid_Point` gets L0409 on the field (`__grid_point_i`), so days 1, 3
and 20 of the demo import it too, with a comment saying why. A day's own
recipe (`2026/aoc2026.recipe`) will meet the same thing as soon as a
record holds a `Grid_Point` or a `Text_Span`. Rust and Ada resolve a
type in a declaration by the declaring file's own imports, not by each
reader's. Expected: a recipe's types read a module's types through a
`use` line of the recipe's own, or a record whose field type isn't
imported is checked only in the programs that name the record.

#### LN-1163: The stage 1 lexer reads no float exponent, and kept a glued suffix's `e`
- Status: fixed (fa3658f, after 7330ade): the stage 1 number scanner takes `e`, a sign and digits after the digits and any fraction, as stage 0 does (LN-621), and its printer writes a missing sign as `+` (`1.0e300f` lists as `1.0e+300`); `language/stage1/tests/exponents.lane` holds the forms, and the difftest matches on every file
- Source: LN-1128's difftest, 2026-11-29
- Rules: R59, R60; related LN-621

`bash language/stage1/difftest.sh` reported `tests/edges.lane` as
differing: stage 0 lists `1.0e` as `decimal 1.0` and stage 1 listed
`1.0e`. Stage 1 also has no exponent rule (LN-621): `6.022e+23f` is one
float token in stage 0 and three tokens in stage 1 (`decimal 6.022`,
`symbol +`, `int 23f`), and `1.0e300f` is a float with an L0106 in stage
0 and a decimal in stage 1. No `.lane` file in the repository writes an
exponent, so the difftest passes. Fix: the number scanner in
`lexer.lane` takes `e`, a sign and digits after a fraction as stage 0's
does, the printer writes a missing sign as `+`, and a test file holds
the forms.

#### LN-1164: The lexer difftest printed no diff when both engines differed
- Status: fixed (13311ea)
- Source: LN-1128's difftest, 2026-11-29
- Rules: R43

`difftest.sh` picked the engine to diff from " vm native" as
`vm native`, looked for `vm native.txt`, and printed `diff: No such
file` instead of the first lines that differ. It now takes the first
engine named.

#### LN-1330: The main procedure can be called, through a recursion cycle, so its locals can't simply be static
- Status: fixed (8695226): (a), decided by the owner 2026-11-30: a call to the main procedure is L0640, at each call. Every start a program's bakery block names is checked when it loads (LN-1416), and the one `--main` names when it runs, is built, or `lane check --main` checks it; the VM and native code refuse IR read back from text that calls it. Its locals are static (LN-1125)
- Source: building LN-1125, 2026-11-30
- Rules: R5, R37, R45; related LN-1125, LN-065, LN-773

LN-1125 (a) rests on "nothing calls the main procedure", and the checker
doesn't make it so. A main procedure in a declared cycle checks clean:

```
procedure main(void)
-- recursion <= MAX_DEPTH__COUNT_I;
-- decreases START__COUNT_I;
{
    helper(START__COUNT_I);
    return;
}
```

with `helper` (`-- decreases n__count_i;`) calling `main();`. The call
compiles and runs, and stops at the entry with L1040, since a constant
measure can't be smaller than its caller's. So the body never runs twice
at once, but only by that run-time check (which a proven build would
have to prove), and the entry has already saved its registers in the
frame. So LN-1125 (a) is not built. A prototype that puts the main
procedure's locals in static memory (not committed) measured: 2015
day 6, 9,088 KiB of stack to 320 KiB; 2016 day 7, 704 to 320 KiB; six
more days 64 KiB less; the stage 1 lexer, 20,416 KiB either way, since
its tables are locals of `from_file__tokens_status`, which its main
procedure calls (they would have to move into the main procedure).
Elsewhere: C++ forbids using `main` at all ("shall not be used within a
program"), C and Rust let a program call it, Ada's main subprogram is
an ordinary one. Options: (a) an error when the main procedure is in a
recursion cycle (nothing may call it), then its locals are static; (b)
static locals only for a main procedure in no cycle, its frame
otherwise; (c) static anyway, relying on the measure check. I recommend
(a), C++'s rule: one check in the checker, and the static frame is then
true by rule.

#### LN-1331: `--keep-checks` IR still has the ranges calculated for `range ?`
- Status: open
- Source: building LN-1129, 2026-11-30
- Rules: R22, R98; related LN-1129

`lane ir --keep-checks` keeps every run-time check, but a slot declared
`range ?` still carries the range the ranges calculated (5.2), and the
stores into it are checked against that range. A compiler with no range
prover can't write those ranges, so its IR differs from stage 0's
wherever a program says `range ?` (56 project files do; stage 1's
sources don't). Options: (a) stage 1's sources never use `range ?`
until stage 1 has the prover; (b) `--keep-checks` also leaves out the
calculated ranges, which changes what the program checks; (c) stage 1
ports the range calculation early. (a) costs nothing today.

#### LN-1332: The IR reader doesn't check each instruction's type
- Status: open
- Source: building LN-1129, 2026-11-30
- Rules: R15, R52; related LN-1129, LN-154

`lane run --ir` and `lane build --ir` check the IR text's form, that
everything it names is there, the stack code, and that it is the text
`lane ir` writes (L0270 to L0272), but not that each instruction's
static type is the one its operation gives. Native code chooses its
templates by those types, so an IR that names `whole` where the value
is text could build into wrong code. Today the IR stage 1 writes is
compared with `lane ir`'s, line by line, before it is trusted. Options:
(a) keep that comparison as the check; (b) an IR type checker in the
reader, the lowering's own `op_type` run again on what was read, as
LLVM's verifier and the JVM's bytecode verifier check the IR they
load. (b) before stage 1's IR is used without stage 0's beside it.

#### LN-1333: A program run or built from IR text reports errors with no source line
- Status: open
- Source: building LN-1129, 2026-11-30
- Rules: R15; related LN-1129

The IR text names each source file but carries no source, so a
run-time error from `lane run --ir` or an executable from `lane build
--ir` shows the code, the message, and the file, line and column, but
not the source line under it. Standard output and exit codes are the
same as the source's, and an executable built from the IR is the same,
byte for byte, when given the sources. Options: (a) as now; (b) read
the source files the header names when they are there (output that
depends on what is on disk); (c) carry the source text in the IR, as a
section of its own. (a) is enough for stage 1, whose output is compared
on standard output and exit codes.

#### LN-1334: The name of the keep-every-check mode
- Status: fixed (65e7cec), as decided (owner, 2026-12-02): one option, `--checks needed|all|none`, on `lane check`, `run`, `build`, `timing`, `ir` and `fpga`, `needed` the default (`checks_option.rs`). `all` keeps every check, recorded as kept in the IR, and audits: a check the ranges proved that fails is L1090 on the VM, so there is no separate audit mode. `none` is the proven build, refused while a check is unproven (L0853). `--proven`, `--keep-checks` and `--audit-checks` are refused, naming the new spelling (LN-2200); `lane help`, `lane explain`, the card and the design notes (5.2a) use it. Which commands take which values is LN-2201; a native build with `all` reports a proved check's failure by its own code, not L1090 (LN-2202); the debugger's two settings are LN-2203
- Source: building LN-1129, 2026-11-30
- Rules: R100; related LN-1129

The mode LN-1129 asks for is built as `--keep-checks` on `lane ir`,
`lane run` and `lane build`: every run-time check is kept and recorded
as kept, whatever the ranges prove. Example: `lane ir day01.lane --main
solve --keep-checks -o day01.ir` writes `{L1009 overflow kept}` where
the plain IR has `{L1009 overflow omitted "..."}`. The name says what
the output has, and pairs with `--audit-checks` (checks left out but
evaluated) and `--proven` (none kept). Other names: `--all-checks`;
`--no-range-proofs` (says the cause, not the effect); `--unproven`.
Recommend keeping `--keep-checks`.

#### LN-1335: The IR reader takes only the text `lane ir` writes
- Status: decided (owner, 2026-11-30): (a) only the canonical text, as built
- Source: building LN-1129, 2026-11-30
- Rules: R15, R52; related LN-1129, LN-1332

The reader (`ir/read.rs`) accepts IR text only if printing what it read
gives the same text, byte for byte (L0272); only `\r\n` line ends are
read as `\n`. So a compiler that writes the IR must write `lane ir`'s
spaces, notes and templates too, which it must anyway to be compared
with `lane ir` line by line, and no second spelling of the same program
can hide a difference. Example: `  [add/i64]` written as ` [add/i64]` is
refused. Options: (a) only the canonical text (built); (b) read any
spacing and ignore the notes, `%n` and templates, checking only what
they are derived from. Recommend (a) while stage 1's IR is compared
with stage 0's; (b) only if a tool other than a Lane compiler writes
IR.

#### LN-1416: Every start the bakery names may not be called, not only `main`
- Status: decision needed (built as: every start, 8695226)
- Source: building LN-1330, 2026-11-30
- Rules: R45; LN-1107, LN-1330

A run starts at one procedure, and nothing may call that one (L0640).
When a program loads, each start its bakery block names (`main`,
`main_<name>`, `test_<name>`) is checked so, since any of them may be
the one a run starts at: a day whose `example` called `solve` would be
refused, though a run of `example` never calls itself. Options: (a)
every start, built: a start is a place a program begins, and `lane
check` reports what `lane run --main` would; (b) only the block's
`main` when the program loads, and the chosen start when it runs. No
Advent of Code day, coreutils tool, or example calls one of its starts.
I recommend (a).

#### LN-1417: The stage 1 lexer's tables are still on the stack
- Status: open
- Source: building LN-1125, 2026-11-30
- Rules: R53; LN-1125

The main procedure's locals are static now (LN-1125), but the lexer's
tables (1 MiB of source and 262_144 tokens) are locals of
`from_file__tokens_status`, which its main procedure calls, so its
native build still needs `stack 20416 KiB`. Expected: the tables move
into the main procedure and are passed down, as LN-1125 says, when the
lexer is next changed.

## Concurrency build

Found while building tasks, shared values, and channels in stage 0
(phases 1, 2 and 4 of the concurrency proposal's section 10, and its
sections 4.4, 5.3 and 7.2), 2026-11-29. The choices the proposal and the decisions
left open are recorded here, so the owner can revisit each.

#### LN-1260: A bakery time names its unit in its key
- Status: fixed (1b81c37, d2bbc26): a time is a named number, `every: 10__milliseconds_i,`, and the unit in the key is L0314; a core's speed keeps `cycles_per__<unit>` (LN-1394). Before: decided (owner, 2026-11-30): when named numbers are built (LN-317, LN-1144) a bakery time becomes `every: 10__milliseconds_i,`; until then the unit stays in the key as built (7ad1d00)
- Source: concurrency build, 2026-11-29; proposal 3.3
- Rules: R25, R34, R96; LN-501, LN-317, LN-520

The proposal writes a time as a named literal, `every
1__milliseconds_i;`, which needs LN-317 (not built) and an expression
in the bakery, which holds only data. Options: (a) the key names the
unit after `__`, as the target's `memory__mebibytes` does, and the value
is a whole number: `every__milliseconds: 5,`, `deadline__microseconds:
250,`; the unit is one the recipes declare, converted exactly to the
clock's (L0863); (b) the value is a named literal once LN-317 is built,
`every: 5__milliseconds_i,`; (c) every time in the clock's unit, with
no unit written. Built: (a), the form most like the existing bakery;
(b) can replace it with no change to the steps.

#### LN-1261: The keys of task, interrupt, shared, and channel blocks
- Status: fixed (c36b5f9): as decided (owner, 2026-11-30), a project holds several programs with tasks: each `task`, `interrupt`, `health`, `shared`, and `channel` block names its program, `program: idle_speed,` (nesting was the other option); the keys otherwise as built (7ad1d00); a connection between two programs is LN-1360
- Source: concurrency build, 2026-11-29; proposal 3.3, 3.7
- Rules: R34, R45; LN-501, LN-507, LN-509

The proposal's sketch nests the tasks inside a `program` block; the
bakery as built (LN-520) has no nesting. Built: a program with tasks
names its `clock` in its own block instead of a `main` (both is L0883,
since its entry points are its steps, R45), and a bakery has at most
one such program, whose tasks the `task`, `interrupt`, `shared`, and
`channel` blocks are (L0884 for a second). A `task` has `step`,
`initial` (absent for a step with no state), `every__<unit>` with an
optional `offset__<unit>`, or `on` a channel with `separation__<unit>`,
then `deadline__<unit>` and `budget__<unit>`, all required but
`initial` and `offset`. An `interrupt` has `step`, `initial`, `vector`
(a name), `separation__<unit>`, `deadline__<unit>`, and
`budget__<unit>`. A `shared` block is named by the connection's whole
name (`speed__rpm_i_shared`) and has `initial`; a `channel` has
`capacity`, 1 to 65,536. An `initial` is a whole number, `true` or
`false`, or a constant of the program; a fixed-point or record value is
always a constant. `priority` and `core` are refused with help (LN-506,
LN-505). Built for several programs (c36b5f9): each block's required
`program` key names a `program` block with a `clock` (a path for a
program in a folder, `program: ecus::brake,`; L0884 otherwise), names
are each program's own (two programs may each have a task `sensor`),
and a program has at most one health step. `lane run`, `lane timing`,
and `lane check` take the program whose file they are given, and the
timing report names it. Nesting the blocks inside the `program` block,
as ARINC 653 nests a partition's processes and ports, was the other
option; naming the program keeps the bakery's one shape and says where
each block belongs in the block itself, as an AUTOSAR ECU extract maps
each component to its ECU (proposal 3.3 compares AUTOSAR, ARINC 653 and
Simulink).

#### LN-1262: `outside: true` marks a connection the world outside writes
- Status: decision needed (built, 7ad1d00); a value another program writes is a `link` (LN-1360), and one only the world outside reads is `to: outside,` in a link (LN-2163)
- Source: concurrency build, 2026-11-29; proposal section 6 ("no task reads a connection nobody writes"), 7.2
- Rules: R100; LN-502, LN-035

A sensor's raw value is written by hardware, which registers will
describe (LN-035, not designed), and on the VM by a test script. Without
a mark, the wiring check refuses a connection that steps read and no
step writes. Built: `outside: true,` in a `shared` or `channel` block
says the world outside the program is its one writer; a step may not
write it too (L0856), and only such a connection may be written by a
test program's scenario (L0865, LN-1265). When registers are designed,
an interrupt step that reads one may replace most uses; the key may then
become a register's name. A connection another program of the project
writes is LN-1360.

#### LN-1263: A connection's range is written on each step's parameter
- Status: decided (owner, 2026-11-30): as built (bfaa10a), a connection's range on every step's parameter, checked to be the same
- Source: concurrency build, 2026-11-29; proposal 3.3, 5.1, section 6 ("types and units agree")
- Rules: R22, R89, R96; LN-502

The proposal declares a shared value's range in the bakery (`shared
raw_travel__millimetres_i_shared range 0 .. 120 := 0;`), but bakery
values hold no ranges. Built: every step parameter that names a
connection carrying whole numbers declares its range, as any whole
parameter does (L0720), and every step that takes the connection
declares the same range (L0858); the writer proves each value it
publishes or sends is in it (L0724, or a run-time check), and readers
rely on it for what `latest` and `received` give. The type and unit
need no check of their own: wiring is by name, and the name says both.
An event task's item parameter takes the channel's range too.

#### LN-1264: `send` gives nothing, and a channel's first drop tells no one yet
- Status: fixed (bfaa10a, 79cc311): a channel's first drop is a fault, written to the run's output and told to the health step as `DROPPED__TASK_FAULT_KIND` (LN-1301)
- Source: concurrency build, 2026-11-29; LN-504's status
- Rules: R38, R100; LN-504, LN-508

LN-504 chose (b): a full channel drops its oldest item and counts it,
readable by sender and receiver. So `send(c_channel, item);` gives no
outcome, and the proposal's `Send_Result` (`SENT__SEND_RESULT`,
`FULL__SEND_RESULT`) isn't built; `c_channel.dropped()` gives the count
since start-up, a whole number from 0. The decision also tells the
health step on the first drop; the health step (LN-508) is built as a
`health` block (LN-1300), and each channel's first drop is told to it.

#### LN-1265: The test script's form
- Status: fixed (f236d10): (b) as decided (owner, 2026-11-30): a test program, `program idle_speed_test { tests: idle_speed, main: idled, }`, compiled with the program it tests, whose scenario drives the tasks with `run_until`, `raise`, `overrun`, `watch`, `publish`, `send`, and `latest`; the bakery-form script and `--script` are removed; the choices the decision left open are LN-1361 to LN-1363
- Source: concurrency build, 2026-11-29; proposal 7.2 ("tests feed channels and shared values from a script, and read the others")
- Rules: R34, R43; LN-503, LN-520

Built: `lane run prog.lane --script prog.script`, the script in the
bakery's form and read by its reader: `run { until__milliseconds: 100,
}` (required, once: jobs released before it run), `publish x_shared {
at__milliseconds: 40, value: 950, }` and `send c_channel { ... }` (only
an `outside` connection, at once, before the releases at that time),
`interrupt name { at__microseconds: 55_250, }`, and `watch x { }`, which
writes each value a shared value takes when it becomes visible and each
item sent on a channel. A value is a whole number in range, a flag, or a
constant of the program of the carried type (L0865). A program with
tasks has no main, so `lane run` needs `--script`. Other forms
considered: a script written as Lane steps in a test bakery (proposal
7.2's test variant, which waits for variants, R43); a line format of
its own (a second grammar).

Built (f236d10), proposal 7.2 and design notes 11.1: of R43's variants
nothing was built (substitution at a `.liner` boundary, LN-068, has no
syntax yet), and a test needs only the smallest: one variant of one
program that adds a file and replaces no body. A `program` block with
`tests: <program>` compiles its own file with that program's file as
one program, and its `main` is the scenario, a procedure whose
parameters are the connections it uses, named and ranged as the steps'
are. It is the world outside: it publishes and sends at once, only to
`outside` connections; `run_until(t)` runs every instant before `t`, a
reading of the clock (L0291 to go back); `raise(PART)` and
`overrun(PART)` name a member of `Task_Part` (LN-1301); `watch(c)`
writes what a connection takes; `latest(x)` reads a value now, so a
scenario can check results and give a status (R122). Only the test
program's own file calls these (L0865). The idle speed example's two
scripts became the scenarios `idled` and `faulted` of
`idle_speed_test.lane`, with the same `.expected` output.

The old form goes, as (b) over (a) said. Removing it loses little: a
script listed its feeds in any order and had them sorted by time, where
a scenario is written in time order (a `run_until` never goes back);
and a script was data a tool could write without knowing Lane, where a
scenario is Lane (a generator writes it as easily, and the compiler
checks its types, units, ranges, and names, which the script reader
checked only in part). The order at one instant changed too (LN-1362).

#### LN-1266: On the VM every job takes no logical time
- Status: decided (owner, 2026-11-30): as built (bfaa10a), every job takes no logical time on the VM; a mode where jobs take their budget comes later
- Source: concurrency build, 2026-11-29; proposal 3.5, 7.2
- Rules: R110; LN-503, LN-509

The simulation releases each job at its time and runs it to its end at
that instant, in priority order. For shared values this is exact under
logical execution time: a job's reads and the visibility of its
publications depend only on release times and deadlines. For channels,
which deliver at once, it is one possible timing: on a target, a lower
priority job released earlier may still be running when a higher one
sends it an item and see it, and on the VM it never does. And
`clock_time()`, the physical clock (LN-509), gives the release time on
the VM, since the host's clock would differ run to run. Expected: a
note in each run's output when a channel couples tasks of different
priorities, or a VM mode that gives each job its budget as its time.

#### LN-1267: An interrupt raised twice within its separation is counted once
- Status: fixed (bfaa10a, 79cc311): a raise that finds one waiting is a fault, `EARLY__TASK_FAULT_KIND`, written to the run's output and told to the health step (LN-1301)
- Source: concurrency build, 2026-11-29; proposal 3.7
- Rules: LN-507, LN-508

The proposal holds an early edge in the pending flag (built: it is
handled when the separation has passed) and counts two edges inside one
separation as a fault reported to the health step. A raise that finds
one already waiting is merged into it, so the two are handled once, and
that is reported as a fault.

#### LN-1268: "Not both read and write one connection" is checked per procedure
- Status: open (bfaa10a)
- Source: concurrency build, 2026-11-29; proposal 3.4
- Rules: LN-502

A step may not both publish and read one shared value, nor send on and
receive from one channel (L0855). The check looks inside one procedure;
a step that publishes a value and passes it to a procedure that reads
it is not caught. The one-writer check (L0856) does follow connections
through the procedures a step passes them to; this one should too.

#### LN-1269: A type named like a connection's ending is not refused
- Status: open
- Source: concurrency build, 2026-11-29; LN-512
- Rules: R89, R93; LN-512

A name whose unit ends in `_channel` or `_shared` names a connection
(`faults__fault_event_channel` carries `Fault_Event`). A record named
`Radio_Channel` would make a value `tuned__radio_channel` read as a
channel of `Radio`, and `channel` alone (a record `Channel`) is still a
type. Expected: a recipe type whose name ends in `_Channel` or
`_Shared` is an error, as the collection kinds' endings should be.

#### LN-1270: The bakery's words are built without a token of their own
- Status: decided (owner, 2026-11-30): as built (7ad1d00), which is K11's rule for reserved words: each is reserved only in its own kind of text
- Source: concurrency build, 2026-11-29; LN-512, K11
- Rules: R93; LN-512, LN-1143

LN-512 reserves the scheduling words only in the bakery, and `channel`
and `shared` only as the last word of a connection's name. Built: both
are marked current in `KEYWORDS` (`lane keywords` lists them so), with
no lexer token: the bakery reader refuses a scheduling word as a
block's name (L0883), and a name ending in `_channel` or `_shared` is a
connection; `channel` and `shared` alone still lex as names. The kalman
filter example's `format step` was renamed `format number`. Lexing
them as keywords in the bakery would need a bakery mode in the lexer,
and keys such as `every__milliseconds` are whole names anyway.

#### LN-1271: The clock counts from 0 at start-up
- Status: decided (owner, 2026-11-30): as built (bfaa10a), the clock reads 0 at start-up
- Source: concurrency build, 2026-11-29; proposal 3.8
- Rules: R22, R101; LN-509

`release_time()` and `clock_time()` give a whole number of the clock's
unit, a reading, in the range 0 to 2^63 - 1: start-up is time 0, as the
VM's run starts at 0. The proposal doesn't say where the clock starts
or how a target's wrapping timer becomes a 64-bit count (LN-028, the
wrapping range type, decided for timers, would describe a narrower
clock).

#### LN-1272: A watched fixed-point value shows its stored steps
- Status: open
- Source: concurrency build, 2026-11-29
- Rules: LN-108, LN-1265

A script's `watch` writes a value as the VM shows it (`value::display`):
a fixed-point value shows its stored whole number of steps, not its
decimal, and a record its fields with the same rule. Expected: a
watched value shown as a hole shows it, with its delta.

#### LN-1273: Module-level variables are refused only in a program with tasks
- Status: open (bfaa10a)
- Source: concurrency build, 2026-11-29; proposal 8 (R53)
- Rules: R53; LN-545

The proposal makes a package-level variable an error in a program with
tasks (L0864, built). LN-545 removes package-level variables from the
language, which isn't built; when it is, L0864 becomes part of that
rule.

#### LN-1300: The health step is a `health` block
- Status: decision needed (built as (a), 79cc311)
- Source: concurrency build, 2026-11-29; proposal 4.4 ("a health step declared in the bakery, an event task on a built-in fault channel"); LN-508
- Rules: R34; LN-501, LN-508, LN-512

The proposal names a health step but not how it is declared. Options:
(a) a block of its own, with an event task's keys but `on`, since its
channel is built in, and that channel's `capacity`:
```
health monitor {
    step: handled__health_log,
    initial: HEALTHY__HEALTH_LOG,
    capacity: 4,
    separation__milliseconds: 1,
    deadline__milliseconds: 1,
    budget__microseconds: 20,
}
```
(b) an ordinary `task` with `on: health`, naming a reserved channel;
(c) a key of the program block, `health: handled__health_log,`, with
the step's timing elsewhere. Built: (a), at most one per bakery; its
priority comes from its deadline like any task's (LN-506), and
`health` is a bakery word (LN-512). (b) needs a name no channel may
have; (c) leaves the step's timing nowhere.

#### LN-1301: What the health step is told: a `Task_Fault`
- Status: fixed (99f3fcb): (b) as decided (owner, 2026-11-30): `Task_Fault.source__task_part` is a member of `Task_Part`, a choice the compiler makes from the program's bakery, its members sorted; replaces the numbers built in 79cc311; the choice's name and members are LN-1361
- Source: concurrency build, 2026-11-29; proposal 4.4; LN-508, LN-1264, LN-1267
- Rules: R80, R96; LN-1300

The health step's item is a record the language gives a program with
tasks, read after the language's own recipe (`tasks::recipe`):
`choice Task_Fault_Kind { OVERRUN__TASK_FAULT_KIND,
DROPPED__TASK_FAULT_KIND, EARLY__TASK_FAULT_KIND, }` and `record
Task_Fault { kind__task_fault_kind; source__count_i range 0 .. 65_535;
at__<clock>_i ...; }`, its time in the bakery's clock unit. The source
is a number: a task's (counted from 0 over the `task`, `interrupt` and
`health` blocks in bakery order) for a stopped job or an early
interrupt, a channel's (over the `shared` and `channel` blocks) for a
first drop; `lane timing` prints both numberings. This is ARINC 653's
form (an error code and a process number). Options: (a) numbers, as
built; (b) a choice made from the bakery's task and channel names, so
an `on` over the source names each; (c) the name as text. (b) reads
best but makes the language give a type made from the bakery.

Built (99f3fcb): `tasks::recipe` gives a program with tasks `choice
Task_Part`, one member per task, interrupt, and health step by its name
(`IDLE_CONTROL__TASK_PART`) and per channel by the description before its
`__` (`FAULTS__TASK_PART`), sorted, so reordering the bakery changes
nothing; and `record Task_Fault { kind__task_fault_kind;
source__task_part; at__<clock>_i ...; }`. An `on` over the source names
every member, as any choice's does, so a task added to the bakery is
one the health step must handle; two parts that would be one member are
L0290. The run's fault lines name the member, and `lane timing` dropped
its numbering. The idle speed example's health step names each part in
an `on` (`written`).

#### LN-1302: On the VM, an `overrun` line stops a job at its end
- Status: decision needed (built, 79cc311)
- Source: concurrency build, 2026-11-29; LN-508, LN-1266
- Rules: R110; LN-1265

The VM has no real time (LN-1266), so a job overruns only when the
scenario says (LN-1265): `overrun(IDLE_CONTROL__TASK_PART);` stops that
task's first job released at or after the scenario's time. Built: the job runs, then
is stopped before it returns, the latest a budget timer could stop it:
the task keeps its old state, its publications are dropped (under LET
they wait for its deadline), what it sent stays sent, and the fault is
reported at its release plus its budget. Options: (a) as built; (b)
stop it before it does anything; (c) a VM mode that gives each job its
budget as logical time and stops a job a script lengthens. (a) shows
the most a stopped job can have done.

#### LN-1303: A program with tasks may have no health step, and every fault is written
- Status: decision needed (built, 79cc311)
- Source: concurrency build, 2026-11-29; LN-508
- Rules: R115; LN-1300

Built: the `health` block is optional. On the VM every fault is written
to the run's output (`30200 microseconds: fault: ...`) whether or not a
health step is told, so a test sees it; on a target, a fault with no
health step would be told to no one. Options: (a) optional, as built;
(b) required in a program with tasks; (c) required in a proven build
only (R115), a warning otherwise.

#### LN-1304: The fault channel's own drops are told to no one
- Status: open (79cc311)
- Source: concurrency build, 2026-11-29; LN-504, LN-1264
- Rules: LN-1300

The health step's channel drops its oldest fault when full, as any
channel does (LN-504), and counts it; telling the health step of its
own channel's drop would need room in that channel. The count can't be
read: the health step has no connection to the channel (its item is
its parameter). Expected: the kernel keeps the count, and the next
fault record says how many were lost before it.

#### LN-1305: The cost model counts each instruction once, and a size only where work grows
- Status: open (a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.2
- Rules: LN-510

`lane timing` costs each IR instruction at its opcode's cycles
(`timing::COSTS`, a simple in-order core with no cache). An instruction
whose work grows with what it touches costs once per item, by the sizes
the types give: a list, a fill, a collection made or copied, a
collection's or a text's method (a search times the text it looks
for), a record literal's fields, a text's holes. Moving a whole record
or array costs one instruction, and the process built-ins (output,
files) one built-in each, which a target has none of. Expected: copies
counted by the value's words, from the layout native code uses, and a
cost table per real core from measurement or its manual.

#### LN-1306: The timing model is in a `target` block
- Status: decision needed (built, a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.2 ("the target file gives each instruction's cost"); LN-510
- Rules: R34, R96; LN-524, LN-1260

LN-510 puts per-target timing in a target block. Built: `target ecu {
cycles_per__microseconds: 100, cost_div: 40, }`: the core's cycles in
one unit of time the recipes declare (converted to the clock's, L0876),
and any IR opcode's cycles as `lane ir` names it (an unknown opcode is
L0883, with the nearest). A target with a speed may leave out `system`:
Lane analyses it, and `lane build --target ecu` says it has no back end
for its core yet (LN-511). `lane timing --target ecu` picks one; with
none named, the first target with a timing model. Options: (a) keys of
the target block, as built; (b) a block of its own (`core ecu { ... }`,
but `core` is the multicore word); (c) a target file the bakery names,
as the proposal sketched (`target "cortex_m4_168mhz.target";`), which
a chip's vendor could ship.

#### LN-1307: With no timing model, one cycle per unit of the clock
- Status: decision needed (built, a9391c1)
- Source: concurrency build, 2026-11-29
- Rules: LN-1306

A program whose bakery gives no speed is timed on the abstract core at
one cycle per unit of its clock (a microsecond for the idle speed
example), and `lane timing` says so on its first line. Options: (a) as
built; (b) no times without a speed: WCET in cycles only, and no budget
or deadline check; (c) a proven build refuses a program with tasks and
no timing model, as proposal 4.3 says ("a target with no timing
model").

#### LN-1308: Where loop bounds come from, and a `-- decreases` measure not proved
- Status: decision needed (built, a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.1; LN-012, LN-548
- Rules: R7, R77

A loop's passes come from the source, the smallest bound found: what
the ranges prove (`ranges::LoopBound`: a for-each's array, `.restarts()
< N`, a counter, design notes 5.2), a for-each's items by the size its
type gives, a loop an array operation became by the length it walks
(with an array parameter's length from each call), and `-- decreases
e;`, which allows at most as many restarts as the most `e` starts at.
A measure the ranges didn't prove still bounds the loop in a
development build, which checks it on every pass (L1024): a run that
breaks it stops. Options: (a) as built; (b) only a proved measure
counts, as a proven build requires (L0917). A loop with no bound makes
its function's WCET unbounded, and `lane timing` names the loop.

#### LN-1309: A recursive cycle costs its longest body times its calls to the depth
- Status: open (a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.1 ("recursion runs at most its stated depth")
- Rules: R5; LN-065

A cycle of routines with depth d whose bodies each make at most k
calls into it runs at most 1 + k + ... + k^d bodies on one first call,
so its WCET is that times its longest body. Sound, but loose: a body
that calls twice on separate paths counts twice, and every body counts
as the longest. Ackermann's function overflows 128 bits and is
reported unbounded. Expected: the measures (LN-773) to bound each chain
more tightly.

#### LN-1310: Timing diagnostics come from `lane timing` only, warnings until `--proven`
- Status: fixed (a536330): as decided (owner, 2026-11-30): `lane check` reports a step with no WCET bound (L0875), a warning, and an error with `--proven`; `lane build --proven` reports L0873 to L0875 as errors with the target's model before refusing the program (L0701), so it refuses them once programs with tasks can be built; `lane timing` stays the full report
- Source: concurrency build, 2026-11-29; proposal 4.3 ("a proven build refuses a deadline not shown met")
- Rules: R115

Built: `lane timing` reports a deadline not shown met (L0873), a step's
WCET over its budget (L0874), and a step with no WCET bound (L0875) as
warnings, and as errors with `lane timing --proven`. `lane check` and
`lane build` don't run the analysis (a program with tasks can't be
built yet, L0701). Options: (a) as built; (b) `lane check` warns too,
which needs a timing model for every check; (c) `lane build --proven`
runs it and refuses, once the kernel exists.

#### LN-1311: The coupling report is part of `lane timing`
- Status: decision needed (built, a9391c1)
- Source: concurrency build, 2026-11-29; proposal 5.3; LN-509
- Rules: certification.md 2.2

Built: after the tasks' table (the control coupling: releases and
priorities), `lane timing` lists each connection with its number, kind,
writers or senders (or "outside the program"), readers or receiver, and
when a reader sees it (at the writer's deadline, or at once, with its
capacity), then each step that reads `release_time()` or
`clock_time()`, through the procedures it calls (LN-509). Options: (a)
as built, one report; (b) a `lane coupling` command of its own, with
JSON for review tools. Coverage of coupling by tests (Taster counting
each connection written then read) is not built.

#### LN-1312: Blocking counts one `send`, and the runtime's own time isn't counted yet
- Status: open (a9391c1)
- Source: concurrency build, 2026-11-29; proposal 3.8, 4.3
- Rules: LN-502, LN-511

A task's blocking is the longest a lower priority sender holds the lock
of a channel with several senders whose ceiling (its highest sender's
or receiver's priority) is at least the task's: one `send`, at the cost
table's `builtin` cycles. Response times use budgets as written; the
kernel's own work (releases, the index switch at deadlines, the budget
timer) isn't added, since the kernel isn't built (LN-511). Expected:
the kernel's WCET added to each budget, and each channel's copy timed
by its item's size.

#### LN-1313: WCET is of the development build's code
- Status: open (a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.2
- Rules: R100, R115

`lane timing` lowers the program as `lane run` does, with every
run-time check a development build keeps and each `-- decreases`
measure checked on every pass. A proven build leaves out what it
proves, so its code is no slower. Expected: `lane timing --proven` to
time the proven build's code.

#### LN-1314: A function with an array parameter is timed per call
- Status: open (a9391c1)
- Source: concurrency build, 2026-11-29; proposal 4.1
- Rules: R75

A loop over an array parameter (`values__count_i[]`) is bounded by the
length each call gives, so a caller's WCET counts it, but the function
alone, in `lane timing`'s list of functions, has no bound when the
ranges don't bound the length. Expected: the list to show such a
function's WCET per item of the length.

#### LN-1315: Budgets on functions in a target block are not built
- Status: open
- Source: concurrency build, 2026-11-29; LN-510's status ("optional per-function budgets in a target block")
- Rules: LN-510

LN-510 allows an optional budget per function in a target block, so a
library function can be held to a time on one chip. Not built: `lane
timing` reports every function's WCET, and only tasks have budgets.
Expected: `budget_<function>__<unit>: N,` in a target block, checked by
`lane timing` (L0874).

#### LN-1318: Time points and positions in the bakery and the health step's record
- Status: decision needed
- Source: owner, 2026-11-30 (are positions and differences named alike in the bakery and in Lane?); LN-1013
- Rules: R101; LN-1013, LN-1261, LN-1265, LN-1301

LN-1013 makes `index` a position and `count` a difference, as R101's
readings and differences. The clock follows it: the bakery's `clock:`
names a reading (`unit release_microseconds is reading of
microseconds;`), `release_time()` gives one, and `every`, `deadline`
and `budget` are differences. Three places don't:
1. `Task_Fault.source__count_i` numbers a task or channel by its
   position in the bakery, so it is an index, not a count (moot if
   LN-1301 names them instead).
2. A test script's `at__milliseconds: 40` is a time point written in a
   difference unit, read as time since start-up.
3. A task's `offset__milliseconds: 5` (its first release, a difference
   from start-up, the word AUTOSAR schedule tables and ARINC 653
   partition windows use) shares its word with a recipe's `offset`,
   which moves a reading scale's zero (`unit celsius is reading of
   kelvin offset 27_315/100;`).
Options: (1) `source__index_i` once `index` is built; (2) a script's
times in the clock's reading unit, or keep "since start-up" in a
difference unit; (3) keep `offset`, or rename it (`first__milliseconds`).

Items 1 and 2 are moot (99f3fcb, f236d10): a `Task_Fault` names its source by a
member of `Task_Part` (LN-1301), not a position, and the script is gone
(LN-1265): a scenario's `run_until` takes a reading of the clock
(`END__RELEASE_MICROSECONDS_I`), the clock's own unit. Item 3 remains.

#### LN-1360: A connection written by another program of the project
- Status: fixed in part (ae83e2a): as decided (owner, 2026-12-02), (b): a `link` block names both ends, `from:` and `to:` a program's path and its connection, and the medium's `latency` (LN-2170); both ends exist (L1360), have one name and one range, the range checked by compiling the other program (L1361, LN-2161), and the link is the reading end's one writer and the writing end's reader (L1362, L0856, L0857 met); `to: outside,` is a value only the world outside reads (LN-2163); a test program runs the other end beside the one it tests with `with:` (L1363, LN-2164). Still open: the frame (LN-2162), losses (LN-2165), stale data (LN-2167), two clocks (LN-2166), the debugger (LN-2168), and end-to-end latency in `lane timing` (LN-2169)
- Source: concurrency build, 2026-11-30; LN-1261 (the owner: think about connections between two programs)
- Rules: R34, R100; LN-502, LN-1262, LN-035

Two ECUs' programs in one project (LN-1261) often share a value: the
brake ECU sends its demand to the engine ECU over a bus. Today each
program's connections are its own. The reading program can declare the
value `outside: true`, as for a sensor; the writing program can't
declare it at all, since a connection written and never read is L0857.
Options: (a) the reading end names the program that writes it, `from:
ecus::brake,`, in place of `outside`: the compiler checks that the
writer has a connection of that name, kind, and range, counts the other
program's reader so the writer's L0857 is met, and a test program could
run both programs together; (b) a `link` block names both ends and the
medium, `link demand { from: ecus::brake::demand__percent_i_shared, to:
ecus::engine::demand__percent_i_shared, }`, as ARINC 653's connection
table joins two partitions' ports and AUTOSAR maps a signal to a frame;
(c) `outside: true` on both ends, the writing end meaning "read
outside", with no check that the two agree. Recommended: (a) now, for
its check that both ends agree, with (b)'s medium (frame, latency, loss)
added as a block of its own when buses and registers are designed
(LN-035); a reader of a value from another ECU should treat it as stale
when it stops arriving (proposal section 11, stale data). Both (a) and
(c) also need a way for a program to write a value only the outside
reads (an actuator, a bus frame), which L0857 refuses today.

#### LN-1361: The name and members of `Task_Part`
- Status: decided (owner, 2026-12-02): as built; tests raise a `task_part` member
- Source: concurrency build, 2026-11-30; LN-1301
- Rules: R31, R80; LN-1301, LN-1265

LN-1301 (b) left the choice's form open. Built: the choice is
`Task_Part`, named for what it lists, the parts of a program's system;
the fault's field is `source__task_part`, and a scenario's `raise` and
`overrun` take the same members (LN-1265). A task's, interrupt's, or
health step's member is its name in capitals, `IDLE_CONTROL__TASK_PART`;
a channel's is the description before its name's `__`,
`FAULTS__TASK_PART` for `faults__fault_event_channel`, since a member
name holds one `__`. A task named like a channel's description, two
channels with one description, or a task's name with `__` in it is
L0290. A shared value has no member: it is never a fault's source, and
an `on` would have to name members that can't occur (R100). The members
are sorted by name, so the bakery's order changes nothing. Options for
the name: (a) `Task_Part`, as built; (b) `Task_Fault_Source`, exact for
faults but odd in `raise(OVERSPEED_SWITCH__TASK_FAULT_SOURCE)`; (c)
`System_Part`, though "system" also names a target's operating system
in the bakery. For channels: (a) the description, as built; (b) the whole
name with `__` made `_`, `FAULTS_FAULT_EVENT_CHANNEL__TASK_PART`, which
needs no L0290 between channels but reads worse. Recommended: as built.

#### LN-1362: At one instant, the scenario acts first
- Status: decided (owner, 2026-12-02): (a) the scenario first, as built; unique priorities are LN-1512
- Source: concurrency build, 2026-11-30; LN-1265
- Rules: R110; LN-503, LN-1266

A script's feeds at time `t` came after the publications whose
deadline was `t` and after the faults of jobs stopped at `t`, and before
the releases at `t`. A scenario acts between two `run_until` calls, so
its actions at `t` come before everything else at `t`: `run_until(t)`
runs every instant before `t` and stops. Options: (a) the scenario
first, as built: the world outside is the input of the instant, and
`run_until(t)` means "up to `t`"; (b) `run_until(t)` also applies the
publications and stopped jobs' faults due at `t` and leaves the
releases, as the script did, which makes `run_until` mean "up to and
partly at `t`". The idle speed example's runs are the same either way.
They differ only when a scenario's value and a publication land on one
watched connection at one instant (the order of the written lines), or
when a raise that finds one waiting coincides with a stopped job's
budget running out (the order the health step is told). Recommended:
(a).

#### LN-1363: A test program is a `program` block with `tests`
- Status: decided (owner, 2026-11-30): (a) as built (f236d10)
- Source: concurrency build, 2026-11-30; LN-1265
- Rules: R34, R43, R45; LN-068, LN-527

Built: (a) a test program is a `program` block, named by its file as
every program is (LN-527), with `tests: <program with tasks>` and a
`main`, its scenario; it has no `clock` of its own (L0883), and what it
tests must have one (L0884). Its file is compiled with the tested
program's file, and the tested program's imports come along (a
program's own `.liner`, which a program seldom has, does not). The
scenario may give a status (R122), and `--main`
runs another scenario of the same file. Options: (b) a `test` block of
its own, `test idle_speed_test { program: idle_speed, scenario: idled,
}`, which says "test" where it is declared but adds a kind; (c) a test
variant of the bakery, a second bakery file, which waits for variants
(R43, LN-068). Recommended: (a), which needs no new kind and runs with
the commands every program has; R43's substitution of bodies can extend
it later (a test program that also swaps a module for a double).

#### LN-1364: A step that calls a routine only the test file has
- Status: open (f236d10)
- Source: concurrency build, 2026-11-30; LN-1265
- Rules: R100; LN-1363

A test program is the tested program's file and its own, compiled as
one program, so a step of the tested program could call a routine the
test file defines, and the test program would build. The tested
program on its own refuses it (the name is unknown), and `lane check`
of the tested program shows that; the test program doesn't. The
scenario built-ins are refused in the tested file (L0865), but a test
file's ordinary routine is not. Expected: a step's calls resolved in
the tested program's own names, so a test file can add to it but never
change what it runs.

#### LN-2160: How the bakery orders two tasks with one deadline
- Status: decision needed (built as (a), LN-1512)
- Source: unique priorities build, 2026-12-30; LN-1512 (b)
- Rules: R34, R100; LN-506, LN-1512; L1270, L1271

LN-1512 (b) makes two tasks of one program with one deadline an error
unless the bakery orders them, and left the form open. Priorities stay
computed from deadlines (LN-506), so only a tie is ever written. Built:
(a) a key in the block of the one that comes first, naming the other:

```
task idle_control {
    ...
    deadline: 10__milliseconds_i,
    above: throttle_actuator,
}
```

Three or more of one deadline are a line, each above the next. `above`
names a task, interrupt, or health step of the same program, class,
and deadline, and never makes a loop (L1271); deadlines are compared in
the clock's unit, so `1__milliseconds_i` and `1_000__microseconds_i`
tie. A tie left unordered is L1270, whose help writes the `above` keys
that would order it as the bakery's line order did. Options:
(a) `above: other_task,`, as built: one relation, read where it is
written, and adding a task never renumbers the others; (b) a number
among the tasks of one deadline, `rank: 2,` (1 first), as close to
OSEK's and Ravenscar's numbers as a computed scheme allows, but two
blocks must be read together to know the order, and a third task of
that deadline may renumber the others; (c) an `order` block per
deadline, `order ten_milliseconds { program: idle_speed, first:
idle_control, second: throttle_actuator, }`, which shows a whole tie in
one place but adds a kind of block and keys that are counting words.
How others state priority: ARINC 653 gives each process a base priority
number when the partition creates it; OSEK and AUTOSAR give each task
an `OsTaskPriority` number in the configuration; Ravenscar gives each
task a `Priority` aspect in the source. All three allow two tasks one
number and serve them first in, first out, so their order is decided by
which job arrives first while running. Lane writes no number, keeps the
order between equals static, and names it as a relation, as a linker
script or a Make rule states "this before that" without a global
index. Recommended: (a).

#### LN-2161: A link's two ends have one name
- Status: decision needed (built as (a), LN-1360)
- Source: links build, 2026-12-30; LN-1360 (b)
- Rules: R89, R96; LN-1360, LN-1263; L1361

LN-1360 (b) says the compiler checks that a link's two ends agree in
name, kind, unit, and range. Built: (a) the two ends have one name, so
kind and unit, which the name says, agree with nothing more to check,
and the range is compared by compiling the other program (L1361):

```
link demand {
    from: ecus::brake::demand__percent_i_shared,
    to: ecus::engine::demand__percent_i_shared,
    latency: 2__milliseconds_i,
}
```

Options: (a) one name at both ends, as built; (b) each end its own
program's name, agreeing in kind, unit, and range only, so the engine
may call it `brake_demand__percent_i_shared`, which reads better in a
program with several demands but makes a link the one place a value is
renamed; (c) the `link` block names the value once, `value:
demand__percent_i_shared,`, and each end only its program, `from:
ecus::brake,`, which is shorter but hides that each end is a block of
its program. ARINC 653 joins two ports of any names in its connection
table, and checks only their sizes; AUTOSAR maps two data elements of
any names to one signal, checking their types. Lane's names carry the
type and unit (R89, R96), so one name is the cheapest check that the
two sides mean one thing. Recommended: (a).

#### LN-2162: Which frame of which bus carries a link
- Status: decision needed (not built: `frame` is refused, naming this entry)
- Source: links build, 2026-12-30; LN-1360 (b) ("the medium: frame, latency, loss")
- Rules: R34; LN-1360, LN-035

The decided form names the medium in the link: frame, latency, and
loss. Latency is built (LN-2170). A frame needs buses, which come with
registers and are not designed (LN-035): which bus, which frame
identifier, where in the frame the value sits, and how it is encoded.
Options: (a) refuse `frame` until buses are designed, as built; (b) a
name recorded and shown in a report, `frame: brake_status,`, checked
against nothing; (c) a `frame` block of its own, `frame brake_status {
bus: chassis_can, identifier: 0x123, period: 10__milliseconds_i, }`,
which each link names, with the value's place and encoding from an
`encoding` in the recipes (R80), as AUTOSAR maps signals into a frame's
layout and a DBC file describes a CAN frame. Recommended: (c), when
buses are designed; (a) until then.

#### LN-2163: A value only the world outside reads
- Status: decision needed (built as (a))
- Source: links build, 2026-12-30; LN-1360 ("a way for a program to write a value only the outside reads")
- Rules: R100; LN-1262, LN-035, LN-502; L0857

A connection a step writes and no step reads is L0857, so a program
couldn't declare a value it sends to an ECU not written in Lane, or to
anything else outside. Built: (a) a link whose reading end is the world
outside the project, `to: outside,`:

```
link brake_status {
    from: ecus::brake::demand__percent_i_shared,
    to: outside,
    latency: 2__milliseconds_i,
}
```

Options: (a) `to: outside,` in a link, as built: the medium's fields
(a frame, LN-2162) then describe the bus frame whatever is at its other
end, as an AUTOSAR sender's signal is mapped to a frame whether or not
the receiver is in the system, and as ARINC 653 connects a port to a
pseudo-partition standing for a device; (b) a flag on the connection,
`read_outside: true,` beside `outside: true,`, shorter, but the frame
would then need a place of its own; (c) `outside: true` meaning the
world outside is the other end whichever way steps use it, which needs
no new word but says nothing about the direction. An actuator wired to
a register is a device (LN-561) and needs none of these. Recommended:
(a).

#### LN-2164: A test program that runs two programs together
- Status: decision needed (built as (a))
- Source: links build, 2026-12-30; LN-1360 ("a test program could run both programs together")
- Rules: R43, R110; LN-1265, LN-1363; L1363

Built: (a) a test program's block names one more program, `with:
ecus::brake,`, a program with tasks a link joins to the one it tests,
that checks on its own and whose clock counts the same unit (L1363).
Its scenario then drives both in one logical time, each on a VM of its
own: at each instant both apply what became visible or arrived, what
crossed a link is passed on, both run the jobs released, the tested
program's first, and what they sent is passed on; the other program's
output goes to the same output. The scenario writes none of the values
the other program sends (L1363); without `with`, it plays that program
and writes them, as it writes a value from outside. As built, the
scenario feeds, watches, raises, and makes overrun only the tested
program's parts, so the other program's `outside` inputs keep their
starting values, and one test program runs one other program. Options:
(a) `with`, as built; (b) every program linked to the tested one runs
too, with no key, which can't then test one ECU alone against a
scripted other; (c) a test block naming every program of the system,
`system brake_by_wire_test { programs: ..., }`, which needs a list
(the bakery has none) and a scenario compiled apart from every program.
Open with (a): a scenario that reaches the other program's parts
(`raise(ecus::brake::EDGE__TASK_PART)`?), and more than one `with`.
Simulink tests a top model that references each ECU's model;
AUTOSAR's virtual integration runs several ECUs' software on one host;
SCADE Test drives one node at a time. Recommended: (a).

#### LN-2165: How a link loses values
- Status: decision needed (not built: `loss` is refused, naming this entry)
- Source: links build, 2026-12-30; LN-1360 (b)
- Rules: R100, R110; LN-1360, LN-036

A bus drops and corrupts frames; the decided form names loss as part
of the medium. Options: (a) not built, as now: every value arrives;
(b) `loss: allowed,` says values may be lost, and a test program's
scenario loses the next one, `lose(DEMAND__LINK);`, so a test shows
what the reader does with a value that stopped arriving (LN-2167);
(c) end-to-end protection in the link (a counter and a checksum, as
AUTOSAR E2E profiles add to a signal), with the reader told of each
loss as a fault, `LOST__TASK_FAULT_KIND`, to its health step (LN-508).
ARINC 653's sampling ports report a message's age, not its loss; CAN
retransmits a corrupted frame, so loss is a deadline missed. (b) is
small and makes (c) testable. Recommended: (b), then (c) with LN-036.

#### LN-2166: Two programs' clocks
- Status: decision needed (built as (a))
- Source: links build, 2026-12-30; LN-2164
- Rules: R101, R110; LN-509

Two ECUs have two clocks, which start at different times and drift.
Built: (a) two programs run together share one logical time from 0, so
their clocks must count one unit (L1363), and neither drifts. Options:
(a) as built; (b) each program's clock with an offset at start and a
drift in parts per million, set in the test program, so a test shows a
value arriving early or late against the reader's releases; (c) clocks
of different units converted exactly, as every bakery time is (R25),
which (b) needs anyway. Time-triggered buses (FlexRay, TTEthernet)
synchronise the clocks, and ARINC 653's modules each keep their own.
Recommended: (a) now, (b) and (c) when a test needs them.

#### LN-2167: A linked value that stops arriving
- Status: decision needed (not built)
- Source: links build, 2026-12-30; LN-1360; proposal section 11 (stale data)
- Rules: R100, R101; LN-1360, LN-509

A reader of a value from another ECU should know when it stops
arriving. Today the reading end keeps the last value it got, forever.
Options: (a) the link says how old a value may be, `fresh_within:
30__milliseconds_i,`, and a built-in gives a step whether the value is
fresh, `fresh(demand__percent_i_shared)`, a flag; (b) a built-in gives
its age, `age(demand__percent_i_shared)`, a difference in the clock's
unit (R101), and the step compares it with a constant of its own; (c)
a stale value reads as `null`, the connection carrying a nullable type
(`demand__percent_i_n_shared`), so a step can't use it without saying
what to do when it's missing, which suits Lane's rule for missing values
but needs nullable connections. ARINC 653's `READ_SAMPLING_MESSAGE`
gives a validity flag computed from the port's refresh period, which is
(a); AUTOSAR's receivers get a timeout from the COM stack, and an
initial or last value. Recommended: (a), with (c) worth weighing.

#### LN-2168: `lane debug` shows only the tested program of two
- Status: open
- Source: links build, 2026-12-30; LN-2164
- Rules: LN-1590

A test program run `with` another program runs that program on a VM
of its own between the tested program's turns. `lane debug` stops and
steps only in the tested program and its scenario: a breakpoint in the
other program's steps is never reached, and the variables pane shows
none of its state. Stepping back restores the other program's state
with the tested one's, since it is kept in the same run. Expected: the
debugger shows both programs, and stops in either.

#### LN-2169: `lane timing` says nothing of a link's end-to-end latency
- Status: open
- Source: links build, 2026-12-30; LN-1360
- Rules: LN-510

`lane timing` reports each task's response time against its deadline.
A value that crosses a link is seen by the reader up to the writer's
deadline, plus the link's latency, plus the reader's period after it is
computed. Nothing reports that sum, or checks it against a requirement
on the chain, as AUTOSAR's timing extensions state event chains with
end-to-end constraints. Expected: `lane timing` of a program with links
lists each link's worst age at its reader.

#### LN-2170: A link's latency is written, and is never 0
- Status: decision needed (built as (a))
- Source: links build, 2026-12-30; LN-1360 (b)
- Rules: R25, R34; LN-503; L0863

Built: (a) `latency` is required, a named whole number of a unit of
time, at least 1, converted exactly to the clock of each program the
link joins (L0863). A value arrives that long after the writer's
publication becomes visible at its deadline, or after an item is sent.
Since it is never 0, nothing sent at an instant arrives at that
instant, so the order in which two programs' jobs run at one instant
never changes what either sees. Options: (a) as built; (b) optional,
0 by default, with values that cross at one instant passed on before
the reader's releases; (c) a range, `latency_least` and `latency_most`,
so a test can try both ends, as a bus's jitter needs. A real bus is
never instant. Recommended: (a), with (c) later.

#### LN-2171: A regex test's 60-second bound fails on a loaded machine
- Status: open
- Source: links build, 2026-12-30 (the full suite, with several builds running at once)
- Rules: LN-1837

`regex::library_tests::a_compiled_pathological_pattern_runs_in_linear_time`
checks that a pathological pattern's search ends within 60 seconds of
wall time. In a full `cargo test --release` while other builds ran on
the machine, it ran past 60 seconds and failed; run alone, it passes in
2 seconds. A bound on wall time measures the machine as much as the
search. Options: (a) count the VM's instructions instead, which is
exact and the same on every machine; (b) a bound far above any load,
which then shows only a search that never ends; (c) run it alone, apart
from the parallel tests. Recommended: (a).

#### LN-2172: A failed check in the program run beside is shown in the tested program's files
- Status: open
- Source: links build, 2026-12-30; LN-2164
- Rules: R100; LN-2164

A test program run `with` another program runs that program's steps
on a VM of its own, compiled on its own, so a run-time error in them
(a failed check, L1001 and the like) carries a place in that program's
files. The run reports it as any error of the run, against the files
of the test program and the program it tests, so the line shown is
the right line number of the wrong file. Expected: the error names the
other program's file, as `lane run` of that program would.

## Text type build

Found while building text as its own type, with `.capacity()` and
`.used()` (LN-195, LN-230 to LN-234, LN-006), in stage 0, 2026-11-30.
The choices the decisions left open are recorded here, so the owner can
revisit each.

#### LN-1200: Text compared with a one-character literal stopped when it ran
- Status: fixed (29a675c)
- Source: text type build, 2026-11-30
- Rules: R21; LN-195, LN-233

`w__text == "a"` stopped with L1010 ("cannot compare a array and a
character") on every engine, before and after the text type: a
one-character literal is a character, and text compared only with text.
Padded programs wrote `== "a "` instead. Fixed: a one-character literal
compared with text (`==`, `!=`) is a text of one, as it already is where
text is stored or passed (`typed.rs`, `ir/lower.rs`).

#### LN-1201: A character array becomes text only through a hole
- Status: decided (owner, 2026-11-30): (a) as built (b9c0352)
- Source: text type build, 2026-11-30; proposal 1.9
- Rules: R85; LN-234

LN-234 decided that text is built with holes and has no new operator or
method, so the proposal's `to_text` and `to_characters` were not built.
Options: (a) a character array becomes text through a hole,
`line__text := "{row__character}";`, and storing a character array where
text is held is L0247; text goes into a character array of its length,
and into a `name__character[]` parameter, with no word; (b) also
`to_text(row__character)` and `to_characters(line__text, fill)`, as the
proposal had them. Built: (a).

#### LN-1202: A call's text result has the largest capacity its `return`s give
- Status: decided (owner, 2026-12-02): the capacity of a function's text result is written in its signature, as a collection payload's is (`gives ranges__ip_range_set[1_000]`); returning longer text is an error; not built
- Source: text type build, 2026-11-30
- Rules: R58, R109; LN-195, LN-452

A function whose `return`s give text of different capacities (a
`text[5]` here, a `text[11]` there) gives, on both engines, text of the
largest of them, holding the characters the `return` taken gave:
`either__text(0).capacity()` is 11 whichever branch ran. Natively the
caller keeps room for the largest anyway (LN-452). Options: (a) the
largest (built); (b) the capacity of the text the `return` gave, which
natively needs it passed back beside the length.

#### LN-1203: Text too long for its place is a compile error only as a literal in a declaration
- Status: open
- Source: text type build, 2026-11-30
- Rules: R21; LN-232

LN-232 makes text too long for where it is stored a compile error when
its length is known. Built: a literal in a declaration
(`variable code__text[2] := "abc";`, L0620). A literal assigned
(`my__car.name__text := "a long name";`), a literal argument, and a view
of constant length (`w__text[2] := line__text[first .. first + 4];`) are
known too, and are checked when the program runs (L1011) instead.

#### LN-1204: A position in text that its routine assigns is always checked
- Status: open
- Source: text type build, 2026-11-30
- Rules: R100, R115; LN-195

A text's length changes with each store, so the range checker relates
nothing to the length of a text its routine assigns after declaring it
(`ranges.rs`, `text_changes`): `t[first + i]` keeps its bounds check
even after `restart ... if i >= t.used();`, and a proven build lists it.
A text no statement of the routine assigns (a parameter, an input read
once) keeps the length it started with, and is related as an array is.
Expected: the facts that mention a text's length go stale at a store
into it, as the facts about a whole number do at its assignment.

#### LN-1205: Nullable plain text is compiled natively only as a variable
- Status: open
- Source: text type build, 2026-11-30
- Rules: R82; LN-205

`variable label__text_n[16] := null;` is compiled natively (its length,
its characters, and a presence byte), and so is a nullable named text
anywhere (`x__wire_name_n`). A nullable plain text parameter
(`label__text_n[]`), record field, or function result is L0701 natively
(the VM runs them). No program uses one.

#### LN-1206: Natively, text's length takes 8 bytes whatever its capacity
- Status: open
- Source: text type build, 2026-11-30; proposal 1.13
- Rules: R86; LN-195

The proposal sizes a text's length field by its capacity (8 bits for
`text[80]`, 16 for `text[1000]`). Built: 8 bytes, as every whole number
is held today; the widths follow ranges with R86 (LN-106). A program
can't see the difference, except an interface record's layout, which
isn't designed yet (proposal 1.13).

#### LN-1207: A literal with holes from a `name[]` text parameter has no capacity
- Status: open
- Source: text type build, 2026-11-30
- Rules: R109; LN-234, LN-253

`line__text := "{line__text}{word__text} ";` builds a line when
`word__text` has a capacity known when compiling; when `word__text` is a
parameter written `[]`, the literal's longest length isn't known, so as
a value it is still L0861, and natively it has no room to be built in.
Expected: the literal is built straight into its destination, checked
against the destination's capacity (LN-232).

#### LN-1208: Character arrays of different lengths known when compiling compare when it runs
- Status: open
- Source: text type build, 2026-11-30
- Rules: R17; LN-233

LN-233 says character arrays compare only at equal lengths, which the
compiler checks when both are known. Built: the check when the program
runs (L1011, "cannot compare arrays of different lengths (2 and 3)"),
and natively a comparison certain to stop is a check error (R100, as
before); the checker itself doesn't say so yet.

#### LN-1209: Programs read past their text's characters, relying on padding
- Status: fixed (dca3679)
- Source: text type build, 2026-11-30
- Rules: R21; LN-195

Four Advent of Code days read or wrote past a text's characters in use,
which padded text allowed: 2015 day 10 read digits until a non-digit
(the padding's space ended the loop; an input with no final line break
now stops with L1001), 2015 day 19 and 2016 day 17 built text by writing
past its end, and 2016 day 16 grew its disk the same way. None checked
or ran differently until a run reached them. 2016 day 17 also wrote its
path with no line break after it, so its answers shared a line once the
padding was gone. Fixed: day 10 tests the length first, days 19 and 17
join text with holes, day 17 ends its path's line, and day 16's disk is
a character array (`dragon_data__character`).

#### LN-1210: `--keep-checks` left out the checks that text fits where it is stored
- Status: fixed (86fded4)
- Source: text type build, rebasing onto the IR reader (LN-1129), 2026-11-30
- Rules: R100; LN-195, LN-232, LN-1129

A store into text has a check that the text fits (L1011), which the
lowering leaves out when the stored text's capacity is no larger than
the place's, `name__text[8] := short__text_4` say. `--keep-checks`
promises every check kept, but these were still left out, since they
were decided apart from the ranges' proofs. Fixed: under
`--keep-checks` they are kept too. The IR text also writes text as its
own type and reads it back: `text[8]` is text and `character[8]` a
character array; a constant is `"ab"`, or `"ab"[8]` with room past its
characters, and a character array is `['a','b']`; a declaration whose
size is text's capacity says `as_text`, and a parameter that takes a
single character says `char_as_text L0 text` or `characters`.

## Help audit, 2026-11-30

An agent with no design history learned Lane from `lane --help`, the README, the reference card, STARTER.md, the AoC template and the errors alone, wrote about 35 programs and 60 one-line probes, and checked every `lane explain` entry and every card block. It found the reference card right (every block checks), and praised the unit messages (L0710, L0712, L0713, L0715, L0717), the hints for common habits (`let`, `+=`, `%`, `print`), the module messages and the run-time errors. The problems:

#### LN-1450: `argument(k)` stored in a text constant checks clean and always stops
- Status: fixed (697a889): `argument(k)` stored in text or characters is L0818 when checking, and L0852's help says to pass it straight to a `name__byte[]` parameter or `write_output`
- Source: fresh-eyes help audit (an agent with no design history, learning Lane from `--help`, the README, the reference card, STARTER.md and the errors alone), 2026-11-30
- Rules: L1010, L1011, L0852

`constant ARG__TEXT[64__count_i] := argument(k);` passes `lane check` and stops at run time with L1010; following L0852's help (`ARG__BYTE[64__count_i]`) stops with L1011. A certain failure must be reported when checking (R100), and the help should say that `argument(k)` is bytes of run-time length, passed straight to a `name[]` parameter or `write_output`.

#### LN-1451: L0502's help offers `restart` for an `if` context
- Status: fixed (697a889): L0502 on a context that isn't a loop offers `leave` (or `return`), never `restart`
- Source: help audit, 2026-11-30
- Rules: L0502, L0307

On an `if` context that falls off its end, the help says to end every path with `leave` or `restart`; `restart` gives L0307 and would loop. Offer `leave` (or `return`) only.

#### LN-1452: L0627's help writes a declaration that is L0902 and L0720
- Status: fixed (697a889): L0627's help writes `variable a__count_i_n range ?;`, lower case with a whole number's range, and its, L0628's and L0629's explanations do too
- Source: help audit, 2026-11-30
- Rules: L0627, L0902, L0720

The help and explanation give `variable A__COUNT_I_N;`; it should be `variable a__count_i_n range ?;`.

#### LN-1453: Recipe text-type examples use bare sizes
- Status: fixed (697a889): L0243's help names the text type's size and the array (`type word is text[3__count_i];`, `WORDS__WORD`), and every `text[N]` in help and explanations is named
- Source: help audit, 2026-11-30
- Rules: L0243, L0821, L0801, L0819, L0829, L0311

`type word is text[8];` and `WORDS__word[N]` in L0243's help, `text[2]` in L0821's help and L0801, L0819, L0829's explanations, `text[80]` in L0243's: each is L0311 now; should be `text[8__count_i]` and `WORDS__WORD`.

#### LN-1454: L0311 suggests a fixed-point number in float code
- Status: fixed (697a889): L0311 names a bare number beside a float `_f`, and a bare decimal gets no L0305 beside its L0311
- Source: help audit, 2026-11-30
- Rules: L0311, L0305

In `d__metres_f * 0.5` the help gives `0.5__count_q`, which is L0305; it should be `0.5__count_f`.

#### LN-1455: `xs[-1]`'s help points before the start
- Status: fixed (697a889): `xs[-1]` gets `xs[last]`, and `-k` gets `last - (k - 1)`
- Source: help audit, 2026-11-30
- Rules: L0827

The help gives `xs__count_i[first - 1]`, always out of range and with a bare `1`; someone writing `-1` means the last item, `xs[last]`.

#### LN-1456: L0827's help keeps or adds errors
- Status: fixed (697a889): L0827's help names its bare numbers, takes an index value as the anchor, and L0633 rewrites `g[y][x]` with each position anchored, the inner L0827s not reported again
- Source: help audit, 2026-11-30
- Rules: L0827, L0716, L0826, L0633

`xs[i + 1]` gets `xs[first + i + 1]` (bare `i` and `1` remain); `t[first + a * b + c]` gets two anchors (L0716, L0826); `g[y][x]` gets `g[loop_y.restarts()][...]`, keeping the `[][]` form L0633 refuses.

#### LN-1457: L0716's help mixes `+` and `-`
- Status: fixed (697a889): L0716's help puts an operation in parentheses before `- start__index_i`
- Source: help audit, 2026-11-30
- Rules: L0716, L0301

The help gives `i__count_i + j__index_i - start__index_i`, which is L0301.

#### LN-1458: L0303's explanation example is L0311
- Status: fixed (697a889): L0303's example is `1.5__count_q`
- Source: help audit, 2026-11-30
- Rules: L0303, L0311

`constant GAIN__COUNT_Q delta 1/256 := 1.5;` gets L0311.

#### LN-1459: L0834's explanation calls a bare hex constant valid
- Status: fixed (697a889): a bare hex constant's L0311 shows `0xFF` and names it `0xFF__count_i`; L0834's explanation and help, and L0851's help, say a hex whole number carries its name
- Source: help audit, 2026-11-30
- Rules: L0834, L0311

It calls `constant MASK__COUNT_I := 0xFF;` valid, but it is L0311, whose message shows `255` and suggests `255__count_i` instead of `0xFF__count_i`.

#### LN-1460: The retired `for all` view form is still taught
- Status: fixed (697a889): L0891, L0826, L0852, L0823 and L0927 write views to `last`, never `for all`
- Source: help audit, 2026-11-30
- Rules: L0891, L0826, L0852, L0231

L0891 uses `bits[first + 15 for all]`, which L0231 refuses; L0826 and L0852 still describe the old form as current.

#### LN-1461: L0631's help puts a choice on one line
- Status: fixed (697a889): L0631's and L0836's help, and `lane help`, give a choice one member per line
- Source: help audit, 2026-11-30
- Rules: L0631, L0603

It suggests `choice status_status { SUCCESS__..., FAILED__..., }`, which in a recipe is L0603 three times; show one member per line.

#### LN-1462: L0606 on a constant blames parameters
- Status: fixed (697a889): L0606 on a constant says it is a constant, and to declare a variable
- Source: help audit, 2026-11-30
- Rules: L0606

`K__COUNT_I := 5__count_i;` gets "parameters are read-only copies"; the value is a constant.

#### LN-1463: L0307 says a loop never restarts when a parse error hid its `restart`
- Status: fixed (697a889): L0307 is a follow-on error, left out in a routine with a syntax error
- Source: help audit, 2026-11-30
- Rules: L0307

After a parse error in the body (an `if` without `start`, an unterminated text), L0307 says `loop_each` never restarts though `restart loop_each;` is there; error recovery should suppress it.

#### LN-1464: L0633's help names a grid's dimensions backwards
- Status: fixed (697a889): L0633 reads `grid[H][W]` and `g[y][x]` as C writes them: the last bracket runs along `x`
- Source: help audit, 2026-11-30
- Rules: L0633

For `grid[H][W]` it suggests `grid__flag[x: H__COUNT_I, y: W__COUNT_I]`, putting the height on `x`.

#### LN-1465: L0860 says a name has no unit after an earlier error
- Status: fixed (697a889): L0860 is not reported for a hole whose name or call is unknown
- Source: help audit, 2026-11-30
- Rules: L0860

After an unknown record or an undeclared function, `{x__count_i}` and `{doubled__count_i(...)}` get "its name has no unit" (seen four times); it should be suppressed.

#### LN-1466: An unknown `--main` reports line 0
- Status: fixed (3c57b95): an unknown `--main` names the file without a line 0, and its help lists the procedures the file can start at
- Source: help audit, 2026-11-30
- Rules: L0623

`lane run p22.lane --main nothere` reports `p22.lane:0:0`, shows line 1 labelled 0, and doesn't list the procedures that exist.

#### LN-1467: `lane preheat` fails its own VM test
- Status: fixed (697a889): `lane preheat`'s program names its numbers, a failure says what the VM wrote and reported, and the native line says `lane build` works
- Source: help audit, 2026-11-30
- Rules: none

It always says the virtual machine didn't run a test program correctly, with no detail, though `lane run` works; and it says native compiling is in progress, though `lane build` works.

#### LN-1468: L0834's help doesn't fit type mistakes
- Status: fixed (697a889): L0834's help on `+` of text says text is built with holes, on `-` of characters how to get a digit's value, and on a shift of a number that shifts need bit patterns
- Source: help audit, 2026-11-30
- Rules: L0834, L1010, L1017

On `"a" + "b"`, `"7" - "0"` and `i << 2` it says the program would stop every time; it should say text is built with holes (`"{a}{b}"`), how to get a digit's value, and that shifts need `bits`.

#### LN-1469: L0881's skeleton has no `leave`s
- Status: fixed (697a889): L0881's skeleton ends each arm with `leave`
- Source: help audit, 2026-11-30
- Rules: L0881, L0502

The one-line `on compare` skeleton, copied, is L0502.

#### LN-1470: Help cites rule and finding numbers a newcomer can't look up
- Status: decision needed (owner, 2026-12-02: asked what R and LN numbers are, and whether this ties to a requirements database, LN-1513)
- Source: help audit, 2026-11-30
- Rules: none

About 150 of 296 explanations, and many help lines, cite `LN-...` and `R..` (L1011 cites "design notes 13.10"); `lane explain R22` and `lane explain LN-1144` say "unknown error code". Options: (a) drop them from user-facing text; (b) make `lane explain` show a rule (R..) from the design notes; (c) both: keep R.. with (b), drop LN-....

#### LN-1471: L0631 says a run-time error exits with 1
- Status: fixed (697a889): L0631 says a failed run-time check exits with 70
- Source: help audit, 2026-11-30
- Rules: L0631

`--help`, the reference card and the program say 70.

#### LN-1472: L1010's explanation and the README say there are no static types
- Status: fixed (697a889): L1010's explanation and the README say what is built: types and units from names, recipes, ranges, the bakery, proofs
- Source: help audit, 2026-11-30
- Rules: L1010

"Stage 0 has no static types yet" and "Types, units, .recipe files, the bakery, and proofs are not implemented yet" are stale.

#### LN-1473: L1011's explanation and STARTER.md say text must be the same length
- Status: fixed (697a889): L1011's explanation and STARTER.md say text compares at any length and stops only past its capacity
- Source: help audit, 2026-11-30
- Rules: L1011

Text of different lengths compares (false) and assigns into a larger capacity; STARTER.md repeats the old rule.

#### LN-1474: STARTER.md's "Other traps" is out of date
- Status: fixed (697a889): STARTER.md's other traps: a constant holds a view, `.used()` and `.capacity()`, text compares at any length, a long input is L1011
- Source: help audit, 2026-11-30
- Rules: L0311, L0240, L0241, L0620, L1011

Bare numbers in `variable word__text[16] := ...(LENGTH__COUNT_I - 1)`, `.size()` and `.length` recommended though retired, and an over-long input called L0620 where it is L1011.

#### LN-1475: Two meanings of `last` on text
- Status: fixed (697a889): L0826 says `last` on text is its last character in use, as L0246 does
- Source: help audit, 2026-11-30
- Rules: L0826, L0246

L0826 says `last` on padded text is the last slot; L0246 says it is the last character used.

#### LN-1476: L0106 teaches bare float numbers
- Status: fixed (697a889): L0106 and `lane help` teach named floats (`0.5__count_f`), with `0`, `0.0`, `0.0f` the only bare numbers
- Source: help audit, 2026-11-30
- Rules: L0106, L0311

It presents `0.5f` and `6.022e+23f`; L0311 now refuses every bare float but `0.0f`.

#### LN-1477: Retired words in explanations
- Status: fixed (697a889): L0815 drops `print`, L0504 and L0507 drop "void function", and user-facing text says "file-level" (the IR text keeps its word, LN-1502)
- Source: help audit, 2026-11-30
- Rules: L0815, L0504, L0507

L0815 mentions `print` (there is none, L0862); L0504 and L0507 say "void function"; ten explanations say "module-level" where the card says "file-level".

#### LN-1478: L0710 undercounts the built-in units
- Status: fixed (697a889): L0710's message and explanation list every built-in unit
- Source: help audit, 2026-11-30
- Rules: L0710

It says there are none but `count` and `index`; the card also lists flag, character, text, byte and bits8 to bits64.

#### LN-1479: L0409 offers `_r`, which isn't built, and fires on missing types
- Status: fixed (697a889): L0409 drops `_r` from its help and explanation, and on a missing type says no record, choice, outcome or text type of that name is declared (an import's missing type is L0849)
- Source: help audit, 2026-11-30
- Rules: L0409

It lists `_r` (fraction) as a representation; on a record, outcome or `text_span` whose type is missing it says a number's name ends with its representation.

#### LN-1480: Only some C and Rust operators get a hint
- Status: fixed (697a889): `&&`, `||`, `^`, `~`, `**`, `<>`, `? :` and a `for` over numbers get Lane's word; `&&` and `||` are one error each
- Source: help audit, 2026-11-30
- Rules: L0105, L0116, L0201

`!`, `%`, `+=`, `++`, `let`, `fn`, `while` get exact fixes; `&&`, `||` get "unexpected character"; `struct`, `enum`, `import`, `break`, `continue`, `**`, `?:`, `<>`, `for i in 0 .. 10` get generic syntax errors.

#### LN-1481: `True` is accepted silently
- Status: fixed (65e7cec), as decided (owner, 2026-12-02, (a)): a keyword not in lower case is L1380, a warning whose help gives the lower-case word, as a name's case is (L0901, L0902, L0906): `True` is `true`, warned of; a word that isn't a keyword where it stands is a name, and isn't warned of; `lane explain L1380`, R93, design notes 4.2, the card and `lane help` say so. No program, recipe, spec or bakery in the repo had one (the grammar test lexes each, and fails on any lexer diagnostic). Compared: Ada and Pascal accept `True` silently; C, Rust and Python read it as another word. Stage 1's lexer is LN-2205
- Source: help audit, 2026-11-30
- Rules: K11, L0901, L1380

Keywords ignore case, so `True` is `true` with no warning, while a type's case is warned of (L0901). Options: (a) warn on a keyword not in lower case, as names are warned; (b) leave it.

#### LN-1482: A position prints counted from 0
- Status: fixed (6304d1d): a position in a hole, `{at__index_i}` or a nullable one, is L0867, whose help writes `constant AT__COUNT_I := at__index_i - first;` and prints that count (adding "once it is known present" for a nullable one). L1001's run-time messages name positions from `first` on the VM and natively alike: `first + 4 is past last (first + 2)`, `first - 1 is before first`, `first is outside an empty array`, `a view starts at first + 4, past last (first + 2)`, `the view from first + 1, 3 long, goes past the end of an array of 3` (lengths stay counts), with ` in dimension 2` in an array of more than one, counted from 1 in declaration order (a row index into a grid says dimension 1); native records gained a position placeholder, and `fail_bounds` a record for "before first". The other run-time messages print no positions (`argument(k)`'s is a count, left for LN-1511). No repo program printed a position; eight stage 0 test programs' `show_index` helpers and one set test now print the distance from `first`, with the same output. Compared: Ada prints an index against bounds the array chose (`A'First`); C, Rust and Python print offsets from 0, Fortran and Lua from 1; Lane prints the distance from `first`, which needs no convention. LN-1511 (the hidden base) is not decided here. A view whose first bracket is a row index names no dimension in its messages, on both engines
- Source: help audit, 2026-11-30; owner, AoC 2026 day 3, 2026-12-25 ("array out of bounds shows numbers": L1001 still says `index 4 is outside 0..2`, and in 2-D doesn't say which dimension)
- Rules: R99, L1001; LN-1392, LN-1399

`{AT__INDEX_I_N}` prints `2` and L1001 says "index 5 is outside 0..2", which answers R99's 0-or-1 question. Goes with LN-1392: refuse printing an index (print `at - first`), or print from 1; L1001 should say "first + 5 is past last (first + 2)".

#### LN-1483: Text with no capacity gets three different errors
- Status: fixed (697a889): a text variable with no capacity is one error at its declaration (L0609), with its help
- Source: help audit, 2026-11-30
- Rules: L0412, L0609

`variable t__text := read_file(...)` is accepted; then `for c in t__text` is L0412 with no help, `t.used()` says "has no length" (a retired word), and `t[first]` gets good help. It should be one error at the declaration.

#### LN-1484: Unused imports are errors, other unused code is silent
- Status: decided (owner, 2026-12-02): (a) each is an error, as an unused import is (L0845); not built
- Source: help audit, 2026-11-30
- Rules: L0845, L0508

An unused import is L0845, but an unused parameter, local, constant, for-each item, private function, a dead store (`x := 5; x := a;`) or a self-assignment gets nothing, though L0508's explanation says dead code is an error. Rust, GCC `-Wall`, SPARK and MISRA C rule 2.2 flag these. Options: (a) each is an error, as L0845; (b) a warning; (c) as now.

#### LN-1485: Two wordings of L0311's help
- Status: fixed (697a889): L0311's help has one wording: the named number, then "the number with the unit and letter of where it stands"
- Source: help audit, 2026-11-30
- Rules: L0311

Sometimes "the number with the unit of where it stands", sometimes a generic "`1__count_i` for how many, `1__metres_i` beside metres".

#### LN-1486: L0609 misreads joining text
- Status: fixed (697a889): L0609 on text in arithmetic says text is built with holes, `out__text := "{out__text}x";`
- Source: help audit, 2026-11-30
- Rules: L0609

Titled "Wrong number of indices", it fires on `out__text + "..."` with "is an array; index it"; it should say text is built with holes, `t := "{t}x";`.

#### LN-1487: Certain failures checked clean and stop at run time
- Status: fixed (bd272df): an index always past an array of known length is L0726, a divisor always 0 L0727, and `==` of arrays of different known lengths L0922, when checking; the loop case is LN-1500
- Source: help audit, 2026-11-30
- Rules: R100, L0834

`a[first + 5__count_i]` on a size-3 array, `xs[last + 1__count_i]`, `(i / 0).round_toward_zero()`, `xs == ys` with lengths 3 and 4, and a loop bounded at 20 adding 1 to a value of range 0..10 each check clean and always stop; R100 says a certain failure is reported when checking.

#### LN-1488: No warning for a condition that is always true or false
- Status: fixed (ff37b61, 83aa0fb): a condition always true or always false is L0728, an error naming the constant part and why: `if`/`else if` arms, `return`/`leave`/`restart` guards, a context's start condition, and each operand of `and`/`or`; verdicts from a literal `true`/`false`, both sides the same value (`n == n`), a remainder against its own divisor (day 3's `(loop_walk.restarts() rem COLUMNS__COUNT_I) != COLUMNS__COUNT_I`: "always below `COLUMNS__COUNT_I` ... a remainder is smaller than its divisor"), the ranges, or the relations. The reading is modular, as GNATprove's: a routine's own requires and ranges count, its callers' arguments don't, so a general routine called once with one size stays clean. Comparisons only of named configuration constants, literals and fixed capacities are left alone (DO-178C tells deactivated code, kept on purpose for another configuration, from dead code; GNAT stays quiet on such tests too), and a value from outside has its raw range, so validating input is never flagged. MISRA C rule 14.3 and GCC's `-Wtype-limits` were compared; Lane makes it an error, as decided. Programs changed: one, `common/assembunny.lane` (used by 2016 days 12, 23 and 25), whose operand-limit test after `number_in_word__count_i_n`'s own limit could never pass: dead, not a bug; eight stage 0 test programs whose `if true` and constant guards now test live values; the fuzz oracle turns the check off, as its programs test constants on purpose. No repo program had a real bug; the owner's day 3 copy is the one found. Identical arms and `x * 0`, `x + 0` are LN-1770
- Source: help audit, 2026-11-30; owner, AoC 2026 day 3, 2026-12-25 (day 3's `(loop_walk.restarts() rem COLUMNS__COUNT_I) != COLUMNS__COUNT_I` is always true and checks cleanly; this error would have found the day's bug)
- Rules: R100

`if i > 20` when `i` is 0..9, `if true`, `n == n`, identical `if` and `else` arms, `x * 0`, `x + 0` get nothing (MISRA C 14.3, GCC `-Wtype-limits`). Options: (a) an error, as dead code; (b) a warning; (c) as now.

#### LN-1489: Errors in a recipe come last, after a cascade
- Status: fixed (697a889): a recipe's errors come first, and the program's unknown-type errors wait for it (LN-1504); a type an imported item uses is already L0849 at the `use` line
- Source: help audit, 2026-11-30
- Rules: L0409, L0605, L0807, L0860, L0811

A typo in a recipe gives 10 to 12 misleading errors in the `.lane` file first; leaving `text_span` out of an import reports L0409 inside `common/parsing.liner`. Recipe errors should come first and suppress what depends on them.

#### LN-1490: `//` is read as a comment with no hint
- Status: fixed (697a889): `a // b;` gets L0213's help that `//` starts a comment, and division is `(a / b).round_toward_negative()`
- Source: help audit, 2026-11-30
- Rules: L0213

`i := i // 2;` gets "missing `;`"; say `//` starts a comment and division is `(a / b).round_toward_negative()`.

#### LN-1491: Familiar built-in names get a bare "not declared"
- Status: fixed (697a889): `len`, `abs`, `min`, `max`, `sort`, `sorted`, `None` and others get Lane's word, and `i` for `i__count_i` gets "did you mean"
- Source: help audit, 2026-11-30
- Rules: L0605

`len`, `abs`, `min`, `max`, `sort`, `sorted`, `None` get no suggestion (`.used()`, `absolute_value`, `minimum`, `maximum`, Lane has no sort, `null`); and no near-miss hint (`i` for `i__count_i`).

#### LN-1492: `break;` and `continue;` get a syntax error
- Status: fixed (697a889): `break;` and `continue;` get L0212 with `leave loop_name;` and `restart loop_name;`
- Source: help audit, 2026-11-30
- Rules: L0307

They get "expected `:=` or a function call"; suggest `leave loop_x;` and `restart loop_x;`.

#### LN-1493: `struct`, `enum`, `import`, `class` get L0201
- Status: fixed (697a889): `struct`, `class`, `enum` and `import` get L0212 pointing to `record` and `choice` in a recipe, and to `use local`
- Source: help audit, 2026-11-30
- Rules: L0201

Point to `record` and `choice` in a recipe, and to `use local`.

#### LN-1494: A one-line array literal gives 12 errors
- Status: fixed (697a889): a list on one line is one L0603 whose help shows the form, its numbers named, with no L0311 or L0602 for it
- Source: help audit, 2026-11-30
- Rules: L0311, L0603, L0602

`{5, 3, 9, 1, 4}` gives L0311 and L0603 for each item, then L0602; one error showing the one-per-line form would do, and L0603 has no help.

#### LN-1495: L0723 says a single store grows each time
- Status: fixed (697a889): L0723 says a store outside a loop computes the value from itself by other than `+` or `-`, and one in a loop grows on every pass of it (the certain overflow is LN-1501)
- Source: help audit, 2026-11-30
- Rules: L0723

`variable x range ? := 9e18; x := x * 2;` says the store can grow each time it runs; it runs once, and the problem is a certain overflow.

#### LN-1496: L0909 shows the precondition in the callee's names
- Status: fixed (697a889): L0909 says the precondition in the caller's arguments too: "with this call's arguments it is `(k__count_i rem 2__count_i) == 0`"
- Source: help audit, 2026-11-30
- Rules: L0909

It shows `(n__count_i rem 2__count_i) == 0`, not the caller's `k__count_i`.

#### LN-1497: A map read during its own for-each needs a null guard, unexplained
- Status: fixed (697a889): L0815's help on a map lookup says it may be null even in a `for` over the map, that there is no `for (key, value)`, and how to guard it
- Source: help audit, 2026-11-30
- Rules: L0815

In `for k in map`, `map[k]` is always present but still needs a guard; there is no `for (k, v)` form and the help doesn't say so.

#### LN-1498: `lane explain` of an unknown code gives no help
- Status: fixed (697a889): `lane explain` reads `311` and `L311` as `L0311`, names the nearest codes of an unknown one, and `lane explain --list` lists every code
- Source: help audit, 2026-11-30
- Rules: none

`lane explain 311`, `L311`, `L0113` print only "unknown error code": no list, no `--list`, no nearest code.

#### LN-1499: Follow-on errors after one mistake
- Status: fixed (697a889): an unknown `leave` target doesn't make what follows unreachable, and text left open swallows no second syntax error
- Source: help audit, 2026-11-30
- Rules: L0508, L0102

`leave context_b` with an unknown name also gives L0508 on the next `return`; one unterminated text gives L0102 twice.

#### LN-1500: A store certain to leave its range in a bounded loop is still found only when running
- Status: open
- Source: help fixes, 2026-12-01 (the fifth case of LN-1487)
- Rules: R100, L0724, L1020

A loop bounded at 20 passes that adds 1 to a value of range 0..10 on every pass always stops on its eleventh pass, but the range checker works out only which values a store may take, not that the loop runs at least that many passes, so it is checked when running (L1020). Reporting it needs the least number of passes a loop makes (the counter's start and its bound), as Frama-C's value analysis and SPARK's flow analysis find a loop's least iteration count.

#### LN-1501: A single store that overflows for certain is L0723, not an overflow
- Status: open
- Source: help fixes, 2026-12-01 (LN-1495)
- Rules: R100, L0723, L1009

`variable x range ? := 9e18; x := x * 2;` now says the store computes `x` from itself by other than `+` or `-` (LN-1495), which is true, but the store always overflows (L1009 when running). The range calculation could follow one store outside a loop through any operator, and report a certain overflow when checking.

#### LN-1502: `lane flow` and the IR text still say "module-level"
- Status: open
- Source: help fixes, 2026-12-01 (LN-1477)
- Rules: none

User-facing explanations and messages now say "file-level", as the card does. `lane flow`'s listing and the Lane IR text (`module-level values`, `initialization of module-level values`) keep the old word: the IR text is a format stage 1 must write byte for byte (LN-1129), so changing it is a format change for both stages at once.

#### LN-1503: The explanation test checks whole examples only
- Status: open
- Source: help fixes, 2026-12-01
- Rules: none

`tests_explain.rs` checks every whole example in `lane explain` and `lane help` (a declaration, statement, or recipe line, with its units declared for it), with the prose saying which must fail (`is this error`, `is L0nnn`). Fragments (`0.5f`, `x[i]`, `text[8]` alone) and sketches with bare names or `...` are not checked, so a stale fragment can still be taught; about 110 examples are checked of some 2,150 backticked spans. A fragment could be checked by the lexer alone (a bare number, a retired form), with the prose's "never" and "not" marking those shown as wrong.

#### LN-1504: A recipe's error drops some of the program's errors with it
- Status: open
- Source: help fixes, 2026-12-01 (LN-1489)
- Rules: L0409, L0805, L0807, L0811

Since LN-1489, a recipe's errors come first, and while a recipe has an error the program's unknown-type, unknown-record and unknown-field errors (L0409, L0805, L0807, L0811) are left out, since a type the recipe failed to declare causes them. One that a recipe error doesn't cause (a program naming a type no recipe declares) is then reported only after the recipe is fixed. Telling the two apart needs the recipe's declarations that failed: the names of the records and choices it couldn't declare.

#### LN-1505: The fuzzer can't repair every certain failure it generates
- Status: open
- Source: help fixes, 2026-12-01 (LN-1487)
- Rules: R100, L0726, L0727

The random-program generator writes divisors and indices the range checker now proves always 0 or always past their array (L0727, L0726). The repair replaces a divisor with one clamped to 1, as it clamps a store, but only where the expression renders as the source writes it; about 15 of 200 seeds keep one and are counted as "certain failures left in", not compared on the engines. The generator could avoid them, as it avoids stores always outside their range (`gen.rs`, L0724), or the repair could find the expression by its span.

#### LN-1510: Which array a position belongs to
- Status: decision needed
- Source: owner, 2026-12-02 (AoC 2026 day 2: `variable previous__index_i range first .. last := first;`, "how do we know which array first and last belong to?"); LN-1392
- Rules: R99, R101; LN-1013, LN-1392

A position is an `index`, and the checker can't tell one array's
positions from another's, so a position found in a view checks when it
indexes the whole line, and `range first .. last` in a declaration
names no array. Options: (a) a position's name says its array:
`at__line_index_i`, where `line` is the array's description; (b) the
range says it: `range line__text.first .. line__text.last`; (c) as
now. Ada ties an array to an index subtype; SPARK proves indices in
range; Rust and C don't track it.

#### LN-1511: The hidden base of a position
- Status: decision needed
- Source: owner, 2026-12-02 (AoC 2026 day 2: "internal representation needs to be 1-indexed instead of zero for matching with for-each"; LN-1482: 1 fits Lane's other choices)
- Rules: R99; LN-1482

With LN-1482 and LN-1399 no program sees the base. What "matching with
for-each" needs is to be asked: a for-each's `.restarts()` counts from
0; a position counts from `first`.

#### LN-1512: Unique priorities for every task
- Status: fixed (5b74bb7): as decided (owner, 2026-12-02), (b): two tasks, interrupts, or a task and the health step of one program with one deadline are L1270 unless the bakery orders them with `above: other_task,` in the first one's block (the form is LN-2160); an `above` that orders nothing is L1271; the idle speed example orders its two ties
- Source: owner, 2026-12-02, on LN-1362
- Rules: R100; LN-506, LN-1362

Priorities are computed from deadlines, the shorter first, ties in
bakery order (LN-506), so two tasks with one deadline get an order the
bakery's line order picks silently. Options: (a) as now; (b) two tasks
with one deadline are an error unless the bakery orders them
explicitly; (c) every priority written in the bakery and unique.
ARINC 653 schedules partitions by a fixed table; OSEK allows shared
priorities (FIFO among them); rate-monotonic analysis assumes unique.

#### LN-1513: Requirements and findings as linked records
- Status: decision needed (owner, 2026-12-02: can (a), (b) and (c) all be had together?)
- Source: owner, 2026-12-02 (would a vector database help? how could requirements be more relational?)
- Rules: none

The rules (R..) and findings (LN-...) are Markdown, linked by text.
Options: (a) structured records in git (one file per item, as
Doorstop, StrictDoc or sphinx-needs keep them) with typed links (a
finding changes a rule; a rule is checked by an error code and a
test), a generated Markdown view and a trace report; (b) a SQLite
index built from the Markdown on each commit, queried by tools; (c)
embeddings for search, to find duplicates (LN-1319 duplicated LN-470);
(a) and (c) together are possible.

#### LN-1536: A fixed-point step written as a fraction, and steps of thirds
- Status: decision needed (owner, 2026-12-02: the step written as a fraction; are fractions already a type of their own, apart from fixed point? See bounded fractions `_r`, LN-066)
- Source: owner, 2026-12-02
- Rules: R61; L0303, L0304

Today a delta is written `0.01` or `1/256`, and must be 1/N with N's only
prime factors 2 and 5 (L0304), so every value has an exact decimal.
Decided in part: the delta is written only as a fraction. Open: (a) any
N, so `delta 1/3` holds thirds exactly, and a value is printed as a
fraction or rounded (a third has no exact decimal); (b) N of 2s and 5s
only, as now. Ada's `small` may be any real; C and Rust's fixed-point
libraries are binary only.

#### LN-1537: The cursor is one place off on lines with errors
- Status: fixed (owner, 2026-12-02: drop the smaller font, dim instead): the unit part is dimmed with a decoration's opacity (`lane.units.dim`, `lane.units.opacity`, 0.6), which leaves every character's width alone; extension 0.1.1
- Source: owner, 2026-12-02, after installing the VS Code extension 0.1.0; seen again on day 3 (2026-12-25), with the dimming: LN-1663
- Rules: LN-1535, LN-1562

The compiler's columns are right (1-based, end exclusive, checked with
tabs, CRLF and holes), and the extension converts them right. The likely
cause is the smaller font for unit parts (LN-1535): VS Code has no font
size for a decoration, so the extension sets one through CSS after
`textDecoration: none;`, which VS Code doesn't know changes a
character's width, so it places the cursor as if every character were
full width. To confirm: set `lane.units.smaller` to false. Options if
so: (a) dim the unit part (opacity) instead of shrinking it, which
doesn't move the cursor; (b) keep the smaller font, off by default;
(c) a font whose small characters keep the full width (letter spacing
to match), fragile across fonts.

#### LN-1538: A misspelled loop method said the loop wasn't declared
- Status: fixed (main, 2026-12-02): `loop_each.repeats()` was two L0605 errors, "`loop_each` is not declared" and "`repeats` is not declared"; it is now one error, L0249, "`loop_each` is a context, whose one method is `.restarts()`", whose help writes `loop_each.restarts()`, read as that so nothing cascades
- Source: owner, AoC 2026, 2026-12-02
- Rules: R39; L0605, L0249

## Advent of Code 2026 feedback

The owner's notes from days 1 and 2; days 3 and 4 start at LN-1643.

#### LN-1514: A map read through a range looks odd
- Status: open
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92

The owner found using a `range` with a map weird (day 1). To be shown with the code.

#### LN-1515: Should a context's end take `;`?
- Status: fixed (d6e582e, fcb4bd6): as decided, (c): a context's end takes a `;`; a missing one is one error, L0219, whose help gives `} end context_x;`; every tracked program, the tests' programs, the generated code (bit encodings, the fuzzer), the docs, the card, the template, the grammar and VS Code's added end migrated by script
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R39

`end loop_walk;` or `end loop_walk`. A `;` there today gives two errors (LN-1534).

#### LN-1516: The collections are clunky for a day 1 task
- Status: open
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92

To be detailed with the owner's code.

#### LN-1517: The reference card has no map for-each
- Status: fixed (eb63d32): the card shows a map's for-each, `contains`, a default stored where a key is missing, and `m[k]` read in the loop, checked by its test; its common mistakes add `??`, `x not null`, `m[first + k]` and L0414
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92

`for k in map` (and reading `map[k]` in it) is not on the card.

#### LN-1518: Editor colours: some underscores coloured, some not; lint in red
- Status: fixed (1cbc61c, fb19c79): one scheme for every name in VS Code and Vim: the description in the colour of what the name is, underscores and all, and the unit part, from `__` to the end, in the unit's colour, its `__`, `_`, letter and `_n` included (they were comment-green and, for `_n`, red); context names one colour; holes coloured as code, so a valid `{grid__character[first + k]}` or `{f__count_i(x)}` is no longer red; checked token by token with VS Code's own engine and Dark+ and Light+ on a sample of every form and on all 225 `.lane`, `.recipe` and `.liner` files in the repository but the deliberately wrong ones (`language/examples/mistakes.lane`, stage 1's lexer tests): no name split wrongly, nothing red, and the same for Vim (before: the unit part of every name split in two colours, and 2,245 red characters in Dark+, 2,165 of them `_n` markers and 80 the braces of valid holes). The extension had no diagnostics; it now runs `lane check` on save, warnings as warnings (yellow), errors as errors. Decisions: LN-1560, LN-1561, LN-1564, LN-1565, LN-1566
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: LN-1144, LN-1380

The VS Code colouring of `__` and unit parts is inconsistent; warnings and lints should not be red.

#### LN-1519: A map index is an error with and without `first`
- Status: fixed (b705004): `m[first + k]` is one error, L0826, whose help writes `m[k]` (the position's L0716 is gone); `m[k]` read where it may be null is L0815, whose help gives the checks that cover a lookup (LN-1520)
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92, L0827

The owner hit an error both ways; to reproduce.

#### LN-1520: A map lookup may be null, and the key check should prove the value
- Status: fixed (f7f31f7): a lookup `m[k]` (key a name, a field, or a literal) is checked as a name is: present after `m.contains(k)`, `m[k] is not null`, `on m[k]`, or a store (now `m := m.add(k, v);`, LN-1524), and inside a `for k in m` that never assigns `m` whole; decision LN-1541
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92, L0815

After checking that a key is present, reading its value still asks for a null check.

#### LN-1521: `??` and `value not null`
- Status: fixed (eef833c): `??` and `?:` are L0825, whose help gives `on`, a guard, and a context that stores a default; `x not null` is one L0814 and read as `x is not null`; `value not null` as an `on` branch is one error saying a branch is labelled by its case; whether to add a default is LN-1542
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: L0815

The owner expected `??` to give a default; `value not null` has no descriptive text.

#### LN-1522: A null check across `if` / `else if` branches
- Status: fixed (f7f31f7): what every path out of a context knows holds after it (each `leave`, and passing it by with no arm taken), and a store of a value that is never null proves its place, so `if x is null { x := 0; leave }` gives a default; decision LN-1540
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: L0815

A null check in an earlier branch isn't counted in a later one; should one check cover a whole context?

#### LN-1523: `leave loop_walk if x is null;` isn't counted as a guard
- Status: fixed (f7f31f7): a guard inside a nested context counts after it when every way out passes it; the one-line guard in the same block already counted
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: L0815

After `leave loop_walk if each__count_i_n is null;` the value is still treated as possibly null.

#### LN-1524: Adding to a map looks the same as updating it
- Status: fixed (6ff2a89, 62438b6): as decided, (b): `m := m.add(key, value);` adds a key (on a statement of its own), `m[key] := value;` updates a key the checker knows present, else L0839 with the `add` in its help; an update of a missing key stops on every engine (L1026); the four programs that added with a store migrated; what `add` does to a present key is LN-1550
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R92

`m[key] := value;` both adds and updates. Options: (a) as now; (b) `m := m.add(key, value);` to add, `m[key] :=` only to update an existing key; (c) a warning.

#### LN-1525: Must the bakery be called `lane.bakery`?
- Status: decided (owner, 2026-12-02): (a) only `lane.bakery`
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R45

Options: (a) only `lane.bakery`, found by walking up; (b) any `*.bakery`, one per folder.

#### LN-1526: Reading a text file one line at a time into a number
- Status: fixed (064ba62): `line_numbers__line_number_list_n(text)` gives the number on each line (up to 10000), `line_number__count_i_n(line)` one line's, in common::parsing with checks in `parsing_check.lane`, shown in STARTER.md
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R85

A day needed each line read as a multi-digit number; there is no short form.

#### LN-1527: A repeated context name isn't reported
- Status: fixed (d7adb84): two contexts of one name in a routine are L0414; the 161 such contexts in 34 tracked Lane files, and 44 in the tests' programs, were renamed `_2`, `_3` (LN-1544)
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R39, L0402

Two contexts named alike in one procedure get no error.

#### LN-1528: `'a'` for a character, or `"` for everything
- Status: decision needed
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R85

As built, a character is written in double quotes, a one-character text stored in a character (`c__character := "a";`), and `'` is not a Lane character (L0101). Options: (a) as built, `"` for everything; (b) add `'a'` for a single character, as C, Rust and Ada write one, so `'ab'` is an error and `"a"` stays text. (Corrected 2026-12-02: an earlier report to the owner said `'a'` was built.)

#### LN-1529: The editor could add a context's end
- Status: fixed (fb19c79): typing the `{` that opens a `start context_x` or `start loop_x` (on its line or a long condition's last) adds ` end loop_x` after the closing brace, so Enter leaves `} end loop_x` under the `start`; never when the end is already there, never on undo or redo; setting `lane.contexts.addEnd`. Decision: LN-1563
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: none

When `{` opens a context, VS Code could add its `end`.

#### LN-1530: Storing a nullable value into a nullable asks for a null check
- Status: fixed (f7f31f7): a nullable stored in a nullable variable, field, element, parameter or result needs no check (tested); the store that did ask, `m[k] := m[j];`, now says a map holds no null; a nullable converted to another scale still asks, and is LN-1545
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: L0815

#### LN-1531: Printing null in a text hole
- Status: fixed (456fdde): a nullable number or character in a plain hole shows `null` when it is null, on both engines; decision LN-1543
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R85, L0815

For quick debugging, `"{x__count_i_n}"` should print `null` without a check.

#### LN-1532: A range bound can't be a text's capacity or a declared constant
- Status: fixed (cdf0863, 2d67349): a range bound, an array size, and a collection's or text's capacity may be an array's or text's `.capacity()`, a constant text's `.used()`, and a constant set from them; the "declared constant variable" was `constant SIZE__COUNT_I := TEXT.capacity();`; one worked out while running is L0722 for a bound and L0615 for a size, each saying it is worked out while the program runs, with a declared maximum as the fix
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R22

`range first .. WAYPOINT__TEXT.capacity()` and `.used()` are refused, and so is a declared constant variable.

#### LN-1533: L0918 after a missing nested context end
- Status: fixed (52e967b): the error names the context to close (`expected `end context_big``), and L0918 waits for a file that parses
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: L0918

A missing nested `end` makes the outer for-each look as if it never restarts.

#### LN-1534: A `;` after a context's end gives two errors
- Status: fixed (52e967b), then reversed by LN-1515 (d6e582e): a context's end now takes a `;`, and a missing one is one error, L0219
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: R39

#### LN-1535: A value's unit in a smaller font
- Status: fixed (fb19c79): VS Code shows every name's and named number's unit part, from `__` to its end, at 85% through a decoration; settings `lane.units.smaller` (on) and `lane.units.size`; refreshed 100 ms after an edit, the whole file at once up to a million characters, beyond that only around the screen. Vim and Notepad++ can't change a font's size within a line. Decision: LN-1562
- Source: owner, AoC 2026 days 1 and 2, 2026-12-02
- Rules: none

The owner suggests the part after `__` in a smaller font, for readability (VS Code decorations can do it).

#### LN-1540: Null checks follow every path, and a store of a present value counts
- Status: decided (owner, 2026-12-25): (a) as built, flow narrowing as Kotlin and TypeScript do
- Source: AoC 2026 feedback (LN-1522, LN-1523), 2026-12-02
- Rules: R82, L0815

The fixes of LN-1522 and LN-1523 go further than the old rule, which
counted only `on`, a context's condition, a one-line guard in the same
block, and a context that acts as a guard. Built: the checker records
what is known at each `leave` of a context and where it is passed by
with no arm taken (an `if` with no `else`, a for-each whose items run
out), and the lines after it know what all of those know. A store of a
value that is never null (`x := 0;`, a declaration with such a value)
makes the place present until it is assigned again. So a default is
written as a context:
`start context_d if x is null { x := 0; leave context_d; } end context_d;`,
after which `x` is present. Other languages:
- Kotlin: smart casts narrow a local `var` after `if (x == null) x = 0`
  and after `x = 5`, and join at the end of `if`/`when`; a property
  that may change is never narrowed.
- TypeScript: control flow analysis narrows by every assignment and
  joins the branches, as built here.
- C#: nullable flow analysis does the same, but only warns.
- Swift and Rust: no narrowing; the value is bound to a new name that is
  never null (`if let x = x`, `guard let`, `if let Some(x) = x`, `match`).
- Ada: no null for numbers at all; SPARK proves an access value non-null
  where it is read.
Options: (a) as built; (b) the old rule only, so each use is near its
test (a reader never follows a join); (c) bind a new name, as Swift and
Rust do (`on x as present__count_i { ... }`), and drop narrowing; (d)
as built, with narrowing by a store left out (a reviewer can then find
every check by its `is null`).

#### LN-1541: A map's lookup is checked as a name is
- Status: decided (owner, 2026-12-25): (a) as built
- Source: AoC 2026 feedback (LN-1520), 2026-12-02
- Rules: R82, R92, L0815

A map's item is never removed by a store, and Lane has no way to take a
key out except assigning the whole map (LN-1547), so these proofs are
sound. Other languages: Kotlin's `map[k]` stays nullable even after
`containsKey(k)` (it uses `getValue` or `?.`); Java's `get` likewise;
Swift's subscript gives an Optional; Rust's `m[&k]` panics on a missing
key and `get` gives an `Option`; Python's `m[k]` raises; Go gives the
zero value and a second `ok` result; Rust, Python and Go walk a map as
key and value together (`for (k, v) in &m`), so no lookup is needed.
Options: (a) as built; (b) a `for (key, value) in m` form, the value
present, and lookups always nullable (as Kotlin); (c) both; (d) a lookup
that stops the program on a missing key (`m[k]`, as Rust), with `get`
for the nullable form.

#### LN-1542: Is there a default for null?
- Status: decision needed (owner, 2026-12-25: not sure; R91 decided no null default earlier)
- Source: AoC 2026 feedback (LN-1521), 2026-12-02
- Rules: R91, L0825

The owner expected `x ?? 0`. R91 removed `otherwise` after 2015's days
turned malformed input into plausible zeros (LN-031). Built: L0825 for
`??` and `?:`, its help giving `on`, a guard, and the context that
stores a default where the value is null (LN-1540). Other languages:
C#, JavaScript and Swift `x ?? 0`; Kotlin `x ?: 0`; Rust
`x.unwrap_or(0)`; Python `x if x is not None else 0`; Ada and SPARK have
none. Options: (a) none, as built; (b) `x ?? 0`; (c) a method,
`x.or(0)`, which reads as a call and is easy to search for; (d) (b) or
(c) only where the default is a constant, with `lane check` listing
every use for review.

#### LN-1543: A plain hole shows `null`
- Status: decided (owner, 2026-12-25): (a) as built, a plain hole shows `null`
- Source: AoC 2026 feedback (LN-1531), 2026-12-02
- Rules: R82, R85, L0860

For a quick look while debugging, `"{x__count_i_n}"` needs no check now.
A nullable value with a format, a float (which always names a format),
text, a choice, a flag or a record is still checked first (L0815). The
risk: a program's real output can now say `null` where a check was
forgotten. Other languages: Kotlin and Java print `null`; C# prints
nothing; Python prints `None`; Rust has no plain form for an `Option`
(`{:?}` prints `None` or `Some(3)`). Options: (a) as built; (b) a check
always, as before; (c) as built, with a warning in a build marked for
release; (d) a debug form only, `{x__count_i_n:debug}`.

#### LN-1544: The contexts renamed for L0414 want names of their own
- Status: open
- Source: LN-1527's fix, 2026-12-02
- Rules: R39, L0414

Giving each context in a routine its own name (L0414) renamed 161
contexts in 34 tracked Lane files (the coreutils most, the 2016 days,
the showcase's state machine, and stage 1's `tokens.lane`) and 44 in the
tests' programs, each later one of a name `context_x_2`, `context_x_3`,
by script and with no change to what runs. Each could be named after what it does instead
(`context_check_width`), a rewrite for a small model.

#### LN-1545: A nullable value isn't converted into a nullable of another scale
- Status: open
- Source: LN-1530's investigation, 2026-12-02
- Rules: R25, L0713

`distance__metres_i_n := length__feet_i_n;` is L0713 ("a value that may
be null is never converted"), whose help asks for a check first, so a
nullable stored into a nullable of another scale still asks for one.
Worse, the check doesn't help: inside `on length__feet_i_n { ... not
null { ... } }` the store is refused the same way, since the units
checker reads nullness from the names. The conversion could pass null
through, as a range check does (the engines' `Convert` would need to),
or the units checker could read the null checker's proofs.

#### LN-1546: Two messages show a literal receiver as `x`, and say "a array"
- Status: open
- Source: LN-1530's investigation, 2026-12-02
- Rules: L0822, L0824

`"3".parse_integer()` is L0824 "`parse_integer` works on text, and `x`
is a plain value": a one-character literal is a character, and the
message shows `x` for it. `"ab".first()` says "`x` is a array of plain
values" (L0822): the literal, and "an array".

#### LN-1547: A map has no way to take out a key
- Status: open
- Source: LN-1541, 2026-12-02
- Rules: R92

A queue has `without_first()` and `without_last()`, but a map keeps
every key it was given until it is emptied whole (`m := {};`). A day
that forgets a key copies the map. A `without(k)` method would also end
`m[k]`'s proof, as assigning the whole map does.

#### LN-1548: A range bound can't be an element of a constant array
- Status: open
- Source: LN-1532's fix, 2026-12-02
- Rules: R22, L0722

`range 0 .. LIMITS__COUNT_I[first]`, where `LIMITS__COUNT_I` is a
constant array of literals, is L0722, though its value is known when
compiling. `.capacity()` and a constant text's `.used()` now fold
(LN-1532); an element doesn't yet.

#### LN-1549: A map of records keyed by a whole number asks for a range
- Status: open
- Source: LN-1530's investigation, 2026-12-02
- Rules: R22, L0720

`variable seen__count_i_to_point_map[8__count_i] := {};` is L0720 ("is
a whole number, so it declares a range"), and with `range 0 ..
9__count_i` it checks, though the values are records. Whether the range
bounds the keys, or nothing, isn't said.

#### LN-1550: What `m.add(key, value)` does to a key already there
- Status: fixed (efcb941): `m := m.add(k, v);` of a key the checker knows is present is L0878 (help: update it with `m[k] := v;`), and a run that adds a key already there stops with L1027 on both engines; programs that meant add-or-update ask first (decided by the owner, 2026-12-25: (b))
- Source: LN-1524's build, 2026-12-02
- Rules: R92, L0839

LN-1524 split adding a key (`m := m.add(k, v);`) from updating one
(`m[k] := v;`), but didn't say what `add` does when the key is there.
Built: it replaces the value, so every program migrated from a store
runs as before. Other languages: Python's `d[k] = v` and Java's `put`
replace; Rust's `insert` replaces and gives back the old value; C++'s
`insert` keeps the old one and `insert_or_assign` replaces; Ada's
`Insert` raises `Constraint_Error` on a present key and `Include`
replaces. Options: (a) replace, as built; (b) an error when the checker
can't show the key missing, and a stop at run time (as Ada's `Insert`),
so `add` only adds; (c) keep the old value (as C++'s `insert`).
Built (b): the checker refuses an add where the key is known present
(after `m.contains(k)`, `m[k] is not null`, or an earlier add); where it
can't tell, the add is guarded by a check that stops (L1027,
`check::guard_map_updates`). Programs migrated: 2015 day 7 adds each
wire once and rewires `b` with an update; `native/differential.rs` and
two tests in `main.rs` update instead of re-adding; the priority-queue
test updates only a key it finds present.

#### LN-1747: 2015 day 7 stops on an input that names a wire twice
- Status: decided (owner, 2026-12-29): (a), as built; the language rule is LN-1550's, and the owner cares about the language, not how a sample program reports a malformed puzzle input
- Source: migrating programs for LN-1550, 2026-12-25
- Rules: R92; LN-1550

`projects/advent-of-code/2015/day07.lane` adds each instruction line's
wire to its circuit map with `add`. Built: an input that drives one wire
twice now stops with L1027 (before LN-1550 the later line replaced the
earlier silently). Options: (a) as built, a malformed input stops at the
add, which names the program's line; (b) the program asks first and
reports the duplicated wire itself (`wire b is driven twice`), a clearer
message for a puzzle input but more code; (c) keep the later line, as
before, by asking first and updating. Recommended: (a); a puzzle input
never drives a wire twice.

#### LN-1560: A name's unit part is one colour, its separators too
- Status: decided (owner, 2026-12-02): (a) as built
- Source: building LN-1518, 2026-12-02
- Rules: LN-005, LN-1518

The grammars coloured `__` and the `_` before a letter as comments, on
purpose, so they were dim in every theme; to the owner they read as
underscores coloured at random, since a description's underscores
(`max_seen`) and a unit's (`metres_per_second`) were not. Built: the
whole unit part takes the unit's colour, so `max_seen__count_i` is two
colours, `max_seen` and `__count_i`. Options:
(a) one colour from `__` to the end, as built;
(b) the unit part in the unit colour but its `__` and `_` dim again,
which brings back the split the owner disliked;
(c) as (a), with the letter (`i`, `q`, `f`) in a second colour, to tell
a whole number from a fixed-point one at a glance.
Each piece keeps its own scope (`entity.name.type.unit.separator`,
`.representation`, `.nullable`), so a user can still set one apart.

#### LN-1561: A nullable `_n` is no longer set apart
- Status: fixed (owner chose (b), 2026-12-02): the nullable `n` has a scope of its own, `storage.modifier.nullable.lane` (blue in Dark+ and Light+, never red), and Vim links `laneNullable` to `StorageClass`
- Source: building LN-1518, 2026-12-02
- Rules: LN-005, LN-1518

The `n` of `_n` had the scope `invalid.deprecated`, which Dark+ and Light+
show red: over 2,000 red letters in the repository's valid programs, the
"lint in red" the owner saw. Built: it is part of the unit part, one
colour with it. Options:
(a) as built, the same colour as the unit;
(b) its own colour that no theme gives errors, such as the keyword
colour (`storage.modifier`), so `best__count_i_n` still shows it may be
null;
(c) as (a), bold or underlined, which a grammar can't ask for (a theme
or the user's settings can, `editor.tokenColorCustomizations`).

#### LN-1562: The smaller unit part starts at `__`, on by default
- Status: decided (owner, 2026-12-02): the smaller font is dropped for dimming (LN-1537)
- Source: building LN-1535, 2026-12-02
- Rules: LN-1535

The owner asked for the part after `__` in a smaller font. Built: the
`__` is smaller too, so the small part is exactly the part coloured as
the unit (LN-1560): `distance` then a small `__metres_i`. Options:
(a) as built;
(b) only after `__`, the `__` at full size between the two;
(c) off by default, turned on in the settings.
Cursor movement and selection still work by character; the line keeps
its height.

#### LN-1563: How a context's end is added
- Status: decision needed (owner, 2026-12-02: asked what the options mean)
- Source: building LN-1529, 2026-12-02
- Rules: R39, LN-1515, LN-1529

Built: typing `{` at the end of `start loop_walk for c__character in
t__text` gives `{|} end loop_walk` (VS Code closes the brace, the
extension adds the rest), and Enter then gives

```
start loop_walk for c__character in t__text {
    |
} end loop_walk
```

It is its own undo step, so one Ctrl+Z takes it away. It follows the
card's form, no `;` (LN-1515 asks whether one belongs there). Options:
(a) as built;
(b) the whole block at once, the body line and the end line, the cursor
in the body;
(c) only when Enter is pressed after the `{`, so a one-line context
(`start context_x { leave context_x; } end context_x`) is never touched;
(d) a completion or a snippet the user picks (`start loop` + Tab), with
nothing automatic.

#### LN-1564: `lane check` runs on open and save, by default
- Status: decision needed (owner, 2026-12-02: (c), checking as you type, would be incredible, (a) acceptable; asked for the consequences of each)
- Source: building LN-1518, 2026-12-02
- Rules: LN-1518

The extension reported nothing before, so the red the owner saw was the
grammar's (LN-1561). Built: `lane check --format json` runs on a `.lane`
file when it is opened or saved; `error` is an Error, `warning` a Warning
(yellow), anything else Information; the help is in the message. A file
that can't be loaded (no bakery, a missing recipe) shows why on its
first line, as an error. If `lane` can't be run, VS Code says so once and
stops until `lane.path` changes. Options:
(a) as built;
(b) off by default;
(c) as the user types, which needs `lane check` to read the text from
standard input, since it reads only files on disk today.

#### LN-1565: The grammar's error marks stay in the theme's error colour
- Status: decided (owner, 2026-12-02): (a) as built: the grammar's marks for code that is surely wrong stay red, as errors are
- Source: building LN-1518, 2026-12-02
- Rules: LN-316, R105

The grammars still mark what the compiler refuses and a pattern can see:
`x++`, `y += 1`, a lone `=`, `!` or `%`, `12ab`, `12_`, `"\q"`, a lone
brace in a string. No valid program in the repository shows one now.
Options:
(a) keep them, as built: they are errors, not lint, and show before a
save;
(b) drop them, and leave every error to `lane check` (LN-1564), so red
only ever comes from the compiler;
(c) give them a scope themes don't colour red (`markup.underline`).

#### LN-1566: `.recipe` and `.liner` files open as Lane
- Status: decided (owner, 2026-12-02): (a) as built
- Source: building LN-1518, 2026-12-02
- Rules: K11

One grammar serves `.lane`, `.recipe` and `.liner` (the README says
so), but only `.lane` was Lane: a recipe opened as plain text, and in
Vim as a Conary recipe (Python). Built: all three are Lane in each
editor, Vim's guess overridden. `lane.bakery` is not, as its syntax
differs. Options:
(a) as built;
(b) a language of their own for recipes and liners, for a grammar that
knows only their declarations;
(c) leave Vim's `.recipe` alone.

#### LN-1567: `lane check` passes an argument of another kind than its parameter
- Status: fixed (bb9337d): each argument of a call of the program's routines is stored into its parameter as a declaration is: a byte to a character is L0835, a number or a flag to a character and a character to a count are L0834, when checking
- Source: building the editors' colouring sample, 2026-12-02
- Rules: L0713, L1010

`lane check` reports nothing for `is_zero__flag(DASH__BYTE)`, with
`DASH__BYTE` a `byte` constant (`0x2D`) and the parameter
`symbol__character`, nor for `is_zero__flag(5__count_i)`, nor for
`twice__count_i(LETTER__CHARACTER)` into `n__count_i`; `lane run` then
stops inside the function with L1010 ("cannot compare a bit pattern and
a character", "arithmetic needs numbers, found a character and a
character"). Metres into a count parameter is refused (L0713), so the
check compares units of numbers but not a value's kind. Expected: each
call refused when checking. Found while writing
`editors/samples/colours.lane`, which no longer does it.

The owner's notes from days 3 and 4 (2026-12-25), with the owner's
programs in their own folder, outside this repository.

#### LN-1643: `start loop_x while ...` says only "expected `{`"
- Status: fixed (c486cad): `start loop_x while c {` (and `until c`, as `if not (c)`) is L0212, "Lane has no `while`: a loop is a context that restarts", whose help is `start loop_x if c {` with the program's condition and loop name, ending the body with `restart loop_x;`; the context is skipped, so nothing follows from it
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: R7, L0201, L0212; related LN-1480

A bare `while x < 10 { ... }` gets L0212 ("Lane has no `while`") with the
loop's form in its help (LN-1480), but `start loop_x while x__count_i <
10__count_i {` is L0201, "expected `{`, found name `while`", with no
help. Expected: L0212 here too, with the help built from the line:
`start loop_x if x__count_i < 10__count_i {`, ending the body with
`restart loop_x;`.

#### LN-1644: The help for counting with `..` in a for-each is fixed text
- Status: fixed (c486cad): `for i in 3 .. 7` (at the `..`) and `for i in range(a, b)` / `range(n)` are L0201 with the help built from the line: `start loop_k if loop_k.restarts() < 5__count_i {` (the count worked out when both ends are numbers, else `(b - a + 1__count_i)`; Python's `range` excludes its end), the value `3__count_i + loop_k.restarts()`, `constant I__COUNT_I := ...;` first in the body, and that the start line declares no `i__count_i`
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: R7, L0201; related LN-1480

`for i__count_i in 3__count_i .. 7__count_i {` is L0201, "expected `{`,
found `..`", whose help always says `start loop_i if loop_i.restarts() <
10__count_i {`, whatever the program's loop name and bounds, and never
says how to get the value (`3__count_i + loop_k.restarts()`) or that the
item name won't exist. `for i in range(10)` gets only "expected an
expression, found keyword `range`". Expected: the help built from the
line, with the loop's own name, its count (`7 - 3 + 1`) and the value
written from `.restarts()`.

#### LN-1645: `repeat loop_x;` gets no hint that the word is `restart`
- Status: fixed (c486cad): a statement that starts with a word then a context's name, the word another language's jump (`repeat`, `continue`, `next`, `redo`, `again`, `iterate`, `cycle` for `restart`; `break`, `exit`, `last`, `quit` for `leave`), is one L0212, and one within an edit distance of 1 (4 letters or fewer) or 2 of `restart`, `leave` or `return` (a swap of two letters counting one: `restrat`, `retrun`, `leve`) is one L0201 "did you mean"; the help writes the statement with the keyword, its `if` kept (`restart loop_z if c;`)
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: L0201, L0212; related LN-1538

`repeat loop_x;`, `repeat loop_x if c;` and a misspelling such as
`restrat loop_x;` are L0201, "expected `:=` or a function call, found
name `loop_x`", with no help. LN-1538 covered only `loop_x.repeats()`.
Expected: a statement that starts with a word close to `restart`,
`leave` or `return` (`repeat`, `continue`, `break`, `restrat`, `retrun`),
followed by a context's name, says which keyword it means. Compared:
rustc says "did you mean" for a near-miss keyword; GCC suggests a
declared name but not a keyword.

Compared: rustc's typo suggestions use an edit distance of about a third
of the word; Clang's typo correction also counts a swap as one edit.
Lane uses the swap-aware distance with a tighter bound for short words,
and only where a statement can't start (a word then a name), so no valid
program is ever told it is wrong.

#### LN-1646: A `-- decreases` naming a name declared inside its loop is a bare "not declared"
- Status: fixed (c486cad): a loop's `-- decreases` or `-- invariant` that names a value declared inside the loop, or after it starts, is one L0605, "`LEFT__COUNT_I` is declared inside `loop_x`, after its measure: a loop's `-- decreases` names only what is in scope where the loop starts (R77)", whose help writes the value it was declared with into the line when every name in it is in scope (`-- decreases n__count_i - i__count_i;`), and otherwise says to write it from names declared before `start loop_x`; `lane explain L0955` states the rule
- Source: owner, AoC 2026 day 3, 2026-12-25 ("decreases often looks at a not yet declared scoped variable")
- Rules: R77, L0605, L0955; related LN-1102

A loop's proof lines name only what is in scope where its block starts
(design notes 12). `-- decreases LEFT__COUNT_I;` with `LEFT__COUNT_I`
declared in the loop's body is L0605, "`LEFT__COUNT_I` is not declared",
with no help; L0955 and `lane explain L0955` don't state the rule.
Expected: "`LEFT__COUNT_I` is declared inside `loop_x`, after its
measure: a loop's `-- decreases` names only what is in scope where the
loop starts", with the help writing the measure from names declared
before it.

#### LN-1647: A 2-D index with a comma and no names is said to be a view
- Status: fixed (c486cad): a `,` after an index in an unnamed bracket is read as `][`, so `grid[first + i, first + j]` is L0633 alone with the names, `grid__character[y: first + i__count_i, x: first + j__count_i]` (a one-dimensional array gets L0609's count of indices); `grid[y: i, x: j]` is one L0827 quoting the bracket as written, whose help anchors each dimension, `grid__character[y: first + i__count_i, x: first + j__count_i]`
- Source: owner, AoC 2026 day 3, 2026-12-25 ("non-descriptive hints for 2-D array relative indexing, e.g. first/last")
- Rules: R84, R99, L0201, L0633, L0827; related LN-1456, LN-1464

On `grid__character[y: 3, x: 3]`:
- `grid[first + i, first + j]` is L0201, "expected `]` (a view is
  written `[start .. end]`), found `,`", about views, not dimensions.
  Expected: L0633's help, `grid__character[y: first + i__count_i, x:
  first + j__count_i]`.
- `grid[y: i, x: j]` (no anchors) is two L0827s: the first quotes
  `grid__character[i__count_i]`, without `y:`; the second quotes the
  compiler's own rewrite, `grid__character[y: i__count_i, x:
  all][j__count_i]`, and its help, `...[y: i__count_i, x: all][first +
  j__count_i]`, is itself L0633. Expected: one L0827, help
  `grid__character[y: first + i__count_i, x: first + j__count_i]`.
- `grid[i][j]` (L0633) and the wrong order (L0636) are good.

Compared: rustc recovers from `a[i, j]` with one error and a suggestion
of `a[i][j]`; Lane reads the comma as the next bracket so the checker,
which knows the names, writes the one fix. One bracket per dimension
(LN-1656) isn't built here.

#### LN-1648: `x[(first + i) - 1]` is refused, `x[(first + i) + 1]` accepted, and two helps give two anchors
- Status: fixed (c486cad): an index or a view's start is anchored when the left end of its chain of `+` and `-` is an anchor, so `x[(first + i) - 1__count_i]`, `x[(last - i) + 1__count_i]` and, with LN-1655, `x[first + i - 1__count_i]` are positions; L0826 looks at every count after the anchor, and its help and L0827's write the chain with one anchor, moved to the front (`x[i + last - 1]` gives `x[last + i - 1__count_i]`), never a second one
- Source: owner, AoC 2026 day 3, 2026-12-25 ("`first` doesn't work for anchoring if in brackets")
- Rules: R99, R101, L0301, L0826, L0827; related LN-1390

`x[(first + i)]`, `x[(first + i) + 1]` and `x[first + (i - 1)]` check;
`x[(first + i) - 1__count_i]` is L0827, "a position is written from an
anchor", though it is (an index minus a count is an index, R101). Its
help, `x[first + (i - 1)]`, is right, but for `x[(last - i) + 1]` the
help is `x[first + (last - i) + 1]`, which has two anchors and is
L0826, and so is the 2-D one for `x: (last - i) - 1`. `x[first + i -
1]` is two errors (L0827 and L0301) for one mistake. Options: (a) accept
an anchored term in parentheses, plus or minus a count, as R101 already
reads it; (b) refuse it with one error, "`first` stands outside the
parentheses: `x[first + (i - 1)]`", and fix the two helps. Recommended:
(a), since the value is a position either way; with LN-1655 (b) most
of these parentheses would go.

Compared: Ada and C read `(F + I) - 1` as `F + I - 1`, the value being
the same; option (b) would have refused a form that already meant the
position, so (a) was built, with the grouped form left valid.

#### LN-1649: L0912 "never calls itself" when the self-call has an error
- Status: fixed (c486cad): a routine with a call of a name that isn't declared (L0605) gets no L0912, and no file with a parse error does (the self-call may be in the statement lost), as L0918 already waited; L0605's help names the routine: "did you mean `fact__count_i`?"
- Source: owner, AoC 2026 day 4, 2026-12-25 ("recursion warning on not calling self appears even when calling self")
- Rules: R5, L0912, L0605

A call is recorded only once its callee resolves (`check.rs`, the call
graph), so `fact(n - 1)` (the name misspelled) in `fact__count_i` gives
L0912, "`fact__count_i` states how deep it may recurse, but it never
calls itself", listed before the L0605 that causes it; so does a
self-call with a lexical error in an argument (L0111). Unrelated errors
elsewhere in the routine don't. Expected: no L0912 in a routine with an
unresolved call, or L0912 naming the call that may be meant ("`fact` on
line 6 is not declared; did you mean `fact__count_i`?").

Compared: rustc's error type silences what follows from an unresolved
name; GCC and Clang report an undeclared function once and don't warn
about its caller.

#### LN-1650: `loop_` alone is told to start with `loop_`
- Status: fixed (c486cad): a context named `loop_`, `context_`, or `loop` or `context` alone is L0401, "context name `loop_` is only a prefix: the prefix needs a word after it, `loop_scan`" (`context_found` for one that doesn't restart), whose help says to add a word saying what the context does, here and at its `end`
- Source: reproducing the owner's notes (AoC 2026 day 3), 2026-12-25
- Rules: R39, L0401

A context named `loop_` or `context_` is L0401, "context name `loop_`
must start with `context_` or `loop_`", help `loop_loop_`; `loop`
alone gets `loop_loop`. Expected: "the prefix needs a word after it:
`loop_scan`". (The owner's "linting error for loop context name" was
L0307 on a loop not yet finished, LN-1665.)

#### LN-1651: Should a position convert to a count by itself?
- Status: decision needed (the help is fixed, c486cad: L0716's help for a position stored into a count leads with `AT__INDEX_I_N - first`, its count from the start, then `to_count(...)`, then how far it is from another position, `... - other__index_i`; a count stored into a position gives `first + ...`; no made-up `start__index_i`)
- Source: owner, AoC 2026 day 3, 2026-12-25 ("should an index be automatically castable to a count?")
- Rules: R99, R101, L0716; LN-1013, LN-1390, LN-1391

A position (`index`) is a reading and a count a difference, as a
temperature and a temperature change are (LN-1013): `AT__INDEX_I_N -
first` and `to_count(AT__INDEX_I_N)` are counts, and `n__count_i :=
AT__INDEX_I_N;` is L0716. Its help names a made-up `start__index_i`
(`AT__INDEX_I_N - start__index_i is a count`). Options: (a) as decided,
with the help leading with `AT__INDEX_I_N - first`; (b) a position
stored into a count converts to its count from `first`, as `to_count`
does. Compared: C, Rust and Go use one integer type for both; Ada keeps
an array's index subtype apart but converts with a plain type
conversion. Recommended: (a), since (b) would bring back the 0-or-1
question at every such store; the help is to be fixed either way.

#### LN-1652: Copying an array parameter into a local takes three lines, and two helps mislead
- Status: fixed (b66d80b, d70746c): the copy is one line, `variable copy__count_i[same as xs__count_i] range ? := xs__count_i;` (LN-058). A fixed-size local copied from a parameter whose length is known only when running, which stopped then unless the lengths were equal (L1011), is refused when compiling (L0877) unless `-- requires xs.capacity() == N;` states it; text is still copied by what it holds. Filling the rest was weighed and refused: nobody wrote the values past the parameter's. Compared: Ada checks the lengths when running (Constraint_Error), SPARK proves them from the subprogram's own precondition (Lane's choice, as for every check it settles when compiling), Rust makes the conversion fallible (`try_from`). L0615 on a parameter's `.capacity()` says it is known only when running and points at `[same as xs]`, and its general help says "not a parameter's"; L0606's help shows the copy form. One repo program changed: 2016 day 8 states its screen's lengths. A precondition on a later named dimension, which a call couldn't show, is LN-1772
- Source: owner, AoC 2026 day 4, 2026-12-25 ("should it be possible to make a local copy of an array less verbosely?")
- Rules: R22, L0606, L0615, L1011; LN-058

The shortest copy today states a maximum in `-- requires`, declares a
filled local of that size, and stores the parameter into a view of it,
`copy[first .. first + (xs.capacity() - 1)] := xs;`. `variable
copy__count_i[CAP] range ... := xs__count_i;` checks but stops when
running unless the lengths are equal (L1011); `[xs.capacity()]` as a
size is L0615, whose help says an array's `.capacity()` is allowed
(not a parameter's); L0606's "declare a local variable" shows no form.
Text copies in one line (`variable copy__text[80] := line__text;`).
LN-058 (decided, not built) is the language's answer, `variable
copy__count_i[same as xs__count_i] := xs__count_i;`. To do: build
LN-058, make the store into a larger local checked when compiling, and
fix the two helps.

#### LN-1653: A routine has no `end name`
- Status: fixed (18c26bf, a6a53c7): as decided, (b): every function and procedure ends `} end name;`, its own name, read by the one place a routine's body is parsed (programs, modules, the routines a bakery's tasks step; a `.liner` holds no bodies and a recipe no routines); a bare `}` is L0220, at that `}`, whose help gives `} end name;`; another name is L0404 (`end twice` does not match `function twice__count_i`), whose help names the routine the `}` closes; a missing `;` is L0219; each is read as if it were right, so nothing cascades; the VS Code extension writes a routine's end when its `{` is typed, as a context's (`lane.contexts.addEnd`, `routineToClose`), and VS Code and Vim colour the end's name as the routine's; the code the compiler writes (the command-line parser, bit encodings, the debugger's wrapper, the fuzzer) ends its routines so; every tracked program, module, stage 1 source, the tests' programs and the docs' examples migrated by `language/stage0/tools/migrate_syntax.py routine-ends` (the dated records, this register included, keep their code); R39, 7.1, grammar 4.2 (`Routine`), the card, `lane help`, `lane explain` (L0219, L0220, L0404) and STARTER.md rewritten
- Source: owner, AoC 2026 day 3, 2026-12-25 ("functions and procedures don't have an `end`")
- Rules: R39; LN-1515

A context ends `} end context_x;`, a routine with `}` alone; `} end
solve;` is two errors, L0904 ("each declaration goes on its own line")
and L0201. Options: (a) as now, with one error for `end name` on a
routine ("a routine ends with `}`; `end name;` closes a context");
(b) every routine ends `} end solve;`, as a context does, added by the
editor as context ends are (LN-1529), migrated by script. Compared: Ada
ends a subprogram `end Solve;` and checks the name; C, Rust and Go end
with `}`. Recommended: (b), for one rule for every block and a name at
the end of a long routine.

#### LN-1654: Off-by-one mistakes: a view includes both its ends
- Status: decision needed
- Source: owner, AoC 2026 days 3 and 4, 2026-12-25 ("I'm REALLY struggling with off-by-one errors; could point to a language design issue")
- Rules: R84, R99; LN-010

Since LN-010 a view is written `[start .. end]`, both ends included, so
n items from `s` are `[first + s .. first + s + (n - 1)]`. The owner's
day 4 writes `remaining__text[first .. first + matching__text.capacity()]`
three times meaning the first n characters, and gets n + 1, with no
error. Day 3 counts rows and columns from 1 and subtracts 1 by hand
(LN-1661). Options: (a) as now; (b) a view by start and length,
`[first + s for n]`, which LN-010 retired, in place of `..` in views
(ranges of values keep `a .. b`); (c) a view's end excluded,
`[first + s ..< first + s + n]`, both ends written; (d) keep (a), and
warn where a view's end is its start plus a length (`first + x.capacity()`,
`first + n` with `n` a count of items). Compared: Ada and MATLAB include
both ends; Python, Go and Rust (`s..e`) exclude the end, and Rust writes
`s..=e` to include it; Swift has both, `s..<e` and `s...e`; C++'s
`span.subspan(s, n)` takes a start and a length. Recommended: (b), since
the length is what the program has in hand and no `- 1` is written.

#### LN-1655: A chain of `+` and `-` read left to right
- Status: fixed (c486cad): the parser accepts a chain of `+` and `-` alone in any mix, built leaning left (`a - b - c` is `(a - b) - c`); every other mix is still L0301 and `/`, `rem`, `mod`, `-%`, the shifts and comparisons still L0302, each help now writing both groupings from the line (`(a + b) * c` or `a + (b * c)`); R14, 5.3, 10.1, R99, the card, `lane help`, grammar 4.5 (`AddOperator`) and L0301/L0302/L0827's explanations rewritten; messages show a left-nested chain without parentheses
- Source: owner, AoC 2026 day 3, 2026-12-25 ("some orders are not bracket-dependent, e.g. add then subtract"; "maybe subtraction should be chainable left to right?")
- Rules: R14, L0301, L0302; LN-040

R14 lets only a chain of one associative operator go without
parentheses: `a + b - c` is L0301 and `a - b - c` L0302. Every
expression means its exact value (5.3), so `a + b - c` has one value
however it is grouped. Options: (a) as now; (b) a chain of `+` and `-`
alone reads left to right, `a - b - c` as `(a - b) - c`, so `x[first + w
- 1]` needs no parentheses; `*` with `/` and every other mix keeps them.
Compared: C, Rust, Ada and Python give `+` and `-` one precedence, left
to right; Smalltalk reads every binary operator left to right. LN-040
(wontfix) kept R14 for precedence between different levels, which (b)
leaves alone. Recommended: (b).

Built: each change between `+` and `-` in a chain counts one level of
nesting (L0120), since the passes read a run of one operator in a loop
(LN-758) and recurse at a change; 256 changes is far past any
hand-written line. Checked: `a - b - c` is built as the tree `(a - b) -
c` always gave, so the native back end, the VM, the ranges and the
prover needed no change (`a + b - c` with ranges 0 to 9 gives -9 to 18
in `lane ranges`, and both engines agree). Compared: GCC and Clang accept `a + b * c` and
only warn on mixes like `a << b + c` (`-Wparentheses`), rustc parses by
precedence and suggests parentheses only for chained comparisons; Lane
keeps refusing every mix but the one whose reading every language agrees
on, and its help shows both groupings, as GCC's note does, rather than
guessing one.

#### LN-1656: One bracket per dimension
- Status: fixed (83fc67d, 7156536): as decided, (b): each dimension has its own bracket with its name, declared `variable grid__count_i[y: 3__count_i][x: 3__count_i]`, indexed `grid[y: first + i][x: first + j]`, a parameter `grid__count_i[y:][x:]`, a mapping `f(grid[y is row][x is column])` and a renaming view `other[row is x][col is y]` one bracket each; a row is `grid[y: first + i]`, since whole dimensions after the last one written are left out (LN-1950), and a whole one written at the end, `[x: all]`, is L0823 with the short form, keeping R84's and LN-254's one way to write each view; a dimension left out before one written is still L0633, whose help writes it `all` and which is now read as that `all`, so nothing cascades; order is still L0636; the comma form, in a declaration, a parameter or an index, is the new L0221, once per bracket, read as if each `,` were `][`, its help the new form; every message that shows a named index (L0633, L0636, L0827, L0639, the units checker's) writes one bracket per dimension (`dims::one_each`), as does the fuzzer; the parser's three readers (`sizes`, `parameter_names`, `named_bracket`) take the brackets one after another, and the dims pass, the checker and the engines see the same `Named` parts as before; every tracked program, module, test program and doc example migrated by `language/stage0/tools/migrate_syntax.py dimension-brackets` (the dated records keep their code); R56, R84, 10.1, 10.4, grammar (`Sizes`, `SizeBracket`, `ParameterShape`, `Bracket`; `NamedItem` removed), the card (with an L0221 row), `lane help`, `lane explain` (L0221 new; L0633, L0638 and L0823 reworded; every example migrated) and STARTER.md rewritten; the editors colour `:` per bracket as before, so their grammars needed no change
- Source: owner, AoC 2026 day 3, 2026-12-25 ("for 2-D arrays, I'd like multiple square brackets instead of single square brackets and a comma")
- Rules: R84, R99, L0633; LN-074, LN-254

Today: `grid[y: first + i, x: first + j]`, declared `[y: 3, x: 3]`;
`grid[i][j]` is L0633. Options: (a) as now; (b) one bracket per
dimension, names kept, `grid[y: first + i][x: first + j]`, declared
`[y: 3][x: 3]`; (c) one bracket per dimension without names, in the
declared order, `grid[first + i][first + j]`. Compared: C, Java and Rust
write `a[i][j]` (arrays of arrays); Ada, Fortran, MATLAB and NumPy write
one bracket with commas. Recommended: (b), since the names still catch a
swapped order (L0636) and a row stays `grid[y: first + i]`.

#### LN-1657: Should a context's end leave by itself?
- Status: decision needed
- Source: owner, AoC 2026 day 3, 2026-12-25 ("maybe the end of a context should be an implicit leave? Same with restarts at the end of a loop?")
- Rules: R7, R39

R7: every path through a context ends in `leave`, `restart` or
`return`, so `leave context_x;` stands before most ends. Options:
(a) as now; (b) reaching the end of a `context_` leaves it, and a
`loop_` still ends every path in `restart` or `leave`, so a loop's
repeat is always written; (c) reaching the end of a `loop_` restarts it
too. Compared: C, Rust and Ada leave a block at its end and repeat a
loop body at its end. Recommended:
(a) with the editor writing the jump (LN-1658), or (b): the `context_`
prefix already says it doesn't loop, so its trailing `leave` tells the
reader nothing; (c) hides the loop's one important line.

#### LN-1658: The editor could write the `leave` or `restart` with a context's end
- Status: fixed (125af55): typing the `{` that opens a context writes its body line, then `restart loop_x;` (for `start loop_x if ...` and a bare `start loop_x`) or `leave context_x;`, none for a for-each or an `on`, then `} end x;`, the cursor on the body line, one undo step; setting `lane.contexts.addJump` beside `lane.contexts.addEnd`. This is LN-1563's option (b), the whole block at once
- Source: owner, AoC 2026 day 3, 2026-12-25 ("automatically add leave/restart at end of context/loop?")
- Rules: R7, R39; LN-1529, LN-1563, LN-1657

The `{` that opens a context adds ` end loop_x;` (LN-1529). It could
also add the jump the prefix implies on the line above the end:
`restart loop_x;` for a `start loop_x if`, `leave context_x;` for a
`context_`, none for a for-each (it restarts by itself). That also
keeps L0307 (LN-1665) from marking a loop as never restarting while it
is being written.

Built as the whole block at once, the cursor on the body line.
Compared: JetBrains IDEs' "complete current statement" and live
templates write a block's braces and put the cursor inside; GNAT
Studio's Ada aliases write `loop ... end loop;` with a cursor mark;
rust-analyzer's postfix snippets do the same. None writes a jump,
which Lane's prefixes alone make certain.

#### LN-1659: A value chosen by a condition must be a variable
- Status: decision needed (to confirm with the owner: read from "I can cheat and use variables instead of constants" and day 4's three `variable ... := RECURSION__COUNT_I;` set in the branches)
- Source: owner, AoC 2026 days 3 and 4, 2026-12-25
- Rules: R47; LN-041

A constant takes its value where it is declared, so a value set in each
arm of an `if` must be a variable with a dummy first value, which then
can change anywhere. Options: (a) as now; (b) a constant declared
without a value, `constant BEST__COUNT_I;`, set exactly once on every
path before it is read, checked by the compiler; (c) a conditional
expression (LN-041). Compared: Rust allows `let x; if c { x = 1; } else
{ x = 2; }` with definite assignment, and Java `final` the same; Ada
2012 and C have conditional expressions. Recommended: (b), which keeps
one way to choose (the context) and makes the value a constant.

#### LN-1660: Fixing errors shows new ones
- Status: open (the owner: "not a need, just curious")
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: L0201; related LN-1489, LN-1504

A parse error stops the check, so the type, unit, range and flow errors
appear only once the file parses, and some (L0918, L0307) only once
others are gone. Options: (a) as now; (b) after a parse error, the
parser inserts what it expected (a `;`, an `end`), and the checker goes
on, its errors marked "after assuming the missing `;`"; (c) the
checker stops per routine, so other routines are still checked.
Compared: rustc goes on checking after errors, with an error type that
silences their follow-ons; TypeScript checks a file with syntax errors;
Go stops after ten errors.

#### LN-1661: A grid read from a text is indexed by hand
- Status: fixed (8bb13b0): (a), STARTER.md leads a grid day with `common::grid`, `grid_shape_of__grid_shape_n` and `cell_or__character`, and warns that `find("\n")` on a CRLF file counts the `\r`; checked on a CRLF grid, where `find` gives 4 for a width of 3 and the helper 3; (b), a built-in 2-D view of a text, is not built
- Source: owner, AoC 2026 day 3, 2026-12-25 (the corners printed garbled)
- Rules: R84; LN-129

Day 3 takes the width from `input__text.find("\n") + 1`, which, on a
Windows file, counts the `\r`, and works out `row * COLUMNS + column`
with `+ 1` and `- 1` by hand; the right-hand corners read were `\r`,
which sent the printed line back to its start. `common::grid`'s
`grid_shape_of__grid_shape_n` handles a `\r` (its width leaves it out),
but STARTER.md doesn't lead with it, and there is no 2-D view of a
text's lines. Options: (a) STARTER.md leads with `common::grid` for
any grid day; (b) a built-in 2-D view of a text whose lines are equal,
`input__text.as_grid()`, rows without their line ends (LN-129 for the
`\r`); (c) both.

#### LN-1662: A constant read from a file gives six errors
- Status: fixed (c486cad): `constant INPUT__TEXT := read_file("x.txt");` is L0852 alone, whose help is `variable input__text[20_000__count_i] := read_file("x.txt");`; the constant's uses are not reported again
- Source: reproducing the owner's notes (AoC 2026 day 3), 2026-12-25
- Rules: L0852, L0823, L0824, L0609; LN-1483

`constant INPUT__TEXT := read_file("x.txt");` is L0852 and five
follow-ons (L0824, three L0609, L0823); LN-1483 made the `variable`
form one error. Expected: one error, whose help gives the `variable`
form with a capacity.

#### LN-1663: An error is shown at its old column until the file is saved
- Status: wontfix (owner, 2026-12-25): the owner's offset was seen with the smaller font for unit parts, since removed (LN-1537); the stale position on an unsaved edit remains as described, with no report of it
- Source: owner, AoC 2026 day 3, 2026-12-25 ("lines with errors put cursor in wrong spot by one"); LN-1537
- Rules: LN-1537, LN-1564

LN-1537's cause, the smaller font, is gone: the unit part is dimmed,
which keeps every width, and the extension's columns match `lane check`
on the owner's day 4 and on tab-indented CRLF files. But `lane check`
runs on save (LN-1564), so after a character is typed or deleted before
an error, the error and a click on it in Problems sit one place off
until the next save. To ask: whether the cursor is off after clicking in
the text, after a Problems click, or after F8. Options: (a) clear a
file's errors at its first edit after a check; (b) check while typing,
which needs `lane check` to read the buffer from stdin. Compared:
rust-analyzer and TypeScript's server check as one types; `cargo check`
on save has the same stale positions.

#### LN-1664: Keywords show in the theme's red in Dark 2026
- Status: fixed (125af55): as decided, (b): declarations are `storage.modifier.declaration.lane`, contract words and the proof marks `keyword.control.contract.lane`, the anchors `all`, `first`, `last` `constant.language.anchor.lane`; checked with VS Code's own engine and themes (`editors/vscode/test/colours.js`, which LN-1518's check now is) on the repository's 227 Lane files and the owner's 11: 0 red characters of code in Dark 2026, Light 2026, Dark+ and Light+ (98,757 in each of Dark 2026 and Light 2026 before), but Light+'s context names, LN-1680
- Source: owner, AoC 2026 day 3, 2026-12-25 ("`procedure`, `constant`, `first` all still linted in red"); LN-1518
- Rules: LN-1518, LN-1565

VS Code's new default theme, Dark 2026, colours `keyword` and
`storage.type` `#ff7b72`, close to its error colour (`#ffa198`, italic),
and `procedure` and `constant` are `storage.type.declaration.lane`,
`first` `keyword.other.lane`. LN-1518 was checked in Dark+ and Light+
only. C's `int` and TypeScript's `const` are the same red there; Lane
has more such words per line. Options: (a) as now, documented;
(b) declaration words and anchors in a scope that common themes don't
colour red (`keyword.control`, purple in Dark 2026); (c) the extension
sets colours for Lane's scopes in Dark 2026 only (intrusive). Also: the
owner runs extension 0.1.1; the repository is at 0.3.0. Recommended:
(b), and repeat LN-1518's check in Dark 2026 and Light 2026.

Built (b) with these scopes. Compared: TypeScript's grammar has `const`
and `function` as `storage.type`, Python's `def` too, Rust's `fn` and
`let` as `keyword.other` and `struct` as `storage.type`: all red in
Dark 2026, where only their density differs from Lane's. Java and C
put modifiers (`public`, `static`, `const`) in `storage.modifier`, which
Dark 2026 and Light 2026 take from Dark+ and Light+ (blue), as they take
`keyword.control` (purple) and `constant.language` (blue). Declarations
went to `storage.modifier` rather than `keyword.control`, so they keep
Dark+'s and Light+'s blue and stay apart from the control words'
purple; the anchors are positions, so `constant.language`, as `true`.
Scopes now, in Dark 2026 / Light 2026 / Dark+ / Light+: declarations
`#569cd6` / `#0000ff` / `#569cd6` / `#0000ff`; control and contract
words and proof marks `#c586c0` / `#af00db` / `#c586c0` / `#af00db`;
anchors and `true`, `false`, `null` the declarations' blue; context
names `#7ee787` / `#116329` / `#4ec9b0` / `#267f99` (LN-1680); unit parts and
declared types `#4ec9b0` / `#267f99` / `#4ec9b0` / `#267f99`; routines
`#d2a8ff` / `#8250df` / `#dcdcaa` / `#795e26`; constants `#79c0ff` /
`#0550ae` / `#4fc1ff` / `#0070c1`; values `#c9d1d9` / `#1f2328` /
`#9cdcfe` / `#001080`; numbers `#b5cea8` / `#098658` / `#b5cea8` /
`#098658`; operators `#d4d4d4` / `#000000` / `#d4d4d4` / `#000000`;
comments `#8b949e` / `#6e7781` / `#6a9955` / `#008000`; strings
`#a5d6ff` / `#0a3069` / `#ce9178` / `#a31515`; escapes `#d7ba7d` /
`#ee0000` / `#d7ba7d` / `#ee0000` (the light themes' escape red, for
every language); the grammar's error marks the themes' error colours.
Vim needs nothing: its
groups (`StorageClass`, `Statement`, `PreProc`, `Keyword`) are not red
in its default schemes. Third-party themes that colour every
`keyword` and `storage` alike (GitHub Dark, Monokai) still do.

#### LN-1665: L0307 marks a loop as wrongly named while it is being written
- Status: fixed (125af55): as (a), through LN-1658: the `restart` is written with the loop's `{`, so L0307 has nothing to report while the body is written
- Source: owner, AoC 2026 day 3, 2026-12-25 ("linting error for loop context name")
- Rules: R39, L0307; LN-1658

Saving after `start loop_top_right if ... {` and before writing
`restart loop_top_right;` gives L0307, "`loop_top_right` never
restarts, so it is named `context_top_right`", on the name, which stays
until the next save. Options: (a) LN-1658 (the editor writes the
`restart`); (b) L0307 a warning; (c) as now. Recommended: (a).

#### LN-1666: A name's unit part is coloured only once a letter follows `__`
- Status: fixed (125af55): VS Code's grammar and dimming and Vim colour a name's unit part from its `__` (`speed__`, `MAX__`, `total__(`), and a named number being typed (`5__`, `5__count`, `5__count_`) as a named number, the rest left to `lane check`; `5_` alone stays an error mark, as `12_` is (LN-1565)
- Source: owner, AoC 2026 day 3, 2026-12-25 ("change syntax highlighting as soon as `__` is written")
- Rules: LN-1560, LN-1562

The grammar's name patterns and the dimming need a letter after `__`
(`lane.tmLanguage.json`, `lane-text.js`), so `speed__` is plain until
`speed__m`, and a number being typed, `5__`, `5__count`, is
`invalid.illegal.numeric` until its `_i`. To do: the unit text optional
after `__`; a half-typed named number coloured as one, left to `lane
check`. Compared: Rust's grammar colours any number suffix and leaves
a bad one to rustc.

#### LN-1667: Enter doesn't indent a continued line twice
- Status: fixed (125af55): an on-type formatter on Enter (`editor.formatOnType`, turned on for Lane): in an unfinished statement two levels in from its first line, later lines there too; after its `;` back at its first line's level; after its `{` one level in, and a `}` below at the first line's level; list items in braces, comments and proof lines kept; setting `lane.indent.continuation`
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: R117

R117 indents a continued line two levels. `language-configuration.json`
has no `onEnterRules`, so Enter keeps the indent (one more level after
an open bracket). To do: an on-type formatter on Enter that finds the
statement's start and indents two levels while the statement is open.
Compared: VS Code has no continuation indent of its own; C and C++ get
it from clang-format (`ContinuationIndentWidth`), JetBrains IDEs from a
setting.

Built: the on-type formatter. IntelliJ's default for Java, a
continuation indent of 8 with an indent of 4, is the same two levels.

#### LN-1668: Enter inside a comment doesn't continue it
- Status: fixed (125af55): VS Code's own rule for `//` (C++, Rust, Go, TypeScript: `// ` when text follows the cursor), and `/// ` after any `///` line with text, as rust-analyzer does, so an empty `///` line ends the comment
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: none

To do: VS Code's own rule for `//` in C++, Rust, Go and TypeScript (an
`onEnterRule` that writes `// ` when text follows the cursor), and one
for `///`.

Compared: C++, Rust, Go and TypeScript in VS Code continue `//` only
when text follows the cursor (splitting a comment); rust-analyzer
continues `///` on every Enter, and C#'s tools do for `///`. Built the
first for `//`, the second for `///` while the line has text.

#### LN-1669: TODO isn't highlighted in VS Code
- Status: fixed (125af55): a decoration on `TODO`, `FIXME` and `XXX` in comments, bold, in the extension's colour `lane.todoForeground` (a theme or `workbench.colorCustomizations` changes it), with a mark beside the scroll bar; setting `lane.todo.highlight`
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: none

Vim highlights it (`laneTodo`); the VS Code grammar's comments have no
inner scope, and Dark 2026 has no colour for one (a `keyword` scope
would be red, LN-1664). To do: a decoration for `TODO`, `FIXME` and
`XXX` in comments with a colour the extension contributes
(`lane.todoForeground`), which a theme can change.

Compared: JetBrains IDEs mark TODO in comments themselves, Vim through
its `Todo` group, VS Code only through extensions such as Todo Tree,
which use decorations for the same reason: no scope is safe in every
theme. Colours chosen: `#E2C08D` dark, `#8A6100` light.

#### LN-1670: `{` typed before a string's closing quote doesn't close
- Status: fixed (125af55): `"` added to `autoCloseBefore` (with VS Code's default characters)
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: none

VS Code closes a bracket only before a character in `autoCloseBefore`,
whose default lacks `"`, so `{` typed just before a text's closing quote
(the usual place for a hole) gets no `}`. To do: add `"` to
`autoCloseBefore`. Compared: TypeScript's configuration adds a backtick
for `${`.

#### LN-1671: The second level of bracket colours looks red
- Status: fixed (125af55): as (a), `colorizedBracketPairs` is `()` and `[]`
- Source: owner, AoC 2026 day 3, 2026-12-25 ("the purple nested braces look a bit like red")
- Rules: LN-1664

VS Code's default second bracket colour (`#DA70D6`, orchid) sits next to
Dark 2026's keywords. An extension may choose which pairs are coloured
(`colorizedBracketPairs`) but not the colours. Options: (a) colour only
`()` and `[]`, since a context's braces carry its name; (b) as now, with
the owner's colour setting (`editorBracketHighlight.foreground2`)
in the README. Recommended: (a).

Compared: HTML's configuration colours no pairs, C#'s and TypeScript's
add `<>`; Lane's braces are named by the context, so it takes (a).

#### LN-1672: A typed `]` makes a second `]`
- Status: open (to reproduce with the owner)
- Source: owner, AoC 2026 day 4, 2026-12-25
- Rules: none

Nothing in the extension handles `[` or `]`. VS Code types over a
closing bracket only while it tracks it as one it added: Enter inside
the pair, a selection, or moving out of it ends that. To ask: the keys
typed. The `}` the extension writes with a context's end is not
tracked either, so a `}` typed over it doubles too; since LN-1658 the
cursor is on the body line, not before that `}`.

#### LN-1673: No names offered inside a hole
- Status: fixed (125af55): (a) a hole's inside is `meta.embedded.line.lane` and the hole `other` in `tokenTypes`, its braces `punctuation.definition.template-expression` (blue in all four themes, as TypeScript's); (b) inside a hole, a completion provider offers the routine's variables, constants and for-each items declared above the line, its parameters, and the file's constants and functions, nearest first, and leaves a field after `.` to VS Code's word suggestions; (c) remains with design notes 13
- Source: owner, AoC 2026 day 3, 2026-12-25
- Rules: none

A hole's inside is coloured as code but is still a string to VS Code,
which offers no suggestions in strings by default. To do, in steps:
(a) mark a hole's inside as embedded code (`contentName:
meta.embedded.line.lane`), as TypeScript does for `${}`, so VS Code's
word suggestions, bracket closing and matching work there; (b) a
completion provider offering the names declared above the cursor;
(c) a `lane lsp` for completion by scope (design notes 13).

Compared: TypeScript marks `${}`'s inside `meta.embedded.line.ts` and its
braces `punctuation.definition.template-expression`; Python's grammar
scopes an f-string's holes `meta.fstring` and colours their code as
code. Built
both parts of (a) as TypeScript does, and (b) without scopes: names of
blocks already ended are offered too, and `lane check` says if one is
used. Only inside holes, since a provider's suggestions replace VS
Code's word suggestions, which in code also give keywords and fields.

#### LN-1674: Spaces on blank lines
- Status: fixed (125af55): as decided, (a): the extension's defaults for `[lane]` turn on `files.trimTrailingWhitespace` and `files.insertFinalNewline`, and R117 says a line ends at its last visible character, the formatter removing the rest
- Source: owner, AoC 2026 day 3, 2026-12-25 ("what should we do about white space in indented blank lines?")
- Rules: R117

The owner's files have 21 lines of spaces only. R117 doesn't mention
them, `lane check` doesn't, and the extension sets no default.
Options: (a) the extension trims line ends on save for Lane files
(`files.trimTrailingWhitespace`), and R117 says a line ends at its last
visible character, so the formatter removes the rest; (b) also an
error in `lane check`; (c) as now. Compared: gofmt and rustfmt remove
them; GNAT's `-gnatyb` style check and Python's pycodestyle (W293)
flag them. Recommended: (a); a string can't run past a line's end, so
trimming changes no value.

Built as VS Code's own language support sets a language's editing
defaults, through `configurationDefaults`: `[go]` and `[makefile]` get
tabs, `[yaml]` two spaces, `[shellscript]` its line ends; `[lane]` gets
trimmed line ends and a final newline, with four spaces (R117).

#### LN-1680: Light+ shows context names in its dark red
- Status: fixed (5fbc994): a context's name and its prefix are `support.class.component.context.lane` and `support.class.component.context.prefix.lane`, the scope TypeScript React's grammar gives a JSX component's name (`<Walk>`...`</Walk>`, which opens and closes as a context does); Dark 2026 `#7ee787`, Light 2026 `#116329` (green, as before), Dark+ `#4ec9b0`, Light+ `#267f99` (the type colour; Dark+ was `#569cd6`, the declarations' blue, Light+ `#800000`); `editors/vscode/test/colours.js` now has no known exception and fails if a context name is red or in the plain text colour: 0 red characters of code in all four themes on the repository's 231 Lane files, with the themes of VS Code 1.142.0 and 1.151.1 (the same token colours); extension 0.5.1
- Source: building LN-1664, 2026-12-25
- Rules: LN-1012, LN-1518, LN-1664

A context's name is `entity.name.tag.context.lane`, which Light+ shows
`#800000`, the dark red it gives HTML tags: 125,225 characters of the
repository's Lane files (`loop_walk`, `context_kind`), the only red in
code `editors/vscode/test/colours.js` finds in the four default themes
(it reports them as known). Dark 2026 and Light 2026 show tags green,
Dark+ blue. Options: (a) as now; (b) `entity.name.label`, the scope C's
and Rust's grammars give a label, which Dark+ and Light+ show as plain
text (`#c8c8c8`, black), so a context name loses its colour; (c)
`entity.name.section`, orange in Dark 2026 and plain in Dark+.
Compared: Rust's loop labels (`'outer`) and C's `goto` labels are
labels in their grammars and plain in Dark+. Recommended: (a); the
owner uses Dark 2026, and a context name's colour helps more than
Light+'s red hurts.

Built otherwise, as the owner asked whether the red could be avoided.
Every scope the four themes colour was tried (VS Code's own engine on
each scope alone, the themes' `include`s followed). No scope gives
context names a colour of their own in Dark+: Lane already uses every
colour Dark+ has for code but a near-copy of its blue (`#6796e6`, which
only `punctuation.definition.list.begin.markdown` takes) and a dim
grey-violet (`#646695`, `constant.regexp`, `#811f3f`, a crimson, in
Light+). So a context name shares a colour in Dark+ and Light+ whatever
the scope; the choices, Dark 2026 / Light 2026 / Dark+ / Light+:

| Scope | Colours | Shares, in Dark+ and Light+ |
|-------|---------|-----------------------------|
| `entity.name.tag` (before) | `#7ee787` / `#116329` / `#569cd6` / `#800000` | declarations; red in Light+ |
| `support.class.component` (built) | `#7ee787` / `#116329` / `#4ec9b0` / `#267f99` | types and unit parts |
| `entity.name.type`, `entity.name.class`, `entity.name.namespace`, `support.class` | `#4ec9b0` / `#267f99` / `#4ec9b0` / `#267f99` | types and unit parts, in all four |
| `support.function`, `entity.name.operator.custom-literal` | `#dcdcaa` / `#795e26` / `#dcdcaa` / `#795e26` | routines |
| `entity.name.function` | `#d2a8ff` / `#8250df` / `#dcdcaa` / `#795e26` | routines, in all four |
| `variable.other.constant` | `#79c0ff` / `#0550ae` / `#4fc1ff` / `#0070c1` | constants, in all four |
| `markup.inserted` | `#7ee787` / `#116329` / `#b5cea8` / `#098658` | numbers |
| `support.type.property-name.json` | `#7ee787` / `#116329` / `#9cdcfe` / `#0451a5` | values, in Dark+ |
| `punctuation.definition.list.begin.markdown` | `#ffa657` / `#953800` / `#6796e6` / `#0451a5` | nothing, but a Markdown bullet's scope |
| `entity.name.label`, `entity.name.section` | `#c8c8c8` / `#000000` / `#c8c8c8` / `#000000`; `#ffa657` / `#953800` / plain / plain | plain text |
| `entity.other.attribute-name`, `markup.heading`, `entity.name.selector` | red in Light+ (`#e50000`, `#800000`) | |

`support.class.component` keeps the green the owner sees in Dark 2026
and Light 2026, is red in none of the four, and is apart from the
keywords and declarations in all four (Dark+ had context names in the
declarations' blue); in Dark+ and Light+ it shares the type colour, and
a unit part, the type colour's most frequent use, is dimmed by default
(`lane.units.dim`), so `loop_walk` and `__count_i` still differ. A
scope pair (a token in two scopes, the inner one coloured where a theme
has a rule for it, the outer one elsewhere) gives nothing more: Dark
2026 and Light 2026 include every Dark+ and Light+ rule, so a scope
coloured in a 2026 theme alone is one of theirs (`entity.name`, orange),
and no green is among them. Semantic tokens give nothing either: the
four themes colour only `newOperator`, `stringLiteral`, `customLiteral`
and `numberLiteral` (`customLiteral` is `support.function`'s colours),
and Dark+ has semantic colouring off. An
`editor.tokenColorCustomizations` default for `[Light+]` alone was not
needed: for one Lane scope in one theme it would be acceptable in effect,
but VS Code takes the whole setting from a user who sets any of it, so
the rule would vanish without a sign for anyone with customisations of
their own, and every user would see it in their default settings.
Compared: TypeScript's grammar gives a statement label
`entity.name.label.ts` and C++'s a `goto` label `entity.name.label.cpp`,
plain in all four themes; Rust's grammar reads a loop label (`'outer`)
as a lifetime, `entity.name.type.lifetime.rust`, the type colour in all
four, as Lane's context names now are in Dark+ and Light+; C's grammar
gives `goto` labels no scope. Of the other themes VS Code ships,
Monokai (`#66d9ef`, was `#f92672`) and Tomorrow Night Blue (`#ffeead`,
was `#ff9da4`) lose their red too; Dimmed Monokai gains one (`#c7444a`,
was `#6089b4`), and Kimbie Dark goes from `#dc3958` to `#f06431`, an
orange-red. Vim keeps `Label`, the group C's and Rust's Vim syntaxes use
for labels: no Vim group is free (LN-1970).

#### LN-1681: The extension's typing features are tried on a stand-in for VS Code
- Status: open
- Source: building LN-1658 and LN-1667, 2026-12-25
- Rules: none

`editors/vscode/test/extension.test.js` runs `extension.js` against a
stand-in for VS Code's API: it types a context's `{`, presses Enter and
asks for a hole's names, and checks the text and cursor. What VS Code
does around them (its own indentation before the on-type formatter, the
cursor after the formatter's edit, the onEnterRules, the suggestions
widget in a hole) was not tried in a running VS Code. Options: (a) try
them by hand on the next install; (b) tests with `@vscode/test-electron`,
which downloads a VS Code of its own and runs the extension in it, as
the extensions of TypeScript and Rust do; (c) as now. Recommended: (a)
now, (b) when the extension gets a `package.json` build.

#### LN-1690: L0827's explanation taught `.used()` as an anchor
- Status: fixed (c486cad): the bullet is replaced by `last` in text (the last character in use, L0246) and a position held in an `index` value
- Source: building LN-1655, 2026-12-25
- Rules: R99, L0246, L0827; LN-231

`lane explain L0827` listed `name.used()` as a third anchor
(`line__text[line__text.used()]`), which LN-231 retired: that index is
L0246.

#### LN-1691: Examples still group the count after an anchor
- Status: fixed (b69685d): as the owner chose, (b): the examples of `lane explain` (L0232, L0726, L0826, L0827, L0907, L0927, L1001), `lane help` (views), the card, STARTER.md, the template and the design notes write `x[first + s + n - 1__count_i]` where the parentheses only grouped a chain of `+` and `-`, and `last - k + 1__count_i` for `last - (k - 1__count_i)`; the compiler's own helps do too: L0907's and L0827's `last` form (`x[-k]` and `x[x.capacity() - k]`), and the view L0927 and L0928 suggest (`a[first .. first + N - 1__count_i]`), a count with another operator still grouped (`last - (a * b) + 1__count_i`); L0907 also flags `x[first + x.capacity() - k]` written without parentheses, quoting the index as written (it saw only `first + (x.capacity() - k)`); programs, the tests' programs and the fuzzer's are left as they are
- Source: building LN-1655, 2026-12-25
- Rules: R14, R99; LN-1655

Since LN-1655, `x[first + s + n - 1__count_i]` needs no parentheses, but
most examples in the helps, the explanations, STARTER.md and the
programs still write `x[first + s + (n - 1__count_i)]` (both are valid;
only the rule's own text was rewritten, as programs are not migrated).
Options: (a) leave them, as both forms are Lane; (b) rewrite the helps'
and explanations' examples to the shorter form, leaving programs alone;
(c) also migrate the programs by script. Recommended: (b), so the
messages teach what the owner writes.

#### LN-1692: L0716's help for readings names a made-up `start__kelvin_i`
- Status: open
- Source: building LN-1651, 2026-12-25
- Rules: R101, L0716; LN-1651

LN-1651 fixed the help for positions and counts; the help for a reading
stored into a difference (and back) still writes `x - start__kelvin_i`
or `start__kelvin_i + x`, a name the program doesn't have. Expected: a
help from the program's names, or one that says "another reading" in
words.

#### LN-1693: The fuzzer writes programs the checker refuses, past seed 200
- Status: fixed in part (e7e2083): a number written by `write_output` that the checker can work out (a constant, or one made with a capacity) is now a leaf, so it is never constant arithmetic past 64 bits or a division by zero (seed 568 of 600 after LN-028's generator); constant arguments outside a parameter's range remain: after the 2026-12-26 merges (eeb4466) five of 2,000 seeds are still refused, 675 and 1398 (L0625) and 892, 1589 and 1745 (L0724), and every program that runs agrees on every engine. LN-1839 and LN-1888 are duplicates of this entry
- Source: running `LANE_FUZZ_SEEDS=2000 cargo test --release fuzz` for LN-1655, 2026-12-25
- Rules: L0625, L0724; the compiler-core tier of CONTRIBUTING.md

Nine of 2,000 seeds give a program the checker refuses, so
`random_programs_agree_on_every_engine` fails with them: L0625 (seeds
675, 1131, 1398, 1653, 1781: constant arithmetic past 64 bits, such as
`-9223372036854775807 * 4`) and L0724 (seeds 660, 892, 1589, 1745: a
constant quotient always outside a parameter's range, such as `-4` into
`0 .. 100`). Seeds 660 and 675 fail the same way on main (9f32562), so
it is not LN-1655's. The default 200 seeds pass. Expected: the generator
keeps constant arithmetic within 64 bits and an argument within its
parameter's range, as it does for values known only when running.

#### LN-1737: A declaration with `??` in its value is lost, so its name is "not declared"
- Status: fixed (0b320aa): the statement is kept, with the default after `??` as its value, so only L0825 is reported
- Source: checking LN-1542's message, 2026-12-25
- Rules: L0825, L0605

`variable y__count_i range 0 .. 9__count_i := x__count_i_n ?? 0;` gives
L0825, then L0605 "`y__count_i` is not declared" at its next use: the
declaration is dropped with the error. The declaration should be kept
(its value read as the left operand) so only L0825 is reported. Built:
the declaration (or assignment) is kept, with the default as its value
(LN-1744).

#### LN-1744: What a statement with `??` keeps as its value
- Status: decision needed (built as (a))
- Source: building LN-1737, 2026-12-25
- Rules: L0825, L0815; LN-1737

After L0825 (Lane has no `??`), the parser keeps the statement so its
name stays declared. Built: `variable y__count_i range 0 .. 9__count_i
:= x__count_i_n ?? 0;` keeps `0`, the default, as `y`'s value. Options:
(a) the default, as built: it has the destination's type, so nothing
else is reported; (b) the left operand, as LN-1737 suggested: a nullable
`x__count_i_n` stored into a name that isn't nullable adds L0815 beside
L0825, two errors for one mistake; (c) no value at all, as a
declaration with none (R112), which adds L0628 at the next read unless
every path assigns it. Recommended: (a).

#### LN-1770: Identical arms, `x * 0` and `x + 0` aren't reported
- Status: open
- Source: building LN-1488, 2026-12-25
- Rules: R100; LN-1488

LN-1488 built the condition half of its examples (L0728). Its other
examples are still silent: an `if` whose arms are the same statements,
and arithmetic that changes nothing or always gives the same value,
`x * 0`, `x + 0`, `x * 1`. They are dead code of another kind: the test
or the operation can be removed without changing what the program does.
Options: (a) each an error, as L0728, naming what can be removed;
(b) a warning; (c) as now. Compared: MISRA C rule 2.2 forbids operations
whose removal changes nothing, GCC's `-Wduplicated-branches` flags the
arms, clippy's `identity_op` and `erasing_op` flag `x + 0` and `x * 0`.
Recommended: (a), with the operation's constant named, as L0728 names
the condition's.

#### LN-1771: L0728 doesn't use a relation about a nullable value
- Status: open
- Source: building LN-1488, 2026-12-25
- Rules: R100, L0728; LN-1488

`t.find(p)`'s result ends inside `t` only once it is present, and the
condition check doesn't follow which tests showed a value present, so
it leaves out every relation that names a nullable value (else
`t.used() == 0`, tested before `COMMA is null`, was read as always
false). A condition proved only by such a relation after its null test
isn't reported. Expected: facts about a nullable value kept from where
it is known present, as the ranges already narrow its interval.

#### LN-1772: A precondition on a later named dimension couldn't be shown at a call
- Status: fixed (b66d80b): the call's proof reads `grid.y.capacity()` from the argument's sizes, as it already read the first dimension's
- Source: building LN-058, 2026-12-25
- Rules: R56, R75, L0909; LN-034

`-- requires grid__count_i.y.capacity() == 3__count_i;` on a routine
taking `grid__count_i[x:, y:]` was L0909 at every call, even one passing
`grid[x: 2, y: 3]`: "the ranges give no interval for
grid__count_i.y.capacity()". Only the first dimension could be stated,
so `[same as grid]` couldn't size a grid.

#### LN-1773: `same as` covers only a copy of a parameter
- Status: open
- Source: building LN-058, 2026-12-25
- Rules: R42, R75; LN-058

LN-058's decision is built for a local that starts as a copy of an
array parameter. Not built: a local of a parameter's shape with another
starting value (`[same as xs] := { all := 0 }`, L0868 today), the shape
of a local or of a dimension alone, and how an array result's size is
stated (LN-058's second question; a function returning a `[same as xs]`
text natively is L0701). Options: (a) a fill of the same shape, sized as
the copy is; (b) also `same as` a local; (c) a result's size by
`-- ensures result.capacity() == xs.capacity()`. Recommended: (a) and
(c), which day 16's growing text and day 8's screen need; (b) adds
little, as a local's size is a constant already.

#### LN-1950: Whole dimensions at the end of an index are left out
- Status: fixed (83fc67d, 7156536): an index or view of a named array writes its dimensions up to the last one it fixes or narrows; those after it are whole and left out, so `grid[y: first + i]` is a row of `grid[y: 3][x: 3]`; a whole dimension written at the end (`grid[y: first + i][x: all]`) is L0823, whose help gives the short form; a dimension left out before one that is written (`grid[x: first + j]`) is still L0633 with `[y: all][x: first + j]` as its help; a renaming view keeps the dimensions it leaves out under their own names
- Source: building LN-1656, 2026-12-29
- Rules: R56, R84, L0633, L0823; LN-254, LN-1656

LN-1656's decision gives a row as `grid[y: first + i]`, but R56 said
every index names every dimension, so a row was
`grid[y: first + i, x: all]`, and LN-254 had already refused a last
`[all]` on a one-dimensional array as saying nothing. Options: (a) a
row writes every dimension, `grid[y: first + i][x: all]`; (b) whole
dimensions after the last one written are left out, and writing one
there is an error, so each view is written one way; (c) both forms
accepted. Compared: C and Java write a row as `a[i]` by leaving the
later brackets off; NumPy's `a[i]` is a row and `a[i, :]` the same
row, both accepted; Fortran requires `a(i, :)` and has no short form;
Rust's ndarray writes `a.row(i)` or `a.slice(s![i, ..])`. Chosen: (b),
the decision's own example, C's reading of a short index and NumPy's
rule for what is left out, with LN-254's "one way to write each view"
kept by refusing the long form (L0823), as Fortran keeps one form by
refusing the short one. A dimension may still not be left out before
one that is written (L0633): that is where a swapped pair hides.

#### LN-1951: The stage 1 lexer drops the `_r` unit of a named number
- Status: duplicate of LN-1944 (the same lexer gap, registered by another session while building LN-1753)
- Source: the stage 1 difftest while building LN-1656, 2026-12-29 (the same at 4c22e65, before it)
- Rules: R4; LN-1144

`language/stage1/difftest.sh` matches 176 of 177 files. In
`tests/named-literals.lane`, line 9, stage 0 lists `1__count_r` as
`int 1 count_r` and the stage 1 lexer, on the VM and natively, as
`int 1`: the number's unit is lost when its type suffix is `_r` (a
fraction, from the bounded fractions build), while `1__count_i_n` keeps
its unit. Expected: stage 1 reads the `_r` suffix as stage 0's lexer
does, so the listings match again.

## Device registers build

Found while building memory-mapped device registers in stage 0
(LN-560 to LN-563, with LN-573's names; design notes 11.3), 2026-12-25.
Each choice the decisions left open is recorded here, built as option
(a), so the owner can revisit it.

#### LN-1870: A program names the target it runs on in its block
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-560, LN-524
- Rules: R34; LN-560, LN-671

A step's device must reach one register at one address, so the compiler
has to know the chip when it checks the program, not only when it
builds. Today `--target` picks a target when building (LN-671). Options:
(a) as built: the program block names its target, `program brake {`
with `target: brake_ecu,`, needed once it has a `device`; (b) each
`device` block names the target file itself, `chip:
"chips/demo_mcu.target",`; (c) `--target` on every `lane check`, `lane
run` and `lane test`. Recommended: (a): a program for an ECU runs on one
chip, the bakery says so once, and every command agrees without a flag.
(b) repeats the chip for each register; (c) lets two runs of one
program check against different chips.

#### LN-1871: A target block names its chip's file by path
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-560
- Rules: R34, R48

Options: (a) as built: `target brake_ecu {` with `chip:
"chips/demo_mcu.target",`, a path from the project root, and such a
target needs no `system`; (b) `chip: demo_mcu,` a name, found in a fixed
folder (`chips/demo_mcu.target`); (c) a chip package, a dependency
pinned by hash, holding the target files of a family. Recommended: (a)
now, as `dependency` already names folders by path; (c) once projects
share chips, so one reviewed file serves them all.

#### LN-1872: A `device` block wires one register
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-561, LN-573
- Rules: R34, R89; LN-1262

Options: (a) as built: a block of its own kind, `device
control__timer1_control_device {` with `program: brake,` and `register:
timer1_control,`, named as the step's parameter is, as `shared` and
`channel` blocks are; (b) a `register:` key on a `shared` block marked
`outside: true` (LN-1262's suggestion), so a register is a shared value
the hardware writes; (c) every register of the target file is a device
by its own name, with no block. Recommended: (a): one shape per kind of
connection, and the bakery lists the registers a program touches, which
(c) hides. (b) would give a register a shared value's timing (seen at
the job's release), which a register doesn't have.

#### LN-1873: A scenario plays the device, so its roles turn round
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-1265, proposal 4.7
- Rules: R43; LN-1265

On the VM a test program's scenario stands for the world outside: for a
device, the hardware. Options: (a) as built: in the scenario's file
`write_device(d, r)` takes the read record, what the program reads
next, and `read_device(d)` gives the write record, what the program last
wrote. A scenario makes an interrupt pending with:

```
write_device(control__timer1_control_device, timer1_control {
    enable__flag := true,
    mode__timer1_control_mode_n := PERIODIC__TIMER1_CONTROL_MODE,
    prescale__count_i := 99__count_i,
    pending__flag := true,
});
```

(b) the same records as the program, so a scenario writes a
`timer1_control_setting` and the program reads the same word back as a
`timer1_control`; (c) raw words only, `write_device(d, 0x8000_6303)`.
Recommended: (a): a scenario says what the device shows the program,
field by field, and checks what the program told it. With (b) a
scenario sets "clear pending" to make an interrupt pending; (c) loses
the field names.

#### LN-1874: A register's encoding is `byte[N]`, least significant first
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-645, LN-279
- Rules: R23, R63; LN-645

A register is one word, numbered from its least significant bit, as SVD
and datasheets number it. Options: (a) as built: its encoding is
`byte[4]` for 32 bits, with `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER` and
`ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING`, so position p is bit p of
the word; the access gives the word's bytes least significant first
whatever the core's byte order; any other order is L1263; (b) build
LN-645's `bits32` shape and use it for registers; (c) allow every
order, swapping bytes in the access (LN-1881). Recommended: (a) until
LN-645 is built, then (b), which says "one word" on the encoding's
first line; the generated recipes change by one line.

#### LN-1875: The VM's device is one word, with no model of the hardware
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; proposal 4.7
- Rules: R43, R100

Options: (a) as built: each device is a word that starts at its reset
value; a write stores it, a read gives it, and the scenario sets it; a
write-1-to-clear bit is stored as written, and a read that clears
doesn't; (b) the VM applies the target file's marks (a `clear_` field
written 1 clears its bit, `read_clears` zeroes the word after a read);
(c) proposal 4.7's register models: a package matching a device double
(R43), whose procedures say what a read gives and what a write does.
Recommended: (a) now, (c) next: a model is Lane, reviewed like the
program, and as exact as a test needs; (b) guesses at behaviour SVD
describes only loosely.

#### LN-1876: A procedure may take a device by another name with its record
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-561
- Rules: R89; LN-502

A step may pass its device to a procedure, as it passes a shared value,
and the procedure may name it otherwise, `timer__timer1_control_device`.
Each access is expanded from its register before the program is
checked, so the compiler must know which register a parameter is.
Options: (a) as built: by its name when the bakery has a device of that
name, else by its record, when every device of the program with that
record is the same kind of register (width, encoding, records), else
L1264; (b) the procedure names the parameter as the bakery does; (c) an
expansion per call chain. Recommended: (a): one driver procedure for "a
timer's control register" serves `timer1` and `timer2`, which share
their records (`derivedFrom`).

#### LN-1877: How `lane import svd` names what it writes
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-560
- Rules: R27, R96, R122

Options: (a) as built: a register is `<peripheral>_<register>`
(`timer1_control`), its records have the same name, and the write
record, when it differs, is `<register>_setting`; a field written with
another meaning (`modifiedWriteValues`) is named `clear_`, `set_` or
`toggle_` and its name in the write record; one bit is a flag;
enumerated values are a choice (nullable when codes are missing, up to
16 of them, else a count); any other field is a count with its range;
(b) as (a), with units for fields of a known physical meaning added by
hand after the import; (c) every field a count, decoded by hand.
Recommended: (a): every name says what SVD said. A reviewer's renames
are lost on the next import, so they belong in a patch file (LN-1878).

#### LN-1878: What `lane import svd` doesn't read
- Status: open
- Source: device registers build, 2026-12-25; LN-560
- Rules: R34

Refused with the line (L1266): `cluster` (a group of registers repeated
inside a peripheral), field arrays (`dim` on a `field`), and values with
`x` (don't care) bits. Not read: `writeConstraint`, `<interrupt>`
(vectors), `alternateRegister` and `alternateGroup`, and patch files
(as Rust's `svdtools` applies). SVD has no memory map, so regions are
written by hand. Expected: clusters and field arrays, which the larger
STM32 and NXP files use; a patch file beside the SVD, so local fixes
survive a new import.

#### LN-1879: No bare-metal native target
- Status: fixed in part (5fc31c6): `--target cortex-m4` builds an ELF32 image for a bare-metal Cortex-M4 (vector table, reset handler, static memory, the chip's regions), a subset of stage 0 (LN-2000) with binary32 floats on the FPU and bounded recursion (05921ab), nullable values, views, conversions and fixed point (782fdf7, 08611a3), and the Thumb-2 register accesses (LN-2006). Still open: tasks and their kernel (LN-2005), so no program reaches a register yet
- Source: device registers build, 2026-12-25; LN-561, LN-511
- Rules: R53

`native/target.rs` knows Windows and Linux on x86-64, both hosted,
where a program can't reach device memory, and native code refuses
tasks (L0701) until the kernel is built (LN-511). So a register access
runs only on the VM. Built (65077b1): the instruction selection for
x86-64 (`devices/native.rs`: the address in `r11`, then one `mov` or
`movzx` of the register's width), tested on its bytes. Expected: an Arm
Cortex-M target (Thumb-2 `ldr`, `ldrh`, `ldrb`, `str`, `strh`, `strb`),
with the kernel, start-up code and vector table.

#### LN-1880: `read_clears` is recorded and used by no tool
- Status: open
- Source: device registers build, 2026-12-25; LN-562
- Rules: R100

The target file marks a register whose read changes it, and the
importer sets the mark from SVD's `readAction`. Nothing reads the mark
yet: `lane debug` reads no hardware, and there is no A2L (LN-573).
Expected: the debugger and the A2L generator never read such a
register.

#### LN-1881: A peripheral of the other byte order isn't built
- Status: open
- Source: device registers build, 2026-12-25; proposal 4.3, LN-1874
- Rules: R23

Proposal 4.3 swaps bytes after the load and before the store for a
peripheral that numbers its word in the other order. Not built: an
encoding that isn't least significant first is L1263. Expected: when a
target with such a peripheral is needed, the swap in the access, shown
in the listing (LN-1882).

#### LN-1882: The listing doesn't show register accesses
- Status: open
- Source: device registers build, 2026-12-25; proposal 4.3
- Rules: R110

Proposal 4.3 has `lane build --listing` show each access with its width
and register. Native code doesn't reach an access yet (LN-1879), so
there is nothing to list. Expected: with the bare-metal target.

#### LN-1883: `set_and_clear` and `owner: runtime` are written by hand
- Status: open
- Source: device registers build, 2026-12-25; LN-563
- Rules: R34

SVD can't say that a write-only register changes only the bits written
as 1 (a GPIO set and reset register), nor which registers the runtime
uses. The importer leaves both out; a reviewer adds them to the target
file, and a new import loses them. Expected: with LN-1878's patch file.

#### LN-1884: A refused access is left to the checker as written
- Status: open
- Source: device registers build, 2026-12-25
- Rules: R100

When a read or write is refused (L1263, L1264), it stays as written, so
the checker may report a second error at the same call (a byte array
where a record is named). Expected: a refused access replaced by a value
of its record's type, so each mistake is reported once.

#### LN-1885: A register read is a read function
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-561, LN-015
- Rules: R37

A read may change the register (clear on read), so it is an effect, and
R37 reads an effect's result only as the whole value of a declaration,
an assignment, or a `return`. The expansion wraps the read in
`decoded`, which R37's check would refuse. Options: (a) as built:
`read_device` is a read function, as `latest` is (only procedures call
it, L0622), and the expansion's own check (L1264) keeps it the whole
value, so it is still one effect in plain order; (b) an effect
procedure, with the expansion writing a hidden local; (c) a new kind of
built-in. Recommended: (a): the rule the programmer sees is R37's, and
the compiler keeps it.

#### LN-1886: One task per register, counted by task
- Status: decision needed (built, 65077b1)
- Source: device registers build, 2026-12-25; LN-563
- Rules: R53; LN-502

Options: (a) as built: a task's step and the procedures it calls may
all use a register (the task's jobs never overlap), and a second task
is L1265; (b) only the step that names it; (c) one writer and any
readers, as for a shared value. Recommended: (a): a task's jobs run one
at a time, so no two read-modify-writes interleave; (c) would let a
reader see a register mid-way through another task's
read-modify-write, and many registers change on a read.

#### LN-1887: A target file's regions are read and used by nothing
- Status: fixed in part (5fc31c6): the Cortex-M4 target puts flash in the chip's first region that isn't writable and RAM in its first writable one, and refuses a program that doesn't fit (L1301). Still open: DMA buffers placed where `dma` allows (R62, 11.3a)
- Source: device registers build, 2026-12-25; LN-560, R62
- Rules: R62

`region` blocks (start, size, writable, cached, dma) are read and
checked, and nothing uses them. Expected: the program's memory, and DMA
buffers (R62, 11.3a), placed in the regions that allow them.

#### LN-1888: The 2000-seed fuzz run fails: the generator writes programs the checker rejects
- Status: duplicate of LN-1693 (the same nine seeds, found again while building device registers)
- Source: device registers build, 2026-12-25; `LANE_FUZZ_SEEDS=2000 cargo test --release fuzz`
- Rules: L0724, L0625

`random_programs_agree_on_every_engine` fails at 9855138, before the
device work, and fails the same way after it: of 2000 seeds, 9 are
rejected (660, 675, 892, 1131, 1398, 1589, 1653, 1745, 1781). Each is a
constant the generator writes out of range: an argument the checker
proves is always outside its parameter's range (L0724, `(K31__COUNT_I /
K51__COUNT_I).round_nearest_even()` is -4 for a range of 0 to 100), or
constant arithmetic past 64 bits (L0625, `9223372036854775806 + 11`).
The engines agree on every program that runs. Expected: the generator
keeps its constants and arguments inside the ranges it declares, or
counts these as expected rejections.

## Declared commands build

#### LN-1850: `argument_count()` and `argument(k)` are still there
- Status: open, in part: 31 of the 36 coreutils tools that read their words with `argument(k)` now declare their command, and 9 of LN-2147's 10 (last: ef4f0d4). Left: `unexpand`, `printf`, `test`, `[`, `expr`, and `b2sum` (LN-2120); `join`, `fmt`, `pr`, `tail`, and `od` still call `argument` for a word's position (LN-2157). The built-ins stay until they are gone
- Source: building LN-198, 2026-12-25
- Rules: R45, R72; LN-163, LN-198

LN-163 removes the two built-ins once `command` exists. `command` now
exists, but they stay for now, for three reasons. Six coreutils tools
still read their words with them (LN-2120), five declared tools still
call `argument` for where a word stands (LN-2157), and the main
procedure a command writes reads the words through them too. What is
left: those tools, a built-in of the written code's own that a program
can't call (LN-2153), then making `argument_count()` and `argument(k)`
an error that names `command`.

#### LN-1851: A command's own procedure has no static locals
- Status: open
- Source: building LN-198, 2026-12-25
- Rules: R5; LN-1125, LN-1330

The program's procedure `head__head_status(arguments__head_command)` is
renamed `head_with_arguments__head_status` and called by the main
procedure written for it. So it is called, and its locals live on the
stack, not in static memory as a main procedure's do (LN-1125). The
record itself is a local of the written main procedure, so it is
static. A tool with a large table in its own procedure needs a bigger
stack natively than before. Options: (a) as built, an ordinary
procedure; (b) mark the renamed procedure as called once, from the main
procedure alone, so its locals are static too. Recommended: (b), soon,
since every converted tool's tables live there.

#### LN-1852: Words and lists of words are records, by their shape
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R5, R84; LN-242, L0820

The proposal's words are a `bytes` type (section 5, not built) and its
repeated words are a queue, but a record can't hold a collection
(L0820). As built, (a): a word is any record with exactly a byte array
and a count no bigger than the array,

    record file_name {
        bytes__byte[4_096__count_i];
        size__count_i range 0 .. 4_096__count_i;
    }

and a list of words is any record with exactly an array of such records
and a count. The program reads a word as
`name__file_name.bytes__byte[first .. first + (name__file_name.size__count_i - 1__count_i)]`.
Options: (a) records found by shape, as built; (b) a built-in `bytes`
type with `.size()`, and a queue a record may hold, as the proposal has
it; (c) one built-in word record of a fixed size. Compared: `clap` and
`argparse` give heap strings and vectors; Go's `flag` gives strings;
GNAT's `Command_Line` gives `String` values that carry their length, as
(b) would. Recommended: (b) once `bytes` exists (section 5), so the view
after each name goes away. Until then, (a).

#### LN-1853: The command, as built, against the proposal
- Status: fixed (a38546c)
- Source: building LN-198, 2026-12-25
- Rules: R108, R122; LN-240, LN-255, LN-1144

The changes from the proposal's section 4.2, to fit today's Lane:
- `operand` is `positional` (LN-240).
- Numbers carry their names, `default 10__count_i;` and
  `range 0 .. 999_999_999_999_999_999__count_i`, as every other number
  does (LN-1144). The proposal had bare numbers.
- `usage_status` names a member of the main procedure's status choice,
  `usage_status FAILED__HEAD_STATUS;`, not a number, since the main
  procedure gives a status choice (LN-255) and the number is its
  encoding's (LN-1857). `--help` and `--version` give the choice's first
  member whose exit code is 0.
- The repeated words are a list record (LN-1852), not
  `files__file_name_queue[1024]`.
- The command's words (`summary`, `option`, `short` and the rest) are
  not keywords (LN-1860).
- A `notes { "..." "..." }` block is the free text after the options in
  `--help` (LN-243).

#### LN-1854: What isn't built of LN-242 and LN-243
- Status: open, in part: all but fixed point built (7fe660a, 54a5d5f); also value words, `adds`, and `chooses` (ebadcc0, 7090bf3); fixed point is left, LN-2146
- Source: building LN-198, 2026-12-25
- Rules: R57, R82; LN-242, LN-243

Built: flags; whole numbers with a range, `invalid`, and `obsolete`
(`-5` for `-n 5`, and a digit in a cluster, LN-2125); choices, the last
option given winning; one word, with a default or nullable; a list of
words, as an option given many times or as the positional words left
over; single positional words before and after the list, filled from the
left (`seq`, `cp SOURCE... DEST`), and a usage error for a missing one;
characters and named text types as values (LN-2145); an option repeated
into a list of numbers; an option that must be given, `missing "..."`
(LN-2144); `bare`, a value that may be left off (`--color`, `-w`,
LN-2143); and `write_usage_error(message)`, for a usage error the program
finds itself (LN-2148). Beyond the list: a choice option whose value names
a member (LN-2154), options that add a word to a list (LN-2155), and
options that choose a member of another field (LN-2157). Outcome options, with `conflict` and `missing` (`cut -b`/`-c`/`-f`), are
built too (LN-2146). Not built yet: fixed point (`_q`) as a value, refused
when written, with L1241, never ignored (LN-2146).

#### LN-1855: A constant can't hold a view of a record's array
- Status: open
- Source: building LN-198 (`head`), 2026-12-25
- Rules: R84; LN-1103

`constant NAME__BYTE := name__file_name.bytes__byte[first .. first +
(name__file_name.size__count_i - 1__count_i)];` is L0852 and L0823: the
view's base is a record's field, and a constant may hold a view only of
an array named on its own. Passing the same view to a parameter works.
`head` copies the name's bytes into a local array first. Expected: a
view of a field's array held as a view of a named array is.

#### LN-1856: A main procedure is found by its parameter
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R45; LN-1330

As built, (a): every procedure whose one parameter is a command and
that nothing calls gets a main procedure written for it. One that is
called is an ordinary procedure, so a helper may take the record.
Options: (a) as built; (b) only the procedure the bakery's `main:` or
`--main` names. Compared: `clap` and `argparse` are called from `main`
by hand; Swift's `ArgumentParser` marks the type with `@main`.
Recommended: (a): a test file with no bakery still runs, and each
start the bakery names is still checked as one (LN-1330).

#### LN-1857: `usage_status` names a status member
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R80, R122; LN-243, LN-255

As built, (a): `usage_status FAILED__HEAD_STATUS;`, a member of the main
procedure's status choice (L1245 if it isn't one). Options: (a) as built;
(b) a number, `usage_status 1;`, as the proposal wrote, matched to a
member whose exit code is 1; (c) a fixed member name, such as
`USAGE__HEAD_STATUS`, that every status choice with a command must have.
Compared: GNU's tools pass `EXIT_FAILURE` (1) to `usage`; `argparse`,
`clap` and Go's `flag` exit 2 and don't let it change. Recommended: (a):
the status names what happened, as everywhere else in Lane (R122).

#### LN-1858: What `--version` writes
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R100; LN-669, LN-243

As built, (a): `head (coreutils) 0.0.1`: the program's name, the
bakery's project name in brackets, and the project's `version`, as GNU's
`head (GNU coreutils) 9.4`. With no `version`, only the program's name:
the coreutils' bakery has none, so `head --version` writes `head`.
Options: (a) as built; (b) refuse a command with options in a project
with no `version`, so `--version` always says one; (c) a `version`
clause in the command. GNU adds copyright and licence lines; `clap`
writes `head 0.0.1`. Recommended: (a), and the owner gives the
coreutils a `version`.

#### LN-1859: An argument longer than its word, and a full list
- Status: fixed (a38546c)
- Source: building LN-198, 2026-12-25
- Rules: R5, R100

A word longer than its record holds is a usage error: `head: argument
longer than 4096 bytes for FILE`, then `Try 'head --help' for more
information.`, with the usage status. A full list is one too: `head:
more than 1024 FILE arguments`, or `grep: --regexp given more than 8
times` for an option. Never a cut word, and never a run-time error. GNU
has no such limits, so its tools never say this.

#### LN-1860: The command's words aren't keywords
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R1; keyword review

As built, (a): `command`, `option`, `positional`, `summary`,
`usage_status`, `notes`, `short`, `long`, `help`, `placeholder`,
`invalid`, `obsolete`, and `default` mean something only inside a
recipe's `command` block, which is taken out before the recipe is
parsed. A field may still be called `option__flag`. Options: (a) as
built; (b) make them all keywords, as `record` and `choice` are.
Recommended: (a): thirteen new keywords for one declaration would take
common words from every program.

#### LN-1861: When `-5` is a number, not an option
- Status: decision needed
- Source: building LN-198, 2026-12-25
- Rules: R100; LN-241

As built, (a): a word like `-5` is a positional word when the command
has no `obsolete` option and no option named by a digit, so `seq -5 5`
reads two numbers; otherwise it is an option, so `head -5` is
`head -n 5`. That is `argparse`'s rule. Options: (a) as built; (b)
always an option, as GNU's `getopt` and GNAT's `Command_Line` read it,
so `seq -5 5` needs `seq -- -5 5`; (c) a clause that says which. `clap`
asks for `allow_negative_numbers`; Go's `flag` stops at the first word
that isn't a flag. Recommended: (a).

#### LN-1862: A command with no options reads every word as it is
- Status: fixed (a38546c)
- Source: building LN-198, 2026-12-25
- Rules: LN-163

A command with positional fields and no options does no option
processing: `--`, `--help`, and `-n` are words like any other, so
`echo` can be declared (LN-163's raw words). It has no generated
`--help` or `--version`; a command with any option has both.

## FPGA synthesis build

Found while building direct FPGA synthesis (LN-890, design notes 13.12,
[proposal](proposals/fpga-synthesis.md)), 2026-12-25.

#### LN-1800: Whether a module with no check left has a `fault__flag`
- Status: decision needed
- Source: building LN-890, 2026-12-25
- Rules: R100, R115; LN-890

A module has a `fault__flag` output only when a run-time check remains
in its hardware, so the same function's module changes its ports
between a development build (`fault__flag` there) and a proven build
(none). Options: (a) as built: no check, no port, as a proven build has
no code for a check; (b) always a `fault__flag`, tied to 0 when no check
remains, so the ports never change between builds and the board around
the FPGA is wired once; (c) a bakery setting per program. Example:
`shared__count_i`, dividing by a parameter whose range includes 0, has
`output wire fault__flag` in a development build; with the divisor's
range starting at 1 it has none. Recommended: (b): a hardware interface
that changes with a proof is a board change, and a constant output
costs nothing.

#### LN-1801: What the hardware does when a kept check fails
- Status: decision needed
- Source: building LN-890, 2026-12-25
- Rules: R100; LN-890

As built: `fault__flag` is set and the result is 0; a state machine
stops at once (back to idle, with `done__flag`), and `fault__flag` stays
set until `reset__flag`. A combinational module's `fault__flag` follows
its inputs. A divisor that could be 0 is replaced by 1 inside, so no
wire is ever undefined. Options: (a) as built; (b) keep running with
`fault__flag` set and the result whatever the logic gives (cheaper, but
a loop whose measure check failed might never end); (c) stop, and hold
the last good result instead of 0. Example: `(100__count_i /
d__count_i).round_toward_zero()` in a loop, with `d__count_i` 0, ends
the computation in the cycle it is reached, with `done__flag` and
`fault__flag` both set. Recommended: (a): a Lane program stops at a
failed check, and a stopped machine keeps its latency bounded.

#### LN-1802: The handshake of a sequential module
- Status: decision needed
- Source: building LN-890, 2026-12-25
- Rules: LN-890

As built: `clock`, `reset__flag` (synchronous, active high),
`start__flag`, `busy__flag`, `done__flag`; the inputs are read only in
the cycle `start__flag` is set, `done__flag` is set for one cycle, and
the result holds until the next `done__flag`. Options: (a) as built, the
shape of Vitis HLS's `ap_ctrl_hs`; (b) AXI4-Stream (`valid` and `ready`
on both sides), which plugs into vendor IP but needs a buffer for the
inputs; (c) (a) with `done__flag` held until the next `start__flag`.
Example: `summed__count_i(5)` sets `done__flag` 7 cycles after
`start__flag`. Recommended: (a) now, and a generated AXI4-Stream wrapper
around it later, as Vitis HLS offers both.

#### LN-1803: How a choice is held in hardware
- Status: decision needed
- Source: building LN-890, 2026-12-25
- Rules: R80; LN-890

As built: a choice is its member's position from 0, in the fewest bits
(`gear` with three members is 2 bits, `PARK__GEAR` 0). Options: (a) as
built; (b) one bit per member (one-hot), which some state machines and
comparisons prefer; (c) the choice's `encoding` block where it has one,
so a port carries the same code as a CAN signal or a register field.
Recommended: (a) inside, and (c) at ports where an encoding exists.

#### LN-1804: Verilog first, VHDL later
- Status: decision needed (built as (b), `lane fpga --vhdl`: one function in e6e6747, a task system in b35b788, LN-2062)
- Source: building LN-890, 2026-12-25
- Rules: LN-890

As built: Verilog-2005 only. The free tools read it best (Yosys's VHDL
front end needs a plug-in), and every vendor tool reads it. Options:
(a) as built; (b) VHDL-2008 too, a second printer of the same graph,
for projects whose hardware process is VHDL (VHDL took Ada's ranged
integers, which match Lane's ranges); (c) VHDL only. Recommended: (b),
when a project asks for it.

#### LN-1805: What the FPGA target doesn't build yet
- Status: open (mostly built: arrays and records at the ports in 2e7a1a1; block RAM and unrolling in bef651f; tasks, channels and shared values in 2feac8f; interrupts in 6b76fa0; VHDL for one function in e6e6747; left: outcomes, text, and the tasks L1209 refuses, LN-2057)
- Source: building LN-890, 2026-12-25
- Rules: LN-890; related LN-500

Not built: unrolling a loop with a constant count into logic (no
states), block RAM for large arrays (one read and one write port a
cycle, with passes scheduled around it), an array as the top function's
parameter or result, records and outcomes (a wire per field), text, and
tasks as parallel processes with channels as FIFOs and shared values as
registers (design notes 11.1). Each is refused today with L1200 or
L1201.

#### LN-1806: A development build's hardware keeps proof-line comparators
- Status: open
- Source: building LN-890, 2026-12-25
- Rules: R110; LN-890

A loop's `-- decreases n__count_i - i__count_i;` checks that the measure
shrinks at each `restart`, which the IR keeps in a development build.
The circuit's intervals don't relate two values (`n - (i + 1) < n - i`
needs that), so the comparator stays, with a `fault__flag`. A proven
build drops it. Expected: the prover's facts passed on to the FPGA
target, or the larger hardware of a development build said plainly.

#### LN-1807: A division by a variable is one cycle of combinational logic
- Status: fixed (bef651f): `--divider serial` divides one bit a cycle in states of its own (LN-2055); the combinational divider stays the default
- Source: building LN-890, 2026-12-25
- Rules: LN-890

A division by a constant is a multiply and a shift (exact over the
dividend's interval), but a division by a variable is a whole
combinational divider, finished in one clock cycle: large, and slow
enough to set the clock. Options: a divider of one bit per cycle in
states of its own, or a pipelined one. Euclid's algorithm in the tests
has one.

#### LN-1808: No clock target and no pipelining
- Status: fixed in part (b35b788, 310bff0): `--clock 50MHz` splits a cycle that the estimate finds too deep, makes a deep divider serial, gives a design with no loop a clock when it misses, and names the path that still misses (LN-2061); no design yet starts a new call every cycle
- Source: building LN-890, 2026-12-25
- Rules: LN-890

One loop pass's logic is one combinational path, however long: the
FPGA target has no clock period to meet and splits no path into stages,
where Vitis HLS takes a target clock and schedules operations across
cycles. Expected: a clock period in the bakery's target block, and
passes split into cycles to meet it.

#### LN-1809: A proven FPGA build doesn't prove the proof lines themselves
- Status: open
- Source: building LN-890, 2026-12-25
- Rules: R115; LN-552, LN-890

`lane fpga --proven` lowers the program as a proven build does (no code
for proof lines) and refuses while the hardware keeps any check
(L1205). A proven processor build also proves every proof line written
(LN-552: each `requires` at each call, each `ensures` and loop line);
the FPGA command doesn't run that yet, so a `decreases` it couldn't
prove isn't reported there.

## Regular expressions build

Building LN-476 (design notes 10.6a): each naming or shape question the
owner's decision left open was settled the way the existing rules
point, built that way as option (a), and is listed here for the owner.

#### LN-1830: How a pattern search is named, and how its syntax is chosen
- Status: decision needed (built as: `find_basic`, `find_extended` and the two backtracking names, abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: R85, R21; LN-476

LN-476 decided POSIX basic and extended syntax, but not how a program
says which, or how it writes a pattern. Options: (a) as built: the
syntax is in the method's name, a text helper like `find`, and the
pattern is a literal or a constant: `line__text.find_basic("^\\([a-z]*\\)=")`,
`line__text.find_extended("[0-9]+")`; (b) one method, with the syntax
a choice argument: `line__text.find_pattern("[0-9]+",
EXTENDED__PATTERN_SYNTAX)`, as GNU's `regcomp` takes `REG_EXTENDED`;
(c) a pattern declared once, in a recipe or at module level, with its
syntax: `pattern number is extended "[0-9]+";`, then
`line__text.find(number)`. Compared: Go has `regexp.Compile` and
`regexp.CompilePOSIX` (the syntax in the name, as (a)); RE2 and Rust's
`regex` have one syntax; Ada's `GNAT.Regpat` one. Recommended: (a): the
name says what the pattern is read as at every call, it adds no new
declaration, and (c) can come later for a pattern used in many places.

#### LN-1831: What a match gives
- Status: decision needed (built as: a nullable `pattern_match` with nine groups, abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: R38, R82, R99; LN-476

Options: (a) as built: a `pattern_match` of the language's recipe, or
null when there is no match (absence, as `find`'s): `at__index_i` and
`length__count_i` of the whole match, and `groups__pattern_span_n[9]`,
one `pattern_span` (`at__index_i`, `length__count_i`) per group, null
for a group that took no part; a pattern holds at most 9 groups, the
ones `\1` to `\9` can name (L1220); (b) a flag only
(`line__text.matches_extended("[0-9]+")`), with the position and groups
from other methods; (c) the groups in an array the caller declares and
passes, of the size it needs, as POSIX's `regexec` takes `nmatch`.
Compared: Rust's `regex` gives `Option<Captures>` on the heap, Go a
slice of `2 × (groups + 1)` positions, RE2 fills an array the caller
sizes, as (c). Recommended: (a): one fixed record, static, read with
`on` like any nullable value; 9 groups cover every group a
back-reference can name, and a flag is `is not null`.

#### LN-1832: Which groups a leftmost-longest match reports
- Status: decision needed (built as: RE2's groups (priority order), abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: LN-476

The whole match is POSIX's leftmost-longest. Among the ways to match it,
the groups come from: (a) as built: the first path in priority order (an
alternative before the ones after it, one more repetition before one
fewer), as RE2's `longest_match` and Go's `Longest()` give them, and a
repetition never takes an iteration that matches nothing; (b) POSIX's
own rule, each group in turn the leftmost-longest it can be (Okui and
Suzuki's or Laurikari's tagged automaton: still linear, with more state
per thread). They differ on rare patterns:
`"abc".find_extended("(a|ab)(bc|c)")` gives groups `a` and `bc` under
(a), and `ab` and `c` under (b). Recommended: (a) now; (b) if a `grep`
or `sed` comparison against GNU (which itself departs from POSIX here)
shows a case that matters.

#### LN-1833: Forms POSIX leaves undefined, and GNU's extensions
- Status: decision needed (built as: every undefined form and GNU extension refused, L1220, abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: R110; LN-476

Options: (a) as built: refused, each with a message (L1220): `a**`, a
repetition with nothing before it in extended syntax (`*a`), an empty
alternative (`a|`), `{` not starting an interval, `\` before a character
POSIX gives no meaning (`\w`, `\<`), and in basic syntax GNU's `\+`,
`\?` and `\|`; (b) GNU's meanings, so a `grep` pattern written for GNU
works unchanged; (c) (a), with GNU's forms through methods of their own
(`find_gnu_basic`). Compared: GNU's `regcomp` gives most of them a
meaning; RE2 and Rust's `regex` refuse undefined forms of their own
syntax. Recommended: (a) for programs, which can always write the POSIX
form; (c) if `grep` and `sed` must take GNU users' patterns unchanged.

#### LN-1834: The backtracking search: its name, budget, and outcome
- Status: decision needed (built as: `find_backtracking_basic`, `find_backtracking_extended`, a budget of 1 to 1_048_576 steps, the `backtracked_match` outcome, abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: R5, R38; LN-476

The owner decided an explicit backtracking function with a step budget
that returns an outcome. Options for its shape: (a) as built:
`line__text.find_backtracking_basic(PATTERN, 10_000__count_i)` and
`find_backtracking_extended`, the budget a whole number known when
compiling, 1 to 1_048_576 (L1224), counting every instruction run, which
also bounds the stack (one 16-byte entry per step, static); the result a
`backtracked_match`: `FOUND__BACKTRACKED_MATCH gives
found__pattern_match`, `NOT_FOUND__BACKTRACKED_MATCH`, or
`BUDGET_SPENT__BACKTRACKED_MATCH`; (b) the budget known only when
running, under a maximum the program declares; (c) a budget of time,
which would match an input on one machine and not on a slower one.
Recommended: (a). Note: a variable can't be named
`found__backtracked_match`, the member's name (L0607); members named
`MATCH__`, `NO_MATCH__` and `OUT_OF_BUDGET__` would leave the likelier
names free.

#### LN-1835: Braces in a pattern literal are doubled
- Status: decision needed (built as: braces doubled, as in every text literal, abf3bbd)
- Source: building LN-476, 2026-12-25
- Rules: LN-253; LN-476

A text literal takes holes (LN-253), so an extended interval `[0-9]{3}`
is written `"[0-9]{{3}}"`, a basic one `"[0-9]\\{{3\\}}"`, and every `\`
is `\\`. Options: (a) as built: the one rule for every literal, which
L1220's help repeats; (b) a raw literal for patterns, with no escapes
or holes (Rust's and Python's `r"..."`); (c) no holes in a pattern
argument, so `{` is itself there. Recommended: (a): a pattern is text
like any other and may be a constant; (b) would add a second way to
write every text.

#### LN-1836: Patterns known only when the program runs
- Status: fixed (0d1e8d9, a776058): built as (a): `compile_basic`, `compile_extended`, `compile_backtracking_basic` and `compile_backtracking_extended` give a `pattern_result` (a `compiled_pattern` of 4096 instructions, or a `pattern_error` member and its position); `find_compiled`, `matches_compiled` and `find_backtracking_compiled` search text or bytes; the compiler is Lane code (`regex/compiler.lane`), on the VM and natively, and gives the compile-time compiler's program byte for byte; L1225 to L1227, L1060 and L1061; `expr :` and `match` use it; the shape questions are LN-2070 to LN-2076
- Source: building LN-476, 2026-12-25; coreutils blocker (LN-180)
- Rules: R5, R38; LN-476

`grep`, `sed`, `expr :`, `csplit` and `nl -b p` take their pattern from
the command line, so it is compiled while running, can be malformed,
and needs a declared capacity so memory stays static. Not built: such a
pattern is L1223 today. Options: (a) `compile_basic(pattern__text)` and
`compile_extended(...)` give a `pattern_result` outcome:
`COMPILED__PATTERN_RESULT gives compiled__compiled_pattern`, a record of
the language's recipe holding the program in a capacity the language
fixes (4096 instructions, as `read_chunk` fixes 65_536 bytes), or
`MALFORMED__PATTERN_RESULT gives (error__pattern_error,
error_at__index_i)`, with `pattern_error` a choice named after POSIX's
`REG_` codes (so `expr` can print GNU's message); then
`line__text.find_compiled(p)` and `find_backtracking_compiled(p,
BUDGET)`; (b) the capacity declared at the variable, as a collection's:
`variable p__compiled_pattern[256] := ...`; (c) the capacity worked out
from the pattern text's capacity, which an interval can outgrow. The VM
can run (a) at once; native code needs the pattern compiler as a
runtime routine, or, later, written in Lane. Recommended: (a).

#### LN-1837: A flag without the match
- Status: fixed (0d1e8d9): `matches_basic`, `matches_extended` and `matches_compiled` give a flag; the search stops at the first match it finds, on the VM and natively
- Source: building LN-476, 2026-12-25
- Rules: LN-476

`grep` only asks whether a line matches. `is not null` on
`find_basic`'s result answers it, but the search still works out the
whole leftmost-longest match and its groups, which a search that stops
at the first match found would not. Expected: if `grep` shows the cost
matters, `matches_basic` and `matches_extended` giving a flag, checked
the same way.

#### LN-1838: What `grep`, `sed`, `csplit` and `nl -b p` need besides
- Status: open; built: (2) bytes searched, a byte from 128 up matching `.` and a negated bracket expression (0d1e8d9, LN-2076), and a minimal `grep` on them (21c5e0c, 05f10df); (1) a search on from a position, `^` not matching there, the caller keeping the rule after an empty match, used by `grep -o` and `-w` (8eca94b, LN-2085, LN-2086); (4) compilers ignoring case, so a back-reference under `grep -i` matches either case (b65f514, LN-2087); (5) a minimal `sed`, whose replacement takes `&` and `\1` to `\9` from the groups (a7926ab, LN-2089); and a `csplit` (ca4bc24, LN-2180); a search within a span, for `grep -w` (f2ca416, LN-2084). (3) isn't needed for `sed`'s default, since GNU's `.` matches a newline after `N` too; only `sed`'s `M` flag needs it. Still needed: (3) for `M`; (6) GNU's extensions (LN-1833), which `grep -E` takes as characters (`a{1`, `)`) or as empty (`a|`); more than 8 patterns at once, or `grep -f` (LN-2082); GNU's usage line after a usage error (LN-2081); and `nl -b p`, another agent's tool
- Source: building LN-476, 2026-12-25; coreutils blocker (LN-180)
- Rules: LN-476

Beyond patterns known only when running (LN-1836): (1) searching on
from a position with `^` not matching there (POSIX's `REG_NOTBOL`), for
`sed s/x/y/g` and `grep -o`, and the rule after an empty match; a view
makes its start the text's start today; (2) patterns over bytes, since
`grep` passes any byte through (LN-246) and Lane text is 7-bit ASCII;
(3) `REG_NEWLINE` (`.` and `[^a]` not matching a newline, `^` and `$`
at each line), less needed while each line is searched alone; (4)
case-insensitive matching (`grep -i`); (5) `sed`'s replacement text,
`&` and `\1` to `\9`, from the groups; (6) GNU's extensions (LN-1833).

#### LN-1839: The fuzz run of 2000 seeds writes programs the checker refuses
- Status: duplicate of LN-1693 (the same generator rejections, found again while building LN-476; seed 1793's L0728 no longer occurs after e7e2083)
- Source: building LN-476, 2026-12-26
- Rules: LN-980

`LANE_FUZZ_SEEDS=2000 cargo test --release fuzz` fails on the commit
this branch starts from (9855138) as well as on it: the generator
writes programs the checker refuses. Seeds 675, 1131, 1398, 1653 and
1781 stop at L0625 (constant arithmetic leaves 64 bits, as
`-K33__COUNT_I` with `K33__COUNT_I` the smallest whole number), seeds
660, 892, 1589 and 1745 at L0724 (an argument always outside its
parameter's range, as `(7 / -2).round_nearest_even()` for a parameter
of 0 to 100), and seed 1793 at L0728 (`v__count_i == v__count_i`).
Seed 1781 was rerun on 9855138 alone and is refused there too. None of
the programs uses a pattern. Expected: the generator keeps its
constants and arguments inside what the checker accepts, or the run
counts these as certain refusals.


## Wrapping ranges and bounded fractions build

#### LN-1890: How a wrapping range is written
- Status: decision needed (built as (a), e7e2083)
- Source: building LN-028, 2026-12-25
- Rules: R22, R63; LN-028

LN-028 decided a wrapping range type and left its form open. Built: the
word `wrapping` after a range's bounds, before any delta: `variable
heading__degrees_i range 0 .. 359__degrees_i wrapping := 0;`. Options:
(a) as built: the range keeps its one form, and the circle is
everything from its low bound to its high bound, both included, as
every Lane range is; (b) a word in place of `range`, `wraps 0 ..
359__degrees_i`, shorter but a second way to write a range; (c) Ada's
modulus, `modulo 360__degrees_i`, values 0 to 359, which can't write a
heading of -180 to 179 or a fixed-point circle without a second form.
Compared: Ada's `type Heading is mod 360;` (from 0 only), Rust's
`Wrapping<u16>` and C's `uint16_t` (a power of two only). Recommended:
(a).

#### LN-1891: Plain arithmetic and orders on a wrapping range
- Status: decision needed (built as (a), e7e2083)
- Source: building LN-028, 2026-12-25
- Rules: R63, R17; LN-028

Built: on a wrapping value only `+%`, `-%` and `*%` (R63's "wraps
around" operators) and `==`, `!=`; plain `+ - * / rem mod`, negation,
`<`, `<=`, `>`, `>=`, `minimum`, `maximum` and the other built-ins are
L1282, whose help names the `%` operator, `shortest_difference`, or
`to_plain`. Options: (a) as built; (b) plain `+` and `-` wrap on a
wrapping range, as Ada's modular types and Rust's `Wrapping<T>` do: less
to write, but the wrap is no longer visible where it happens, against
R63; (c) `<` allowed, reading the circle from its low bound, as C
compares unsigned timer counts: wrong across the wrap (a timer at 5 is
"before" one at 4_294_967_290 that it follows). Recommended: (a).

#### LN-1892: Onto and off a circle
- Status: decision needed (built as (a), e7e2083)
- Source: building LN-028, 2026-12-25
- Rules: R22, R100; LN-028

Built: a wrapping value leaves its circle only by `to_plain(x)` (or
`x.to_plain()`), and storing it where a plain number goes is L1283. A
plain number stored on a circle is a store into a range, proved or
checked (L1020): `heading__degrees_i := raw__degrees_i;` stops if `raw`
is 400. To wrap a plain number onto the circle a program writes
arithmetic with a value on it: `heading__degrees_i := north__degrees_i
+% raw__degrees_i;`. Options: (a) as built; (b) also a method that wraps
a plain number onto the circle of where it is stored, as a rounding
method rounds there: `heading__degrees_i := raw__degrees_i.wrapped();`,
Ada's `Heading'Mod (Raw)`; (c) a plain number stored on a circle wraps
silently, as C's conversion to `unsigned` does. Recommended: (a), with
(b) when a program needs it.

#### LN-1893: The shortest way round, and its half turn
- Status: decision needed (built as (a), e7e2083)
- Source: building LN-028, 2026-12-25
- Rules: LN-028

Built: `shortest_difference(a, b)` is the signed way round from `b` to
`a`, from `-(M / 2)` to `M - 1 - M / 2` for a circle of M values: -180
to 179 for 360 degrees, so a half turn exactly is -180; for a 32-bit
timer it is C's `(int32_t)(now - then)`. "Within 5 degrees" is
`absolute_value(shortest_difference(a, b)) <= 5__degrees_i`. Options:
(a) as built, a half turn is the negative end, as a signed range of
-180 to 179 and two's complement hold it; (b) a half turn is +180, the
range -179 to 180, as many navigation libraries give (-180, 180]; (c)
also a built-in `within(a, b, limit)`, which (a) already writes in one
line. Recommended: (a).

#### LN-1894: What wrapping ranges don't do yet
- Status: open
- Source: building LN-028, 2026-12-25
- Rules: R86; LN-028, LN-1892

A circle holds at most 2^61 values, its bounds inside 64 bits (L1281),
so a 64-bit free-running timer (`range 0 .. 18_446_744_073_709_551_615__ticks_i
wrapping`) can't be declared; `*%` works on circles of at most
3_037_000_499 whole numbers, and not on fixed point (L1285); and the
`%` operators, `to_plain` and `shortest_difference` don't take a whole
array (L1287). Each bound keeps the plain arithmetic a wrapping
operation becomes inside 64 bits, so the ranges prove it and native
code has no check. Expected: 128-bit arithmetic for a larger circle
(R86 already holds 128 bits), and a product on fixed point that keeps
the delta (a count times a heading).

#### LN-1895: How a bounded fraction is declared
- Status: decision needed (built as (a), 7a19847)
- Source: building LN-066, 2026-12-26
- Rules: R22, R70; LN-066

LN-066 decided bounded fractions and left their form open. Built: the
word `denominator` and the largest denominator after a fraction's
range: `variable gear__ratio_r range 0 .. 10__ratio_r denominator 1_000
:= 1__ratio_r;`, the bound from 1 to 2_147_483_647 (L1296). A constant
takes its denominator from its value. Options: (a) as built, beside
the range, as a fixed-point value's `delta` is; (b) the bound in the
unit's recipe, `unit ratio fraction 1_000;`, as a float's width is the
unit's (LN-620): written once, but every fraction of a unit then has
one bound; (c) a resolution, `step 1/1000`, which reads like fixed
point's delta though a fraction of bound 1_000 also holds 1/3.
Compared: Python's `Fraction.limit_denominator(1000)` names the bound
at each call; Scheme and Haskell have none. Recommended: (a).

#### LN-1896: When a fraction's arithmetic names a rounding
- Status: decision needed (built as (a), 7a19847)
- Source: building LN-066, 2026-12-26
- Rules: R25, R104; LN-066

Built: `+ - * /` are exact, and a store names a rounding only when the
value's denominator may not fit its place: the compiler bounds it from
the names (a fraction's declared bound, 1 for a whole number, both
bounds multiplied for `+ - *`, the dividend's times the divisor's
largest numerator for `/`), and L1291 asks for one past it. Halving a
fraction of denominator 100 into one of 200 is exact with no word;
adding two of 1_000 into one of 1_000 needs `.round_nearest_even()`.
Options: (a) as built; (b) every store of arithmetic names a rounding,
simpler to state but noisy where nothing can round; (c) every store
rounds to nearest silently, LN-066's first wording ("results rounded
to the nearest such fraction"), against R25's rule that each rounding
names its direction. Recommended: (a).

#### LN-1897: How a hole shows a fraction
- Status: decision needed (built as (a), 7a19847)
- Source: building LN-066, 2026-12-26
- Rules: R60, LN-253; LN-066

Built: a hole shows a fraction in lowest terms as
`numerator/denominator`, the sign on the numerator: `7/3`, `-1/2`, and
a whole value as `4/1`. Options: (a) as built, one form for every
value, so a reader or a program parsing the output never meets a
second; (b) a whole value as `4`, as Scheme and Python print it; (c) a
mixed number, `2 1/3`; (d) a decimal by a format, `{x__ratio_r:places_3}`,
which a format can add later beside (a). Recommended: (a).

#### LN-1898: What bounded fractions don't do yet
- Status: open
- Source: building LN-066, 2026-12-26
- Rules: R70, R96; LN-066

A fraction is built as a local, a parameter or a result. Not yet
(L1290): a record's field, an outcome's payload, an array's element, a
file-level constant, a fraction from another module, a nullable one,
and fixed point or a float meeting a fraction (a conversion to and from
`_q` by a rounding). Not yet (L1293, L1295): products of two units
other than a count, fractions of a reading scale, the built-ins
(`absolute_value`, `minimum`, `maximum`), and a format in a hole. The
fraction functions in `fractions.lane` work in 64 bits, so an exact
intermediate whose numerator or denominator passes 2^63 stops with
L1020 inside them, though its rounded result would fit; and a value
outside a fraction's range stops with L1020 at a line of
`fractions.lane` (`fraction_not_below_its_low__count_i`), not at the
store. A proven build (`--proven`) refuses a program with a fraction:
the checks inside `fractions.lane` (its loops' measures, its divisions,
its stores) aren't proved, and each is reported (L0853, L0917).
Expected: each of these, a coded run-time error (L1100) that names the
fraction and points at its store, 128-bit intermediates, the fraction
functions proved once, and the fuzzer generating fractions.

#### LN-1899: Whole numbers into fractions
- Status: decision needed (built as (a), 7a19847)
- Source: building LN-066, 2026-12-26
- Rules: R25; LN-066

Built: a whole number becomes a fraction wherever it meets one, with no
word, since it is one exactly (denominator 1): `c__ratio_r := a__ratio_r
+ n__ratio_i;`. A division of whole numbers stored as a fraction is
the fraction's, exact: `third__ratio_r := x__ratio_i / 3__count_i;`
needs no rounding. The other way, a fraction becomes a whole number
only by a rounding (L1292). Options: (a) as built; (b) a word for the
widening too, `to_fraction(n__ratio_i)`, as Ada converts between
numeric types by name: explicit, but nothing can be lost. Recommended:
(a).

#### LN-1900: Which fraction a tie rounds to
- Status: decision needed (built as (a), 7a19847)
- Source: building LN-066, 2026-12-26
- Rules: R104; LN-066

`.round_nearest_even()` gives the nearer of the two fractions either
side of a value with a denominator inside the bound (its neighbours in
the Farey sequence of that order). Built: at a tie, the one with the
even numerator, or else the one with the even denominator. Two
neighbours never both have even numerators, nor both odd numerators and
odd denominators, so the rule always picks one, and for a bound of 1 it
is the whole numbers' ties-to-even. Options: (a) as built; (b) the one
with the smaller denominator, the simpler fraction; (c) the one
toward zero. Recommended: (a).

#### LN-1970: gVim's default light scheme shows control words and context names in Brown
- Status: open
- Source: building LN-1680, 2026-12-29
- Rules: LN-1518, LN-1664, LN-1680

Vim 9.1's built-in colours (no `colorscheme`) give `Statement` `Brown`,
`#a52a2a`, bold, with a light background in the GUI; `Label` and
`Keyword` link to it, so Lane's control words (`laneControl`), the
anchors (`laneOther`) and context names (`laneContextName`) show in a
dark red by `editors/vscode/test/colours.js`'s measure (hue 0,
saturation 0.59). LN-1664 found Vim's groups not red; that holds for
the dark background (`#ffff60`) and for terminals (colour 3, dark
yellow), not for gVim light. Every language's keywords are `Statement`
there (C's `if`, Rust's `loop`), as Dark+'s and Light+'s `keyword` blue
is every language's in VS Code. No Vim default group is free to move to:
Lane uses `Statement`, `Type` (declarations, through `StorageClass`, and
units), `Identifier` (routines, through `Function`), `Constant`,
`Special` (proof lines and escapes) and `PreProc` (contract words).
Options: (a) as now, as for every language; (b) `hi def` colours of
Lane's own for gVim light (intrusive, against how Vim syntax files
work). Recommended: (a).

## Coreutils command migration

Found while converting coreutils to declared commands (LN-198, LN-1850),
2026-12-30. Each tool is compared with GNU before and after; a tool with
a case it can't keep is left on `argument(k)`.

#### LN-2120: Coreutils tools that still read their words with `argument(k)`
- Status: open, in part: 31 of the 36 declared (b82140c to ef4f0d4); 5 left, below
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-163, LN-198, LN-1850, LN-1854

Of the 36 tools LN-1850 counts, 31 now declare their command lines:
`head` and `tee` (dc58ea2); `pwd`, `sum`, `tac`, `dirname`, `basename`,
`cat` (the migration of 2026-12-30); and on this branch `cksum`, `tsort`,
`yes`, `echo`, `comm`, `uniq`, `tr`, `fold`, `paste`, `cut`, `expand`,
`wc`, `join`, `split`, `sort`, `nl`, `pr`, `fmt`, `factor`, `seq`, `od`,
`tail`, and `numfmt` (b82140c to ef4f0d4). The five still on
`argument(k)`, and why:
- `printf`, `test`, `[`: any number of words of any length (`test_deep`
  has 16,391), which a fixed-size list can't hold: LN-2159.
- `unexpand`: `-t` and the older `-N` add stops to one list in order,
  only `-t` implies `-a`, and GNU carries digits across words (`-1 -2` is
  12): LN-2157.
- `expr`: not touched (another agent owns it).
Of LN-2147's ten, `b2sum` is left. Once the removal is possible, LN-1850
closes.

#### LN-2121: `tr` and `echo` read options only before their first word
- Status: decision needed (built as (b), 7fe660a: `options before operands;`, LN-2140)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: R45, LN-198, LN-1854

GNU's `tr` and `echo` stop reading options at their first word: `tr o
-d` translates `o` into `-d` (case `tr_option_set`), and `echo a -n`
writes `a -n` (case `echo_n_later`). A declared command reads options
anywhere before `--`, as GNU's `getopt` does for `head a.txt -n 1
twelve.txt` and the other tools. So neither can be declared as they are. Options:
(a) keep both on `argument(k)`, as now; (b) a clause on a command, such
as `options before operands;`, that stops option reading at the first
operand; (c) read options anywhere in both, which breaks the two GNU
cases. Recommended: (b): one clause, which covers exactly the tools that
stop early.

#### LN-2122: a repeated word option that must match, as `comm`'s delimiter
- Status: decision needed (built as (b), c902f02: `--output-delimiter` is a small list of words, and comm.lane compares them)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1854

`comm --output-delimiter=x --output-delimiter=y` is GNU's error ("multiple
output delimiters specified", case `comm_delim_twice`), while the same
value twice is fine (`comm_delim_same`). A declared word keeps the last
one given, so the error can't be written. Options: (a) keep `comm` on
`argument(k)`, as now; (b) the record also gives how many times the
option was given, so the program checks it, as it checks anything else;
(c) a clause that says a repeated word must match. Recommended: (b): the
program keeps its own message, and the command needs no new rule.

#### LN-2123: A declared command knows only the names it declares
- Status: decision needed (built as (a), 7fe660a: an `unsupported` block, LN-2142)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1854, LN-1859

Two problems come from the same place. First, GNU's `uniq --c` is
ambiguous between `--count` and `--check-chars` (case `uniq_ambiguous`);
a command that declares only `--count` accepts `--c` as `--count`.
Second, the tools that name GNU options they don't build write "not
supported yet" for them (`tac -r`, `comm -z`, `fold --width`); a declared
command refuses them as invalid or unrecognized options instead. `tac -r`
is an example: it now says `tac: invalid option -- 'r'`, where it said
`tac: option -r is not supported yet`. No compare case holds that text,
so the change is invisible to the comparison. Options: (a) declare each
unbuilt GNU option with `unsupported "not supported yet"`, so the
generated parser knows the name, is ambiguous as GNU is, and writes the
message; (b) keep such tools on `argument(k)`. Recommended: (a).

#### LN-2124: A command with no options still writes `--help` hints
- Status: fixed (7fe660a: (b) every command has `--help`, LN-2141; (c) `hidden;`)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: R100; LN-198, LN-1862

A command with no options gets no `--help` (LN-1862), so `dirname --help`
writes `.`, the name of a file called `--help`. The usage errors that
`dirname` and `basename` write still end "Try 'dirname --help' for more
information.", which is false for them. Separately, `pwd --help` lists
`[FILE]...`, the operands it ignores with a warning. The first is a real
mismatch with GNU, where `dirname --help` prints help. Options: (a) as
built, a hint that names `--help` only when the command has one (the
program can't see this today); (b) give every command `--help`, so the
hint is true and `dirname --help` matches GNU's (this changes
`dirname --help`'s output, so its compare case would need GNU's text);
(c) a `hidden` clause for operands a tool ignores. Recommended: (b) for
the first, and (c) for `pwd`.

#### LN-2125: A digit inside a cluster is an old-style number
- Status: fixed (7fe660a: a digit in a cluster starts the `obsolete` number)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1861, LN-241

GNU's `fold -sb3` is `-s -b -3`, `fold -s12` is `-s -12`, `fmt -s7` is
`-s -7`, and `tail -3c` counts from the end; the compare cases hold
`fold -sb3`, `fold -s12`, `fmt -s7`, and `tail -3c`. LN-1861 builds `obsolete "-NUM"` for a whole
word, `-5`, and no digit inside a cluster; so `fold`, `fmt`, and `tail`
can't be declared yet. This was not tried against the built command,
so it is the reading of LN-1861, not a test. Options: (a) keep the three
on `argument(k)`; (b) an `obsolete` digit that may appear in a cluster,
as GNU's `getopt` reads it. Recommended: (b), when the three are
converted.

#### LN-2126: A declared word is at most 4096 bytes, and `yes` needs longer
- Status: decision needed (built as (c), 264f58f: `yes` declares its own word of 16,384 bytes)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1852, LN-1859

LN-1859 makes a word longer than its record a usage error, and the
records are 4096 bytes. `yes`'s compare case `yes_long` writes a line
from a 9000-byte word, which GNU's `yes` takes; declared, that word is a
usage error. The same limit now applies to `cat`, `dirname`, `basename`,
and `tac`, each with a `limit` case in `compare.sh`. Options: (a) keep
`yes` on `argument(k)`, as now; (b) a word that holds any argument's
length, as LN-1852 (b) proposes (a `bytes` type with its size); (c) a
larger record for the declared words. Recommended: (b), which LN-1852
already recommends.

#### LN-2127: `wc` keeps its files by position, and the list is too big to pass
- Status: decision needed (built as (c), dde5418: wc reads each file by its name)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: R37, LN-1852

`wc` keeps the position of each file in an array (`argument__count_i[]`)
and reads the name after counting, in `write_lines`, `report`, and
`dash__flag`. A declared list of words is an array of records of 4096
bytes each, up to 4 MB, and a parameter is passed by value (R37), so
handing the list to those procedures copies it each time. Options: (a)
keep `wc` on `argument(k)`, as now; (b) views of words in arrays, as
LN-1852 (b) proposes; (c) restructure `wc` so each file is named in the
procedure that reads it. Recommended: (b).

## Run-time patterns build

Building LN-1836 and LN-1837 (design notes 10.6a) and using them in
`expr` (LN-180): each question the owner's decisions left open was
settled the way the existing rules point, built that way as option (a),
and is listed here for the owner.

#### LN-2070: Which compiler takes a back-reference
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R38; LN-476, LN-1834, LN-1836

A search that never backtracks can't run a back-reference, and a
pattern compiled while running isn't seen when compiling, so where the
choice is made moves. Options: (a) as built: four compilers,
`compile_basic` and `compile_extended` refuse a back-reference
(`BACK_REFERENCE__PATTERN_ERROR`), `compile_backtracking_basic` and
`compile_backtracking_extended` take it and set the record's
`back_references__flag`; `find_compiled` on such a program stops (L1061,
LN-2075), so a program that may compile one checks the flag and calls
`find_backtracking_compiled(p, BUDGET)`, as `expr` does; (b) two
compilers that always take one, the flag deciding the search; (c) a
second record type for a program that may hold one, so the wrong search
is a compile error. Recommended: (a) now, (c) if a second pattern type
is wanted: `expr` (`\(.\)\1`) needs back-references, `grep -E` mostly
doesn't, and (a) keeps the never-backtracking call the short one.

#### LN-2071: How a compiler call picks text or bytes
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R85; LN-246

A command line's words are bytes (`argument(k)`), and a line of text is
text, so a compiler takes either. The compiler is Lane code, and a Lane
parameter is one or the other. Options: (a) as built: stage 0 turns the
call into the text or the bytes version of the Lane compiler by the
argument's name before checking: a name, an element, a view or a field
whose unit is `byte`, or `argument(k)`, is bytes (`compile_basic(
pool__byte[first .. last])`), anything else text; (b) two names,
`compile_basic_bytes(...)`; (c) the choice made by the argument's type
after the types are known. Recommended: (c) once the library pass can
run after typing; (a) gives the same results for every argument a
program writes today.

#### LN-2072: Who may build a compiled pattern
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R5; LN-1836

`compiled_pattern` holds the program the searches run, so a program
written by hand could jump outside it. Options: (a) as built: only a
compiler makes one: a `compiled_pattern { ... }` literal, or an
assignment into one of its fields
(`p__compiled_pattern.groups__count_i := 2__count_i;`), is L1226;
copying a whole record is fine; and the VM checks every operand before
running (L1060), while native code runs the bytes as they are, since
checked code can't change them; (b) a private record kind in the language, which Lane
doesn't have; (c) no guard, the check when running only. Recommended:
(a): Ada's private types and Rust's private fields do the same job, and
(a) needs no new kind of type.

#### LN-2073: The names of `pattern_error`'s members
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R38; LN-1836

LN-1836 suggested naming the members after POSIX's `REG_` codes, so
`expr` can print GNU's message. Lane refuses more than POSIX does (GNU's
`\+`, `a**`, a byte beyond 7-bit ASCII, ten groups), and several of
POSIX's codes mix causes. Options: (a) as built: 17 members of Lane's
own, one for each reason L1220 gives, in plain words
(`UNCLOSED_BRACKET`, `BAD_INTERVAL`, `NOT_ASCII`, `TOO_MANY_GROUPS`,
...), with `expr` mapping them to GNU's messages; (b) POSIX's names
(`EBRACK`, `BADBR`, ...) and one more for Lane's own refusals.
Recommended: (a): each member names one cause, and `expr` shows the
mapping takes twenty lines.

#### LN-2074: A compiled pattern's capacity
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R5; LN-1836

Options (from LN-1836): (a) as built: the language fixes it at 4096
instructions, the limit of a pattern known when compiling, so every
record is 131_104 bytes (128 KiB) and the searches are sized once; (b)
declared at the variable, `variable p__compiled_pattern[256]`. A
`pattern_result` is as large, and the compiler's own arrays add about
400 KiB of stack: `expr` natively takes 704 KiB of stack. Recommended:
(a), and (b) if a program needs many patterns at once.

#### LN-2075: A search that never backtracks, given a back-reference
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: R38, R100; LN-1834

`find_compiled` and `matches_compiled` can't run a back-reference.
Options: (a) as built: a stop, L1061, as an index outside an array is;
and L1060 on the VM if a program's bytes were changed (L1226 makes that
impossible in checked code); (b) null, as no match, which would be a
wrong answer; (c) LN-2070's (c), a compile error. Recommended: (c) if a
second type is wanted, else (a).

#### LN-2076: A byte from 128 up in bytes searched
- Status: decision needed (built as (a), 0d1e8d9)
- Source: building LN-1836, 2026-12-30
- Rules: LN-246, LN-1838

Searching bytes (LN-1838's (2)) meets bytes a pattern can't name. GNU in
the C locale takes every byte as a character. Options: (a) as built: a
byte from 128 up matches `.` and a negated bracket expression (`[^a]`,
`[^[:alpha:]]`), never a character or a bracket expression that lists
characters, as in GNU's C locale, on the VM and natively; (b) it matches
only `.`; (c) it matches nothing. Recommended: (a): it gives GNU's
answers. Before (a), the native search read a byte from 128 up as an
index into the set and went past the instruction; the VM said no match.

#### LN-2077: An `else if` chain that repeats a condition isn't flagged
- Status: open
- Source: building `expr :`, 2026-12-30
- Rules: R19

A slip while editing `expr` left two arms with the same condition,
`error__pattern_error == UNCLOSED_GROUP__PATTERN_ERROR`; the second could
never run, and only the wrong message in a test showed it. GCC's
`-Wduplicated-cond` and Clippy's `ifs_same_cond` flag the same
condition twice in one chain. Expected: a warning on an `else if` whose
condition is the same expression as an earlier arm's, with no store
between.

#### LN-2078: A library's comments aren't seen by the checks that want one
- Status: open
- Source: building LN-1836, 2026-12-30
- Rules: R19; LN-1836

The checker keeps the comment lines of the main file only, so in Lane
library code that stage 0 adds (`regex/compiler.lane`) an `else` arm
that only leaves, with a comment saying why, is still L0210. The
compiler's arms do something instead. Expected: comment lines kept per
file, so library code follows the same rules as a program.

#### LN-2079: `expr` stays a hand-read command line
- Status: decision needed (built as (a), a776058)
- Source: building `expr :`, 2026-12-30
- Rules: LN-163, LN-1862

A declared `command` with no options reads every word raw (LN-1862), but
GNU's `expr` takes `--help`, `--version` and a first `--`, and with any
option declared a word such as `-5` or `-` would be read as an option.
Options: (a) as built: `expr` keeps its own reading of the words; (b) a
command declaration that takes only long options, and only when one is
the sole word. Recommended: (a): `expr` is the only tool that needs it.

#### LN-2080: What `expr :` still refuses that GNU takes
- Status: open
- Source: building `expr :`, 2026-12-30
- Rules: LN-1833, LN-180

`expr` refuses, with exit status 3 and a message, patterns GNU takes:
GNU's `\+`, `\?`, `\|` and `\w`; `a**` and `\{1\}` first; a `\}` alone; a
range from a higher byte to a lower (`[z-a]`, GNU's matches nothing);
an interval with no least count (`\{,2\}`) or above 255 (GNU's limit is
32767); more than 9 groups; a byte beyond 7-bit ASCII in the pattern;
and a back-reference search over 1048576 steps. Each is a documented
limit in `compare.sh`. Expected: LN-1833's answer decides the first
ones; the others are static limits.

#### LN-2081: A declared command's usage error lacks a tool's own usage line
- Status: open
- Source: building `grep`, 2026-12-30
- Rules: LN-198, LN-1854

GNU's `grep` writes "Usage: grep [OPTION]... PATTERNS [FILE]..." between
"grep: invalid option -- 'Q'" and "Try 'grep --help' ...", for an
unknown option, an unknown long option, and an option missing its
value. A declared command writes only the first and the last, so the
three cases in `compare.sh` are documented limits. And GNU's `grep -m x`
says "grep: invalid max count", where a command's `invalid` message is
always followed by the word, "grep: invalid max count: 'x'" (as GNU's
`head` writes it). Expected: a command's `usage` line, written after
the error where the tool's GNU original writes it, and an `invalid`
message that can leave the word out (LN-1854's `write_usage_error`
covers the program's own usage errors, not these).

#### LN-2082: Several compiled patterns take a static slot each
- Status: decision needed (built as (a), 21c5e0c)
- Source: building `grep`, 2026-12-30
- Rules: R5; LN-2074

`grep -e A -e B` or a pattern with newlines is several patterns; GNU
joins them into one automaton. Each `compiled_pattern` is 128 KiB, so
`grep` holds 8 in an array of `pattern_result`s (1 MiB), and a ninth
is a documented limit. Options: (a) as built: a fixed number of
patterns, each compiled alone; (b) the run-time compilers take a list
of patterns and give one program, the alternatives of all of them,
within the one capacity (as GNU's `grep` does), with each pattern's
groups kept apart; (c) a capacity declared at the variable (LN-1836's
(b)), so small patterns take less. Recommended: (b) when `grep -f` is
built: a file of a hundred short patterns fits one program of 4096
instructions, never a hundred slots.

#### LN-2083: A short pattern compiled alone fails the range checks
- Status: fixed (8eca94b)
- Source: building LN-1838's search from a position, 2026-12-30
- Rules: LN-1836, LN-980

`constant R__PATTERN_RESULT := compile_extended("^a");`, alone in a
program, was refused with L0724 inside the run-time compiler: for a
text of 2 or 3 bytes the range checks see that the code reading a
class name (`[[:alpha:]]`) can't be reached, and its length comes out
always below 0, "always outside" the range of the parameter it is
passed to. A program that compiles several patterns, or one read when
running, never showed it, since the checks then join the lengths.
Fixed: the length is `maximum(..., 0)`, which it always is when the
code runs; a test compiles every short pattern alone with each
compiler. Expected: no other "always outside" in code that can't be
reached.

#### LN-2084: `grep -w` lets `$` match where the line was cut
- Status: fixed (f2ca416)
- Source: building `grep -w`, 2026-12-30
- Rules: LN-1838

GNU's `grep -w` tries a match that isn't a whole word again, shorter at
the same start, by matching in the line cut just before the match's
end, with `$` told not to match at the cut (`not_eol`). Lane's
`grep` cuts the line with a view, where `$` does match at the cut. So
`grep -wE 'ab$|ab-'` selects the line `ab-x`: `ab-` is followed by a
letter, and in the cut line `ab` matches `ab$`, followed by `-`. GNU
selects nothing. Only a pattern with `$` inside an alternative or
group meets this. Expected: a search with an end, as Rust's
`Input::range` and RE2's `Match` take one, where `$` still matches
only at the text's end: `t.find_compiled_within(p, AT, END)`. Fixed:
`find_compiled_within` and `find_backtracking_compiled_within` cut the
search at `END`, where `$` matches only if it is the text's end (L1063
for an end outside), and `grep -w` tries its shorter match with them;
two cases in `compare.sh` check it against GNU's.

#### LN-2085: How a search starts from a position
- Status: decision needed (built as (a), 8eca94b; (c)'s end as a further method, `find_compiled_within`, f2ca416)
- Source: building LN-1838 (1), 2026-12-30
- Rules: LN-1836, LN-1838

`grep -o` and `sed`'s `s///g` search a line again after each match,
with `^` not matching at the new start. Built: (a) two methods,
`t.find_compiled_from(p, AT__INDEX_I)` and
`t.find_backtracking_compiled_from(p, BUDGET__COUNT_I, AT__INDEX_I)`,
the start last as in Rust's `find_at(haystack, start)`; positions stay
the text's own, so `^` matches only at `first`, `$` only past `last`,
and the match's `at__index_i` needs no adding. A start past one beyond
`last` stops the program (L1062). Options: (a) as built; (b) the start
as an optional argument of `find_compiled` (no new name, but Lane has
no optional arguments); (c) a search over a span with an end too, as
Rust's `Input::range` (LN-2084 needs one); (d) GNU's flags: a view
plus `not_bol`, where `^` is a flag of the call and positions are the
view's. Example: `line__byte.find_compiled_from(p, first + 4__count_i)`
on `abcab` with `^ab` finds nothing, where the view `line__byte[first +
4__count_i .. last]` would find `ab`. Recommended: (a) now, and (c)'s
end as a further method when `sed` or `grep -w` needs it.

#### LN-2086: Who keeps the rule after an empty match
- Status: decision needed (built as (a), 8eca94b)
- Source: building LN-1838 (1), 2026-12-30
- Rules: LN-1838

A search on from a match's end finds the same empty match forever
unless the caller moves one further. GNU's `grep -o` searches on from
one past an empty match; GNU's `sed` `s/x*/-/g` also skips an empty
match right at the end of the one before (`abc` gives `-a-b-c-`).
Rust's `find_iter` and Go's `FindAll` build the second rule in. Built:
(a) the caller's loop keeps it, as `grep -o` does, and the design notes
say how. Options: (a) as built; (b) a method giving each match in turn,
with the rule built in (an iterator, `for m in t.matches_of(p)`),
which Lane's loops don't take yet. Example: `grep -o 'x*'` on `axb`
finds the empty match at 0 and searches on from 1, writes the `x` at 1
and searches on from 2, finds the empty match at 2 and searches on
from 3, where the empty match at the end stops it. Recommended: (a)
until Lane has iterators.

#### LN-2087: How a pattern is compiled ignoring case
- Status: decision needed (built as (a), b65f514)
- Source: building LN-1838 (4), 2026-12-30
- Rules: LN-1836, LN-1838

`grep -i` wrote each letter of a pattern as both cases before compiling,
so a back-reference still matched its group's own case: `grep -i
'\(a\)\1'` missed `aA`, which GNU's matches. Built: (a) four more
compilers, `compile_basic_ignoring_case(p)` and the like, whose program
is folded: a letter is a set of both cases, a bracket expression takes
the other case of each letter, a negated one keeps out a letter unless
it named both cases, and a back-reference compares in either case.
`grep -i` and `sed`'s `I` flag use them. Options: (a) as built, a name
for each; (b) a second argument, `compile_basic(p, IGNORING_CASE)`, as
GNU's `regcomp` takes `REG_ICASE` (one name, but arity checks become
per-compiler); (c) `(?i)` inside the pattern, as RE2, Rust and Go take
it (not POSIX syntax, and a pattern from a user could switch it). Example:
`compile_backtracking_basic_ignoring_case("\\(a\\)\\1")` matches `xaAy`
at 1 for 2. Recommended: (a) while there is one flag; (b) once a second
(`REG_NEWLINE`, LN-1838's (3)) is wanted.

#### LN-2088: The checker's time grows much faster than a procedure
- Status: open
- Source: building `sed`, 2026-12-30
- Rules: LN-980

`sed`'s first draft was one procedure of about 900 lines, with the
parser and the line loop nested inside its main loop and four calls of
the run-time compilers. `lane check` ran for more than 4 minutes and was
stopped. The same code split into 20 functions and procedures, with the
compilers called from one function, checks in about 6 seconds. Each
call of a run-time compiler adds the compiler's own checks again, and
the range checks seem to revisit a loop's body for each loop around it.
A safety-critical program is often one long state machine, so a writer
can't always split it. Expected: checking time close to linear in a
procedure's size and its nesting, and the run-time compiler checked once
per program, not once per call.

#### LN-2089: What `sed` refuses, and what it would take
- Status: open (built: a7926ab)
- Source: building LN-1838 (5), 2026-12-30
- Rules: LN-1838, LN-2081

The minimal `sed` (`projects/coreutils/sed.lane`) runs `s p d q = N`,
addresses (a line number, `$`, `/RE/`, `0,/RE/`, ranges, `!`), `-n`,
`-e`, `-E`. It refuses, with a message and exit status 1: blocks (`{`
and `}`), branches (`b t T :`), the hold space (`h H g G x`), `a i c y
l n D P r w R W e F z`, the `s` flags `w e M`, GNU's address forms
(`first~step`, `addr,+N`, `addr,~N`, refused as an unknown command), and
GNU's case conversions in a replacement (`\U \L \u \l
\E`). Its command refuses GNU's options `-i -f -s -z -u -l -b --posix
--debug --sandbox --follow-symlinks` as "not supported yet" (LN-2142).
It holds a line of up to 65536 bytes, 64 commands and 8 patterns. GNU's usage on no script and after an unknown option is the
whole help text; `sed` writes its first line (LN-2081). Expected, in
order of use in scripts: blocks and `n`, the hold space, `y`, branches,
`a i c`, then `-i`, which writes a file in place. `M` needs LN-1838's
(3), `REG_NEWLINE`; without it `.` already matches a newline after `N`,
as GNU's does.

#### LN-2180: A program can't remove a file
- Status: decision needed (built as (a), ca4bc24)
- Source: building `csplit`, 2026-12-30
- Rules: LN-1838

GNU's `csplit` writes each piece's file as it cuts, and when a later
pattern fails (`csplit f /x/`: "match not found") it removes the files
it made, unless `-k`. Lane has `create_file` but no `remove_file`, so
Lane's `csplit` cuts all of its input first, in static memory, and
makes the files only when the cutting succeeded or `-k` was given. The
sizes and messages are the same, and so are the files left; the cost is
the input held at once (16 MiB) where GNU's streams it. `sed -i` meets
a like need (LN-2089). Options: (a) as built, cut first;
(b) `remove_file(path)`, giving a `file_error` as `create_file` does,
as C's `remove` and Rust's `std::fs::remove_file`; (c) a file made
under a temporary name and renamed into place when it is complete
(`rename`), which `sed -i` needs anyway. Example: `csplit big.log
'/^ERROR/' '{*}'` on a 100 MiB log is refused today; with (b) it would
stream. Recommended: (b) and (c) together, each as a procedure with a
`file_error` result, when a tool next needs them. GNU's `-b FORMAT`
(a `printf` format for the number) and `--suppress-matched` are also
refused for now, as "not supported yet" (LN-2142).

## FPGA phase 2 build

Found while building the second phase of direct FPGA synthesis (LN-1805,
LN-1807, LN-1808, design notes 13.12,
[proposal](proposals/fpga-synthesis.md)), 2026-12-30.

#### LN-2050: How an array reaches the FPGA module's ports
- Status: decision needed (built as (a), 2e7a1a1)
- Source: building LN-1805, 2026-12-30
- Rules: LN-890, LN-1802

An array parameter or result of the top function needs a port. As
built, it is a memory inside the module with a memory-style port, the
way a block RAM is wired: a parameter `xs__count_i` of 4 elements has
`xs__count_i__address` (2 bits), `xs__count_i__data` and
`xs__count_i__write__flag`, and is loaded one element a clock cycle
before `start__flag` (a write while the machine is busy is ignored); a
result has `doubled__count_i__address` in and `doubled__count_i__data`
out, read after `done__flag`. Options: (a) as built, the shape of Vitis
HLS's `ap_memory` port and of an Avalon-MM slave's `address`,
`writedata` and `write`; (b) one port per element (`xs__count_i_e0` to
`_e3`), as Clash flattens a `Vec`: simplest for 4 elements, unworkable
for 1,000; (c) AXI4-Stream (`tvalid`, `tready`, `tdata`, `tlast`), the
elements in order, as Vitis HLS's `axis` port: it plugs into vendor DMA
but gives no random access to the result. Example: `function
doubled__count_i(xs__count_i[] range 0 .. 9__count_i)` with `--
requires xs__count_i.capacity() == 4__count_i;` loads in 4 cycles, runs
in 5, and its result is read in 4. Recommended: (a), with a generated
AXI4-Stream or AXI4-Lite wrapper later, as LN-1802 recommends for the
handshake.

#### LN-2051: The IR doesn't carry a parameter's required size or a record field's range
- Status: open
- Source: building LN-1805, 2026-12-30
- Rules: LN-322, LN-890

The FPGA target reads the IR (13.11), but two facts its ports need are
not in it: an array parameter's size, which Lane writes as `--
requires xs__count_i.capacity() == 4__count_i;` (a parameter is always
`[]`, R75), and a record field's declared range (`x__count_i range 0 ..
99__count_i;`), which sets the field's port width. `lane fpga` reads
both from the typed tree. A stage 1 compiler writing IR would get the
rest of the FPGA target with no work of its own, but not these.
Expected: the IR's record types carry each field's range, and a
function's parameters carry the size a `requires` fixes.

#### LN-2052: How a record's fields are named at the ports
- Status: decision needed (built as (a), 2e7a1a1)
- Source: building LN-1805, 2026-12-30
- Rules: LN-890, R79

As built, a record parameter or result is a port per field, named
`<name>__<field>`: `p__point` gives `p__point__x__count_i` and
`p__point__y__count_i`, each at the width of its field's range, and a
result `moved__point` gives `moved__point__x__count_i`. Options: (a) as
built, joined by Lane's own double underscore, so the type is still
read from the end; (b) one underscore, `p__point_x__count_i`, as Chisel
and SpinalHDL flatten a bundle (`io_p_x`) and Vitis HLS a struct
(`p_x`), which reads as a different name; (c) a VHDL record type at the
port, once VHDL is written (LN-1804). Recommended: (a).

#### LN-2053: Which arrays become block RAM
- Status: decision needed (built as (a), bef651f)
- Source: building LN-1805, 2026-12-30
- Rules: LN-890

A local array, or an array parameter or result, of 64 elements or more
is block RAM; a smaller one is a register file. `lane fpga --ram-from
<n>` moves the line (`--ram-from 0`: never block RAM). Block RAM gives
one read and one write a clock cycle, and a read's value comes a cycle
later, so a loop reading it takes a cycle more a pass. Example:
`variable bins__count_i[bin: 100] := { all := 0 };` is one
`SB_RAM40_4K` on iCE40, not 100 registers. Options: (a) as built, a
size line with a flag to move it, as Yosys's own memory mapping
chooses by size; (b) only where the program asks, by a marker on the
declaration (as Vitis HLS's `#pragma HLS bind_storage` or Clash's
`blockRam`), so nothing changes without being written; (c) a line in
the bakery's target block, per project. Recommended: (c), with (b) for
the odd array, since the right line depends on the FPGA.

#### LN-2054: How a loop is asked to be unrolled
- Status: decision needed (built as (a), bef651f)
- Source: building LN-1805, 2026-12-30
- Rules: LN-890

Unrolling makes a loop logic for every pass in one clock cycle, with no
state: faster, and larger. It is never done unasked. As built, `lane
fpga --unroll loop_w` names the loop (or `--unroll all`), the header
lists each loop unrolled and its passes, and a loop whose passes the
widths can't bound to 4,096 is refused (L1208). Options: (a) as built,
a flag on the command; (b) a key in the bakery's target block,
`unroll: loop_w`, so the build is the same every time; (c) a marker in
the source, `-- unroll;` inside the loop, as Vitis HLS's `#pragma HLS
unroll` (Chisel unrolls every Scala loop, since it runs when the
circuit is built; Bluespec unrolls every static loop). Recommended:
(b): the source stays the same for every target, and the build is
written down.

#### LN-2055: How a division one bit a cycle is asked for
- Status: decision needed (built as (a), bef651f)
- Source: building LN-1807, 2026-12-30
- Rules: LN-890

A division by a variable is a whole combinational divider, finished in
a cycle. As built, `lane fpga --divider serial` makes every such
division a divider of one bit a cycle instead (restoring shift and
subtract on the magnitudes, then the rounding's fix-up), in states of
its own: `(a__count_i / b__count_i).round_toward_negative()` with `a`
in `-50 .. 50` takes 6 cycles more, and a division by zero still
raises `fault__flag`. Options: (a) as built, one flag for every
division; (b) a key in the bakery's target block; (c) chosen by a clock
target (LN-1808), as Vitis HLS picks a divider to meet its clock.
Recommended: (c) once a clock target exists, (b) until then.

#### LN-2056: How time reaches a program's tasks on an FPGA
- Status: decision needed (built as (a), 2feac8f)
- Source: building LN-1805, 2026-12-30
- Rules: LN-509, LN-890; related LN-500 to LN-506

A program's tasks are released by its clock (`clock:
release_microseconds`), counted in its unit. On a processor the kernel
reads a hardware timer; on an FPGA the circuit needs the unit as clock
cycles. As built, the module has an input `tick__flag`, set for one
clock cycle each unit (each microsecond), from a divider the board's
design supplies: a 100 MHz board sets it every 100 cycles. Each tick is
an instant, the first time 0, and a release is an enable on the one
clock, never a clock of its own (a derived clock is a known FPGA
hazard). Options: (a) as built, a tick input; (b) the clock's frequency
in the bakery's target block (`clock_hz: 100_000_000`), and the module
divides the clock itself: nothing to wire, but the module is built for
one board; (c) both, (b) with (a) as an override. Example: a task with
`every: 100__microseconds_i` is released every 100th tick, every 10,000
cycles at 100 MHz under (a) or (b). Vitis HLS has no time at all (a
process runs when its inputs are ready); Bluespec and Clash leave a
timer to the designer, as (a) does. Recommended: (c).

#### LN-2057: The tasks the FPGA target doesn't build yet
- Status: open (interrupts built, 6b76fa0; block RAM in a step and a record as a step's state, 07137d3; a record as a shared value or a channel's item, 38f3e21)
- Source: building LN-1805, 2026-12-30
- Rules: LN-500 to LN-512, LN-890

`lane fpga` with no `--top` builds periodic tasks, event tasks on a
channel, and interrupts (a handler started by `<task>__raise__flag`,
keeping its separation, a raise while one waits told to the health
step as on the VM, LN-507). A step may hold a block RAM (a local array
of 64 elements, its job's loop a few cycles a pass), and its state may
be a record of single values: a register a field, each starting at its
field of the `initial:` constant (`initial: START__TREND`), all taking
the step's results together when a job ends. A shared value may hold a
record of single values (`spot__spot_shared`): a shared value a field
(`spot__spot_shared__x__count_i`), all published by one job and seen
at its deadline together; a channel's item may be such a record too,
a FIFO register a field, its fields sent and taken together. It
refuses (L1209): a device register
(LN-561); a channel two tasks send on (the sends would need an order
within a cycle, which the VM gets from running jobs one at a time in
priority order, and the circuit runs them side by side; a shared value
has one writer in every build, L0856); an array as a step's state, a
shared value or an item; a record from outside; and `.dropped()` and
`received` (L1201). A deadline longer than the period, once on this
list, is refused by the checker in every build (L0863), so the FPGA
target never sees one. Expected: each built as the kernel would do it,
device registers next.

#### LN-2058: A job still running at the next tick isn't reported
- Status: fixed (`<task>__late__flag`, 6b76fa0)
- Source: building LN-1805, 2026-12-30
- Rules: LN-503, LN-508

The circuit gives the VM's results whenever each job ends within the
tick it started in: a job takes clock cycles, the VM's none. A job that
runs past its tick but within its budget is not an overrun, yet an
event task released by its sends starts an instant late, and its
`release_time()` differs from the VM's. Nothing reports it. Example: a
consumer with a loop of 10 passes, 12 cycles a job, and `tick__flag`
every 8 cycles. Expected: a `<task>__late__flag` output, or `lane fpga`
working out each step's longest job in cycles (its states are known)
and checking it against the cycles a tick, given as LN-2056 (b) would
give them.

When a job runs late, the circuit sets `<task>__late__flag` until
reset: at a tick, the task is still running, or released and not yet
started. The second option, working out each step's longest job in
cycles, waits on LN-2056 (b).

#### LN-2059: How the FPGA target reports timing
- Status: decision needed (built as (a), 6b76fa0; (b), the recommendation, built too at the coordinator's request, b35b788: `--report`, falling back to (a) when the tools aren't there)
- Source: building LN-1808, 2026-12-30
- Rules: LN-890; related LN-1808

The clock a design runs at is set by its deepest cycle, which only
place and route measures. As built, each module's header estimates the
deepest cycle's logic depth from the graph: a gate or multiplexer one
level, an adder one and one per 8 bits of carry, a multiplier two and
one per 4 bits, a divider a subtracter and a multiplexer a quotient bit.
It names the state: `// Logic depth, estimated: 24 level(s) at most, in
STATE_LINE31_AT47` for a 6-bit `gcd`, 11 with `--divider serial`.
Across six single functions it orders them as nextpnr 0.11 does
(design notes 13.12), but it gives no MHz and leaves out a task
system's top module. Options: (a) as built, a depth estimate;
(b) `lane fpga --report` runs Yosys and nextpnr when they are found and
prints the MHz and cells, for a chosen part; (c) a clock target
(`clock_hz` in the bakery's target block, LN-2056 (b)) with the
estimate scaled by a per-family delay a level, refusing a design that
misses it, the step before pipelining (LN-1808). Vitis HLS takes a
target clock and reports estimated timing from its own delay tables, as
(c) would; Clash, Chisel and SpinalHDL leave timing to the vendor tools,
as (a) and (b) do. Recommended: (b) now, (c) with pipelining.

#### LN-2060: How Lane's names are written in VHDL
- Status: decision needed (built as (a), e6e6747)
- Source: building LN-1804, 2026-12-30
- Rules: LN-890, LN-1804

Every Lane name has `__` before its unit (`speed__metres_i`), and a
VHDL basic identifier can't have two underscores together. As built,
`lane fpga --vhdl` writes each Lane name as an extended identifier,
`\speed__metres_i\`, so the ports have the same names as in the
Verilog and in the source; its own names (`node12`, `state`,
`STATE_LINE7_AT40`) are basic identifiers. Extended identifiers are
standard VHDL since 1993, and GHDL simulates and synthesizes them, but
some tools handle them badly: GHDL's own Verilog output writes
`\reset__flag\,` with no space, which Yosys can't read. Options: (a)
as built; (b) `__` written as `_` (`speed_metres_i`), refused where two
names would become one; (c) a spelled-out separator
(`speed_in_metres_i`). Clash, Chisel and SpinalHDL make every name a
basic identifier, as (b) does; Vitis HLS adds `ap_` names of its own.
Recommended: (a), as names are Lane's meaning, with (b) behind an
option if a vendor tool refuses them.

#### LN-2061: How a clock target is met
- Status: decision needed (built as (a), b35b788 and 310bff0)
- Source: building LN-1808, 2026-12-30
- Rules: LN-890, LN-1808; related LN-2055, LN-2059

`lane fpga --clock 50MHz` (or `20ns`) asks for a clock rate on a part
(`--part`, the iCE40 UP5K by default). As built: the logic depth
estimate (LN-2059) gives each cycle's delay as a fixed part and a part
a level, fitted to nextpnr (8 ns and 2.9 ns a level on the UP5K, 3 ns
and 1.2 ns on an ECP5), so 50 MHz allows 4 levels on the UP5K. Then:
when the deepest path is a divider, the divisions are made serial
(LN-2055); then, while a cycle is deeper than
allowed, it is split at half its levels, the values the second half
needs held in registers, each such pass a cycle longer; last, the
header and standard error say whether the estimate meets the target
and, if not, where the deepest path is and what takes it (`the loop at
line 31 (STATE_LINE31_AT47), and 21 of its levels are a division of a
7-bit value by a 7-bit value`). A design with no loop that misses gets
a clock, `start__flag` and `done__flag`, its answer a few cycles after
the start, as an HLS tool gives a function a latency; one that meets
keeps its combinational interface. Measured, `weighted` at
`--clock 50MHz` went from 35 to 67 MHz on the UP5K (89 to 153 MHz on
an ECP5); at `--clock 100MHz` the estimate said 59.9 MHz, a miss, and
nextpnr 61.8. The estimate is coarse all the same: the routing of a
small design varies, which `--report` shows. Options: (a) as built, by the estimate; (b) by place and route:
split, run nextpnr, and split again until the measured clock meets the
target, slow but exact; (c) only report, never change the design.
Vitis HLS schedules operations into cycles from delay tables to a
target clock, as (a) does more coarsely; Bluespec, Chisel and Clash
leave registers to the designer, as (c) does; Vivado and Quartus retime
registers after placement, as (b) would. Recommended: (a), with (b) as
`--clock ... --report` once it proves worth its time.

#### LN-2062: A task system as VHDL
- Status: fixed (b35b788)
- Source: building LN-1804, 2026-12-30
- Rules: LN-890, LN-1804, LN-2060

`lane fpga --vhdl` refused a program's task system (L1210). It now
writes the same circuit as VHDL-2008: each step an entity, the top an
entity that instantiates them, a FIFO's next items worked out in
variables in its clocked process (VHDL's signals in a process take
their value only after it). Every task test runs the VHDL in GHDL on
the gates' schedule and checks the same watched values at the same
instants and the same overran, late and fault flags. Synthesized
through GHDL and Yosys for an iCE40, the sensor and controller take
101 LUT4, 53 carries and 120 FFs, as the Verilog does; the producer and
consumer 293, 76 and 112, against 283, 73 and 112. L1210 is retired.

#### LN-2063: The regex linear-time test fails when the machine is busy
- Status: duplicate of LN-2171 (the same wall-time bounds failing under load; this entry adds the compiled pattern's test and `native::lldb_tests::lldb_runs_the_debugger_checks`, which the fix for LN-2171 covers too)
- Source: building LN-2061, 2026-12-30
- Rules: none

`regex::tests::a_pathological_pattern_runs_in_linear_time` times a
search of 2,000 characters and one of 20,000 and asks that the second
take under 40 times as long plus 50 ms. With five builds and nextpnr
runs sharing the machine, it failed once in a full `cargo test
--release` and passed when run again alone. Later, with more sessions
building, `regex::library_tests::a_compiled_pathological_pattern_runs_in_linear_time`
failed the same way, and `native::lldb_tests::lldb_runs_the_debugger_checks`
failed in a 20-minute suite; both passed alone. Expected: a check that
counts steps (the matcher's work) rather than wall time, or a margin
that holds under load.

## Declared commands, part 2

Found while building the rest of LN-1854 and the choices of LN-2121 to
LN-2125, and converting the coreutils tools they unblock, 2026-12-30.

#### LN-2140: Where a command reads options is one clause, `options`
- Status: decision needed (built as (a), 7fe660a)
- Source: building LN-2121 and LN-2124, 2026-12-30
- Rules: R1, R45; LN-1860, LN-2121, LN-2124

LN-2121 recommends a clause that stops option reading at the first
operand, and LN-2124 gives every command `--help`, which leaves `echo`
needing a way to read no options at all. As built, (a): one clause with
three values, at most once in a command:

    options anywhere;           // the default: GNU's getopt_long
    options before operands;    // tr: `tr o -d` reads `-d` as a set
    options none;               // echo: `echo --help` writes `--help`

`options none;` with an `option` or an `unsupported` block is L1247.
Options: (a) as built; (b) two separate words, `options_first;` and
`raw;`; (c) a flag for stopping at the first operand, with no options
kept implicit for a command that declares none, as before LN-2124.
Compared: getopt's `+` (or `POSIXLY_CORRECT`) stops at the first
operand; Python's `argparse` has `nargs=REMAINDER`; `clap` has
`trailing_var_arg` and `disable_help_flag`; Go's `flag` always stops at
the first operand. Recommended: (a): each way reads as one sentence, and
none is implicit.

#### LN-2141: Every command now has `--help` and `--version`
- Status: fixed (7fe660a)
- Source: building LN-2124, 2026-12-30
- Rules: R100; LN-1862, LN-2124

LN-2124 recommends (b), and it is built: a command with positional fields
and no options reads options too, so `--help`, `--version`, and a stray
`-x` are what GNU makes them (`cat -x` is `cat: invalid option -- 'x'`,
where it was a file named `-x`). LN-1862's raw reading is now `options
none;` (LN-2140). So `dirname --help`, `basename --help`, and `cat
--help` print a generated help, not GNU's text (no compare case holds
it), and their usage errors' "Try" line is true. A command with `options
none;` has no `--help`, and its usage errors have no "Try" line (`main:
missing operand` alone). A positional field may be `hidden;`, LN-2124
(c), left out of the usage line.

#### LN-2142: GNU's options not built yet are `unsupported`, by name
- Status: decision needed (built as (a), 7fe660a)
- Source: building LN-2123, 2026-12-30
- Rules: R100; LN-2123

LN-2123 (a) is built as a block of names, with a fixed message:

    unsupported {
        short "-z";
        long "--zero-terminated";
    }

so `comm -z` writes `comm: option -z is not supported yet` and `comm
--zero` writes `comm: option '--zero-terminated' is not supported yet`,
with the usage status and no "Try" line, as the tools wrote by hand. The
names take part in prefix matching, so `--qui` with `--quiet` and
`--quilt` is ambiguous, as in GNU. They are not in `--help`. The block
lists names only (L1248). Options: (a) as built; (b) an `unsupported
"..."` clause on an ordinary option, as LN-2123 wrote it, which gives the
record a field nothing reads; (c) a message per block. Compared: `clap`
and `argparse` have hidden arguments (`hide = true`, `help=SUPPRESS`)
that the program then refuses itself. Recommended: (a).

#### LN-2143: `bare`: a value that may be left off
- Status: decision needed (built as (a), 7fe660a)
- Source: building LN-1854, 2026-12-30
- Rules: R82; LN-243, LN-1854

As built, (a): `bare VALUE;` on an option with a value makes the value
optional, as getopt's optional arguments (`::` for a letter): `-w` alone
takes VALUE, `-w8` takes 8, `--width` alone takes VALUE, and `--width=8`
takes 8; the next word is never the value, so `-w 8` is `-w` and a
positional `8`, as in GNU's `od`. With a nullable field, absent is null
and bare is VALUE (`split --numeric-suffixes[=FROM]`). `--help` writes
`-w[N]` and `--width[=N]`, as GNU's help does. Options: (a) as built; (b)
bare takes the next word when it isn't an option, as `argparse`'s
`nargs="?"` does and GNU's tools don't; (c) a separate flag field for
"given bare". `clap`'s `num_args = 0..=1` with `default_missing_value` is
(a). Recommended: (a).

#### LN-2144: An option that must be given says its words, `missing`
- Status: decision needed (built as (a), 7fe660a)
- Source: building LN-1854, 2026-12-30
- Rules: R82, R100; LN-1854, L1243

As built, (a): an option with one value, no default, and not nullable is
required only with `missing "..."`, GNU's words for leaving it out:

    option list__option_value {
        short "-b";
        missing "you must specify a list of bytes, characters, or fields";
    }

Left out, it is `cut: you must specify ...` and the "Try" line, checked
after every option is read and before the positional words are counted.
Without `missing`, such an option is still L1243. `missing` on a flag, a
choice, a list, a positional field, or a field with a default or `_n` is
L1250. Options: (a) as built; (b) any option with no default and not
nullable is required, with a written message (`option '--list' is
required`); (c) a `required;` clause beside `missing`. Compared: `clap`'s
`required = true` and `argparse`'s `required=True` write their own
message; GNU's tools check by hand. Recommended: (a): the words are the
tool's own, and nothing is required by accident.

#### LN-2145: A character or a named text from the command line is ASCII
- Status: decision needed (built as (a), 7fe660a)
- Source: building LN-1854, 2026-12-30
- Rules: R100; LN-170, LN-1854

As built, (a): a `__character` field takes a word of exactly one byte, 0
to 127, else the `invalid` words (`main: the delimiter must be a single
character: 'ab'`); a field of a named text type (`type label is
text[8__count_i];`) takes a word of ASCII bytes, a longer one is a usage error
(`argument longer than 8 characters for --label`), and a byte past 127
gives the `invalid` words. Lane's text has no UTF-8 yet (LN-170).
Options: (a) as built; (b) a byte past 127 read as the character of that
code; (c) UTF-8 decoding once text has it. Compared: `clap` refuses
invalid UTF-8 unless the field is an `OsString`; GNU reads bytes.
Recommended: (a) until LN-170; a tool that takes any bytes declares a
word record instead.

#### LN-2146: Fixed-point values are still not built
- Status: open, in part: outcome options built (54a5d5f); fixed point is left
- Source: building LN-1854, 2026-12-30
- Rules: LN-1854, LN-182, LN-242

Outcome options are built as LN-242 (a) and the proposal's section 4.8
have them: an option whose type is an outcome, each member giving one
word and listing the options that give it, with `missing "..."` (GNU's
words when none is given, required) and `conflict "..."` (GNU's words
when a second is given; without it the last one wins). L1256 for misuse.

    option selection__cut_selection {
        conflict "only one type of list may be specified";
        missing "you must specify a list of bytes, characters, or fields";
        BYTES__CUT_SELECTION { short "-b"; long "--bytes"; placeholder "LIST"; }
        FIELDS__CUT_SELECTION { short "-f"; long "--fields"; placeholder "LIST"; }
    }

Left: fixed point (`_q`, which `sleep 0.5` would need; no coreutils tool
here reads one), still refused with L1241 when written. It waits on how
a decimal word is read into a type's `delta` (LN-182).

#### LN-2147: Ten more tools read `argument(k)` through common code
- Status: open, in part: 9 of the 10 declared (55461dc, 53ed612, 3b0e733); `b2sum` checks `-l` as GNU does, as it reads it, before a later bad option, which a declared command can't
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1850, LN-2120

LN-2120 lists 28 tools, but `common/encodings.lane` (`base32`, `base64`,
`basenc`) and `common/sums.lane` (`md5sum`, `sha1sum`, `sha224sum`,
`sha256sum`, `sha384sum`, `sha512sum`, `b2sum`) read the words with
`argument(k)` too: ten tools that LN-1850's count of 36 leaves out. Each
group shares one parser, so each would share one command shape. Until
they are converted, the built-ins stay.

#### LN-2148: `write_usage_error` is written once, with the first main procedure's name
- Status: open
- Source: building LN-1854, 2026-12-30
- Rules: LN-243, LN-1856

`write_usage_error(message)` is written by the compiler into a program
whose main procedure takes a command: it writes `PROGRAM: message` and,
when the command has `--help`, the "Try" line. It is one procedure, with
the program's name in it: the bakery's `program` name, else the first
main procedure's name before `__`. A file with two main procedures that
take commands, under different names, gets the first name in both.
Expected: each main procedure's own name, once the process gives the
program its name (LN-163).

#### LN-2149: The written parser's names could clash with a program's
- Status: fixed (ebadcc0)
- Source: converting `split`, 2026-12-30
- Rules: R28, R97; LN-198

The code a command writes had parameters and locals with plain names,
`letters__text`, `word__byte`, `program__text`, `message__text`, and
more. Names ignore case and may not shadow a global (L0607), so `split`'s
constant `LETTERS__TEXT` was refused at its main procedure, a line that
names neither. Fixed: every name the parser and its routines declare
starts with `command_`, as their routines' names already did, so a
program's own names never meet them. A test declares the old names as
constants.

#### LN-2150: A command with an error left `write_usage_error` undeclared
- Status: fixed (ebadcc0)
- Source: converting `pr`, 2026-12-30
- Rules: LN-2148

When a command's declaration had an error (L1242 for a bad name), no
main procedure was written for it, and neither was `write_usage_error`.
So each call in the program added a second error, L0605
"`write_usage_error` is not declared", that hid the first. Fixed: the
routine is written whenever a main procedure takes a command, so the
declaration's own error is the only one.

#### LN-2151: A control character in a default or `bare` value broke the parser
- Status: fixed (ebadcc0)
- Source: converting `pr`, 2026-12-30
- Rules: LN-211, LN-2143

`bare "\e";` (or a default holding a tab other than `\t`) was written
into the parser's code as the raw byte, which the lexer refuses, so the
build stopped with L1259, an internal error. Fixed: the parser writes
every escape the lexer reads (`\r`, `\a`, `\b`, `\e`, `\f`, `\v`, as
well as `\n`, `\t`, `\\`, and `\"`). Left: a recipe's text has no escape
for the byte 0, so `bare "\0";` can't be written; `pr` writes its own
value instead.

#### LN-2152: The command grammar had an LL(1) conflict
- Status: fixed (ebadcc0)
- Source: the grammar test, 2026-12-30
- Rules: R1; LN-2142

7fe660a added `unsupported { short "-z"; }` to grammar.md as a second
alternative that starts with `{`, beside `notes { "..."; }`, so the
grammar was no longer LL(1), and `tests/grammar.rs` failed (it wasn't run
before that commit). Fixed: one alternative, `"{" { text_literal ";" |
name text_literal ";" } "}"`; the checker tells a `notes` line from an
`unsupported` name, as it tells the other clauses apart.

#### LN-2153: A word longer than 65,536 bytes stops every declared tool
- Status: open
- Source: converting `tr`, `seq`, and `printf`, 2026-12-30
- Rules: R45; LN-1850, LN-1859

The written parser reads each word with `argument(k)`, which stops with
L1011 for a word longer than 65,536 bytes. So `tr`, `seq`, and every
other declared tool now stop with a run-time error where GNU takes the
word, and where a declared word that is too long gets a usage error
("argument longer than 4096 bytes for -d") only up to that size.
Options: (a) as now; (b) a built-in only the written parser can call that
gives a word's length, so any longer word is the usage error (LN-1850
already wants the parser to have built-ins of its own); (c) raise
`argument`'s limit. Recommended: (b).

#### LN-2154: A choice option may take a value that names a member
- Status: decision needed (built as (a), ebadcc0)
- Source: converting `numfmt`, 2026-12-30
- Rules: LN-1854, LN-241

`numfmt --to=si`, `--from`, `--round`, and `--invalid` take a word from a
fixed list, read by GNU's `argmatch`: the word itself, else the start of
one entry (`--to=iec-` is `iec-i`; `--to=i` is ambiguous). GNU checks it
as the option is read, so `numfmt --to=x --bogus 1` reports `--to`, not
`--bogus` (case `numfmt_order`); a word the program checks after parsing
can't. As built, (a): a choice option with names of its own, whose
members list the words that name them:

    option to__scale {
        long "--to";
        placeholder "UNIT";
        default NONE__SCALE;
        NONE__SCALE { value "none"; }
        SI__SCALE { value "si"; short "-k"; }
    }

A member may also have options of its own, as `ls -l` is
`--format=long`; the last one given wins. A bad word is GNU's report,
"invalid argument 'x' for '--to'" or "ambiguous argument", "Valid
arguments are:" and the words, a member's words on one line, and the Try
line. Misuse is L1253. Options: (a) as built; (b) a word option and a
check in the program, as before (loses `numfmt_order`); (c) a separate
`values { "si" SI__SCALE; }` block. Compared: `argparse` has
`choices=[...]`, checked as read ("invalid choice"); `clap` has
`value_parser` and `ValueEnum`; Go's `flag` and GNAT's `Command_Line`
leave it to the program. Recommended: (a): the words sit with the
member they choose, as a member's options do.

#### LN-2155: Options that add a word of their own to a list, `adds`
- Status: decision needed (built as (a), ebadcc0)
- Source: converting `od`, 2026-12-30
- Rules: LN-1854

GNU's `od -x` is `od -t x2`, and the formats are written in the order
given, letters and `-t` together (`od -x -c` differs from `od -c -x`).
Separate flags and a list lose that order. As built, (a): on a list of
words, `adds "x2" { short "-x"; }` makes `-x` add `x2` to the list, in
order with the option's own values; `--help` writes "same as -t x2"
unless the block has a `help`. Misuse is L1254. Options: (a) as built;
(b) each letter a member of a choice with its word, which keeps only the
last; (c) leave `od` on `argument(k)`. Compared: `argparse`'s
`action="append_const"` with a shared `dest` is exactly this; `clap` and
Go's `flag` leave it to the program. Recommended: (a).

#### LN-2156: An option with only `obsolete` has no name
- Status: fixed (ebadcc0)
- Source: converting `split` and `fmt`, 2026-12-30
- Rules: LN-1861

GNU's `split -3` and `fmt -72` are older forms of `-l 3` and `-w 72`
that GNU treats apart from the option (`fmt -s7` is refused, `-w` is
not). Each needed an option of its own, and an option needed a name, so
both tools named it `-0`, which `--help` then listed. Fixed: an option
with `obsolete` and no `short` or `long` is read only as `-5`, and
`--help` writes it as GNU does, `-WIDTH` (its placeholder).

#### LN-2157: The order of two different options, and `argument(k)` in declared tools
- Status: decision needed (built as (b), 7090bf3, two `chooses` on one option refused 4672554; `join`, `fmt`, and `pr` still read words, (c) not built)
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1850, LN-2120

A record keeps each option's last value, not which of two options came
last. Where GNU cares, a tool couldn't be declared, or read the words
again:
- `tail`: `-n 5 -c 3` counts bytes, `-c 3 -n 5` lines (declared with (b),
  b39d47e; it still reads `argument(0)` for the older `+3` and `-3c`
  forms, which count only as the first word).
- `md5sum` and the other digests: `-t --tag` works, `--tag -t` is an
  error (with (b), 3b0e733, they no longer read the words again).
- `unexpand`: `-t` and the older `-N` add stops to one list in order, and
  only `-t` implies `-a`; GNU also carries digits across words (`-1 -2`
  is 12), so it is not converted.
- `od`: GNU's error names `-w` or `--width` as given; od.lane looks.
- `join`: GNU's "missing operand after 'X'" names the last word, which
  can be an option; join.lane reads it with `argument`.
- `fmt`: the older `-WIDTH` counts only as the first word; fmt.lane
  checks `argument(0)`.
- `pr`: a `+FIRST_PAGE` operand counts only before `--`; pr.lane looks for
  the `--`.
Options: (a) as now; (b) an option that also chooses a member of
another choice field when given (`--tag` choosing `BINARY__SUM_MODE`,
`-c` choosing `BYTES__TAIL_UNIT`), so the last one given wins; (c) a
field that holds the position of an option's last word. As built, (b):

    option unit__tail_unit { default LINES__TAIL_UNIT; }
    option lines__tail_words { short "-n"; chooses LINES__TAIL_UNIT; }
    option bytes__tail_words { short "-c"; chooses BYTES__TAIL_UNIT; }

The member belongs to one choice option of the command, which then needs
no options of its own; misuse is L1255. Compared: `getopt_long` callers
set two variables in one `case`; `argparse` needs a custom `Action`;
`clap` has `overrides_with`, which forgets the other value. Recommended:
(b) for the first three; the rest need the words' positions, (c).

#### LN-2158: What changed in the converted tools where no compare case looks
- Status: open, in part (`cut` 16d473b, `nl` 26f1bf7, and `join` 21bd981 fixed as (b))
- Source: converting coreutils to declared commands, 2026-12-30
- Rules: LN-1859, LN-2120

Every case of `tests/compare.sh` still matches GNU. What changed where no
case looks, tool by tool:
- All: `--help` and `--version` now work; a word is at most its record's
  size (4096 bytes for a file name), and a list at most its count (1024
  files), each past that a usage error; the parser reports an unknown
  option before any value the program checks, so with two errors the one
  reported can differ from GNU's (`sort -k0 -x` reports `-x`).
- `echo`: at most 1024 words of 4096 bytes. `yes`: at most 256 words,
  each at most 16,384 bytes. `paste -s`: at most 1024 files (was 4096).
- `tr`: a set longer than 65,536 bytes stops with L1011 (LN-2153).
- `fold`: `-w0 -w5` is taken (GNU too), and a width out of range lacks
  GNU's ": Numerical result out of range".
- `cut`: the lists are one outcome option (LN-2146), so a second list is
  GNU's "only one list may be specified" (16d473b); with no list, `-d ab`
  now says GNU's missing-list message, where GNU names the bad delimiter
  first.
- `nl`: each of `-b`, `-h`, `-f`, `-w`, and `-n` is a small list, so
  every value given is checked and `nl -b x -b a` stops as GNU does
  (26f1bf7); more than its count is a usage error.
- `split`: `-3a5` is refused ("option -a after digits is not supported
  yet"); `-3d -x` gives decimal suffixes, GNU hex.
- `join`: `-1`, `-2`, and `-j` choose which came last (LN-2157), so
  `-2 2 -j 1` says GNU's "incompatible join fields 1, 0" (21bd981).
- `sort`, `nl`, `factor`: declare `-0` as `unsupported` so that `-5` is
  an invalid option as in GNU, not an operand (LN-1861); `-0` itself now
  says "not supported yet".
- `seq`: `-.5` is "invalid option -- '.'" (GNU takes it; Lane has no
  decimals yet, LN-182).
- `wc`: more than 1024 files is an error (the rest were ignored before).
- `od`: each letter's word starts with a newline (`"\nx2"`), so od.lane
  can tell a letter from `-t`; so `-t $'\nx2'` is taken as `-x`. Several
  faults on one line: unknown options first, then `-A`, `-w`, `-t`.
- `numfmt`: `--padding`, `--field`, `--from-unit`, and the other values
  but the four choices are checked after the line is read, so
  `--from-unit=x --bogus` reports `--bogus`; only the last `--padding` is
  checked; `---debug` is unrecognized (a declared long name has two
  dashes).
- `tail`: `-f`, `-F`, `-s`, `-z` say "option -f is not supported yet";
  the hidden `---disable-inotify` is unknown; `--help` lists `-NUM`,
  `-l`, `-b`.
Options: (a) keep these, each listed in the tool's README row; (b) fix
each in the tool or the command. Recommended: (b) for `cut`, `nl`, and
`join` (built), (a) for the rest.

#### LN-2159: `printf`, `test`, and `[` need words without a size
- Status: open
- Source: converting `printf`, `test`, and `[`, 2026-12-30
- Rules: LN-1852, LN-2126

These take every word as it is (`options none;` would read them), but
any number of words of any length: `test_deep` gives 16,391 words, and
`printf_long_argument` a word of 65,536 bytes. A declared list is a
record of fixed size (1024 words of 4096 bytes is 4 MB), so these stay on
`argument(k)`. Options: (a) as now; (b) a positional list that is a view
of the process's words, with no copy and no limit, as LN-1852 (b)
proposes. Recommended: (b).

## Decided features build, 2026-12-30

Found while building six features the owner had decided (LN-1481,
LN-1346, LN-1334, LN-006's module-qualified names, LN-1340 and LN-1400),
2026-12-30.

#### LN-2200: The options `--checks` replaced are refused, not kept as other spellings
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1334, 2026-12-30
- Rules: R27, R115; LN-1334, LN-1129

As built, `--proven`, `--keep-checks` and `--audit-checks` are usage
errors (exit 64) whose message gives the new spelling: `lane build
day01.lane --proven` stops with "`--proven` is now `--checks none`".
Options: (a) as built: one way to say it, and a script that uses an old
one fails at once and says what to write; (b) keep the old ones as quiet
other spellings; (c) accept them with a warning for a while, then
refuse them. GCC keeps old flags as aliases for years; Cargo warns of a
deprecated flag and later removes it; Lane has no outside users to break
yet. Recommended: (a).

#### LN-2201: Which commands take which values of `--checks`
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1334, 2026-12-30
- Rules: R115; LN-1334

As built, `lane build` and `lane fpga` take all three values. `lane
check` and `lane timing` take all three too, with `all` the same as
`needed` there, since they build and run nothing. `lane run` and `lane
ir` take `needed` and `all`; `none` is a usage error saying that a
proven build is one `lane check --checks none` or `lane build --checks
none` makes. Options: (a) as built; (b) `lane run --checks none` checks
the program as a proven build would, refuses it if a check is unproven,
and otherwise runs it (and `lane ir --checks none` writes the IR a
proven build lowers, with no code for proof lines); (c) refuse `all` on
`check` and `timing`, where it changes nothing. Example: `lane run
day01.lane --checks none` today stops with "`lane run --checks none`: a
proven build is one ...". Recommended: (a) now, (b) when a proven
program's IR is worth running on the VM.

#### LN-2202: Natively, `--checks all` doesn't report a proved check that fails as a bug in `lane`
- Status: open
- Source: building LN-1334, 2026-12-30
- Rules: R100, R115, L1090; LN-1334

LN-1334 says `all` reports a proven check that fires as a bug in `lane`
(L1090). On the VM (`lane run --checks all`, and the debugger's two
settings, LN-2203) it does: every check is kept, and a failure where the
ranges proved the check is L1090. Natively (`lane build --checks all`)
every check is kept too, but a failure reports its own code (L1009,
L1001, ...), since the IR records each check as kept without its proof.
To build: record the proof beside a kept check in the IR (`kept
"proof"`, read back by `ir/read.rs`), and give a native failure at such a
site L1090's message. Not built here, to keep this build out of native
code and the IR text, which the ARM, WebAssembly and stage 1 work share.

#### LN-2203: The debugger keeps two settings for what `--checks all` does
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1334, 2026-12-30
- Rules: LN-1334, LN-1595

`lane debug`'s launch takes `keepChecks` and `auditChecks` (LN-1595),
and the VS Code extension's settings name them. As built, they stay, and
`lane help` says `--checks all` turns on both. Options: (a) as built;
(b) one launch setting, `"checks": "needed"` or `"all"`, as the command
line has, with the two retired. Example: a `launch.json` with `"checks":
"all"`. Recommended: (b), in the editors' next change.

#### LN-2204: `lane units` says when a `to_float` is exact, not whether this one is
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1346, 2026-12-30
- Rules: R25; LN-1346, LN-923

As built, a `to_float` of a value with a binary delta is listed as
"exact while its steps fit 53 bits (24 at binary32), else rounded to
the nearest binary64, ties to even", and one with a decimal delta as
"rounded once to the nearest binary64, ties to even (a decimal delta)",
from the delta alone. Options: (a) as built; (b) work it out from the
value's range: `range -10.0 .. 10.0 delta 1/256` has at most 5_121
steps, so its `to_float` is "exact"; (c) both, the condition and the
verdict. A decimal delta's value can still be exact (0.5 at delta 0.1),
which (b) would say for a constant. Recommended: (b), once the ranges are
at hand where `lane units` runs.

#### LN-2205: Stage 1's lexer doesn't warn of a keyword's case
- Status: open
- Source: building LN-1481, 2026-12-30
- Rules: R28, R93; LN-1481

L1380 is in stage 0's lexer only: stage 1's lexer (`language/stage1/`)
reads `True` as `true` with no warning. Left for the stage 1 work, which
is being built at the same time.

#### LN-2206: What a module-qualified name may reach
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-006, 2026-12-30
- Rules: R26, R119; LN-006, LN-668

As built, `parsing::f(x)` is allowed only for an item the file's `use`
line for `parsing` lists, by its name in the file (its new name after
`as`); the path is optional, and means nothing the name alone doesn't.
Options: (a) as built: the item list stays the one way a name enters a
file, and the path is a reminder of where it comes from; (b) a `use`
line may name a module with no list, `use local common::parsing;`, and
then any public item is reached only qualified, `parsing::f(x)`, as
Rust and Ada do; (c) as (a), but once a file qualifies an item it must
qualify it everywhere. Example: with `use local common::parsing {
digit_value__count_i };`, (a) takes both `digit_value__count_i("7")`
and `parsing::digit_value__count_i("7")`, and refuses
`parsing::greet()` (L1383). (b) would give R26's "every item listed" an
exception. Recommended: (a).

#### LN-2207: A hole takes no module path
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-006, 2026-12-30
- Rules: R21; LN-006, LN-1240

A hole names a value by its name, a call or an element (`{f(x)}`,
LN-1240), and a hole's first colon outside brackets starts its format's
name (`{total__count_i:money}`). As built, `{parsing::f(x)}` isn't read
as a qualified call: the colon is taken as a format's start, and the
error is about the format. Options: (a) as built: a hole takes the name
alone; (b) read `::` in a hole as a path, so the first single colon
starts the format; (c) as (a), with an error of its own that says to
write the name alone. Example: `write_output("{parsing::DIGIT_LIMIT__COUNT_I}\n");`.
Recommended: (c) now, (b) if programs want it.

#### LN-2208: Stage 1 reads `::` as one symbol, and names qualified by their module
- Status: fixed (a055465)
- Source: building LN-006, 2026-12-30
- Rules: R26; LN-006

Stage 0's lexer reads `::` written with no space as one symbol, and the
grammar says so (`ModulePath`, `BakeryName`, `QualifiedName`). Stage 1
now does the same: its lexer gives one `::` token, `use local
common::bytes { ... };` takes it (`: :`, with a space, is L0300 as in
stage 0), and `parsing::f(x)` is read as stage 0 reads it, keeping the
item's name, with a call or an element placed where the path starts.
16 tests (`tests/syntax/qualified_*.lane`, `use_path_*.lane`) list the
same tree or first error in both. No file in the repository writes a
qualified name in an expression yet; `use` lines with `::` are in most.

#### LN-2209: Messages about a file that renames a type name the type by its own name
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1340, 2026-12-30
- Rules: R119; LN-1340

As built, a file that renames a type is mapped back to the type's own
name before it is checked (LN-1340), so a message about it names the
type by its own name: after `use local common::shapes { shape as form
};`, a mistake in `x__form := 3__count_i;` says `x__shape`, while the
line shown under it says `x__form`. Options: (a) as built: one name for
one type in every message, the module's; (b) map the names in a
message back to the file's new names before it is shown; (c) both,
"`x__form` (`x__shape`)". Rust's messages name a renamed type by its
path (`a::TextSpan`), not by the `as` name. Recommended: (c), the
message's own words for the file, and the type's own name beside them.

#### LN-2210: A module's `.liner` names a type its body renames by the type's own name
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1340, 2026-12-30
- Rules: R43; LN-1340, LN-664

A `.liner` has no `use` lines, so when a module's body renames a type
it imports (`use local common::shapes { shape as form };`), the
signatures its `.liner` repeats name the type by its own name
(`function area__count_i(f__shape);`), while the body writes
`area__count_i(f__form)`; the two match once the body is mapped back.
Options: (a) as built; (b) let the `.liner` take its body's renames,
so both say `f__form`; (c) refuse a rename in a module body whose
`.liner` names the type. Recommended: (a): a `.liner` is read by
importers, who see the module's own names.

#### LN-2211: A named fixed-point number's delta counts the zeros written after its point
- Status: decision needed (built as (a), 65e7cec)
- Source: building LN-1400, 2026-12-30
- Rules: R108; LN-1400, LN-108

LN-1400 gives a named fixed-point number in a product the delta its
digits give. As built, every digit written after the point counts:
`2.5__volts_q` is at delta 0.1 and `2.50__volts_q` at delta 0.01, so
the product with `i__amperes_q` at delta 0.001 is at delta 0.000_1 or
0.000_01, and it rounds where it is stored either way. Options: (a) as
built: the digits say the precision meant, as a measured value's
trailing zeros do; (b) the coarsest delta that holds the value
(`2.50` is at delta 0.1); (c) a power of ten is not enough for a value
such as `0.125`, so take the coarsest binary or decimal delta that holds
it. Example: `(2.50__volts_q * i__amperes_q).round_nearest_even()`.
Ada reads a decimal literal as an exact universal value, whatever its
digits; Lane's product needs a delta, so one is taken. Recommended: (a).

## Thumb-2 target build

#### LN-2000: The Cortex-M4 target compiles a subset of stage 0
- Status: open (the subset built, 5fc31c6; binary32 floats and recursion, 05921ab; nullable values, views, conversions that divide and fixed point, 782fdf7; stores into views and filled record arrays, 08611a3; equality of records and texts and `--checks needed|all`, 813c030)
- Source: building LN-1879, 2026-12-30
- Rules: R15, R53; LN-1879

`lane build file.lane --main main --target cortex-m4` (or a bakery
target whose chip's core is a Cortex-M4) writes an ELF32 image for
bare metal: a vector table, a reset handler, static memory only. It
builds whole numbers (64-bit, in register pairs), flags, characters,
bit patterns up to 64 bits, choices, fixed-size arrays (any rank) and
texts, records, rows stored whole, lists of rows, contexts and loops, for-each over an
array or a text, calls with the run-time checks the VM keeps
(overflow, division, bounds, ranges, a text's fit, contracts with the
calling line, shift counts, a bit pattern's width), binary32 floats on
the FPU (LN-2004), recursion with its stated depth in the stack bound,
unit conversions (those that divide too), fixed-point values with their
exact decimal, nullable scalars and records, views whose elements are
next to each other (stored into by a copy or a fill), text holes (with a format only when it changes
nothing, such as `exact`), `==` on records, texts and arrays, `--checks
needed|all` (LN-2009), and the exit status. Everything else is
refused with L1300 naming what, never compiled wrong, and so is a kept
check a template doesn't handle: binary64 floats (L1304), 128-bit whole
numbers (which a `range ?` past 64 bits makes), a fixed-point product
converted by a factor other than 1 or -1, collections, views with gaps,
the text helpers and named text types, some lists of texts, tasks
(LN-2005), files and the process built-ins.
`programs_match_the_vm_on_the_cortex_m4` lists, each run, which test
programs are built and which are refused and why. Expected: the subset
grows to the x86-64 back end's, in that order of use: the text helpers
and lists of texts, collections, then 128-bit numbers through the
runtime.

#### LN-2001: The memory map when no chip file names one
- Status: decision needed (built as (a), 5fc31c6)
- Source: building LN-1879, 2026-12-30
- Rules: R5, R62; LN-1887

A chip's target file says where flash and RAM are (its first region
that isn't writable, and its first that is); the image is placed
there, and a program that doesn't fit is L1301. `--target cortex-m4`
alone names no chip. Options: (a) as built: a documented default, the
Cortex-M memory map's code and SRAM areas, flash at `0x0000_0000`
(1 MiB) and RAM at `0x2000_0000` (128 KiB), printed on the build line;
(b) refuse to build without a chip file, as a linker with no script
does for a bare-metal target; (c) a default that takes its sizes from
the bakery target's `memory__mebibytes`. GCC and Clang need a linker
script; cortex-m-rt needs a `memory.x`; GNAT's ravenscar runtimes are
built per board. For example, `lane build blink.lane --target
cortex-m4` builds today with (a); with (b) it would ask for a target
block naming a chip, `target board { chip: "chips/demo_mcu.target", }`,
and `--target board`. Recommended: (a) for tests and trying the target,
with (b) for `--proven` builds, where a hidden default has no place.

#### LN-2002: Only the Cortex-M4 core is a target
- Status: open
- Source: building LN-1879, 2026-12-30
- Rules: R15

A chip file whose `core` isn't `cortex-m4` or `cortex-m4f` is L1302.
The Cortex-M3 and M7 run the same Thumb-2 code (the M7 also has
binary64 in hardware, LN-2004); the M0 and M0+ (ARMv6-M) lack most
32-bit instructions the encoder writes (`movw`, `movt`, `udiv`, wide
compares), and the M33 adds the security extension. Expected: the M3
and M7 as aliases once tested; ARMv6-M as its own instruction
selection.

#### LN-2003: How a stop is reported on a board with no debugger
- Status: decision needed (built as (a), 5fc31c6)
- Source: building LN-1879, 2026-12-30
- Rules: R100, R53

A failed run-time check writes the VM's report through Arm
semihosting (`bkpt 0xab`: SYS_WRITE to standard error), exits with
SYS_EXIT_EXTENDED and status 70, then turns interrupts off and waits
for an interrupt in a loop forever. Every exception but reset goes to
the same fault path. Semihosting needs a debugger or an emulator: on a
board running alone, `bkpt` itself faults, and the fault path ends in
the loop with nothing reported. Options: (a) as built: semihosting,
then the loop, documented as debug-only; (b) a stop record (the
diagnostic's code and source position) written to RAM that the reset
handler doesn't clear, then a system reset, so the next start can see
why; (c) a stop procedure the program names in the bakery (a UART
write, a safe output state), called before the loop. Rust's
cortex-m-rt calls a `#[panic_handler]` the program chooses; GNAT's
ravenscar runtimes call `Last_Chance_Handler`, which a board overrides;
GCC with newlib's `rdimon` uses semihosting as here. For example, with
(c) a bakery target might say `on_stop: safe_state,` and the stop would
call `procedure safe_state(void)` (drive the outputs off, write the code
to a UART) before the loop. Recommended: (c), with (a) as its default,
so a stop always does what the program says.

#### LN-2004: binary64 floats on the Cortex-M4
- Status: decision needed (built as (a): binary64 refused 5fc31c6, binary32 on the FPU 05921ab)
- Source: building LN-1879, 2026-12-30
- Rules: R86; LN-1879

The Cortex-M4's FPU (FPv4-SP) does binary32 only. Built: a program
with a binary64 value is L1304, and binary32 runs on the FPU, with the
VM's checks and output. Options: (a) as built: binary64 refused,
binary32 through the FPU; (b) binary64 in a software library, as GCC's libgcc and
Rust's compiler-builtins do (slow, and a large body of code to verify);
(c) binary64 only on cores with a double FPU (the Cortex-M7). For
example, `variable v__volts_f := 1.5__volts_f;` is binary64 unless the
recipe says `unit volts float 32;`, and is L1304 on this target
with (a). Recommended: (a) with (c) when the M7 is a target: no hidden
software floating point in a safety build.

#### LN-2005: Tasks don't run on the Cortex-M target
- Status: open
- Source: building LN-1879, 2026-12-30
- Rules: R53; LN-511

A program with tasks is refused (L1300). Expected: a cyclic executive
on SysTick: each task's step called at its period from a table built
when compiling, deadlines checked, as the VM's simulated scheduler runs
them; then the device registers they own (LN-2006) and interrupts.

#### LN-2006: Register accesses are built for Thumb-2 and reached by no program
- Status: open (the instruction selection built, 5fc31c6)
- Source: building LN-1879, 2026-12-30
- Rules: R100; LN-561, LN-1879

`thumb/device.rs` emits one `ldrb`, `ldrh` or `ldr` (`strb`, `strh`,
`str`) of the register's width at its address, the address in r12 from
`movw` and `movt`, tested against Capstone. An 8-byte register or an
address past 32 bits is refused. A device is a task step's parameter,
so no program reaches it until tasks run (LN-2005). The Unicorn runner
already maps the peripheral and system areas and can trace and seed
register values (`--trace-devices`, `--device`).

#### LN-2007: Records and arrays are passed by address, not as AAPCS composites
- Status: decision needed (built as (a), 5fc31c6)
- Source: building LN-1879, 2026-12-30
- Rules: R54

Scalars follow AAPCS as double words: each (a whole number, a flag, a
character, a choice, a bit pattern) in an even register pair or an
8-byte-aligned stack slot, and a result in r0:r1.
A record, array or text goes as its address (with each dimension's
length for an array parameter), and an aggregate result through an
address the caller passes first, as the x86-64 back end does. AAPCS
passes a small composite in registers by value. Options: (a) as built,
Lane's own rule for aggregates, which matters only when calling C; (b)
AAPCS composites in full, so a Lane routine can be called from C. Lane
has no C interface yet (R54). For example, `moved__point(p__point,
5__count_i)` passes the record's address in r0 and 5 in r2:r3 with (a);
with (b) a 24-byte record would go on the stack by value. Recommended:
(a) now; (b) with R54.

#### LN-2008: Whole numbers are 64-bit on a 32-bit core
- Status: decision needed (built as (a), 5fc31c6)
- Source: building LN-1879, 2026-12-30
- Rules: R86

Every whole number is 64 bits in a register pair, as on the VM, so
results and overflow checks are the VM's exactly; a multiply checks
through a runtime routine and a division of two numbers that fit 32
bits is one `udiv`. Options: (a) as built; (b) 32 bits when the
range proves it fits, as R86 plans for every target: `variable
k__count_i range 0__count_i .. 100__count_i` would take one register
and its `k__count_i + 1__count_i` one `adds`, where (a) takes two. Recommended: (a) until R86's
widths are built for every engine, then (b).

#### LN-2009: A proven build isn't made for the Cortex-M4
- Status: open (`needed` and `all` built, 813c030)
- Source: building LN-1879, 2026-12-30
- Rules: R115; LN-1334, LN-2000

`lane build f.lane --target cortex-m4` takes `--checks needed` (the
default) and `--checks all`. With `all` every check is kept, and a range
check the ranges proved stays out of the code, as on x86-64 (the VM
audits it, L1090). `--checks none` is refused with a usage error: the
x86-64 back end lists each check left in its compiled code (L0853) from
its listing, and the Cortex-M4 back end writes no listing yet.
Expected: the unproven checks listed from the IR sites this back end
keeps, then the image written only when there are none.

## WebAssembly target build

#### LN-2030: The WebAssembly target's name
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: notes 13.1

`lane build --target wasi-wasm32` writes a `.wasm` module that imports
WASI preview 1. The name follows the other two targets, system first and
machine second (`windows-x86-64`, `linux-x86-64`). Options: (a) as
built, `wasi-wasm32`; (b) `wasm32-wasi`, the machine first, as Rust and
Clang triples were written until 2024; (c) `wasm32-wasip1`, Rust's name
now, which also says which WASI. Rust renamed its target when WASI
preview 2 came, so a Lane name for preview 2 would be needed anyway:
`wasi2-wasm32`, say. Recommended: (a).

#### LN-2031: The WebAssembly target has no bakery `target` block or `lane run --target`
- Status: open
- Source: building the WebAssembly back end, 2026-12-30
- Rules: LN-524

`project::load_with` selects a target from the bakery's `target` blocks
(LN-524), and native builds check the program against it (its stack,
its sizes). `wasi-wasm32` isn't one of the known targets there, so
`lane build --target wasi-wasm32` loads the project with no target
selected, as for the machine running the compiler. A program that names
a `target` block for WebAssembly can't yet say so. What the target needs
from the bakery is small (no stack size: WebAssembly's call stack is the
engine's; memory is laid out when compiling), so this is a short
change to `native/target.rs` and the bakery's target list, left out here
to keep this build's edits to shared files small.

#### LN-2032: A nullable scalar in WebAssembly is two values
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R82, R91

A nullable whole number (`best__count_i_n`), flag or choice has to carry
"no value" as well as a value. Options: (a) as built: two WebAssembly
values, the value and an `i32` presence (1 present, 0 null), in two
locals, two parameters, or a two-value result, as Rust passes an
`Option<i64>` in two registers; where the checker has proved it present,
only the value is kept. `x__count_i_n := null;` sets both to 0. (b) In
memory, as native code keeps it (the value, then a presence byte), and
its address passed around: one layout everywhere, but every nullable
local becomes a memory object, and a call's result needs a buffer. (c) A
spare value as null (`-9_223_372_036_854_775_808` for a whole number
whose range leaves it out), as Rust uses a niche for `Option<&T>`: one
value, but only for ranges that leave a value spare, so not every
program. Recommended: (a). Records still hold a nullable field as native
code does, value and presence byte, so a record has one layout.

#### LN-2033: A routine that recurses can't hold an array, text or record in WebAssembly
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R5, LN-1125

Every object (an array, a text, a record) has its storage in static
memory, laid out when compiling: one per variable, one per instruction
that makes one. A routine that doesn't recurse has one frame at a time,
so that is safe. A routine that recurses has as many frames as its
depth, and they would share the one copy. Scalars are no problem:
WebAssembly's call stack gives each call its locals. Options: (a) as
built: such a routine is refused (L1320) if it has an array, text or
record variable, or makes one, or calls a routine that gives one;
`largest__count_i(xs__count_i, at__count_i)`, which only reads an array
parameter, compiles. (b) A shadow stack in linear memory, as Clang and
Rust keep one for WebAssembly (`__stack_pointer`): each call takes its
objects' bytes from it, and the cycle's stated depth (`-- recursion <=
N;`) times the frame's bytes bounds it when compiling, as native code
sizes its stack. (c) Copy the routine's objects out on each call and
back on each return. Recommended: (b), when a program needs it.

#### LN-2034: WebAssembly's call stack isn't sized from the program
- Status: open
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R5

Native code works out the deepest stack a program can use, from its
calls and each cycle's stated depth, and reserves it. In WebAssembly the
call stack is the engine's, outside the module, and its size is the
engine's choice (wasmtime's default is 512 KiB; browsers differ). A
module checks each cycle's depth as the VM does, but a deep enough
recursion with large frames could run out of the engine's stack first,
which the engine reports as a trap (exit status 134 under
`tools/wasm/run_wasi.py`), not as a coded Lane error. The bound the
compiler knows could be written into the module's documentation, or
checked against a host's stated limit: nothing does that yet.

#### LN-2035: What the WebAssembly back end doesn't compile yet
- Status: open
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R59, R84, R92, R95, LN-1403

Refused with L1320, never compiled wrong: fractions (`_r`);
conversions of 128-bit numbers, 128-bit products, and holes of 128-bit
numbers with a format; holes with a format of a converted number or of
text, and nullable holes with a format; views whose base's size is
known only when running and isn't a parameter every call bounds
(LN-2040); transposes, sets with an order of their own, making a
collection whose capacity is known only when running, and arrays of
text or of a named text type; a file name made when running, arguments, standard input and
the outcome built-ins; module-level nullable records, text and arrays,
and arrays of nullable values; tasks. A proven build (`--checks none`)
is refused with exit status 64: it lists the checks left in the code
built, which only the native back ends can do yet.
`src/wasm/README.md` lists what is compiled. 128-bit whole numbers,
fixed point's range checks, `to_float` and `to_fixed`, fixed-point
products, conversions with an offset or a fraction, views, rows of
arrays, for-each over rows, `fill_like` and `fit_like`, `compare` of
whole numbers, nullable records, text and arrays in routines and
fields (LN-2038), text with holes kept as a value, views of text, the
text methods, named text types, and `read_file` and `file_length`
(LN-2039), queues, sets and maps (LN-2041), and `==` and `/=` of text
were refused at first and are built now (see the commits
that change this entry).

#### LN-2036: A 128-bit whole number in WebAssembly is 16 bytes in memory
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: LN-1403

A whole number whose range passes 64 bits needs two `i64`s. Options:
(a) as built: 16 bytes in static memory, low word then high word, as
native code holds it; the value is the address, so it is stored,
copied, passed, returned and kept in arrays and records by the code
that does those for records, and each instruction that computes one has
its own 16 bytes (so, like other objects, not in a routine that
recurses, LN-2033). (b) Two `i64` values on WebAssembly's stack, in two
locals, two parameters, or a two-value result, as LN-2032 does for a
nullable scalar and as Clang passes `__int128` arguments: no memory and
no limit in recursion, but every instruction that moves a value has a
second case, and arrays and records still need (a)'s layout. Compared:
Rust and Clang return `i128` through a pointer to the caller's memory
on WebAssembly, and Zig the same; AssemblyScript and Go have no 128-bit
type. Recommended: (a) now; (b) if 128-bit numbers in recursive
routines matter.

#### LN-2037: WebAssembly copied a list of literal bit patterns at the wrong element size
- Status: fixed in 5417bde
- Source: building the WebAssembly back end, 2026-12-30 (Advent of Code 2015 day 4's MD5 gave another digest than `lane run`)
- Rules: R63, R113

A list or fill of literal bit patterns, `{ all := 0x0000_0000 }` or
`START__BITS32 := { 0x6745_2301, ... }`, is typed in the IR as patterns
of no width yet, 8 bytes an element, while the variable it initializes
holds 32-bit patterns, 4 bytes an element. The back end built the list
at 8 bytes an element and copied the variable's size of bytes from it,
so the second element read back as 0 and the third as the second. It
was a wrong result, not a refusal: the copy checked the two headers
but not the element sizes. Now a list or fill is built at the size of
the place it is stored in, passed to or returned to, and a copy between
arrays of different element sizes is refused (L1320) rather than made.
Found when MD5 compiled for the first time; the differential tests now
cover it (day 4's `check_md5`).

#### LN-2038: A nullable array, text or record in WebAssembly is an address and a presence
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R82, R91, LN-2032

A routine that gives a record or nothing (`problem_9__right_triangle_n`,
`present_of__present_n`) needs "no value" beside an object. Options:
(a) as built: two `i32`s, the object's address and a presence, as a
nullable scalar is its value and a presence (LN-2032), so the same
locals, parameters, two-value results and `is null` tests serve both; a
variable of the type has its own object, and a present value stored in
it is copied there, so it never changes when what it came from does; a
call's result is copied out at once, as for a record that can't be
null. (b) One `i32`, 0 for null: every object is above address 0, so
the address alone says it, as Rust keeps `Option<&T>` and
`Option<Box<T>>` in one pointer; one value fewer, but a nullable object
would be the only nullable value without a presence of its own, so
every test of presence needs a second case. (c) As native code keeps it
in memory, the object then a presence byte. Recommended: (a). A field
of a record of such a type is (c)'s layout, since it lives in the
record: a presence byte, then the object from offset 8. Not yet built:
module-level values of these types, and such results in a routine that
recurses (LN-2033).

#### LN-2039: WebAssembly reads files from its own folder, and says why it can't in WASI's words
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R24, LN-195, LN-232

`read_file("input_day01.txt")` and `file_length` open the file in the
folder WASI hands the module (its first preopened folder, which
`tools/wasm/run_wasi.py` makes the module's own folder), as `lane run`
opens it in the program's folder. The file is read in pieces, each byte
checked to be ASCII, so a file longer than its text still stops with
the VM's count ("text of 23 characters doesn't fit in a text of 8"), and
a byte that isn't ASCII with the VM's message. Only a file name known
when compiling is built. The VM's message for a file it can't open
names the whole path and the host's words for the error ("cannot read
`C:\work\missing.txt`: The system cannot find the file specified. (os
error 2)"); a module sees neither. Options: (a) as built: the name as
written and WASI's error, "cannot read `missing.txt`: No such file or
directory (WASI error 44)", the same code (L1008) and exit status (70).
(b) Ask the host for the full path and its words through an import of
our own: exact, but the module would no longer run on any WASI host.
Compared: Rust's `std::fs` on `wasm32-wasip1` and Go's `wasip1` report
WASI's error numbers the same way; Zig returns them as error values.
Recommended: (a).

#### LN-2040: A view of a parameter of unknown length is copied into room for the most any call passes
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R5, R84, LN-058, LN-1103

A view is a copy (LN-1103), so it needs room laid out when compiling;
a parameter `text__text[]` has no length then. Options: (a) as built:
the room is the most any call passes, worked out over the whole
program: an argument of known length gives it, a parameter passed on
gives its own room, and a view of one gives the room of what it views,
followed until nothing changes; a call whose argument has no such
bound leaves the parameter's views refused (L1320). (b) Read a view in
place where nothing writes the array while it is used, as native code
does, which needs the same aliasing proof (LN-1103). (c) A stack in
linear memory for views, as Clang and Rust keep a shadow stack: any
length, but memory sized at run time, which R5 rules out. Compared: Ada
sizes such objects from the actual parameter at elaboration, as (a)
does once for the whole program. Recommended: (a) now, (b) when the
native proof is shared.

#### LN-2041: A queue, set or map in WebAssembly is a fixed block with its capacity in its header
- Status: decision needed (built as (a))
- Source: building the WebAssembly back end, 2026-12-30
- Rules: R5, R88, R92

A collection's capacity is known when compiling (R92), so each one is
a block of memory laid out then, as a record is: the count, the
capacity and a queue's start in a 16-byte header, then the items, then
a map's values. `variable q__count_i_queue[3__count_i]` takes 16 bytes
of header and 3 items of 8 bytes. A parameter of unknown capacity
reads it from the header, so one routine takes collections of every
capacity. A copy takes the items and keeps the target's capacity, as
the VM's does. A queue is a ring, as on the VM. Options for sets and maps:
(a) as built: the items (a map's keys) kept sorted from the start of
the block, found by binary search, with an added or taken item moving
the ones after it; the order and every result are the VM's, and
`for each` reads the items in place. (b) A ring for sets and maps too,
moving the nearer side, as the VM does: half the moves at most, but
every look-up and loop pays for wrapping around. (c) A hash table:
quicker look-ups, but R88's order would need sorting on every loop.
Compared: Rust's `BTreeSet` and Go's maps allocate as they grow, which
R5 rules out; Zig's `BoundedArray` and Ada's bounded containers keep a
fixed capacity in place, as (a) does; AssemblyScript's `Set` and `Map`
are hash tables on its heap. Sets with an order of their own (`order
by`) and making a collection whose capacity is known only when running
are refused (L1320, LN-2035). Recommended: (a).

#### LN-2042: A view of text in WebAssembly had the capacity of its room, not its length
- Status: fixed in e553d6d
- Source: `LANE_WASM_DIFF=1` run of the native differential tests, 2026-12-30
- Rules: R84, LN-1103

`constant PART__TEXT := GREETING__TEXT[first + 1__count_i .. first +
3__count_i];` of `"hello"` is a text of 3 on the VM, so
`PART__TEXT.capacity()` is 3. The module laid the copy out with room
for the whole base and left that room as its capacity, so it showed 5.
The copy now takes its length as its capacity, as the VM's slice does;
the room it is laid out in is unchanged. Found by
`readings_named_numbers_and_constant_sizes_match_the_vm`, which the
narrower runs before 9d8c399 didn't cover.

## Stage 1 parser build

#### LN-2090: The stage 1 lexer didn't know `wrapping` or `denominator`
- Status: fixed (3c3fe60)
- Source: building the stage 1 parser, 2026-12-30
- Rules: R28; LN-028, LN-066, LN-1144

Stage 0 made `wrapping` (LN-028) and `denominator` (LN-066) keywords;
the stage 1 lexer's `KEYWORDS__KEYWORD_WORD` still had 62 words, and
`keyword_word` held 10 letters, one short of `denominator`. So stage 1
lexed `range 0 .. 359__degrees_i wrapping` with `wrapping` as a name.
The token difftest didn't see it: the repository used both words only
in comments. Fixed: both words in stage 0's order, after `delta`
(64 words), `keyword_word` of 11 letters, a token's keyword range 0 to
63, and `tests/late-keywords.lane`, which uses both and `_r` numbers.

#### LN-2091: How `lane syntax` lists a syntax tree
- Status: decision needed (built as (a), 3c3fe60)
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-1120

Milestone 2 compares stage 0's and stage 1's trees, so stage 0 now
prints one (`lane syntax FILE.lane`, `stage0/src/syntax.rs`). Built:
one node a line, two spaces of indent for each level, then its kind,
its word if it has one, and where it starts:

```
  constant LIMIT__COUNT_I 1:1
    value
      int 20000 count_i 1:28
```

A file with a syntax error lists only the first one, `error L0201
2:10`, and exits 65. Options: (a) as built, which a shell `diff` shows
line by line; (b) S-expressions, as LN-1120 proposed, `(constant
LIMIT__COUNT_I (value (int 20000)))`, shorter but one change moves a
whole line; (c) JSON, for tools, as `lane check --format json` does.
rustc's `-Z unpretty=ast-tree` and GNAT's `-gnatdt` are indented lines
too. Recommended: (a), with (c) added if a tool needs it.

#### LN-2092: The syntax listing shows only whether a view ends at `last`
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R84; LN-010

Stage 0's parser turns a view's end into its length as it reads it
(`view_ends.rs`): `xs[first + i .. first + (n - 1__count_i)]` keeps the
length `n`, worked out from both ends, and not the end as written. So
`lane syntax` lists a view's end as `end last` or `end bounded`, and the
stage 1 parser drops the end's expression after checking it (L0823). A
wrong end that still parses is not caught by milestone 2. Proposed:
milestone 4 or 5 compares the lengths, when stage 1 has the same
algebra; or stage 0 keeps the end as written beside the length.

#### LN-2093: Stage 0's tree joins `(a - b) - c` into one chain
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R14; LN-1655

A chain's operands (`ast.rs`, `operands`) take in a first operand that
is the same operator's, written in parentheses: `(a - b) - c` and
`a - b - c` are one `binary -` with three operands, and the parentheses
are gone. Both mean the same, left to right, so nothing is wrong today;
but a formatter built on the tree would drop them, and a tree can't show
what the author wrote. Stage 1 copies it (the listing must agree).
Options: (a) keep; (b) a `parenthesized` mark on the node, as Go's
`ast.ParenExpr`. Recommended: (b) when a formatter needs it.

#### LN-2094: The rounding method folded into a division is listed twice
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R104, R25; LN-202

Stage 0 folds `(a / b).round_toward_zero()` into the division (one
node, `Div(TowardZero)`), and `lane syntax` lists it as `method
round_toward_zero` over `binary /`, both at the division's place. The
stage 1 parser keeps the method and its division as two nodes and gives
the division the method's place when parentheses wrap both. An old
name after a division (`(a / b).round_down()`) is stage 0's L0718 at
the method's name, in both. A float division isn't folded (LN-202):
stage 0 asks `written_float`, which looks through the whole operand
(`-x__metre_f`, `(a__metre_f + b) / c`); stage 1 looks only at the
division's own operands, a float literal or a name, element, field or
call whose unit's letter is `f`. So `((-x__metre_f / y).round_down())`
is L0718 in stage 1 and a tree in stage 0. No file has it.

#### LN-2095: Value holes are lexed before parsing, so their tokens must be met in order
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-1240; LN-400

Stage 0 lexes and parses a value hole (`{f(x)}`, `{a[first]}`) when the
parser meets it. The stage 1 parser can't lex into its token array from
inside the parse (a procedure can't fill its caller's array, LN-400),
so `syntax.lane` lexes every value hole first and puts its tokens after
the file's end of file, each hole ended by its own. The parser takes the
next hole's tokens each time. That holds while it meets every hole in
order: a statement dropped after an error token (LN-358) would skip its
holes and shift the rest. No file in the repository does that today.
Proposed: the parser skips a dropped statement's holes too, when stage 1
lists errors after the first.

#### LN-2096: With no recursion, a recursive descent parser becomes a 3,000-line state machine
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-065, LN-400, LN-1125

Stage 0's parser is about 40 functions that call each other. Stage 1
can't do that: recursion needs `-- recursion <= N;` and a bound proof,
and a called procedure can't add nodes to its caller's arrays (LN-400).
So each function became a routine whose steps are numbered by hand,
with a stack of frames and a stack of finished nodes, all in one
procedure (`parsed__syntax_status`, about 3,400 lines). A step asks for
a node, a call, or its end by setting variables the loop then acts on.
Each call costs a step number and a resume. C, Rust, and Ada write this
as plain recursion; Ada would nest the routines inside the procedure
that owns the tables. Proposed: a procedure that changes its caller's
record or array passed `in out` (LN-400), which would let each routine
be a procedure again over an explicit stack.

#### LN-2097: Every syntax error takes three statements and a `leave`
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R9; LN-400

The parser reports about 160 errors, each as

```lane
error__count_i := L0201__COUNT_I;
error_at__count_i := pos__count_i + 1__count_i;
leave context_routine;
```

A helper can't do it: a function can't leave its caller's context, and
a procedure can't set its caller's variables (LN-400). C would write a
macro or `return error(L0201, at)`; Rust `return Err(...)` with `?`.
Proposed: allow a function's result to be the routine's result, so a
step can be `return failed__step(L0201__COUNT_I, at__count_i);`, one
line.

#### LN-2098: A name can't share its letters with a choice member or another name's case
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R28

Names ignore case, so a loop's snapshot `FRAME__FRAME` and its working
copy `frame__frame` are one name (L0604), and a procedure
`listed__syntax_status` clashes with the member `LISTED__SYNTAX_STATUS`
of the choice it returns. Both were renamed (`work__frame`,
`parsed__syntax_status`). The rule is decided (R28) and catches real
confusions; this is only its cost in a state machine, where a constant
and a variable often hold the same thing before and after a step.

#### LN-2099: Thirty silent `else` arms each need a comment
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: R9

An `if`/`else if` chain ends in `else`, and an `else` that only leaves
needs a comment (L0210, after MISRA C 15.7). In the parser's steps that
is 30 comments, all saying the cases above are the only ones. MISRA
asks for it only on an `else if` chain's final `else`, as Lane does;
the cost is that a state machine has many such chains. Recommended:
keep the rule.

#### LN-2100: The stage 1 parser copies stage 0's count of nesting to give its limits
- Status: fixed (c8d8ecc)
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-1120; L0120, L0121

On 350 small files, most with one error each
(`language/stage1/tests/syntax/`), and every file in the repository,
stage 1 lists the same first error as stage 0, code, line, and column,
misspelt jumps (`restrat loop_x;`, LN-1645), statements that only call
a built-in method (L0612, L0822), old rounding names (L0718), unnamed
dimensions (`grid__count_i[3][4]`, L0633), and stage 0's two limits
included: more than 256 levels of nesting (L0120: brackets, calls,
lists, and blocks, a chain of one operator one level) and an
expression more than 10,000 operators deep (L0121).

Stage 0 counts both as it recurses (`nested`, `measured`, and `reach`
in parser.rs): a height that rises through each operand, each `-x` or
`x is null`, each step such as `[i]` or `.f`, and each change between
`+` and `-` in a chain. Stage 1 doesn't recurse, so it copies the
count: the level and the peak are two variables of the parser loop,
and each routine frame keeps the peak it set aside while it measures a
part, and the heights it gathers. A value hole counts from level 0, as
stage 0 reads it with a parser of its own. Each limit is checked where
stage 0 checks it, so the error's place matches: 255 nested
parentheses in a procedure are L0120 at the innermost `(`'s operand,
and a chain of 10,000 operands is L0121 just after its 9,999th
operator. 24 tests sit at and just past each limit
(`tests/syntax/limit_*.lane`). The bakery's `limits` block
(`nesting: 64,`) isn't read; `lane syntax` uses stage 0's defaults
too. Stage 1's own limits (4,096 routine frames, 262,144 nodes) are
reached later than stage 0's on every test.

#### LN-2101: Stage 0 takes minutes to check the stage 1 parser
- Status: open
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-1125

`lane check syntax.lane` takes 2 min 37 s; `lane check tokens.lane`, a
third the size, takes 0.23 s (both measured together on a busy
machine). `lane build` takes about 80 s on a quiet one, and `lane run
syntax.lane -- FILE` about 6 minutes for a 4-line file, almost all of it
checking and compiling. Later the same day, with five other builds on
the machine and the parser grown to about 3,300 lines in that
procedure, `lane check syntax.lane` took 10 to 30 minutes and `lane
build` as long, so each change to the parser took about an hour to
check, build, and test. The parser is one procedure with some 270
contexts and 120 locals (LN-1125, LN-2096), so some pass in stage 0 is
far worse than linear in a routine's size. C and
Rust compilers take well under a second for a function of that size.
Proposed: time each pass on `syntax.lane` (a `--timings` switch, as
rustc's `-Z time-passes`), and fix the slow one; until then, test the
parser natively.

#### LN-2102: Stage 0's token lister for the lexer test stopped building when the lexer gained a warning
- Status: fixed (a055465)
- Source: building the stage 1 parser, 2026-12-30
- Rules: LN-1120; LN-2205

`language/stage1/stage0-tokens` prints stage 0's tokens for the lexer's
differential test (`difftest.sh`). It compiles stage 0's `lexer.rs` on
its own, with a small stand-in for `diag.rs` that had only
`Diagnostic::error`. When the lexer began to warn of a keyword's case
(L1380), it called `Diagnostic::warning`, so the lister no longer
built and the test stopped at its first step, on `main` too. Nothing
in stage 0's own tests builds the lister, so nothing failed there.
Fixed: the stand-in gained `warning`, and the lister prints `::` as one
symbol. Until `lane tokens` replaces the lister (LN-1120), a change to
what `lexer.rs` calls in `diag.rs` needs the same in the stand-in;
recommended: build the lister in stage 0's tests.
