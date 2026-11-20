# Learnability and consistency review, 2026-11-19 (overnight)

An independent reviewer measured how much a newcomer must remember to
write typical Lane code today, looked for inconsistencies, and tested the
stage 0 errors for likely newcomer mistakes.

## Cheat-sheet test

A complete reference card for writing an AoC solution in Lane needs
**34 lines, about 29 concepts, and about 60 atomic rules**. About 18 of
those rules are only about spelling names. A comparable C or Python card
is about 15 lines with almost no naming rules. **Most of the memory load
comes from naming, not control flow.** (LN-002)

Hardest to remember:
- the name grammar's ordering (description, `__`, plural unit, `n`,
  representation letter, collection kind, `_to_`), with the letter
  mid-name in maps (R95) (LN-002);
- four case styles in a case-insensitive language (LN-003, LN-004);
- which kinds take a representation letter (LN-002);
- three null mechanisms (LN-005);
- `.length` vs `.size()`, told apart only by parentheses (LN-006);
- `+=` takes a single term;
- the final `else` is required only after `else if`;
- per-iteration constants are UPPER but for-each items are lower.

## Inconsistencies

- **`__` has no single meaning** (LN-002): a unit (R3/R29), "type and unit" (R44),
  the type before `__` (4.1), record/choice/collection types after it
  (R79/R80/R89/R95).
- **The representation letter** (LN-002, LN-005) "ends" the name (R70) but sits mid-name
  in maps (R95). Nullable has two placements (`_ni` vs `_n`).
- **Case** (LN-003): "capitals are for fixed values" (R93) vs Capitalized record
  types and record variables (R79). Section 8 examples use lowercase
  choice members.
- **`.` has seven roles** (LN-006):
  - fields
  - methods
  - the mutating method statement
  - module qualifiers
  - `.length`
  - `.restarts()`
  - named dimensions

  `num.mean()` and `x.f()` can't be told apart.
- **R85 vs R37 and R92** (LN-030): `x.f();` mutates without a visible `:=`;
  `take_first` needs an exception; built-in methods carry no unit (R66).
- **Words with several roles** (LN-007, LN-010, LN-005): `all` (fill, "to the end"); `for`
  (iteration, view length); `null` (value, branch label, discard target);
  `not` (logic, bits, `not null`); `else` and `otherwise` both mean
  "alternative".
- **Three null mechanisms** (LN-005) (`on`, `is null`, `otherwise`).
- **Two dispatch shapes** (LN-008): `compare context_x (a, b) {…}` lacks `start`,
  unlike `on`.
- **Stale notes** (LN-186, LN-007):
  - 4.1 says function names carry no unit;
  - 4.2 / open question 4 still call plural units open;
  - open question 2 says only floats are marked;
  - 6.2 says `+=` is an error;
  - 7.4 / R38 say no null;
  - section 8 uses `present`/`absent` and fifo/lifo;
  - `lane keywords` lists `fifo`/`lifo` and no `queue`;
  - `out` is still a current keyword.
- **`count` is overloaded** (LN-011): indices, positions, lengths, IDs, and
  sentinel values like `NOT_FOUND__COUNT_I := -1`.

## Simplifications, ranked by memory saved

1. **Collection kind in the declaration word**, not the name (LN-002):
   `map signals__count_i[wire_name, 256] := {};`, `queue todo__point[64]`.
   Every name then follows one grammar, `desc__unit_rep`, as arrays do.
   Trade-off: the kind isn't visible at use sites (as with arrays).
2. **One case rule** (LN-003): UPPER means a fixed value, everything else lower,
   including record types. Trade-off: a weaker visual cue for records.
3. **One null mechanism** (LN-005): keep `on … null / not null` and `otherwise`,
   drop `is null` (it needs flow narrowing anyway); always a trailing `_n`
   (`best__count_i_n`). Trade-off: one more character.
4. **No mutating method statement** (LN-030): `q := q.add(x);`, or mark mutation
   with a word (`change q.add(x);`, `item := change q.take_first();`).
   Keeps R37 intact and removes the exception.
5. **Named methods instead of a parentheses distinction** (LN-006): `.capacity()`
   and `.used()` instead of `.length`/`.size()`; `::` for modules, so `.`
   means only fields and methods.
6. **Fold `compare` into `on`** (LN-008): `start context_x on compare(a, b) {
   ABOVE, OVERLAP {…} BELOW {…} }`. That leaves three context heads:
   `if`, `for`, `on`.
7. **Views** (LN-010): `[6 for rest]` instead of `[6 for all]`, so `all` always means
   fill.
8. **An `index` unit** (LN-011), and nullable results instead of `-1` sentinels
   (also a safety gain).

## Error-message coverage

| Newcomer mistake | Stage 0 result |
|---|---|
| `total__count` (no letter) | Clear (L0409) |
| `function digit_value(...)` | L0405, but its help suggests `digit_value__count`, which fails L0409 (stale help text) (LN-102) |
| `best__count_ni`, `x == null`, `x is null`, `otherwise` | Wrong or untargeted (nullables not yet implemented) (LN-102) |
| `line__text[0 for 7]` | Generic "expected `]`" (views not yet implemented) (LN-102) |
| `n.f()` | "record fields not implemented": misleading for a method call (LN-102) |
| `q__point_queue`, `kind__gate`, `Front__Wheel_State` | L0409 asks for `_i`; L0902 lowercases records against R79 (LN-102) |
| `variable steps := 5;`, `height__foot_i` | Silently accepted: names without `__` skip R1/R70 (day 7's `gate` relies on this) (LN-079) |

Older rules have excellent targeted errors: L0410, L0215, L0905, L0211,
L0209, L0114, L0622, L0401.

## What is easy and good

- Contexts are one uniform construct with named exits.
- for-each with `restarts()` removes off-by-one bookkeeping.
- Operators are words, and there's no precedence to remember.
- Every error has a code and an `explain` page.
- Unit names caught a real quirk (day 2 adds cubic feet to feet).
