# Proposal: text, formatting, and how a program starts

Status: **proposal for the owner to review**, 2026-11-20. Its decisions
(LN-230 to LN-248) are made: the holes, the formats, and the text type are
built (the text type as LN-234 decided it: with holes, not `add`, and
with `.capacity()` and `.used()`, LN-006). Where an example gives a start
procedure a `__count_i` status (`head_status__count_i`), a status is now a
choice the program declares (R122). The decisions it asked for are at the end, and each one
has an entry in the [findings register](../findings.md) (LN-230 to
LN-248).

It answers these findings:
- text and character arrays: LN-195, LN-189, LN-113, LN-128, LN-193,
  LN-205, LN-212;
- formatting: LN-196 (and LN-137);
- starting a program and its exit status: LN-197, LN-164;
- command-line arguments: LN-198, LN-163, LN-185;
- the rest of the process interface: LN-165 to LN-170, LN-201.

How to read it. Each section says what Lane does today, how two or three
other languages do the same thing, what Lane should take or reject and
why (in terms of Lane's rules), and gives worked examples. The examples
follow today's rules (names with units, anchored positions, declarations
first, ranges, no number literals in expressions except 0 and 1,
outcomes handled with `on`) plus the features this document proposes.
Where an example uses a proposed feature, the text says so.

Rules used throughout: R5 (static memory), R21 (text today), R26
(imports), R37 (functions and procedures), R38 (outcomes), R45 (the
start), R58 (`.length` and `.size()`), R82 (nullable values), R84
(views), R85 (method calls), R93 (reserved keywords), R96 (built-in
types), R97 (declarations first), R99 (anchored positions), R100 (no
dead code, validate at entry), R105 (digit grouping), R108 (named
numbers), R109 (constants sized by their value), R112 (declare now,
assign later), R115 (certified builds).

---

## 1. Text and character arrays (LN-195, LN-189, LN-205)

### 1.1 Today

Text is a fixed-length array of 7-bit ASCII characters, padded with
spaces (R21). That one choice causes several problems:
- `.size()` must scan back from the end to find the last non-space, so
  it costs N each time (LN-113: reading it once made 2016 day 24 19 to
  45 times faster).
- A trailing space can't be data. `"ab" == "ab "` is true, and `find`
  drops a pattern's trailing spaces silently (LN-128: `find(" a ")` also
  matches `" and"`).
- `name__text_n[20]` is one nullable text, but `xs__count_i_n[8]` is an
  array of nullable numbers: one suffix, two meanings (LN-193).
- Grids and buffers that are really arrays of characters (a keypad, a
  row of lights) are written as text, so their padding rules apply where
  nobody wants them.

### 1.2 Two kinds of value

The proposal splits today's text in two.

- **A character array** (`row__character[5]`) is an ordinary array (10.1).
  It is fully initialized. Spaces mean nothing special. It has a
  `.length` and no `.size()`. It compares only with an array or view of
  the same length.
- **Text** (`line__text[80]`) is its own type: a capacity, declared in
  brackets, and a stored current length. It has a `.length` (the
  capacity) and a `.size()` (the characters in use), exactly as a
  collection has (R58, R92). The length field is as wide as the capacity
  needs, so there is no 255 limit. Every character in use is data,
  spaces included.

Elsewhere:
- **C** uses a `char` array ended by a NUL byte. The length is found by
  scanning (`strlen`), and a missing NUL overruns the array.
- **Pascal**'s `ShortString` keeps the length in the first byte, so text
  holds at most 255 characters.
- **Ada** has both kinds: `String` is a plain array of `Character` with
  fixed bounds, and `Ada.Strings.Bounded` gives a text with a fixed
  capacity and a stored current length, with no heap.
- **Rust** separates `[u8; N]` (an array) from `String` (heap, with a
  length). For embedded work, `heapless::String<N>` stores a length and
  `N` bytes, with no heap. **Zig** has `std.BoundedArray(u8, N)`, the
  same shape.
- **Fortran** and **COBOL** pad with blanks, as Lane does today, and
  compare `'ab'` equal to `'ab '`.

Lane takes Ada's split and the `heapless` layout: an array for fixed
data, a bounded text for words and lines. It rejects C's terminator (a
scan and an overrun) and Pascal's 255 limit. It drops the Fortran
padding rule, which is what makes trailing spaces vanish today.

### 1.3 Literals and their sizes

A text literal is text whose capacity and size are its number of
characters. A constant takes its capacity from its value (R109):

```
constant GREETING__TEXT := "hello";
variable line__text[80] := "";
variable name__text[20] := GREETING__TEXT;
```

`GREETING__TEXT` has capacity 5 and size 5. `line__text` has capacity 80
and size 0. `name__text` has capacity 20 and size 5. `""` is the empty
text, of size 0; today it is a text of spaces.

A 1-character literal is still a character where a character is wanted
(`symbol__character == "("`), and a text of one where text is wanted.

A literal may initialize a character array only when it has exactly the
array's length, because the array must be fully initialized:

```
variable row__character[5] := "12345";
variable blank__character[5] := { all := " " };
```

`variable row__character[5] := "123";` is an error: "`"123"` has 3
characters; `row__character` holds exactly 5". There is no padding to
fill the gap.

Elsewhere: C makes `"abc"` a `char[4]` (with the NUL), Rust makes it a
`&str` of length 3, Ada makes it a `String (1 .. 3)`, and Zig a
`*const [3:0]u8`. Lane's literal is like Ada's and Rust's: its length is
its characters.

### 1.4 Assigning a longer text

Text never shrinks silently. Assigning text to a destination of smaller
capacity has three cases:

1. **The size is known when compiling** (a literal, a constant, a view
   with a constant length). Too long is a compile error: "`"abc"` has 3
   characters; a `wire_name` holds 2".
2. **The size is known only when the program runs.** The compiler must
   prove that it fits. `.size()` has an interval, like a whole number
   (5.2): `0 to capacity`. A guard or a condition narrows it, as
   `if i < 10` narrows `i`. A store the compiler proves is fine.
3. **Not proved.** A development build checks it while running and stops
   with L1011 if it doesn't fit, as today. A certified build
   (`--proven`, R115) refuses to build and lists the store.

Example (a recipe declares `type wire_name is text[2];`):

```
// The wire named at the start of the line, before its first space, or
// null if the line has no space or the name is longer than a wire name.
function wire__wire_name_n(line__text[]) {
    variable wire__wire_name := "";
    constant SPACE__COUNT_I_N := line__text.find(" ");
    return null if SPACE__COUNT_I_N is null;
    return null if SPACE__COUNT_I_N > wire__wire_name.length;
    wire__wire_name := line__text[first .. first + (SPACE__COUNT_I_N - 1)];
    return wire__wire_name;
}
```

After the second guard, the view's length is at most 2, so the store is
proved and has no check.

The owner asked whether the too-long case should be an outcome. Lane's
outcomes carry a payload of one declared type, and the payload here
would be a text of the destination's capacity, which differs at every
store. That needs a generic outcome, which R16 rules out. The guard
gives the same thing: the program must handle the too-long case before
the store, and the compiler checks that it did. So the proposal uses the
proof, and offers a built-in outcome only as an option (LN-232).

Elsewhere:
- **C**'s `strcpy` overruns, and `strncpy` truncates and may leave no
  NUL. Both are silent.
- **Ada** raises `Constraint_Error` when a `String` of the wrong length
  is assigned. `To_Bounded_String (S, Drop => Error)` raises
  `Length_Error`; `Drop => Right` truncates on request.
- **Rust**'s `heapless::String::push_str` gives `Err` when there is no
  room. **Zig**'s `BoundedArray.appendSlice` gives `error.Overflow`.

Lane takes Ada's "never truncate silently" and Rust's "the caller
handles it", but checks the handling when compiling, as it does for
ranges. Truncating is written as a view: `short__text :=
long__text[first .. first + (short__text.length - 1)];`, after a guard that the long
text has that many characters.

### 1.5 Comparing

- **Text with text** compares the characters in use. Different sizes are
  unequal: `"ab" == "ab "` is false. Capacities don't matter, so a
  `text[80]` holding `"ab"` equals the literal `"ab"`.
- **A character array with a character array or view** needs the same
  length. The compiler checks it when both lengths are known, and must
  prove it otherwise (development builds check it while running). There
  is no "false because the lengths differ": a length mismatch between
  fixed arrays is almost always a bug.
- **Text with a character array** compares through a window of the
  text's size. The array (or view) must have exactly that length:

```
// Whether the row starts with the code.
function row_starts_with__flag(row__character[], code__text[]) {
    return false if code__text.size() > row__character.length;
    return row__character[first .. first + (code__text.size() - 1)] == code__text;
}
```

  The guard proves that the window fits in the row.
- Sorting (sets and map keys, R88) orders text by ASCII, and a text that
  is the start of another comes first (`"a"` before `"ab"`), as in Ada
  and Rust.

Elsewhere: Ada's `=` on two `String`s of different lengths is `False`,
and so is Rust's `==` on slices. C's `strcmp` compares up to the NUL.
Fortran pads the shorter one with blanks. Lane follows Ada and Rust for
text, and is stricter for fixed arrays.

### 1.6 `.size()`, positions, and `last`

`.size()` reads the stored length, so it is instant. LN-113 is fixed by
the representation, with no lint needed. Elsewhere: C's `strlen` scans
to the NUL every time; Rust's `len()`, Ada's `Length (B)` on a bounded
string, and Python's `len()` read a stored length.

Positions in text are positions in its used part:
- `t[first]` to `t[last]`, where `last` is the last character in use
  (`.size()` minus one). An empty text has no `t[first]`.
- `t[first + i] := "x";` changes a character in use. Writing past the
  used part is an error; text grows only by `add` (1.8).
- A for-each over text visits the characters in use, not the capacity.

R99 today lists `x.size()` as an anchor ("the end of its used part").
With `last` meaning the last character in use, that anchor is no longer
needed on text, and character arrays have no `.size()`. The programs
never use it, so it can be retired at no cost.

### 1.7 `find`, `starts_with`, and views

These keep their meaning (10.6), on text and views of text:
- `t.find(other)`, `t.find_last(other)`, `t.starts_with(other)`, and
  `t.parse_integer()` search only the used part.
- A pattern's trailing spaces are part of it: `find(" a ")` no longer
  matches `" and"` (LN-128 fixed).
- `t[first + i .. first + i + (n - 1)]` is a view of `n` characters in use; `t[first + i
  for all]` runs to the end of the used part, not to the capacity, so a
  loop over the lines of an input is not slowed by an empty tail.
- A view of text is text (its size is the view's length). A view of a
  character array is a character array.

The text helpers apply to text only. A character array that needs one
is converted first (1.9), so each helper has one kind of argument.

Elsewhere: Rust's `str::find` gives `Option<usize>`, Python's
`str.find` gives -1, Ada's `Index` gives 0, C's `strstr` gives `NULL`.
Lane keeps its nullable position (R82).

The 2016 day 4 parser works unchanged under the proposal:

```
function room_of__room_n(line__text[]) {
    constant BRACKET__COUNT_I_N := line__text.find("[");
    variable dash__count_i_n range 0 .. INPUT_CAPACITY__COUNT_I := null;
    variable sector__id_i_n range 0 .. SECTOR_LIMIT__ID_I := null;
    return null if BRACKET__COUNT_I_N is null;
    dash__count_i_n := line__text[first .. first + (BRACKET__COUNT_I_N - 1)].find_last("-");
    return null if dash__count_i_n is null;
    sector__id_i_n := line__text[first + dash__count_i_n + 1 .. last].parse_integer();
    return null if sector__id_i_n is null;
    return room {
        name__room_name := line__text[first .. first + (dash__count_i_n - 1)],
        sector__id_i := sector__id_i_n,
        checksum__checksum := line__text[first + BRACKET__COUNT_I_N + 1 .. first + BRACKET__COUNT_I_N + CHECKSUM_LENGTH__COUNT_I],
    };
}
```

### 1.8 Building and changing text

Text grows with `add`, which works as it does on a queue (R92): it
gives a changed copy, and the change is an assignment.

```
t := t.add("x");
t := t.add(other__text);
```

`add` takes a character or a text. Adding past the capacity is the same
proof as 1.4: a condition on `.size()` proves it, otherwise a
development build stops with L1018 (as for a full collection) and a
certified build refuses. Removing from the end is a view:
`t := t[first .. first + ((t.size() - 1) - 1)];` after a guard that `t` isn't empty.
Interpolation (section 2) builds text from values.

Elsewhere: C's `strcat` appends with no check of room; Ada's `Append`
on a bounded string raises `Length_Error` (or drops, if asked); Rust's
`String::push_str` grows on the heap, and `heapless::String::push_str`
gives `Err` when full; Java builds with a `StringBuilder`. Lane takes the
bounded forms' "no room is a failure", and makes it a proof, as for a
full queue. It doesn't add `+` for joining text: `+` is arithmetic, and
holes already join values into text.

Day 4's checksum today writes into the slots of a padded text. Under the
proposal it adds each letter, and the loop's condition proves there is
room:

```
// The five most common letters of a name, ties in alphabetical order.
function checksum_of__checksum(name__room_name) {
    variable counts__count_i[ALPHABET_LENGTH__COUNT_I] range 0 .. NAME_CAPACITY__COUNT_I := { all := 0 };
    variable tallies__letter_tally_set[ALPHABET_LENGTH__COUNT_I] order (count__count_i descending, letter__character ascending) := {};
    variable common__checksum := "";
    start context_count for symbol__character in name__room_name {
        start context_letter if symbol__character != "-" {
            counts__count_i[first + (character_code(symbol__character) - character_code("a"))]++;
            leave context_letter;
        } end context_letter
        restart context_count;
    } end context_count
    start context_tally for count__count_i in counts__count_i {
        start context_used if count__count_i > 0 {
            constant TALLY__LETTER_TALLY := letter_tally {
                count__count_i := count__count_i,
                letter__character := character_from_code(character_code("a") + context_tally.restarts()),
            };
            tallies__letter_tally_set := tallies__letter_tally_set.add(TALLY__LETTER_TALLY);
            leave context_used;
        } end context_used
        restart context_tally;
    } end context_tally
    start context_common if common__checksum.size() < common__checksum.length {
        constant TOP__LETTER_TALLY_N := tallies__letter_tally_set.first();
        tallies__letter_tally_set := tallies__letter_tally_set.without_first();
        start context_top on TOP__LETTER_TALLY_N {
            null {
                // Fewer than five letters in the name.
                leave context_common;
            }
            not null {
                common__checksum := common__checksum.add(TOP__LETTER_TALLY_N.letter__character);
                leave context_top;
            }
        } end context_top
        restart context_common;
    } end context_common
    return common__checksum;
}
```

The test for padding (`symbol__character != " "`) is gone: the for-each
visits only the letters in use.

### 1.9 Conversion both ways

- **Characters to text:** `to_text(row__character)` gives a text whose
  capacity and size are the array's length. Every character is kept,
  trailing spaces too: nothing is trimmed behind the program's back.
- **Text to characters:** `to_characters(line__text, ".")` gives the
  text's characters and then the fill character up to the destination's
  length, as `{ all := x }` takes its size from the destination (R113):
  `row__character := to_characters(line__text, ".");`. A text longer
  than the array is the proof of 1.4.
- **Text into a `name__character[]` parameter** passes its used part as
  a view, with no copy, as a view is passed today.

`to_text` and `to_characters` follow the names of `to_count` and
`to_bits8`.

Elsewhere: Ada converts with `To_String` and `To_Bounded_String`. Rust's
`str::as_bytes` is free and `String::from_utf8` checks. Go's
`string(b)` copies without a check. Lane's two conversions can't fail
except by length, so neither needs an outcome.

### 1.10 Named text types

`type wire_name is text[2];` now means a text of capacity 2, holding 0
to 2 characters. Everything else stays (R95, 4.3): the type name is the
unit, it takes no representation letter, it may be a map key, a set
item, a record field, or an outcome payload.

Two changes follow:
- Keys are no longer fitted by padding. Today `m["a"]` looks up `"a "`.
  Under the proposal `"a"` and `"a "` are different keys, so a program
  that stores from a view of one length and looks up with another must
  agree on one (2015 day 7 is the one to check).
- **An array of texts uses a named text type:** `rooms__room_name[100]`,
  not `rooms__text[100][80]`. With text's capacity in brackets, two
  bracket pairs would be read two ways (an array of texts, or a grid of
  characters). A grid of characters is a two-dimensional character
  array: `keypad__character[5][5]`.

Elsewhere: Ada writes `subtype Wire_Name is String (1 .. 2);` (fixed) or
instantiates `Generic_Bounded_Length (Max => 2)` (bounded). COBOL writes
`PIC X(2)`. Rust writes `type WireName = heapless::String<2>;`. Lane's
form is Ada's bounded one, declared once in a recipe.

### 1.11 Nullable text; arrays and collections are never null (LN-205)

Text is one value, so it may be nullable as a whole, as a number may:
`label__text_n[16]`. It is handled with `on` or a guard (R82):

```
procedure write_label(label__text_n[]) {
    start context_label on label__text_n {
        null {
            write_output("(no label)\n");
            leave context_label;
        }
        not null {
            write_output("{label__text_n}\n");
            leave context_label;
        }
    } end context_label
    return;
}
```

Arrays and collections are never null as a whole. They can be empty, and
their elements can be nullable, so `_n` on an array always means its
elements: `codes__character_n[16]` is 16 nullable characters. That gives
`_n` one meaning by kind and resolves LN-193.

Elsewhere: Java arrays may be `null` as well as empty, a common source
of crashes. Go's `nil` slice is also empty, so the two can't be told
apart. Swift and Kotlin allow `[Int]?` but style guides discourage it;
Rust writes `Option<Vec<T>>` when it is wanted. Lane keeps one way to
say "nothing in it": empty.

### 1.12 Null map keys and set items (LN-212)

LN-212 already recommends that keys and set items are never nullable.
This proposal agrees, and text makes the case stronger: the empty text
`""` is now a real key, so a null key would be a third way to say
"nothing", beside absence and emptiness.

Elsewhere: Java's `HashMap` takes one `null` key, while `TreeMap`
refuses it under natural ordering. Python's `dict` takes `None` as a
key. Rust allows `Option` keys, with `None` sorting first. Ada's ordered
maps have no null. SQL lets a unique column hold many `NULL`s. Lane
follows `TreeMap` and Ada: a map is sorted (R88), and null has no place
in the order.

### 1.13 Memory layout

```
text[N]:   [ size | c0 c1 ... c(size-1) | 0 0 ... 0 ]
             ^ smallest of 8, 16, 32, or 64 bits that holds N (the rule of R86)
                    ^ one byte per character, 7-bit ASCII
                                         ^ unused slots hold 0
```

| Declaration | Size field | Total |
|---|---|---|
| `text[2]` (`wire_name`) | 8 bits | 3 bytes |
| `text[80]` | 8 bits | 81 bytes |
| `text[1000]` | 16 bits | 1002 bytes |
| `text[80_000]` (an AoC input) | 32 bits | 80_004 bytes |

- The size comes first, so a view of the text is a pointer to `c0` and
  the size, as today.
- **The unused slots hold 0.** Every store keeps this true by clearing
  up to the old size when the new one is shorter. Two records holding
  equal texts are then equal byte for byte, a record written whole to a
  file or a bus leaks no stale characters, and debuggers show a clean
  tail.
- **Time now depends on the content.** Today every operation touches all
  N characters, so its time doesn't depend on the data (10.3). With a
  stored size, `find` and `==` touch only the used part. Worst-case
  timing (WCET) still uses the capacity as its bound, so nothing gets
  worse; the average gets much better. Code that must take the same time
  for every input (for example cryptography, against timing attacks)
  needs its own library, as in every language.
- A nullable text is laid out as other nullable values are (8,
  `native/README.md`); a program can't see how.
- In an interface record (R54, 5.2) a text's layout is declared, like
  every interface field: the size field's width and position, or a C
  string (`char[N + 1]` ended by NUL) converted at the boundary.

Character arrays are laid out as any array: N bytes, no size field.

Elsewhere: Pascal puts a one-byte length first; Ada's bounded strings
hold the current length (a `Natural`, usually 32 bits) beside the data;
Rust's `heapless::String<N>` holds a `usize` length and `N` bytes, and
`arrayvec::ArrayString` a 32-bit length. Lane sizes the field to the
capacity, as its whole numbers will be sized to their ranges (R86).

### 1.14 What happens to today's programs

Counts from the 78 `.lane` files (about 15_500 lines) of
`projects/advent-of-code/` and `projects/coreutils/`:

| Pattern | Uses | Under the proposal |
|---|---|---|
| Text declarations with a capacity (`input__text[N] := read_file(...)`) | 87 | Same spelling; capacity is the bracket |
| `name__text[]` parameters | 187 | Same spelling; "a text of any capacity" |
| `.size()` on text | 69 | Same spelling; now instant |
| `.length` on text | 15 | Review each: capacity or size? |
| Index writes into text (building a line or a row) | 25 | Become `t := t.add(c)` (lines) or character arrays (rows, grids) |
| `{ all := " " }` text initializers | 20 | Become `""`, or stay as character arrays |
| Two-dimensional text (2016 day 2's keypads) | 5 | Become two-dimensional character arrays |
| Comparisons with `" "` to skip padding | 7 | Mostly deleted |
| `find` patterns with a trailing space (`" -> "`) | a few | Re-check: the space now counts |
| Named text types in recipes | 13 | Same; check map keys (1.10) |
| `{` or `}` in a text literal (2015 day 12) | 6 | Escaped (2.2) |
| `x.size()` as an anchor (R99) | 0 | Retired |

The coreutils hardly use text: their data is bytes (section 5). Their
change is the arguments (section 4).

Most of the work is mechanical, and the compiler finds every site: an
index write past the used part, a `.size()` on an array, and a padded
comparison all become errors with a fix-it. The risky part is
behaviour that silently relied on padding (map keys, `find` patterns,
`"ab" == "ab "`), which the AoC answers and the coreutils comparison
tests (340 cases) would catch.

Effort (agent time and tokens, rough): the representation in the
checker, both engines, and native code, with its tests, is the largest
piece, about 6 to 10 agent-hours and 15 to 30 million tokens. Migrating
the programs is about 2 to 3 agent-hours and 3 to 6 million tokens.

---

## 2. Formatting: putting values into text (LN-196)

Since this was written: holes are built (2.2, LN-253), and the owner
chose formats declared in the bakery with `key: value` options and named
in a hole after a colon, `{total__cents_i:money}` (LN-236, LN-237,
LN-484), not format words after `as` in the hole (2.4) or formats in
recipes (2.7). They are built as the [design notes](../design-notes.md)
10.3 and 13.2 describe; the keys follow 2.4's words (`base`, `places`,
`rounding`, `grouped`, `width`, `align`, `sign`, `digits`, `unit`). This
section is kept as the record of the comparison.

### 2.1 Elsewhere

| Language | Form | Checked | Notes |
|---|---|---|---|
| C | `printf("%6.2f", x)` | No (compilers warn) | Positional; `%'d` groups by the locale |
| Go | `fmt.Sprintf("%6.2f", x)` | No (`go vet` warns) | Positional |
| Rust | `format!("{x:>6.2}")` | When compiling | Holes name variables only, no expressions |
| Zig | `std.fmt.format(w, "{d:>6.2}", .{x})` | When compiling | Positional |
| Python | `f"{x:>6.2f}"` | While running | Any expression in a hole |
| Swift | `"\(x)"`, `x.formatted(.number.precision(.fractionLength(2)))` | When compiling | Formats are words, not codes |
| C# | `$"{x,6:F2}"` | When compiling | Culture decides grouping |
| Ada | `Integer_IO.Put (X, Width => 6, Base => 16)`, `'Image` | When compiling | Named parameters, no interpolation |
| Fortran | `WRITE (*, 100) X` / `100 FORMAT (F8.2)` | Partly | Formats declared once, used by label |
| COBOL | `PIC ZZZ,ZZ9.99` on the field | When compiling | Format declared with the field |

Three lessons:
- Holes that **name the value** (Rust, Python, Swift) read better than
  positions (C, Go, Zig), and can't get out of step with their
  arguments.
- **Codes** (`>6.2f`) are short but must be learned; Swift and Ada use
  **words**, which a reviewer reads without a table.
- **Global settings** (C's `setlocale`, .NET's current culture, Ada's
  `Default_Width` variables) change output far from where it is written.
  A library that sets the locale makes another package print `3,14`
  instead of `3.14`.

### 2.2 Holes

Any text literal may hold **holes**: a name in braces.

```
write_output("Flew {distance__kilometres_i} km\n");
```

- A hole holds a **name**: a constant, variable, or parameter, or a field
  path (`{reading__airspeed_reading.age__milliseconds_q}`). It holds no
  expression and no call. A value that needs computing is a constant
  first, so every hole names something a reader can find. (Rust's rule;
  Python and Swift allow any expression, which hides calls and effects
  inside a literal.)
- A hole may add **format words** after `as`: `{x as hex}` (2.4).
- `\{` and `\}` write a brace. They join the escapes of 10.3 (and those
  LN-211 adds). Only 2015 day 12 writes braces today.
- A literal with holes is never a character, even if it is one hole.

### 2.3 What each kind of value shows

Without format words:

| Kind | Shows | Example |
|---|---|---|
| Whole number `_i` | Decimal, `-` for negatives, no grouping, as wide as needed | `-42` |
| Fixed point `_q`, decimal scale | Its own decimal places (the type says them), exactly | `21.40` for resolution 1/100 |
| Fixed point `_q`, binary scale | Needs `places N` and a rounding (2.4): the exact form can be long | |
| Fraction `_r` | Numerator and denominator; open with `_r` itself | `3/4` |
| Float `_f` | Needs `places N` and a rounding: floats are discouraged (R59) and every decimal form rounds | |
| Flag | `true` or `false` | |
| Character, text | As is | |
| Bytes (section 5) | As is; the result is then bytes, not text | |
| Choice | The member's name as declared | `NORTH__HEADING` |
| Bit pattern | Needs a base (`hex`, `binary`, `octal`): it is not a number (R63) | |
| Nullable | Only where it is known present (R82, R114) | |
| Record, outcome, array, collection | Not allowed: write the fields or the items | |

Elsewhere: Rust shows `true` and needs `#[derive(Debug)]` and `{:?}` to
show an enum or a struct; Python shows `True` and `Heading.NORTH`, and
any object through `__str__`; C has no format for `bool` or enums at all.
Lane shows only what has one plain form, so `{x}` never calls hidden
code, and asks for a base or places where a plain form would mislead.

### 2.4 Format words

After `as`, words in a fixed order (the formatter writes them in it,
R11, and each appears once):

1. **a unit** to show the value in: `feet`. The hole is a destination,
   so the value converts there under R25, exactly or with a written
   rounding.
2. **a base:** `hex` (lower-case digits), `binary`, or `octal`. Decimal
   has no word.
3. **`places N`**: decimal places, for fixed point, floats, and values
   converted to a unit.
4. **a rounding method**, when the shown value can round: one of R25's
   five, written as a word (`round_nearest_even`). Rounding is written
   where it happens (R25, R104), so a format that can round says how.
5. **`grouped`**, optionally with a separator character: `grouped` uses
   `_`, `grouped ","` a comma. The groups are R105's: a decimal number
   of five or more digits by threes from the right, fraction digits by
   threes from the point, hex and binary of more than four digits by
   fours, octal by threes. So `1234` stays `1234`, and output can be
   pasted back into Lane source.
6. **`signed`**: a `+` before positive numbers and zero.
7. **`width N`**, optionally followed by `left`, `right`, or `zeros`.
   Numbers are right-aligned and text left-aligned by default, as in C,
   Ada, Python, and Rust; writing the default is an error, as an `order`
   clause that repeats the default is (R103). `zeros` fills with zeros
   after the sign (numbers only). The width is a minimum: nothing is cut.
   `N` may be a name, so a width computed while running (`wc`'s columns)
   works.
8. **`labelled`**: the unit's label after the number, from the recipe.

Bit patterns always show every digit of their width (`bits32` in hex is
8 digits), so they need no zero filling.

Numbers in a format (`places 2`, `width 6`) are **sizes**: they fix how
long the result can be when compiling, as `[80]` does. R108 allows
literals in sizes, so they may be written as literals. A width held in a
variable is a name, and its range gives the longest result.

| Lane | C | Python | Rust | 255 or the value shown |
|---|---|---|---|---|
| `{n}` | `%d` | `{n}` | `{n}` | `255` |
| `{n as hex}` | `%x` | `{n:x}` | `{n:x}` | `ff` |
| `{n as binary}` | `%b` (C23) | `{n:b}` | `{n:b}` | `11111111` |
| `{n as octal}` | `%o` | `{n:o}` | `{n:o}` | `377` |
| `{n as width 6}` | `%6d` | `{n:>6}` | `{n:>6}` | `   255` |
| `{n as width 6 zeros}` | `%06d` | `{n:06}` | `{n:06}` | `000255` |
| `{n as width 6 left}` | `%-6d` | `{n:<6}` | `{n:<6}` | `255   ` |
| `{n as signed}` | `%+d` | `{n:+}` | `{n:+}` | `+255` |
| `{big__count_i as grouped}` | | `{big:_}` | | `1_234_567` |
| `{big__count_i as grouped ","}` | `%'d` (by locale) | `{big:,}` | | `1,234,567` |
| `{mask__bits32 as hex grouped}` | | `{m:09_x}` | | `0000_00ff` |
| `{t__celsius_q as places 1 round_nearest_even}` | `%.1f` | `{t:.1f}` | `{t:.1}` | `21.4` (21.37) |
| `{d__metres_i as feet round_nearest_even}` | | | | `837` (255 m) |
| `{d__metres_i as feet round_nearest_even labelled}` | | | | `837 ft` |

A negative number in hex shows its sign: `{x__count_i as hex}` for -255
is `-ff`, as in Python. C and Rust show the two's complement bits, which
is a bit pattern's job, not a number's.

**Units shown or not.** A hole shows the number only, unless it says
`labelled`. The label comes from the unit's declaration in a recipe,
in the block form that 4.3 sketches for renderings:

```
unit metres;
unit feet equals 381/1250 * metres;
unit feet {
    label "ft";
}
```

`labelled` is better than writing `ft` in the literal: the label can't
disagree with the value's unit. Elsewhere: F#'s units of measure are
dropped when printing; C++'s mp-units prints the unit's symbol with the
number; Boost.Units prints it too. Lane leaves the choice to each hole
and makes it visible there.

**Decimal places for fixed point.** A `_q` value with a decimal scale
shows its own places exactly. Fewer places can round, so the rounding is
written: `{price__dollars_q as places 1 round_toward_zero}`. A unit
conversion can make places exact: with `unit dollars equals 100 * cents;`,
`{price__cents_i as dollars places 2}` is exact and needs no rounding,
since a cent is 0.01 dollars.

### 2.5 Checked when compiling

Every hole is checked when compiling:
- the name exists and is in scope;
- the value is known present if it is nullable (R114);
- each format word suits the value's kind: `hex` on a `_q` value,
  `places` on a whole number with no unit conversion, or `zeros` on text
  is an error that says why;
- a unit conversion is allowed (R25), and its rounding is written when
  it can round;
- **the longest result is known.** A whole number's longest form comes
  from its range (R22, R98): `range 0 .. 40_000` is at most 5 characters.
  A text's comes from its capacity, a flag is 5 (`false`), a choice is
  its longest member name, a width from its value or its range. So a
  literal with holes has a capacity the compiler computes.

```
constant LINE__TEXT := "Flew {distance__kilometres_i} km";
```

With `distance__kilometres_i range 0 .. 40_000`, `LINE__TEXT` has
capacity 13 (`Flew ` is 5, the number at most 5, ` km` is 3). Its size
is known only when the program runs.

The longest result also bounds the temporary that holds the text while
it is written, so formatting needs no heap (R5).

### 2.6 When the result may not fit

The rules of 1.4 apply unchanged, because a formatted literal is text
with a known capacity:

1. Writing it out (`write_output`, `write_error`) never overflows: the
   runtime writes it as it goes.
2. Storing it where its longest result fits needs nothing.
3. Storing it where it may not fit needs a proof. The program names the
   result first (R109 gives the constant its capacity), then guards its
   size:

```
// The status line: the distance flown, or a short note if the full line
// doesn't fit.
function status_line__text(distance__kilometres_i range 0 .. 40_000) {
    variable status__text[12] := "";
    constant LINE__TEXT := "Flew {distance__kilometres_i} km";
    start context_fits if LINE__TEXT.size() <= status__text.length {
        status__text := LINE__TEXT;
        leave context_fits;
    } else {
        status__text := "far";
        leave context_fits;
    }
    end context_fits
    return status__text;
}
```

4. Without a proof, a development build checks while running (L1011) and
   a certified build refuses (R115).

There is no silent truncation. Elsewhere: C's `sprintf` overruns and
`snprintf` truncates and returns the length it needed; Ada's `Put (To =>
S, ...)` raises `Layout_Error`; Zig's `bufPrint` gives
`error.NoSpaceLeft`; Rust's `write!` into a `heapless::String` gives an
error. Lane finds the same failures when compiling, and most of them
can't happen once the ranges are declared.

### 2.7 Named formats, not global defaults

The owner likes setting formats once for a whole project, and sees the
trade-off. The options:

- **(a) Global defaults in the bakery**: "every `_q` shows 2 places",
  "group every number with commas". Short to write. But `{x}` then means
  different things in different builds, and a reader can't tell from
  the line. A variant (R43) could change it. This is C's `setlocale`
  problem, and Ada's `Default_Width` problem, again.
- **(b) Formats attached to a unit or type**: `unit cents { format money;
  }`, so `{price__cents_i}` shows money. Less hidden: the name's unit
  says where to look. Still, the line `{price__cents_i}` doesn't say
  that a format applies.
- **(c) Named formats** (recommended): declared once in a recipe, used by
  name in each hole.

```
// In a recipe.
unit cents;
unit dollars equals 100 * cents;
format money is dollars places 2 grouped ",";
```

```
write_output("Total: ${total__cents_i as money}\n");
```

For 1_234_567 cents this writes `Total: $12,345.67`.

Why (c):
- The line says which format applies. A reader looks up `money` as they
  would look up a unit. Nothing changes what `{x}` means.
- A recipe applies to its folder and every folder below it, and a
  subfolder can add names but never redefine them (4.3). So a format
  name means the same thing wherever it is visible, and there is still
  one place to change it for the whole project.
- A format that names a unit can only show values of that dimension:
  `{distance__metres_i as money}` is a unit error.
- Fortran did this with labelled `FORMAT` statements, and COBOL declares
  a `PIC` once per field. Both are kept for the same reason: the format
  is written once and named where used.

A hole may add only layout to a named format: `{total__cents_i as money
width 12}`. The number style (unit, base, places, rounding, grouping,
sign) is the format's, so `money` always means the same digits.

A format name is declared like a unit: it can't clash with a unit,
record, choice, outcome, or named type (L0711's rule).

`lane formats <file>` lists every hole with the format it resolves to,
as `lane units` lists conversions.

**Bakery or recipe?** Recipes, not the bakery. The bakery is build
configuration (13.2), and build configuration that changes output is the
hidden global again. Recipes already hold the project's vocabulary
(units, records, choices), and their folder scoping already gives "set
once for the project".

### 2.8 `wc`'s columns, before and after

Today `wc` counts digits and writes spaces in two loops:

```
// The number of decimal digits of a count.
function digits__count_i(value__count_i range 0 .. COUNT_LIMIT__COUNT_I) range 1 .. 19 {
    variable written__count_i range 1 .. 19 := 1;
    variable rest__count_i range 0 .. COUNT_LIMIT__COUNT_I := value__count_i;
    start context_digits if rest__count_i >= DECIMAL_BASE__COUNT_I {
        rest__count_i := (rest__count_i / DECIMAL_BASE__COUNT_I).round_toward_zero();
        written__count_i++;
        restart context_digits;
    } end context_digits
    return written__count_i;
}

// Writes a count right-aligned in `width__count_i` columns, after a space
// unless it is the first on its line.
procedure write_count(value__count_i range 0 .. COUNT_LIMIT__COUNT_I, width__count_i range 1 .. 19, first__flag) {
    variable pad__count_i range ? := width__count_i - digits__count_i(value__count_i);
    start context_space if not first__flag {
        write_output(" ");
        leave context_space;
    } end context_space
    start context_pad if pad__count_i > 0 {
        write_output(" ");
        pad__count_i--;
        restart context_pad;
    } end context_pad
    write_output(value__count_i);
    return;
}
```

With holes:

```
// Writes a count right-aligned in `width__count_i` columns, after a space
// unless it is the first on its line.
procedure write_count(value__count_i range 0 .. COUNT_LIMIT__COUNT_I, width__count_i range 1 .. 19, first__flag) {
    start context_space if not first__flag {
        write_output(" ");
        leave context_space;
    } end context_space
    write_output("{value__count_i as width width__count_i}");
    return;
}
```

(`digits__count_i` stays, because `wc` also uses it to choose the width.)
`nl`'s three numbering styles become `{number__count_i as width
width__count_i}` (`rn`), `... left` (`ln`), and `... zeros` (`rz`).

---

## 3. Starting a program (LN-197)

### 3.1 Elsewhere

- **C**: `int main(int argc, char **argv)`. Returning from `main` gives
  the exit status; `exit(n)` stops anywhere. C++ forbids calling `main`.
- **Rust**: `fn main()`, `fn main() -> ExitCode`, or `fn main() ->
  Result<(), E>` (an `Err` exits with 1). `std::process::exit(n)` stops
  without running destructors.
- **Zig**: `pub fn main() void`, `!void` (an error exits with 1), or
  `u8` (the status).
- **Ada**: the main subprogram is a procedure, or (in GNAT) a function
  returning `Integer`. `Ada.Command_Line.Set_Exit_Status (N)` sets the
  status for the end, which is exactly Lane's provisional
  `set_exit_status`.
- **Go**: `func main()` returns nothing; `os.Exit(n)` stops at once,
  skipping deferred calls.
- **Haskell**: `main :: IO ()` is an action. Pure functions can't do I/O,
  which is Lane's split between functions and procedures.

### 3.2 The tension with R37

R37 says:
- a **function** returns exactly one value and has no side effects, so it
  can't print or read files;
- a **procedure** exists for effects and returns nothing.

A C-like exit status is a result. A start that is a procedure (it must
print) can't have one. A start that is a function can have one, but
can't print. So "return the exit status, like C" fits neither kind as
R37 stands.

Today's way out, `set_exit_status(n)`, is a hidden program-wide value:
any procedure can set it, and nothing at the end of `main` shows what the
status will be. R53 forbids program-wide globals, and this is one.

The provisional process interface already bends R37 the other way.
`open_file`, `read_chunk`, `write_file`, and `current_folder` are
"functions" with effects that only procedures may call (L0622). They are
really procedures that give a result: an effect, then an outcome.
Programs can't write their own: a procedure that opens a settings file
can't give back an outcome, so `head` reports a read failure by setting
the global status.

### 3.3 The proposed rule

Two options.

**(A) A single exception for the start.** The procedure the bakery names
as the start may give one result, its exit status. No Lane code may call
it. Everything else stays as R37 says.

**(B) Procedures may give one result (recommended).** R37 becomes:
- a **function** is pure, gives one value, and may be called in any
  expression, including contracts;
- a **procedure** may have effects and may give one result, which is
  read only as the whole value of a declaration, an assignment, or a
  `return`: `variable opened__open_result := open_file(path__file_name);`.
  A procedure's result is never part of a larger expression, so each
  statement has at most one effect and its order is plain;
- a procedure that gives a result names its unit as a function does
  (R66), and declares a range when the result is a whole number:
  `procedure copied_status__count_i(...) range 0 .. 1`.

Under (B) the start is not special. It is a function or a procedure,
and if it gives a whole number, that number is the exit status. The
built-ins that are "functions only procedures may call" become ordinary
procedures that give outcomes, and programs can write their own. The
`set_exit_status` global goes away, because each helper gives its status
back to its caller, as `head` does in 4.4.

Why (B) keeps what R37 is for: functions stay pure, so contracts and
proofs can call them; every change to a variable is still a visible
assignment; effects stay out of expressions. What changes is only that a
procedure may hand back a value on the line that calls it, which the
built-ins do already.

With (A), helpers still can't report failure except through a global,
so `head`'s `copied_status__count_i` (4.4) couldn't exist, and
`set_exit_status` would have to stay for them.

**What the start may be**, under either option:
- a procedure or a function;
- with no parameters `(void)`, or one parameter whose type is a
  `command` (section 4);
- giving nothing (the program exits 0 when it ends normally) or a whole
  number whose declared range is inside 0 to 255 (checked when
  compiling, since POSIX keeps only 8 bits).

A start that always gives 0 (`range 0 .. 0`) is an error, as writing a
default is (R103): give nothing instead. So `true` has one spelling.

**A function start** computes an answer but can't print or read files.
It suits a program whose whole output is its status: `false`, a check of
its arguments alone, and above all tests, which run pure checks and exit
0 or 1. It isn't a common case, but it falls out of the rule at no cost.

### 3.4 Examples

`false`, today:

```
procedure main(void) {
    set_exit_status(1);
    return;
}
```

`false`, proposed (a function start):

```
// false: do nothing, unsuccessfully.
function false_status__count_i(void) range 1 .. 1 {
    return 1;
}
```

`true`, proposed (a procedure start that gives nothing):

```
// true: do nothing, successfully.
procedure true_program(void) {
    return;
}
```

A test program (a function start):

```
// Checks that a number with a sign parses; the exit status is 1 if a
// check fails.
function parsing_checks_status__count_i(void) range 0 .. 1 {
    constant TWELVE__COUNT_I := 12;
    constant PARSED__COUNT_I_N := "-12".parse_integer();
    return 1 if PARSED__COUNT_I_N is null;
    return 1 if PARSED__COUNT_I_N != -TWELVE__COUNT_I;
    return 0;
}
```

`head` (a procedure start that gives its status; the whole program is in
4.4):

```
procedure head_status__count_i(arguments__head_command) range 0 .. 1 {
    ...
    return status__count_i;
}
```

### 3.5 What the bakery says

The bakery names each program and its start (R45). Stage 0's bakery
holds only comments (13.2); a sketch of the proposed form:

```
// lane.bakery
program head {
    source "head.lane";
    start head_status__count_i;
    version "0.1";
}

program false {
    source "false.lane";
    start false_status__count_i;
    version "0.1";
}
```

- `start` names a function or procedure in `source`. The compiler checks
  it has a permitted shape (3.3).
- The command type comes from the main procedure's parameter, so the bakery
  doesn't repeat it.
- `version` is what `--version` prints (4.5).
- `lane run head.lane --main head_status__count_i -- -n 3 a.txt` keeps
  working for one file without a bakery.

### 3.6 Exit statuses

- A normal end gives the main procedure's result, or 0 if it gives none.
- A usage error found by the runtime (section 4) gives the command's
  declared `usage_status` (4.2).
- A run-time stop (a check that failed in a development build) gives a
  fixed status the program can't give by mistake. Today it is 1, the
  same as an ordinary failure. Proposed: 70, `EX_SOFTWARE` ("internal
  software error") from BSD's `sysexits.h`. Elsewhere, a Rust panic
  exits with 101 and a Go panic with 2. A certified build has no
  run-time stops (R115), so this matters only while developing.

---

## 4. Command-line arguments (LN-198)

### 4.1 Elsewhere

- **C**: `argv` plus `getopt` or `getopt_long`. Each program writes the
  loop, the messages, and `--help` by hand.
- **Ada**: `Ada.Command_Line.Argument_Count` and `Argument (N)`, exactly
  Lane's provisional `argument_count()` and `argument(k)`; GNAT adds a
  `getopt`-like package.
- **Go**: the `flag` package: `n := flag.Int("n", 10, "lines")`. One dash
  for long names, no clustering, and parsing stops at the first operand.
- **Python**: `argparse`: each argument added with its type, default,
  and help; usage errors and `--help` are generated; usage errors exit
  with 2.
- **Rust**: `clap`'s derive form declares a struct, and each field's
  attributes say its short and long names and default:
  ```
  #[derive(Parser)]
  struct Args {
      #[arg(short = 'n', long, default_value_t = 10)]
      lines: u64,
      files: Vec<PathBuf>,
  }
  ```
- **Swift**: `ArgumentParser` declares a struct with `@Option`, `@Flag`,
  and `@Argument` fields.
- **PowerShell**: a script's `param` block declares typed parameters with
  checks (`[ValidateRange(1, 10)]`), and the script body sees them
  already checked.

The shared idea in Rust, Swift, Python, and PowerShell: **declare the
arguments as data, and let one parser read, check, and explain them.**
Lane takes it: today each coreutils tool repeats the same 60 to 250
lines of option handling, each with its own chances to get GNU's rules
wrong.

### 4.2 The command declaration

A recipe declares a **command**: a record whose fields are filled from
the command line, plus how each one is written. The start takes it as
its one parameter, already parsed, checked, and typed.

```
// In a recipe.
type file_name is bytes[4096];

choice header_mode {
    BY_COUNT__HEADER_MODE,
    NEVER__HEADER_MODE,
    ALWAYS__HEADER_MODE,
}

command head_command {
    summary "Print the first 10 lines of each FILE to standard output.";
    summary "With more than one FILE, precede each with a header giving the file name.";
    usage_status 1;
    option lines__count_i range 0 .. 999_999_999_999_999_999 {
        short "-n";
        long "--lines";
        obsolete "-NUM";
        placeholder "NUM";
        default 10;
        invalid "invalid number of lines";
        help "print the first NUM lines instead of the first 10";
    }
    option headers__header_mode {
        default BY_COUNT__HEADER_MODE;
        NEVER__HEADER_MODE {
            short "-q";
            long "--quiet";
            long "--silent";
            help "never print headers giving file names";
        }
        ALWAYS__HEADER_MODE {
            short "-v";
            long "--verbose";
            help "always print headers giving file names";
        }
    }
    operand files__file_name_queue[1024] {
        placeholder "FILE";
        default "-";
        help "With no FILE, or when FILE is -, read standard input.";
    }
}
```

What each part means:
- **`option`** declares a field set by a named option. The field's name
  gives its type and unit, as everywhere in Lane:
  - `__flag`: a flag; present is `true`, absent `false`; it takes no
    value;
  - a whole number (`_i`) with a range: the value is read in decimal and
    checked against the range. This is R100's validation where outside
    values enter, done once, by the runtime;
  - fixed point (`_q`): a decimal number, exact to the type's resolution
    (unblocks `sleep 0.5`, LN-182);
  - a character, a byte (`bits8`), a named text type, or a named bytes
    type (section 5): checked for ASCII (text) and capacity;
  - a **choice** (`headers__header_mode`): each member lists the options
    that select it; the last one given wins, as in GNU;
  - an **outcome**: each member is an option with a value, and only one
    may be given (4.7);
  - a **queue**: the option may be given many times, and each value is
    added (`-e PATTERN -e PATTERN`).
- **`operand`** declares a field filled by position. A queue takes all
  the remaining operands; fields before and after it take one each (so
  `cp SOURCE... DEST` can be declared).
- **Absent values.** An option or operand with a `default` is filled
  with it when absent. One without a `default` is either nullable (absent
  is `null`, R82) or required (the runtime reports it missing).
- **Clauses**, one per line:
  - `short "-n"` and `long "--lines"`: the names; several `long` lines
    are aliases;
  - `placeholder "NUM"`: the value's name in `--help`;
  - `default`: the value when absent;
  - `help`: the line in `--help`;
  - `invalid "..."`: GNU's words for a value that doesn't read or fit
    (`head: invalid number of lines: 'x'`);
  - `obsolete "-NUM"`: GNU's old form, where `-5` means `-n 5`;
  - `conflict "..."` and `missing "..."` (on an outcome): GNU's words when
    two are given or none;
  - `bare` (on a long option with a value): the value of `--color`
    written without `=WHEN`;
  - `summary` (on the command): the lines after `Usage:` in `--help`;
  - `usage_status` (on the command): the exit status for a usage error.
    GNU's coreutils mostly use 1; `argparse`, `clap`, and Go's `flag` use
    2. Writing it makes the choice visible.
- Numbers in a command declaration (`default 10`, ranges, capacities) are
  declarations, so R108 allows them as literals.

Static memory (R5): the record's size is known from the declaration. A
queue of 1024 file names of 4096 bytes is 4 MiB, which the program
chooses and the layout report lists. An argument longer than its type
holds is a usage error ("argument too long"), never a crash or a cut.
That replaces today's 64 KiB `byte_chunk` limit (LN-163) with a limit
the program declares.

### 4.3 One record parameter, not many parameters

The start could instead take each argument as its own parameter:

```
procedure head_status__count_i(lines__count_i range 0 .. NUMBER_LIMIT__COUNT_I, headers__header_mode, files__file_name_queue) range 0 .. 1 {
```

Compared:

| | Separate parameters | One command record |
|---|---|---|
| Where short and long names, help, defaults go | Lane has no attributes on parameters, so a second declaration must match the parameters by name | In the declaration, beside each field |
| `cut`'s nine options | Nine parameters, beyond the usual limit (R41, HIS: 5) | One |
| Passing the arguments to a helper | Each one again | The record |
| Seeing where a value came from | `lines__count_i` looks like any value | `arguments__head_command.lines__count_i` shows it came from the command line |
| Tests | Call with a list | Build the record with a literal (R87) and call |
| Examples elsewhere | PowerShell `param`, Python's `typer` | `clap`, Swift's `ArgumentParser` |

**Recommended: one record parameter.** It keeps the main procedure's signature
short, puts each option's whole description in one place, and marks
every use of outside input at the point of use, which helps a reviewer
check R100's validation.

### 4.4 `head`, complete

The recipe part is the `head_command` above. The program:

```
// head: write the first lines of each file named: 10, or N with `-n N`,
// `--lines=N`, or `-N`. `-` is standard input, and no file named is
// standard input. With more than one file, or with `-v`, each starts
// with a header, "==> NAME <==", after a blank line if a header came
// before; `-q` writes none. A file that can't be opened or read is
// reported on standard error, the others are still written, and the
// exit status is 1. The arguments are declared in coreutils.recipe
// (`head_command`).

use local common::bytes { NUMBER_LIMIT__COUNT_I, byte_of__bits8 };
use local common::report { write_open_failure, write_read_failure };

constant NEWLINE__BITS8 := byte_of__bits8("\n");

// Writes up to `lines__count_i` lines of the open file, a chunk at a
// time, and stops reading after the last of them. Gives 1 if the file
// can't be read (after reporting it), else 0.
procedure copied_status__count_i(input__file, lines__count_i range 0 .. NUMBER_LIMIT__COUNT_I, name__file_name) range 0 .. 1 {
    variable left__count_i range 0 .. NUMBER_LIMIT__COUNT_I := lines__count_i;
    variable read__read_result;
    return 0 if lines__count_i == 0;
    read__read_result := read_chunk(input__file);
    start context_read on read__read_result {
        DATA__READ_RESULT {
            // The whole chunk, unless the last line ends in it.
            variable end__count_i range ? := read__read_result.data__chunk.size();
            start context_scan for byte__bits8 in read__read_result.data__chunk {
                start context_newline if byte__bits8 == NEWLINE__BITS8 {
                    left__count_i--;
                    leave context_newline;
                } end context_newline
                start context_last if left__count_i == 0 {
                    end__count_i := context_scan.restarts() + 1;
                    leave context_scan;
                } end context_last
                restart context_scan;
            } end context_scan
            write_output(read__read_result.data__chunk[first .. first + (end__count_i - 1)]);
            return 0 if left__count_i == 0;
            read__read_result := read_chunk(input__file);
            restart context_read;
        }
        ENDED__READ_RESULT {
            return 0;
        }
        FAILED__READ_RESULT {
            write_read_failure("head", name__file_name, read__read_result.read_error__file_error);
            return 1;
        }
    } end context_read
}

// Writes a file's header, after a blank line unless it is the first.
procedure write_header(name__file_name, first__flag) {
    start context_blank if not first__flag {
        write_output("\n");
        leave context_blank;
    } end context_blank
    start context_name if name__file_name == "-" {
        write_output("==> standard input <==\n");
        leave context_name;
    } else {
        write_output("==> {name__file_name} <==\n");
        leave context_name;
    }
    end context_name
    return;
}

// Writes the first lines of each file named. Gives 1 if a file couldn't
// be opened or read, else 0.
procedure head_status__count_i(arguments__head_command) range 0 .. 1 {
    constant FILES__COUNT_I := arguments__head_command.files__file_name_queue.size();
    variable headers__flag := FILES__COUNT_I > 1;
    variable status__count_i range 0 .. 1 := 0;
    // How many headers were written: the first has no blank line before it.
    variable shown__count_i range ? := 0;
    start context_mode on arguments__head_command.headers__header_mode {
        BY_COUNT__HEADER_MODE {
            leave context_mode;
        }
        NEVER__HEADER_MODE {
            headers__flag := false;
            leave context_mode;
        }
        ALWAYS__HEADER_MODE {
            headers__flag := true;
            leave context_mode;
        }
    } end context_mode
    start context_files for name__file_name in arguments__head_command.files__file_name_queue {
        variable open__open_result;
        start context_input if name__file_name == "-" {
            open__open_result := OPENED__OPEN_RESULT(standard_input());
            leave context_input;
        } else {
            open__open_result := open_file(name__file_name);
            leave context_input;
        }
        end context_input
        start context_open on open__open_result {
            OPENED__OPEN_RESULT {
                variable copied__count_i range 0 .. 1;
                start context_header if headers__flag {
                    write_header(name__file_name, shown__count_i == 0);
                    shown__count_i++;
                    leave context_header;
                } end context_header
                copied__count_i := copied_status__count_i(open__open_result.opened__file, arguments__head_command.lines__count_i, name__file_name);
                status__count_i := maximum(status__count_i, copied__count_i);
                start context_close if name__file_name != "-" {
                    close_file(open__open_result.opened__file);
                    leave context_close;
                } end context_close
                leave context_open;
            }
            FAILED__OPEN_RESULT {
                write_open_failure("head", name__file_name, open__open_result.open_error__file_error);
                status__count_i := 1;
                leave context_open;
            }
        } end context_open
        restart context_files;
    } end context_files
    return status__count_i;
}
```

Proposed features it uses: the `command` (4.2), a procedure start that
gives its status and a helper procedure that gives one (3.3 B), a
`bytes` named type with `.size()` and views (section 5), bytes compared
with text and a hole holding bytes (section 5), declare-now-assign-later
(R112, decided), and an opaque `File` handle (section 5).

**Side by side with today's `projects/coreutils/head.lane`:**

| | Today (246 lines) | Proposed (about 120 lines, plus 30 in the recipe) |
|---|---|---|
| Option loop: `-n N`, `-nN`, `-N`, `--`, options anywhere | 60 lines in `main`, plus `argument_kind__count_i` (12), `count_of__count_i_n` (5), `refuse` (10) | The declaration |
| Second pass to skip options and find files | 15 lines | `for name__file_name in ...files__file_name_queue` |
| "option requires an argument", "invalid number of lines" | Written by hand | `invalid` clause and the runtime |
| `-q`, `-v`, `--lines=`, `--quiet`, `--silent`, `--verbose` | Not supported | Declared (8 lines) |
| `--help`, `--version` (LN-185) | Not supported | Generated |
| No file means standard input | A separate branch | `default "-"` |
| `[first .. first + (NAME__BYTE_CHUNK.size__count_i - 1)]` after each argument | 14 times | Gone: a `bytes` value has its size |
| Exit status | `set_exit_status(1)` in three places | Given back by `copied_status__count_i` and the start |

An excerpt of what goes away (today's `head.lane`):

```
// What argument `position__count_i` is: 0 a file, 1 `-N` (the older
// form), 2 `-n` with its number in the next argument, 3 `--`, which makes
// every argument after it a file, 4 `-nN`.
function argument_kind__count_i(position__count_i range 0 .. 2_147_483_647) range 0 .. 4 {
    constant WORD__BYTE_CHUNK := argument(position__count_i);
    constant SIZE__COUNT_I := WORD__BYTE_CHUNK.size__count_i;
    return END_OF_OPTIONS__COUNT_I if same_text__flag(WORD__BYTE_CHUNK.bytes__bits8[first .. first + (SIZE__COUNT_I - 1)], "--");
    return SEPARATE_NUMBER__COUNT_I if same_text__flag(WORD__BYTE_CHUNK.bytes__bits8[first .. first + (SIZE__COUNT_I - 1)], "-n");
    return ATTACHED_NUMBER__COUNT_I if starts_with_text__flag(WORD__BYTE_CHUNK.bytes__bits8[first .. first + (SIZE__COUNT_I - 1)], "-n");
    return 1 if (SIZE__COUNT_I > 1) and starts_with_text__flag(WORD__BYTE_CHUNK.bytes__bits8[first .. first + (SIZE__COUNT_I - 1)], "-");
    return 0;
}
```

The kinds are numbers (0 to 4) because the option loop dispatches on
them; under the proposal the runtime knows the kinds from the
declaration.

### 4.5 What the user sees

`--help` is generated from the declaration, in GNU's layout. (GNU writes
each tool's help by hand; `argparse`, `clap`, and Swift's
`ArgumentParser` generate it from their declarations, as Lane would.)

```
$ head --help
Usage: head [OPTION]... [FILE]...
Print the first 10 lines of each FILE to standard output.
With more than one FILE, precede each with a header giving the file name.

With no FILE, or when FILE is -, read standard input.

Mandatory arguments to long options are mandatory for short options too.
  -n, --lines=NUM          print the first NUM lines instead of the first 10
  -q, --quiet, --silent    never print headers giving file names
  -v, --verbose            always print headers giving file names
      --help               display this help and exit
      --version            output version information and exit
$ head --version
head 0.1
```

Usage errors use GNU's words (GNU's `getopt` and coreutils' `usage`),
the program's name from the bakery, and the `usage_status`:

```
$ head -n x a.txt
head: invalid number of lines: 'x'
Try 'head --help' for more information.
$ echo $?
1
$ head -x a.txt
head: invalid option -- 'x'
Try 'head --help' for more information.
$ head -n
head: option requires an argument -- 'n'
Try 'head --help' for more information.
$ head --lines
head: option '--lines' requires an argument
Try 'head --help' for more information.
$ head --frobnicate
head: unrecognized option '--frobnicate'
Try 'head --help' for more information.
```

The start never runs for a usage error, `--help`, or `--version`. So a
program never sees a value its declaration doesn't allow, and its
proofs can rely on the ranges.

### 4.6 GNU conventions, handled by the runtime

One parser in the runtime follows GNU's `getopt_long` rules, so no
program writes them:

| Written | Read as |
|---|---|
| `-vn5` | `-v`, then `-n` with `5`: flags cluster, and a short option with a value takes the rest of the word |
| `-n 5`, `-n5` | `-n` with `5` |
| `--lines=5`, `--lines 5` | `--lines` with `5` |
| `--verb` | `--verbose`: a long name may be shortened to a prefix only one option has; `--l` with two `--l...` options is "option '--l' is ambiguous; possibilities: ..." |
| `head a.txt -n 3` | Options after operands count (GNU permutes them); `POSIXLY_CORRECT` isn't read (no environment yet, LN-177) |
| `--` | Ends the options: `head -- -n` reads a file named `-n` |
| `-` | An operand, passed to the program like any other; `head` reads standard input for it, `tee` writes a file named `-`, as GNU's do |
| `-5` | `-n 5`, only because `lines__count_i` declares `obsolete "-NUM"` |
| `seq -5 -1 -10` | Operands, because the command declares no option that looks like a negative number (Python `argparse`'s rule) |

Prefixes of long names (`--verb`) are what GNU accepts, so the coreutils
need them. They have a cost: a script that writes `--verb` breaks when a
second `--verb...` option is added. `argparse` accepts prefixes by
default; `clap` and Go's `flag` don't. This is a decision (LN-241).

### 4.7 Different shapes ("overloading")

Lane has no overloading (R57), and a command doesn't need it. Elsewhere:
`argparse` has `nargs="?"`, `action="append"`, and
`add_mutually_exclusive_group`; `clap` has `Option<T>`, `Vec<T>`, and
`ArgGroup`; Swift's `ArgumentParser` has optional properties and an
`EnumerableFlag` for exclusive flags; Go's `flag` has none of these, and
each program checks by hand. Lane gives each kind of variation one
declared form, using the types it already has:

- **An optional value**: a `default`, or a nullable field (absent is
  `null`):
  ```
  option width__columns_i_n range 1 .. 4096 {
      short "-w";
      long "--width";
      placeholder "COLS";
      help "use COLS columns instead of 80";
  }
  ```
- **A value that may be left off** (`--color` or `--color=WHEN`): `bare`
  gives the value of the option written alone:
  ```
  option colour__colour_mode {
      long "--color";
      placeholder "WHEN";
      default NEVER__COLOUR_MODE;
      bare ALWAYS__COLOUR_MODE;
      help "colour the output; WHEN can be 'always', 'auto', or 'never'";
  }
  ```
  A choice read from a word needs the word for each member, declared in
  the recipe beside the choice (`word "always" is ALWAYS__COLOUR_MODE;`),
  since members' names are upper case and carry `__`.
- **Repeated values**: a queue (`files__file_name_queue[1024]`,
  `patterns__pattern_queue[64]`).
- **Exclusive flags, last one wins**: a choice-typed option
  (`headers__header_mode` above; `nl -n ln|rn|rz` as a choice with three
  words).
- **Exclusive options with values, only one allowed**: an outcome-typed
  option (4.8, `cut -b | -c | -f`). Two given is a usage error with the
  `conflict` words; none, with the `missing` words.
- **Operands of different shapes**: optional operands are filled from
  the left with what the required ones leave. `seq LAST`, `seq FIRST
  LAST`, and `seq FIRST INCREMENT LAST` are one declaration:
  ```
  command seq_command {
      summary "Print numbers from FIRST to LAST, in steps of INCREMENT.";
      usage_status 1;
      operand first__count_i range -999_999_999_999_999_999 .. 999_999_999_999_999_999 {
          placeholder "FIRST";
          default 1;
          invalid "invalid floating point argument";
      }
      operand increment__count_i range -999_999_999_999_999_999 .. 999_999_999_999_999_999 {
          placeholder "INCREMENT";
          default 1;
          invalid "invalid floating point argument";
      }
      operand last__count_i range -999_999_999_999_999_999 .. 999_999_999_999_999_999 {
          placeholder "LAST";
          invalid "invalid floating point argument";
      }
  }
  ```
  One word fills `last__count_i`; two fill `first__count_i` and
  `last__count_i`; three fill all. Four is "seq: extra operand '4'",
  none is "seq: missing operand". This is how `argparse` matches optional
  positional arguments. Today's `seq` spends 40 lines on it.

  One loss: GNU's `seq 1 00 5` says "invalid Zero increment value: '00'",
  quoting the word as written, and a typed field keeps the number, not
  the word. The program would write `'0'`. Messages that quote the
  original word need the word kept beside the value; this is part of
  LN-243.

### 4.8 `cut`: the harder case

`cut` needs exactly one of `-b LIST`, `-c LIST`, `-f LIST`; a delimiter of
one byte; two options that make sense only with fields; a long-only
option with a value; and GNU's messages for each mistake.

The recipe:

```
type file_name is bytes[4096];
type option_value is bytes[4096];
type one_byte is bytes[1];

// What `cut` cuts, and its list.
outcome cut_selection {
    BYTES__CUT_SELECTION gives bytes_list__option_value,
    CHARACTERS__CUT_SELECTION gives characters_list__option_value,
    FIELDS__CUT_SELECTION gives fields_list__option_value,
}

command cut_command {
    summary "Print selected parts of lines from each FILE to standard output.";
    usage_status 1;
    option selection__cut_selection {
        conflict "only one type of list may be specified";
        missing "you must specify a list of bytes, characters, or fields";
        BYTES__CUT_SELECTION {
            short "-b";
            long "--bytes";
            placeholder "LIST";
            help "select only these bytes";
        }
        CHARACTERS__CUT_SELECTION {
            short "-c";
            long "--characters";
            placeholder "LIST";
            help "select only these characters";
        }
        FIELDS__CUT_SELECTION {
            short "-f";
            long "--fields";
            placeholder "LIST";
            help "select only these fields; also print any line that contains no delimiter character, unless the -s option is specified";
        }
    }
    option delimiter__one_byte_n {
        short "-d";
        long "--delimiter";
        placeholder "DELIM";
        invalid "the delimiter must be a single character";
        help "use DELIM instead of TAB for field delimiter";
    }
    option only_delimited__flag {
        short "-s";
        long "--only-delimited";
        help "do not print lines not containing delimiters";
    }
    option complement__flag {
        long "--complement";
        help "complement the set of selected bytes, characters or fields";
    }
    option output_delimiter__option_value_n {
        long "--output-delimiter";
        placeholder "STRING";
        help "use STRING as the output delimiter; the default is to use the input delimiter";
    }
    option zero_terminated__flag {
        short "-z";
        long "--zero-terminated";
        help "line delimiter is NUL, not newline";
    }
    option ignored__flag {
        short "-n";
        help "(ignored)";
    }
    operand files__file_name_queue[1024] {
        placeholder "FILE";
        default "-";
        help "With no FILE, or when FILE is -, read standard input.";
    }
}
```

`delimiter__one_byte_n` holds at most one byte, so `-d ab` is refused by
the runtime with the `invalid` words, in argument order, as GNU refuses
it while reading options. `-d ''` is a `one_byte` of size 0, which `cut`
reads as the byte 0, as GNU does.

The start:

```
// Cuts each file named as its arguments say. Gives 1 for a usage error
// found here, a bad list, or a file that couldn't be read, else 0.
procedure cut_status__count_i(arguments__cut_command) range 0 .. 1 {
    constant DELIMITER__ONE_BYTE_N := arguments__cut_command.delimiter__one_byte_n;
    constant OUTPUT__OPTION_VALUE_N := arguments__cut_command.output_delimiter__option_value_n;
    variable list__option_value;
    variable bytes__flag := true;
    variable delimiter__bits8 := TAB__BITS8;
    variable end__bits8 := NEWLINE__BITS8;
    variable output__option_value := "";
    variable delimited__flag := true;
    variable list__cut_list;
    start context_selection on arguments__cut_command.selection__cut_selection {
        BYTES__CUT_SELECTION {
            list__option_value := arguments__cut_command.selection__cut_selection.bytes_list__option_value;
            leave context_selection;
        }
        CHARACTERS__CUT_SELECTION {
            list__option_value := arguments__cut_command.selection__cut_selection.characters_list__option_value;
            leave context_selection;
        }
        FIELDS__CUT_SELECTION {
            list__option_value := arguments__cut_command.selection__cut_selection.fields_list__option_value;
            bytes__flag := false;
            leave context_selection;
        }
    } end context_selection
    start context_mix if bytes__flag and (DELIMITER__ONE_BYTE_N is not null) {
        write_usage_error("an input delimiter may be specified only when operating on fields");
        return 1;
    } else if bytes__flag and arguments__cut_command.only_delimited__flag {
        write_usage_error("suppressing non-delimited lines makes sense\n\tonly when operating on fields");
        return 1;
    } else {
        // The options go together.
        leave context_mix;
    }
    end context_mix
    start context_delimiter on DELIMITER__ONE_BYTE_N {
        null {
            leave context_delimiter;
        }
        not null {
            // `-d ''` is the byte 0.
            delimiter__bits8 := 0x0;
            start context_byte if DELIMITER__ONE_BYTE_N.size() == 1 {
                delimiter__bits8 := DELIMITER__ONE_BYTE_N[first];
                leave context_byte;
            } end context_byte
            leave context_delimiter;
        }
    } end context_delimiter
    start context_zero if arguments__cut_command.zero_terminated__flag {
        end__bits8 := 0x0;
        leave context_zero;
    } end context_zero
    list__cut_list := parsed__cut_list(list__option_value, arguments__cut_command.complement__flag);
    start context_refused if list__cut_list.failure__count_i > 0 {
        write_failure(list__cut_list, list__option_value, bytes__flag);
        return 1;
    } end context_refused
    start context_lines if (not bytes__flag) and (delimiter__bits8 == end__bits8) {
        write_error("cut: a delimiter that also ends lines is not supported yet\n");
        return 1;
    } end context_lines
    // The output delimiter: as given (empty is the byte 0), or the input
    // delimiter.
    start context_output on OUTPUT__OPTION_VALUE_N {
        null {
            output__option_value := output__option_value.add(delimiter__bits8);
            delimited__flag := false;
            leave context_output;
        }
        not null {
            output__option_value := OUTPUT__OPTION_VALUE_N;
            start context_empty if OUTPUT__OPTION_VALUE_N.size() == 0 {
                output__option_value := output__option_value.add(0x0);
                leave context_empty;
            } end context_empty
            leave context_output;
        }
    } end context_output
    return run_status__count_i(arguments__cut_command.files__file_name_queue, list__cut_list, bytes__flag, delimiter__bits8, output__option_value, delimited__flag, arguments__cut_command.only_delimited__flag, end__bits8);
}
```

(`TAB__BITS8` and `NEWLINE__BITS8` are package constants, as in `head`.)
`parsed__cut_list`, `write_failure`, `cut_bytes`, and `cut_fields` keep
their bodies; their `name__bits8[]` parameters take a `file_name`, which
passes its used part. `run` becomes `run_status__count_i`, which takes
the queue of names and gives 1 if a file failed.

`write_usage_error(message)` is a built-in procedure for usage errors the
program finds itself, such as two options that don't go together. It
writes GNU's two lines to standard error with the program's name (`cut:
an input delimiter ...` and `Try 'cut --help' for more information.`);
the program then returns its status.

**Side by side with today's `projects/coreutils/cut.lane`:** today's
`main` is 240 lines (lines 575 to 815): the option loop, short and long
names, prefixes, `=VALUE`, values in the next word, each GNU message,
and `set_exit_status` before each `return`. Proposed: about 80 lines in
the start and 75 in the recipe. The `common::options` package (130 lines,
used by `cut` and `tail`) goes once `tail` moves to a command too. An
excerpt of what goes away:

```
start context_letters for letter__bits8 in WORD__BYTE_CHUNK.bytes__bits8[first + 1 .. first + (SIZE__COUNT_I - 1)] {
    constant AT__COUNT_I := context_letters.restarts() + 1;
    start context_letter if (letter__bits8 == byte_of__bits8("b")) or (letter__bits8 == byte_of__bits8("c")) or (letter__bits8 == byte_of__bits8("f")) or (letter__bits8 == byte_of__bits8("d")) {
        takes__count_i := 1;
        ...
        // The value: the rest of the word, or the next argument.
        start context_where if (AT__COUNT_I + 1) < SIZE__COUNT_I {
            holder__count_i := k__count_i;
            skip__count_i := AT__COUNT_I + 1;
            leave context_where;
        } else if (k__count_i + 1) < argument_count() {
            k__count_i++;
            holder__count_i := k__count_i;
            leave context_where;
        } else {
            write_missing_argument("cut", letter__bits8);
            set_exit_status(1);
            return;
        }
        end context_where
        ...
```

Error order. GNU's `cut` refuses `-d ab` while reading options, and
reports a missing list after. The runtime reads arguments in order, as
`getopt` does, and checks `missing` after the last one, so the order
matches. The program's own checks (`write_usage_error`) come after both,
as GNU's do.

### 4.9 Programs that read their words raw

`echo` doesn't use `getopt`: `-n` counts only before the first word, and
`--` is printed. A command that declares no options does no option
processing: every argument is an operand, `--` included:

```
command echo_command {
    summary "Echo the STRING(s) to standard output.";
    usage_status 1;
    operand words__option_value_queue[4096] {
        placeholder "STRING";
        help "the words to write, after any options -n, -e, -E";
    }
}
```

`echo` then reads `-n`, `-e`, and `-E` from the front of the queue as it
does today. `--help` is not generated for such a command, since `echo
--help` must print `--help` when other words follow. Elsewhere: `clap`
does this with `trailing_var_arg` and `allow_hyphen_values`, and
`argparse` with `nargs=argparse.REMAINDER`; C programs such as GNU's
`echo` skip `getopt` and read `argv` themselves.

---

## 5. The rest of the process interface (LN-163 to LN-170)

Section 13.10 lists the provisional built-ins. Each, with the proposal:

| Today | Proposal | Why |
|---|---|---|
| `argument_count()`, `argument(k)` | **Replace** by the command (section 4) | The parser lives in one place |
| `set_exit_status(n)` | **Replace** by the main procedure's result (section 3) | A hidden global (R53) |
| `write_output(x)`, `write_error(x)` | **Keep the names**; text, bytes, or a character; no numbers | Holes format numbers |
| `print(x)` | **Retire**, in favour of `write_output("{x}\n")` | Two ways to write to standard output |
| `standard_input()` | **Keep**; gives a `File` | |
| `open_file`, `create_file`, `append_file` | **Keep**, as procedures that give `open_result`; the payload is an opaque `File` | A file number can be forged (LN-167) |
| `read_chunk(file)` | **Keep**; `DATA` gives a `chunk` (`bytes[65_536]`) | `.size()` and views replace `[first .. first + (X.size__count_i - 1)]` |
| `close_file(file)` | **Keep** | |
| `write_file(file, x)` | **Keep**, as a procedure that gives `write_result` | |
| `byte_chunk` record | **Replace** by a built-in `bytes` type | Same layout, general capacity |
| `current_folder()` | **Keep**, as a procedure; `FOUND` gives a `path` (`bytes[4096]`) | |
| `read_file(path)`, `file_length(path)` | **Redesign** as procedures (LN-201), paths from the current folder | Functions must not read the world (R37) |

### 5.1 Standard output and standard error

Elsewhere: C writes with `fputs (s, stdout)` and `fprintf (stderr,
...)`; Rust with `print!` and `eprint!`, or `io::stdout().write_all`,
which gives a `Result`; Ada with `Put` and `Put (Standard_Error, ...)`;
Go with `fmt.Print` and `os.Stderr.Write`.

- **Keep `write_output` and `write_error`.** The names say which stream,
  and they read well.
- **They take text, bytes, or a character, and write exactly that.** The
  whole-number form goes: `write_output("{count__count_i}")` says the
  same thing, and holes can say width, base, and grouping, which the
  number form can't. One way to write a number.
- **Retire `print`.** Today it writes a value and a newline, and trims
  padding. Under the proposal there is no padding, and
  `write_output("{x}\n")` writes the same. Keeping both would be two
  ways to write to standard output. The AoC programs call `print` 191
  times; the change is mechanical.
- No outcome: a program can do nothing useful when standard output fails.
  As today, a closed pipe ends the program (`SIGPIPE` on Linux, L1022 in
  `lane run`). Writing to a file gives an outcome (5.2), because a
  program can report a full disk.
- Under R72 these come from a standard-library package that a program
  imports, so an embedded program without a console has none.

### 5.2 Files and outcomes

Elsewhere: C's file descriptors are plain `int`s anyone can make up, and
`FILE *` can be used after `fclose`. Ada's `File_Type` is **limited
private**: a program can't build, copy, or inspect one, only get it from
`Open`. Rust's `File` is owned and closed when dropped. Zig's `File`
wraps a handle a program could build.

- **Keep the outcomes** (`open_result`, `read_result`, `write_result`,
  with `file_error`): failure is an outcome, never a crash (R38).
- **An opaque `File` handle**, as Ada's: a record whose fields are
  private, so a program can't build one, only receive it from
  `open_file`, `create_file`, `append_file`, or `standard_input()`. A
  file can't be forged (LN-167). Closing twice or reading after closing
  gives `FAILED` with `OTHER`, as reading a bad number does today.
  Checking that every opened file is closed on every path (as R62 checks
  DMA buffers) is possible later.
- **Procedures, not functions.** They act on the world, so only
  procedures call them (L0622); under 3.3 (B) they are simply procedures
  that give an outcome. A program's own procedures can do the same, so a
  helper that opens a settings file can give back an outcome.
- **One path base.** `open_file` reads paths from the current folder,
  and `read_file` from the program's folder. That is two rules for one
  idea. Proposed: every path is from the current folder, and `lane run`
  keeps AoC working by running each day from its own folder, or the day
  passes its folder.

### 5.3 Bytes

Elsewhere: Python 3 split `bytes` from `str` after years of Python 2
mixing them. Rust has `[u8]` and `str` (checked UTF-8); Go's `string` may
hold any bytes, so a string is not known to be text; Ada streams use
`Stream_Element_Array`.

- **A built-in `bytes` type**, the same shape as text (1.13) but holding
  `bits8`: `type file_name is bytes[4096];`, `variable buffer__bytes[512]
  := "";`. It has a capacity in brackets, `.length`, `.size()`, views,
  for-each over its used part, `add`, and `==`. It replaces `byte_chunk`,
  which is the same thing with a fixed 64 KiB capacity and a hand-written
  size field (LN-165).
- **Text to bytes is exact**, because ASCII is a subset of bytes. So, as
  with an exact unit conversion (R25), it happens where a value is stored
  or passed (`variable name__file_name := "standard input";`), and text
  compares with bytes (`name__file_name == "-"`). A hole that holds bytes
  makes the literal bytes, so `write_output("==> {name__file_name}
  <==\n")` writes a file name with any bytes in it.
- **Bytes to text can fail** (a byte above 127), so it is a nullable
  result: `to_text(name__file_name)` is null if a byte isn't ASCII.
- **UTF-8** (LN-170) stays undesigned. It belongs to bytes, not to text:
  a later library can decode and check it. Text stays 7-bit ASCII (R21).

`common::bytes`'s `same_text__flag` and `starts_with_text__flag` become
`==` and `starts_with`, and `number__count_i_n` becomes the command's
typed options for arguments and `parse_integer` on bytes for data.

### 5.4 The current folder

Elsewhere: C's `getcwd`, Rust's `std::env::current_dir()` (a
`Result<PathBuf>`), Python's `os.getcwd()`, Go's `os.Getwd()`, Ada's
`Ada.Directories.Current_Directory`. All of them say "directory".

- **Keep `current_folder()`**, as a procedure (it reads the world) that
  gives `folder_result`: `FOUND` with a `path` (`bytes[4096]`, Linux's
  `PATH_MAX`), or `FAILED`.
- **One word.** Lane says "folder" in `current_folder` and the design
  notes, and "directory" in `IS_A_DIRECTORY__FILE_ERROR`. Proposed:
  "folder" throughout (plainer, R90), so `IS_A_FOLDER__FILE_ERROR` and
  `NOT_A_FOLDER__FILE_ERROR`. Messages still print GNU's "Is a
  directory", which is the tool's output, not Lane's vocabulary.
- Changing the folder (`chdir`, LN-178) is still to come.

---

## 6. New reserved words

R93 reserves every keyword everywhere. The proposal adds:
- formatting (section 2): `as`, `format`, `hex`, `binary`, `octal`,
  `places`, `grouped`, `signed`, `width`, `left`, `right`, `zeros`,
  `labelled`, `label`;
- commands (section 4): `command`, `option`, `operand`, `short`, `long`,
  `obsolete`, `placeholder`, `default`, `invalid`, `conflict`, `missing`,
  `bare`, `help`, `summary`, `usage_status`, `word`.

Value names always hold `__`, so these can't clash with them. They can
clash with type names (a record named `Width`, a choice named `Binary`),
which a recipe would then rename.

`as` is new to Lane. In Rust it is a cast that may cut a value; in
Python it binds a name. In Lane it would mean only "shown as", inside a
hole and a `format`. A Rust reader of `{x as hex}` reads it correctly,
so it is not a false friend in the sense of R27, but the owner may
prefer another word (`shown`).

The alternative to keywords for commands is a record literal of a
language-provided type (`short__text := "-n",`), which adds no keywords
but reads worse on every line. The proposal prefers the keywords.

## 7. Effort

Rough, in agent time and tokens:

| Piece | Agent time | Tokens |
|---|---|---|
| Text and bytes as types (checker, VM, tree-walker, native, layouts, tests) | 6 to 10 hours | 15 to 30 million |
| Migrating AoC and coreutils to the new text | 2 to 3 hours | 3 to 6 million |
| Holes and format words, with `lane formats` | 4 to 6 hours | 10 to 15 million |
| Procedures that give a result; start rules; bakery `program` | 2 to 4 hours | 5 to 10 million |
| Commands: declaration, runtime parser, `--help`, messages | 6 to 10 hours | 15 to 25 million |
| Rewriting the 21 coreutils on commands and checking the 340 cases | 4 to 6 hours | 10 to 15 million |

---

## Decisions for the owner

Each has an entry in the findings register with status `decision
needed`.

| ID | Decision | Options | Recommended |
|---|---|---|---|
| LN-230 | Text and character arrays | (a) text is its own type (capacity, stored length), character arrays are plain arrays; (b) keep padded text, cache its length; (c) character arrays only, text in a library | (a) |
| LN-231 | How text is declared and indexed | (a) capacity in brackets, `.length` capacity, `.size()` used, positions only in the used part, arrays of text through named types; (b) a `capacity N` clause | (a) |
| LN-232 | Text too long for its destination | (a) compile error when known, otherwise a proof on `.size()`, checked while running in development, refused by `--proven`; (b) a built-in fit outcome; (c) truncate | (a) |
| LN-233 | Comparing text and character arrays | (a) text by content (different sizes unequal), arrays only at equal lengths, text against characters through a window; (b) arrays of different lengths are simply unequal | (a) |
| LN-234 | Building and converting text | (a) `t := t.add(x)`, views to shorten, `to_text` and `to_characters`, a literal fills a character array only at its exact length; (b) add `+` for joining | (a) |
| LN-235 | Holes in text literals | (a) names and field paths only, `\{` and `\}` escapes; (b) any expression in a hole | (a) |
| LN-236 | Format words | (a) words after `as` in a fixed order (unit, base, `places`, rounding, `grouped`, `signed`, `width`, `labelled`), R105 grouping, numbers in formats are sizes; (b) a code mini-language like `{x:>6.2}` | (a) |
| LN-237 | Setting formats once | (a) global defaults in the bakery; (b) formats attached to units; (c) named formats in recipes, used by name | (c) |
| LN-238 | The start and its exit status | (A) a single exception: the main procedure may give a status; (B) procedures may give one result, read only as a whole declaration, assignment, or `return`, and the start is a function or procedure that may give its status; (C) keep `set_exit_status` | (B) |
| LN-239 | Exit status values | Start's range must lie in 0 to 255; no result is 0; a run-time stop gives (a) 70 (`EX_SOFTWARE`), (b) 1 as today, (c) 101 like Rust | (a) |
| LN-240 | Where arguments are declared | (a) a `command` in a recipe, given to the start as one record parameter; (b) the same, as separate parameters; (c) a `getopt`-like library over raw arguments | (a) |
| LN-241 | GNU conventions in the runtime | Clustering, `--`, `--name=value`, options after operands, `-` as an operand, the negative-number rule: all as GNU. Long-name prefixes: (a) accept, as GNU and `argparse`; (b) exact names only, as `clap` and Go | (a) |
| LN-242 | Different shapes of arguments | (a) defaults and nullable fields, queues, choice options (last wins), outcome options (one only), optional operands filled from the left; (b) declared alternative shapes | (a) |
| LN-243 | Help, version, and usage errors | (a) generated from the declaration in GNU's words, with `usage_status` and `write_usage_error`; messages that quote the original word keep it beside the value; (b) each program writes its own | (a) |
| LN-244 | Writing to standard output and error | (a) keep `write_output` and `write_error` for text, bytes, and characters, drop the number form, retire `print`; (b) keep all as today | (a) |
| LN-245 | Files | (a) keep the outcomes, an opaque `File` handle, procedures only, one path base (the current folder); (b) keep file numbers | (a) |
| LN-246 | Bytes | (a) a built-in `bytes` type shaped like text, replacing `byte_chunk`; text to bytes exact and implicit, bytes to text nullable; (b) keep `byte_chunk` | (a) |
| LN-247 | The current folder | (a) keep `current_folder()` as a procedure giving a `path`, and say "folder" throughout (rename the `file_error` members); (b) say "directory" throughout, as other languages do | (a) |
| LN-248 | New reserved words | (a) accept the words of section 6, with `as` for holes; (b) another word than `as` (`shown`); (c) record-literal commands instead of command keywords | (a) |

These existing entries are also answered here, with the recommendation
they already carry:
- LN-205: text may be nullable as a whole; arrays and collections never
  are (1.11);
- LN-212: map keys and set items are never nullable (1.12).
