# Lane reference card

Lane as the stage 0 compiler accepts it today (LN-480). Every code block below passes
`lane check` (`.lane` files; a `.liner` through them); together they make one project.
`lane run f.lane [--main proc] [-- args]` runs; `lane build f.lane [-o out]` writes native
code with the same output for every checked program; `lane test` runs the tests the bakery
names. `--checks needed|all|none` says which run-time checks a build keeps: those not
proved (the default), every one (a proved one that fails is a bug in `lane`, L1090), or none
(a proven build, refused while one is unproven). `lane units` lists every conversion, of
units and between fixed point and floats. `lane explain L0301` explains a code.

The owner has decided some changes that are not built yet; the card shows the form the
compiler accepts, and the design notes list the changes in section 3.1. Short sketches
that use bare names, such as `m[key] := v;`, `grid := grid + 1__count_i;` and `x.f(a);`, show a
shape only: they are placeholders, and a real name carries its unit (L0406).

## 1. A project's files

`lane.bakery` marks the project root, where `use local` paths start. A `.recipe` declares
units, records, choices, outcomes, encodings, text types, and commands for its folder and
all below it. A `.liner` is a package's public part: constants, signatures, and the types and units
they use, which importers list (LN-664), with the encodings of its choices, which come with
the choice; no other file encodes it (LN-1161, L0280). A `.lane` file holds
`use` lines, then constants, variables, functions, and procedures.

```bakery
// lane.bakery
project flights {
    lane: "0.0.1",
}

program flights {
    main: flights__flights_status,
}

// A hole names a format as `{x:column}` (section 8).
format column {
    places: 2,
    rounding: nearest_even,
    width: 8,
}

// A program with tasks names its clock, not a main (section 11).
program sensor {
    clock: release_microseconds,
}

shared raw__rpm_i_shared {
    program: sensor,
    initial: 0,
    outside: true,
}

shared speed__rpm_i_shared {
    program: sensor,
    initial: 0,
}

task filter {
    program: sensor,
    step: filtered__rpm_i,
    initial: 0,
    every: 5__milliseconds_i,
    deadline: 5__milliseconds_i,
    budget: 50__microseconds_i,
}

task display {
    program: sensor,
    step: shown,
    every: 10__milliseconds_i,
    deadline: 10__milliseconds_i,
    budget: 50__microseconds_i,
}

// Its test program: compiled with it, its main a scenario (section 11).
program sensor_test {
    tests: sensor,
    main: fed,
}
```

```recipe
// flights.recipe
unit metres;
unit kilometres equals 1_000 * metres;
unit centimetres equals 1/100 * metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit square_metres is metres * metres;
type log_line is text[12__count_i];

record point {
    x__count_i range 0 .. 99__count_i;
    y__count_i range 0 .. 99__count_i;
}

ordered choice flights_status {
    OK__FLIGHTS_STATUS,
    BAD_LINE__FLIGHTS_STATUS,
}

encoding flights_status exit_code {
    OK__FLIGHTS_STATUS := 0,
    BAD_LINE__FLIGHTS_STATUS := 1,
}
```

```liner
// legs.liner
constant LONGEST__KILOMETRES_I := 20_000__kilometres_i;

// Public: an importer lists it as it lists a function.
outcome parsed_leg {
    FOUND__PARSED_LEG gives distance__kilometres_i range 0 .. 20_000__kilometres_i,
    MALFORMED__PARSED_LEG,
}

// The leg in a line such as "LHR 5570": a code, a space, and kilometres.
function parsed__parsed_leg(line__log_line);
```

- A recipe has one member, field, or encoding line per line. A unit is a base, a compound
  (`is`; parenthesise a chain), a conversion `equals N * unit` whose factor is an exact
  fraction (`1/100 * metres`; `metres / 100` is L0711), or a reading scale
  (`unit celsius is reading of kelvin offset 27_315/100;`).
- `use local legs { parsed__parsed_leg, parsed_leg };` imports functions, constants
  (section 3), types, and units from `legs.liner` (`common::parsing` is
  `common/parsing.liner`): every item used, nothing else, and every type or unit an
  imported item names, unless a recipe the importer reads declares it (L0849). A listed type
  may not share a name with one the importer's recipes declare (L0846). An item may take a
  new name, its only one in the file: `use local legs { parsed__parsed_leg as
  leg__parsed_leg };` renames only the part before `__`, keeping the unit and the case
  (L0260). A type may be renamed too, `{ text_span as span }`, and then the file writes the
  new name in every name whose unit is the type (`first__span`, `PARK__GEAR` for `gear_state
  as gear`), each mapped back to the type's own name before checking (L1384); a unit isn't
  renamed. A name may be qualified by its module, `legs::parsed__parsed_leg(line__text)`
  (LN-006): the path ends an imported module's path (L1381, L1382), and the item is still
  listed, by its name in the file (L1383). The body
  `legs.lane` sees the liner's constants and types (don't declare them again) and repeats
  each signature exactly, parameter names too (L0848). A dependency's `.liner` works the
  same way: `use lib geodesy::distance { great_circle__nautical_miles_q, nautical_miles };`.
- The main procedure (bakery `main:`, or `--main`; K10) is a `procedure` with `(void)`, in the file named for its program
  (`flights.lane`, L0889). It gives nothing (exit 0; no `__` part, like `declarations`:
  `report(void)` with `main: report,`; `cruise__report` reads as a result, L0409) or a
  status choice its name ends in (`flights__flights_status`). `encoding flights_status exit_code` gives
  each member its code; a failed run-time check exits 70. One program per file (LN-665):
  a second program that shares code is its own file, importing what it shares. Nothing
  calls the main procedure (L0640), so its locals are static memory: a large table is its
  local, passed down (LN-1125).
- A main procedure may take one parameter instead: a command a recipe declares, `command
  flights_command { usage_status FAILED__FLIGHTS_STATUS; option verbose__flag { short "-v";
  long "--verbose"; help "say more"; } }`, one clause per line. `procedure
  flights__flights_status(arguments__flights_command)` reads `arguments__flights_command.verbose__flag`;
  the words are read as GNU's tools read them, with usage errors, `--help`, and `--version`
  written for it, and the program writes its own with `write_usage_error("...")` (LN-198,
  L1240 to L1250, L1252 to L1256).
- A program's other starts have short names in its bakery block (LN-1107, L0895):
  `program 2026::day07 {` with `main: solve,`, `main_example: example,` and
  `test_check: check__verdict,`. `lane run day07.lane` runs `solve`, `--main check` runs
  `check__verdict`, and `lane test` runs every `test_` start in the project (or `lane test
  day07.lane`, one program's), each passing when it exits 0. A folder may be named by
  digits in a program's path (`2026`, LN-666).

## 2. Names

- A value is `description__unit` plus endings: `speed__metres_per_second_i`, `line__text`.
  Built-in units: `count` (how many), `index` (a position), `flag`, `character`, `text`, `byte`,
  `bits8` to `bits64`. `index` is a reading of `count` (R101): `first`, `last`, `find` and
  `index_of` give one; an index minus an index is a count, an index plus or minus a count is an
  index, and two indexes never add (`x[first + at__index_i]` is L0716). `first` stands anywhere:
  `at__index_i - first` is how far a position is from the start, and that count is what is
  printed: `{at__index_i}` is L0867. Run-time messages say `first + 4 is past last (first + 2)`.
  Declare every other unit in a recipe (L0710).
- A number ends in `_i` (whole: 64-bit, or 128-bit or 256-bit where its range goes beyond 64 or 128 bits), `_q` (fixed point, section 4), `_r`
  (bounded fraction, below), or `_f` (float, binary64, or binary32 by its unit's recipe). Nullable adds `_n`, always last: `best__count_i_n`,
  `found__flag_n`; on an array it marks the elements (`signals__count_i_n[729__count_i]`). A choice, record, outcome, or text type value has its
  type as its unit and no letter: `facing__heading`, `here__point`, `line__log_line`.
  Collections end in their kind: `todo__count_i_queue`, `age__log_line_to_count_i_map`.
- Every constant is `UPPER__CASE_I`, known when compiling or worked out while running;
  variables lower, a record value too (`here__point`); types lower too (`record point {`, L0906), and keywords (`true`, not `True`, L1380); members `NAME__TYPE_NAME`; contexts `context_word`, loops `loop_word`. Names
  ignore case (`SEED__COUNT_I` and `seed__count_i` clash, L0604), so a value can't take a
  function's or a member's name (L0410, L0607), and a local never reuses an outer one.
- A function's name carries its result's unit (`area__square_metres_i`, L0405), a
  procedure's only if it gives a result.
- Numbers carry their names: every number but `0` is written with its unit and letter after
  `__`, anywhere (L0311, LN-1144): `x__count_i + 1__count_i`, `range 0 .. 120__metres_i`,
  `[80__count_i]`, `x[first + 2__count_i]`. The letter says the form (L0312): `5__metres_i`
  whole, `2.5__volts_q` or `5__volts_q` fixed point (its delta from where it stands; in `*`
  and `/` it keeps its unit, its delta from its digits: `2.5__volts_q * i__amperes_q`),
  `0.5__count_f` a float, whose exponent always shows its sign, `6.022e+23__count_f`
  (`1.0e300__count_f` is L0106). `0` is bare in every form (`0`, `0.0`, `0.0f`). A named
  number is a value of its unit: `d__feet_i + 1__metres_i` is L0712, and a range's bound in
  another unit L0313. Bare: a `delta`, a recipe's unit declarations and encodings, and bit
  patterns. Other literals: text and characters (`"a"`), `true`, `false`, and `null`. A decimal
  of four or more digits is grouped by threes (`1_000`, `20_000`, a fraction `0.000_5`), three or
  fewer never (`999`); hex and binary of five or more by fours (`0xFFFF_FFFF`), four or fewer
  never (`0xFFFF`). A byte's
  literal is hex, never decimal: `constant DASH__BYTE := 0x2D;`, or a constant array's items.
  A bit pattern is never decimal (L0315, whose help writes it in hex) and has no name; one
  other than 0 and 1 is a constant's value (L0851). A raw code is a whole number in binary or hex, named:
  `constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111__kilopascals_i;` (LN-994),
  up to 2^127 - 1 (LN-1576).
- A pure number is in `count`: `0.5__count_f`, `2__count_i`. `count` scales any
  unit (`HALF__COUNT_F * width__metres_f` is metres), and a quotient of one unit is `count`
  (no `ratio`, L0710).

## 3. Declarations

```lane
use local legs { LONGEST__KILOMETRES_I };
constant LETTERS__COUNT_I := 26__count_i;
constant GREETING__TEXT := "hello";
variable trips__kilometres_i range 0 .. 20_000__kilometres_i := 0;
variable mean__count_f := 0.0f;

procedure declarations(void) {
    constant LAST__COUNT_I := LETTERS__COUNT_I - 1__count_i;
    variable total__count_i range ? := 0;
    variable here__point := point {
        x__count_i := 0,
        y__count_i := 1__count_i,
    };
    variable space__index_i_n range ?;
    variable share__count_f;
    variable line__text[80__count_i] := GREETING__TEXT;
    variable tally__count_i[LETTERS__COUNT_I] range 0 .. 1_000__count_i := { all := 0 };
    variable todo__count_i_queue[64__count_i] range 0 .. 99__count_i := {};
    variable age__log_line_to_count_i_map[16__count_i] range 0 .. 150__count_i := {};
    space__index_i_n := line__text.find(" ");
    total__count_i := tally__count_i[first] + tally__count_i[last];
    here__point.x__count_i := LAST__COUNT_I;
    todo__count_i_queue := todo__count_i_queue.add(LAST__COUNT_I);
    age__log_line_to_count_i_map := age__log_line_to_count_i_map.add("ann", LAST__COUNT_I);
    share__count_f := mean__count_f;
    trips__kilometres_i := LONGEST__KILOMETRES_I;
    return;
} end declarations;
```

- Declarations come first in every block (L0627). A local `variable` may start with no
  value, a float too (`share__count_f`), if every path assigns it before a read (L0628).
- Only whole numbers declare `range LOW .. HIGH`; a local may write `range ?` (calculated,
  or L0723). A range beyond 64 bits holds 128 bits, `range 0 ..
  170_141_183_460_469_231_731_687_303_715_884_105_727__count_i`, and one beyond 128 bits holds
  256, the widest (to 2^255 - 1; beyond is L0723 or L0106) (as does a literal or constant that
  wide, and `?` holding one); a narrower number widens to meet one, and one narrows only
  where it is stored into a narrower range, which is checked (an index, a size, or a
  built-in's argument other than `minimum`, `maximum`, `absolute_value`, `to_count`, `to_float` is L0866); narrower arithmetic stored straight into a wider name is done in its width. Whole-number parameters, results, fields, payloads, and file-level variables
  need a real range. A file-level `variable` (`trips__kilometres_i`, `mean__count_f`)
  needs a value; any procedure may assign it. Floats, flags, and constants take no range.
- An array has a size `[64]`, named dimensions `[x: 10][y: 10]`, or a choice `[gear_state]`.
  Fill it `{ all := v }` or list every item, one per line (`LOG__LOG_LINE`, section 10). An
  array indexed by a choice may start with `all := v,` and list only the members that differ.
  Text has a capacity and the characters in use, all of them data: `line__text[80__count_i] := "";`,
  `.capacity()` its capacity, `.used()` its characters; positions only inside the used part.
  Build it with holes: `t := "{t}{word__text} ";`. `row__character[5__count_i]` is a plain array, filled
  by a literal of exactly 5. A constant takes its size from its value.
- A collection starts `{}`; `q := {};` empties it. Change it by assignment only:
  `q := q.add(x);`, `q := q.without_first();`, `m := m.add(key, v);` (adds a missing key; one
  known present is L0878, one found present when it runs stops, L1027), `m[key] := v;`
  (updates a key known present, L0839). `first()`, `last()`,
  `m[key]`, `s.index_of(x)` (a position, `index`) are nullable; `s.contains(x)` is a flag. Sets and maps sort.

```lane
procedure tally(words__log_line[]) {
    variable seen__log_line_to_count_i_map[16__count_i] range 0 .. 99__count_i := {};
    start loop_words for word__log_line in words__log_line {
        start context_new if not seen__log_line_to_count_i_map.contains(word__log_line) {
            seen__log_line_to_count_i_map := seen__log_line_to_count_i_map.add(word__log_line, 0);
            leave context_new;
        } end context_new;
        seen__log_line_to_count_i_map[word__log_line] := seen__log_line_to_count_i_map[word__log_line] + 1__count_i;
        restart loop_words;
    } end loop_words;
    start loop_seen for word__log_line in seen__log_line_to_count_i_map {
        constant TIMES__COUNT_I := seen__log_line_to_count_i_map[word__log_line];
        write_output("{word__log_line}: {TIMES__COUNT_I}\n");
        restart loop_seen;
    } end loop_seen;
    return;
} end tally;
```

- `for key in m` gives a map's keys in order. A lookup `m[k]` whose key is a name, a field, or
  a literal is checked as a name is (L0815): it is present after `m.contains(k)`,
  `m[k] is not null`, or `m := m.add(k, v);`, until `m` is assigned whole, and inside a
  `for k in m` that never assigns `m` whole. A key worked out (`m[k + 1__count_i]`) goes in
  a constant first. Never `m[first + k]` (L0826): a map is indexed by its key.

## 4. Expressions

```lane
constant PARTS__COUNT_I := 3__count_i;
constant HALF__COUNT_F := 0.5__count_f;
constant CENTIS__COUNT_F := 100.0__count_f;
constant DT__SECONDS_Q delta 0.01 := 0.25__seconds_q;

function expressions__count_i(a__count_i range 0 .. 99__count_i, b__count_i range 1__count_i .. 99__count_i,
        p__flag, q__flag) range -1_000__count_i .. 1_000__count_i {
    constant SUM__COUNT_I := a__count_i + b__count_i + 1__count_i;
    constant MIXED__COUNT_I := (a__count_i * b__count_i) - SUM__COUNT_I;
    constant SHARE__COUNT_I := (a__count_i / PARTS__COUNT_I).round_toward_zero();
    constant LEFT__COUNT_I := a__count_i rem PARTS__COUNT_I;
    constant BOTH__FLAG := (a__count_i > 0) and (b__count_i > 0) and p__flag;
    return MIXED__COUNT_I if BOTH__FLAG or (p__flag and (not q__flag));
    return minimum(SHARE__COUNT_I, LEFT__COUNT_I);
} end expressions__count_i;

function clamped__metres_f(x__metres_f, limit__metres_f) {
    start context_clamp on compare(x__metres_f, limit__metres_f) {
        above {
            return limit__metres_f;
        }
        overlap, below {
            return x__metres_f;
        }
    } end context_clamp;
} end clamped__metres_f;

function hundredths__count_i(x__metres_f, area__square_metres_f)
        range -1_000_000__count_i .. 1_000_000__count_i {
    constant SIDE__METRES_F := HALF__COUNT_F * square_root(area__square_metres_f);
    constant SUM__METRES_F := x__metres_f + SIDE__METRES_F;
    return to_count((SUM__METRES_F * CENTIS__COUNT_F).round_nearest_even());
} end hundredths__count_i;

function stepped__metres_q(at__metres_q range 0.0 .. 1_000.0__metres_q delta 0.01,
        v__metres_per_second_q range -100.0__metres_per_second_q .. 100.0__metres_per_second_q delta 0.001)
        range -100.0__metres_q .. 1_100.0__metres_q delta 0.01 {
    constant MOVED__METRES_Q delta 0.01 := (v__metres_per_second_q * DT__SECONDS_Q).round_nearest_even();
    return at__metres_q + MOVED__METRES_Q;
} end stepped__metres_q;
```

- No precedence. A chain may repeat one of `+ * and or xor +% *%`, and `+` and `-` mix
  freely, read left to right: `a + b - c`, `a - b - c` is `(a - b) - c` (LN-1655). Anything
  else takes parentheses: `(a * b) - c`, `(x > 0) and p` (L0301). `/` and comparisons never
  chain: `(a / b) / c` (L0302). `not x` and `-x` apply to the one operand after them, and
  `not` beside `and` or `or` takes parentheses: `(not p) and q`, `not (p and q)` (L0301).
- Whole-number `/` names its rounding (L0717): `.round_toward_zero()`,
  `.round_toward_negative()`, `.round_toward_positive()`, `.round_away_from_zero()`, or
  `.round_nearest_even()`. `rem` and `mod` need none. Overflow stops the program.
- `+`, `-`, and comparisons need one unit on both sides; `*` and `/` combine units and
  cancel them (`(metres_per_second * seconds) / seconds` is `metres_per_second`, so a unit
  line or a filter gain needs no `ratio`); `to_count(x)` strips a unit. A whole number
  stored into another unit of its kind converts, naming its rounding if it can round
  (`K__KILOMETRES_I := d__metres_i.round_nearest_even();`). `+` never converts.
- `and` and `or` stop early. Built-ins: `minimum`, `maximum`, `absolute_value` (whole
  numbers only), `character_code`, `character_from_code`; no `clamp` (LN-734).
- Flags: `and or xor not`; never `==` or `!=` (L0838): `p__flag`, not `p__flag == true`;
  `a__flag xor b__flag` for differ, `not (a__flag xor b__flag)` for the same (LN-144).
- Bit patterns (`bits8` to `bits64`): `and or xor not`, `<< >>`
  (bits fall off), `<<% >>%` (rotate), `+% -% *%` (wrap). `to_bits32(n)` makes one from a
  count; `to_count(b)` gives the value of a bit pattern or a `byte` (not `to_bits8(byte)`).
- A wrapping range is a circle (LN-028), for headings and timers: `range 0 .. 359__degrees_i
  wrapping`, before any `delta`. On it only `+% -% *%` (onto the circle) and `== !=`;
  plain `+`, `<`, `minimum` are L1282. `shortest_difference(a, b)` is the signed shortest
  way round (-180 to 179 for 360 values); `to_plain(x)` leaves the circle (else L1283).
- A bounded fraction (`_r`, LN-066) is exact: `variable g__ratio_r range 0 .. 10__ratio_r
  denominator 1_000 := 1__ratio_r / 3__count_i;`. `+ - * /` and comparisons are exact; a store
  whose denominator may not fit names its rounding (`(a__ratio_r + b__ratio_r).round_nearest_even()`,
  else L1291), the nearest fraction inside the bound. A whole number becomes one exactly; one
  becomes a whole number by a rounding (L1292). A hole shows `7/3`. Locals, parameters and results only.
- Floats: `+ - * /`; compare only with `compare` (section 6), never `<` or `==`, so never
  `minimum` or `maximum` (L0881) or `absolute_value` (L0834): a clamp or a band is an
  `on compare` (`clamped__metres_f`). `square_root(x)` gives the root's unit (`square_metres`
  gives `metres`; a negative stops, L1110). A float meets a whole number through
  `to_float(n)` and any of the five rounding methods, which keep the unit: to scale,
  multiply by a `count` constant, round, then `to_count` (`hundredths__count_i`; else
  L0713). Stored into another scale of its unit, a float converts. Overflow and `/ 0` stop.
- A unit's floats are binary64 unless its recipe says `unit volts float 32;` (binary32; names
  stay `_f`). The widths never meet in one operation (L0899); a literal or `to_float(n)`
  takes the width it meets. Stored, binary32 widens to binary64 exactly (not straight from
  arithmetic, L0899), and binary64 narrows only as `x__metres_f.round_nearest_even()`
  (L0898). `count` floats are binary64. `lane floats` lists each literal that isn't exact
  in binary (`0.1f`) with the float it names.
- Fixed point (`_q`): a whole number of steps of its `delta` (`0.01`, `1/256`), stated
  after every `_q` range, and after a constant's name (L0303). `+ -`, comparisons,
  `minimum`, `maximum` need one delta (L0306). A product is exact and rounds where it is
  stored (`MOVED__METRES_Q`); a quotient by a `_q` value is stored whole at its
  destination's delta (L0309). Another delta or unit converts where stored, naming its
  rounding if it can round. `to_fixed(n)` makes one from a whole number; a rounding
  method stored into `_i` makes a whole number (L0308), always named, even when exact
  (L0715). Floats, in one unit (L0262): `model__volts_f := to_float(v__volts_q);` rounds
  once to nearest; `v__volts_q := to_fixed(model__volts_f).round_nearest_even();` names
  its rounding (L0715) and is the whole value stored in a `_q` name (L0261). A range
  beyond 64 bits of steps holds 128 bits. Holes show it exactly (`12.50`); no format, collection, or encoding takes one
  yet (L0310).

## 5. Arrays, views, and array operations

```lane
constant NINE__COUNT_I := 9__count_i;

procedure arrays(void) {
    variable grid__count_i[x: 4__count_i][y: 3__count_i] range 0 .. 99__count_i := { all := 1__count_i };
    variable capped__count_i[4__count_i] range 0 .. 99__count_i := { all := 0 };
    constant COLUMNS__COUNT_I := grid__count_i.x.capacity();
    variable nines__count_i range ?;
    grid__count_i := grid__count_i + 1__count_i;
    grid__count_i[x: first + 1__count_i][y: last] := NINE__COUNT_I;
    capped__count_i := grid__count_i[y: last];
    nines__count_i := grid__count_i.count_of(NINE__COUNT_I);
    write_output("{nines__count_i} nines in {COLUMNS__COUNT_I} columns\n");
    write_output("{capped__count_i[first + 1__count_i .. last].sum()}\n");
    return;
} end arrays;
```

- An index starts at an anchor: `x[first]`, `x[first + i]`, `x[last]`, `x[last - 1__count_i]`, or a
  position held in an `index` value, `x[at__index_i]`, `x[at__index_i + 1__count_i]`, `x[at__index_i .. last]`;
  `x[i]`, `x[0]`, `x[x.capacity() - 1]` are errors (L0827). A term with its own operator takes
  parentheses: `x[first + (i * WIDTH__COUNT_I)]`. An index out of range stops the program.
- An index of two or more dimensions names the ones it fixes or narrows, one bracket each, in any order:
  `grid[x: first][y: last]` is `grid[y: last][x: first]`; a dimension not named is whole, so `grid[x: first]`
  is a row and `grid[y: last]` a column, and `all` is never written in an index (L0823; LN-1656, LN-2600).
  `grid.x.capacity()` is one dimension's length. A view is a window, read and written in place,
  from its first position to its last, both included (LN-010):
  `t[first + i .. first + i + LENGTH__COUNT_I - 1__count_i]`, `t[first + i .. last]` (to the end), or
  a column, `grid[y: first + i]`. An empty view ends one before it starts (L0232). It passes to a `name[]` parameter (a whole-number one
  declares a range: `row__count_i[] range 0 .. 9__count_i`; never `frame__byte[8__count_i]`, L0413).
  A constant in a block may hold one: `constant LINE__TEXT := t[first + i .. last];`, the view
  as it was when declared, copied only if the block writes `t` later (LN-1103).
- Operators work element by element on arrays of one shape, a single value spread:
  `grid := grid + 1__count_i;`. `==` compares whole arrays. Reductions: `.sum()`, `.count_of(v)`,
  `.all_of(v)`, `.any_of(v)`, `.minimum()`, `.maximum()` (nullable unless the length is
  known above 0). `.each(f, extra...)` applies the function `f` to every element.

## 6. Control, nullable values, and outcomes

```lane
constant ROUNDS__COUNT_I := 10__count_i;

procedure control(input__text[], raw__count_i range 0 .. 1_000__count_i) {
    constant NUMBER__COUNT_I_N := input__text.parse_integer();
    variable speed__count_i range 0 .. 120__count_i;
    variable i__count_i range 0 .. 100__count_i := 0;
    -- invariant i__count_i <= ROUNDS__COUNT_I;
    start loop_count if loop_count.restarts() < ROUNDS__COUNT_I {
        -- decreases ROUNDS__COUNT_I - loop_count.restarts();
        i__count_i := i__count_i + 1__count_i;
        restart loop_count;
    } end loop_count;
    start loop_walk for symbol__character in input__text {
        leave loop_walk if symbol__character == "#";
        start context_kind if symbol__character == "(" {
            write_output("open\n");
            leave context_kind;
        } else {
            // other characters are ignored
            leave context_kind;
        } end context_kind;
        restart loop_walk;
    } end loop_walk;
    start context_number on NUMBER__COUNT_I_N {
        null {
            write_output("no number\n");
            leave context_number;
        }
        not null {
            write_output("{NUMBER__COUNT_I_N} after {i__count_i} rounds\n");
            leave context_number;
        }
    } end context_number;
    start context_narrow on narrow(raw__count_i to speed__count_i) {
        FITS__NARROWED {
            write_output("{speed__count_i} fits\n");
            leave context_narrow;
        }
        TOO_LOW__NARROWED, TOO_HIGH__NARROWED {
            leave context_narrow;
        }
    } end context_narrow;
    return;
} end control;
```

- `start context_x ... end context_x;` is the only block, branch, and loop: `{ }` (runs
  once), `if a { } else if b { } else { }` (an `if` with no `else` skips to the end when
  false), `for item__unit in array { }`, `on value { }` (never outside a context, L0201),
  or `on compare(a, b) { }`, whose arms `above`, `overlap` (equal), `below` appear once.
- Every path through a context ends in `leave context_x;`, `restart loop_x;` (run it
  again: `if` is tested again, `for` takes the next item), or `return` (L0502). A for-each,
  and a context a `restart` names, is a loop, named `loop_x`; any other is `context_x`
  (L0307). A for-each that never restarts reads one item (L0918, a warning).
  Any enclosing context may be named; when every path returns, nothing follows (L0508).
  There is no bare `if`, `while`, or `for`.
- Guards: `leave context_x if c;`, `restart loop_x if c;`, `return if c;`,
  `return v if c;`. An `else if` chain ends in `else` (L0211); an `else` that only exits
  says why in a comment (L0210). `loop_x.restarts()` counts passes from 0 (the index in
  a `for`), so `N` passes is `if loop_x.restarts() < N`. A condition, or a part of an
  `and` or `or`, the checker proves always true or always false where it is tested is
  dead code, an error (L0728): `(i rem C) != C`, `i > 20` when `i` is 0 to 9, `n == n`.
- `on narrow(raw to dest)` checks an outside value into a smaller range: `dest` is a local
  with a range and no `-- invariant`. `FITS__NARROWED` runs with `dest` set; the other
  two arms run otherwise (L0950 to L0954).
- A nullable value is used only where it is known present (L0815): in `on`'s `not null`
  branch, in `if x is not null` (and later arms after `if x is null`), after
  `return if x is null;` (`legs.lane`), after a store of a present value, and after a
  context every path out of which knows it, where a nullable choice's `on` lists members
  (section 9). There is no `??` (L0825): give a default with
  `start context_d if x is null { x := 0; leave context_d; } end context_d;`. Test
  `x is null`, never `== null` or `x not null`. A plain hole shows a null number as `null`.
- A choice compares with `==` and `!=`. One declared `ordered choice` (`flights_status`,
  best first) also takes `<`, `<=`, `>`, `>=`, `minimum` and `maximum`, by the order its
  members are listed: `maximum(status__flights_status, BAD_LINE__FLIGHTS_STATUS)` (L0810).
- `on` over a choice or an outcome names every member exactly once, with no `else`;
  members may share a branch. An outcome is built `FOUND__PARSED_LEG(d)` or
  `MALFORMED__PARSED_LEG`, and its payload is read only in its own member's branch.
  A payload may be a collection with its capacity, `RANGES__PARSED_RANGES gives
  ranges__ip_range_set[1000],`: building copies it in (LN-1105).

## 7. Functions and procedures

```lane
constant MAX__METRES_I := 1_000__metres_i;

function clamped__metres_i(d__metres_i range -5_000__metres_i .. 5_000__metres_i) range 0 .. 1_000__metres_i
-- requires d__metres_i > -MAX__METRES_I;
-- ensures clamped__metres_i <= MAX__METRES_I;
-- derives clamped__metres_i from (d__metres_i);
{
    return minimum(maximum(d__metres_i, 0), MAX__METRES_I);
} end clamped__metres_i;
```

- **Proof lines** start with `-- ` and end at `;`. After a signature: `requires`, `ensures`,
  `derives r from (a, b)` (`void`: no inputs). First in a loop block: `decreases` (shrinks
  at each `restart`) and `invariant` (also after a variable's declaration). Development
  builds check them as they run; `--checks none` builds only if each is proved. A `requires` not
  shown at a call is an error (L0909): guard the call, or repeat it in your `requires`. A
  loop with no `for`, `restarts() < N`, or counter needs `decreases` (L0955).
- Every function and procedure ends `} end name;`, its own name, as a context does
  (L0220; another name is L0404). The VS Code extension writes it when you type the `{`.
- A **function** is pure: no input, output, or procedure calls (L0622), and its name
  stands for its result in `ensures`. A **procedure** may read and write. One that gives a
  result has a unit in its name, and its call is the whole value of a declaration, an
  assignment, or a `return` (L0630); one that gives nothing is a statement:
  `declarations();`. Drop a result: `null := f(x);`.
- Parameters are read-only; `(void)` for none. Arrays are `name[]` or `grid__count_i[x:][y:]`.
  A copy to change takes the parameter's shape, `variable copy__count_i[same as xs__count_i]
  range ? := xs__count_i;`, its storage the most `-- requires xs__count_i.capacity() <=
  MAX__COUNT_I;` states (L0868, L0869); a fixed size needs `== N` there (L0877). Every path ends in `return`, procedures too (`return;`, L0504). Use every result (L0612).
- `x.f(a)` means `f(x, a)`: `y__metres_f := y__metres_f.clamped__metres_f(LIMIT__METRES_F);`.
  There is no statement `x.f(a);` (L0809). No overloading or lambdas.
- A routine may recurse, directly or through others, with `-- recursion <= N;` (at most
  `N` calls below the first, one depth per cycle) and `-- decreases e;` (at least 0,
  smaller at each recursive call) after its signature (L0619, L0940). A list compares in
  order: `-- decreases m__count_i, n__count_i;` (each call makes `m` smaller, or keeps it
  and makes `n` smaller); every routine of a cycle states as many (L0999). A proven build
  shows `N` covers a list's start: `(H1 + 1) * ... * (Hk + 1) - 1`, each `H` an item's
  largest value at any call, 4 * 1001 - 1 = 4003 for `m` up to 3 and `n` up to 1000
  (LN-989).
- A record literal names every field once, one per line (section 3). `.` reads and
  assigns fields; `==` and `!=` compare records field by field.

## 8. Text, output, input, and exit codes

```lane
constant CAPACITY__COUNT_I := 20_000__count_i;
constant SPEED__METRES_PER_SECOND_F := 12.345__metres_per_second_f;

procedure io__flights_status(void) {
    variable input__text[CAPACITY__COUNT_I] := read_file("input.txt");
    variable read__read_result := read_chunk(standard_input());
    constant SIZE__COUNT_I := input__text.used();
    constant DASH__BYTE := 0x2D;
    write_output("{SIZE__COUNT_I} characters, {{in braces}}\n");
    write_output("speed {SPEED__METRES_PER_SECOND_F:column}\n");
    write_output(DASH__BYTE);
    // Copy standard input to standard output, a chunk at a time.
    start loop_read on read__read_result {
        DATA__READ_RESULT {
            write_output(read__read_result.data__byte[first .. first + read__read_result.size__count_i - 1__count_i]);
            read__read_result := read_chunk(standard_input());
            restart loop_read;
        }
        ENDED__READ_RESULT {
            leave loop_read;
        }
        FAILED__READ_RESULT {
            return BAD_LINE__FLIGHTS_STATUS;
        }
    } end loop_read;
    return OK__FLIGHTS_STATUS;
} end io__flights_status;
```

- A hole `{name}`, `{record.field}`, an element `{grid__character[first + k]}`, or a
  function's call `{total__count_i(xs__count_i)}` (LN-1240) shows a whole number, a
  character, text (its characters in use), a character array (all of them: how it
  becomes text), or a fixed-point value (exact: `12.50`). A float
  always names a format with `places` and `rounding` (L0860): `{x__metres_f:column}`
  (`0.1f` exactly is 55 digits). No operator outside a hole's brackets and no text
  literal in it (L0115): compute a constant first. Flags, choices, and bytes have no form
  yet (L0860, L0341): show a byte as `to_count(b)`,
  named, with a `base: 16, digits: 2` format. `{{` and `}}` write braces.
- `{x:column}` shows `x` with a bakery format (section 1; L0340). Keys, all optional:
  `base` (2, 8, 10, 16), `places` (digits after the point), `rounding` (one of the five;
  required when `places` cuts digits, L0342), `grouped` (`_` from five digits, LN-1430),
  `separator` (with `grouped`: `","`, `"'"`, or `" "` instead of `_`; base 10, never `"."`),
  `width`, `align` (`left` or `right`), `sign` (`negative` or `always`), `digits` (least
  digits, zero-filled), `unit` (a whole number converted first, L0343). Text and characters take
  only `width` and `align` (L0341). Rounding is exact, the same on every engine.
- `write_output(x)` and `write_error(x)` write text, a character, or bytes, exactly as
  given: add `\n` yourself. A number goes in a hole, `write_output("{n__count_i}")` (L0250). There is no `print`. A long text is adjacent
  literals, one per line. Escapes: `\\ \" \n \t \r \a \b \e \f \v`.
- Only procedures read input (L0622, LN-015): a function takes what was read as a parameter.
  `read_file("f.txt")` (a file next to the program, as text), `file_length(path)`,
  `argument_count()`, `argument(k)` (bytes), `open_file(path)`, `create_file(path)`,
  `append_file(path)` (an `open_result`: `OPENED__OPEN_RESULT` with `.file__count_i`, or
  `FAILED__OPEN_RESULT`), `read_chunk(f)` (above), `write_file(f, bytes)`, `close_file(f)`.
- Text: `t.find(x)`, `t.find_last(x)` give a position (`__index_i_n`), `t.starts_with(x)` a flag,
  `t.parse_integer()` a `_i_n`; `t[first + i]` is a character.
- Patterns (POSIX, leftmost-longest, never backtracking): `t.find_basic("\\([a-z]*\\)=")`,
  `t.find_extended("[0-9]{{2,}}")` give a `pattern_match_n` (`.at__index_i`, `.length__count_i`,
  `.groups__pattern_span_n[9]`); the pattern is a literal or constant, checked when compiling
  (L1220); a back-reference needs `t.find_backtracking_basic(P, 10_000__count_i)`, a
  `backtracked_match` outcome with `BUDGET_SPENT__BACKTRACKED_MATCH` (L1221).
  `t.matches_basic(P)`, `t.matches_extended(P)` give a flag. A pattern known only when running:
  `compile_extended(argument(1))` (or `compile_basic`, `compile_backtracking_basic`, ...) gives a
  `pattern_result` (`COMPILED__PATTERN_RESULT` with `.compiled__compiled_pattern`, or
  `MALFORMED__PATTERN_RESULT` with `.error__pattern_error` and `.error_at__index_i`); then
  `t.find_compiled(p)`, `t.matches_compiled(p)`, `t.find_backtracking_compiled(p, BUDGET)`,
  on text or bytes; `t.find_compiled_from(p, AT__INDEX_I)` and
  `t.find_backtracking_compiled_from(p, BUDGET, AT__INDEX_I)` start at `AT` (up to one past
  `last`, else L1062), where `^` doesn't match; `t.find_compiled_within(p, AT__INDEX_I,
  END__INDEX_I)` (and `find_backtracking_compiled_within(p, BUDGET, AT, END)`) also end by
  `END` (from `AT` to one past `last`, else L1063), where `$` doesn't match unless `END` is
  `t`'s end. `compile_basic_ignoring_case(p)` (and
  `compile_extended_ignoring_case`, `compile_backtracking_basic_ignoring_case`, ...) compile
  so a letter, a bracket expression and a back-reference match either case.

## 9. Bit encodings

```recipe
unit revolutions_per_minute;
unit quarter_revolutions_per_minute equals 1/4 * revolutions_per_minute;
unit celsius_difference;
unit kilopascals;

choice gear_state {
    PARK__GEAR_STATE,
    DRIVE__GEAR_STATE,
    REVERSE__GEAR_STATE,
}

record engine_frame {
    speed__quarter_revolutions_per_minute_i range 0 .. 65_535__quarter_revolutions_per_minute_i;
    coolant__celsius_difference_i range -88__celsius_difference_i .. 167__celsius_difference_i;
    gear__gear_state_n;
    oil__kilopascals_i range 0 .. 4_095__kilopascals_i;
}

encoding gear_state engine_can {
    PARK__GEAR_STATE := 0b00,
    DRIVE__GEAR_STATE := 0b01,
    REVERSE__GEAR_STATE := 0b10,
    null := 0b11,
}

encoding engine_frame engine_can {
    byte[6],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    speed__quarter_revolutions_per_minute_i := bits[first .. first + 15],
    coolant__celsius_difference_i := bits[first + 16 .. first + 23] TWOS_COMPLEMENT__SIGNEDNESS offset 40,
    gear__gear_state_n := bits[first + 24 .. first + 25],
    oil__kilopascals_i := bits[first + 26 .. first + 37],
    unused := bits[first + 38 .. last],
}
```

- An encoding starts with its frame `byte[N]`, its byte order, and its bit numbering. Pair
  them: Intel (DBC `@1`) is `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT`
  (`bits[first + k .. first + k + n - 1]` counts from each byte's low bit); Motorola (DBC `@0`) is
  `MOST_SIGNIFICANT_FIRST` with `ZERO_IS_MOST_SIGNIFICANT` (from byte 0's top bit; a DBC
  start bit `s` is position `((8 * (s / 8)) + 7) - (s mod 8)`). A mixed pair warns (L0321) and
  reads wrong values.
- Every bit is in one field or an `unused := bits[...]` line (L0891), and every field of
  the record has one line (L0893). A run's range must be exactly what its bits hold
  (L0892). A negative range adds `TWOS_COMPLEMENT__SIGNEDNESS` after the bits; `offset N`
  after that is what a raw 0 stands for (value = raw + N: `-128 to 127` with `offset 40`
  holds `-88 to 167`). The scale is the field's unit (`quarter_...`), converted when stored.
- A choice field uses an `encoding` of the choice with the frame's name, one code per
  member, written in binary (or hex), never decimal (L0837): `PARK__GEAR_STATE := 0b00,`.
  A raw value with no member needs a nullable field (`_n`) and a `null := 0b11,` line. An
  `exit_code` is a status number, in decimal; bit positions, lengths, `byte[N]`, and
  `offset` are decimal too.
- A number field has no `null` code (LN-647; a `_i_n` field is L0892). A code the sender
  reserves for "not available" (DBC's top code, 0xFFF in 12 bits) is a value of a plain
  field whose range is all its bits hold (`0 to 4095`); the program compares it with the
  code and gives its own nullable its value (`oil__kilopascals_i_n`, below).
- `constant FRAME__ENGINE_FRAME := decoded(frame__byte, engine_can);` takes its record type
  from its name; `encoded(FRAME__ENGINE_FRAME, engine_can)` gives the `byte` frame, with
  every `unused` bit 0. A `_n` choice field, known present, is acted on by its members:

```lane
function reversing__flag(frame__engine_frame) {
    return false if frame__engine_frame.gear__gear_state_n is null;
    start context_gear on frame__engine_frame.gear__gear_state_n {
        PARK__GEAR_STATE, DRIVE__GEAR_STATE {
            return false;
        }
        REVERSE__GEAR_STATE {
            return true;
        }
    } end context_gear;
} end reversing__flag;

// The sender's code for "not available".
// A whole number may be written in binary or hex as its constant's
// whole value (LN-994).
constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111__kilopascals_i;

function oil__kilopascals_i_n(frame__engine_frame) range 0 .. 4_094__kilopascals_i {
    return null if frame__engine_frame.oil__kilopascals_i
            == OIL_NOT_AVAILABLE__KILOPASCALS_I;
    return frame__engine_frame.oil__kilopascals_i;
} end oil__kilopascals_i_n;
```

## 10. A complete program, with the files of section 1

```lane
// legs.lane
function parsed__parsed_leg(line__log_line) {
    constant SPACE__INDEX_I_N := line__log_line.find(" ");
    variable distance__kilometres_i_n range ?;
    return MALFORMED__PARSED_LEG if SPACE__INDEX_I_N is null;
    distance__kilometres_i_n := line__log_line[SPACE__INDEX_I_N + 1__count_i .. last].parse_integer();
    return MALFORMED__PARSED_LEG if distance__kilometres_i_n is null;
    return MALFORMED__PARSED_LEG if (distance__kilometres_i_n < 0)
            or (distance__kilometres_i_n > LONGEST__KILOMETRES_I);
    return FOUND__PARSED_LEG(distance__kilometres_i_n);
} end parsed__parsed_leg;
```

```lane
// flights.lane: lane run flights.lane
use local legs { parsed__parsed_leg, parsed_leg };

constant LOG__LOG_LINE[4__count_i] := {
    "LHR 5570",
    "JFK 3983",
    "SFO x",
    "LAX 8",
};

procedure flights__flights_status(void) {
    variable total__kilometres_i range ? := 0;
    variable status__flights_status := OK__FLIGHTS_STATUS;
    variable total__metres_i range ?;
    start loop_lines for line__log_line in LOG__LOG_LINE {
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
        } end context_leg;
        restart loop_lines;
    } end loop_lines;
    total__metres_i := total__kilometres_i;
    write_output("{total__kilometres_i} km = {total__metres_i} m\n");
    return status__flights_status;
} end flights__flights_status;
```

It prints `9561 km = 9561000 m`, writes `line SFO x is malformed` to standard error, and
exits with 1 (`BAD_LINE__FLIGHTS_STATUS`).

## 11. Tasks

A task is a step: one procedure that takes the task's old state and gives the new one,
called once per release (LN-500). The bakery declares the tasks, their times (a time
is a named number, `every: 10__milliseconds_i,`, converted exactly to the `clock`, L0314),
and their connections:
`shared` values (one writer, the latest value) and `channel`s (a queue, one receiver).
Each block names its program (`program: sensor,`), so a project may hold several programs
with tasks (LN-1261). A step's connections are its parameters, named as the bakery names
them.

```recipe
// sensor.recipe
unit microseconds;
unit milliseconds equals 1_000 * microseconds;
unit release_microseconds is reading of microseconds;
unit rpm;
```

```lane
// sensor.lane: lane run sensor_test.lane runs it
constant HALVES__COUNT_I := 2__count_i;

procedure filtered__rpm_i(old__rpm_i range 0 .. 9_000__rpm_i,
        raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) range 0 .. 9_000__rpm_i {
    constant MEAN__RPM_I := ((old__rpm_i + latest(raw__rpm_i_shared)) / HALVES__COUNT_I).round_toward_zero();
    publish(speed__rpm_i_shared, MEAN__RPM_I);
    return MEAN__RPM_I;
} end filtered__rpm_i;

procedure shown(speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    constant NOW__RELEASE_MICROSECONDS_I := release_time();
    constant SPEED__RPM_I := latest(speed__rpm_i_shared);
    write_output("{NOW__RELEASE_MICROSECONDS_I} us: {SPEED__RPM_I} rpm\n");
    return;
} end shown;
```

```lane
// sensor_test.lane: the scenario, the world outside the program
constant IDLE__RPM_I := 700__rpm_i;
constant END__RELEASE_MICROSECONDS_I := 20_000__release_microseconds_i;

procedure fed(raw__rpm_i_shared range 0 .. 9_000__rpm_i,
        speed__rpm_i_shared range 0 .. 9_000__rpm_i) {
    watch(speed__rpm_i_shared);
    publish(raw__rpm_i_shared, IDLE__RPM_I);
    run_until(END__RELEASE_MICROSECONDS_I);
    return;
} end fed;
```

- `latest(x_shared)` reads a shared value as it was at the job's release; `publish(x_shared,
  v);` is seen at the job's deadline (LN-503). `send(c_channel, item);` delivers at once; a
  full channel drops its oldest item, and `c_channel.dropped()` counts them (LN-504);
  `received(c_channel)` takes the oldest item or gives `null`. `release_time()` and
  `clock_time()` give the time in the clock's unit (LN-509).
- A connection is not a value: never stored, returned, compared, or given to a function
  (L0854). One writer per shared value, one receiver per channel (L0856); nothing read and
  never written, unless `outside: true` (L0857); ranges agree on every step (L0858).
- A `link demand {` block joins two programs' connections of one name (LN-1360): `from:
  ecus::brake::demand__percent_i_shared,`, `to: ecus::engine::demand__percent_i_shared,`
  (or `to: outside,`), `latency: 2__milliseconds_i,`. Both ends agree in range (L1361); a
  test program runs the other end beside the one it tests with `with: ecus::brake,` (L1363).
- Priorities come from deadlines, the shorter first, interrupts above tasks (LN-506); of
  two with one deadline, `above: display,` in the first one's block says which (L1270).
  A test program (`tests: sensor,` and `main: fed,`) is compiled with the program it
  tests, and its scenario drives the tasks in logical time (LN-1265): it publishes or
  sends at once to `outside` connections only, `run_until(t)` runs every instant before
  `t` (a reading of the clock), `raise(EDGE__TASK_PART);` raises an interrupt,
  `overrun(FILTER__TASK_PART);` stops the task's next job at its budget, and
  `watch(c);` writes each value `c` takes; only the test program's file calls these
  (L0865). `lane run sensor_test.lane` runs it; `lane build sensor_test.lane` builds it
  with Oven, Lane's kernel, whose executable writes the same (LN-511), and `--real-time`
  paces it by the host's clock, a job past its budget written as a fault (LN-2248).
- Registers (design notes 11.3): `lane import svd chip.svd` writes the chip's target file and
  its records' recipe; the program block says `target: ecu,`, that target `chip:
  "chip.target",`, and a `device control__timer1_control_device {` block wires one
  register to the step parameter of that name. `read_device(d)` is one access giving the
  read record, the whole value of a declaration (L1264); `write_device(d, r);` takes the
  whole write record, every field named (L0806, L1264). One task per register, unless the
  target marks it `set_and_clear` (L1265). On the VM a device is a word starting at its
  reset value, and a scenario plays the device.
- A `health monitor {` block (`step`, `initial`, `capacity`, `separation__`, `deadline__`,
  `budget__`) declares the health step, released by each fault: a job stopped at its
  budget, a channel's first drop, an interrupt raised again too soon. Its step takes a
  `task_fault` (LN-508), whose `source__task_part` names the task or channel: `FILTER__TASK_PART`
  (LN-1301).
- `lane timing sensor.lane` gives each function's WCET in cycles, each step's against its
  budget (L0874), and each task's response time against its deadline (L0873). A `target`
  block gives the core: `cycles_per__microseconds: 100,`, `cost_div: 40,` (LN-510), and
  may hold a function to a time on it, `budget_filtered__rpm_i: 50__microseconds_i,`
  (L1436 if its WCET is longer, LN-1315).
  `lane check` reports a step with no WCET bound (L0875), and `lane build --checks none`
  refuses all three (LN-1310).

## 12. Common mistakes

| Code | Wrong | Right |
|------|-------|-------|
| L0311 | `x + 2`, `x[first + 3__count_i]`, `* 100.0f` | `x + 2__count_i`, `x[first + 3__count_i]`, `* 100.0__count_f` |
| L0301 | `a * b + c`, `m * s / v` | `(a * b) + c`, `(m * s) / v` |
| L0410, L0607 | a value named like a function, a member, or an outer name (`error` and `error__...`) | rename one: `tracking_error__...`; `FIRST_GUESS__...` for a constant |
| L0713 | `(t * 100.0f).round_nearest_even()` stored as `count` | multiply by a `count` constant, round, `to_count(...)` |
| L0881, L0834 | `minimum`, `maximum`, `absolute_value` of floats | `on compare(a, b)` clamp or band (section 4) |
| L0627 | a declaration after a statement | declare at the top of the block, assign later |
| L0502, L0508, L0201 | a context can reach its end; a `return` after one that can't; `on` outside `start` | end every path with `leave`, `restart`, or `return`; delete code after; wrap `on` |
| L0409, L0506 | main procedure `cruise__report(void)` that gives nothing | `report(void)` and `main: report,`, or `cruise__cruise_status` |
| L0848 | liner parameter names differ from the body | repeat the signature exactly in both |
| L0720, L0723 | `variable n__count_i := 0;` | `range ? := 0` or `range 0 .. 99__count_i` |
| L0827 | `x[i]`, `x[0]`, `x[x.capacity() - 1]` | `x[first + i]`, `x[first]`, `x[last]` |
| L0240, L0241 | `x.length`, `t.size()` | `x.capacity()`, `t.used()` |
| L0245, L0244 | `line__text[80__count_i] := { all := " " };`, `row__character[5__count_i] := "ab";` | `line__text[80__count_i] := "";`, `row__character[5__count_i] := "ab   ";` |
| L0247, L0246 | text from a character array; `t[t.used() - 1]` | `t := "{row__character}";`; `t[last]` |
| L0815 | `a + found__count_i_n` | `return if found__count_i_n is null;`, or `on` |
| L0825, L0814 | `x ?? 0`, `if x not null` | a context that stores the default when `x is null`; `x is not null` |
| L0826 | `m[first + k]` on a map | `m[k]`, checked (L0815) |
| L0414 | two contexts named `context_read` in one procedure | `context_read_rows`, `context_read_columns` |
| L0219 | `} end loop_walk` | `} end loop_walk;` |
| L0220, L0404 | a routine ending in `}`, or `} end other;` | `} end solve;`, its own name |
| L0221 | `grid[x: first, y: last]`, dimensions in one bracket | `grid[x: first][y: last]`, one bracket each |
| L0413, L0504 | `frame__byte[8__count_i]` parameter; a procedure with no `return;` | `frame__byte[]`; end with `return;` |
| L0802, L0710 | `type`, `unit` in a `.lane` file; an undeclared unit | declare in a `.recipe` |
| L0891 to L0893 | encoding leaves bits, a range, or a choice unmatched | `unused`, `TWOS_COMPLEMENT__SIGNEDNESS`, `null := 0b11,` (section 9) |
| L0837 | `PARK__GEAR_STATE := 0,` at a bus | `PARK__GEAR_STATE := 0b00,` (an `exit_code` stays decimal) |
