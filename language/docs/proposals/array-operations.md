# Proposal: array operations

Status: **decided and built.** The owner decided LN-590 to LN-599 as
recommended here on 2026-11-26 (LN-599 as `x.each(f, extra...)`), and
stage 0 builds them on every engine and natively: design notes 10.7
says what is built, and the findings LN-680 to LN-691 what differs from
this text or is still to do. It answers the owner's decision of 2026-11-26 on
LN-068: support array operations to remove loops, with a lint that
suggests the array form when a loop does pure element-by-element work.
Loops stay for conditions, early exits, and dependence between
elements. The decisions it asks for are at the end. Each has an entry in
the [findings register](../findings.md) (LN-590 to LN-599).

It also touches these findings: LN-010 (ranges `a .. b`), LN-012
(`-- decreases`), LN-034 (a maximum length on array parameters), LN-206
(proof lines start with `-- `), LN-250 and LN-254 (views on every array),
LN-311 (loop names), LN-317 (a literal carries its unit), LN-482 (keyed
fills), and LN-483 (one return point).

Rules used throughout: R5 (static memory), R13 (one statement per line),
R14 (no precedence; parentheses everywhere), R22 and R98 (ranges), R37
(functions are pure), R56 (named dimensions), R84 (views), R93 (reserved
words), R96 and R101 (units and readings), R99 (anchored positions),
R100 (no dead code), R108 (literals), and R115 (`--proven`).

How to read it. Section 1 shows how six other languages do this.
Section 2 is the proposed design: operators, shapes, broadcasting. Section
3 is reductions. Section 4 is masks. Section 5 is units and readings.
Section 6 is views and renaming dimensions. Section 7 is cost and
timing. Section 8 defines the lint. Section 9 is coverage and proofs.
Section 10 is a real before and after. Section 11 is what the proposal
adds to the language. The decisions come last.

**The examples.** They follow today's rules and the owner's recent
decisions that are not built yet:
- ranges written `a .. b` (LN-010): `range 0 .. 120`. Views keep the
  `start for length` form of R84 here; if LN-010 changes the spelling
  of a view, only that spelling changes;
- proof lines that start with `-- ` (LN-206);
- a literal in an expression carries its name, `1__count_i`; only `0`
  is bare (LN-317);
- fills written `{ all := 0 }` (LN-482);
- constants UPPER, variables lower case (LN-003);
- one return point, after guards (LN-483);
- looping contexts keep today's `context_` names in the examples. If
  LN-311's `loop_` names are built, they are renamed and nothing else
  changes.

---

## 1. How other languages do it

The question for each: what does it do with shape mismatches, hidden
temporaries, and units?

| Language | Form | Shape rule | Hidden storage | Note for Lane |
|---|---|---|---|---|
| MATLAB | `A + B`, `A .* B`, `sum(A)` | Same size, or broadcast of size-1 dimensions (since 2016) | Yes, temporaries | Two operators (`*` and `.*`) for two meanings; easy to get wrong |
| NumPy | `a + b`, `a.sum(axis=0)` | Same shape, or broadcast from the right by position | Yes, one per sub-expression | Broadcast by position is the best-known source of silent shape bugs |
| Fortran 90 | `A = B + C`, `sum(A)`, `where (A > 0) A = ...` | Must conform: same shape, or a scalar | Compiler may make temporaries | Closest to Lane: whole-array statements, scalar only, a `where` for masks |
| APL, J | `A + B`, `+/ A` | Same shape, or scalar; others error (APL) | Interpreter | Terse; shows that a small set of reductions covers most use. The notation is the opposite of Lane's goal of reading easily |
| Ada | `A := B;` and `A(2 .. 5) := B(1 .. 4);` | Same length, checked | None | Whole-array assignment and slices only, no arithmetic. `and`, `or`, `not` work on boolean arrays. Lane already has this much (views) |
| Julia | `A .+ B`, `f.(A)`, `sum(A)` | Same shape, or broadcast | Fused, but may allocate | The dot marks the loop at the call site; fusion without temporaries is a language rule |

What Lane takes:
- **From Fortran:** whole-array statements, with conformable shapes and a
  scalar, and nothing else.
- **From Ada:** a shape is checked, and a slice is a view (R84).
- **From Julia:** an expression is fused into one pass. No temporary
  is made.
- **From APL and J:** a short, closed list of reductions.
- **Not from NumPy or MATLAB:** broadcasting by position, and one
  operator with two meanings.

Lane differs from all six on two points. Every value has a unit, so an
operation on arrays has the unit rules of the same operation on
scalars. And the compiler must prove every element fits its range.

---

## 2. Operators on whole arrays

### 2.1 The form

The operators Lane already has work on arrays and views, one element at a
time: `+`, `-`, `*`, `and`, `or`, `xor`, `not`, and the comparisons.
There is no second set of operators and no dot form.

```
grid__count_i := grid__count_i + 1__count_i;
mask__flag := (left__flag and right__flag);
hot__flag := temperature__celsius_r > LIMIT__CELSIUS_R;
```

An operator applied to an array is an array expression. Its result is
an array of the same shape. R14 applies unchanged: `a + b * c` is an
error, `a + (b * c)` is not.

Division and `mod` follow the scalar rules (R104), element by
element. A division by an element that can be zero is the same
proof obligation as on a scalar, and the prover reports it at the
operation.

### 2.2 Same shape

Two arrays have the same shape when they have the same dimension names
(R56), in the same order, with the same length in each. Today a whole
array assigned or returned must already name the same dimensions in the
same order. This extends that rule to operands.

- Lengths known at compile time are compared at compile time.
- Lengths that are not (array parameters, views with computed lengths)
  give a run-time check, which the prover removes when it can show the
  lengths are equal. In a `--proven` build an unproven length check is
  refused, as any other check (R115).
- Capacity is not shape. A text of capacity 40 holding 12 characters has
  length 12. The operation runs over the length.
- A shape error names both shapes in the message. The usual cause is a
  view that is one element off, so the message also says by how much.

### 2.3 Broadcasting

Options are in LN-591. Recommended: **a scalar may stand beside an
array. Nothing else broadcasts.**

- `grid__count_i + 1__count_i` is allowed: the scalar stands for an
  array of the right shape, all the same. The literal carries its unit
  (LN-317), and the unit rules are those of the scalar operation.
- A row cannot be added to a grid. To add a row to every row of a grid,
  write the loop, or write one operation per row with views. This is
  the explicit form, and it keeps the shape rule to one sentence.
- An assignment target may also be a view. `row[y: first + 2] := 0` and
  the keyed fill `{ all := 0 }` already show that the fill form is a
  scalar spread over a shape. `grid[view] := true` is the same idea
  for a view, and needs nothing new.

Why not NumPy's rule? It matches dimensions by their position from the
right. Lane names its dimensions (R56), so a named rule (match by name)
would be possible, but it gives an array operation a shape that no reader
can see in the operands. Lane's rule is that nothing is hidden.

### 2.4 Where an array expression may appear

An array expression is never stored by itself. It is evaluated one
element at a time, at the place that uses it. It may appear:

1. on the right of `:=` to a whole array or to a view (a view of a
   variable is already a place of `:=`, R84);
2. as the operand of another array operator;
3. as the argument of a reduction (section 3).

It may not be an argument to a function or procedure, and may not be
returned directly. Assign it to a variable first. The reason is the
absence of temporaries (section 7): an argument would have to be built
before the call.

### 2.5 The target may be a source

`grid := grid + 1__count_i;` reads and writes the same element in the
same step. That is safe, element by element.

If the target and a source are views of the same array, they must be the
same view, or provably disjoint. Otherwise the result would depend on
the order of evaluation, which a reader cannot see. The compiler refuses
it (LN-595):

```
// refused: the target and the source overlap, one element apart
cells__count_i[x: first + 1 .. first + 9] := cells__count_i[x: first .. first + 8] + 1__count_i;
```

The loop form that does the same is a dependence between elements, and a
loop stays the way to write it.

### 2.6 An out-of-range element

An operation stops, as a scalar one does, when an element's result does
not fit the target's range (L1001 today). When several elements would
fail, the one reported is the first in order: for a nest of dimensions,
the declaration order, with the first dimension the slowest. Every engine
reports the same element, so the VM remains an oracle.

---

## 3. Reductions

A reduction turns an array into one value. They are written as built-in
helpers on the array, as `.find()` and `.parse_integer()` are on text:

| Form | Result | Unit |
|---|---|---|
| `a.sum()` | the total, as a whole number | the element's unit; a reading is refused (section 5) |
| `a.minimum()` | the smallest element | the element's unit, readings allowed |
| `a.maximum()` | the largest element | the element's unit, readings allowed |
| `a.count_of(v)` | how many elements equal `v` | `count` |
| `a.all_of(v)` | a flag: every element equals `v` | `flag` |
| `a.any_of(v)` | a flag: some element equals `v` | `flag` |

For a flag array, `lit__flag.count_of(true)` is "how many lights are
on". `all_of(false)` is "none". There is one way to write each, and no
`count_true`. The names `all` and `any` are not used: `all` is already a
keyword (views and fills), and R93 reserves a keyword everywhere.

The argument of a reduction may be an array expression, so a mask and
its count are one pass with no stored mask:

```
constant HOT__COUNT_I := (temperature__celsius_r > LIMIT__CELSIUS_R).count_of(true);
```

The helper names are reserved in the way `find` and `starts_with` are
(a name that is a helper may not be a procedure name). They are not new
keywords.

### 3.1 Order

A reduction runs first element to last, in dimension order. For whole
numbers, order does not change the result, but it changes which overflow
is reported. For decimal numbers (floating point, discouraged), order
changes the result. The fixed order is part of the language, so every
engine gives the same bits.

### 3.2 How a range proves a sum fits

The result's range is calculated, as R98 does for any value:

- `a.sum()`: the element's range times the number of elements. The
  number is the shape's length. If the length is only bounded (a
  parameter `a[]`), the bound is the declared maximum length (LN-034).
  With no bound, the range cannot be calculated and the compiler asks for
  a declared maximum length, as it asks for a range on a running total
  today.
- `a.minimum()`, `a.maximum()`: inside the element's range.
- `a.count_of(v)`: `0 .. length`.

For day 6's grid of 1000 by 1000 lights, each brightness in
`0 .. 4000`, the total is in `0 .. 4_000_000_000` and the count of lit
lights in `0 .. 1_000_000`. Both are calculated from the declarations
and need no loop invariant. In the loop form the same bound needs an
invariant that says "after `n` steps the total is at most `4000 * n`",
and R98 refuses a `range ?` running total with no bound.

### 3.3 Empty arrays

A view can have length 0. `sum` is 0 and `count_of` is 0, and `all_of` is
true. `minimum` and `maximum` have no answer. Options are in LN-593.
Recommended: the result is nullable (`minimum_i_n`) unless the length is
proven above 0, and the proven case gives a plain value. This is the
shape `find` already has.

### 3.4 What is not here

No mean, product, dot product, or running total. A mean is a sum
divided by a count, and the division is explicit (R14 and the rounding
rules of R104 apply). A product overflows quickly and has a unit that
changes with the length. Running totals are a dependence between
elements, so they are loops.

---

## 4. Masks and conditional updates

Fortran's `where`, MATLAB's logical indexing and NumPy's `np.where` all
write "update the elements for which this holds". Lane has three
choices (LN-594):

- **(a)** No new form. A comparison gives a flag array (section 2), and
  a flag array can be counted or tested (section 3). An update that
  depends on a condition stays a loop.
- **(b)** A masked assignment: `target := expression where mask;` The
  elements where the mask is false keep their value. `where` is a new
  keyword.
- **(c)** A selection function of three arrays.

Recommended: **(a) for now**, and decide on (b) after counting how many
conditional element loops the Advent of Code programs hold. Reasons:

- A conditional update has a decision in it. The coverage rules count
  decisions (section 9). A hidden decision in `where` needs its own
  coverage rule. A loop with an `if` already has one.
- Lane's rule is one way to do each thing. A `where` and a loop with an
  `if` would both write the same update.
- The saving is small: a loop with an `if` is three lines more than the
  `where`.

What this costs. Day 6's "turn off" lowers brightness by one where it is
above 0. That is a masked update, so it stays a loop, and the lint does
not flag it (section 8). Counting the masked loops across the 2015 to
2025 programs would tell whether a later `where` pays. If (b) is chosen,
the line would be:

```
brightness__count_i[view] := brightness__count_i[view] - 1__count_i where brightness__count_i[view] > 0;
```

and the lint's definition grows by one clause (section 8.3).

---

## 5. Units and readings

An array operation has the unit rules of the same operation on one
element. Nothing about arrays relaxes them.

- **Operands.** Each pair of elements must be a legal pair: the same
  unit for `+` and `-`, a declared product for `*` (R96), and so on. The
  unit of the result array's elements is the unit of that scalar
  expression. The result's name must say it, as for any variable.
- **Scalar beside an array.** The scalar needs the same unit as the
  elements for `+` and `-`. A bare `1` is an error (LN-317); `0` is the
  only bare number. `speed__metres_per_second_r * 2__count_i` is a
  scaling, as it is for scalars.
- **Readings (R101).** Reading minus reading gives a difference.
  Reading plus a difference gives a reading. Adding two readings, or
  scaling one, is an error. So `now__celsius_r - before__celsius_r` is
  an array of differences, and `now + before` is refused. Likewise
  `.sum()` of an array of readings is refused, since it adds readings.
  `.minimum()` and `.maximum()` of readings are allowed, and give a
  reading. The sum of an array of differences is a difference.
- **Decimal numbers and accuracy.** The accuracy of an element result is
  that of the scalar operation. The accuracy of `.sum()` over n elements
  is n times the element's, added in the fixed order (3.1).
- **Conversion.** A recipe conversion applies per element, and is
  reported as it is for scalars. An array is converted by assigning it to
  an array of the other unit, if a conversion is declared.
- **Counts.** `count_of` gives a `count`. `index` positions (LN-011) are
  not produced by any reduction. There is no `find_index` here.

---

## 6. Views and named dimensions

A view is already an array expression. It is read where it is written
(R84) and has a shape (one length per kept dimension). It is therefore
an operand with no new rule, and a place of `:=` when it views a
variable.

```
// the block of lights switched on, as a view
lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := true;
```

Two views are the same shape when their kept dimensions match by name,
order and length (section 2.2). A column and a row are not: one has `y`
and the other has `x`.

### 6.1 Renaming a dimension: `x is row`

Two arrays often have the same structure but different dimension names:
a `[row:, col:]` array from one package and a `[x:, y:]` array from
another. Rather than a loop, a view may rename the dimensions it keeps:

```
// other__count_i has dimensions row and col. Here they are called x and y.
total__count_i := grid__count_i + other__count_i[row is x, col is y];
```

`row is x` reads "`row` is (here) `x`". The array's own name comes
first, as in a call's mapping (LN-475), so `is` in a bracket has one
reading (LN-681). Rules:

- Every kept dimension is renamed or kept: `[row is x, col is y]` and
  `[row: first, col is y]` are both legal; they follow the view rules of
  R84 and R56. A renamed dimension is kept whole; a dimension a range
  keeps can't be renamed yet (LN-682).
- The order of dimensions never changes. A view that would put `y`
  before `x` is an error. There is no transpose in this proposal.
- Renaming moves no data. It changes the name in the view's shape.
- `is` already follows a name in `is null` and `is reading of`. No new
  keyword.

Options are in LN-596. Recommended: rename only, with no reordering. A
transpose is a view with swapped steps, so it is free to implement, but
it changes the order in which a reduction visits the elements, and it
is better judged after the rest has been used.

---

## 7. Cost and timing

- **No heap, no temporaries (R5).** An array expression is evaluated
  one element at a time into the target or the reduction. No array is
  built for a sub-expression. `(a + b) * c` is one pass.
- **The count is static.** A pass runs over the shape: a constant, or a
  length with a declared maximum. The timing proofs (concurrency
  proposal, R115) bound an array operation exactly as they bound
  the loop it replaces: iterations times the cost of one element.
- **Vector instructions are allowed only when the result is the same.**
  For whole numbers, a vector form must still report the same element
  when a check fails (2.6). For decimal numbers, a vector form may not
  change the order of a sum (3.1). The listing says which form was used.
- **The listing.** `lane build --listing` lists each array operation as
  one line: its source line, its shape, and its element count. The
  checks kept are listed per operation, as now.
- **No aliasing surprises.** Section 2.5 removes the one case where
  order could matter.
- **An array operation is not a call.** It has no stack, and cannot
  recurse.

---

## 8. The lint

### 8.1 What it is

A suggestion from `lane check`. It names the line of a loop that has an
array form, and writes the form. It never changes the code. It is on by
default. Its level is LN-597.

Two lints share the machinery.

### 8.2 The element-wise lint

It flags a looping context (or a nest of them) if **all** of these hold:

1. **A counted loop.** Each loop is a for-each over an array or view, or
   a counter loop: a counter that starts at an expression, is tested
   against a bound by `<` or `<=`, and is increased by `1__count_i` as
   the last statement before the closing `restart`; or the context's own
   `.restarts()` tested against a bound. A nest has one such loop for each
   dimension that is written.
2. **Only assignments.** The body, apart from the nested counted loops
   of the nest, holds only `:=` statements. No `if`, `on`, `leave`,
   `return`, other `restart`, call of a procedure, or `write_output`.
3. **Targets at the counter.** Each target is an element of an array,
   with each index `first + c` or `first + c + K` for a counter `c` of
   the nest and a value `K` that is the same for every use of that
   counter in that target, and each counter used once. The target thus
   describes a view.
4. **Sources at the counter.** Each array element read has the same
   form. Offsets between a source and a target of different arrays may
   differ, as they only give different views.
5. **No dependence.** If an array is both written and read in the body,
   every read of it is at the same element as the write (all offsets
   equal). Otherwise the loop is a dependence between elements, and is not
   flagged.
6. **Nothing else changes.** No variable outside the arrays is assigned
   in the body, and every other value read is a constant, or a variable
   not assigned in the loop.
7. **Only array operators.** The right sides use only operators of
   section 2.1, with units legal as in section 5. A call to a function
   is not an array operator (LN-599), so a body with one is not flagged.
8. **The counter is only an index.** A counter used as a value
   (`a[i] := i * 2__count_i`) means the loop is not flagged.

### 8.3 The reduction lint

It flags a counted loop (condition 1 above, nested for each dimension
read) whose body is exactly one of these, and the array reads follow
conditions 3 and 4:

| Body | Suggested form |
|---|---|
| `acc := acc + E;` | `acc := acc + (E).sum();` or `.sum()` when `acc` starts at 0 |
| one `if E < acc` or `E > acc` with the body `acc := E;` | `.minimum()` or `.maximum()`, combined with the starting `acc` |
| one `if E == V` with the body `n := n + 1__count_i;` | `.count_of(V)` |
| `all := all and E;` or `any := any or E;` | `.all_of(true)` or `.any_of(true)` over `E` |

The accumulator starts at a value known before the loop and is not read
in the loop except by this one statement. `E` is an array expression. A
reduction with `leave` in the loop (a search that stops at the first
match) is not flagged: its early exit is the point, and an array form
would read every element.

If option (b) of LN-594 is chosen, one more case is added: a body that
is one `if C` around assignments under condition 3 and 4 is flagged with
the `where` form.

### 8.4 What it never flags

- A loop with an early exit (`leave`, `return`, or `restart` of another
  context): the exit is the logic.
- A loop whose iteration depends on an earlier one: running totals,
  `a[i] := a[i - 1] + x`, filters, a state machine.
- A loop with a condition on elements, until (b) of LN-594.
- A loop that calls a procedure or writes output.
- A loop that calls a function on each element, until LN-599 changes.
- A loop that uses its counter as data.
- A loop over a collection (a set or a map) or over text characters
  with a character test: these are not arrays of numbers or flags.

### 8.5 Output

One line per flagged loop, with the line number, the rule (`E1` or
`E2`), and the replacement text for the statement. The replacement is
built from the loop's own names. The replacement is exact: it keeps the
shape, and it gives the same results for every input.

Because the lint's conditions are those under which the array form has
the same result as the loop, a flagged loop is never a false positive.
A loop that must stay as written, because a reader wants the order
visible, is not an exception: Lane's rule is one way to do each thing.

---

## 9. Coverage and proofs

### 9.1 Coverage

(Definitions are in [certification.md](../certification.md) 1.)

- **Statements.** An array operation is one statement on one line, with
  no decision. Statement coverage needs the line to run once. The loop
  it replaces had a `start` line and a body, and a decision (`c` true
  and false). So the array form has fewer things to cover.
- **Decisions.** An operator applied to arrays is not a decision at
  source level. A comparison gives a flag array, which is data. The
  reduction `all_of`, `any_of`, `count_of` give a flag or a count,
  not a branch.
- **Where a result becomes a condition.** `if grid.any_of(true)` is one
  condition, true once and false once. It is not one condition per
  element, as a loop with an `if` per element would be.
- **The compiler's loop.** The pass the compiler writes for an array
  operation is compiler-inserted code, as are checks and built-in
  routines (certification.md 1.6). It is not counted at source level,
  and it needs the object-level verification that certification.md section 4 gives other
  inserted code: DO-178C asks for it at Level A (6.4.4.2.b), and the
  listing names each such pass under its source line. A pass over a
  length of 0 is a case a test must reach. It is a property of the
  inserted code, tested once for all operations of the same kind.
- **A table over a choice.** If a project opts into per-entry coverage
  (LN-147, the bakery), nothing changes: an array operation over a
  choice-indexed array reads every member, the same as a loop that
  visits them.

### 9.2 Proofs

An array operation gives the prover facts and obligations that a loop
would need an invariant for.

- **The obligations are per operation.** (1) The shapes are equal. (2)
  Each view is inside its array (R84, as today). (3) Every element's
  result fits the target's range (a statement over the element ranges,
  not over a run of iterations). (4) Each division is by a non-zero value.
- **Obligation 3 is an interval argument.** The compiler has the range
  of each operand's elements, and it computes the range of the result.
  `grid + 1__count_i` with elements in `0 .. 4000` gives `1 .. 4001`,
  which does not fit `0 .. 4000`. That is a real finding in day 6's
  brightness, and the loop form had it too. The check is kept, or the
  program proves it from the number of lines (the existing invariant in
  the comment of day06.lane), as before.
- **The facts after.** After `a := b + c`, the prover knows each element
  of `a` equals the sum of the same elements of `b` and `c`. It can use
  that in a later `-- ensures` without a loop invariant. After
  `a.sum()` it knows the range of section 3.2.
- **No variant.** A loop needs a bound (`-- decreases`, LN-012); an array
  operation has none, since it cannot fail to finish. A program that
  replaces loops with array operations has fewer proof lines.
- **Proof lines.** `-- ` lines (LN-206) may name an array operation's
  target and refer to its elements. Their exact spelling for "every
  element" belongs to the prover proposal (prover.md 4), not here.
- **Not loops.** The prover reads a loop the lint flagged as before.
  The lint is advice for the author and has no effect on the proof.

---

## 10. A real before and after: day 6

`projects/advent-of-code/2015/day06.lane` switches rectangles of lights
on a 1000 by 1000 grid. It writes the same loops for each action, and
counts the lights with two more. Below is the part of `solve` that
applies one command, and the part that counts. The first is today's
code with only LN-317 and LN-482 applied to it. The second is the array
form.

### 10.1 Before

```
        x__count_i := STEP__COMMAND_N.first__point.x__count_i;
        start context_columns if x__count_i <= STEP__COMMAND_N.last__point.x__count_i {
            variable y__count_i range ? := STEP__COMMAND_N.first__point.y__count_i;
            start context_rows if y__count_i <= STEP__COMMAND_N.last__point.y__count_i {
                start context_apply on STEP__COMMAND_N.action__action {
                    TURN_ON__ACTION {
                        lit__flag[x: first + x__count_i, y: first + y__count_i] := true;
                        brightness__count_i[x: first + x__count_i, y: first + y__count_i] := brightness__count_i[x: first + x__count_i, y: first + y__count_i] + 1__count_i;
                        leave context_apply;
                    }
                    TURN_OFF__ACTION {
                        lit__flag[x: first + x__count_i, y: first + y__count_i] := false;
                        start context_dim if brightness__count_i[x: first + x__count_i, y: first + y__count_i] > 0 {
                            brightness__count_i[x: first + x__count_i, y: first + y__count_i] := brightness__count_i[x: first + x__count_i, y: first + y__count_i] - 1__count_i;
                            leave context_dim;
                        } end context_dim
                        leave context_apply;
                    }
                    TOGGLE__ACTION {
                        lit__flag[x: first + x__count_i, y: first + y__count_i] := not lit__flag[x: first + x__count_i, y: first + y__count_i];
                        brightness__count_i[x: first + x__count_i, y: first + y__count_i] := brightness__count_i[x: first + x__count_i, y: first + y__count_i] + TOGGLE_BRIGHTNESS__COUNT_I;
                        leave context_apply;
                    }
                } end context_apply
                y__count_i := y__count_i + 1__count_i;
                restart context_rows;
            } end context_rows
            x__count_i := x__count_i + 1__count_i;
            restart context_columns;
        } end context_columns
        ...
    start context_count_columns if column__count_i < GRID_SIZE__COUNT_I {
        variable y__count_i range ? := 0;
        start context_count_rows if y__count_i < GRID_SIZE__COUNT_I {
            start context_lit if lit__flag[x: first + column__count_i, y: first + y__count_i] {
                lit__count_i := lit__count_i + 1__count_i;
                leave context_lit;
            } end context_lit
            total_brightness__count_i := total_brightness__count_i + brightness__count_i[x: first + column__count_i, y: first + y__count_i];
            y__count_i := y__count_i + 1__count_i;
            restart context_count_rows;
        } end context_count_rows
        column__count_i := column__count_i + 1__count_i;
        restart context_count_columns;
    } end context_count_columns
```

### 10.2 After

`command_from__command_n` now returns `null` when a corner lies before
the first (it did not before: the loops ran zero times and the command
did nothing). This is needed because a view cannot have a negative
length, and it is a better rule: a malformed command is no answer rather
than a silent no-op.

```
        constant LEFT__COUNT_I := STEP__COMMAND_N.first__point.x__count_i;
        constant TOP__COUNT_I := STEP__COMMAND_N.first__point.y__count_i;
        constant WIDTH__COUNT_I := (STEP__COMMAND_N.last__point.x__count_i - LEFT__COUNT_I) + 1__count_i;
        constant HEIGHT__COUNT_I := (STEP__COMMAND_N.last__point.y__count_i - TOP__COUNT_I) + 1__count_i;
        start context_apply on STEP__COMMAND_N.action__action {
            TURN_ON__ACTION {
                lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := true;
                brightness__count_i[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := brightness__count_i[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] + 1__count_i;
                leave context_apply;
            }
            TURN_OFF__ACTION {
                lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := false;
                // The dimming is a condition on each light, so it stays the loop of
                // 10.1 (context_columns, context_rows, context_dim), unchanged. The
                // lint does not flag it (8.4).
                leave context_apply;
            }
            TOGGLE__ACTION {
                lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := not lit__flag[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)];
                brightness__count_i[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] := brightness__count_i[x: first + LEFT__COUNT_I .. first + LEFT__COUNT_I + (WIDTH__COUNT_I - 1), y: first + TOP__COUNT_I .. first + TOP__COUNT_I + (HEIGHT__COUNT_I - 1)] + TOGGLE_BRIGHTNESS__COUNT_I;
                leave context_apply;
            }
        } end context_apply
        ...
    constant LIT__COUNT_I := lit__flag.count_of(true);
    constant TOTAL_BRIGHTNESS__COUNT_I := brightness__count_i.sum();
```

What changed:
- The two nested loops around the action go (in 2 of the 3 arms; the
  dimming arm keeps one). The 15 lines of counting become 2.
- `lit__count_i`, `total_brightness__count_i`, `column__count_i`, and
  the counters `x__count_i` and `y__count_i` of the counting loops are
  gone, along with their `range ?` declarations. Their ranges are
  calculated: `LIT__COUNT_I` is `0 .. 1_000_000` and
  `TOTAL_BRIGHTNESS__COUNT_I` is `0 .. 4_000_000_000`.
- The `leave context_lit` that skipped the rest of the loop body is
  not needed. Nothing branches.
- The lint flags the original 10.1 loops for turn on, toggle, and the
  two counting nests. It does not flag the dimming.

The repeated view is long. A view is an expression, not a name (R84), so
the same view is written each time. A local name for a view is a
separate question, and is not in this proposal. If it is wanted, LN-010
is the place.

**A second small case, day 18.** `lit_in__count_i` is 15 lines: two
for-each loops and an `if`, to count the flags in a block. With
`.count_of(true)` the body is one statement, and the function can go:

```
constant LIT__COUNT_I := lights__flag[y: first + context_rows.restarts() .. first + context_rows.restarts() + (NEAR_SIZE__COUNT_I - 1), x: first + context_columns.restarts() .. first + context_columns.restarts() + (NEAR_SIZE__COUNT_I - 1)].count_of(true);
```

The main step of day 18 (a light's next state from its neighbours) reads
elements at different offsets of the array it is building from, so it
is a stencil, not an element-wise operation. It stays a loop (8.4).
Stencils may come later as a sum of views with named offsets. That is
not proposed here.

---

## 11. What this adds to the language

- **New keywords:** none in the recommended design. `where` is added
  only if option (b) of LN-594 is chosen.
- **New reserved helper names:** `sum`, `minimum`, `maximum`,
  `count_of`, `all_of`, `any_of`. They are reserved as `find` is (a name
  that is a helper may not be a procedure name). They are not keywords.
  To be checked in the owner's keyword review.
- **Existing words reused:** `is` (in `x is row`), `all` (unchanged).
- **Grammar:** an operand may be an array expression, and a view may
  rename dimensions. Both belong in `grammar.md` once decided.
- **Checker:** shape equality, the no-overlap rule, the reduction ranges,
  and the two lints.
- **Back end:** one fused pass per array operation; the listing line.
- **Effort (agent time):** about one day of agent time and 400,000
  tokens for the checker and the VM; the same again for native code; half
  a day for the lint. The prover's obligations are small additions to
  prover.md 4.

---

## Decisions for the owner

Each has an entry in the findings register as `decision needed`.

1. **LN-590. The operators.** Do the existing operators work on arrays
   element by element? (a) Yes, one set of operators; the types decide.
   (b) A dotted form, `a .+ b`, as in Julia, to mark the loop. (c) No
   operators; named functions only. Recommended: (a). A dotted form
   is a second spelling for the same sum.
2. **LN-591. Broadcasting.** What may stand beside an array? (a) A scalar
   only. (b) Nothing; fill with `{ all := ... }` and use two arrays. (c)
   Also a lower-dimension array, matched by name. Recommended: (a).
3. **LN-592. How reductions are written.** (a) Helpers on the array:
   `.sum()`, `.minimum()`, `.maximum()`, `.count_of(v)`, `.all_of(v)`,
   `.any_of(v)`. (b) Keywords such as `sum of a`. Recommended: (a); no
   keyword, and it follows `.find()`.
4. **LN-593. Reductions of an empty view.** What is `minimum` of nothing?
   (a) A nullable result, plain when the length is proven above 0. (b)
   A proof obligation that the length is above 0. (c) A named default.
   Recommended: (a).
5. **LN-594. Masks and conditional updates.** (a) None: conditional
   updates stay loops; comparisons give flag arrays. (b) `where`
   masked assignment, one new keyword. (c) A three-array selection
   function. Recommended: (a), then revisit after counting masked loops
   in the Advent of Code programs.
6. **LN-595. Overlap of target and source.** If a target view overlaps a
   source view at a different offset: (a) refuse it. (b) Allow it, with
   the result as if the source were copied first (needs a hidden
   temporary). Recommended: (a).
7. **LN-596. Naming dimensions of other arrays.** May a view rename
   dimensions with `x is row`? (a) Yes, rename only, same order. (b) No;
   write the loop. (c) Yes, and allow reordering (a transpose).
   Recommended: (a).
8. **LN-597. The lint's level.** (a) A warning that is on by default in
   development and proven builds, never an error. (b) A note shown only
   with `lane check --lint`. (c) An error in `--proven` builds.
   Recommended: (a). Because it flags only loops whose array form is
   exact, there is no way to silence it, and none is needed.
9. **LN-598. The reduction lint.** Does the lint also flag loops that are
   reductions (sum, minimum, maximum, count, all, any)? (a) Yes, as in
   8.3. (b) Only element-wise loops. Recommended: (a). Reductions are
   most of the loops in the Advent of Code counting code.
10. **LN-599. A function applied to each element.** `a := f(b)` for a pure
    function `f` of one element. (a) Not now: the loop stays and the lint
    does not flag it. (b) Allow it in an array expression; the lint
    flags loops that call a function on each element. Recommended: (a),
    since it opens questions on units of results and on functions with
    outcomes, which need their own answer.
