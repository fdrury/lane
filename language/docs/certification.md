# Lane and DO-178C: certification support design

Status: **Proposed** (2026-11-20), for the owner's decision. Rule
numbers (R1-R103) and diagnostic codes refer to
[design-notes.md](design-notes.md) and stage 0. DO-178C is cited by
section or table number only; nothing here reproduces its text, and
where it is described, the words are ours.

This document gives Lane's answers to the questions that DO-178C asks
of any language and toolchain used for airborne software:

1. what a statement, a condition and a decision are in Lane, and so
   what structural coverage and MC/DC mean (section 1, the
   specification a coverage tool, Taster, would implement);
2. how the language supports the source code review (section 2);
3. what a project's code standard can delegate to the compiler
   (section 3);
4. what object code the compiler adds with no direct source
   counterpart, and how each piece is made traceable (section 4, the
   design for `lane build --listing`, built in stage 0 as 4.7 says);
5. which Lane tools need qualification, and how the compiler avoids it
   (section 5);
6. the decisions this needs from the owner (section 6);
7. what the first Taster (`lane taste`, stage 0) implements of section
   1, and its limits (section 7).

The definitions in section 1 belong in the normative specification
(open question 27) once it exists; DO-178C leaves the meaning of
"statement" to the language (Annex B, statement coverage).

---

## 1. Coverage definitions

### 1.1 Facts the definitions rely on

Checked against stage 0 at commit `6ae66ae` (the VM and the native
back end agree):

- **`and` and `or` on flags stop early.** The right operand is
  evaluated only when the left one doesn't decide the result: `and`
  stops on false, `or` on true (`vm.rs` `LogicStart` and
  `native/codegen.rs`, each commented "like Ada's `and then` / `or
  else`"). The checker depends on it: `x is not null and ...` proves `x`
  present on the right (R82, section 8 of the notes), and so does every
  bounds-guarded index such as `(i < n) and (a[first + i] > 0)`.
- **`xor` is not accepted on flags.** D2 decided that `xor` works on
  flags, but stage 0 refuses it: a check error (L0834, "`xor` needs bit
  patterns") where both sides are known to be flags, and L1010 at run
  time otherwise.
- **`==` and `!=` between flags are accepted**, including `a__flag ==
  true`, though D2 decided they are errors.
- **Functions have no side effects** (R37). Evaluating or skipping a
  condition can't change any variable, so early stopping is visible only
  through run-time checks (today) or proof obligations (later) in the
  skipped operand.
- **No precedence** (R14). Every mix of `and`, `or` and `not` is
  parenthesised, so a decision's structure is exactly what is written.
- **Every condition belongs to a named context or a guard** (R47, L0209),
  and every exit is a named `leave`, `restart` or `return` (R7, R8).

### 1.2 Statement

A **statement** is a construct that R13 puts on its own line and that
compiles to code:

- a declaration whose initializer runs at run time (`variable`, or a
  `constant` whose value isn't folded when checking);
- an assignment (there is no `++` or `+=`, LN-316);
- a procedure call, and `null := f(...);`;
- `leave`, `restart`, `return`, each with or without a guard;
- a context's `start` line (entering the context: its restart count is
  reset, and a for-each takes its snapshot).

Not statements: `else if`, `else` and `on` branch labels (they are
outcomes of a decision, 1.4), `end` lines, braces, comments, folded
constants (data, listed separately), `use` lines, everything in `.liner`
and `.recipe` files, `requires`/`ensures` (1.6), and ghost code.

Package-level declarations are the statements of the initialization
routine, which runs once before the entry procedure (notes 7.3).

**Statement coverage**: every statement executed at least once. With R13
it reads as line coverage.

A guarded line (`leave context_x if c;`) counts as executed when it is
reached and its condition evaluated, whether or not it jumps; the jump
is an outcome of its decision.

### 1.3 Entry and exit points

- **Entries**: each function and procedure (one entry each, no other
  way in), the program's entry procedure, and the package initialization
  routine.
- **Exits**: each `return` statement, guarded or not. `leave` and
  `restart` move within the function and are not exits.

Decision coverage and MC/DC include "every entry and every exit used at
least once". Because R7 makes every exit an explicit `return`, Taster
can list them all from the source.

### 1.4 Condition and decision

A **condition** is a flag-valued expression containing no Boolean
operator (`not` is allowed inside it):

- a comparison: `speed__knots_i > LIMIT__KNOTS_I`,
  `kind__gate == AND__GATE`, `(x__bits8 and MASK__BITS8) != 0x0` (the
  `and` here acts on bits, 5.8, and is not a Boolean operator);
- a null test: `x is null`, `x is not null` (R94);
- a flag name, field or element: `done__flag`, `front__wheel_state.locked__flag`,
  `seen__flag[first + i]`;
- a call that returns a flag, user-written or built-in
  (`warn__flag(...)`, `s.contains(x)`, `t.starts_with("on")`); the
  decisions inside the called function are counted in that function,
  and a built-in's internal branches belong to a catalogued routine
  (4.2);
- any of these under `not`;
- `true` or `false`: a **constant condition**, which can never be shown
  to change its decision, so Taster reports it (and under R100 it should
  not survive the prover).

The **Boolean operators** are `and`, `or`, `xor` on flags, and `==` and
`!=` when both operands are flags (as built; D2 decided to refuse the last two and accept `xor`, not yet built). On bit patterns
`and`, `or`, `xor`, `not` are arithmetic, not Boolean operators.

A **decision** is:

1. **every flag expression that steers control flow**, even a single
   condition: a `start` line's arm, an `else if` arm, and the condition
   of a guard (`leave … if`, `restart … if`, `return … if`,
   `return value if`);
2. **every flag expression that contains a Boolean operator, wherever
   it is written**: an initializer, an assignment, an argument, a
   returned value, a record field, an element stored in an array.

Each occurrence of a condition in a decision is a separate condition:
in `(a and b) or (a and c)` there are four conditions, not three.

A decision may sit inside a condition of another decision only through a
call (`warn__flag(...)` inside an arm); each is counted where it is
written.

Lane also has **branch points with no flag expression**. They aren't
decisions in DO-178C's sense, but each outcome must be exercised for
decision coverage, as a `switch` is in C practice:

| Branch point | Outcomes |
|---|---|
| `on` over a choice or outcome (R81, R38) | each branch; with D5, each member listed |
| `on` over a nullable value | `null`, `not null` (a condition `x is null` in all but name) |
| for-each (R76) | "take the next item" and "no items left" |
| `compare` (R20) | each of above / overlap / below; with D5, each one listed |

### 1.5 Construct by construct

| Construct | Statement(s) | Decision(s) and conditions | Decision coverage needs | MC/DC needs |
|---|---|---|---|---|
| `start context_x { … }` with no arm | the `start` line | none | the line runs | — |
| `start context_x if c { … }` | the `start` line | `c`, re-evaluated on every entry and after each `restart` (R46) | `c` true once; `c` false once (the context skipped, or a loop that ends by its arm) | each condition of `c` |
| `if a … else if b … else …` | the `start` line | `a`, then `b` only when `a` is false (R55); `else` is the false outcome of the last arm | each arm taken; each arm's decision false once (implied when a later arm or `else` runs) | each condition of each arm's decision, among the tests that reach that arm |
| arms with no `else` | as above | as above; "skip the context" is the false outcome of the last arm | the skip happens once | as above |
| `leave/restart context_x if c;` | the line | `c` | jump taken once, not taken once | each condition of `c` |
| `return if c;`, `return v if c;` | the line; also an exit | `c` | as a guard; the exit is used when taken | each condition of `c` |
| `loop_x.restarts() < N` arm | the `start` line | the comparison, a single condition | true and false; with a constant `N` both happen in any run that finishes the loop, unless a `leave` always fires first | same as decision |
| for-each `for x in a` | the `start` line | branch point: next item / none left | body entered once; the loop ends by running out once (an early `leave` doesn't count) | — |
| `on` over a choice | the `start` line | branch point | each branch | D5: each member |
| `on` over an outcome | the `start` line | branch point | each branch | D5: each member |
| `on` over a nullable | the `start` line | branch point (`x is null`) | `null` and `not null` | same |
| `is null` / `is not null` in an arm or guard | — | a condition | as its decision | as its decision |
| flag assigned from `and`/`or`/`xor` | the assignment | the expression (rule 2) | true once, false once | each condition |
| flag returned or passed with an operator | the `return` or call | the expression (rule 2) | true once, false once | each condition |
| a plain flag copy (`a__flag := b__flag;`) | the assignment | none | — | — |
| choice-indexed lookup `T[kind]` (R102) | its statement | none | — | D5: each member read |
| `requires`/`ensures` | none | none (proof obligations, 1.6) | — | — |
| compiler-inserted check (range, index, division, overflow, conversion, full collection) | none | none at source level (section 4) | — | verified as inserted code |

### 1.6 What Taster does not count at source level

- **Compiler-inserted code** (section 4): checks, conversion
  arithmetic, built-in and collection routines. Their branches aren't
  source decisions. DO-178C asks for extra verification of them at
  Level A (6.4.4.2.b, 4.4.2.b), which section 4 provides; Taster's
  source report lists them per line so a reviewer sees they exist.
- **Contracts.** In a certified build the proof lines (`-- requires`,
  `-- ensures`, loop measures and invariants, predicates; notes 12.1)
  are proof obligations and produce no code (D8, LN-150): stage 0's
  proven build has none and refuses each one not proved. A development
  build runs them as checks (L1013, L1014, L1023 to L1025), which are
  inserted code.
- **Ghost code** (notes 12.1, level 3): erased before code generation.
- **Bit-pattern logic**: arithmetic, covered by statement coverage of
  its line and by requirements-based tests.

### 1.7 Which MC/DC

DO-178C accepts several ways of showing that a condition changes its
decision on its own: holding every other condition fixed (often called
unique-cause), or holding fixed only those others still able to change
the result, which permits masking and early stopping (Annex B, MC/DC;
the change from DO-178B is noted in its appendix on differences).

**Lane's MC/DC is masking MC/DC with early stopping.** Reasons:

- `and`/`or` stop early in every engine and natively, and the checker's
  null proofs need them to (D1). A condition that isn't evaluated can't
  affect the outcome, so it is a "don't care" in an independence pair.
- Lane's conditions are often coupled, which unique-cause can't handle:
  in `(i < n) and (a[first + i] > 0)` the second can't be evaluated when
  the first is false, and `(x > 0) and (x < 10)` couples two comparisons
  through `x`.
- With pure functions (R37), a skipped condition has no effect other
  than not being evaluated, so masking loses nothing that unique-cause
  would catch.

Taster reports, per decision: its conditions, the tests that evaluated
it, the independence pair found for each condition (or why none
exists), and whether the pair is also unique-cause, so a project whose
plan asks for unique-cause can see where it holds.

For `xor` (strict, both sides always evaluated) every pair that changes
one operand changes the outcome, so `n` operands need `n + 1` tests.

### 1.8 Examples

The examples compile and run on stage 0, `xor` on flags included (D2, LN-144).
"–" means not evaluated.

**An arm with `and` and `or`:**
```
function warn__flag(speed__knots_i, flaps__flag, slats__flag) {
    return (speed__knots_i > LIMIT__KNOTS_I) and (flaps__flag or slats__flag);
} end warn__flag;
```
The returned expression is a decision (rule 2) with conditions
A = `speed__knots_i > LIMIT__KNOTS_I`, B = `flaps__flag`,
C = `slats__flag`. Four tests (`n + 1`) give MC/DC:

| Test | A | B | C | Result |
|---|---|---|---|---|
| 1 | T | T | – | T |
| 2 | F | – | – | F |
| 3 | T | F | F | F |
| 4 | T | F | T | T |

A by tests 1 and 2, B by 1 and 3, C by 3 and 4. Tests 1 and 3 differ
in C as well, but C isn't evaluated in test 1, so the pair is valid
under masking; for unique-cause, test 1 would need C false (T, T, F).

**An `else if` chain:**
```
start context_band if speed__knots_i < 100 {
    return 0;
} else if speed__knots_i < LIMIT__KNOTS_I {
    return 1;
} else {
    return 2;
} end context_band;
```
Two decisions, one condition each. Speeds 50, 120 and 170 give
decision coverage and MC/DC: arm 1 true; arm 1 false and arm 2 true;
both false (the `else`). The three `return` lines are exits and are each
used. Boundary values (99, 100, 159, 160) come from the requirements,
not from coverage (6.4.2.1).

**A guard:**
```
leave context_scan if (count__count_i == 0) or done__flag;
```
A = `count__count_i == 0`, B = `done__flag`. Tests (T, –) leaves;
(F, F) stays; (F, T) leaves. A by the first two, B by the last two.

**A guarded return, a for-each, and the exit points:**
```
function first_big__count_i_n(values__count_i[], limit__count_i) {
    start loop_scan for value__count_i in values__count_i {
        return loop_scan.restarts() if value__count_i > limit__count_i;
        restart loop_scan;
    } end loop_scan;
    return null;
} end first_big__count_i_n;
```
The guard is a decision with one condition. The for-each is a branch
point. Two exits. Two tests cover everything: one array with an item
above the limit after an item below it (guard false, then true; the
guarded exit used) and one with none above it (the loop runs out; the
final exit used).

**A counted loop that is never completed:**
```
start loop_count if loop_count.restarts() < 3 {
    leave loop_count if values__count_i[first + loop_count.restarts()] > 8;
    restart loop_count;
} end loop_count;
```
If every test leaves before three passes, the arm's false outcome is
never seen. Taster reports it, and 6.4.4.3 decides what it is: a missing
test, a missing requirement, or a bound that can never be reached
(which, under R100, the prover should reject as dead).

**`on` with a shared branch:**
```
start context_gear on gear__gear_state {
    UP__GEAR_STATE, TRANSIT__GEAR_STATE {
        write_output("0\n");
        leave context_gear;
    }
    DOWN__GEAR_STATE {
        write_output("1\n");
        leave context_gear;
    }
} end context_gear;
```
Decision coverage: two tests (one per branch). With D5 at Level A:
three tests, one per member, because the first branch means
`(gear == UP) or (gear == TRANSIT)` and MC/DC would ask for both if it
were written that way. The same holds for outcomes:
`STALE__AIRSPEED_READING, FAILED__AIRSPEED_READING { … }` needs a stale
and a failed reading.

**A nullable value:**
```
return if best__count_i_n is null;
write_output(best__count_i_n + 1);
```
One decision, one condition: a test with null and one with a value.

**A flag computed once, used later:**
```
variable gate__flag := (not warn__flag(170, false, true)) or (band__count_i(120) == 1);
```
A decision with two conditions (`not` stays inside the first). Tests:
first true; first false and second false; first false and second true.
A later `start context_x if gate__flag` is another decision with one
condition. Each is counted where it is written (D6).

**`xor` (decided for flags, D2; not yet built):**
`(left__flag xor right__flag)` needs three tests, for example (F, F),
(T, F), (F, T).

**A choice-indexed table (R102):**
```
constant LIGHTS_FOR__COUNT_I[gear_state] := {
    UP__GEAR_STATE := 0,
    TRANSIT__GEAR_STATE := 1,
    DOWN__GEAR_STATE := 3,
};
write_output(LIGHTS_FOR__COUNT_I[gear__gear_state]);
```
No decision: the lookup is one statement, and natively one load. An `on`
with three branches would have needed three tests; the table needs one
for statement coverage. With D5, Taster reports which members were read
and the Lane code standard asks for all of them at Level A, so moving
logic from `on` into a table doesn't lower the bar.

### 1.9 How Taster measures

The first Taster measures on the VM, at source level (section 7), on the
Lane IR native code is compiled from (design notes 13.11): the
instructions it counts are the ones `lane build` turns into templates.
The target design:

- **On the flight executable, without instrumentation where possible.**
  Stage 0's back end computes every condition into `rax` as 0 or 1 (a
  compare and a set, or a load), jumps after each operand of `and`/`or`
  to stop early, and then either jumps on the decision's value (an arm,
  a guard) or stores it (rule 2). The one exception is fixed (notes
  13.1a, rule 4): an arm's or a guard's condition that is a single
  comparison of two single values jumps on the compare's flags, never
  making the 0 or 1. So the listing (4.3) can mark, for each source
  condition, the one instruction after which its value is in `rax`, or
  the compare whose flags hold it, and for each decision the jump or
  store that uses it.
- On the host, single-stepping the executable reads those values
  directly, so the flight executable itself is measured. On a target,
  a jump trace gives every decision that branches; conditions, and
  decisions that are only stored, need a data trace or a test build
  with probes, whose difference from the flight build is stated and
  justified (6.2).
- This works because there is one fixed template per operation, shaped
  only by the fixed rules of notes 13.1a, and no other optimisation
  (notes 13.1). The listing checker (4.4) confirms on every build that
  each source condition has exactly one value point.
- **Only requirements-based tests count.** Taster refuses coverage from
  a test with no requirement ID (6.4.4.1.d), which needs F04's ID
  annotation.
- **Per configuration.** Coverage from a test variant (test doubles
  substituted at the `.liner` boundary, R43) counts for the packages that
  weren't replaced.

---

## 2. How Lane supports the source code review (6.3.4)

DO-178C 6.3.4 lists six things a source code review establishes. For
each, what the language does by construction, what the toolchain will
add, and what stays with the project.

### 2.1 The code does what its low-level requirements say (6.3.4.a)

- **Contracts as requirements.** `requires` and `ensures` (notes 12.1)
  state low-level requirements in checkable form; the `.liner` spec
  repeats them exactly, and L0848 checks the body agrees. Stage 0 checks
  them at run time (L1013, L1014); the prover will prove them.
- **Names carry meaning a reviewer would otherwise check by hand**: the
  unit and type in every name (R1, R3, R70), the function name standing
  for its result (R66), a nullable result visible in the name (R82),
  failure visible as an outcome type (R38).
- **No hidden behaviour to miss**: no overloading (R57), no defaults
  (R87, R91), no implicit conversion except an exact one (R25), no
  inheritance or dispatch (R85, R87), no exceptions (R38).
- **Nothing undocumented**: functions nobody calls are not compiled
  natively. With requirement IDs (F04), a report lists every compiled
  function that traces to no requirement.

### 2.2 The code follows the architecture (6.3.4.b)

- **Control coupling is the static call graph**: recursion only with a
  stated depth and a measure on every routine of the cycle (R5, L0619,
  L0940), no function values (R69), no dispatch (R85), imports listed
  item by item with no cycles (R26, L0840-L0846).
- **Data coupling is the parameter lists and results**: parameters by
  value and read-only (R37, L0606, L0624), functions write nothing
  outside themselves (L0614, L0622), no program-wide globals (R53).
  Gap: stage 0 still accepts package-level variables (notes 7.3).
- **Package boundaries are checked**: an importer sees only the `.liner`
  spec, and the body must match it (R43, L0848); types crossing the
  boundary must be the same type on both sides (L0849).
- A coupling report (F13) can therefore be generated, not reconstructed
  by hand as in C.

### 2.3 Verifiability (6.3.4.c)

- Structured, reducible control flow with named contexts and exits (R7,
  R8, R47), recursion only bounded and proved so in a proven build
  (R5, L0917), no conditional compilation (R34).
- Functions are pure (R37) and state is passed in and returned (R53),
  so any function can be tested by calling it, and a filter or
  integrator can be stepped (6.4.2.1.b).
- Test doubles replace whole bodies at the `.liner` boundary through the
  bakery (R43), so code is never edited to be tested.
- Anchored positions (R99, L0827) make each index's proof obligation
  local and readable: `x[last - 1__count_i]` states its own bound.
- No dead code (R100): once the prover exists, code that can never run
  is rejected, so every statement left is one a test can reach.

### 2.4 Conformance to standards (6.3.4.d)

- Most of a code standard is grammar, each rule with a stable diagnostic
  code (section 3). Expression complexity is bounded by R14 (no
  precedence, L0301, L0302) and R51 (retired: the shortcuts `++` and `+=` are gone, each a targeted error, L0110, L0111).
- Nesting and size limits are R41 (decided; the lint is not built, LN-662). Coupling is
  bounded by explicit imports.
- **Deviations**: rules enforced by the compiler have no deviation path
  by design. Limits a project adds on top (section 3.6) need a
  justification record (F06).

### 2.5 Traceability (6.3.4.e)

- One statement per line (R13, L0904) makes a line the unit of trace.
- Contracts sit in the `.liner` spec, next to the signature they
  constrain (R43).
- Requirement IDs on contracts, functions and tests (F04, syntax open)
  and the listing (section 4) close the chain from requirement to source
  line to object code.

### 2.6 Accuracy and consistency (6.3.4.f)

| Item in 6.3.4.f | Lane |
|---|---|
| stack usage | recursion only bounded (R5): exact stack per function from the call graph, a recursive cycle at its stated depth (native README, Stack); margin above that is asserted (256 KiB for Windows), to be derived (F08) |
| memory usage | all memory static (R5, notes 9); every size a constant (L0615) |
| fixed-point overflow and resolution | `_q` designed (R70), not built; overflow ruled out by proof (notes 5.3, 12.1); stage 0 checks at run time (L1009) |
| floating point | allowed but discouraged (R59); float rules open, open question 9 in the design notes |
| resource contention | tasks share data only through channels or protected objects (R53; notes 11.1, proposed) |
| worst-case execution time | fixed templates and the fixed rules of notes 13.1a, no other optimisation (notes 13.1); every loop bounded (R7, R76, R77); sorted collection inserts are O(n) and data-dependent (notes 10.5) |
| exception handling | no exceptions; failures are outcomes handled with `on` (R38, L0829-L0832) |
| uninitialized variables | a starting value is mandatory (notes 4.7), arrays fully initialized (R42), declarations first (R97, L0627); package-level values initialized in order (L0626) |
| cache management | DMA buffers do it inside the built-in (R62, proposed) |
| unused variables | unused imports are errors (L0845), discarded results too (L0612); **no unused-variable diagnostic yet** (F06) |
| data corruption between tasks | R53; atomicity of wide shared data open (notes 5.2) |

Lane adds items the list doesn't name but a reviewer checks anyway:
units and dimensions (R3, R96, R101, L0710-L0716), every conversion
exact or rounded as written (R25, L0715) and listed by `lane units`,
defined integer division (R65) and shifts (R63), anchored positions
(R99), and explicit decisions near thresholds (`compare`, R20).

---

## 3. Lane code standard outline (11.8)

DO-178C 11.8 says what a project's code standard covers. This outline
says, for each part, what Lane enforces itself and what a project still
writes. The aim is that a project's code standard can be "Lane edition N,
plus these limits".

### 3.1 Language and subset (11.8.a)

- **Enforced:** the edition pins the language, the standard recipe and
  the lint rules (notes 14).
- **Missing:** 11.8.a asks the standard to cite a definition of syntax,
  control behaviour, data behaviour and side effects with no ambiguity.
  Lane has only the design notes. A normative specification and formal
  grammar (open question 27) are a precondition for any project's code
  standard, and must include section 1 of this document and one integer
  semantics for every engine (ranges, R22, R86, R98, in progress).
- **Project adds:** any subset, for example no `_f` floats (R59), no
  text helpers, no collections, a ceiling on collection capacities.

### 3.2 Presentation and documentation (11.8.b)

- **Enforced:** one statement per line and `;` (R13, L0904, L0213);
  braces always (R10); `//` comments only (R40, L0108); one item per
  line with a trailing comma (R42, L0602, L0603); a silent `else`
  explains itself (R49, L0210); declarations first (R97, L0627).
- **Planned:** the canonical formatter (R11, "Tin") fixes indentation
  and line breaks; comments that repeat the code are flagged (R68);
  controlled English for comments (R90); `///` doc comments.
- **Project adds:** line length if the formatter's isn't enough;
  required doc-comment fields (requirement IDs, inputs and outputs are
  already in the signature and contracts); whether version-control
  history stands in for in-file revision history (recommended).

### 3.3 Naming (11.8.c)

- **Enforced:** unit and type in every name (R1, R3, R29, R74; checked
  against recipes, L0710); representation letter (R70, L0409); casing
  (R31, L0901, L0902; R79, L0906); context names (R39, L0401, L0402,
  L0404); function names carry their result's unit (R66, L0405, L0407);
  no value named like a function (R73, L0410); choice and outcome
  members (R80, L0804); nullable marker (R82); collection kind in the
  name (R89, R95, L0820, L0821); case-insensitive uniqueness and no
  shadowing (R28, L0604, L0607, L0846).
- **Project adds:** a vocabulary for the description part of names, an
  abbreviation list, and the units and types its recipes declare (R96).

### 3.4 Coupling and expression complexity (11.8.d)

- **Enforced:**

  | Concern | Rules and codes |
  |---|---|
  | expression complexity | R14 (L0301, L0302); R51 (L0110, L0111); R19 (L0104, L0105); R64 (L0116) |
  | changes visible | R37 (L0606, L0624, L0621); R85, R92 (L0809, L0822) |
  | side effects | functions can't call procedures or write outside themselves (L0614, L0622) |
  | coupling | R26 (L0840-L0847); R43 (L0848, L0849); R53 (not yet enforced for package-level variables) |
  | control structure | R5 (L0619); R7, R8 (L0501-L0504); R47 (L0209); R49 (L0211); unreachable code (L0508) |
  | exhaustive handling | R81 (L0811, L0812); R38 (L0829-L0832); R82, R91, R94 (L0813-L0817, L0825) |
  | indexing | R58 (L0215); R99 (L0826, L0827); R102 (L0828); R75 (L0411, L0413) |
  | units and conversions | R4, R25, R96, R101 (L0710-L0716) |
  | words from other languages | R27 (L0212) |

- **Planned:** complexity limits (R41): nesting depth, statements and
  parameters per function, conditions per decision; an unused-variable
  check (F06).
- **Project adds:** until R41 exists, its own limits and a review
  checklist for them; a maximum number of conditions per decision (an
  MC/DC cost control); limits on imports per package.

### 3.5 Tools (11.8.e)

- **Enforced:** one `lane` binary per toolchain version; no options
  that change generated code (R34); reproducible builds (R34).
- **Project adds:**
  - flight executables come from `lane build`, never from `lane run`
    (the VM is a development engine);
  - every warning (L0905, L0907, the casing warnings) is fixed or
    justified;
  - the formatter runs before review;
  - each build's `lane units` report and listing are archived with it.

### 3.6 Gaps found while writing this outline

- `xor` on flags is refused (L0834, or L1010 at run time) though D2
  decided it works (LN-144); `==` and `!=` between flags are accepted
  though D2 decided they are errors.
- Type errors decided from types alone (L1010, L1017) are check errors
  where the checker is sure of the types (L0834), and native build
  errors otherwise; the native back end compiles no stop for them
  (4.6). The checker is sure only where names carry their type; a full
  type check of single values is still to come (LN-121).
- No unused-variable diagnostic; package-level variables still accepted
  (R53) (LN-094).

---

## 4. Compiler-inserted code and `lane build --listing`

DO-178C asks, at Level A, for extra verification of object code that
adds branches or effects not visible in the source, whatever form
coverage is measured on (6.4.4.2.b and its note), and for a planned way
to find that code (4.4.2.b). This section lists every kind the stage 0
native back end inserts, and how each is traced. Status: the listing
(4.3) and the removals of 4.6 are **built** (2026-11-20); the
independent listing checker (4.4) and the published catalogue (4.5) are
not (4.7).

### 4.1 Inventory (stage 0 native back end, 2026-11-20)

**Run-time checks**, each a conditional jump to a stub at the end of
its function that calls `fail` or `fail_bounds`:

| Check | Code | Inserted at |
|---|---|---|
| index and view bounds | L1001 | every index and view whose position isn't known when compiling; none on a choice index (R102) or a constant position inside a declared array (`x[first]`, `x[last - 1__count_i]`, a constant view), which can never fail (4.6) |
| division by zero | L1002 | `/`, `rem`, `mod` |
| overflow | L1009 | `+`, `-`, `*`, `/` (`MIN / -1`), negation, `absolute_value`, unit conversions, `to_count` |
| length mismatch | L1011 | row copies, text fitted to a named text type |
| contracts | L1013, L1014, L1023, L1024, L1025 | development builds only: `-- requires` at entry, `-- ensures` at each return, a loop's invariant and measure as its block starts and its measure at each `restart`, a predicate after each store; plus a store of the calling line before each call to a function with contracts |
| negative shift | L1015 | `<<`, `>>`, `<<%`, `>>%` |
| bit-pattern range | L1017 | `to_bits8/16/32/64` (negative or too wide) |
| full collection | L1018 | `add`, a new map key, copies into a smaller collection |
| character code | L1019 | `character_from_code` |
| file errors | L1008 | `read_file` |
| ranges | L1020 | a store into a ranged whole number that `lane ranges` can't prove in range; none where it can |
| a length or size known when compiling that can't fit | L1011, L0620, L1009 (a literal beyond 64 bits) | an unconditional `fail` (catalogue STOP); the rest of the block isn't compiled |

**Arithmetic with hidden branches:**
- unit conversion (R25): 128-bit multiply, offset add with carry, a
  check of the high half, unsigned divide, then rounding by remainder
  and sign (down, up, nearest with ties to even);
- `rem` and `mod`: a special case for a divisor of -1 (the hardware
  divide faults on `MIN rem -1`), and `mod`'s sign correction (R64);
- shifts by the width or more give 0, rotations take the amount mod
  width (R63);
- `minimum`, `maximum` (a compare and jump), `absolute_value`.

**Data movement with no statement of its own:**
- zeroing a record before its fields are written (canonical bytes);
- byte copies for declarations, assignments, results, arguments;
- a temporary and a second copy when the destination is also an
  argument (`grid := step(grid);`, notes 7.2) or package-level;
- a for-each's snapshot of an array or collection its body may change;
- padding text with spaces when it is fitted (R21, R95);
- the presence byte of a nullable value; zeroing a value set to null.

**Generated routines, one per key type, emitted after the program:**
the comparison routine and the binary search routine for set items and
map keys (R88), field by field for records.

**Collection operations, inlined:** ring-buffer `add`, `without_first`,
`without_last` for queues; sorted insertion moving the nearer side for
sets and maps; `first()`, `last()`, `contains`, `index_of`; copies
between capacities.

**Runtime routines (`runtime.rs`, Windows x64 convention):** buffered
output (`out`, `out_byte`, `out_i64`, `out_hex`, `out_text`, `flush`,
`write`, number formatting); `text_size`; the text helpers
(`text_starts`, `text_find`, `text_find_last`, `parse_integer`);
`read_file`; `fail` and `fail_bounds`; the process entry point (console
handles, package initialization, the entry procedure, flush, exit).

**Frame and control glue:** function prologue and epilogue; a restart
counter, zeroed on entry and incremented on `restart`, for a for-each
(its position) and for a context whose `.restarts()` is read, and for no
other; the jumps that make contexts and `on`; the compare chain of
`on`, which doesn't test the last branch.

**Data and image:** literals, failure records and member-name tables
in `.rdata`; package-level values in `.bss`; the import table
(kernel32); the stack reserve, set to the entry procedure's computed
need plus 256 KiB.

### 4.2 Classes and how each is traced

Every byte of the executable falls in exactly one class. The listing
names the class, and an instruction with none is a build error.

| Class | What | Traced to | Verified by |
|---|---|---|---|
| **S** source template | the instructions of one source operation (a load, an add, a compare and its jump) | file, line, column; template ID | the template's own tests (once per toolchain release) plus requirements-based tests of the program |
| **H** hidden-branch template | conversion, `rem`/`mod`, shifts, `minimum`/`maximum`/`absolute_value` | file, line, column; template ID; for a conversion also the recipe line of its factor | the template's tests over its whole parameter space (sign, remainder, ties, extremes); the per-site constants are listed |
| **C** inserted check | any check in 4.1 | file, line, column; check kind; diagnostic code | in a certified build, none remain (D3); until then, the check template's tests and a justification per site |
| **M** data movement | copies, zeroing, padding, snapshots, temporaries | the statement that causes it; template ID | template tests; copy sizes listed |
| **G** generated routine | comparison and search per key type; collection operations | catalogue ID and its type parameter; the declaration that needed it | catalogue entry with requirements, tests and object-level MC/DC, per type shape |
| **R** runtime routine | `runtime.rs` | catalogue ID and version hash | catalogue entry with requirements, tests and object-level MC/DC |
| **F** frame and glue | prologue, epilogue, context counters and jumps, `on` dispatch, entry point, package initialization | the function, context or `on` line; template ID | template tests |
| **D** data | literals, records, tables, `.bss`, imports, headers | the declaration or catalogue entry | the memory map review (6.3.5) |

The point of the classes: a template or routine is verified **once**,
over every way it can be instantiated, and each build then only has to
show that its object code consists of verified instances. That is the
"additional verification" of 6.4.4.2.b done per toolchain release
instead of per program, which only works because the back end has one
fixed template per operation and no optimisation beyond the fixed rules
of notes 13.1a (notes 13.1). Each rule is a variant of a template chosen
by what the IR says, not by searching: which locals live in registers
(rule 1) is part of a function's frame (class F, `FRAME-ENTER` saves
and loads them), and the other rules choose the instructions of a
template from its operands (a literal or a variable read in place, a
compare that jumps, a scaled index), so they are verified with the
template, as its forms.

### 4.3 Listing format

`lane build file.lane --main solve --listing file.lst` writes a human
listing; `--listing-format json` writes the same content as JSON. The
build is unchanged by the flag (R34: no option changes generated code);
the listing is a report, and the same input gives the same listing, byte
for byte.

How it is made: while compiling, the code generator gives every
instruction a tag, the source line it was generated for or a catalogue
entry of inserted code (with the position that caused it), and the
encoder records where each instruction starts. The listing reads the
**finished executable**, cuts its code section at those starts, and
decodes each instruction with a decoder (`native/disasm.rs`) written
from the processor manual and sharing no code with the encoder; an
instruction that doesn't decode to exactly its recorded length, or has
no tag, is an error in the listing, never a guess. So the listing's
bytes are the executable's, and a test checks, for several programs and
Advent of Code days on both targets, that they concatenate to exactly
the code section read from the executable's headers.

```
; ==== function turned__heading (heading.lane:8) ====
;   heading.lane:8  function turned__heading(facing__heading) {
000000014000181b  55                    push rbp                   F FRAME-ENTER
000000014000181c  48 89 e5              mov rbp, rsp               F FRAME-ENTER
000000014000181f  48 81 ec 30 00 00 00  sub rsp, 0x30              F FRAME-ENTER
;   heading.lane:9  start context_turn on facing__heading {
0000000140001826  48 8b 45 10           mov rax, qword [rbp+0x10]  S
000000014000182a  48 89 45 f8           mov qword [rbp-0x8], rax   S
000000014000182e  48 8b 45 f8           mov rax, qword [rbp-0x8]   S
0000000140001832  48 83 f8 00           cmp rax, 0x0               S
0000000140001836  0f 84 05 00 00 00     je 0x140001841             S
000000014000183c  e9 0c 00 00 00        jmp 0x14000184d            S
;   heading.lane:11  return EAST__HEADING;
0000000140001841  48 c7 c0 01 00 00 00  mov rax, 0x1               S
0000000140001848  48 89 ec              mov rsp, rbp               F FRAME-EXIT
000000014000184b  5d                    pop rbp                    F FRAME-EXIT
000000014000184c  c3                    ret                        F FRAME-EXIT
...
;   heading.lane:17  return NORTH__HEADING;
000000014000186c  48 c7 c0 00 00 00 00  mov rax, 0x0               S
...
; ==== summary ====
; inserted checks omitted: 12 by the back end, 5 range checks by `lane ranges`
;   omitted  L1005 `on`             heading.lane:9:27  every case has a branch (L0811):
;            the last branch is taken without a compare, and there is no stop after the
;            branches (2 compare(s) left out)
;   omitted  L1001 index            heading.lane:28:24  a choice index: always one of its
;            4 members, below 4 (R102)
```

Each line is an address, the bytes, the instruction (branch and call
targets as addresses, with the routine or failure path they reach), the
class of 4.2, and the catalogue entry; source lines are printed as they
are written, from the file they are in (packages included, D4). The
code is grouped by function and routine group (runtime, generated
routines, entry point). After the code come the catalogue entries used,
each with what it does, and a summary: instructions and bytes per class
and per catalogue entry; each kept check (its failure path, code,
position, and the jumps to it); and each check left out, with its reason
(a choice index, a constant position, an `on`'s last branch, a body that
always returns, a restart counter nobody reads, and every range check
`lane ranges` proved).

The JSON form has the same per instruction (`address`, `offset`,
`bytes`, `text`, `class`, `item`, `routine`, `section`, `file`, `line`,
`column`), the catalogue, and the summary (`classes`, `items`,
`checks_kept`, `checks_omitted`, `errors`). Still to add for Taster
(1.9): the condition table (each condition's value point, each
decision's use and direction) and per-site constants (a conversion's
factor, a copy's size); and the source files' hashes.

### 4.4 The listing checker

A listing written by the compiler can share the compiler's mistakes.
`lane listing check day01.exe day01.lst` checks it independently:

1. decode the executable with a decoder written from the processor
   manual, **sharing no code with the encoder** (`x86.rs`);
2. confirm every byte of code and data belongs to exactly one listing
   entry, and every entry to a class;
3. confirm each class S, H, M, F and C entry matches its template's
   pattern, and each G and R entry the catalogued bytes for its version;
4. confirm every source condition has exactly one value point, every
   decision one use, and every conditional jump an entry in the
   condition table;
5. report class totals and any instruction it can't account for.

The checker is the qualified piece (section 5); the compiler and the
listing generator are not.

### 4.5 The catalogue

Each toolchain release publishes:

- every template (S, H, M, C, F) with its requirements, its pattern, and
  its tests;
- every generated routine shape (G) and runtime routine (R) with
  requirements, tests and object-level MC/DC results;
- which templates and routines changed since the previous release, so a
  project can bound its re-verification after a toolchain update
  (4.4.2.c);
- known problems, each naming the constructs it affects (4.4.1.f).

### 4.6 What R100 removes from the compiler's own output

R100 rules out code that provably never runs. Applied to the compiler's
own output, these sequences are gone (2026-11-20), without waiting for
the prover, because the compiler already knows they can't run; a test
scans the listing of a sample program for each, so they don't come back:

- bounds checks on choice indices (a choice always holds a member: the
  member count is the dimension, records are zeroed, and nothing
  computes a choice);
- bounds checks on constant positions inside a declared array
  (`x[first]`, `x[last]`, `x[last - 1__count_i]`), and on a view whose start and
  length are constant and inside;
- the L1005 trap after `on`, and the compare on `on`'s last branch,
  which is the fall-through: the checker makes `on` exhaustive (L0811),
  and the back end checks it again before relying on it;
- the L0504 trap after a function body: the checker proves every path
  ends in `return`, and the back end checks the same rule;
- the jump to the end of a context after a branch that never reaches
  its end (it returns, leaves or restarts), and jumps to the very next
  instruction (after a for-each body, after a last arm with no `else`);
- traps for type errors decided at compile time: a type error certain
  from the program (`"a" + 1`, a number as a condition, `+` on bit
  patterns, a literal too wide for its name) is a check error, L0834,
  found with the VM's own semantics on sample values of the static
  types; any type error the checker can't be sure of is a native build
  error (L0701 with the VM's message), never a compiled stop. A length or
  size known when compiling not to fit (L1011, L0620, a literal beyond
  64 bits) is still a compiled stop (catalogue STOP), as `lane run`
  stops there; making those check errors is open (LN-122);
- the restart counter of a context that never uses `.restarts()`
  (D7); a for-each keeps its counter, which is its position;
- the second call made for `last` of a call's result: a function's
  array result has a size known when compiling, so `last` is a constant.

Across the Advent of Code days built natively (2015 and 2016, 70 entry
points, each on both targets), the code is 5.7% smaller: 661,788 to
623,964 bytes on Windows, 662,361 to 624,537 on Linux, runtime included;
every output is unchanged.

Once the prover discharges range, index, division and overflow
obligations (notes 12.1, level 0), class C disappears from certified
builds entirely (D3). What remains (H, M, G, R, F) is small, fixed, and
verified once per release.

### 4.7 What stage 0 builds, and what remains

Built, following D3 for what the compiler already knows (no check that
can't fail; the other checks stay until proved), D4 (sources as
written), and D7 (counters only where `.restarts()` is read, and a bound
written `-- decreases` for never-ending contexts, LN-012):

- `lane build ... --listing <file> [--listing-format json]` (4.3), on
  both targets, matching the executable byte for byte (tested), with
  every instruction attributed to a source line or a catalogued piece of
  inserted code;
- a decoder independent of the encoder, for exactly the forms the
  encoder writes (`native/disasm.rs`), that refuses anything else;
- the catalogue entries, each with its description, in the listing
  (FRAME-ENTER, FRAME-EXIT, CALL-LINE-SAVE, CALL-LINE-SET,
  CONTEXT-COUNTER; CHK-* per diagnostic code, STOP-*;
  CONVERT, REM-MOD, SHIFT-AMOUNT, MIN-MAX-ABS; SNAPSHOT;
  ROUTINE-COMPARE, ROUTINE-SEARCH; RUNTIME, RUNTIME-IO, ENTRY);
- the removals of 4.6, and L0834 in the checker;
- `lane build --checks none` and `lane check --checks none --main <p>`
  (R115, D3): a build refuses while any class C entry remains (every
  CHK-* failure path and STOP-* statement), and lists each with its
  file, line, kind, and why it couldn't be proven (L0853), for a person
  or as JSON. A proven build that passes writes the development
  build's executable.

Still needed for full object-code verification (6.4.4.2.b):

1. **The listing checker** (4.4) (LN-153) as a separate, qualified tool
   (D9): today the listing is written by the compiler, from the
   compiler's own tags; only the decoding is independent. The checker
   must confirm every instruction against its template's pattern and
   every routine against its catalogued bytes.
2. **Template IDs per source operation** (LN-154): every instruction of
   the shared IR now has one, its opcode and machine type (`lt/i64`,
   `jump_if_false/flag`, design notes 13.11), and native code has one
   template per ID; what remains is tagging each listed machine
   instruction with the ID of the IR instruction it came from (class S
   is one entry in the listing today), so the checker can compare the
   listing with `lane ir` (LN-323), and separating class M from S where
   it isn't yet (snapshots and argument copies are; record zeroing,
   padding and ordinary copies are still under their statement).
3. **The condition table** for Taster (1.9), and per-site constants
   (LN-155).
4. **The published catalogue** (4.5) (LN-156): requirements, tests and
   object-level MC/DC per entry, per runtime routine (each routine is
   named in the listing, under one entry, RUNTIME, today), and the
   changes between releases.
5. **Data** (LN-157): the listing covers the code section; literals, failure
   records, tables and `.bss` (class D) are not listed yet, nor the
   memory map (6.3.5).
6. **Hashes** of the sources and the toolchain in the listing's header
   (LN-158).
7. **Remaining class C** (LN-221, LN-122): every check the prover can't yet discharge
   stays in a development build, so no proven build passes yet
   (LN-221 has the counts), and stops decided when compiling (L1011,
   L0620) should become check errors.

---

## 5. Tool qualification strategy (12.2)

DO-178C 12.2.1 asks for qualification when a tool removes, reduces or
automates a process and its output isn't verified; 12.2.2 sets the
level from what a tool error could do (Table 12-1). The detail is in
DO-330.

| Tool function | Replaces or automates | Output verified? | Criterion | Level at A | Lane's route |
|---|---|---|---|---|---|
| `lane build`: code generation, encoder, layout, PE writer, stack sizing | writing object code | **yes**, by the listing check, requirements-based tests on the executable, and Taster | 1 | none needed if verified (TQL-1 if not) | verify the output |
| `lane listing check` | the Level A object-code review (6.4.4.2.b) | no | 3 | TQL-5 | qualify |
| checker: rules and diagnostics | parts of the code standard review (6.3.4.d) | no | 3 | TQL-5 | qualify the rules a project relies on |
| unit checker (R96, R25, R101) | dimensional and conversion review (6.3.4.f) | no | 3 | TQL-5 | qualify |
| `lane units` | the list of conversions and roundings (derived requirements, 5.0) | reviewed | 3 | none if reviewed, else TQL-5 | review or qualify |
| `lane floats` | the list of float literals that round (LN-624), each with the float it names | reviewed | 3 | none if reviewed, else TQL-5 | review or qualify |
| prover, used only for what it automates (range, index, division, overflow: 6.3.4.f) | that analysis | no | 3 | TQL-5 | qualify; keep it a gate that never changes generated code |
| prover, used to reduce testing | robustness tests | no | 2 | TQL-4 | only if a project claims it |
| Taster | structural coverage analysis (6.4.4.2) | no | 3 | TQL-5 | qualify |
| trace reports (F04) | trace analysis (6.3.4.e, 6.4.4.1) | no | 3 | TQL-5 | qualify |
| coupling report (F13): `lane timing`'s connections and releases tables, and Taster's coupling coverage (LN-2380, LN-2381) | coupling analysis (6.4.4.2.c) | no | 3 | TQL-5 | qualify |
| stack and memory report (F08) | stack and memory analysis (6.3.4.f) | no, unless a target test confirms it | 3 | TQL-5 | qualify, or confirm on target |
| test harness (F11) | running tests and judging pass or fail | no | 3 | TQL-5 | qualify |
| formatter (R11) | nothing; it writes source that is then reviewed | yes | — | none | — |
| name renderer (Icing) | nothing if reviews read the raw text | — | 3 if reviews read the rendering | TQL-5 or none | review raw text |
| reproducibility check (F17) | regenerating the executable at the conformity review (8.3) | no | 3 | TQL-5 | qualify |
| VM | nothing in a certified process | — | — | none | development only |

Points that shape the plan:

- **The compiler is verified, not qualified.** TQL-1 for a compiler is
  impractical. Every Level A build gets the listing and its check,
  requirements-based tests run on the executable itself, and Taster's
  coverage mapped through the listing. Under 4.4.2 the compiler
  is then accepted for that one product, and nothing more is claimed.
- **Self-hosting and diverse double-compiling earn no credit** in this
  scheme. They are good engineering for Lane, not evidence for a user.
- **One binary, several functions.** 12.2.1 lets only the functions a
  project relies on be qualified, provided they are protected from the
  rest. The qualified functions (listing check, checker rules, Taster,
  trace, harness) are better built as a separate small executable in the
  same download, so protection is a property of the build, not an
  argument.
- **Almost everything is criterion 3.** Lane's design puts the expensive
  levels in one place: the compiler, which is handled by verifying its
  output. The prover moves to criterion 2 only if a project uses proof
  to drop tests.
- **The VM is not an independent oracle.** It shares the front end and
  `Interp::binary` with native code generation, so differential tests
  are a development aid, not verification of the compiler.
- **Random programs widen the differential tests, with the same
  limit.** The program generator (design notes 12.2, LN-324) makes valid
  programs from seeds and requires the VM, the VM with
  `--checks all`, and native code on Windows and Linux to agree
  exactly; each disagreement is reduced, saved with its seed, and
  entered in the register (LN-430 on). It finds bugs no hand-written
  test was aimed at, and the audit finds checks left out on a wrong
  proof. It is not independent: the engines share the front end, the
  lowering passes, the ranges (whose proofs decide which checks
  native code keeps), and `semantics.rs` (64-bit arithmetic, division,
  and constant folding); Windows and Linux share one code generator
  and differ only in the runtime and the executable format. A bug in
  shared code gives the same wrong answer on every engine and passes.
  The generator also produces only what the checker accepts, so it
  can't show the checker accepting a wrong program. It is evidence for
  the development process, not credit toward verifying the compiler.

---

## 6. Decisions the owner has made

Each question this outline raised is decided. The register entry has the
owner's words; this section says what was chosen and why it matters for
certification.

**D1. Do `and` and `or` stop early?** (LN-143)
Yes (R106): Lane's MC/DC is masking with early stopping (1.7). Early
stopping is kept for speed, and so safety and null tests can guard the
comparison that follows, as in `(i < n) and (a[first + i] > 0)` and the
null proofs through `and` (R82). Pure functions (R37) make the early
stop invisible except for which obligations apply.

**D2. `xor`, `==` and `!=` on flags.** (LN-144)
Decided 2026-11-25: `xor` works on flags, both sides evaluated. `==`
and `!=` between flags, and a comparison with `true` or `false`, are
errors: write the flag, `not`, or `xor` (`not (a xor b)` for equal).
Every Boolean operator stays visible to Taster, and a run-time type
error goes away. Not yet built (1.1 and 3.6 list what the compiler does
today).

**D3. Must every compiler-inserted check be removable by proof (R100)?** (LN-145)
Yes (R115): a certified build emits no run-time checks. Each check is a
proof obligation, and one the prover can't discharge is a compile error.
Development builds keep the checks not yet proven, as a cross-check.
Built: `lane build --checks none` refuses to build while one remains and
lists each (4.7). This removes class C from every certified build and
keeps the prover a gate. Outside-world failures handled through
outcomes don't count against it (LN-223).

**D4. The source for traceability once packages are merged.** (LN-146)
Requirements trace to both the files as written (`.lane`, `.liner`,
`.recipe`), through the spans stage 0 records, and the merged program.
Recipe lines are traced as the source of conversion factors, layouts and
generated routines.

**D5. Coverage of shared `on` branches, `compare` outcomes and
choice-indexed tables at Level A.** (LN-147)
Every member listed on a shared branch, or in a `compare` outcome list,
must be exercised. A project may opt into per-entry coverage of a
choice-indexed table in the bakery. Otherwise moving logic from an
operator expression into a shared branch or a table would lower what
testing must show.

**D6. A flag computed with operators and used later.** (LN-148)
A stored condition counts where it is computed and again, as one
condition, where it steers control flow. Taster shows a flag's later
uses beside its decision so a reviewer sees the whole logic.

**D7. Restart counters.** (LN-149)
Emit one only where `.restarts()` is read. Stage 0 native code follows
it for the counters (4.6). A never-ending context's `.restarts()` needs a
bound, written `-- decreases` (LN-012), which is built. This removes
inserted code with no source statement and the counter overflow.

**D8. Contracts in certified builds.** (LN-150)
Proof obligations only: a proven build has no code for proof lines and
refuses each one not proved (L0909, L0917). Stage 0 keeps checking them
at run time in development builds.

**D9. Packaging the qualified tools.** (LN-151)
The qualified functions (listing check, checker rules, Taster, trace,
harness) ship as a second small executable in the same download, which
also lets a project substitute other qualified tools. Protection becomes
a build fact, and the qualified code base stays small. It keeps "one
download" (notes 13.8).

---

## 7. Taster in stage 0 (`lane taste`)

Status: **built** (2026-11-20), on the VM, measuring the shared Lane IR
(LN-322); on the native x86-64 executable with `--native` (LN-2390),
object-code branches with `--object` (LN-2392), and the coupling between
a test program's tasks (LN-2380, 7.8), since 2026-12-31. It follows
D1 (masking MC/DC with early stopping), D4, D5 for `on`, and D6. It
counts `==` and `!=` between flags as Boolean operators, as the
compiler accepts them today (D2 decided to refuse them and to accept
`xor` on flags, not yet built, L0834). D3, D7, D8 and D9 don't change what
it measures: contracts and run-time checks are inserted code here (1.6),
and Taster is part of the one `lane` binary for now.

### 7.1 Use

```
lane taste day01.lane --main solve [--native [--object]] [--report text|json|none]
           [--output report.txt] [--save run1.taste] [--load earlier.taste]... [--gaps] [--checks]
lane taste brake_test.lane --main scenario         (a test program: coupling too, 7.8)
lane taste day01.lane --load run1.taste --load run2.taste      (report only)
lane taste merge run1.taste run2.taste [--save all.taste]
```

The program runs exactly as under `lane run`: same output, same errors,
same exit code. The report goes to the error stream, or to `--output`.
Coverage adds up over runs, which is how requirements-based tests are
measured: each test is a run, saved with `--save`, and the files are
combined with `--load` or `merge`. `lane help` describes the options.

### 7.2 How it measures

`ir::lower_covered` lowers the program to the same Lane IR as `lane run`
and `lane build` (design notes 13.11), builds the coverage model from the
syntax tree as it goes, and adds probe instructions (`ir/probes.rs`; the
VM counts them, `vm/probes.rs`). A probe counts, or reads the flag on
top of the stack, or the value an `on` chose; none changes the stack, a
variable or the flow of control. Without its probes the program is
exactly the one the other engines get, instruction for instruction,
with the same spans, types and check decisions: a test checks it for
every project program and every Taster test program
(`ir::Program::without_probes`). So the instructions between probes are
exactly those `lane run` executes and those native code compiles. A
test runs every AoC day under both and compares output, errors and exit
codes. On AoC 2015 day 18 (a 100 by 100 grid, 100 steps, twice) a run
takes about 1.35 times as long under Taster.

**What this establishes about object code, and what it doesn't.**
Native code is generated from the same instructions, one fixed template
per instruction kind and machine type (the template ID, LN-154), with no
optimisation beyond the fixed rules of notes 13.1a, and every
instruction of the executable is traced to its source line or to a
catalogued routine (4.3). So a statement Taster saw run is one whose
templates exist in the executable and would run on the same inputs, and
a decision Taster saw go both ways is one whose compiled jump (or
stored value) would go both ways: the source-level
measure is taken on exactly what was compiled, not on a second
translation of the source (as it was when the VM had its own compiler).
It does not establish object-code coverage (DO-178C 6.4.4.2.b): the VM
runs the instructions, not the machine code, so the branches inside a
template (a kept check's failure jump, the overflow and division paths,
a conversion's rounding, a loop of `rep movsb`), the runtime routines,
and the encoder's and layout's output are not measured, and neither is
anything that could make the executable differ from the IR (an encoder
or a template bug). The differential tests (the same programs run as
executables against the VM) and the listing check (4.4) still carry
that link, and `--native` (7.9) now measures the executable itself.

### 7.3 What it counts

| Item | As built | Section 1 |
|---|---|---|
| statement | every statement of 1.2, each `start` line, and package-level declarations (the initialization routine). A constant whose value is written only as literals (numbers, text, flags, choice members, `null`, lists and fills of them) is data, not a statement | 1.2 |
| entry | every function and procedure, counted when called | 1.3 |
| exit | every `return`: used when it runs, or for a guarded one, when its guard is true | 1.3 |
| decision | rule 1: each arm and `else if` arm, and the `if` of `leave`, `restart` and `return`, even with one condition; rule 2: every flag expression with `and`, `or`, `xor`, or `==`/`!=` between flags (D2), wherever written, except in `requires`/`ensures` (1.6) | 1.4 |
| condition | each operand that holds no Boolean operator, `not` included; `true` and `false` are reported as constant conditions | 1.4 |
| branch point | `on`: each branch, and each member, `null` or `not null` label (D5); for-each: "next item" and "no items left" (running out, not an early `leave`) | 1.4 |

Whether an expression is a flag is read from its form and the units in
names: comparisons, `is null`, `true` and `false`, names, fields and
elements whose unit is `flag`, functions whose name ends `__flag`
(R66), `contains` and `starts_with`. So `and` on bit patterns is not a
decision.

The summary gives three percentages, per file and in total:

- **statements**: statements run at least once;
- **decisions**: outcomes seen, out of both outcomes of every decision,
  every branch of each `on`, both outcomes of each for-each, every entry
  and every exit;
- **MC/DC**: conditions shown to affect their decision independently
  (a single condition is shown when its decision went both ways), plus
  each `on` label matched (D5). Full MC/DC needs 100% here and 100% of
  decisions.

### 7.4 MC/DC

Each evaluation of a decision records a **vector**: each condition true,
false or not evaluated (`-`), and the outcome. Distinct vectors are kept
with their counts and numbered in the order first seen. A pair of
vectors shows condition C when (1.7):

1. C was evaluated in both, with different values;
2. the outcomes differ;
3. C is masked in neither: no `and` above it has a false sibling and no
   `or` a true one (a sibling not evaluated masks nothing);
4. every other condition has the same value in both, or is masked or not
   evaluated in at least one of them.

`xor`, `==` and `!=` never mask, so for them every other condition must
match. A pair in which every other condition also matches, evaluated or
not, is marked **unique-cause**, and is preferred when there is one.

For a condition not shown, Taster works out every vector the
decision's structure can produce (every assignment of its conditions,
evaluated with early stopping; up to 16 conditions) and reports one that
would complete a pair with a vector already seen, or else two new ones,
or that none can (a constant, or a condition masked whenever it is
evaluated). The suggestion follows the structure only: with coupled
conditions (`(x > 0) and (x < 10)`) it may ask for a vector no input
gives, and 6.4.4.3 decides what that gap is. Vectors are recorded for
decisions of up to 31 conditions.

The spec's first example (1.8) after three tests:

```
     4         3      return (speed__count_i > LIMIT__COUNT_I) and (flaps__flag or slats__flag);
                  !! decision, flag value (returned value): true 1, false 2; MC/DC 2 of 3
                  --   A  (speed__count_i > LIMIT__COUNT_I)  shown by #1 and #2
                  --   B  flaps__flag                        shown by #1 and #3
                  !!   C  slats__flag                        NOT SHOWN: add T F T -> T  (pairs with #3)
                  --   vectors: #1 T T - -> T (x1)   #2 F - - -> F (x1)   #3 T F F -> F (x1)
```

A flag stored by a rule 2 decision is listed with the lines where it is
later used as a condition (D6).

### 7.5 Inserted checks

The checks of 4.1 are not source decisions (1.6), so they are reported
apart, for information: per kind (index and view bounds, division,
overflow, shift, range, contract, length, bit-pattern range, full
collection, character code, file), the number of sites, how often they
ran, and how often one failed, with the location of each failure.
`--checks` lists them on each line. A failure is counted against the
check that ran last when the run stopped with that check's error code.

### 7.6 Traceability and the `.taste` file

Every item carries the span of the file as written (D4): the
program's `.lane`, each package's `.lane`, and a `.liner` for the
constants its spec declares. A package's private names are shown as
`package:name`, the name with its package.

A `.taste` file is plain text, one item per line (`taster/store.rs`
documents the format): the program's path, a hash of each source file's
text, the number of runs, and each statement, entry, decision vector,
branch outcome and check with its file, line, column and counts. It is
read back only against the same sources: a changed file, or an item at
another place, is an error, so coverage is never credited to code that
didn't run.

### 7.7 Limits

- **The executable, but a counting build of it.** (LN-159) Without
  `--native`, coverage is of the shared IR as the VM runs it. With it,
  coverage is measured on an x86-64 executable with counters compiled
  in (7.9): the same templates as `lane build`, plus the probes' code,
  so `--object` measures the counting build's jumps, not the plain
  build's (LN-2392). Programs with tasks run natively only under Oven,
  which has no counters yet, so their coverage is the VM's (LN-2385).
  A decision of more than 10 conditions is refused natively (L1455).
- No requirement IDs yet (LN-160) (F04), so it can't refuse a test without one
  (1.9); the harness (F11) will name the runs.
- Choice-indexed tables (R102, D5 "each member read") are not counted,
  nor `compare` outcomes (not built) (LN-147).
- Flags are recognised by form and name (7.3), not from the checker's
  types (LN-161).
- Not qualified (section 5: TQL-5 when relied on); D9 would move it to
  the separate qualified executable (LN-151).

### 7.8 Coupling between tasks

A test program (design notes 12.2) drives a program with tasks in
logical time. `lane taste` runs its scenario exactly as `lane run`
does and, besides the source coverage of every step and the scenario,
counts the coupling items of the system, named from the bakery's
wiring (`taster/coupling.rs`, LN-2380):

| Item | Counted when |
|---|---|
| a shared value written | a write becomes visible (at the writer's deadline, or at once from outside) |
| a shared value read by each reader after a write | a job of that reader reads it with `latest` and the value was written since the start |
| a channel sent an item | `send`, or the runtime's fault, put an item on it |
| a channel sent with room, and sent when full | the send fit, or dropped the oldest item (LN-504) |
| a channel's item received by its receiver | `received` gave an item, or the item released the event task |
| `received` gave `null` | for a receiver that calls `received` (an event task never sees `null`) |
| a task released | each job, whatever releases it |

The text report lists every item with its count, marks a zero `!!` and
`NOT SEEN` as an MC/DC gap is, and gives the total; the JSON report has
a `coupling` object; a `.taste` file has a `coupling` line per item,
named rather than placed (7.6), so a run of another bakery's wiring is
refused. What is not counted yet: a value crossing a link to another
program (LN-2386), and which of several senders sent the item a
receiver took (LN-2382).

How others do it: VectorCAST and LDRA measure coupling between units as
coverage of the calls between them; Rapita's RVS traces, on the target,
which task read which variable after which write. Lane's coupling is
fixed in the bakery and its runs are in logical time, so the items are
named before the run and every run counts the same.

### 7.9 Native and object-code coverage

`lane taste --native` builds the program for this machine with each
probe compiled into counting code, runs it with lane's own streams
(output, errors and exit status are `lane run`'s), and reads its counts
back as one run (LN-2390). The executable writes them at every way it
can end: its end, an exit status, a failed check, a failed write. A
decision's MC/DC vectors go into a fixed table of 2 x 3^n slots for n
conditions, with no hashing, so each probe costs the same every time;
more than 10 conditions is refused with L1455. A check compiled inside
its parent's code is counted with it, and a run stopped partway counts
those that already passed (LN-2391). The `.taste` format is the same, so
VM and native runs merge either way, and a test compares the two count
for count on every Advent of Code example.

`--object` also counts both ways of every conditional jump in the
executable and traces each, through the listing's tags (4.3), to a
source line, an inserted check, or a runtime routine. It reports the
jumps a source decision accounts for apart from those none does (the
inserted checks' failure jumps, the overflow and division paths, the
runtime routines), each with how often it went each way: the object-code
analysis 6.4.4.2.b asks for, as evidence on what the compiler added.
How others do it: gcov and llvm-cov have the compiler add counters to
source regions and VectorCAST rewrites the source, which is what the
probes do on Lane's IR; LDRA and RapiCover measure object code or
traces of it, which is what `--object` does, kept apart from source
coverage. It measures the counting build (LN-2392).
