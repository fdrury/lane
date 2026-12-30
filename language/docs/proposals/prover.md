# Proposal: the prover

Status: **decided** (owner, 2026-11-26; LN-540 to LN-553, each in the
[findings register](../findings.md)); **phases 1 and 2 built** in stage 0,
and **phase 3's decision procedure** (section 6; what phase 2 leaves is
LN-800 to LN-809, what phase 3 leaves LN-860 to LN-867). It answers the
owner's decisions of 2026-11-26: start the
prover, with flow contracts (LN-016); checked narrowing with an
outcome, and per-variable predicates, with no `assume` (LN-017,
LN-018). It is the plan for LN-080 (the prover) and LN-321
(certificates and independent re-checking).

Two decisions changed the proposal, and the text below is written to
them: the flow contract is SPARK 2005's `-- derives x from (a, b);`,
with `(void)` for no inputs (LN-543); and the prover itself is to be
qualified (LN-541, option (c)), so the separate certificate checker of
section 5 is an interim aid while the prover grows, not the thing
qualified. The decisions are listed at the end.

It also touches these findings: LN-012 (`-- decreases`), LN-019 and R110
(the prover never changes the code), LN-032 (room in a collection),
LN-034 (a maximum length on array parameters), LN-065 (bounded
recursion), LN-145 and R115 (`--proven`), LN-150 (contracts are proof
obligations only), LN-206 (proof lines start with `-- `), LN-221 and
LN-280 to LN-284 (what keeps checks today), and LN-359 (the shape of
`ranges.rs`).

Rules used throughout: R5 (recursion only bounded, design notes 6.1b),
R22 and R98 (ranges), R27 (one meaning per keyword), R37 (functions are pure; parameters are
read-only), R38 (outcomes), R53 (no program-wide globals), R58
(`.length`), R66 (a function's name stands for its result), R81 (`on`),
R88 (sets and maps are sorted), R93 (reserved words), R97 and R112
(declarations), R99 (`x[first + i]`), R100 (no dead code), R110, and
R115.

How to read it. Section 1 lists what the prover must prove. Section 2
shows how five other systems prove the same things. Section 3 weighs
three designs for the engine and recommends one. Section 4 is the
syntax. Section 5 is certificates and the independent checker. Section
6 is the phased plan with estimates. Section 7 lists the effects on
existing rules, and section 8 what is left for later. The decisions
come last.

**The examples.** They follow today's rules and the owner's recent
decisions that are not built yet:
- ranges written `a .. b` (LN-010): `range 0 .. 120`;
- proof lines that start with `-- ` (LN-206): `-- requires`,
  `-- ensures`, `-- decreases` (LN-012);
- looping contexts named `loop_`, as built (LN-311, LN-1012);
- a literal in an expression carries its name, `1__count_i`; only `0`
  is bare (LN-317);
- fills written `{ all := 0 }` (LN-482);
- constants UPPER, variables lower case (LN-003);
- one return point, after guards (LN-483).

Syntax this proposal adds is listed under each example, after "Proposed
here".

---

## 1. What the prover must prove

### 1.1 What exists today

Stage 0 already proves one thing: that a run-time check can't fail.
`ranges.rs` (about 4,900 lines) is an interval analysis (design notes
5.2a). It gives every whole-number expression an interval, keeps facts
from conditions and guards, and knows one relation: a value at most an
array's length plus a constant. Declared ranges act as invariants,
because every store into one is checked or proved. `requires` is used
as a fact at a function's entry. Its soundness argument is written in
5.2a, and `lane run --audit-checks` runs every left-out check on the VM
to catch a wrong proof (L1090).

Its limits are deliberate: no relation between two variables (`i < n`
with `n` a variable), none between two arrays, no facts across a loop
head, no contracts proved, no loop invariants, no solver. In the Advent
of Code and the first 21 coreutils tools, 1,532 checks remain unproven
(LN-221). The reasons are LN-280 to LN-284: most need a relation
between two values.

`requires` and `ensures` are checked while the program runs (L1013,
L1014). Nothing proves them. In a proven build they must be proof
obligations only, with no code (LN-150).

### 1.2 The obligations

The prover must prove each of these, for each function and procedure,
alone (modular proof, as SPARK does):

| Obligation | Written as | Proved where | Today |
|---|---|---|---|
| A precondition | `-- requires c;` | at every call | checked at run time (L1013) |
| A postcondition | `-- ensures c;` | at the return | checked at run time (L1014) |
| A loop ends | `-- decreases e;` | at each `restart`: `e` was at least 0 and is now smaller | not checked |
| A loop invariant | `-- invariant c;` in a loop | at the first pass and after each `restart` | not written |
| Recursion depth | `-- recursion <= N;` with `-- decreases e;` | at entry, at each recursive call, and the depth once per cycle | checked at run time (L1040, L1041); proved by the ranges for a proven build (L0917) |
| No run-time error | nothing: implied by every operation | at each operation | intervals (5.2a) |
| A predicate on a value | `-- invariant c;` after a declaration | at every store | not written |
| Information flow | `-- derives x from (a, b);` | over the whole body | derived and checked (phase 1) |

**No run-time error, beyond today's intervals.** The same checks as
today (overflow, division by zero, ranges, indices, views, lengths,
argument positions, room in a collection), proved more often:
- **relations between variables**: `i < n` with `n` a variable, `j <=
  i`, `low <= high`, a counter one past its bound only after its loop
  (LN-281);
- **array lengths**: a relation between two arrays (`ys.length ==
  xs.length` as a precondition, so `for x in xs` bounds an index into
  `ys`), a view's start plus its length against the length (LN-282),
  and whole-array stores whose lengths the sizes already fix (LN-280);
- **facts across loop heads**: what a loop keeps true, inferred, or
  written as `-- invariant` where it can't be inferred;
- **contracts at calls**: a public function's `-- requires
  xs.length >= N` assumed inside it and proved at each call (LN-283,
  LN-284), and its `-- ensures` assumed after each call;
- **room in a collection** before `add` (LN-032): the size against the
  capacity, which is a relation;
- **no NaN** in floating point (R116), later (section 8).

**Loop bounds.** LN-012 decided `-- decreases e;`. The prover shows
that `e` is at least 0 at each pass and strictly smaller at each
`restart`. The upper end of `e`'s range at entry is then the loop's
pass bound, for WCET. A for-each and `restarts() < N` are bounded by
construction (design notes 6.1a). Whether they need the line too is
LN-548.

**Recursion depth.** LN-065 allows recursion with a stated maximum
depth, so the stack stays known. The prover shows that the measure is
at least 0 at entry and that each recursive call makes it smaller. The
measure's range at entry bounds the depth, and the stated depth must be
at least that. The stack is then the depth plus one, times the frame.
Built in stage 0 (design notes 6.1b): the ranges prove the three
obligations, writing the caller's measure less the callee's as a sum so
equal terms cancel.

### 1.3 Predicates, and what a type already covers

A predicate is a condition that holds for a value every time it is
read: "even", "sorted", "low at most high". A range is the simplest
predicate, and Lane writes it as a range (R22). LN-017 decided
per-variable predicates for the rest. Before writing one, check whether
a type already says it. Then nothing needs proving:

| The property | Already covered by |
|---|---|
| between two bounds | a declared range (R22) |
| present | a name without `n` (R82) |
| valid, or failed with a reason | an outcome (R38) |
| one of a few values | a choice (R80) |
| sorted, with no duplicates | a set, or a map's keys: sorted by construction (R88) |
| sorted, counting duplicates | a map from the value to its count (R88) |
| the right dimension | the unit (R25, R96) |
| a fixed number of elements | a declared size |

What remains needs a predicate: a parity or an alignment ("even", "a
multiple of 4"), a relation between two fields of a record ("low at
most high"), a relation between a value and an array's length, and an
order that a type can't hold (an array sorted with duplicates, a
queue's items in arrival order with rising time stamps). Section 4.7
gives the syntax. A predicate is proved at every store, as a range is,
and assumed at every read.

### 1.4 Information flow (`derives`)

A `derives` contract says which inputs a result may be computed from.
The prover shows the body uses no other input. "Uses" counts both data
(the input appears in the value) and control (the input decides a
condition on the way to the value). SPARK calls these `Depends`
contracts. They answer three questions certification asks:
- **data coupling** (DO-178C 6.4.4.2.c): which outputs depend on which
  inputs. The coupling report (F13) can print the checked contracts;
- **freedom from interference** (ISO 26262 parts 6 and 9): a brake
  demand that does not depend on the radio's input;
- **review**: a reviewer reads the flow from the signature, not from
  the body.

Lane needs much less than SPARK here. Parameters are read-only and
passed by value (R37), and there are no program-wide globals (R53). So
the signature already says everything a call can read and change: no
`global` contract is needed (LN-545). What is left is the flow inside:
which parameters reach the result, or each field of a record result.

### 1.5 Not in scope

- accuracy and error tracking of real numbers (R12, LN-001);
- timing (the concurrency proposal, section 4);
- properties of a whole system of tasks over time (the concurrency
  proposal, 5.2);
- proofs about the compiler itself.

---

## 2. How others do it

### 2.1 SPARK and GNATprove

SPARK is a subset of Ada with contracts as aspects: `Pre`, `Post`,
`Contract_Cases`, `Loop_Invariant`, `Loop_Variant`, `Global`, `Depends`,
and ghost code. GNATprove proves each subprogram alone, assuming its
precondition and the postconditions of what it calls. It works in two
parts:
- **flow analysis** checks `Global` and `Depends`, initialization, and
  unused assignments. It is a program analysis, with no solver;
- **proof** translates the program to WhyML. Why3 generates the
  verification conditions and sends each to SMT solvers (Alt-Ergo,
  CVC5, Z3, also COLIBRI). A run is limited by steps, so results repeat
  across machines.

SPARK users talk of levels: stone (in the subset), bronze (flow), silver
(no run-time errors), gold (key properties), platinum (full functional
proof). Loop invariants are written by hand, with some generated.
`pragma Assume` exists, and is reviewed by hand. The original SPARK
(SPARK 2005) wrote its annotations in comments, `--# pre`, `--# post`,
`--# derives X from A, B;`, and had its own simplifier and a proof
checker. Lane's `-- ` lines follow that look (LN-206).

**Lane takes:** modular proof, contracts at calls, flow analysis
separate from proof, step limits, the levels as a way to talk about
progress. **Lane leaves:** `assume` (LN-017), the external solvers as
part of the trusted chain, and `Global` (Lane has nothing for it to
name).

### 2.2 Frama-C: WP, and EVA

Frama-C analyses C annotated in ACSL, written in comments: `requires`,
`ensures`, `assigns`, `loop invariant`, `loop variant`, predicates, and
logic functions. Two of its plugins matter here:
- **WP** computes weakest preconditions. Its own simplifier (Qed)
  proves many conditions itself, and sends the rest to Alt-Ergo, Z3, or
  CVC5 through Why3. The RTE plugin adds an assertion for each possible
  run-time error, so WP proves them like any contract;
- **EVA** is an abstract interpreter over the whole program, from the
  entry point. Its default values are small sets and intervals with
  congruences; relational domains (equalities, octagons, gauges) can be
  added. It reports an alarm where it can't prove a check.

**Lane takes:** both at once. EVA's style is what stage 0 already does
(5.2a). WP's style is how contracts get proved. EVA's congruences prove
"even" and alignment cheaply.

### 2.3 Dafny

Dafny is a language built for proof: `requires`, `ensures`,
`decreases`, `invariant`, `modifies`, `reads`, `predicate`, `function`,
`lemma`, and ghost code. It translates to Boogie, which generates
conditions for Z3. It guesses many `decreases` clauses itself. Its
known problem is proof instability: a proof that passes may fail after
a small change, a new Z3 version, or a different random seed, mostly
where quantifiers are involved.

**Lane takes:** the words (`requires`, `ensures`, `decreases`,
`invariant`), and guessing a measure where a loop's shape shows it.
**Lane avoids:** unbounded quantifier reasoning in the trusted chain,
which is where instability comes from.

### 2.4 Ada's predicates

Ada 2012 attaches predicates to subtypes:
`subtype Even is Integer with Dynamic_Predicate => Even mod 2 = 0;`.
A `Static_Predicate` (a list of ranges) can drive `case` and `for`. A
`Type_Invariant` on a private type holds whenever a value is visible
outside its package. Ada checks them at run time when assertions are
on; SPARK proves them.

**Lane takes:** the predicate holds at every store and is assumed at
every read, like a range. Lane has no subtypes, so a predicate goes on
the declaration (LN-017) or on a record (LN-546), not on a type name.

### 2.5 Astrée, and EVA again

Astrée is a sound abstract interpreter for synchronous embedded C. It
was built to prove the absence of run-time errors in Airbus fly-by-wire
code with no false alarms. Its domains: intervals, octagons, filters
(digital filters, for floating point), decision trees, congruences, and
trace partitioning, with widening by thresholds. It needs no
annotations for run-time errors; it infers what loops keep true.

**Lane takes:** octagons, congruences, and thresholds from declared
ranges, inferred with no annotation. That is the shape of option (a)
below. Lane's declared ranges make it easier than for C: every value
already has a bound.

### 2.6 Summary

| System | Absence of run-time errors | Contracts | Flow | Engine | What is trusted |
|---|---|---|---|---|---|
| SPARK | proof | yes | `Depends`, `Global` | Why3 and SMT solvers | GNATprove, Why3, the solvers |
| Frama-C | EVA, or WP with RTE | yes (ACSL) | separate plugins | abstract interpretation; WP with SMT | the plugins, the solvers |
| Dafny | proof | yes | `reads`, `modifies` only | Boogie and Z3 | Dafny, Boogie, Z3 |
| Ada | run-time checks | yes (checked) | no | none | the compiler |
| Astrée | abstract interpretation | assertions only | no | its own domains | Astrée |
| Lane | abstract interpretation, then proof | yes | `derives` | its own domains and its own decision procedure | the prover, qualified (LN-541); a small certificate checker as an interim second look |

None of the five makes its proofs checkable by a separate small tool.
Lane adds one while the prover grows (section 5), though the prover
itself is what gets qualified (LN-541).

---

## 3. The engine

Stage 0 has no external dependencies. An SMT solver such as Z3 is
hundreds of thousands of lines of C++, and can't simply be linked
(R15, R52). Three designs fit that rule.

### 3.1 Option (a): extend the interval analysis

Add relational domains to `ranges.rs`, with simple symbolic reasoning:
- **octagons**: facts `±x ± y <= c` between pairs of values. They
  cover `i < n`, `i + 4 <= xs.length`, `low <= high`, and `j <= i`.
  Kept in small packs per function (as Astrée does), so the cubic cost
  of closing an octagon stays small. Difference-bound matrices (`x - y
  <= c` only) are a cheaper first step;
- **congruences**: `x = a mod m`, for "even", alignment, and strides;
- **lengths as values**: `xs.length` and `q.size()` become ordinary
  subjects in the octagon, so relations between arrays follow;
- **widening with thresholds** taken from declared ranges, so a loop's
  facts settle fast and land on the bounds the program means;
- **symbolic facts**: `x == e` for a simple expression `e`, kept until
  something in `e` is stored.

What it proves: absence of run-time errors in most of the cases LN-280
to LN-284 list, `-- decreases` when the measure is linear, preconditions
at calls when they are relations of this kind, and simple predicates
(parity, `low <= high`). It infers loop invariants of its own shapes,
with no annotation.

What it can't prove: an `-- ensures` that needs case reasoning beyond
the domain (`minimum` of two values, then a relation to a third), a
product of two variables, anything about all the elements of an array.

Cost: about 3,000 to 5,000 more lines in `ranges.rs`. It is decidable
and deterministic, and runs in milliseconds to seconds per function.

### 3.2 Option (b): a small decision procedure in Rust

Write a procedure that decides the formulas contracts produce, in
Lane's own code:
- **linear integer arithmetic**: the simplex method over exact
  rationals, with branch-and-bound and cutting planes for integers;
  or the Omega test (Pugh), which decides Presburger arithmetic without
  quantifiers directly. Both need numbers wider than 64 bits, so a
  small arbitrary-precision integer package comes with it;
- **uninterpreted functions** by congruence closure: a call to a pure
  function (`sorted__flag(xs)`), whose body the procedure doesn't see,
  is equal for equal arguments. Pure functions (R37) make this sound;
- **arrays** by read-over-write: an element after a store is the stored
  value at that position and the old one elsewhere;
- **a combination** of the three (Nelson-Oppen), and a simple search
  over the cases a formula's `or` and `if` produce.

Verification conditions come from the program by weakest preconditions
over the Lane IR (design notes 13.11), with loops cut at their heads by
invariants. The invariants come from option (a) first and from
`-- invariant` lines where (a) falls short.

What it proves: contracts in linear arithmetic with calls and array
elements, `-- decreases` and `-- recursion`, written loop invariants,
and predicates. Quantifiers ("every element is at most the next") are
not in this fragment. A decidable fragment that holds them (the array
property fragment, Bradley, Manna and Sipma) can come later (LN-551).

Cost: about 6,000 to 10,000 lines. Decidable for its fragment, with a
step limit so that a hard formula is reported unproven rather than run
forever. Products of two variables are only bounded by intervals and
case splits.

### 3.3 Option (c): an external solver as a helper, with a checker

Emit each verification condition to an external solver (Z3, CVC5),
called as a separate program if it is installed. The solver is not
qualified and not trusted. What counts is a proof the solver returns,
re-checked by a small proof checker inside Lane.

What it proves: everything the solver can, including nonlinear
arithmetic and quantifiers, by heuristics.

The cost is in the checker. Solver proof formats (CVC5's Alethe and
LFSC, Z3's proof terms) are large and change between versions. A
checker for them is a big program in its own right. The solver is
outside the build, so a project that relies on it depends on a
specific solver version being present. Results vary with versions and
seeds (Dafny's instability, section 2.3).

### 3.4 The three weighed

| | (a) relational domains | (b) own decision procedure | (c) external solver and checker |
|---|---|---|---|
| Zero dependencies | yes | yes | the solver is outside; optional only |
| What it proves | run-time errors, simple relations, inferred loop invariants | (a) plus contracts, written invariants, `decreases`, recursion, predicates | (b) plus nonlinear arithmetic and quantifiers, by heuristic |
| Annotations needed | none | `-- invariant` where (a) can't infer | as (b), plus help for the solver |
| Same answer every run | yes | yes, with step limits | no: versions and seeds change results |
| Speed | milliseconds to seconds | fast on small conditions; step-limited | seconds to minutes, can time out |
| Certificates | an invariant at each loop head, re-checked | a short arithmetic proof per condition | the solver's proof, in its own format |
| What must be qualified | the checker only | the checker only | the checker of the solver's format, which is large |
| Size | 3,000 to 5,000 lines | 6,000 to 10,000 lines | 1,000 lines to call it, plus a large checker |

### 3.5 Recommended: (a), then (b), with certificates; (c) later as a hint only

Build (a) first, inside `ranges.rs`: it is what proves run-time errors
absent, which every proven build needs, and it needs no annotations.
Then build (b) for contracts. Both write certificates in one simple
format of Lane's own (section 5), and a small separate checker accepts
or rejects them. Neither the analysis nor the procedure then needs to
be qualified: their output is verified.

Option (c) can come much later as a helper that only suggests: an
invariant, a case split, an instantiation. Its suggestion counts only
when Lane's own procedure turns it into a certificate the checker
accepts. Then it adds no dependency to the build and nothing to the
trusted chain (LN-540).

### 3.6 Same answer on every machine, and R110

**Step limits, not time limits.** Every search the prover makes is
limited by a count of steps written in the compiler, not by seconds.
The same source gives the same result on every machine, as SPARK's
`--steps` does.

**The prover only gates (R110).** Code generation follows fixed rules.
Today the interval rules of 5.2a are such a rule: a development build
leaves out a check they prove. LN-542 asks how far that goes. The
recommendation:
- the relational domains of option (a) join the fixed rules. They are
  deterministic and specified in the design notes, as 5.2a is. A
  development build leaves out what they prove, and the audit runs
  those checks on the VM;
- the decision procedure (b) only accepts or rejects. Its results
  never change a development build;
- a proven build emits no run-time checks at all, by rule (D3 (a)),
  and is refused unless every check and contract is proved by (a) or
  (b).

So the code depends only on the source, the declared ranges, the fixed
rules, and the build mode, never on the prover's search. The one
change: a proven build may differ from the development build in two
things, the checks only (b) proved and the proof lines a development
build runs (4.10). The listing shows each, with its certificate's
number. Design notes 13.1 says today that both builds write the same
executable; that sentence would change (section 7).

---

## 4. Syntax

### 4.1 Where proof lines go

A proof line starts with `-- ` (LN-206) and ends with `;`. It is not a
statement and produces no code in a proven build (LN-150). It goes:
- **after a signature**, before `{`: `-- requires`, `-- ensures`,
  `-- derives`, `-- recursion`, and the function's `-- decreases`;
- **first in a loop's body**, before its declarations: `-- decreases`
  and `-- invariant`;
- **right after a declaration** (a variable, or a field in a record):
  `-- invariant`, the value's predicate.

A proof line may name parameters, constants, the function's result by
the function's name (R66), and, in a loop, the loop's variables and
`restarts()`. It needs no `old`: parameters never change (R37), so an
`-- ensures` reads them as they were at the call.

A proof line may call pure functions. The prover uses a called
function's own `-- ensures`, and, for a function with no loop, its body.
A function called in a proof line must itself be free of run-time
errors, so the proof line can't fail.

### 4.2 Contracts: `-- requires`, `-- ensures`

A limiter: the result moves at most one step from the old value towards
the target.
```
// law.lane
constant STEP__NEWTONS_I := 50;

function limited__newtons_i(target__newtons_i range 0 .. 8000,
        old__newtons_i range 0 .. 8000) range 0 .. 8000
-- ensures limited__newtons_i <= old__newtons_i + STEP__NEWTONS_I;
-- ensures limited__newtons_i >= old__newtons_i - STEP__NEWTONS_I;
-- derives limited__newtons_i from (target__newtons_i, old__newtons_i);
{
    return minimum(maximum(target__newtons_i, old__newtons_i - STEP__NEWTONS_I),
            old__newtons_i + STEP__NEWTONS_I);
}
```
The intervals prove the result's range. The two `-- ensures` need the
decision procedure: `minimum` and `maximum` become two cases each, and
each case is linear. Every caller may then assume both lines after the
call.

A sum over the first `used__count_i` items of any-length array:
```
// totals.lane
constant MAX_ITEMS__COUNT_I := 4_096;
constant MAX_ITEM__COUNT_I := 1_000;

function total__count_i(items__count_i[] range 0 .. MAX_ITEM__COUNT_I,
        used__count_i range 0 .. MAX_ITEMS__COUNT_I) range 0 .. 4_096_000
-- requires items__count_i.capacity() <= MAX_ITEMS__COUNT_I;
-- requires used__count_i <= items__count_i.capacity();
-- ensures total__count_i <= MAX_ITEM__COUNT_I * used__count_i;
{
    variable sum__count_i range 0 .. 4_096_000 := 0;
    start loop_add if loop_add.restarts() < used__count_i {
        -- invariant sum__count_i <= MAX_ITEM__COUNT_I * loop_add.restarts();
        sum__count_i := sum__count_i + items__count_i[first + loop_add.restarts()];
        restart loop_add;
    } end loop_add
    return sum__count_i;
}
```
- The index is proved by a relation: `restarts() < used__count_i <=
  items__count_i.capacity()`. Today's intervals can't, since `used` is a
  variable (5.2a, limits). Option (a) does, with no annotation.
- The store into `sum__count_i` needs the loop invariant: the sum grows
  by at most 1,000 a pass. Octagons can't hold `1000 * r`, so it is
  written. The prover checks it holds at the first pass and after each
  `restart`.
- `restarts() <= used__count_i` at the loop's head is inferred by (a).
  With the written invariant, it gives the `-- ensures` at the exit.
- The first `-- requires` is LN-034's maximum length (LN-034 writes it
  `capacity()`; for an array it is `.length`, R58).
- At every call, the caller must prove both `-- requires` lines.
  Today they are checked when the program runs (L1013).

Proposed here: `-- invariant` in a loop (LN-549). Everything else is
decided or exists.

### 4.3 Loop bounds: `-- decreases`

Euclid's algorithm, a loop with no counter:
```
function divisor__count_i(a__count_i range 1 .. 1_000_000,
        b__count_i range 1 .. 1_000_000) range 1 .. 1_000_000 {
    variable x__count_i range 1 .. 1_000_000 := a__count_i;
    variable y__count_i range 0 .. 1_000_000 := b__count_i;
    start loop_euclid if y__count_i > 0 {
        -- decreases y__count_i;
        constant REST__COUNT_I := x__count_i rem y__count_i;
        x__count_i := y__count_i;
        y__count_i := REST__COUNT_I;
        restart loop_euclid;
    } end loop_euclid
    return x__count_i;
}
```
The prover shows `y__count_i >= 0` at each pass (its range) and that
the new `y` (`x rem y`, which is below `y` when `y > 0`) is smaller at
the `restart`. The pass bound for WCET is the upper end of `y`'s range,
1,000,000. That bound is true but loose; a tighter one needs a stated
bound, which is left for later. The store `x__count_i := y__count_i`
is proved in range by the arm's condition, `y > 0`.

A for-each, and `if loop_x.restarts() < N`, show their bound in their
head, and need no line (LN-548); nor does a counter the ranges find
(design notes 5.2). Built in phase 2: a loop of one block that restarts
with none of these needs `-- decreases`, a warning in a development
build and an error in a proven one (L0955, `lane ranges` lists each). A
measure written is proved when it is a sum of variables each of whose
stores in the loop moves it down or not at all, one of them on every
pass, and it is at least 0 where the block starts; the listing then
gives the pass bound for timing analysis (WCET). Euclid's measure above
isn't a step (`x rem y`), so a development build checks it when it runs
(L1024) and a proven build refuses it until phase 3.

### 4.4 Loop invariants: `-- invariant`

`-- invariant c;` first in a loop's body says `c` holds every time the
loop's arm starts. It is proved at the first pass and after each
`restart`, and assumed inside the body and at the exit. The prover
infers what option (a)'s domains can hold, so most loops need none.
When a proof fails for lack of one, the message names the loop and
shows what the prover did infer, so the writer adds only the missing
part (LN-549). `total__count_i` above shows one.

Built in phase 2: the bound of a running sum or a counter with a
declared range is inferred from its stores, each step times the passes
the loops around it can make (the closed form `range ?` uses), and a
store it proves in range keeps no check; where inference fails, the
listing and `--proven` say which invariant to write. A written
`-- invariant` is a fact where the block starts (a development build
checks it there, L1023); proving it is phase 3 (LN-807).

### 4.5 Recursion: `-- recursion`

A parser for bracketed expressions recurses once per bracket. The depth
is stated, and a measure shows it:
```
constant MAX_NESTING__COUNT_I := 32;

// The value of the bracketed expression that starts at at__count_i.
function value__count_i(line__text, at__count_i range 0 .. 4_095,
        nesting__count_i range 0 .. MAX_NESTING__COUNT_I) range 0 .. 1_000_000
-- requires line__text.capacity() <= 4_096;
-- recursion <= MAX_NESTING__COUNT_I;
-- decreases MAX_NESTING__COUNT_I - nesting__count_i;
{
    variable inner__count_i range 0 .. 1_000_000;
    return 0 if nesting__count_i == MAX_NESTING__COUNT_I;
    ...
    inner__count_i := value__count_i(line__text, at__count_i + 1__count_i,
            nesting__count_i + 1__count_i);
    ...
    return inner__count_i;
}
```
- At each recursive call the measure is at least 0 and becomes smaller.
  Its range at entry is 0 to 32, so there are at most 32 nested calls
  below the first. The stated depth, 32, must be at least that.
- The stack is 33 frames of this function, which the stack report (F08)
  adds up.
- Functions that call each other in a cycle share one stated depth,
  written on each, and each has a measure in its own parameters; a call
  compares the callee's measure, with the arguments put in, against the
  caller's.
- Native code has a frame per call, and sizes the stack from the depth
  (design notes 6.1b).

Decided and built: `-- recursion <= N;` (LN-550).

### 4.6 Information flow: `-- derives`

```
function demand__newtons_i(travel__millimetres_i range 0 .. 120,
        speed__kilometres_per_hour_i range 0 .. 300,
        mode__drive_mode) range 0 .. 8000
-- derives demand__newtons_i from (travel__millimetres_i, mode__drive_mode);
{
    ...
}
```
The compiler computes, for the result, every parameter that reaches it
by data or by control, and refuses the function if
`speed__kilometres_per_hour_i` does. A parameter that is listed but
never used is a warning: the contract is wider than the code.

A record result can say it field by field:
```
function controlled__brake_state(old__brake_state, pedal__pedal_reading)
-- derives controlled__brake_state.force__newtons_i
--         from (old__brake_state.force__newtons_i, pedal__pedal_reading);
-- derives controlled__brake_state.lost__flag from (old__brake_state.lost__flag);
{
    ...
}
```
A long proof line continues on the next line, which also starts with
`-- ` (built, L0112). A result that depends on nothing is written
`from (void)`, as an empty parameter list is.

- **Derived everywhere.** The flow is computed for every function and
  procedure, written or not, and printed by the coupling report (F13).
- **Required** only on a package's public functions and procedures, in
  a proven build (LN-544). Inside a package the derived flow is enough.
- **No `global`** (LN-545): parameters are the only inputs (R37, R53).
  Stage 0 still accepts package-level variables (design notes 7.3);
  they go, rather than a `-- global` line coming in.
- **The outside world.** For now, a procedure's reads and writes of the
  outside world (files, output) are reported, not written in
  `derives`. Connections between tasks are parameters, so they are
  covered (the concurrency proposal, 5.1).
- **The word `on`.** `on` already means "act on a choice, outcome, or
  nullable value" (R81). `depends … on` gives it a second meaning,
  against R27. LN-543 weighs it against `from`, and against SPARK
  2005's `derives … from`. Recommended: `on`, for the owner's own
  words and plain English; the proof line's `-- ` sets it apart.

Decided: `-- derives x from (a, b);` (LN-543, LN-544). Built in phase 1:
`flow.rs` derives every routine's flow, `lane flow` prints it, a
written line must list every input the flow finds (L0914), an input
listed but unused is a warning (L0915), and a proven build needs the
line on every public routine of a package (L0916).

### 4.7 Predicates: `-- invariant` on a declaration

A per-variable predicate (LN-017) is an `-- invariant` line right after
the declaration. It holds after every store, and every read may assume
it:
```
variable wheels__count_i range 0 .. 64 := 0;
-- invariant (wheels__count_i rem 2__count_i) == 0;
...
wheels__count_i := wheels__count_i + 2__count_i;
```
The store is proved by the congruence domain: an even value plus 2 is
even. A store of a value from outside is proved only through checked
narrowing (4.8).

A relation between fields goes on the record, in its recipe, after the
fields. It holds for every value of the record, wherever it is stored:
```
// window.recipe
record window {
    low__millimetres_i range 0 .. 120;
    high__millimetres_i range 0 .. 120;
    -- invariant low__millimetres_i <= high__millimetres_i;
}
```
- On a parameter, a predicate is a `-- requires`, so a parameter takes
  no `-- invariant` line. On a result, it is an `-- ensures`.
- An array's elements can't be related to each other yet ("sorted"):
  that needs quantifiers (4.9). A set is sorted by construction (R88).
- A predicate on a unit (every value in `millimetres` is even) is not
  proposed: a unit is a dimension and a scale, not a constraint.

The word: one `invariant`, with one meaning in both places: "this
holds every time it is read" (a value) or "every time the loop's arm
starts" (a loop). LN-546 asks where predicates go and which word.

Proposed here: `-- invariant` after a declaration and in a record
(LN-546).

### 4.8 Checked narrowing

A value from outside enters with its raw range (R100). Narrowing
validates it into a destination with a tighter range (and predicate),
as live code with an outcome, so every case is handled (LN-017,
LN-018):
```
// pedal.lane
function pedal__pedal_reading(raw__millimetres_i range -32_768 .. 32_767) {
    variable travel__millimetres_i range 0 .. 120;
    variable valid__flag;
    start context_raw on narrow(raw__millimetres_i to travel__millimetres_i) {
        FITS__NARROWED {
            valid__flag := true;
            leave context_raw;
        }
        TOO_LOW__NARROWED, TOO_HIGH__NARROWED {
            travel__millimetres_i := 0;
            valid__flag := false;
            leave context_raw;
        }
    } end context_raw
    return pedal_reading {
        travel__millimetres_i := travel__millimetres_i,
        valid__flag := valid__flag,
    };
}
```
- The target is the destination's declaration: its range, and its
  `-- invariant` if it has one. The range is written once, where the
  value lives, and not repeated in the narrowing.
- In `FITS__NARROWED` the value has been stored into the destination,
  converting its unit as any store does (R25). The other branches don't
  store it, so they assign it themselves or don't read it (R112's
  definite assignment does the rest).
- `Narrowed` is a built-in outcome: `FITS__NARROWED`,
  `TOO_LOW__NARROWED`, `TOO_HIGH__NARROWED`, and `INVALID__NARROWED`,
  which is present only when the destination has an `-- invariant`
  (not built: L0951, LN-800). Every member present is handled (R81),
  `FITS__NARROWED` in a branch of its own (L0954).
- The compare is live code, not a check: nothing to prove, nothing
  for `--proven` to refuse. It counts as validation where the value
  enters (R100), and the listing marks it so.
- Narrowing is not the only way: a guard (`leave context_x if raw >
  120;`) before an ordinary store is proved too. Narrowing is the form
  that names every failure, and that reports list as validation.

Decided (LN-547, K9): `narrow(raw to dest)`, `to` freed by `..` ranges.
Built in phase 2 (`narrow.rs`): the narrowing becomes the compares and
the store it stands for, which every engine runs, and the store needs no
check. The value is a name or a field that isn't nullable (L0952), of
the destination's unit (L0953, LN-801); the destination a local
variable with a declared range (L0950). Ada writes the same check as a
membership test (`if Raw in Travel_Range then`), and Rust's `try_from`
returns an error the caller must handle, as the branches are here.

### 4.9 Quantifiers (later)

"Sorted", and other properties of all the elements of an array, need a
quantifier. R69 forbids aggregate forms in code. In proof lines only,
LN-551 proposes:
```
-- ensures for all k in 0 .. (xs__count_i.capacity() - 2__count_i):
--         xs__count_i[first + k] <= xs__count_i[first + k + 1__count_i];
```
`for` and `all` are already reserved; here they keep the meaning "each
element". The prover would accept only the array property fragment
(indices bounded by linear ranges, elements compared without index
arithmetic on them), which is decidable. It is phase 4.

### 4.10 In development builds

A development build runs every `-- requires`, `-- ensures`, and
`-- invariant` (on loops and values) as a run-time check, as stage 0
runs contracts today (L1013, L1014). A failure stops the program with
the line's text. `-- decreases` is checked at each `restart`, and
`-- recursion` (with the routine's measure) as each routine of a cycle
is called (L1040, L1041). `-- derives` has no run-time form. The
audit (`--audit-checks`) also runs every proof line the prover proved,
and reports a failure of one as a soundness failure (L1090). A proven
build has none of this code (LN-150).

### 4.11 New reserved words

`decreases` (decided, LN-012), `invariant`, `derives`, `from`, `recursion`,
and `narrow`, all reserved now. `on`, `for`, and `all` are reused, and
`to`, which ranges written `..` free, joins `narrow` (K9), so `into` is
not needed.

---

## 5. Certificates and the checker

### 5.1 Why

A prover that removes checks or replaces tests must be trusted. DO-178C
asks for qualification of a tool whose output isn't verified:
TQL-5 for the prover used as an analysis, TQL-4 if a project uses
proof to drop robustness tests (certification.md, section 5). Qualifying
an abstract interpreter and a decision procedure is costly; each change
to either needs requalifying.

LN-321 proposed the way out, CompCert's validator pattern: each proof
produces a certificate, and a small separate checker re-verifies it, so
that only the checker needs qualifying. The owner chose otherwise
(LN-541, option (c)): **the prover itself is qualified**. A separate
checker may still be used to get moving, as an interim aid: a second,
independent look at what the prover claims while it grows, catching a
wrong proof early. It is not part of the qualification argument, and
the format and checker below describe that aid. (Compare: SPARK's
GNATprove and Astrée are qualified themselves; CompCert's register
allocator is checked by a verified validator instead; Lane follows the
first for the record and borrows the second as a development aid.)

**Built in phase 1** (`proofcheck.rs`, `lane proof`, design notes
5.2a): the certificate starts simpler than 5.2's, matched to today's
interval proofs. It holds the header (format, IR hash, rules), a
*claim* for each whole number's range as the IR declares it, and an
*obligation* for each left-out check with the prover's reason as a
comment. The checker shares no analysis with `ranges.rs`: it keeps a
claim only if every store into its slot keeps it, by its own
flow-insensitive intervals (dropping claims until the rest hold by
induction), and re-verifies an obligation when its intervals show the
check can't fail. On the 50 Advent of Code `solve` entry points it
re-verifies 708 of 2,374 left-out checks; the rest need facts from
conditions, lengths, and counters, which its domain doesn't have yet
(LN-602). It reads the IR in memory, not yet the `lane ir` text
(LN-603). The steps of 5.2 came with the decision procedure (phase 3):
each proof line it shows is a `decided` entry (its atoms, the
hypotheses it uses as clauses, the line denied, then `split`, `branch`,
`sum`, `cut`, and `contradiction` lines), which the checker replays in
its own arithmetic, with whole numbers of any size, taking the
hypotheses as given (LN-863).

### 5.2 What a certificate holds

One text file per program, `<program>.proof`, written by `lane build`
and `lane check --proven`. For each obligation it holds what the
checker can't easily find, and nothing the checker can work out itself.

```
lane-proof 1
ir sha256:4be0c7...91c2        ; the `lane ir` text it proves
rules 2                         ; the proof rules' version (design notes)

; s: sum__count_i, r: loop_add.restarts(), u: used__count_i,
; n: items__count_i.capacity(), e: the element read

; the invariant at the head of loop_add, instruction 40, one line each
invariant I1 at 40
    i1: s - 1000 r <= 0         ; written (totals.lane:14:9)
    i2: r - u <= 0              ; inferred
    i3: -r <= 0                 ; inferred
  entry by sum(), sum(1 h2), sum()
                                ; s = 0, r = 0; h2: -u <= 0 (u's range)
  kept  by sum(1 i1, 1 h4), sum(1 h1), sum(1 i3)
                                ; h1: r - u <= -1 (the arm's condition)
                                ; h4: e <= 1000 (the elements' range)

; the index in total__count_i, totals.lane:15:44
obligation O7 bounds at 52 under I1
  goal r - n <= -1, -r <= 0     ; restarts inside items__count_i
  by sum(1 h1, 1 h5), sum(1 i3)
                                ; h5: u - n <= 0 (the second -- requires)

; the second -- ensures of limited__newtons_i, law.lane:6:4
; x: the result, o: old__newtons_i, m: maximum(target, o - 50)
obligation O12 ensures at 9
  goal o - x <= 50
  split minimum at 7            ; x is m, or x is o + 50
    first  by sum(1 h3)         ; h3: o - m <= 50 (from the maximum)
    second by sum()             ; o - (o + 50) <= 50 by arithmetic
```
Each obligation names:
- **where**: the IR instruction and the source position, and its kind
  (bounds, overflow, division, range, length, room, requires at a call,
  ensures, decreases, recursion, invariant, predicate, narrowing);
- **the cut points**: the invariant at each loop head the path crosses,
  with how it was found (written or inferred), and the proof that it is
  kept;
- **the goal**, written out for a reader, though the checker derives
  it again itself;
- **the proof**, in a few kinds of step:
  - `sum(k1 h1, k2 h2, ...)`: a sum of hypotheses with non-negative
    whole multipliers, which must give the goal, or a contradiction
    such as `0 <= -1` (Farkas's lemma: this is how a linear proof is
    checked). `sum()` means the goal holds by arithmetic alone, once
    the stored values are put in;
  - `cut(f, d)`: divide an inequality with whole coefficients by `d`
    and round its constant down, sound for whole numbers
    (Chvátal-Gomory);
  - `split t <= c`: two cases, `t <= c` and `t >= c + 1`, each with its
    own proof (built as `branch bN c`, branch-and-bound's step, LN-860);
    `split minimum` (or `maximum`) at an instruction: its two cases;
  - `equal a b by ...`: congruence-closure steps for pure calls;
  - `read a i j`: an array element after a store, at the same or another
    position (built as hypotheses, McCarthy's rules over a chain of
    element stores, LN-861, LN-2272);
  - `mod x m r`: a congruence fact;
- **derives**: for each output, the inputs that reach it, each with one
  path (data or control) through the IR, so a reviewer can see why.

Hypotheses (`h1`, `h2`, ...) are numbered by the checker as it builds
the path's conditions, in a fixed order, so the certificate only refers
to them. Numbers are whole numbers of any size, in decimal.

### 5.3 What the checker does

The checker is a separate small program (`lane-proof-check`, or in the
second executable of certification D9). It shares no code with the
compiler. It reads two files: the IR text (`lane ir`, design notes
13.11) and the certificate. For each obligation it:
1. finds the instruction and the check or proof line in the IR (proof
   lines are carried in the IR as obligations, printed in source form);
2. builds the path's hypotheses itself, from the IR: the declared
   ranges, the conditions of the jumps taken, the stores, the
   `-- requires` at the entry, the `-- ensures` of each call, and the
   invariants the certificate gives at the loop heads;
3. derives the goal from the check's kind, and compares it with the
   certificate's;
4. replays the proof steps in exact arithmetic;
5. checks each invariant: it holds at entry, and each path from the
   loop head back to it keeps it;
6. for `derives`, recomputes the flow from the IR (data and control
   dependence) and compares it with the contract.

It answers yes or no for each obligation, and a proven build needs yes
for all. It never searches: no widening, no simplex, no case
selection. Every step is a fixed computation on numbers it is given.
That is why it can be small: about 4,000 to 5,000 lines of Rust (an IR
reader, the path builder, linear forms over big whole numbers, the
proof steps, the flow check, and its report), against 10,000 to 15,000
for the prover. It is a good early program to rewrite in Lane.

### 5.4 What it still trusts

- **The IR is the program.** The checker proves the IR, and native
  code is checked against the IR by the listing check (certification
  4.4). A bug that lowers a source line wrongly into the IR is caught
  by the trace from source to IR and by tests, not by the checker.
- **The proof rules.** The meaning of each instruction for the checker
  (its hypotheses) is written in the design notes, and reviewed. It
  must match `semantics.rs`; the audit and the random-program tests
  compare them.
- **Itself.** Hence its qualification, below.

### 5.5 Qualification

Decided (LN-541): the prover is qualified, as certification.md section
5's prover rows say (TQL-5 as an analysis; TQL-4 if a project uses
proof to reduce testing). The checker is a development aid only, so it
needs no qualification of its own. The option weighed and not taken:

| Tool | Output verified? | Level at A |
|---|---|---|
| prover (`ranges.rs` domains, decision procedure) | yes, by the checker | none needed |
| checker, proof used as an analysis | no | TQL-5 |
| checker, proof used to reduce testing | no | TQL-4, only if a project claims it |

---

## 6. Phased plan

Each phase is useful on its own and is measured with `lane check
--proven` over the Advent of Code and coreutils (LN-221). Estimates are
rough, in agent time and tokens.

### Phase 1: proof lines, contracts at calls, certificates for today (built)

| Piece | Agent time | Tokens |
|---|---|---|
| `-- ` proof lines in the grammar, lexer, parser, and editors (LN-206): all six kinds, lexed, parsed, and checked by every pass; a development build runs requires, ensures, loop invariants and measures, and predicates | 2 to 3 hours | 5 to 8 million |
| `-- requires` shown at every call by the intervals, `-- ensures` at every `return`; a proven build has no code for proof lines and refuses those not proved (LN-283, LN-284, LN-552) | 3 to 5 hours | 8 to 12 million |
| `-- derives`: the flow of every routine, the check of written lines, `lane flow` (LN-543, LN-544) | 2 to 3 hours | 5 to 8 million |
| Certificate format, and the interim checker, for today's interval proofs (LN-321, LN-541) | 8 to 12 hours | 20 to 30 million |

Built (design notes 5.2a and 12.1), with these left for later: an
`-- ensures` assumed after its call (LN-600); the checker's domain
(conditions, lengths, counters) and reading the IR text (LN-602,
LN-603); predicates in records (LN-546); loop lines in a context of
several arms (LN-604).

Useful first because it puts proof material where every compiler reads
it before the prover grows, and contracts at calls clear checks with no
new engine.

### Phase 2: relational bounds, narrowing, loop bounds

| Piece | Agent time | Tokens |
|---|---|---|
| Difference bounds, then octagons, and congruences in `ranges.rs`, with lengths and sizes as subjects, facts across loop heads, and thresholds (option (a)); certificates for them; audit | 10 to 16 hours | 25 to 40 million |
| Checked narrowing: `narrow(x into y)`, the outcome, all engines, listing | 3 to 5 hours | 8 to 12 million |
| Flow in certificates, and on the IR rather than the syntax tree | 2 to 3 hours | 5 to 8 million |
| `-- decreases` proved, with the pass bound for WCET | 2 to 4 hours | 5 to 10 million |

Useful because most of the 1,532 unproven checks need a relation
between two values (LN-281, LN-282) or validation of an outside value
(LN-018).

Built (design notes 5.2a): relations of linear forms over values,
lengths, and pass numbers (difference bounds the common case, octagons
and three-term relations too), found by a bounded search rather than a
closure (LN-805); relations every call passes a function; a callee's
`-- ensures` after its call (LN-600); congruences; the exit condition
after a loop; bounds inferred for running sums and counters; loop
measures required (L0955) and proved where they are steps; and checked
narrowing. On the Advent of Code, `lane ranges` keeps 148 of 1,852
overflow, division, and bounds checks (256 before) and 191 of 1,039
range checks (245); on the coreutils 1,169 of 5,330 (1,336) and 513 of
3,400 (610). Left for later: the relational proofs in the certificate
(LN-802), preconditions the relations still can't show (LN-803), the
171 loops in the corpus that need a measure (LN-804), result summaries
without a written `-- ensures` (LN-806), proving written loop
invariants (LN-807, done in part by phase 3), and flow on the IR
(LN-605). Phase 3 showed the preconditions LN-803 lists, with guards
and contracts written in the callers, and made an unshown one an error
in every build (LN-601).

### Phase 3: contracts proper

| Piece | Agent time | Tokens |
|---|---|---|
| The decision procedure: exact big whole numbers, simplex with branch-and-bound and cuts, congruence closure, arrays, the case search, step limits, and proof output (option (b)) | 14 to 22 hours | 35 to 55 million |
| Verification conditions from the IR; `-- ensures`, `-- invariant` in loops, room in a collection (LN-032) | 8 to 12 hours | 20 to 30 million |
| Predicates: `-- invariant` on declarations and records | 4 to 6 hours | 10 to 15 million |
| `-- recursion`: built ahead of this phase, with native frames per call (design notes 6.1b) | done | done |

Built (design notes 5.2a; `decide.rs`, `ranges/solve.rs`): the
procedure decides clauses of linear whole-number constraints over
atoms, by a DPLL-style case split with the arithmetic as its theory and
Fourier–Motzkin elimination with integer tightening at each node, with
step limits; pure calls equal for equal arguments (one atom per text,
and Ackermann's clause for two calls of one function, the clauses
congruence closure gives); a callee's `-- ensures` read where its call
appears; choices, characters, and flags as small whole numbers; exact
division by a constant; branch-and-bound where elimination leaves a
rational solution but no whole one, so the procedure is exact for whole
numbers whenever every atom is bounded, within its limits, with numbers
of any size (LN-860); McCarthy's read-over-write rules over a chain of
element stores into an array (LN-861, LN-2272); and the `-- ensures` of the functions an
imported contract calls, carried with it, whether the importer imports
them or not (LN-862). It is called where the fixed rules leave a
callee's `-- requires` at a call, an `-- ensures` at a `return`, a
loop's written invariant, or a predicate open, and its proofs go into
the certificate as `decided` entries the checker replays. The weighing
of section 3 held in the building: Fourier–Motzkin's derivations are
the certificate's `sum` and `cut` steps as they are, and
branch-and-bound adds one step, the excluded middle over whole numbers,
which a checker replays with no argument, where the Omega test's
splinters (dark shadow) rest on Pugh's theorem and a simplex's Gomory
cuts (Z3, CVC5) on its tableau (LN-2270); SPARK's proof levels pick provers and
step counts, where Lane has one procedure and one set of counts, so
every machine and every build agrees (R110). On the corpus: all 134
calls with a `-- requires` shown (38 of 109 before), so an unshown one
is now an error in every build (LN-601, LN-803); `lane check --proven`
reports no L0909 (47 in the Advent of Code and 99 in the coreutils
before). Left: the checker's hypotheses (LN-863), guards that never fire until
quantifiers come (LN-864), loops of several blocks (LN-865, LN-2273),
verification conditions over the IR, and predicates in records
(LN-546).

### Phase 4: later

| Piece | Agent time | Tokens |
|---|---|---|
| Quantifiers in proof lines, the array property fragment (LN-551) | 10 to 16 hours | 25 to 40 million |
| Floating point: intervals for floats, no NaN (R116) | 8 to 12 hours | 20 to 30 million |
| An external solver as a hint only (option (c)) | 6 to 10 hours | 15 to 25 million |
| The checker rewritten in Lane (after stage 1 exists) | 6 to 10 hours | 15 to 25 million |

Phases 1 to 3 together: about 60 to 95 hours and 150 to 235 million
tokens.

---

## 7. Effects on existing rules and findings

- **R5**: recursion allowed with `-- recursion <= N;` and a measure
  (LN-065); built (design notes 6.1b).
- **R27**: unchanged: `derives ... from` takes a new word, `from`, so
  `on` keeps its one meaning (LN-543).
- **R53**: package-level variables go, so `global` is never needed
  (LN-545).
- **R93**: new reserved words (4.11).
- **R110**: stays. The relational domains join the fixed rules; the
  decision procedure only gates (LN-542).
- **R115 and design notes 13.1**: a proven build emits no checks by
  rule, and may differ from the development build in the checks only
  the decision procedure proved and in the proof lines a development
  build runs; the listing shows each.
- **Design notes 5.2a**: grows the relational domains and their
  soundness argument; its "No SMT solver, no octagons, no loop
  invariants" changes.
- **Design notes 12.1**: "Verification conditions go to SMT solvers"
  is replaced by sections 3 and 5 here.
- **Certification section 5**: the prover rows become checker rows
  (5.5).
- **LN-017, LN-018**: built by 4.7 and 4.8.
- **LN-321**: answered by phase 1.
- **LN-359**: `ranges.rs` keeps 64-bit saturating bounds for intervals;
  the decision procedure and the checker each need their own big whole
  numbers.

---

## 8. Left for later

- floating point (R116), and accuracy (R12);
- tighter loop bounds than a measure's range (Euclid's is loose);
- quantifiers beyond the array property fragment;
- ghost code (design notes 12.1, level 3), if contracts need it;
- `derives` on the outside world (files, output, registers);
- proofs over a system of tasks (the concurrency proposal, 5.2);
- an external solver beyond hints.

---

## Decisions (owner, 2026-11-26)

Each has an entry in the findings register. The last column is what the
owner decided; the options are kept as the record of what was weighed.

| ID | Decision | Options | Decided |
|---|---|---|---|
| LN-540 | The engine | (a) relational domains only; (b) (a) plus Lane's own decision procedure; (c) (b) plus an external solver whose proofs a checker re-checks | (b) now; (c) later as a hint only |
| LN-541 | Certificates and the checker | (a) a certificate per obligation, re-checked by a separate checker that rebuilds the conditions from the IR; (b) the checker takes the prover's conditions and checks only the arithmetic; (c) no checker; qualify the prover | (c), with a checker as an interim aid |
| LN-542 | What the prover may change | (a) relational domains join the fixed rules, the decision procedure only gates, a proven build has no checks; (b) only today's intervals are fixed rules; (c) a development build drops whatever the prover proves | (a) |
| LN-543 | The form of the flow contract | (a) `-- depends x on (a, b);`; (b) `-- depends x from (a, b);`; (c) `-- derives x from (a, b);` | (c), `(void)` for no inputs |
| LN-544 | Where `derives` is required | (a) nowhere, always derived and reported; (b) on a package's public functions and procedures, in proven builds; (c) everywhere, in proven builds | (b) |
| LN-545 | `global` | (a) none: package-level variables go; (b) a `-- global` line for them | (a) |
| LN-546 | Where predicates go, and their word | (a) on declarations only; (b) on declarations and on records; (c) (b) and on units; word `invariant` for values and loops, or `always` for values | (b), with `invariant` |
| LN-547 | The form of checked narrowing | (a) `on narrow(x into y)`, the target is `y`'s declaration; (b) `on narrow(x, 0 .. 120)`, the value in the branch's payload; (c) a stored outcome, then `on` | (a) |
| LN-548 | Which loops need `-- decreases` | (a) every loop; (b) only loops not bounded by construction | (b) |
| LN-549 | Loop invariants | (a) inferred, and written only where the prover asks; (b) always written; (c) never written | (a) |
| LN-550 | The recursion line (LN-065) | (a) `-- recursion <= N;` with `-- decreases`; (b) `-- recursion at most N;`; (c) no line, the measure alone | (a) |
| LN-551 | Quantifiers in proof lines | (a) `for all k in a .. b:` in proof lines only, decidable fragment; (b) none | (a), in phase 4 |
| LN-552 | What a proven build proves | (a) every check and every written proof line; writing a contract is the opt-in; (b) levels per package in the bakery | (a) |
| LN-553 | Order of work | (a) phases 1 to 4 as in section 6; (b) contracts first, relations later; (c) relations first, certificates later | no preference; all phases approved |

### LN-540. Which engine?

(a) **Relational domains only**: octagons and congruences added to the
interval analysis. Decidable, fast, no annotations, but no contracts
beyond its shapes.
(b) **(a) plus Lane's own decision procedure**: linear whole-number
arithmetic, pure calls, and arrays, written in Rust with no
dependencies. Proves contracts, invariants, `decreases`, recursion,
predicates.
(c) **(b) plus an external solver** (Z3, CVC5) when installed, its proofs
re-checked.

Recommended: (b) now. It keeps zero dependencies and same results on
every machine, and proves what Lane's contracts need. (c) later, only as
a source of hints whose results count once Lane's own procedure turns
them into certificates.

### LN-541. Certificates and the checker?

Decided: (c), the prover is qualified; a separate checker may be used
temporarily to get moving (built as an interim aid, section 5).

(a) **Each proof writes a certificate**; a separate small checker
rebuilds each condition from the IR and replays the proof. Only the
checker is qualified.
(b) The checker takes the prover's conditions as given and checks only
the arithmetic. Smaller, but a bug in building the conditions passes.
(c) No checker; the prover is qualified (TQL-5, or TQL-4).

Recommended: (a), as LN-321 proposes. The checker is about 4,000 to
5,000 lines and never searches.

### LN-542. What may the prover change in the code?

(a) **The relational domains are fixed rules**, specified like 5.2a: a
development build leaves out what they prove. The decision procedure
only accepts or rejects. A proven build emits no checks, by rule.
(b) Only today's intervals are fixed rules; everything new only gates.
(c) A development build leaves out whatever the prover proves.

Recommended: (a). It keeps R110: the code follows the source, the
ranges, fixed rules, and the build mode, never a search. (c) breaks
R110. The cost of (a): a proven build may differ from the development
build in the checks only the decision procedure proved, and in the
proof lines a development build runs. The listing shows both.

### LN-543. How is the flow contract written?

Decided: (c), `-- derives x from (a, b);`, with `(void)` for no inputs.

(a) `-- depends x on (a, b);`. Plain English; `on` gets a second
meaning (R27).
(b) `-- depends x from (a, b);`. A new word, `from`; reads less well.
(c) `-- derives x from (a, b);`, as SPARK 2005. Precedent, but not the
word the owner chose.

Recommended: (a). The `-- ` prefix keeps it apart from `on` in code.
An empty list is `(void)`, and a record result may be split by field.

### LN-544. Where must `derives` be written?

Decided: (b). Built: L0916.

(a) Nowhere: always derived and reported.
(b) **On a package's public functions and procedures, in proven
builds**; a warning in development builds.
(c) On every function and procedure, in proven builds.

Recommended: (b). The public signature is what other packages and
reviewers rely on. Inside a package, the derived flow is printed anyway.

### LN-545. Is a `global` contract needed?

(a) **No**: package-level variables go (R53 already says so), so a call
can read and change only its parameters and result.
(b) A `-- global` line naming the package-level variables a function
reads or changes.

Recommended: (a). Nothing would be left for `global` to name.

### LN-546. Where do predicates go, and what is the word?

(a) On declarations only (variables, fields).
(b) **On declarations and on records**: an `-- invariant` inside a
record in its recipe, for relations between fields.
(c) (b) and on units.

The word: `-- invariant` for values and for loops (one meaning: holds
every time it is read or reached), or `-- always` for values and
`-- invariant` for loops.

Recommended: (b), with `invariant` for both. Units are dimensions and
scales, not constraints. Parameters and results use `-- requires` and
`-- ensures`.

### LN-547. How is checked narrowing written?

(a) **`start context_x on narrow(raw into dest) { FITS__NARROWED {...}
TOO_LOW__NARROWED, TOO_HIGH__NARROWED {...} }`**: the target is the
destination's declared range and `-- invariant`; `FITS__NARROWED`
stores into it; `INVALID__NARROWED` exists only when there is an
invariant.
(b) `on narrow(raw, 0 .. 120)`: the range written at the narrowing, the
value read from the branch's payload.
(c) `variable n__narrowed := narrow(...)`, then `on n__narrowed`.

Recommended: (a). The range is written once, where the value lives.
`into` is a new word; `to` could serve if LN-010 retires it.

### LN-548. Which loops need `-- decreases`?

LN-012 decided the line, required in proven builds.
(a) Every loop.
(b) **Only loops not bounded by construction**: a for-each and
`if loop_x.restarts() < N` show their bound in their head.

Recommended: (b). The listing shows the derived bound of every loop.
(a) writes the same bound twice.

### LN-549. Are loop invariants written?

(a) **Inferred, and written only where the prover asks**, with the
message showing what it inferred.
(b) Always written, on every loop.
(c) Never written: only what the prover infers counts.

Recommended: (a). (c) leaves sums like `total__count_i` unprovable,
and with no `assume` there is no other way out.

### LN-550. How is recursion depth written (LN-065)?

(a) **`-- recursion <= N;`** with a `-- decreases` measure. One new
word.
(b) `-- recursion at most N;`. Reads as English, three new words.
(c) No line: the measure's range is the depth.

Recommended: (a). The depth is stated where a reader looks, and the
stack report uses it.

### LN-551. Quantifiers in proof lines?

(a) **`for all k in a .. b: c`, in proof lines only**, limited to the
decidable array property fragment.
(b) None: properties of all elements only through predicate functions.

Recommended: (a), in phase 4. Without it "sorted" can't be stated for
an array; a set covers the case without duplicates (R88).

### LN-552. What must a proven build prove?

(a) **Every run-time check, and every proof line written**. Writing a
contract is the opt-in; a written one must be proved.
(b) Levels per package set in the bakery, as SPARK's stone to platinum.

Recommended: (a). One rule, nothing to configure, and no written
contract left unproven.

### LN-553. In what order?

(a) **Phases 1 to 4** as in section 6: certificates and contracts at
calls, then relations, narrowing and flow, then the decision
procedure, then quantifiers and floats.
(b) Contracts and the decision procedure first.
(c) Relations first, certificates later.

Recommended: (a). The checker comes before the prover grows, so trust
is never borrowed; relations and narrowing clear the most checks soonest.
