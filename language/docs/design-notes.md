# Lane — Design Notes

Name: **Lane** (decided for now, 2026-11-17). Formerly the working name "Pylon", dropped as too close to "Python". A nod to Drury Lane and the Muffin Man, and to lane-keeping: staying inside safe bounds.

Living document. Records decisions (with rationale) and open questions.

## Tool naming (bakery theme; ideas, nothing decided)

The language name stays serious, and the tools can be playful. Candidates:

| Tool | Name idea | Why |
|------|-----------|-----|
| Toolchain / compiler | **Muffin Man** (`muffinman`; avoid plain `muffin`, which is Cinnamon's window manager) | He lives on Drury Lane |
| Formatter | **Tin** | Everything in its own fixed cup |
| Prover | **Proof** / **Proofer** | Dough is proofed before baking |
| Visual name renderer | **Icing** / **Frosting** | Makes names pretty without changing what's underneath |
| Linter | **Sifter** | Sifts out the lumps |
| Test / MC/DC generator | **Taster** | Checks every batch |
| Package / library manager | **Pantry** | Where the ingredients live |

## Name candidates (historical)

| Name | Meaning | Conflicts found (2026-11-17) |
|------|---------|------------------------------|
| **Lane** | Drury Lane (the Muffin Man). Also lane-keeping: staying inside safe bounds | None found as a language (Lua "Lanes" is a threading library) |
| Tin | Muffin tin: fixed cups, i.e. static allocation | Not checked |
| Muffin | The Muffin Man | Tiny hobby project "MuffinScript"; too whimsical for certification documents? |
| Vernier | Precision measurement scale; also vernier thrusters for spacecraft attitude control | None found |
| Plumb | "True" / exactly vertical | Small 2014 functional language |
| Datum | Engineering reference point | Several small projects |
| Spar | Main structural member of a wing | Too close to SPARK |

## Goals

1. **Safety-critical use**: automotive (ISO 26262) and aerospace (DO-178C).
   The incumbents are C, C++, and Ada/SPARK. Rust is being qualified
   through Ferrocene and the Safety-Critical Rust Consortium.
2. **Self-hosting**: the compiler will eventually be written in Lane.
3. **Native formal methods** (decided): verification is part of the
   language and compiler, not an add-on tool.

## Formal methods design (draft)

- Contracts are core syntax: `requires`, `ensures`, loop `invariant` and
  `variant`, type invariants, ghost code.
- Every program must prove absence of runtime errors (AoRTE): no
  overflow, no division by zero, no out-of-range values, no
  out-of-bounds indexing. A program without that proof does not compile.
- Proving functional correctness is opt-in per module, at different
  levels, similar to SPARK's stone/bronze/silver/gold levels.
- The language is designed for provability: no aliasing or pointer
  arithmetic, side-effect-free expressions, bounded loops, and ranged
  types for every value. The unit system is the first layer of
  verification.
- The compiler generates verification conditions and sends them to SMT
  solvers (Z3, CVC5, Alt-Ergo), possibly through Why3. Proofs are cached
  so builds stay incremental.
- Certification target: DO-333 credit for proofs, replacing some testing
  (as SPARK does). This requires a qualification plan for the prover.
- References: SPARK/Ada, Dafny, Why3, Frama-C/ACSL, F*, Lustre/Kind 2.

## Visual rendering of names (idea)

The source file stays plain ASCII, so diffs, reviews, and tool
qualification work normally. The editor (LSP) and the documentation or
review-report generator render names visually. For example,
`speed_m_per_s` is shown with the unit as a fraction (m over s), and
`accel_m_per_s2` is shown as m/s² stacked.

- The rendering must be lossless and one-to-one, so a reviewer looking at
  the rendered form sees exactly what was written.
- Prior art: Fortress (Sun) rendered source as mathematical notation, and
  Agda uses Unicode notation.
- Rendering is easy only if the name grammar is strictly defined, which is
  a reason to settle that syntax early.

## Core rules (from the language owner)

| # | Rule | Status |
|---|------|--------|
| R1 | A variable's type is encoded in its name. | Decided; syntax still open |
| R2 | Base (primitive) types cannot be used directly. Every variable has a domain type. | Decided |
| R3 | A variable's unit is encoded in its name. | Decided; syntax still open |
| R4 | Arithmetic between types must be explicitly defined (e.g. `distance / time -> speed`). Operations that aren't defined are compile errors. | Decided |
| R5 | All memory is statically allocated. No heap, ever. | Decided |
| R6 | ~~One loop form: unconditional loop with break/continue.~~ Superseded by R7. | Superseded |
| R7 | **Restartable contexts** replace loops. A named context runs once, top to bottom. Every path through it must end in an explicit restart or leave. Iteration happens only through an explicit restart. | Proposed; keywords still open |
| R8 | Every context is named. Every restart and leave names its target. | Decided |
| R9 | Conditionals are guarded contexts. Every branch ends in an explicit `leave` or `restart`; this is mandatory, with no shorthand. | Decided (proof of exhaustive and exclusive guards still proposed) |
| R10 | Contexts and branches are delimited by braces `{ }`. Braces are always required, even around a single statement. | Decided |
| R11 | Formatting (indentation, newlines, brace placement) has one canonical form, defined in the spec and enforced by the tooling. | Decided (K&R) |
| R12 | Accuracy and error are declared on types, propagated through every operation, and enforced by the compiler. | Decided |
| R13 | Every statement ends with `;`. Exactly one statement per line, enforced by the formatter. | Decided |
| R14 | Mixed operators require parentheses. There is no implicit precedence. | Decided; exact rule proposed |
| R15 | Lane stands alone. The compiler generates machine code directly, with no C or other intermediate language in the product path. | Decided |
| R16 | No user-defined generics. The language provides fixed-capacity building blocks and numeric operations that work on every type. | Decided |
| R17 | `==` and `!=` are allowed only on exact values. Values carrying error are compared with an explicit tolerance. | Decided; syntax proposed (`within … of`) |
| R18 | Angles are stored in turns (binary angular measurement). Radians are available with a declared conversion error. | Decided |
| R19 | `:=` assigns, `==` compares. A lone `=` is a syntax error. | Decided |
| R20 | Comparing values that carry error uses an exhaustive three-way `compare` (above, overlap, below). Every outcome must be handled, and outcomes may share a branch only by being listed explicitly. | Decided in principle; syntax open |
| R21 | Strings are fixed-length 7-bit ASCII character arrays, padded with spaces. | Decided |
| R22 | Integers declare only a range. The compiler picks signedness and width by a fixed rule in the spec, except interface types, which declare their bit layout explicitly. | Decided |
| R23 | No bit packing for now. Every value uses its standard width (R22). The packing analysis is kept for a possible future version. | Deferred |
| R24 | The compiler reorders fields of internal records to remove padding, using a documented rule shown in the layout report. Interface records keep their declared layout. | Decided |
| R25 | Unit conversions and SI prefixes are declared in `.recipe` files and applied implicitly within the same quantity kind, computed exactly and rounded once at the destination. | Decided |
| R26 | Imports combine a project manifest (pinned libraries), `lib`/`local` keywords with root-relative paths, and explicit item lists. | Decided in principle |
| R27 | English keywords preferred over symbols and shorthand, each with exactly one meaning and no false friends. | Decided |
| R28 | Identifiers and keywords are case-insensitive. The formatter enforces one canonical capitalization. The recipe rejects unit tokens that collide case-insensitively. | Decided |
| R29 | Units are spelled out in names (`metre_per_second`, `megawatt`). `__` separates the unit from the rest of the name. | Decided |
| R30 | Canadian spelling, falling back to US spelling where Canada doesn't specify. | Decided |
| R31 | Constants are UPPER_SNAKE_CASE and everything else lower snake_case, enforced by the formatter. Case still has no meaning to the compiler. | Decided |
| R32 | Zero-based indexing everywhere. | Decided |
| R33 | Multi-dimensional arrays are native, with static shapes checked at compile time. NumPy- and Matplotlib-like libraries come early. | Decided; design proposed |
| R34 | Builds work by convention with zero configuration, plus declarative variants, workspaces, and target files. No build scripts and no conditional compilation. Builds are reproducible. | Decided |
| R35 | No C interoperability for now. The quarantined foreign-interface design is kept for later. | Deferred |
| R36 | The documentation tool is named Cookbook (renamed from Recipe). | Decided |
| R37 | **All parameters are by value and read-only**; there is no `in`/`out`. A **function** returns one value (possibly a record) and has no side effects. A **procedure** returns nothing and exists for effects (I/O, module state). Every change to a variable is a visible assignment (`grid := step(grid);`). The function's result name takes C's return-type position. `(void)` marks an empty parameter list. | Decided |
| R38 | Errors are reported through exhaustive outcomes, never exceptions, NaN, or null. A value and its status are tied together, so the value can only be read where its status has been checked. | Decided in principle |
| R39 | Context names must start with `context_`, a prefix reserved for them. Contexts are written `start context_x { ... } end context_x`. `restart`/`leave` always name their target. | Decided |
| R40 | Comments are `//` to end of line only, with no block comments. Newlines are otherwise insignificant to the grammar. Layout is enforced by the formatter and linter, not the grammar. | Decided |
| R41 | Complexity limits (nesting depth, cyclomatic complexity, function length, parameter count) are enforced by the linter, with HIS-style defaults configurable per project. | Proposed |
| R42 | Arrays use C-style declarations: an explicit size plus a complete initializer, one item per line, and a trailing comma. `{ all <value> }` fills every element with any value. | Decided |
| R45 | No implicit `main`. The build manifest names a program's entry procedure; libraries have none. Stage 0 uses `lane run file.lane --start <procedure>` until manifests exist. | Decided |
| R46 | A context may have an entry condition, `start context_x if cond {`, checked on every entry including after `restart`. With `restart` it is a while loop; when its body always leaves, it is an if. Without a condition it always runs. Multi-way choices still use exhaustive guards. | Prototyped; owner still considering |
| R47 | Conditions use `if` (owner: `when` sounds like waiting). **Every condition belongs to a named context:** `start context_x if a { ... } else if b { ... } else { ... } end context_x`. Arms are mutually exclusive (order never matters) and are re-checked on `restart`. With no true arm and no `else`, the context is skipped. A bare `if` statement is an error (L0209). `leave`/`restart` take `if cond`. | Prototyped; owner still considering |
| R48 | Bakery names, swapped: the **bakery** is the build file/manifest, **`.recipe`** files declare types and units, and **Cookbook** is the documentation tool. | Decided |
| R49 | **Narrowed after review:** only a chain with `else if` must end with an `else` arm (L0211), matching MISRA C Rule 15.7's actual scope. A single `if` (including loops) needs no `else`; when false, the context is skipped. An `else` that only exits must carry a comment saying why (L0210). | Decided; implemented |
| R50 | License: Apache-2.0. | Decided |
| R51 | `x++;` and `x--;` are allowed **only as statements on their own**, never inside an expression or call, and with no prefix form. There is no `+=`/`-=`/`*=`/`/=` (L0110). | Decided; implemented |
| R52 | **Lane stands alone** (owner priority): a self-hosted native toolchain matters more than using existing tools as a certification crutch. Reviewer advice is adopted only where it doesn't compromise this. | Decided |
| R44 | Counts use the dimensionless unit `count`, e.g. `floor__count`. The design for other unitless and non-numeric values is still open. | Decided for counts |
| R43 | `.liner` spec files plus `.lane` bodies. Implementation substitution is configured through optional manifest variants (R34). | Decided |

### Notes on R10/R11 (braces and formatting)

Sketch:

```
context choose_mode {
    when airspeed_kt < stall_kt {
        enter_recovery();
        leave choose_mode;
    }
    otherwise {
        hold_mode();
        leave choose_mode;
    }
} choose_mode
```

- Semicolons (R13): statements end with `;`. Lines ending in `{` or
  `}` do not. One statement per line. A long statement may wrap onto
  continuation lines (indented further), but two statements never share a
  line.

- Proposal: the closing brace repeats the context name, and the compiler
  checks that it matches. This keeps long and nested contexts readable.
- Proposal: a canonical formatter ships with the compiler (like `gofmt`),
  and the compiler or linter rejects code that isn't canonically
  formatted. Style debates disappear from code review, and the
  indentation always reflects the real structure (avoiding bugs like
  Apple's "goto fail").
- **Decided:** K&R brace style (opening brace on the same line) is the
  canonical form. The owner found Allman acceptable too but preferred
  K&R. Following R11, the formatter emits only K&R.

### Notes on R5 (static memory)

- Every array size and buffer capacity is a compile-time constant.
- No recursion, so the compiler can compute the maximum stack depth
  exactly. Option: give every local a fixed address too, so there is no
  runtime stack at all.
- Consequence for self-hosting: the compiler itself will have fixed
  capacities (maximum identifiers, AST nodes, and so on) and will report
  an error cleanly when one is exceeded.

### Notes on R7/R8 (restartable contexts)

Sketch (keywords not final):

```
context scan_sensors
    variant sensors_remaining          -- must decrease on every restart
    leave scan_sensors when sensors_remaining = 0
    ...
    restart scan_sensors
end scan_sensors
```

- A single construct replaces loops, scoped blocks, and C's
  "goto cleanup" pattern. A context with no `restart` is just a block
  with structured early exit.
- Every path must end in a terminator: the compiler rejects falling off
  the end of a context, the same way it would reject a missing `return`.
  Mid-context exits use `leave X when cond` or `restart X when cond`.
- An inner context may leave or restart an outer context by name.
- Termination: the proof obligation sits exactly at each `restart`. The
  variant must strictly decrease, or a declared maximum restart count must
  hold. This also gives WCET analysis its bounds.
- A context marked as never-ending (for example, the top-level control
  loop) must have no path that leaves it.
- Control flow stays structured (a reducible control-flow graph), which
  helps WCET analysis, MC/DC coverage, and proofs.
- Prior art: Ada named blocks and loops, Zig and Rust labeled blocks,
  Common Lisp `block`/`return-from`, Dijkstra's guarded commands.
- **Conditionals are contexts too** (R9, proposed). A context can hold
  guarded branches, as in Dijkstra's guarded commands:

  ```
  context choose_mode
      when airspeed_kt < stall_kt
          enter_recovery
          leave choose_mode
      when airspeed_kt >= stall_kt and airspeed_kt <= vne_kt
          hold_mode
          leave choose_mode
      when airspeed_kt > vne_kt
          reduce_power
          leave choose_mode
  end choose_mode
  ```

  - The guards must be proven **exhaustive** (some guard always holds) and
    **mutually exclusive** (at most one holds). Order then doesn't matter,
    and each guard can be reviewed on its own. `otherwise` is allowed but
    must be explicit.
  - Each branch ends in `leave` or `restart`, the same as any context.
  - So if, if/else, switch/match, while, and loops are all one construct:
    a named context, optional guards, and explicit terminators.
  - Each guard is one MC/DC decision.
  - **Decided:** the trailing `leave`/`restart` is mandatory on every
    branch. There is no shorthand.
- Keyword candidates for restart / leave: `restart`/`leave`,
  `repeat`/`leave`, `again`/`done`. For the construct itself:
  `context`, `block`, `step`, `phase`.

### Notes on R4

- Compiler check: a declared operation must also be dimensionally
  consistent. For example, `speed / distance -> velocity` is wrong:
  speed/distance has dimension 1/time. Requiring declarations *and*
  checking them catches mistakes in the declarations themselves.
- Some quantities share a dimension but are different kinds and must not
  mix: torque vs. energy (both N·m), angle vs. a plain ratio, frequency vs.
  angular rate.
- Some quantities have an absolute and a relative form: timestamp vs.
  duration, absolute vs. delta temperature, position vs. displacement.
  For example, `timestamp - timestamp -> duration` is valid but
  `timestamp + timestamp` is not.
- Some quantities depend on a reference frame (body, NED, ECEF). The frame
  may need to be part of the type.
- Unit conversions (ft ↔ m, lbf·s ↔ N·s) must be explicit and declared once.
  The Mars Climate Orbiter was lost to exactly this mix-up.

## Keyword philosophy (R27, owner preference)

Prefer **English keywords** over symbols and shorthand (e.g. `and`, `or`,
`not`, `leave`, `restart`, `compare`, `above`/`overlap`/`below`), *with
great care*:
- Each keyword has exactly **one** meaning. No overloading by context.
- No **false friends**: a keyword or operator must not mean something
  different in a language the target audience uses (C, C++, Ada, MATLAB,
  Simulink, Python, Rust). This is why `~=` was rejected.
- A small, fixed reserved-word list, published in the spec.
- Keywords are whole, ordinary words. No abbreviations (`fn`, `impl`).
- Symbols are kept where they are universal and unambiguous: arithmetic
  `+ - * /`, comparisons `< <= > >= == !=`, assignment `:=`, braces, `;`.

## Number representations (proposed)

Every numeric type declares a **range**. That is decided; the owner
likes ranges. Proposed representations:

1. **Integer.** Ranged, e.g. `0 .. 100`. Storage width is derived from the
   range or set explicitly. Division semantics (truncate vs. floor) are
   explicit.
2. **Fixed-point.** A fraction whose denominator (the scale) is a
   compile-time constant: value = stored_integer × scale (+ offset).
   - This is the bounded form of the owner's integer/fraction idea. The
     numerator is stored and the denominator lives in the type.
   - Scale 2^-n gives binary fixed-point (fast shifts). Scale 10^-n gives
     decimal (exactly 0.01). An optional offset matches CAN/DBC signal
     encoding (physical = raw × factor + offset).
   - Deterministic and fast, and needs no FPU. Common in automotive ECUs.
   - Multiplication and division must state a rounding mode.
3. ~~Floating-point.~~ **Decided: no floating point.** The owner wants to
   avoid floating-point errors. Integers and fixed-point only.
   - Dynamic range: 64-bit fixed-point covers aerospace needs. Earth–Moon
     distance at micrometre resolution is about 3.8e14, well under 2^63
     (about 9.2e18). The compiler sizes intermediates (up to 128 bits) from
     the range proofs.
   - Exactness rules:
     - Adding or subtracting values with the same scale is exact.
     - Multiplying is exact into the widened product scale.
     - Rounding happens **only** when narrowing into a coarser declared
       type, and the code must state the rounding mode. Rounding is
       always visible in the source.
   - Division, sqrt, and trig can't be exact in any representation. Their
     error is bounded, deterministic, and specified (library contracts;
     CORDIC for trig).
   - **Decided: error tracking (R12).** Types declare an accuracy. The
     compiler propagates error bounds through every operation and
     **enforces** them: if it can't prove the declared accuracy, the build
     fails. Prior art: Gappa, FPTaylor, Daisy/Rosa.
     - Accuracy can be absolute (±0.05 m/s) or relative (±0.1%, i.e.
       significant figures). Relative error near zero needs care, so it
       may need an absolute floor.
     - Error sources: arithmetic rounding **and** input uncertainty
       (sensor accuracy declared at the interface). The result is total
       uncertainty, not just numerical error.
     - Worst-case (interval) bounds are what get proven. Statistical
       (1σ, GUM-style) bounds could be reported, but not used as proof.
     - **Decided:** the compiler never changes representations or scales
       automatically to meet a tolerance. It reports where the error
       budget is exceeded, and the programmer fixes the types. Nothing
       happens behind the scenes.

### Intermediate overflow (proposed)

- **Exact intermediate semantics.** Every expression means its exact
  mathematical value. Each subexpression's range follows from the ranges
  of its operands. For example, `a * b` with a in 0..1000 and b in
  0..1e6 gives 0..1e9.
- The spec fixes a deterministic rule: each intermediate gets the
  smallest supported width that holds its proven range, capped at 128
  bits. If a subexpression can't be proven to fit, **the program is
  rejected**. There is no wraparound, no saturation, and no runtime trap.
  The chosen intermediate widths are listed in the compiler's report, so
  nothing is hidden.
- If interval analysis is too pessimistic (e.g. `x - x`, or `(a*b)/c`
  where a and b are correlated), the SMT prover uses contracts and
  invariants to prove tighter bounds. Or the programmer splits the
  expression into named steps with declared types.
- **No reassociation.** Evaluation order is exactly as written. `(a*b)/c`
  and `a*(b/c)` differ in range and rounding, so the compiler never
  swaps one for the other.
- **Decided (R14): mandatory parentheses.** There is no operator
  precedence to remember. Proposed exact rule: only a chain of the *same*
  associative operator may go without parentheses (`a + b + c`,
  `a * b * c`, `p and q and r`). Anything else needs them: `(a * b) / c`,
  `(a - b) - c`, `(x > 0) and (y > 0)`. Chains evaluate left to right.
- Accumulators in restartable contexts: the range proof uses the
  context's restart bound and a loop invariant (e.g.
  sum ≤ count × max_item).
- Open: under R4 every operation must be declared. Do intermediate unit
  types (e.g. m·m inside `(d * d) / t`) need declarations, or only the
  final result?

**Exact rationals (integer/integer pairs) only at compile time**: for
constants and unit conversion factors (e.g. ft→m = 381/1250 exactly),
rounded once, at a defined point, into the target type.

Why not runtime rationals:
- Every finite float is exactly m × 2^e, so a rational *can* represent
  it. But binary64 needs numerators and denominators of up to about 1,075
  bits, not 64.
- Denominators grow with every add or multiply. Reducing them needs a GCD,
  whose run time depends on the data, which works against WCET analysis
  and static memory.
- sqrt, sin, cos, and atan2 give irrational results, so rounding is
  needed anyway.
- There is no hardware support.

### Irrational values: π, sqrt, trig (proposed)

Every runtime value in Lane is rational (integer, or fixed-point =
integer / constant denominator). Irrational results are therefore always
approximations. That is true of *every* finite number system, including
floats. Lane's difference is that each approximation is **explicit,
deterministic, and bounded**.

- **Constants (π, e, √2):** computed at compile time to arbitrary
  precision and rounded **once** into the declared type. The error is at
  most half a resolution step, and it is known.
- **Math functions** (sqrt, sin, cos, atan2, exp, log) are built into the
  language. Each has an **accuracy contract**, verified once as part of
  the language:
  - Fixed iteration counts, so timing is deterministic (WCET).
  - Candidate algorithms:
    - Integer sqrt: digit-by-digit. It gives the exact floor of the
      result, so the error is at most 1 LSB.
    - CORDIC for trig: shift-add only, about 1 bit per iteration, a
      natural fit for fixed-point.
    - Range reduction plus minimax polynomials (Remez/Chebyshev), not raw
      Taylor series. Taylor series converge poorly away from their center.
    - Lookup tables with interpolation (familiar from automotive
      calibration maps).
  - Error bounds are rigorous: Taylor/Lagrange remainder, or a
    Sollya-style verified minimax bound.
- **Error propagation through functions (R12):** output error =
  approximation error + |f′| × input error. Example: sin/cos pass input
  error through (|f′| ≤ 1). sqrt amplifies relative error near 0, so a
  type feeding sqrt may need a declared minimum, or the prover rejects it.
- **Identities are approximate:** sin² + cos² ≠ 1 exactly, and
  sqrt(x)² ≠ x. **Decided (R17):** `==` / `!=` are allowed only on
  *exact* values (zero accumulated error). Values with error must be
  compared with an explicit tolerance. The error tracker knows which is
  which.
  - Approximate-equality syntax (proposed): `a within 0.05 of b`. The
    tolerance is mandatory and unit-checked.
  - `~=` rejected: it means **not equal** in MATLAB and Lua. MATLAB and
    Simulink are everywhere in automotive and aerospace, so `~=` would be
    read backwards by much of the target audience.
  - The display layer (Icing) may render `within` as `≈` with the
    tolerance shown. The source stays ASCII.
  - The compiler checks the tolerance is at least the combined error of
    both operands. Otherwise the comparison could fail purely from
    rounding, and it is rejected.
  - **Exact values (decided):** normal comparisons (`<`, `<=`, `>`, `>=`,
    `==`, `!=`) apply as usual.
  - **Values with error (owner's idea, R20, direction decided, syntax
    open): a forced, exhaustive compare construct**, instead of
    `definitely`/`possibly` keywords. Comparing a and b, with error bands
    err_a and err_b, has exactly three outcomes:

    | Outcome | Condition |
    |---------|-----------|
    | a certainly above b | a − err_a > b + err_b |
    | bands overlap (indeterminate) | otherwise |
    | a certainly below b | a + err_a < b − err_b |

    - All three outcomes must be handled. By construction they are
      exhaustive and mutually exclusive, which satisfies R9 with no proof
      needed.
    - Several outcomes may share a branch by **listing them explicitly in
      one header**. There is no fallthrough. Each branch ends in
      `leave`/`restart` (R9).
    - Branch order has no meaning (the outcomes are exclusive). So an
      editor "fill in missing cases" action can't introduce
      order-dependent bugs.
    - The overlap case forces the engineer to decide what "too close to
      call" means. Example: an overspeed warning puts overlap with
      "above" (warn early). Permission to proceed puts overlap with
      "below" (act only when sure).
    - With exact values, overlap reduces to `==`. The same construct is a
      three-way compare (like C++ `<=>` or Rust `Ordering`).
    - Owner's sketch: `compare(a,b){ a>b: a?=b: c:=1; a<b: c:=2; }`, using
      `?=` for the overlap case. Adapted to the decided rules (named
      context, braces, explicit leave):

      ```
      compare overspeed_check (airspeed_kt, vne_kt) {
          above, overlap {
              overspeed_warning := true;
              leave overspeed_check;
          }
          below {
              overspeed_warning := false;
              leave overspeed_check;
          }
      } overspeed_check
      ```
    - Open: outcome labels: words (`above`/`overlap`/`below`) or
      operator symbols (`a > b` / `a ?= b` / `a < b`). Owner undecided.
    - **Decided: no built-in margin.** A margin is ordinary arithmetic on
      an operand, e.g. `compare c (airspeed_kt, vne_kt - margin_kt)`, or
      a user-written function.
    - Proposed: drop `within … of`. Approximate equality is the `overlap`
      outcome of `compare`, with a margin added by arithmetic if needed.
      That leaves one construct for all comparisons of values with error.
    - The error bounds come from the error tracker and are constants. They
      are listed in the compiler report, so nothing is hidden.

### Assignment and comparison operators (R19, decided)

- `:=` is assignment. `==` is equality (exact values only, R17).
- A lone `=` is not an operator at all, so it is a syntax error. That
  makes C's `if (a = b)` bug impossible.
- **Decided:** `!=` for not-equal. It is the most widely recognized form (C,
  Rust, Python, Java). Ada's `/=` and MATLAB's `~=` were rejected.
- Logical operators are the keywords `and`, `or`, `not`.
- **Decided (R18): angles in turns (binary angular measurement, BAM).** A
  full circle = 2^n counts.
  - Wraparound at 360° is free and exact.
  - Common angles (90°, 45°, and 1/360 turn for degrees) are exact.
  - No π is needed for angle arithmetic.
  - Radians are available, but turns ↔ radians involves π and so has a
    declared conversion error.
- With fractions-only arithmetic, a Taylor series stays exactly rational
  term by term (x^n / n!), but the denominators grow factorially. The
  exact partial sum quickly exceeds any fixed width, so the result must
  be rounded to a fraction with a bounded denominator anyway. Similarly,
  √2's best fractions (3/2, 7/5, 17/12, 41/29, 99/70, 577/408, ...) are
  good approximations, but using them in further arithmetic multiplies
  denominators. Conclusion: "fractions only" plus irrational functions
  always ends in "round to a fraction with a bounded denominator", which
  is fixed-point.
- Compared with C's libm: IEEE 754 requires correct rounding only for
  sqrt. sin and cos results differ between libraries and platforms. Lane
  guarantees identical results on every target.

General rules: no implicit conversions between representations.
Conversions state their rounding mode. Overflow is ruled out by the range
proof.

## Timing analysis tool (owner: "huge value add"; proposed)

Lane is designed to make static worst-case execution time (WCET) analysis
tractable. Commercial tools such as AbsInt aiT are expensive and fight C's
ambiguity; Lane removes most of the obstacles.
- Every restartable context has a proven bound (R7). No recursion.
  Static memory. No dynamic dispatch. Constant-time strings (R21).
  Fixed, documented code templates (R15).
- The compiler computes a **WCET per function and per call path**, using
  a timing model of the target processor.
  - Simple MCUs (in-order, no cache, e.g. Cortex-M0/M4 without cache)
    can be modeled exactly.
  - Complex cores (caches, out-of-order execution, multicore
    interference) need abstract-interpretation cache models or a hybrid
    with measurement. Supported later, per target.
- **Timing budgets as enforced contracts (proposed):** a function or task
  declares a budget, e.g. `within 200 microsecond`. If the computed WCET
  exceeds it, the build fails. The same philosophy as accuracy (R12).
- Same tool: **maximum stack depth** (exact, since there is no
  recursion), reported alongside WCET.
- Report: WCET per function, longest path highlighted, and margin
  against each budget.

## Build organization (R34: convention plus declarative escape hatches, no scripts; owner approved)

Owner's preference: insanely simple and implicit, without limiting
complex projects. Proposal: **implicit by convention, declarative
escape hatches, never scripts.**

**Default (zero configuration):**
- A project is a folder with a manifest at its root (the same manifest as
  imports, R26) and its `.recipe` files.
- `lane build`: the module graph comes from the explicit imports (a DAG),
  so build order and incremental rebuilds are automatic.
- No header files. The compiler reads module interfaces directly, so
  there's no C-style `.h`/`.c` split to keep in sync.
- Outputs: the binary plus every report (trace map, layout, implicit
  conversions, proofs, WCET/stack, coverage).

**Strict rules:**
- **No build scripts and no code execution at build time** (unlike
  Make, CMake, and Cargo's `build.rs`). Builds are reproducible and
  analyzable, and there's no supply-chain foothold.
- **Reproducible builds:** bit-for-bit identical outputs from identical
  inputs. The build records hashes of every input, which feeds the
  DO-178C configuration index and the self-hosting fixpoint.
- No conditional compilation (`#ifdef`).

**Declarative escape hatches for complex projects:**
- **Variants** (e.g. two ECU boards, or hardware vs. simulation):
  declared in the manifest as **module substitution**. Interface
  `hardware.adc` is implemented by `hardware/board_a/adc` or
  `hardware/sim/adc`. Each variant is a separate, verified
  configuration.
- **Workspaces:** several programs (ECUs, partitions) in one repository
  sharing libraries, as in Cargo workspaces.
- **Target description file:** memory map, partitions, processor and
  timing model. Declarative.
- **Generated sources** (e.g. from CAN DBC or requirement tables):
  generated by a separate, explicit tool step and checked in. Or, later,
  imported natively (e.g. the recipe reading DBC signal definitions).

Large ecosystems (Go, Cargo; Bazel at the extreme) show
convention-plus-declarative scales to very large projects.

## Interfaces: spec/body split (proposed)

The owner likes C's header/implementation split: everything public in one
place, implementation and private parts elsewhere. Options:

- **A. Ada-style spec + body files (recommended).** Each module has a
  hand-written **spec** (public types, signatures, contracts) and a
  **body** (implementation and private parts). It keeps what is good
  about C headers and drops the flaws:
  - No textual `#include`, no macros, no include guards.
  - The compiler checks the body matches the spec exactly.
  - The spec is the reviewed contract. Proofs are modular per spec. It
    maps directly to interface control documents and certification
    interface baselines.
  - Changing a body without changing its spec never forces dependents
    to recompile or re-verify.
- **B. Single file with `public` markers**, plus a generated interface
  view (in the IDE and in docs), as in Rust or Go. Less duplication, but
  the public surface isn't a separately reviewed artifact.
- **Variants favour A.** One `.liner` spec with several bodies
  (`board_a`, `sim`) is exactly R34's module substitution. Dependents
  compile and prove against the spec only, so swapping a body never
  re-verifies callers. With B, every variant file repeats the public
  part, and a separate check must ensure they match.
- **Spec file extension: `.liner`** (as in muffin liner; owner's idea).
  Body: `.lane`.
- Owner is tempted by both A and B; undecided. A possible combination:
  `.liner` required only for modules imported from outside their folder,
  or for modules with variants.

## Documentation generator (proposed)

- Doxygen can be pointed at new languages only through an *input filter*
  that rewrites source into C-like text. That's workable as a stopgap but
  loses Lane's semantics.
- **Decided: a Lane-native doc generator named Cookbook.**
  It understands what Doxygen can't: units and LaTeX rendering from the
  recipe, ranges, resolution, accuracy, contracts (`requires`/`ensures`),
  WCET budgets, requirement trace links, and the spec/body split.
- Doc-comment tags familiar from Doxygen/Javadoc (`@brief`, `@param`),
  so there's nothing new to learn.
- **Comment syntax: open** (owner has no strong preference yet). The
  candidates are `//` and `--`. Earlier sketches used both.

## Hardware support: CMSIS and RTOS (proposed)

**CMSIS** (Arm's Cortex Microcontroller Software Interface Standard):
- **CMSIS-SVD** (XML descriptions of every peripheral register on a
  chip) is the big lever. A tool generates Lane interface types from SVD,
  like Rust's `svd2rust`. Explicit bit layouts (R22), read-only and
  write-only fields enforced by the compiler, reserved bits untouchable,
  and reset values known. Generated once and checked in (R34).
- CMSIS-Core equivalents in Lane: startup code, vector table, interrupt
  controller (NVIC), and system timer.
- CMSIS-DSP: its fixed-point q15/q31 kernels inspire `numerics`.
- Non-ARM targets (TriCore, PowerPC, RISC-V) use the same approach where
  vendors publish register descriptions.

**Tasking / RTOS:**
- **Language-level static tasking model**, like Ada's Ravenscar profile.
  Tasks are declared statically with fixed priorities and periods.
  Shared data goes in protected objects with priority-ceiling locking.
  No dynamic task creation.
- Combined with the timing tool, the compiler can perform
  **response-time / schedulability analysis** and *prove every deadline
  is met*, failing the build if not.
- A small Lane kernel implements it (tool name idea: **Oven**). It aligns
  with AUTOSAR OS/OSEK concepts (automotive) and later ARINC 653 time and
  space partitioning (aerospace IMA).
- C interoperability (vendor drivers, existing RTOSes): **deferred**
  (R35). See "Foreign code (C) policy" below.

## Foreign code (C) policy (R35: DEFERRED; not in the initial language)

Owner decision: leave C compatibility out for now. The analysis below
is kept for when it is revisited.

**The hidden costs of allowing C calls**
- **Guarantees stop at the boundary, and not only locally.** C can
  overflow, overrun buffers, and write anywhere, including Lane's static
  data. One bad C call can invalidate proofs about *any* Lane code.
  Memory safety is a whole-program property.
- **Proofs, timing, and stack** analysis can't see inside C. Its
  behaviour, WCET, and stack use become *assumptions*.
- **Hidden heap and state:** C may `malloc` (breaking R5 globally), use
  globals, be non-reentrant, or disable interrupts.
- **Units and ranges vanish:** C integers carry neither. The boundary is
  exactly where Mars-Climate-Orbiter-style mistakes re-enter.
- **Toolchain re-entry:** a C compiler and linker rejoin the build, along
  with their qualification, supply-chain, and reproducibility concerns.
  Our compiler must also implement each target's C ABI (calling
  conventions, struct layout), which is more code to qualify.
- **Certification:** the C code needs its own DO-178C / ISO 26262
  evidence (coverage, reviews), plus integration analysis.
- **Ecosystem cost:** easy FFI means libraries become thin wrappers
  around C, and the ecosystem never becomes pure (Rust's `-sys`
  crates).

**Controls (proposed)**
- **Opt-in per project:** the manifest must say `allow foreign` and list
  every C library with version + hash. Off by default.
- **Quarantined modules:** only modules marked foreign-capable in the
  manifest may declare C functions. Everything else stays pure.
- **Foreign declarations in a `.liner`** with full Lane types, units, and
  ranges, plus `requires`/`ensures`, WCET bound, and stack bound. All are
  marked **trusted assumptions** and listed in the reports.
- **Boundary validation:** values returned from C are checked against
  their declared ranges at runtime (the one place runtime checks exist),
  with every outcome handled explicitly, like `compare`.
- **No pointers into Lane memory:** C receives copies, or dedicated
  buffers in a separate region.
- **Spatial isolation where hardware allows:** C code and data run in a
  separate MPU/MMU region or RTOS partition, so a C bug can't corrupt
  Lane memory.
- **Criticality rule (R26):** DAL A / ASIL D modules may not call C
  without a justification record.
- **Visible purity:** every build reports "100% Lane" or lists the
  foreign code it contains.

## AI integration (proposed)

Owner's thesis: agentic AI lowers the adoption barrier for new languages
that are worth it. Training data comes from adoption, but that lags by a
year or more. These steps work **immediately**, with no training data:

**1. Design for AI (mostly already true)**
- Lane is explicit: no precedence, one canonical format, no implicit
  behaviour, and **types and units visible in every name**. Reasoning is
  local, and an agent doesn't need to chase declarations.
- **Design goal: the complete language reference fits in an AI context
  window** (target: well under 100k tokens). It is a forcing function for
  simplicity.

**2. Tight feedback loops**
- Agents are strongest when a checker tells them precisely what's wrong.
  The compiler, prover, error tracker, and timing tool are that checker.
- **Machine-readable diagnostics from day one:** `--format json`, with a
  stable error code, location, explanation, and suggested fix. Prover
  failures include a **counterexample** (concrete values that break the
  claim).
- AI-written code is only as trustworthy as its verification. Lane's
  proofs and enforced contracts are exactly what makes AI output
  trustworthy in safety work. Positioning: *a language where AI-written
  code can be trusted because the compiler proves it.* Humans keep the
  blind confirmation of expected test results (Taster).

**3. Protocol integration**
- **Language Server (LSP):** `lane lsp`, used by editors and by agents
  through IDE integrations.
- **MCP server (`lane mcp`):** a thin wrapper over the CLI.
  - Tools: check/compile, prove (with counterexamples), explain error
    code, format, run tests, generate MC/DC cases, WCET/stack report.
  - Lookups: query the recipe (available types, units, operations,
    conversions), search the standard library, and look up Cookbook docs.
  - Resources: the language reference, the project manifest, and the
    recipe contents.
- **Agent instructions:** `lane new` generates an `AGENTS.md`/`CLAUDE.md`
  with the project's conventions. Publish a Claude Code skill or plugin
  and equivalents for other agents.

**4. AI-readable documentation**
- `llms.txt` / `llms-full.txt` on the docs site (Cookbook can generate
  them).
- Translation guides: "Lane for C / Ada / MATLAB / Python programmers",
  covering false friends explicitly.
- A large corpus of small, complete, compiling examples, tested in CI so
  they never rot.

**5. Adoption → training data (long term)**
- Open source with a permissive license. High-quality showcase code
  (coreutils, numerics, plotting, the RTOS). Rosetta Code entries.
  Eventually GitHub Linguist registration for syntax highlighting.
- **Migration tools:** AI-assisted C/MATLAB/Simulink → Lane translation,
  with the Lane compiler and prover as the checker. Probably the
  strongest adoption lever in industry.

**6. Errors that link to fixes (owner approved)**
- Every diagnostic has a stable error code, and every code has a docs
  page generated by Cookbook (like Rust's error index and
  `rustc --explain`). CLI: `lane explain <code>`.
- The VS Code extension uses LSP's per-diagnostic documentation link
  (`codeDescription.href`), so each error code is clickable and opens its
  docs page. The page includes the explanation, examples, and common
  fixes.
- Suggested fixes appear as quick-fix code actions. Prover failures show
  their counterexample inline.
- **Agents:** Claude is the priority, but support others through
  vendor-neutral standards: MCP, LSP, and `AGENTS.md`.

## Migration from other languages (assessment)

Converting to Lane is realistic for the code Lane targets. The
**syntax** translates mechanically. The real work is information the
source never recorded:
- **Units, ranges, accuracy:** inferred from names, comments, and
  requirements (AI is good at proposing these), then confirmed by a
  human. This is also where migration finds latent unit bugs.
- **Floating → fixed point:** the biggest semantic change. Ranges and
  resolutions must be chosen, and float-tuned algorithms (small
  divisors, filters) may need restructuring. Results won't be
  bit-identical, so use **back-to-back testing**: run the original and
  the Lane version on the same inputs and compare within the declared
  accuracy. This is standard automotive practice.
- **Dynamic → static memory:** malloc, recursion, unbounded loops, and
  MATLAB's growing arrays must be redesigned.
- **Proof obligations** surface real latent bugs (e.g. overflow) that
  must be fixed.
- Pointers become `in`/`out` parameters. Inheritance becomes composition.
  Exceptions become explicit outcomes. Templates become per-type code or
  built-ins.

Ease by source: MISRA C and Simulink/AUTOSAR fixed-point code (already
static, bounded, often fixed-point) is **easiest**. Ada/SPARK is closest
in spirit. MATLAB is good for numerics but needs float→fixed and static
sizing. General C++, Python, and desktop code is **hardest**.

## Showcase projects: Unix tools and an OS (ideas)

- **Core Unix utilities: planned (owner: "let's do coreutils in Lane at
  some point").** (`cat`, `wc`, `head`, `tail`, `cut`, `tr`,
  `uniq`, `grep`, `sort`, ...). Excellent sample projects that stress
  strings, files, and arguments.
  - Precedent: Ubuntu 25.10 replaced GNU coreutils with the Rust
    `uutils` coreutils (and `sudo` with `sudo-rs`). Lesson: the hard part
    is exact GNU compatibility, and uutils uses the GNU test suite as its
    oracle. Lane can do the same.
  - Static memory means streaming with fixed buffers. Arbitrarily long
    lines are handled explicitly in chunks. `sort` on large inputs needs
    an external merge sort with temp files. `grep` needs bounded regex
    automata.
  - Lane can call the **Linux system-call interface directly**, without
    libc (as Go does), which keeps it stand-alone.
- **A Lane operating system:**
  - Lane userland on the Linux kernel: feasible medium-term.
  - Natural fit: a **Lane separation kernel / RTOS** for safety
    systems. Static allocation suits it (seL4, a formally verified
    microkernel, avoids dynamic allocation in-kernel too). On-brand and
    valuable.
  - A full general-purpose Lane Unix: long-term moonshot. General-purpose
    OSes are inherently dynamic (fork, mmap, unbounded processes), which
    conflicts with R5. It is possible with fixed-size kernel tables, as
    early Unix did with its fixed `NPROC` process table, but not a
    near-term goal.

## Built-in test framework with MC/DC generation (proposed)

Goal: the toolchain does the mechanical work of reaching MC/DC, and the
human supplies only what must come from the requirements.

**Why this language makes it tractable**
- Every decision is explicit and named (context plus guard). There is no
  hidden control flow.
- Every input has a declared range, so the input domain is bounded. The
  SMT solver can *construct* inputs that make each condition
  independently affect the decision. Most tools only measure coverage
  after the fact.
- **Infeasible combinations are proven infeasible**, not left as
  unexplained gaps. The proof becomes the coverage justification.
- No heap, no recursion, static memory: harnesses are simple and
  deterministic.

**Workflow**
1. Requirements-based tests come first. Each test links to a requirement
   ID.
2. The tool measures coverage (statement, decision, MC/DC) at Lane source
   level.
3. For each gap, the tool generates the minimal MC/DC case set (n+1 cases
   for n conditions) and shows the inputs to the user, rendered with
   units.
4. **The user enters the expected result *blind*,** without seeing what
   the code computes, from the requirement. Then the tool runs the code
   and compares. This avoids the "oracle problem" of rubber-stamping
   whatever the code does.
5. Where a function has `ensures` contracts derived from requirements,
   those contracts are an independent oracle and check results
   automatically.
6. Gap analysis as DO-178C §6.4.4.3 requires: a gap that no requirement
   explains is classified as (a) a missing or incomplete requirement,
   (b) dead code to remove, or (c) deactivated code to justify. The tool
   must not just generate tests to cover code with no requirement.

**Test records** are reviewable, version-controlled data: inputs,
expected outputs (with unit and tolerance, using R12), requirement ID,
rationale, who confirmed, and when.

**Also generated:** boundary-value cases from the declared ranges and
resolutions (min, min+step, nominal, max−step, max), and robustness cases
at hardware/interface boundaries, where raw data enters the type system.

**Qualification:** test generation and coverage measurement are
verification tools, qualified under DO-330 TQL-5. That is far lighter
than the compiler's qualification. Coverage is measured on Lane source.
The C backend must preserve decision structure so source-to-object
traceability holds for Level A.

## Compilation and traceability (proposed)

DO-178C Level A requires source-to-object traceability (§6.4.4.2b).
Object code that doesn't trace to source needs extra verification.
Traceability therefore limits optimization. That fits the "nothing
behind the scenes" principle.

**Decided (R15): Lane stands alone. No C (or other language) in the
product path.** The Lane compiler generates machine code itself.

**Lane → Lane IR → machine code (our compiler)**
- Deterministic, structure-preserving translation. Each Lane statement
  becomes an identifiable machine-code sequence, using a small,
  documented set of code-generation templates (which are themselves
  reviewable).
- Emits a **trace map**: Lane file:line ↔ object address (plus
  requirement IDs), and debug info (DWARF) pointing at Lane source.
- With only one translation step, traceability is *direct*.
- No optimizing transformations: no inlining, common-subexpression
  elimination, reordering, or loop transformations.
- Allowed: evaluating compile-time constants (exact rationals → declared
  type), which is already part of the language semantics.
- **Advisory optimizer:** the compiler *reports* opportunities ("this
  expression is computed twice; consider naming it") and never applies
  them itself. The programmer makes the change in source, where it is
  reviewed and traced.
- **Dead code is a compile error**, never silently removed. DO-178C wants
  dead code removed from the source.

**Consequences of standing alone**
- The MISRA C mapping problem disappears. `restart` and `leave` of any
  context, inner or outer, are plain jumps in machine code.
- We must build: an instruction selector per target ISA, an object-file
  writer (ELF; PE/COFF for a Windows host), a linker or linker-script
  handling, startup code, and debug info.
- The whole compiler is ours to qualify (DO-330 TQL-1 / ISO 26262 TCL3).
  The no-optimization, template-based design keeps that tractable.
  Consider translation validation (checking each output against its
  source) as additional evidence.
- Automated checks compare decision counts and branch structure between
  Lane source and object code.

**Performance:** most of the cost is offset by the language itself: no
heap, static memory, fixed-point (no FPU), and no dynamic dispatch. A
straightforward translation is already efficient, and unoptimized,
predictable code also makes WCET analysis tighter.

## Strings (R21: fixed-size character arrays, decided; details proposed)

Owner's direction: strings are fixed-size character arrays, similar to C.
That fits static memory (R5). Proposed refinements to avoid C's string
bugs:

- **Bounded strings, no null terminator.** A string has a compile-time
  *capacity* N and a current *length* (a ranged value 0..N), stored
  alongside the characters. Comparable to Ada `Bounded_String` and Rust
  `heapless::String<N>`.
  - C's null terminator is rejected. It can go missing (overruns),
    finding the length takes O(n), and strings can't contain a 0 byte.
    Null-terminated text is produced only at OS/hardware boundaries, by
    explicit conversion.
  - **Decided: exact fixed length, padded with spaces** (as in Ada
    `String`, Fortran `CHARACTER*N`). This supersedes the bounded
    capacity-plus-length proposal above.
    - Natural starting value: all spaces, so there is never uninitialized
      text.
    - **Timing:** every operation (copy, compare, search) touches exactly
      N characters, independent of content, so execution time is
      constant and WCET equals the actual time.
    - Assigning a shorter literal pads it. A longer one is a compile
      error, never silent truncation. Runtime text from outside (e.g. a
      received message) that might not fit must be handled explicitly.
    - Trailing spaces are not data: "ABC" in a 6-char string *is*
      "ABC␣␣␣". Text with meaningful trailing spaces needs a byte array.
    - **Decided: strings must be the same length to compare.** Lengths
      are part of the type, so this is checked at compile time.
    - Comparing parts of strings uses an explicit region with a stated
      length, like Java's `String.regionMatches(offset, other,
      otherOffset, len)` or C's `strncmp`. Proposed form, a **slice with
      a constant length** that yields a fixed-length string, so the
      normal `==` rule applies:
      ```
      when callsign[start 1 length 3] == "BAW" { ... }
      ```
      - The length must be a compile-time constant, so the result type
        is known. The start may be a runtime value, and it is proven in
        bounds (start + length ≤ string length).
      - **Decided (R32): zero-based indexing** everywhere (strings,
        arrays). Open: exact slice syntax.
    - "Used length" = position of the last non-space character. Finding
      it is an O(N) scan, but N is fixed, so it is deterministic.
- **Every index and slice is proven in bounds** (AoRTE). There are no
  runtime overruns.
- **Literals** have their exact length. `"OVERSPEED"` fits any string with
  capacity ≥ 9, which is checked at compile time.
- **Concatenation and append:** the result capacity must be proven
  sufficient. Otherwise the programmer handles both outcomes explicitly
  (fits / doesn't fit), in the style of `compare`. There is no silent
  truncation.
- **Characters (decided): 7-bit ASCII only for now.** It matches ASCII
  source files, displays, and logs. Raw bytes are a separate type. Anyone
  needing UTF-8 can handle it as byte arrays. (UTF-8 is 1-4 bytes per code
  point, so no fixed bytes-per-character exists.)
- **Numbers to text:** the compiler knows each quantity type's range and
  resolution, so it knows the maximum printed width. For example,
  `speed_mps` 0..100 at 0.01 prints as at most `"100.00 m/s"`, 10 chars.
  Formatting buffers are sized at compile time, and formatting can't
  overflow.

## Type and unit registry: `.recipe` files (owner's idea, proposed)

One file (or a few) defines the types for a whole project or folder
scope, instead of scattering type definitions through the code. Contents:

- **Dimensions:** length, time, mass, angle (turns), and so on.
- **Units:** `m`, `s`, `ft` (= 381/1250 m, an exact rational), `kt`.
- **Quantity kinds:** speed = length/time; torque and energy are distinct
  kinds that share a dimension.
- **Domain types:** `airspeed`, which is a speed in kt with range,
  resolution, and accuracy.
- **Name grammar:** which name suffixes map to which type and unit (the
  compiler decodes `airspeed_kt` using the registry).
- **Declared operations:** `length / time -> speed`, and so on (R4).
- **Conversions:** exact-rational factors.
- **Prefixes:** SI prefixes (nano, micro, milli, kilo, mega, giga, ...)
  defined once and applied to every unit that allows them (km, mm, us,
  MW). Binary prefixes (Ki, Mi) are kept distinct from kilo/mega.

Proposed rules:
- Written in a **declarative subset of Lane**, using the same parser, so
  there is only one grammar to qualify. The `.recipe` extension marks the
  file's role.
- **Scoping:** a `.recipe` applies to its folder and every subfolder.
  Subfolders may **add** types but never **redefine** or shadow inherited
  ones. Strict and predictable.
- A **standard recipe** ships with the language: SI dimensions and units
  plus common aerospace and automotive units. It is verified once, so
  projects don't start from scratch.
- The Icing renderer and the MC/DC test generator read the same registry,
  for display and for unit-aware test values.
- Open: libraries bring their own `.recipe`. How are conflicts between
  two libraries' types resolved? Probably all libraries must share the
  standard recipe's dimensions, and library-specific types are namespaced
  by library.

### Automatic unit conversion (R25, decided by owner)

Conversions declared in the recipe are applied **implicitly**. This is a
deliberate, bounded exception to "nothing behind the scenes", made safe
by these rules (proposed):
- **Same quantity kind only.** ft ↔ m and kt ↔ m/s convert. Torque ↔
  energy never converts, and length ↔ time is a type error as before.
- **Exact factors:** factors are exact rationals from the recipe. Thanks
  to exact intermediate semantics, conversion inside an expression is
  exact. Rounding happens only once, at the final store into the
  destination type (consistent with R12). The error tracker includes it.
- **Which unit wins:** operands convert to the unit of the destination
  (assignment target, parameter, or the declared result of an
  operation). Mixed-unit expressions like `alt_ft + delta_m` are computed
  exactly and rounded once into the target.
- **Absolute vs. relative quantities:** affine conversions (°C ↔ °F, K)
  apply offsets only to absolute values. Temperature differences convert
  by scale only. The recipe must mark which is which.
- **Visible in tools:** every implicit conversion is listed in the
  compiler report, and Icing can mark it in the editor. Implicit in the
  source, but never invisible.
- Prior art: the Mars Climate Orbiter loss (lbf·s vs N·s) is exactly what
  typed, automatic conversion prevents.
- **Decided (R28): identifiers and keywords are case-insensitive** (as
  in Ada, Fortran, Pascal, SPICE). The formatter rewrites every
  occurrence to one canonical capitalization: the declared spelling for
  names, lowercase for keywords. `Airspeed_KT` and `airspeed_kt` are the
  same name, and only one form ever appears in formatted code.
  - Consequence: unit tokens that differ only by case collide.
    - `MW` megawatt vs `mW` milliwatt: a factor of 10^9.
    - `Mm` megametre vs `mm` millimetre.
    - `Pa` pascal vs `pA` picoampere.
    - `T` tesla vs `t` tonne.
  - **The recipe must reject any case-insensitive collision** between
    unit tokens, prefixed or not. The registry is then guaranteed
    unambiguous.
  - Name tokens therefore need case-independent spellings. Options:
    (a) spelled-out units and prefixes (`power_megawatt`,
    `length_millimetre`), matching the English-keyword philosophy;
    (b) SPICE-style short tokens (SPICE is case-insensitive and uses
    `m` = milli and `meg` = mega). Icing renders proper SI symbols (MW,
    mm, µs) in the editor either way.
- **Decided (R29): units are spelled out in names** (`metre`, `knot`,
  `megawatt`), per the English-word philosophy. Single canonical spelling
  per unit, from the recipe.
  - **Spelling (R30, decided):** Canadian spelling (metre, litre, colour,
    centre). Where Canadian usage doesn't specify, use US spelling. This
    applies to keywords, the standard recipe, and documentation.
  - Singular vs. plural unit names (`knot` vs. `knots`): **deferred**.
  - **Problem with "unit = everything after the last underscore":** spelled-out
    compound units contain underscores themselves (`metre_per_second`,
    `newton_metre`), so the last-underscore rule would see only
    `second`.
  - **Decided: double underscore separates the unit:**
    `left_wheel_speed__metre_per_second`, `vne_airspeed__knot`. Everything
    after `__` is the unit expression, parsed with the recipe grammar
    (`per`, products by `_`, `squared`/`cubed`). Explicit and unambiguous,
    with no guessing.
  - Rejected alternative: greedy longest suffix that matches a known
    unit. It works mostly, but it's implicit and fragile when
    descriptive words are also unit names (`second_stage_thrust...`).
  - Open: where the *type* sits (R1). Proposed: the last word before
    `__` is the recipe type (`..._airspeed__knot` → type `airspeed`),
    and words before it are free description.
- **Rendering (Icing), decided:** the recipe gives the **complete** LaTeX
  rendering for every unit it declares, compound units included. Nothing
  is generated from unit structure; the owner wants no rendering
  assumptions. (Open: whether prefixed forms such as kilometre also need
  an explicit rendering, or whether prefix + unit concatenation is
  acceptable.)
  - VS Code feasibility: the editor is a fixed-height text grid, but an
    extension can hide the raw suffix with a decoration and draw an SVG
    image inline (`contentIconPath`), e.g. a stacked fraction rendered by
    KaTeX/MathJax to SVG. Caveats: the fraction must fit one line's
    height (small at normal font sizes); show raw text on the line with
    the cursor (Obsidian-style live preview); a full-size version in
    hovers. Fallback: compact Unicode such as `m·s⁻¹` or `m⁄s`, plain
    text with no images. Needs a prototype.
- **Naming hazard (now partly resolved by R28):** prefix/unit
  collisions. `m` is metre *and* milli. `ms` could be millisecond or
  metre·second. `M` (mega) vs `m` (milli) needs case-sensitive names, or
  spelled-out prefixes. The suffix grammar must make every unit string
  parse exactly one way. Candidates: explicit `per`/product separators
  (`m_per_s`, `N_m`), and case-sensitive unit symbols.

## Declarations (first draft, for discussion)

Everything here follows the decided rules: types and units come from the
name (R1, R3, R29), the recipe defines them (R25), English keywords
(R27), K&R braces, `;`, `:=`.

**Recipe file (`flight.recipe`):**
```
dimension length;
dimension time;

unit metre measures length {
    render "\mathrm{m}";
}
unit second measures time {
    render "\mathrm{s}";
}
unit foot measures length {
    equals 381/1250 metre;
    render "\mathrm{ft}";
}
unit metre_per_second measures length per time {
    equals metre per second;
    render "rac{\mathrm{m}}{\mathrm{s}}";
}
unit knot measures length per time {
    equals 1852/3600 metre_per_second;
    render "\mathrm{kt}";
}

quantity distance measures length;
quantity duration measures time;
quantity speed measures length per time;

type airspeed is speed {
    range 0 to 400 knot;
    resolution 1/10 knot;
    accuracy 1/2 knot;
}

operation distance / duration gives speed;
```

**Lane code** (constants in UPPER_SNAKE_CASE, decided as R31):
```
constant VNE_AIRSPEED__KNOT := 250;
variable indicated_airspeed__knot := 0;
variable indicated_airspeed__metre_per_second := 0;
```
- The keyword says constant or variable. The **name says everything
  else**:
  - the last word before `__` is the recipe type (`airspeed`);
  - after `__` is the unit (`knot`);
  - the words before the type are free description (`vne`,
    `indicated`).
- Every variable must be initialized. Storage is static (R5).
- **R31:** constants are written in UPPER_SNAKE_CASE, and everything else
  in lower snake_case. Names are case-insensitive (R28), so case carries
  no meaning for the compiler. The formatter enforces it from the
  declaration, for readers. Because of that, the `constant` keyword is
  still required; capitalization alone can't make something constant.
- **Ranges only in the recipe (owner leaning toward this; it answers open
  question 2).** Effect on overflow proofs: the prover starts from the
  type's range, which may be wider than a particular variable ever
  needs. Mitigations, none of which need per-variable ranges:
  - Flow-sensitive range analysis: inside `when x < 250 { ... }` or a
    `compare` branch, the prover already knows the narrower bound.
  - Function contracts (`requires`) narrow parameter ranges.
  - Declare a narrower recipe type when a quantity really has a
    narrower range.
  - Cost: intermediate widths are chosen from type ranges, so they are
    occasionally wider than strictly needed. There are also more recipe
    types to declare. Benefit: every range is in one reviewed place, and
    consistent across the project.
- A variable stores values in the unit its name gives. The type's range,
  resolution, and accuracy are converted exactly (rational scale), so
  the same `airspeed` type can be held in knot or metre_per_second.
- Types without a unit (choices/enumerations, strings, records) have no
  `__` part. Their type is the last word:
  ```
  -- recipe
  type engine_state is choice of stopped, starting, running;
  -- code
  variable main_engine_state := stopped;
  ```
- Base types (`int`, `bool`) don't exist in user code (R2). Even a yes/no
  value is a declared choice type.

**Open questions on this draft**
1. Must recipe type names be **single words** (no underscores)? Then
   "last word before `__`" is unambiguous. Otherwise `ground_speed__knot`
   could be description `ground` + type `speed`, or type `ground_speed`.
   Proposed: single words.
2. Per-variable range narrowing (e.g. a variable restricted to 0..250 kt
   inside the 0..400 kt type)? Or only through new recipe types?
3. Dimensionless numbers (counts, ratios, percentages): `retry_count`
   with `__each`? `__percent`? Or a unit-less numeric type?
4. Keyword choice: `constant`/`variable`, and recipe words `measures`,
   `equals`, `render`, `gives`.

## Imports and modules (R26: combine A + B + C, decided in principle)

Owner's goals: a clear distinction between libraries and local files (as
in C's `<...>` vs `"..."`), no include paths, and maximum strictness.

**Proposal A: two keywords, root-relative paths**
```
use lib aerolib.atmosphere;          -- external library, by package name
use local flight.control.pid;        -- this project, path from project root
```
- The folder structure *is* the module structure. No relative `../`
  paths and no search paths.
- `lib` and `local` are distinct namespaces. A local module can never
  shadow a library, or the reverse.

**Proposal B: manifest-driven (strictest)**
- A project manifest lists **every** module and **every** library (exact
  version + content hash). An import may only name something in the
  manifest; anything else is an error.
- The whole dependency graph is visible in one reviewed file. Like Ada
  GPR project files or Bazel BUILD files.
- Certification bonus: the manifest is most of a DO-178C **Software
  Configuration Index**, which could be generated from it.

**Proposal C: explicit item imports**
```
use lib aerolib.atmosphere { density_at, sea_level_pressure };
```
- Every imported name is listed, with no wildcards. A reader can find the
  origin of any name without tools.

**Strictness rules (proposed for any option)**
- No wildcard imports.
- No circular imports. The module graph is a DAG, which also gives
  modular proofs and build order.
- No conditional imports and no preprocessor.
- Unused imports are compile errors.
- Libraries pinned by version **and** content hash (supply-chain
  integrity).
- **Criticality-aware imports:** each library and module declares its
  assurance level (DAL A-E / ASIL A-D / QM). Importing lower-assurance
  code into higher-criticality code is a compile error unless a
  partitioning or justification record is declared.

**Decided in principle (R26):** combine them. B's manifest for
libraries and versions, A's `lib`/`local` keywords and root-relative
paths, and C's explicit item lists. The owner likes parts of each; the
exact syntax and which strictness rules to adopt are still to settle.

## Multi-dimensional arrays (R33: native and efficient, decided; design proposed)

Owner's goal: MATLAB-level ease with vectors, matrices, and N-d arrays,
built into the language, and efficient.

- **Static shapes.** Dimensions are compile-time constants and part of
  the type (static memory, R5). **Shapes are checked at compile time:**
  (3×4)·(4×2) → (3×2), and a mismatch is a compile error, not a MATLAB
  runtime error.
- **Language-provided**, not a library (consistent with R16: no
  generics, so the language supplies containers). Verified once.
- **Row-major** layout (C, NumPy default). Proposed; MATLAB and Fortran
  use column-major. Interface types can declare either.
- **No implicit broadcasting** (NumPy's silent shape expansion).
  Expanding a vector across a matrix is written explicitly.
- **Operators (decided: spelled out, never left to chance; keywords
  open, owner unsure about the ones below).** `*` on matrices means matrix
  product in MATLAB but element-wise product in NumPy. Per R27, `*` is a
  compile error between arrays. Proposed English forms:
  - `a matmul b`, `a dot b`, `a cross b`
  - `each a * b`: element-wise, any operator
  - `transpose a`
  - Wording open.
- **Units in arrays:**
  - Homogeneous arrays: one unit for every element (a position vector in
    metres). Supported first.
  - Heterogeneous (**owner approved, planned**): state vectors
    ([position, velocity]) and Kalman filter covariances (unit of
    P[i,j] = unit_i × unit_j). Hart's *Multidimensional Analysis* shows
    dimensionally consistent matrices have row/column unit structure. **No mainstream
    language checks this**, and it is a real source of filter bugs.
- **Reference frames:** a vector type carries its frame (body, NED, ECEF).
  Rotation types are typed `from` one frame `to` another. A rotation
  from body to NED applied to a body vector gives an NED vector. Mixing
  frames is a compile error.
- **Fixed-point linear algebra:** dot products accumulate in widened
  intermediates. Range is proven (n × max product), and the error
  tracker bounds the accumulated rounding (R12).
- **No silent singularity:** no plain `inverse`. Solving a linear system
  returns an exhaustive outcome (solved / singular / ill-conditioned
  beyond the accuracy budget) that must be handled, like `compare`.
- **Efficiency without hidden optimization:** built-in array operations
  use fixed, documented code templates per target, possibly SIMD.
  Element order is fixed and documented. They are traceable because
  each template is reviewed once as part of the language.
- Slicing: constant-length slices along each dimension (as for strings),
  e.g. `m[row 2, all]`. Syntax open.

## Early libraries: `numerics` and `plotting` (goal)

The owner wants NumPy-like and Matplotlib-like capabilities early.

- **Numerics library:** mostly built on the native arrays above. It
  differs from NumPy by design: static shapes, fixed-point, unit-aware,
  frame-aware, and no broadcasting. Contents: linear algebra (solve,
  decompositions), statistics, filtering, interpolation, lookup tables,
  and integration.
- **Plotting library:** host-side. It writes **SVG** directly (plain
  text, bounded size, so fixed buffers work). **Axis labels and units
  come from the types automatically**, rendered with the recipe's LaTeX.
  Alternatively, it plots in the browser via the Wasm target.
- Roadmap: as soon as the interpreter runs real programs, before
  self-hosting. Plotting also needs file output.
- **Core library names are plain (decided):** `numerics`, `plotting`.
  The bakery theme is for tools only.

## Integer representation (R22, decided: compiler chooses)

The user declares only the **range**. Signedness and bit width are chosen
by the compiler using a fixed rule written into the spec. They are never
declared in ordinary code. Base types like `int32` don't exist in user
code (R2).

- **Why this is safe, and not "behind the scenes":**
  - Overflow is ruled out by proof (R14 and the intermediate-overflow
    rules), and arithmetic means exact math. So **width cannot change a
    program's meaning**, only its memory use and speed.
  - The rule is deterministic and documented, so anyone can predict the
    result from the source.
  - The compiler report lists the chosen representation of every type.
- **Proposed rule:** signed if and only if the range includes negative
  values. Width is the smallest of 8/16/32/64 bits that holds the range.
  - Open: smallest width (saves memory) vs. the target's natural word
    size (faster on some CPUs, e.g. 32-bit on ARM). This could be one
    project-wide setting that is visible in the build configuration.
  - No biased/offset storage by default (e.g. 1000..1255 is not stored in
    8 bits). No automatic bit-packing of arrays. Both are available only
    explicitly.
- **Exception: interface types need explicit layout.** Hardware
  registers, memory-mapped I/O, bus messages (CAN, ARINC 429, MIL-STD-1553),
  file formats, and shared memory must match an external bit layout
  exactly. These use an explicit **representation clause** giving bit
  width, signedness, bit position, and byte order (endianness), as in
  Ada's `for T'Size use ...` and record representation clauses. Boundary
  conversion between interface and internal types is explicit.
- Fixed-point types follow the same rule for their stored integer.

### Bit packing (deferred, not in the first version)

Storing exactly the bits a range needs: 0..100 → 7 bits, 0..1000 → 10
bits, a flag → 1 bit.

- **Cost per access:**
  - Read = load word, shift, mask (+ sign-extend if signed).
  - Write = read-modify-write: load, clear field, OR in value, store.
  - A field that straddles a word boundary needs two loads/stores.
  - Typically 2-6 extra instructions. That is still deterministic, so
    WCET stays analyzable.
- **Benefit:** modest for scalars (7 vs 8 bits saves 12.5%). Large for
  arrays of small-range values: flags save 87.5%, 10-bit values save
  37.5%, and tables, history buffers, and logs gain the most. On MCUs,
  RAM is usually scarcer than flash, so trading code size (flash) and
  cycles for RAM is often a good deal.
- **Safety hazard: concurrency.** Read-modify-write on a shared word
  means that if an ISR or another task writes a neighbouring field
  between the load and the store, its update is lost. **Rule: the
  compiler must not pack together data written by different
  tasks/ISRs.** It must reject the layout (or use atomic access), never
  silently allow it.
- Never applies to interface types; their layout is explicit (R22).
- **R23 (deferred): no bit packing for now.** An earlier draft decision
  (packing arrays by default) was withdrawn. The notes below are kept for
  a possible future version. Previously considered:
  arrays and lists bit-packed by default, with no project-wide packing
  flag. Scalars and records are not packed.
  - Elements whose range exactly fills a standard width (e.g. byte arrays
    0..255, or 0..65535) use plain layout. The compiler takes a separate,
    simple path, with no shift/mask code.
  - Only arrays whose element range leaves unused bits get packed.
  - Proposed: an explicit `unpacked` annotation to opt out, e.g. for hot
    loops in a control law or for arrays written by several tasks.
  - Proposed: **no element straddles a word boundary.** For example,
    10-bit elements go 3 per 32-bit word, wasting 2 bits. Every access is
    then one load/store plus shift/mask: simpler code, faster, and still
    most of the savings. Elements of 1, 2, 4, 8 bits never waste
    anything.
  - The concurrency rule applies. If different tasks/ISRs write
    different elements of one packed array, the compiler **rejects** it
    and the programmer adds `unpacked`. It never silently falls back.
  - Packed elements have no address (Lane has no pointers anyway).
    Passing one as `in out` is copy-in/copy-out.
  - Scope: arrays of scalars first. Arrays of records are later.
  - Certification note: tests and analyses run on the shipped layout,
    which is now the default.
- **Middle ground:** byte packing rounds to whole bytes, e.g. 0..100000
  in 3 bytes instead of 4. Fewer shift/mask operations, but unaligned
  accesses fault on some cores (e.g. Cortex-M0), so the compiler must
  emit byte-wise access there.
- **Decided (R24): free win, on by default.** The compiler reorders fields of
  *internal* records (never interface records) to remove padding. This
  saves memory at no speed cost. The rule is documented, and the result
  appears in the layout report.

## Limited object orientation (proposed)

Reference: **DO-332**, the Object-Oriented Technology and Related
Techniques supplement to DO-178C. Its vulnerability analysis covers:
inheritance (requires *local type consistency* / Liskov substitution
verification), dynamic dispatch (coverage and WCET problems),
polymorphism, overloading, type conversion, exceptions, dynamic memory
and garbage collection, virtualization, templates/generics, and inlining.

Strategy: include the features that carry low risk under DO-332, and leave
out the ones that create the verification burden. Then most OOT-specific
objectives don't apply, and we document why.

**Include ("struct as object")**
- **Records:** named fields, each with its own type, unit, range, and
  accuracy.
- **Methods:** functions bound to a record type, with an *explicit* self
  parameter (no hidden `this`). Parameter modes are explicit: `in`,
  `out`, `in out` (as in Ada). No pointers.
- **Encapsulation:** private fields, modifiable only by the record's own
  module.
- **Type invariants:** proven to hold at every public boundary. This ties
  into native formal methods.
- **Composition:** a record contains other records.
- Records can be quantities: e.g. a 3-vector in a reference frame. Their
  arithmetic is declared the same way as scalar arithmetic (R4).

**Exclude**
- Inheritance and subclassing (so no LSP verification is needed).
- Dynamic dispatch / virtual methods (so no vtables and no dispatch
  coverage problem).
- Overloading. It also conflicts with type-in-name.
- Hidden constructors/destructors. Initialization is explicit, and
  destructors are pointless with static memory.
- Exceptions, and GC or dynamic allocation (already excluded by R5).

**Decided (R16): no user-defined generics.** The owner's reasoning:
generics are a verification burden in safety-critical work.
- Every instantiation must be verified separately (DO-332), and
  instantiations multiply code, test, and proof effort.
- Mitigation: **language-provided** fixed-capacity building blocks,
  verified once as part of the language and compiler qualification. Users
  can't write generic code, but they can use these with any element type:
  - Arrays: fixed length, indexed by a ranged index type (as in Ada).
  - Possibly bounded stack, queue/ring buffer, and table/map, all with
    static capacity.
- Mitigation: **built-in numeric operations on every quantity type**:
  comparisons, `min`, `max`, `abs`, `clamp`. Without them, every unit
  type would need its own copies. `sqrt` follows declared dimension rules
  (sqrt of m² → m).
- Remaining cost: algorithms like sort or search over different record
  types are written once per type, or work on index arrays. This is
  acceptable, and each copy is directly verifiable.
- Compile-time interfaces: not planned.

## Candidate safety properties (to discuss)

- No undefined behavior. Integer overflow is either a compile-time
  proof obligation or defined behavior, never silent wraparound.
- Ranged types (as in Ada): `altitude` is a value in -1000 .. 60000 ft.
- No dynamic memory allocation after initialization.
- No unbounded recursion; loops have provable bounds, so worst-case
  execution time (WCET) can be analyzed.
- Contracts (pre/postconditions) with a path to formal proof (SPARK-like).
- Deterministic concurrency model, like Ada's Ravenscar profile.
- Fixed-point arithmetic as a first-class feature.
- Bidirectional traceability between requirements and code.

## Implementation strategy (proposal)

- **Stage 0**: a bootstrap compiler written in an existing language. It
  is temporary scaffolding and is discarded once Lane self-hosts.
- **Lane IR + interpreter first**: Stage 0 compiles to Lane's own
  intermediate representation (IR), and an IR interpreter runs it. That
  makes the language usable (tests, the prover, even an early self-host)
  before any native backend exists.
- **Native backends** (stand-alone; no C). The goal is broad support,
  starting with the most popular targets:
  1. x86-64 (Windows and Linux): the host, needed so the compiler runs on
     development machines and can self-host.
  2. ARM Thumb-2 (Cortex-M, Cortex-R): the largest embedded ecosystem,
     widely used in automotive (e.g. Cortex-R52). Cheap boards, and QEMU
     for automated testing.
  3. AArch64 (Cortex-A): ADAS domain controllers, newer avionics, and
     Apple Silicon and ARM Linux hosts.
  4. Infineon TriCore (AURIX): dominant in automotive powertrain and
     chassis safety MCUs.
  5. PowerPC (NXP e200/e500/e6500): automotive (MPC57xx) and legacy and
     current avionics.
  6. RISC-V: emerging, open ISA.
- **WebAssembly target (proposed, possibly early).** The Rust-for-web
  equivalent: Rust compiles to `wasm32` and uses wasm-bindgen, wasm-pack,
  and Trunk. Lane maps onto Wasm unusually well:
  - Wasm has only *structured* control flow: `block`, `loop`, and
    `br <label depth>`. Lane contexts, including leaving or restarting an
    outer context, map directly, with no goto and no flag variables.
  - Static memory fits Wasm's linear memory, so no allocator is needed.
  - Integer-only arithmetic fits Wasm's deterministic i32/i64 operations.
    128-bit intermediates are emitted as i64 pairs.
  - Wasm has a formal, mechanized specification (WasmCert), which helps
    qualification arguments.
  - Simpler than a native target: a single module binary format, with no
    linker or ELF.
  - Runs everywhere through a runtime (wasmtime, or a browser), so it is
    a portable way to execute Lane tests before native backends exist.
    It could replace or follow the IR interpreter.
  - Enables a **browser playground**: the Lane compiler itself compiled
    to Wasm, with editor, Icing rendering, and prover in the browser.
    Valuable for adoption when open-sourced.
  - Use cases: simulation and "digital twin" runs of the same verified
    control law, HMI prototypes, and teaching.
  - Needs: the Wasm emitter, a JS binding generator for exported and
    imported functions (how quantity types appear to JS, e.g. scaled
    integers plus unit metadata), and text/strings, which Lane hasn't
    designed yet.
  - Wasm is a *target*, not an intermediate language. The native product
    path stays stand-alone (R15).
- **Stage 0 language: Rust** (proposed). It has memory safety, enums and
  pattern matching that suit ASTs and IR, built-in testing, and
  cross-platform builds. C would mean faster-to-crash string and tree
  handling for a tool we throw away anyway.
- **Stage 1**: rewrite the compiler in Lane and compile it with Stage 0.
- **Stage 2**: Stage 1 compiles itself. Its output must match Stage 1's
  output byte for byte (the self-hosting fixpoint).
- **Qualification note**: a self-hosted compiler raises the "trusting
  trust" problem. Plan for tool qualification (DO-330, ISO 26262-8 §11)
  and consider diverse double-compiling.

## Functions, errors, contexts, comments, arrays (decisions of 2026-11-17)

**Functions (R37), revised: Ada-style.** A `procedure` has no result and takes `in` (by value) or `in out`/`out` (mutable reference) parameters. A `function` takes only `in` parameters, returns one value (possibly a record), and has no side effects: it can't write globals or call procedures, and the compiler enforces this. Recursion is rejected (call-graph cycle check, R5). Earlier draft below, superseded where it differs.

Earlier draft: the owner prefers C-style syntax. Since a name
carries its type and unit, the **result's name** takes C's return-type
position, and parameters need no separate type:
```
function ground_speed__knot compute_ground_speed(
    in true_airspeed__knot,
    in wind_speed__knot,
) {
    return true_airspeed__knot + wind_speed__knot;
}

function void reset_filters(void) {
    return;
}
```
Considered from other languages:
- Ada distinguishes **functions** (return a value, no side effects,
  usable in expressions and proofs) from **procedures** (effects, no
  value). SPARK relies on this for proofs. Proposed: a `void` function
  is Lane's procedure, and a non-void function must be free of side
  effects (no `out` parameters, no writes to module state). The
  compiler enforces it.
- Ada's parameter modes (`in`, `out`, `in out`) replace C pointers.
  Adopted.
- Contracts go between the signature and the body: `requires ...;`,
  `ensures ...;`, `within 200 microsecond;`. Syntax provisional.
- `(void)` is required for an empty parameter list (owner likes C's
  explicit void).

**Error handling (R38).** Exhaustive outcomes, like `compare`. Nothing
functional is lost:
- *Cost:* errors aren't propagated implicitly up the call chain (no
  exceptions, no Rust-style `?`). Each caller handles or forwards
  explicitly, which is verbose. An explicit forwarding shorthand could
  come later.
- Runtime errors inside Lane code can't occur (AoRTE is proven).
  Hardware and environment faults (bus fault, watchdog, lockstep
  mismatch) go to a declared system-level safe-state handler (RTOS),
  not to exceptions.
- **No NaN, no null.** In-band sentinels propagate silently. Separate
  status flags (owner's instinct) are safer, but can be ignored or fall
  out of sync with the value. **Proposal: outcome types that tie status
  and value together**, where the value is only accessible inside the
  branch that checked the status. Domain precedent: ARINC 429's
  Sign/Status Matrix (normal / no computed data / functional test /
  failure warning). Sketch:
  ```
  outcome airspeed_reading {
      valid gives airspeed__knot,
      stale,
      failed,
  }
  ```
  Consuming it requires exhaustive branches. Depends on the non-numeric
  types design (deferred).
- `void` exists only as "no result / no parameters". It is never a value.

**Compare (R20).** It must be exhaustive (reconfirmed).

**Contexts (R39).**
```
start context_scan_sensors {
    leave context_scan_sensors when (count__each == 0);
    ...
    restart context_scan_sensors;
} end context_scan_sensors
```
- The `context_` prefix is reserved. Every context name starts with it,
  and nothing else may.
- **Decided:** both braces and `start`/`end` (owner: "I like your
  start/end setup").

**Comments (R40).**
- `//` only, no block comments. This is the safer choice: block comments
  can be left unterminated and swallow code, or nest confusingly (MISRA
  C Rule 3.1 exists because of this). A line comment is always bounded by
  its newline.
- The newline that ends a comment is the only place newlines matter.
- `///` is proposed for Cookbook doc comments.

**Complexity limits (R41, proposed).** Lint defaults from the automotive
HIS metrics, configurable per project in the manifest, and errors (not
warnings) at the highest criticality levels:
- Cyclomatic complexity ≤ 10 per function.
- Nesting depth ≤ 4.
- ≤ 50 statements per function.
- ≤ 5 parameters.
- ISO 26262-6 also recommends low complexity and restricted size.

**Arrays (R42).** `{ all <value> }` accepts any value, not just 0.
```
variable samples__volt[3] := {
    0,
    1,
    2,
};
```
- `:=`, not `=` (R19). Explicit size **and** a complete initializer. The
  count must match. One item per line, and a trailing comma. Layout is
  enforced by the linter.
- Alternatives worth considering:
  - Large uniform arrays (a 1024-entry buffer of zeros) need a **fill
    form**, e.g. `{ all 0 }`. Listing 1024 zeros helps nobody.
  - Ada-style **indexed aggregates** (`[17] 35,`) make long lookup
    tables self-checking. Optional, later.
  - Multi-dimensional arrays use nested braces, one row per line:
    `matrix__metre[3][3]`.

## Parameter passing and in-place update (R37 detail)

Owner asked whether `x := f(x)` could simply update in place. **Not as
a general rule, because it would change results.** Example:
`grid := step(grid)`, where each new cell depends on its old neighbours.
Writing new cells straight into `grid` corrupts neighbours that haven't
been read yet. Instead, a fixed, documented rule with the same meaning
every time:
- **Arguments:** passed as read-only references, never copied. This is
  safe because parameters are read-only. The compiler rejects passing a
  variable to a procedure that also writes that variable as module
  state (anti-aliasing, as in SPARK). There are no pointers, so this is
  checkable statically.
- **Results:** written directly into the assignment target, unless the
  target is also one of the arguments. Then the result goes into a
  temporary and is copied once.
- So a call costs zero copies in, and zero or one copy out, decided
  statically. The compiler report lists every such copy.

## Under discussion (2026-11-17, latest round)

- **Parameters (revisiting R37).** Owner's latest direction: keep
  functions and procedures, but **all parameters are by value**, with no
  `out` or `in out`. A line then changes at most one variable, visibly:
  `x := f(x);`.
  - Functions return one value (possibly a record).
  - Procedures return nothing and exist for effects (I/O, module state).
  - Several outputs come back as a record.
  - Cost: large arrays and records are copied in and out. The likely
    remedy is a documented, deterministic rule that `grid := step(grid)`
    updates in place without changing meaning (Ada already leaves
    by-copy vs. by-reference to the compiler for composite types).
- **Entry point: decided (R45)**, manifest-named, no `main`.
- **Naming (decided, R48):** the **build file/manifest is the bakery**
  (where everything is produced). Type/unit registry files become
  **`.recipe`** (a recipe *is* a list of quantities with units). The docs
  tool, previously Recipe, is renamed **Cookbook**.
- **Context exits are not atomic (owner question).** A context can be
  left part-way, so earlier assignments in it stay done. This is the
  same as break/return in C, Ada, and Rust; all-or-nothing (transactional)
  contexts would need rollback copies, unusual in safety-critical code.
  Mitigations: the prover checks every exit point against the context's
  invariants or `ensures` (proposed: optional per-context contracts), and
  a lint limit on exits per context (MISRA C 15.4/15.5 are similar
  advisory rules). Concurrency atomicity is separate (protected objects).
- **Feature comparison** against reference languages (C, C++, Ada/SPARK,
  Rust, MATLAB), including adversarial reviews that try to break the
  design. Planned.
- **Nullability.** Owner: every type is either nullable or non-nullable.
  Outcome types with several statuses (each with its own payload) are
  also attractive. Sizing stays static: tag + largest payload, all
  ranges known. Proposal: non-nullable by default; nullable types
  declared in the recipe as distinct types, so the name shows it (e.g.
  `left_airspeed_reading__knot`).
- **The "if" question.** Owner noticed that `leave context_x when cond;`
  already acts as a one-armed if (a conditional jump with no else). That
  could inform a general answer.

## Conditional contexts: arms on the start line (R47 prototype)

Owner's objection to the previous form: a free-standing `if ... else if`
inside a context meant the branches were never *started* as a context.
They needed a wrapper context, adding a level of nesting. Revised:
**the condition arms are part of the context's `start`.**

```
start context_move if symbol__character == "(" {
    floor__count := floor__count + 1;
    leave context_move;
} else if symbol__character == ")" {
    floor__count := floor__count - 1;
    leave context_move;
} end context_move
```

- `start context_x { ... }`: always runs (no condition).
- `start context_x if a { ... }`: a one-armed if. With `restart`, a while
  loop.
- `start context_x if a { ... } else if b { ... } else { ... }`: a choice.
  With `restart`, a multi-armed loop: Dijkstra's guarded `do ... od`.
- On every entry, including `restart`, the arms are evaluated. At most
  one may be true (checked at run time in stage 0, proven later). If none
  is true: the `else` arm runs, or the context is skipped.
- Every arm ends in `leave`, `restart`, or `return`.

### Alternative under consideration: dispatch header (owner's idea, half-baked)

All the conditions listed together first, deciding which context to
enter. The candidate contexts follow, like a switch statement. This is
close to Simulink's **If / Switch Case Action Subsystems**, where one
block computes which action subsystem runs, so automotive engineers
will recognise it. Sketch:

```
choose context_move
    if SYMBOL__CHARACTER == "(" enter context_up;
    else if SYMBOL__CHARACTER == ")" enter context_down;
    else enter context_ignore;
from {
    start context_up {
        floor__count := floor__count + 1;
        leave context_up;
    } end context_up
    start context_down {
        floor__count := floor__count - 1;
        leave context_down;
    } end context_down
    start context_ignore {
        // other characters do not move
        leave context_ignore;
    } end context_ignore
} end context_move
```
- Pros: the whole decision is reviewable in one place, like a decision
  table, which is ideal for MC/DC analysis and requirements tracing.
  Every action is a fully named context. The mapping from condition to
  action is explicit.
- Cons: the condition is far from its action, the form is longer, and
  there are two levels of names. Rules are needed for which contexts may
  be targets (only those listed under `from`) and whether one context may
  serve several conditions.
- Open: keywords (`choose`/`enter`/`from` are placeholders).
- **Owner is torn** between this form and arms on the start line, and
  doesn't want two ways to do the same thing. Recommendation: keep
  **one** syntax (arms on the start line) and get the dispatch form's
  benefits from tooling instead:
  - Icing and Cookbook render any multi-arm context as a decision table
    (conditions in one column, actions in the other).
  - Taster's MC/DC reports present the same table.
  - A lint limit on arm length (e.g. 10 lines) pushes large actions into
    named functions or procedures, so the context reads as a dispatch:
    `} else if a { state := handle_a(state); leave ...; }`.
  - Decide using evidence: write several more AoC solutions with the
    current form before the external review.

## Unit test framework with test doubles (proposed)

Owner: a test framework with mocks, stubs, and fakes, kept distinct.
Standard definitions (Meszaros, *xUnit Test Patterns*, 2007; Fowler,
"Mocks Aren't Stubs"):

| Double | What it is | Verifies calls? |
|--------|-----------|-----------------|
| Dummy | Passed but never used | No |
| **Stub** | Returns canned answers; no logic | No |
| Spy | A stub that records calls for later assertions | Afterwards, by test code |
| **Fake** | A working but simplified implementation (in-memory store, simple sensor model) | No |
| **Mock** | Pre-programmed with expected calls; fails the test if they don't happen | Yes, automatically |

How it fits Lane:
- **Substitution at the `.liner` boundary.** A double is an alternative
  body for a module spec, selected by a test variant in the bakery
  (R34/R43). There's no runtime dependency injection and no pointers;
  it's resolved at compile time.
- **The kind is declared, and the compiler enforces it:**
  - `stub` bodies may only return constants or table lookups on the
    arguments (no logic, no state).
  - `fake` bodies are ordinary Lane.
  - `mock` bodies declare expected calls (order, arguments, count),
    checked automatically when the test ends.
  - `spy` records calls.
- **Doubles can never reach a production build:** the bakery rejects any
  non-test variant that links one.
- Pure functions rarely need doubles (call them directly). Doubles mostly
  replace **procedures**: hardware, I/O, and other modules' effects.
- Coverage (Taster) excludes double bodies. Test records link to
  requirements (DO-178C). Tests can run on the host interpreter or on
  target.
- Sketch:
  ```
  test braking_reduces_speed
  requires_requirement "SRS-BRK-012"
  uses mock hardware.brake_valve {
      expect set_pressure(2000) once;
  }
  uses stub hardware.wheel_sensor {
      read_speed() gives 30;
  }
  {
      ...
      return;
  }
  ```

## Bit operation syntax: words vs. symbols (owner unsure)

Symbols risk confusion. `^` is power in MATLAB but XOR in C. `&`/`|` sit
next to `and`/`or`. `~` means not-equal in MATLAB (`~=`). Options:
- **A. Words** (current): `bit_and`, `shift_left`, ... Clear but long.
- **B. Reuse the logical keywords on bits types, as Ada does:**
  `and`, `or`, `xor`, `not` act per bit when the operands are a `bits`
  type. They still mean conjunction etc., applied per bit, so R27's "one
  meaning" holds. Shifts use `<<` and `>>`, which mean the same in C,
  C++, Java, Python, and Rust and don't exist in MATLAB.
  `rotate_left`/`rotate_right` are functions.
- **C. C symbols** (`& | ^ ~ << >>`), made safe by type rules: they apply
  only to `bits` types, which have no arithmetic, so `a ^ 2` meant as
  power can't silently compile. **Literals for `bits` types must be
  binary or hex** (`0b0010`, `0x2`), which also catches MATLAB habits.
- Leaning: **B**, as it has the fewest new symbols and no false friends.

## Multicore (owner: "a big up and coming thing")

Certifying safety-critical multicore systems is current industry work:
- Aerospace: CAST-32A, now EASA AMC 20-193 and FAA AC 20-193. These
  cover interference through shared caches, memory controllers, and
  interconnects.
- Automotive: multicore ECUs (e.g. AURIX, 3-6 cores) with AUTOSAR LET.

Lane's angle:
- No shared mutable memory in user code. Each task's data is statically
  placed per core.
- Cross-core communication only through LET/dataflow channels, which are
  deterministic.
- Compiler-generated interference budgets and analysis inputs.

The timing architecture is still to be decided by the owner (see the
concurrency research section).

## Records (proposed)

```
// in a .recipe file
record wheel {
    speed__metre_per_second;
    slip__ratio;
    brake_pressure__pascal;
}

// in code
variable front_left_wheel := wheel {
    speed__metre_per_second := 0,
    slip__ratio := 0,
    brake_pressure__pascal := 0,
};
front_left_wheel.speed__metre_per_second := 12;
front_left_wheel := apply_brake(front_left_wheel, 2000);
```
- Records are types, so they're declared in `.recipe` files. Fields carry
  type and unit in their names, like variables.
- A variable's type word is the record name: `front_left_wheel` is a
  `wheel`. This works cleanly only if **type names are single words**
  (outstanding item 6), which is a reason to adopt that rule.
- Record literals list every field (no defaults, R: every value
  initialized), one per line, with a trailing comma, using `:=` (the same
  rules as arrays).
- Field access uses `.`. Records nest, and arrays of records are allowed.
- "Methods" are ordinary functions taking the record by value (R37):
  `wheel := apply_brake(wheel, pressure)`. No inheritance, no dynamic
  dispatch (DO-332 analysis earlier).
- Encapsulation: fields omitted from the module's `.liner` spec are
  private to its body.
- Size is static: the sum of field sizes, reordered to remove padding
  (R24).

## Flags, choices (enums), and outcomes: one integration path (proposed)

Owner wants booleans and enums with a homogeneous design. Proposal: a
single family, each level a generalization of the previous one.

1. **Choice (enum):** a finite, ordered set of named values.
   ```
   choice engine_state {
       stopped,
       starting,
       running,
   }
   ```
   Stored as 0..n−1, with width chosen by R22. No arithmetic: R4 means
   only declared operations exist, so `stopped + 1` is an error. `==` and
   `!=` are allowed; ordering is allowed only if declared `ordered`.
   Conversion to and from position numbers is explicit. Choices can
   **index arrays** (`pressure__pascal[wheel_position]`), so indices can
   never be out of range.
2. **Flag (boolean):** the standard choice `choice flag { false, true, }`,
   with keywords `true`/`false`. Comparisons produce flags; `and`, `or`,
   `not` operate on flags. Owner suggested range 0-1 step 1. Making it a
   choice instead of a number gives the same storage without allowing
   `true + true`. Variables: `door_open__flag`. **Implemented in stage 0**
   as `true`/`false` values.
3. **Outcome:** a choice whose values may carry data:
   ```
   outcome airspeed_reading {
       valid gives airspeed__knot,
       stale gives age__millisecond,
       failed,
   }
   ```
   Size = tag + largest payload. All are statically known, so this fits
   R5.
4. **Nullable:** the two-valued outcome (`present gives T`, `absent`).
   Non-nullable is the default (owner: every type is nullable or not).
   Using a nullable or outcome value requires a context with an arm per
   value, and payloads are only readable inside their arm.

## Bit operations (proposed)

Bit operations need an exact bit layout, which ordinary numbers don't
have: R22 lets the compiler choose width and signedness. So:
- They work only on types carrying the **`bits` flag** (owner prefers a
  flag over a special type): `type status_register is range 0 to 65535 { bits 16; }`.
  This means unsigned, an explicit width, and an exact layout.
- Operations are English words (R27): `bit_and`, `bit_or`, `bit_xor`,
  `bit_not`, `shift_left`, `shift_right`, `rotate_left`, `rotate_right`.
- **No arithmetic on bits types** (it mixes two meanings). Conversion to
  numbers is explicit.
- **Shifts:** bits shifted out are discarded *by definition* (it's a
  bit-vector operation, not arithmetic, so it is not overflow). The shift
  amount must be proven less than the width. C makes `x << 32` on a
  32-bit value undefined behaviour; Lane rejects it. Multiplying by
  powers of two on numbers uses `*`, with overflow proven absent.
- Hardware registers (`.liner` interface types with an explicit layout,
  R22) use the same flag.
- Needed for AoC 2015 day 7 (16-bit AND/OR/NOT/shifts).

## Time from the type system (proposed)

Yes, almost all of it can be built in recipe files:
- Units: second, millisecond, microsecond, nanosecond, minute, hour,
  hertz (= 1/second).
- **Instant vs. duration** (affine quantities, like absolute vs. delta
  temperature): instant − instant = duration; instant + duration =
  instant; instant + instant is an error.
- **Time scales as distinct kinds:** monotonic, UTC, TAI, GPS time.
  Conversions are declared, including leap seconds, so GPS and UTC can
  never be mixed (a classic aerospace bug).
- **Wrapping hardware counters** (e.g. a 32-bit tick timer) are `bits`
  types, with a defined wrap-aware difference.
- Built in: only reading the clock (a hardware/OS boundary). Timing
  budgets (`within 200 microsecond`) use the same units. Calendars and
  time zones are a library.

## Concurrency and parallelism: research directions (proposed)

Ideas old languages can't adopt without breaking compatibility, which
Lane's rules (static memory, pure functions, by-value parameters, no
pointers) make natural:
- **Synchronous languages** (Esterel, Lustre; SCADE, used for Airbus
  flight controls): logical time ticks. Concurrent components react
  "instantaneously" per tick, and are compiled to deterministic
  sequential code. No races by construction.
- **Logical Execution Time (LET)** (Giotto: Henzinger, Horowitz, Kirsch,
  ~2001-2003; now in AUTOSAR for multicore): inputs are read at period
  start and outputs written at period end, so I/O timing is
  deterministic regardless of actual execution time.
- **Lingua Franca / reactors** (Lohstroh, Lee et al., UC Berkeley,
  ~2019-): deterministic concurrency with explicit logical time and
  deadlines.
- **Synchronous dataflow** (Lee & Messerschmitt, 1987) and Kahn process
  networks (1974): static schedules with **bounded, statically sized
  buffers**. A perfect fit for R5 and for signal processing.
- **Structured concurrency** (Sústrik 2016; N. J. Smith, "Go statement
  considered harmful", 2018; now in Swift, Kotlin, Java): parallel work
  is scoped and must finish before the scope exits. It maps directly onto
  contexts: a context's parallel arms all join before `leave`.
- **Deterministic parallelism with effect tracking** (Deterministic
  Parallel Java, Bocchino et al. 2009): Lane functions are pure, so
  array operations and independent function calls can run in parallel
  with guaranteed identical results.
- **Mixed-criticality scheduling** (Vestal, 2007) and **multicore
  interference** analysis (CAST-32A / AMC 20-193 for aerospace
  multicore certification): partitioning and timing budgets as
  first-class, checked declarations.
- **Precision-timed (PRET) execution** (Edwards & Lee, 2007): timing as
  part of the semantics. Related to Lane's timing contracts.

Candidate direction: tasks with **logical execution time** (deterministic
I/O), **structured parallel contexts** for data parallelism, and
**synchronous dataflow** for streams. All are statically scheduled and
statically sized. No threads, locks, or shared mutable memory in user
code.

## Contracts and proofs: scaffolding (proposed; owner new to formal methods)

Layered, so most code needs nothing extra:
- **Level 0, automatic (write nothing):** absence of runtime errors
  (overflow, division by zero, out-of-range values, bad indices), proven
  from declared ranges.
- **Level 1, `requires` / `ensures`:**
  - `requires`: what the caller must guarantee.
  - `ensures`: what the function promises, naming its result.
  ```
  function half__count half(value__count)
  requires modulo(value__count, 2) == 0;
  ensures (half__count * 2) == value__count;
  {
      return value__count / 2;
  }
  ```
  The prover checks every call site against `requires`, and the body
  against `ensures`.
- **Level 2, contexts:** `variant` (a value that shrinks on every
  `restart`, proving termination) and invariants (true at every
  `restart`/`leave`).
- **Level 3, ghost code:** variables and functions that exist only for
  proofs and are erased from the binary.
- **Path:** stage 0 checks `requires`/`ensures` **at run time now**
  (implemented, L1013/L1014), as Ada 2012 and Eiffel do. Later the same
  contracts are proven statically: verification conditions are generated
  and sent to SMT solvers (Z3, CVC5). Code written today needs no
  changes.

## Project presentation: GitHub and website (proposed)

- **CI (added):** GitHub Actions builds and tests stage 0 on Linux,
  Windows, and macOS, checks formatting, runs clippy (advisory), and
  checks that the diagnostics example reports errors.
- **Templates (added):** bug report, design proposal, PR checklist.
- **Still to do (needs owner decisions):**
  - License: **Apache-2.0, decided (R50)**. `LICENSE` added.
  - Create the GitHub repository and push.
  - Add README badges, CONTRIBUTING, CODE_OF_CONDUCT, SECURITY.md, and
    CHANGELOG.
  - Release workflow with binaries per OS (GitHub Releases), branch
    protection, and required checks.
- **Versioning:** semantic versioning for the toolchain, plus **language
  editions** (e.g. "Lane 2027"), as in Rust. Certified code pins an
  edition for decades; new editions never change old code's meaning.
- **Website:** GitHub Pages first. Docs built with a static site
  generator (mdBook fits a Rust-based toolchain; Astro Starlight looks
  more polished), later generated by Cookbook. Downloads link to GitHub
  Releases. A browser playground once the Wasm target exists. A domain
  name is to be chosen.

## Decisions and directions from the review discussion (2026-11-18)

See `review-2026-11-18.md` for the review itself.

- **Array and record results:** `grid := step(grid);` is implemented by
  passing the *destination's address* to the function (the result slot,
  like C's "struct return" and C++ return-value optimisation). The
  function writes straight into it, with no copy. The size needs no
  runtime parameter, because array sizes are static and part of the
  type. Only when the destination is also an argument does the compiler
  use a temporary and one copy (R37 detail).
- **Array length (proposed):** `samples__volt.length` is a compile-time
  property (no parentheses: it's fixed, not computed). For more
  dimensions, `grid.length` is the row count and `grid[0].length` the
  column count. Padded text separately offers the used length (position
  of the last non-space).
- **`else if` semantics: under discussion.** Today arms are exclusive
  (L1004 if two are true). Reviewers want C's first-match order. To be
  explained to the owner.
- **Counts with units (proposed):** declare in the standard recipe that
  a count scales any quantity (`count * length -> length`, generically
  for every kind), while `count + length` stays an error.
- **Floating point (owner exploring, not decided):** if allowed, it must
  be obvious. An `f` suffix marks float literals (`0.5f`). The compiler
  warns when floating point isn't needed, i.e. when declared ranges and
  accuracy fit fixed point. Built-ins (proposed):
  - `nearest_fraction(x, tolerance)`: the simplest fraction within the
    tolerance (continued fractions / Stern-Brocot, like Python's
    `Fraction.limit_denominator`). The iteration count is bounded by the
    bit width, so WCET is bounded.
  - `simplify_fraction(fraction, tolerance)`: a smaller denominator
    within the tolerance.
- **Globals (owner: wants to eliminate C-style globals):** proposed
  direction:
  - No program-wide globals.
  - State lives in records passed and returned explicitly
    (`state := step(state, input)`, cheap with result slots).
  - Where state must persist (drivers, hardware), it is **module-private
    state**: visible only inside its module's body and reachable only
    through the module's `.liner` interface, with contracts naming which
    state each procedure reads and writes.
  - In the concurrency model, each task owns its data, and tasks
    communicate only through channels.
- **C calling Lane (proposed):** emit C-ABI entry points for exported
  procedures, generate a C header from each `.liner`, use explicit
  layouts for boundary types, add an init entry point for static data,
  and validate incoming values at the boundary. Later, generate AUTOSAR
  ARXML. None of this makes the Lane compiler depend on C (R15, R52).
- **Diagnostics (implemented):** targeted errors for keywords from other
  languages (L0212), compound assignment (L0110), misused `++` (L0111),
  and a missing `;` reported at the end of the right line (L0213).
  Follow-on errors inside a function with a syntax error are suppressed.
- **Performance:** a release build is about 5x faster than debug (day 5:
  1.23 s → 0.24 s). Next is resolving variables to numbered slots
  instead of name lookups.

## Stage 0 status (2026-11-17)

`language/stage0` (Rust, zero dependencies):
- **Front end:** lexer, parser, checker.
- **Tree-walking interpreter:** `lane run file.lane` runs
  `procedure main(void)`.
- **Run-time stand-ins for future proofs:** array bounds, division by
  zero, inexact `/`, overflow (128-bit), overlapping guards, and string
  length mismatch. Each is a coded error.
- **Built-ins:** `print`, `read_file`, `character_code`, `floor_divide`,
  `modulo`, `minimum`, `maximum`, `absolute_value`.
- **Value model:** integers, characters (a 1-character literal such as
  `"("` is a character), conditions, and nested arrays. Text is a
  space-padded character array.
- Not yet: recipe, types/units, decimals/fixed-point, records, outcome
  types, `compare`, imports, the prover.
- **Usability finding:** a plain "if" needed a context, an `otherwise`,
  and a `leave` in every branch (about 7 lines). With the context entry
  condition (R46) it takes 4 lines. See
  `projects/advent-of-code/2015/day01.lane`.
- Parameters are by value only. `read_file(path)` and `file_length(path)`
  are functions. Assigning shorter text to a longer character array pads
  with spaces.

## Outstanding items (consolidated 2026-11-17)

**A. Core syntax still undecided (blocks the parser)**
1. Function and procedure declarations: parameter modes, return values,
   and contract syntax (`requires`/`ensures`, timing budget).
2. **Error handling without exceptions:** how a function reports
   failure. Probably exhaustive outcomes, like `compare`. Not yet
   discussed.
3. Comment syntax: `//` vs. `--`.
4. Keywords: the context construct, restart/leave, `compare` outcome
   labels (words vs. symbols), array operations, `constant`/`variable`,
   and recipe words (`measures`, `equals`, `render`, `gives`).
5. Record, choice (enumeration), and array declaration syntax; slice
   syntax.

**B. Naming and recipe details**
6. Must recipe type names be single words?
7. Dimensionless numbers (counts, ratios, percent).
8. Singular vs. plural unit names (deferred).
9. Do intermediate units (m² inside `(d*d)/t`) need declared operations?
10. Explicit rendering for every prefixed unit, or prefix + unit
    concatenation?
11. Conflicts between libraries' bakeries.

**C. Structure**
12. `.liner` spec/body split vs. `public` keyword (or a combination).
13. Exact import syntax and strictness rules (R26).
14. Integer width: smallest vs. the target's natural word size.
15. Tasking model details (Ravenscar-like) and I/O model.

**D. Project and process**
16. Write a **formal grammar** and a compact language reference (it must
    fit in an AI context window).
17. Start Stage 0 in Rust: lexer → parser → checker, with JSON
    diagnostics and error codes from day one.
18. Obtain the standards documents: DO-178C, DO-330, DO-332, DO-333, ISO
    26262 parts 6 and 8.
19. Rename the folder `pylon-lang` → `lane-lang` and move Claude's
    memory to match.
20. Choose a license before open-sourcing.

Resolved from the original list: the name syntax (R29, `__` unit
separator), the bootstrap language (Rust), and the target (native only,
R15).
