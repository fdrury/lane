# Lane reference card

Lane as the stage 0 compiler accepts it today (LN-480). Every code block below passes
`lane check`, and together they make one project. `lane explain L0301` explains a code;
`lane run f.lane` runs from the bakery's start, or `--start proc`, arguments after `--`.

## 1. A project's files

`lane.bakery` marks the project root, where `use local` paths start. A `.recipe` declares
units, records, choices, outcomes, encodings, and text types for its folder and all below
it. A `.liner` is a module's public part: constants and signatures. A `.lane` file holds
`use` lines, then constants, variables, functions, and procedures.

```bakery
// lane.bakery
project flights {
    lane: "0.0.1",
}

program flights {
    start: flights__flights_status,
}

// A hole names it as `{x:column}` (section 8).
format column {
    places: 2,
    rounding: nearest_even,
    width: 8,
}
```

```recipe
// flights.recipe
unit metres;
unit kilometres equals 1000 * metres;
unit seconds;
unit metres_per_second is metres / seconds;
type log_line is text[12];

record Point {
    x__count_i range 0 to 99;
    y__count_i range 0 to 99;
}

choice Heading {
    NORTH__HEADING,
    EAST__HEADING,
    SOUTH__HEADING,
    WEST__HEADING,
}

outcome Parsed_Leg {
    FOUND__PARSED_LEG gives distance__kilometres_i range 0 to 20_000,
    MALFORMED__PARSED_LEG,
}

choice Flights_Status {
    OK__FLIGHTS_STATUS,
    BAD_LINE__FLIGHTS_STATUS,
}

encoding exit_code of Flights_Status {
    OK__FLIGHTS_STATUS := 0,
    BAD_LINE__FLIGHTS_STATUS := 1,
}
```

```liner
// legs.liner
constant LONGEST__KILOMETRES_I := 20_000;

// The leg in a line such as "LHR 5570": a code, a space, and kilometres.
function parsed__parsed_leg(line__log_line);
```

- A recipe has one member, field, or encoding line per line. A unit is a base, a compound,
  a conversion, or a reading scale (`unit celsius is reading of kelvin offset 27_315/100;`).
- `use local legs { parsed__parsed_leg };` imports from `legs.liner` (`common.parsing` is
  `common/parsing.liner`): every item used, nothing else. The body `legs.lane` sees the
  liner's constants (don't declare them again) and repeats each signature exactly.
- The start is a `procedure` with `(void)`. It gives nothing (exit 0) or a status choice
  whose `encoding exit_code` gives each member its code. A failed run-time check exits 70.

## 2. Names

- A value is `description__unit` plus endings: `speed__metres_per_second_i`, `line__text`.
  Built-in units: `count`, `flag`, `character`, `text`, `byte`, `bits8` to `bits64`.
  Declare every other unit in a recipe (L0710).
- A number ends in `_i` (whole, 64-bit), `_q` (fixed point, section 4), or `_f` (float,
  binary64); `_r` is not built. Nullable puts `n` before the letter (`_ni`) or `_n` after any other unit
  (`found__flag_n`). A choice, record, outcome, or text type value has its type as its
  unit and no letter: `facing__heading`, `Here__Point`, `line__log_line`. Collections end
  in their kind: `todo__count_i_queue`, `seen__point_set`, `age__log_line_to_count_i_map`.
- Constants are `UPPER__CASE_I`; other values lower (a record value may be `Here__Point`);
  types `Capitalized_Words`; members `NAME__TYPE_NAME`; contexts `context_word`. Names
  ignore case, so a value can't take a function's or a member's name (L0410, L0607), and
  a local never reuses an outer name (no shadowing, L0607).
- A function's name carries its result's unit (`area__square_metres_i`, L0405); a
  procedure's has a unit only if it gives a result.
- Literals: in expressions only `0`, `1`, `-1`, `0.0f`, `1.0f`, text and characters
  (`"a"`), `true`, `false`, and `null`. Other numbers appear only as a constant's value,
  a range, a size, or a delta: name them (L0851). A literal takes the unit (and a `_q`
  value's delta) of where it goes. A decimal without `f` (`2.5`) is a `_q` literal.
  Five or more digits are grouped (`20_000`, `0xFFFF_FFFF`), four or fewer never (`1000`).
  A float shows a fraction and ends in `f`: `0.5f`.

## 3. Declarations

```lane
constant LETTERS__COUNT_I := 26;
constant GREETING__TEXT := "hello";

procedure declarations(void) {
    constant LAST__COUNT_I := LETTERS__COUNT_I - 1;
    variable total__count_i range ? := 0;
    variable Here__Point := Point {
        x__count_i := 0,
        y__count_i := 1,
    };
    variable space__count_ni range ?;
    variable line__text[80] := GREETING__TEXT;
    variable tally__count_i[LETTERS__COUNT_I] range 0 to 1000 := { all 0 };
    variable grid__flag[x: 10, y: 10] := { all false };
    variable turns__count_i[Heading] range 0 to 9 := { all 0 };
    variable todo__count_i_queue[64] range 0 to 99 := {};
    variable seen__count_i_set[64] range 0 to 99 := {};
    variable age__log_line_to_count_i_map[16] range 0 to 150 := {};
    space__count_ni := line__text.find(" ");
    grid__flag[x: first + 1, y: last] := true;
    turns__count_i[NORTH__HEADING] := 1;
    total__count_i := tally__count_i[first] + tally__count_i[last];
    Here__Point.x__count_i := LAST__COUNT_I;
    todo__count_i_queue := todo__count_i_queue.add(LAST__COUNT_I);
    seen__count_i_set := seen__count_i_set.add(LAST__COUNT_I);
    age__log_line_to_count_i_map["ann"] := LAST__COUNT_I;
    line__text := { all " " };
    return;
}
```

- Declarations come first in every block (L0627). A local `variable` may start with no
  value if every path assigns it before it is read (L0628).
- Whole numbers declare `range LOW to HIGH`; a local may write `range ?` (calculated, or
  L0723). Parameters, results, fields, payloads, and file-level variables need a real
  range, and a file-level `variable` a value. Constants take no range.
- An array has a size `[64]`, named dimensions `[x: 10, y: 10]`, or a choice `[Heading]`.
  Fill it `{ all v }` or list every item, one per line (`LOG__LOG_LINE`, section 10).
  Text is a fixed array of characters padded with spaces: `.length` is its capacity,
  `.size()` its used part. A constant takes its size from its value.
- A collection starts `{}`; `q := {};` empties it. Change it by assignment only:
  `q := q.add(x);`, `q := q.without_first();`, `m[key] := v;`. `first()`, `last()`,
  `m[key]`, `s.index_of(x)` are nullable; `s.contains(x)` is a flag. Sets and maps sort.

## 4. Expressions

```lane
constant PARTS__COUNT_I := 3;
constant MASK__BITS32 := 0xFF;

function expressions__count_i(a__count_i range 0 to 99, b__count_i range 1 to 99,
        p__flag, q__flag) range -1000 to 1000 {
    constant SUM__COUNT_I := a__count_i + b__count_i + 1;
    constant MIXED__COUNT_I := (a__count_i * b__count_i) - SUM__COUNT_I;
    constant SHARE__COUNT_I := (a__count_i / PARTS__COUNT_I).round_toward_zero();
    constant LEFT__COUNT_I := a__count_i rem PARTS__COUNT_I;
    constant BOTH__FLAG := (a__count_i > 0) and (b__count_i > 0) and p__flag;
    constant EITHER__FLAG := (p__flag and (not q__flag)) or ((not p__flag) and q__flag);
    constant LOW__BITS32 := (to_bits32(a__count_i) and MASK__BITS32) <<% 1;
    return MIXED__COUNT_I if BOTH__FLAG or EITHER__FLAG;
    return minimum(SHARE__COUNT_I, LEFT__COUNT_I) + to_count(LOW__BITS32);
}

function rounded__kilometres_i(d__metres_i range 0 to 50_000, h__kilometres_f)
        range -1_000_000 to 1_000_000 {
    constant D__KILOMETRES_I := d__metres_i.round_nearest_even();
    constant H__KILOMETRES_I := h__kilometres_f.round_toward_zero();
    return D__KILOMETRES_I + H__KILOMETRES_I;
}

constant DT__SECONDS_Q delta 0.01 := 0.25;

function stepped__metres_q(at__metres_q range 0.0 to 1000.0 delta 0.01,
        v__metres_per_second_q range -100.0 to 100.0 delta 0.001)
        range -100.0 to 1100.0 delta 0.01 {
    constant MOVED__METRES_Q delta 0.01 := (v__metres_per_second_q * DT__SECONDS_Q).round_nearest_even();
    return at__metres_q + MOVED__METRES_Q;
}
```

- No precedence. A chain may repeat one of `+ * and or xor +% *%`; anything else takes
  parentheses: `(a * b) - c`, `(x > 0) and p` (L0301). `-`, `/`, and comparisons never
  chain: `(a - b) - c` (L0302). `not x` and `-x` apply to the one operand after them.
- Whole-number `/` names its rounding (L0717): `.round_toward_zero()`,
  `.round_toward_negative()`, `.round_toward_positive()`, `.round_away_from_zero()`, or
  `.round_nearest_even()`. `rem` and `mod` need none. Overflow stops the program.
- `+`, `-`, and comparisons need one unit on both sides; `*` and `/` combine units;
  `to_count(x)` strips a unit. A value stored into another unit of its kind converts, and
  names its rounding if it can round (`D__KILOMETRES_I` above). `+` never converts.
- `and` and `or` stop early. Built-ins: `minimum`, `maximum`, `absolute_value`,
  `character_code`, `character_from_code`; no `clamp` yet (LN-734).
- Bit patterns (`bits8` to `bits64`): `and or xor not` (`xor` is not for flags, LN-732), `<< >>` (bits fall off), `<<% >>%`
  (rotate), `+% -% *%` (wrap). `to_bits32(n)` and `to_count(b)` convert.
- Floats: `+ - * /`; compare only with `compare` (section 6), never `<` or `==` (L0881).
  A float meets a whole number only through `to_float(n)` and a rounding method
  (`H__KILOMETRES_I` above). Division by zero and overflow stop the program.
- Fixed point (`_q`): a whole number of steps of its `delta` (`0.01`, `1/256`), which every
  `_q` declaration states after its range, a constant's after its name (L0303). `+ -`,
  comparisons (`==` too), `minimum`, `maximum` need one delta (L0306). A product is exact
  and rounds where it is stored (`MOVED__METRES_Q` above); a quotient by a `_q` value is
  computed at its destination's delta and stored whole (L0309). Another delta or unit
  converts where stored, naming its rounding if it can round. `to_fixed(n)` makes one of a
  whole number; a rounding method stored into `_i` makes a whole number (L0308). A hole
  shows its exact decimal (`12.50`).

## 5. Arrays, views, and array operations

```lane
constant NINE__COUNT_I := 9;

function limited__count_i(x__count_i range 0 to 99, cap__count_i range 0 to 99)
        range 0 to 99 {
    return minimum(x__count_i, cap__count_i);
}

procedure arrays(void) {
    variable grid__count_i[x: 4, y: 3] range 0 to 99 := { all 1 };
    variable capped__count_i[4] range 0 to 99 := { all 0 };
    constant COLUMNS__COUNT_I := grid__count_i.x.length;
    variable nines__count_i range ?;
    grid__count_i := grid__count_i + 1;
    grid__count_i[x: first + 1, y: last] := NINE__COUNT_I;
    grid__count_i[x: all, y: first] := { all 0 };
    capped__count_i := grid__count_i[x: all, y: last].each(limited__count_i, NINE__COUNT_I);
    nines__count_i := grid__count_i.count_of(NINE__COUNT_I);
    write_output("{nines__count_i} nines in {COLUMNS__COUNT_I} columns\n");
    write_output(capped__count_i[first + 1 for all].sum());
    return;
}
```

- An index starts at an anchor: `x[first]`, `x[first + i]`, `x[last]`, `x[last - 1]`;
  `x[i]`, `x[0]`, `x[x.length - 1]` are errors (L0827). A term with its own operator takes
  parentheses: `x[first + (i * WIDTH__COUNT_I)]`. An index out of range stops the program.
- Two or more dimensions are named in every index, in declared order:
  `grid[x: first, y: last]`. `grid.x.length` is the length of dimension `x`.
- A view is a window, read and written in place: `t[first + i for LENGTH__COUNT_I]`,
  `t[first + i for all]` (to the end), `grid[x: all, y: first + i]` (a row). It passes to
  a `name[]` parameter (a whole-number one declares a range: `row__count_i[] range 0 to 9`).
- Operators work element by element on arrays of one shape, a single value spread:
  `grid := grid + 1;`. `==` compares whole arrays. Reductions: `.sum()`, `.count_of(v)`,
  `.all_of(v)`, `.any_of(v)`, `.minimum()`, `.maximum()` (nullable unless the length is
  known above 0). `.each(f, extra...)` applies the function `f` to every element.

## 6. Control, nullable values, and outcomes

```lane
constant ROUNDS__COUNT_I := 10;
constant LIMIT__METRES_F := 250.5f;

procedure control(input__text[], height__metres_f) {
    constant NUMBER__COUNT_NI := input__text.parse_integer();
    variable i__count_i range 0 to 100 := 0;
    -- invariant i__count_i <= ROUNDS__COUNT_I;
    start context_count if context_count.restarts() < ROUNDS__COUNT_I {
        -- decreases ROUNDS__COUNT_I - context_count.restarts();
        i__count_i := i__count_i + 1;
        restart context_count;
    } end context_count
    start context_walk for symbol__character in input__text {
        leave context_walk if symbol__character == "#";
        start context_kind if symbol__character == "(" {
            write_output("open\n");
            leave context_kind;
        } else if symbol__character == ")" {
            write_output("close\n");
            leave context_kind;
        } else {
            // other characters are ignored
            leave context_kind;
        } end context_kind
        restart context_walk;
    } end context_walk
    start context_limit on compare(height__metres_f, LIMIT__METRES_F) {
        above, overlap {
            write_output("too high\n");
            leave context_limit;
        }
        below {
            leave context_limit;
        }
    } end context_limit
    start context_number on NUMBER__COUNT_NI {
        null {
            write_output("no number\n");
            leave context_number;
        }
        not null {
            write_output("{NUMBER__COUNT_NI} after {i__count_i} rounds\n");
            leave context_number;
        }
    } end context_number
    return;
}
```

- `start context_x ... end context_x` is the only block, branch, and loop: `{ }` (runs
  once), `if a { } else if b { } else { }`, `for item__unit in array { }`, `on value { }`,
  or `on compare(a, b) { }`, whose arms `above`, `overlap` (equal), `below` appear once each.
- Every path through a context ends in `leave context_x;`, `restart context_x;` (run it
  again: `if` is tested again, `for` takes the next item), or `return` (L0502, L0503).
  Any enclosing context may be named. There is no bare `if`, `while`, or `for`.
- Guards: `leave context_x if c;`, `restart context_x if c;`, `return if c;`,
  `return v if c;`. An `else if` chain ends in `else` (L0211); an `else` that only exits
  says why in a comment (L0210). `context_x.restarts()` counts passes from 0 (the index in
  a `for`), so `N` passes is `if context_x.restarts() < N`. Recursion needs a bound (below).
- A nullable value is used only where it is known present (L0815): in the `not null`
  branch of `on`, in `if x is not null`, or after a guard such as `return if x is null;`
  (`legs.lane`). Test `x is null` or `x is not null`, never `== null`. Null has no default.
- `on` over a choice or an outcome names every member exactly once, with no `else`;
  members may share a branch. An outcome is built `FOUND__PARSED_LEG(d)` or
  `MALFORMED__PARSED_LEG`, and its payload is read only in its own member's branch.

## 7. Functions and procedures

```lane
constant MAX__METRES_I := 1000;

function clamped__metres_i(d__metres_i range -5000 to 5000) range 0 to 1000
-- requires d__metres_i > -MAX__METRES_I;
-- ensures clamped__metres_i <= MAX__METRES_I;
-- derives clamped__metres_i from (d__metres_i);
{
    return minimum(maximum(d__metres_i, 0), MAX__METRES_I);
}

function moved__point(At__Point, facing__heading) {
    variable Next__Point := At__Point;
    start context_move on facing__heading {
        NORTH__HEADING {
            return At__Point if At__Point.y__count_i == 0;
            Next__Point.y__count_i := At__Point.y__count_i - 1;
            leave context_move;
        }
        EAST__HEADING, SOUTH__HEADING, WEST__HEADING {
            leave context_move;
        }
    } end context_move
    return Next__Point;
}
```

- **Proof lines** start with `-- ` and end at `;`. After a signature: `requires`, `ensures`,
  `derives r from (a, b)` (`void`: no inputs). First in a loop block: `decreases` (shrinks
  at each `restart`) and `invariant` (section 6); `invariant` also follows a variable's
  declaration. A development build checks them as it runs; `--proven` builds only if the
  prover shows each holds, and emits no code for them.
- A **function** is pure: no input, output, or procedure calls (L0622). Its name gives its
  result's unit and stands for the result in `ensures`.
- A **procedure** may read and write. One that gives a result has a unit in its name, and
  its call is the whole value of a declaration, an assignment, or a `return` (L0630). One
  that gives nothing is a statement: `declarations();`. Drop a result: `null := f(x);`.
- Parameters are read-only; `(void)` for none. Arrays are `name[]` or `grid__flag[x:, y:]`.
  Every path ends in `return`, procedures too (`return;`, L0504). Use every result (L0612).
- `x.f(a)` means `f(x, a)`: `Here__Point := Here__Point.moved__point(NORTH__HEADING);`.
  There is no statement `x.f(a);` (L0809). No overloading or lambdas.
- A routine may recurse, directly or through others, with `-- recursion <= N;` (at most
  `N` calls below the first, one depth per cycle) and `-- decreases e;` (at least 0,
  smaller at each recursive call) after its signature (L0619, L0940).
- A record literal names every field once, one per line (section 3). Fields are read and
  assigned with `.`; `==` and `!=` compare records field by field.

## 8. Text, output, input, and exit codes

```lane
constant CAPACITY__COUNT_I := 20_000;

procedure io__flights_status(void) {
    variable input__text[CAPACITY__COUNT_I] := read_file("input.txt");
    variable read__read_result := read_chunk(standard_input());
    constant SIZE__COUNT_I := input__text.size();
    write_output("{SIZE__COUNT_I} characters, {{in braces}}\n");
    // Copy standard input to standard output, a chunk at a time.
    start context_read on read__read_result {
        DATA__READ_RESULT {
            write_output(read__read_result.data__byte[first for read__read_result.size__count_i]);
            read__read_result := read_chunk(standard_input());
            restart context_read;
        }
        ENDED__READ_RESULT {
            leave context_read;
        }
        FAILED__READ_RESULT {
            return BAD_LINE__FLIGHTS_STATUS;
        }
    } end context_read
    return OK__FLIGHTS_STATUS;
}
```

- A hole `{name}` or `{record.field}` shows a whole number, a character, text (without
  padding), a fixed-point value (its exact decimal at its delta: `12.50`), or a float (its
  exact value: `0.1f` shows 55 digits). No expressions in holes
  (L0115): compute a constant first. Flags, choices, and bytes have no plain form yet
  (L0860). `{{` and `}}` write braces.
- `{x:column}` shows `x` with a format from the project's bakery (section 1; L0340). Its
  keys, all optional: `base` (2, 8, 10, 16; default 10), `places` (digits after the
  point), `rounding` (one of the five; required when `places` cuts digits, L0342),
  `grouped` (`_` as in literals), `width` (padded with spaces), `align` (`left` or
  `right`), `sign` (`negative` or `always`), `digits` (the least digits, zero-filled),
  and `unit` (a whole number converted first, L0343). Text and characters take only
  `width` and `align` (L0341). Every engine rounds the same, from the exact digits. A
  fixed-point value takes no format yet (L0310).

```lane
constant SPEED__METRES_PER_SECOND_F := 12.345f;

procedure show_speed(void) {
    write_output("speed {SPEED__METRES_PER_SECOND_F:column} m/s\n");
    return;
}
```
- `write_output(x)` and `write_error(x)` write text, a character, a whole number, or bytes,
  exactly as given: add `\n` yourself. There is no `print`. A long text is adjacent
  literals, one per line. Escapes: `\\ \" \n \t \r \a \b \e \f \v`.
- `read_file("f.txt")` reads a file next to the program into text. `argument_count()` and
  `argument(k)` (bytes, `k` from 0) read the command line. Only procedures call these:
  `open_file(path)`, `create_file(path)`, `append_file(path)` give an `Open_Result`
  (`OPENED__OPEN_RESULT` with `.file__count_i`, or `FAILED__OPEN_RESULT`); `read_chunk(f)`
  a `Read_Result` (above); `write_file(f, bytes)` a `Write_Result`; `close_file(f)` closes.
- Text: `t.find(x)` and `t.find_last(x)` give a position from `first` (`_ni`),
  `t.starts_with(x)` a flag, `t.parse_integer()` a `_ni`; `t[first + i]` is a character.

## 9. Bit encodings

```recipe
unit kilometres_per_hour;

record Wheel_Speed {
    braking__flag;
    speed__kilometres_per_hour_i range 0 to 4095;
}

encoding chassis_can of Wheel_Speed {
    byte[2],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag := bits[first],
    speed__kilometres_per_hour_i := bits[first + 1 for 12],
    unused := bits[first + 13 for all],
}
```

- An encoding starts with its frame `byte[N]`, its byte order (`LEAST_SIGNIFICANT_FIRST` or
  `MOST_SIGNIFICANT_FIRST`), and its bit numbering (`ZERO_IS_LEAST_SIGNIFICANT` or
  `ZERO_IS_MOST_SIGNIFICANT`). Then every field once; every other bit is `unused`. A
  choice field needs the choice's own encoding at the same boundary.
- `constant WHEEL__WHEEL_SPEED := decoded(frame__byte, chassis_can);` takes its record type
  from its name; `encoded(WHEEL__WHEEL_SPEED, chassis_can)` gives the `byte` frame.

## 10. A complete program

With the bakery, recipe, and liner of section 1:

```lane
// legs.lane
function parsed__parsed_leg(line__log_line) {
    constant SPACE__COUNT_NI := line__log_line.find(" ");
    variable distance__kilometres_ni range ?;
    return MALFORMED__PARSED_LEG if SPACE__COUNT_NI is null;
    distance__kilometres_ni := line__log_line[first + SPACE__COUNT_NI + 1 for all].parse_integer();
    return MALFORMED__PARSED_LEG if distance__kilometres_ni is null;
    return MALFORMED__PARSED_LEG if (distance__kilometres_ni < 0)
            or (distance__kilometres_ni > LONGEST__KILOMETRES_I);
    return FOUND__PARSED_LEG(distance__kilometres_ni);
}
```

```lane
// flights.lane: lane run flights.lane
use local legs { parsed__parsed_leg };

constant LOG__LOG_LINE[4] := {
    "LHR 5570",
    "JFK 3983",
    "SFO x",
    "LAX 8",
};

procedure flights__flights_status(void) {
    variable total__kilometres_i range ? := 0;
    variable status__flights_status := OK__FLIGHTS_STATUS;
    variable total__metres_i range ?;
    start context_lines for line__log_line in LOG__LOG_LINE {
        constant LEG__PARSED_LEG := parsed__parsed_leg(line__log_line);
        start context_leg on LEG__PARSED_LEG {
            FOUND__PARSED_LEG {
                total__kilometres_i := total__kilometres_i + LEG__PARSED_LEG.distance__kilometres_i;
                leave context_leg;
            }
            MALFORMED__PARSED_LEG {
                write_error("line {line__log_line} is malformed\n");
                status__flights_status := BAD_LINE__FLIGHTS_STATUS;
                leave context_leg;
            }
        } end context_leg
        restart context_lines;
    } end context_lines
    total__metres_i := total__kilometres_i;
    write_output("{total__kilometres_i} km = {total__metres_i} m\n");
    return status__flights_status;
}
```

It prints `9561 km = 9561000 m`, writes `line SFO x is malformed` to standard error, and
exits with 1 (`BAD_LINE__FLIGHTS_STATUS`).

## 11. The ten most common errors

| Code | Wrong | Right |
|------|-------|-------|
| L0301 | `a * b + c` | `(a * b) + c` |
| L0851 | `x + 2`, `x[first + 3]` | `constant TWO__COUNT_I := 2;`, then `x + TWO__COUNT_I` |
| L0827 | `x[i]`, `x[0]`, `x[x.length - 1]` | `x[first + i]`, `x[first]`, `x[last]` |
| L0717 | `a / b` | `(a / b).round_toward_zero()` |
| L0720 | `variable n__count_i := 0;` | `variable n__count_i range ? := 0;` or `range 0 to 99` |
| L0627 | a declaration after a statement | declare at the top of the block, assign later |
| L0502 | a context can reach its end | end every path with `leave`, `restart`, or `return` |
| L0815 | `a + found__count_ni` | `return if found__count_ni is null;` first, or `on` |
| L0809 | `q.add(x);` | `q := q.add(x);` |
| L0111 | `i++;` (and L0110 `i += 1;`) | `i := i + 1;` |

Also common: L0201 (`()` is written `(void)`), L0211 (`else if` with no final `else`),
L0607 (a local reuses an outer name), L0710 (declare the unit in a recipe), L0723 (declare
the range), L0405 (a function's name needs its result's unit), L0834 (`xor` on flags).
