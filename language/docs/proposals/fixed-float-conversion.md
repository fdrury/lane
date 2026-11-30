# Proposal: converting between fixed point and floats

Status: **decided and built** (LN-923): option A, `to_float(v__volts_q)`
with no method, and `to_fixed(model__volts_f).round_nearest_even()` with
the method required (L0715); a call that isn't the whole value stored in
a `_q` name is L0261, and a change of unit in the same step L0262. The
design notes (5.1) describe it as built; this file keeps the reasoning
and the options compared. Before it, a fixed-point value (`_q`) and a
float (`_f`) never met: `to_float` and `to_count` took whole numbers only
(L0308), so a `_q` value reached a float only through a whole number,
which threw its fraction away.

The owner's direction: "there should be a way to do this but needs to be
deliberate". So the conversion is never implicit. A reader sees, on the
line itself, that a value leaves one kind of number for the other, and
how it rounds.

Why a program wants it. A controller is often written twice: once with
floats, as the model an engineer trusts, and once in fixed point, for the
small processor or the FPGA. A test harness runs both on the same inputs
and compares them. That harness needs to turn a `_q` result into a float
to compare it, and a float input into a `_q` value to feed the fixed-point
version. Logging a `_q` value next to a float model's value is the same
need.

---

## 1. What has to be decided

For each direction:

1. **The spelling**: what a reader sees on the line.
2. **Rounding**: which methods apply, and whether one must be named.
3. **Out of range**, and what NaN and infinity do.
4. **Units and deltas**: what carries across.
5. **The FPGA target**, where floats are banned (LN-890).

Two facts about Lane fix most of the answers before any spelling is
chosen:

- **A Lane float is never NaN or infinite** (R116). Every operation that
  could make one stops the program first (a zero divisor is L1002, a
  result too large L1009). So a float being converted is always a finite
  number, and "what does NaN become?" has no case to answer. Other
  languages need a rule for it; Lane does not.
- **Lane never saturates** (`fixed.rs`). An overflow is an error, not a
  clamp to the largest value. A value outside the destination's range is
  a range check (L1020) while the program runs, and a proven build must
  prove it never happens (R115). A conversion follows the same rule, so
  there is no `saturating_` or `wrapping_` variant to choose between.

### Which direction rounds

- **Fixed point to float.** A `_q` value is a whole number of steps, `k`,
  times its delta, `1/N`: the value is exactly `k / N`. A binary delta
  (`1/256`) gives a value a float holds exactly, as long as `k` fits in
  53 bits. A decimal delta does not: `0.01` is not a binary fraction, so
  `12.34` at delta 0.01 has no exact float. So this direction usually
  rounds. A float has one rounding mode, nearest with ties to even (R116),
  so there is nothing to choose: the conversion rounds once, to nearest
  even, from the exact `k / N`, and is correctly rounded.
- **Float to fixed point.** A float is an exact binary fraction. At a
  decimal delta it almost never lands on a step: `0.1f` is
  0.1000000000000000055..., which at delta 0.01 is 10.00000000000000055
  steps. So this direction rounds too, and it can go either way, so the
  program names the method, as a float becoming a whole number does
  today: one of the five (R25), `toward_negative`, `toward_positive`,
  `toward_zero`, `away_from_zero`, `nearest_even`.

Both are worked out with whole numbers in the runtime, from the exact
values, not by `k as f64 / N as f64` (which rounds twice: once for each
operand that doesn't fit 53 bits, and again for the division). So the
VM, the tree-walker, and native code give the same bits, as they do for
every other float operation.

### Units and deltas

- The **unit carries across unchanged**: `x__volts_q` becomes a float in
  volts, `x__volts_f`. A change of unit in the same step (kilovolts to
  volts) is refused, as two conversions on one line would hide which one
  rounded. Convert the unit on the side where it is exact, then change
  the kind of number.
- The **delta** belongs to fixed point only. Fixed to float drops it (a
  float has none). Float to fixed takes the destination's delta, as a
  whole number made fixed with `to_fixed(n)` does today.

### The FPGA target

Floats are banned on the FPGA target at first (LN-890), so a conversion
is refused there with the same error as any float, naming the target. It
is not an exception to the ban: it is a float. On that target the program
is fixed point only, which is the point of fixed point. The conversions
belong in host code: the test harness that runs the float model and the
fixed-point version side by side, and logging. A package meant for both
targets keeps its conversions in a host-only part (a separate package the
FPGA program does not import).

---

## 2. How others do it

- **Ada**: an explicit type conversion, `Float (X)` and `Volts (F)`. It is
  deliberate in that it must be written, but the rounding is not named:
  converting to an ordinary fixed-point type gives a value "within the
  accuracy" of the type (either neighbour may be chosen), and to a decimal
  fixed-point type it truncates toward zero. A value out of range raises
  `Constraint_Error`. So Ada makes the conversion visible but leaves the
  rounding to the compiler.
- **MATLAB Fixed-Point Designer**: `fi(x, 1, 16, 8)` makes a fixed-point
  value from a double, with a `fimath` that names the rounding
  (`Floor`, `Ceiling`, `Zero`, `Nearest`, `Round`, `Convergent`) and what
  overflow does (`Saturate` or `Wrap`). `double(a)` goes back. The method
  is named, but in a settings object that may be far from the line, and
  overflow is never an error.
- **C, `_Fract` and `_Accum`** (ISO/IEC TR 18037, Embedded C): a float
  converts to a fixed-point type implicitly, as one arithmetic type to
  another. The rounding is implementation-defined, and overflow is
  undefined unless the type is declared `_Sat`, which saturates. Nothing
  on the line says a conversion happens.
- **Rust's `fixed` crate**: `I16F16::from_num(x)` and `a.to_num::<f64>()`.
  Both round to nearest, ties to even. `from_num` panics on a value that
  doesn't fit (in debug builds; release builds may wrap) and on NaN or
  infinity. The variants say what happens instead: `checked_from_num`
  gives `None`, `saturating_from_num` clamps, `wrapping_from_num` wraps,
  `overflowing_from_num` wraps and reports it. The conversion is a named
  call, and the overflow choice is in the name; the rounding is fixed.

What Lane takes: a named, visible conversion (Ada, Rust); the rounding
named on the line wherever it can matter (MATLAB names it, but elsewhere);
overflow as an error the prover must rule out (Ada's `Constraint_Error`,
Rust's panic), not a clamp. What Lane leaves: implicit conversion (C),
rounding chosen by the compiler (Ada), settings objects (MATLAB), and the
overflow variants (Rust), which a language that never saturates doesn't
need.

---

## 3. Options

All three examples use these declarations:

```
constant GAIN__COUNT_Q delta 1/256 := 1.5;
variable v__volts_q range -50.0 .. 50.0 delta 0.01 := 0;
variable model__volts_f := 0.0f;
```

### Option A: the existing words, `to_float` and `to_fixed`

Lane already has `to_float(n)` (a whole number to a float, rounded to
nearest even beyond 2^53) and `to_fixed(n)` (a whole number to fixed
point, exact). Option A lets both take the other kind too.

```
model__volts_f := to_float(v__volts_q);
v__volts_q := to_fixed(model__volts_f).round_nearest_even();
```

- Fixed to float: `to_float(x)`, rounded once to nearest even. No method
  is written, because a float has only the one (R116), as `to_float(n)`
  of a large whole number today.
- Float to fixed: `to_fixed(y)`, then a rounding method, which rounds at
  the destination's delta: 12.345 V stored at delta 0.01 is 12.34 V
  toward zero, 12.35 V away from zero. Leaving out the method is L0715,
  as any conversion that can round. The method goes where the value is
  stored, as every rounding method does, so `to_fixed(y)` in the middle
  of an expression is refused, as a quotient by a fixed-point value is
  (L0309): it has no delta until it is stored.
- Good: no new word; it reads as what it is; it pairs with the whole
  number forms a reader already knows; the rounding sits where every
  other rounding sits.
- Less good: `to_fixed` of a whole number is exact, and of a float
  usually rounds, so the same word does two things. The required method
  shows the difference, but only on the float side.

### Option B: a rounding method on the float, stored into `_q`

A float becomes a whole number today by a rounding method,
`x__metres_f.round_toward_zero()`. Option B lets the same method, stored
where a `_q` value goes, round at that delta instead. Fixed to float is
`to_float(x)` as in A.

```
model__volts_f := to_float(v__volts_q);
v__volts_q := model__volts_f.round_nearest_even();
```

- Good: the shortest; one rule ("a float leaves by a rounding method")
  for whole numbers and fixed point alike.
- Less good, and why I don't recommend it: the same line means two
  different things depending on the destination. Stored into `n__volts_i`,
  `model__volts_f.round_nearest_even()` rounds to a whole volt; stored
  into `v__volts_q` at delta 0.01, to a hundredth. A reader who knows the
  whole-number meaning reads 12.345 V as becoming 12 V, when it becomes
  12.34 V. Nothing on the line says fixed point is involved, which is the
  opposite of "deliberate".

### Option C: one named function per direction, with everything spelled out

```
model__volts_f := float_of_fixed(v__volts_q);
v__volts_q := fixed_of_float(model__volts_f, delta 0.01, nearest_even);
```

- The delta and the rounding are arguments, so the call is complete on
  its own and could stand inside an expression.
- Good: impossible to misread; easy to search for.
- Less good: a new pair of words and a new argument form (`delta 0.01`
  and a bare rounding name as arguments), which nothing else in Lane
  has; and the delta is written twice, once here and once on the
  destination, so they can disagree (another error to report). Every
  other rounding in Lane is a method after the value, so this would be
  the one place it is an argument.

### Compared

| | Fixed to float | Float to fixed | New words | Misreadable |
|---|---|---|---|---|
| A | `to_float(x)` | `to_fixed(y).round_nearest_even()` | none | no |
| B | `to_float(x)` | `y.round_nearest_even()` | none | yes: same text, two meanings |
| C | `float_of_fixed(x)` | `fixed_of_float(y, delta 0.01, nearest_even)` | two, and a new argument form | no |

---

## 4. Recommendation

**Option A.** It is deliberate (a named call on the line, in both
directions), it names the rounding wherever there is a choice (float to
fixed, where all five methods apply), and it adds no new word: `to_float`
and `to_fixed` already mean "become this kind of number", and the rounding
method already means "round here, where it is stored". Out of range is the
destination's range check (L1020), or L1009 if the stored whole number
would pass 64 bits, and a proven build must prove neither happens. NaN and
infinity can't occur, since a Lane float is never one. The unit carries
across unchanged, the delta comes from the destination, and on the FPGA
target the conversion is refused as every float is.

What building it would touch: the checker (`to_float` and `to_fixed`
accept the other kind, L0308's message and help), the unit checker (the
unit must match, the destination's delta, the method required by L0715),
the VM and the tree-walker (the exact `k / N` to binary64, and the exact
float times N rounded by the method), the native runtime (the same steps
in whole-number instructions, as `format_runtime.rs` does for formats),
`lane explain` for L0308 and L0715, the card's section 4, the design
notes' fixed-point section, and tests on every engine, including floats
at the edges (subnormals, 2^53 and beyond, a value whose steps pass 2^63).
About 2 to 3 agent hours and 1.5 to 2.5 million tokens.

Two questions for the owner:

1. LN-929 decided that leaving fixed point for a whole number always
   names a rounding method, even when nothing rounds. Should leaving it
   for a float name one too? A float has only one rounding mode, so the
   only method that could be written is `nearest_even`, and
   `to_float(v__volts_q)` already says the value becomes a float. I
   suggest no method. If the rule should read the same everywhere, the
   alternative is `to_float(v__volts_q).round_nearest_even()`, with only
   that method accepted.
2. When fixed to float is exact (a binary delta whose steps fit 53
   bits), should it be the same call? I suggest yes: one spelling, and
   `lane units` lists which conversions are exact, as it does for unit
   conversions.
