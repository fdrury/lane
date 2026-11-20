# Safety re-review, 2026-11-19 (overnight)

An independent reviewer (safety-critical engineer persona: Ada/SPARK,
MISRA, DO-178C, ISO 26262) re-read the design notes, the stage 0 code,
and the AoC solutions. It scored the 2026-11-18 findings and reviewed
everything decided since.

## Scorecard of the 16 consensus findings (2026-11-18)

| # | Finding | Status |
|---|---|---|
| 1 | Error tracking for feedback loops (LN-001) | Not addressed (no PID/EKF prototype) |
| 2 | Prover must not decide code (LN-019) | Partly (described, not yet a rule) |
| 3 | Escape hatches (narrowing, subranges, assume) (LN-017) | Not addressed |
| 4 | Defensive construct (LN-020, LN-031) | Not addressed; `otherwise` now looks defensive but silently substitutes |
| 5 | `else if` false friend (LN-021) | Addressed (R55); a few notes still say "pending" |
| 6 | R49 over-applied (LN-022) | Mostly addressed; L0210 is still an error, not a lint |
| 7 | Effects / globals / I/O (LN-015, LN-016) | Partly (R53); `read_file` still callable from functions; no global/depends |
| 8 | C interop (LN-023) | Partly (R54 direction, nothing built) |
| 9 | Calibration (LN-024) | Not addressed |
| 10 | Floating point (LN-025) | Decided (R59) without the strict rules the review required |
| 11 | Frozen widths / atomicity (LN-026) | Not addressed |
| 12 | Name-based typing (LN-002, LN-079) | Made worse: more facts packed into names; type-word grammar still open; units unchecked; native treats untyped names as whole numbers |
| 13 | Implicit unit conversion (LN-027) | Not addressed; R85 compounds it |
| 14 | Angles in turns (LN-028) | Partly (radians added; `1/360 turn exact` only with `_r`) |
| 15 | Scope (LN-029) | Made worse (own encoder/PE/runtime, R90 dictionary, editors, record/replay) |
| 16 | Contradictory notes (LN-186) | Partly; drift continues (list below) |

Contradictions found in the notes: 5.1 says "no floating point" (R59
allows it); R38/7.4 say "no null" (R82 adds nullables); 6.1a still shows
`from 0 below 10` (R77); open questions list decided items (fifo/lifo,
hash vs sorted, representation markers, plural units, array sizes);
R58 calls `.length` compile-time but it is run-time on `name[]`
parameters; a checker help text still offers `name[32]`; 13.7 says
"Next: slots" (done); 13.8 subsections sit after section 14. (LN-186)

## New risks

**Critical**
1. **Defaults and silent substitution** (LN-031, LN-032, LN-005) (R82, R91, R92, R94). `take_first()
   otherwise 0` turns "no sample" into a plausible zero, a classic
   hazard. `add` on a full collection has no outcome. `null` has three
   roles (value, branch label, discard target). Proposal: `otherwise`
   only with named, justified safe defaults that are listed in reports;
   `add` returns `full` or carries a capacity proof; give `null` one
   meaning.
2. **Native defers static errors to run time.** (LN-121, LN-122, LN-145) Type errors known at
   build time (L1010/L1017) still produce an exe that stops at that
   statement. Every check exits with code 1, with no safe-state hook.
   Proposal: make them build errors; route check failures to a declared
   fault handler; report which checks stand in for proofs.

**Major**
3. **Integers mean three things** (LN-081, LN-079): the spec (exact, 128-bit intermediates),
   the VM (`i128`), native (`i64` and trap). The differential tests compare
   engines allowed to differ. Proposal: ranges as the semantics now;
   forbid names with no type.
4. **Hidden mutation** (LN-030): `x.f();` means `x := f(x)` (R85), and `take_*`
   changes two things (R92), against R37's "every change is a visible
   assignment". `.` now has five meanings. Proposal: explicit
   `q := q.add(x);`, takes returning a record, or two-line peek and drop.
5. **Floats need fixed rules before implementation** (LN-025): NaN/Inf, rounding,
   contraction (FMA), flush-to-zero, float-to-int. Proposal: a bakery-level
   opt-in profile with binary32/64, round-to-nearest-even, no
   contraction, no NaN/Inf, `compare`-only comparisons, checked narrowing.
6. **R25 implicit conversion** (LN-027) can merge distinct collection keys after
   rounding. Decide "implicit only when exact" and ban it for keys.
7. **Sorted collections** (LN-033): ordering must follow declaration order
   (R24 reorders layout); keys with accuracy can't use `==`/`<`
   (R17/R20); a set-as-priority-queue drops equal entries; insertion
   cost and WCET need stating. Proposal: exact keys only, a separate heap
   type, WCET as a function of capacity.
8. **`.restarts()` can overflow** (LN-012) in never-ending contexts (the class of
   the 787 GCU and Patriot counter bugs); native increments it unchecked
   today. Proposal: only on contexts with a declared maximum or variant,
   with its range derived from that bound.

**Minor**
9. Array parameters of any length (R75) (LN-034): proofs and WCET depend on call
   sites. Require a maximum in `requires`.
10. Views (R84) (LN-010): aliasing with result slots; data-dependent timing for
    text (against R21); `for`/`all` gain second meanings; column views
    need a stride.

## Native back end and certification

Promising:
- template code generation and traceability;
- reproducible builds;
- no libc or linker;
- exact stack from the acyclic call graph;
- golden-byte encoder tests;
- differential tests.

Blocking:
- tool qualification covers compiler + linker + layout + stack tool
  (TQL-1/TCL3), and there's no listing or trace map that would allow
  verifying each build's output instead (LN-152, LN-153);
- run-time check branches are coverage gaps needing justification
  (LN-145);
- the runtime (`runtime.rs`) is target software needing its own
  evidence (LN-156);
- the VM is not an independent oracle (shared front end and
  `Interp::binary`), and there's no normative spec (LN-187);
- stack margins (`OS_STACK_BYTES`, `STACK_BYTES`) are asserted, not
  derived (LN-123);
- hidden for-each copies must appear in the report (LN-152).

## The three things to settle next

1. **One failure model** (LN-032, LN-145, LN-030): absent / full / failed conversion / failed check:
   outcomes, a restricted `otherwise`, `add` returning `full`, and a
   safe-state handler. Remove the hidden mutation in R85 and R92.
2. **Ranges as the integer semantics** (LN-081, LN-079, LN-012, LN-034,
   LN-027, LN-104): align the spec, the VM, and native;
   ban untyped names; bound `restarts()` and array parameters; decide
   R25 ("implicit only when exact") and turn on unit checking.
3. **A normative spec and formal grammar** (LN-187, LN-186, LN-029), with the notes cleaned up. That
   gives an independent oracle and a qualification baseline. Defer scope
   such as R90, record/replay, and more targets.
