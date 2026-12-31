# Keyword and vocabulary review

This is the list of Lane's words, the words proposed, and the questions
for the owner. Go through the questions in chat, a few at a time.

Sources: the lexer's `KEYWORDS` table (`language/stage0/src/lexer.rs`),
`grammar.md`, R27 (each word has one meaning, no false friends), R93
(reserved everywhere), and the findings named in each question.

A note on names. Value names always hold `__` (`speed__knots_q`), so a
lowercase single word can never be a value name. A reserved word can
only clash with a type name (`Core`, `Clock`, `Step`), a record, or a
choice. That is what a reserved word really costs.

---

## 1. The current reserved words

62 words (`out` was retired by K6; `ordered` came with LN-300), in any case (R28). Each is reserved everywhere in its own kind of text (R93, K11): the proof-line words only inside a proof line, `ordered` only in recipes and `.liner` specs, every other word in all source. The bakery's scheduling words and `channel` and `shared` are listed as planned (LN-512). The lexer
table marks each as declaration, control, operator, contract, literal,
collection, or other. Words with two or more meanings are marked **TWO**
or **MANY**.

### Declarations

| Word | Meaning |
|---|---|
| `constant` | Declares a constant, known when compiling or worked out while running (see K2). |
| `variable` | Declares a variable. |
| `function` | Declares a function. |
| `procedure` | Declares a procedure. |
| `void` | An empty parameter list: `f(void)`. |
| `record` | Declares a record in a recipe. |
| `choice` | Declares a choice in a recipe. |
| `ordered` | Before `choice`: its members compare by their order, `<` and `maximum` (LN-300); reserved only in recipes and specs (K11). |
| `type` | Declares a named text type: `type Name is text[40];`. |
| `unit` | Declares a unit in a recipe. |
| `equals` | A unit's exact conversion: `unit feet equals 381/1_250 * metres;`. |
| `reading` | A reading scale: `is reading of kelvin offset ...`. |
| `offset` | The offset of a reading scale. |
| `outcome` | Declares an outcome in a recipe. |
| `gives` | An outcome member's payload: `WIRE__X gives (...)`. |
| `encoding` | Declares a choice's outside values, or a record's bit layout, at a boundary. |
| `unused` | Bits of a bit layout that are no field's: written 0, ignored when read (LN-278; the word is K1). |
| `use` | Imports items from another package. |
| `local` | Names a package of this project in `use`. |
| `lib` | Names a pinned package in `use`. |
| `range` | A whole number's range: `range 0 .. 9`, `range ?` (LN-010). |
| `delta` | A fixed-point value's step: `delta 0.01`. |
| `order` | A set's sort order. |
| `ascending`, `descending` | A sort direction inside `order`. |

### Words with more than one meaning

| Word | Meanings |
|---|---|
| `start` | Opens a context: `start context_x ...`. It named the program's entry point too, until K10 renamed that the main procedure (bakery key `main:`, command line `--main`). |
| `end` | Closes a context: `end context_x`. One meaning. |
| `for` **TWO** | The for-each head `start c for x in a`. A proof quantifier `for all` (decided, LN-551). Views no longer use it (LN-010). See K14. |
| `all` **TWO** | A fill `{ all := v }`. A proof quantifier `for all`. Never in an index: a dimension an index doesn't name is whole (LN-2600). See K13. |
| `on` **TWO** | The branch head `start c on value { ... }`. Also a bakery key (`on: samples`). See K16. |
| `narrow` | Checked narrowing, `start c on narrow(raw to dest) { ... }` (LN-547). |
| `is` **MANY** | Null test `x is null`. Dimension mapping `x is row`. A unit's definition. A type's definition. See K15. (An encoding member and a bit field are written `:=` now, L0836.) |
| `of` **TWO** | `reading of kelvin` and `encoding x of Type`. See K5. |
| `to` | One meaning: checked narrowing, `narrow(raw to dest)` (K9). Ranges are written `a .. b` (LN-010). |
| `null` **MANY** | A value, a branch label (`on` arms), and the discard target `null := f();`. LN-005 keeps these as one idea: "no value". |
| `not` **TWO** | The operator, and in the label `not null`. Needs brackets beside `and`/`or` (LN-007). |
| `first`, `last` **TWO** | An index anchor: `x[first + i]`. A collection method: `q.first()`. |
| `in` | For-each only: `for x in a`. Not a parameter mode. |

### Control and contracts

| Word | Meaning |
|---|---|
| `return` | Leaves a function or procedure, with a value if it gives one. |
| `leave` | Exits a named context. |
| `restart` | Goes round a named context again. |
| `if`, `else` | Conditions, as a context head or an arm. |
| `compare` | The three-way comparison, `start c on compare(a, b) { ... }` (LN-008, built). |
| `requires`, `ensures` | Proof lines after a signature: `-- requires c;`, `-- ensures c;` (LN-206). |
| `decreases`, `invariant` | Proof lines: a loop's measure and invariant, first in its block; `invariant` also a variable's predicate after its declaration (LN-012, LN-546). |
| `recursion` | Proof line: `-- recursion <= N;` (LN-550); refused while R5 stands. |
| `derives`, `from` | Proof line: `-- derives x from (a, b);` (LN-543). |

### Operators and values

| Word | Meaning |
|---|---|
| `and`, `or`, `xor`, `not` | Logic. |
| `rem`, `mod` | Remainder and modulus. |
| `true`, `false` | Booleans. |

### Collection kinds

`queue`, `set`, `map`. Each is only the last word of a name
(`todo__point_queue`). Reserved so it keeps that one meaning.

---

## 2. Proposed new words

Words marked (decided) have an owner answer. Words with no mark wait on
this review.

### Concurrency (LN-512, proposal section 9)

- Source, as the last word of a connection's name: `channel`, `shared`.
  (`shared` may become another word: K7. `channel` may become another
  word: K8.)
- Bakery only (recommended): `task`, `interrupt`, `step`, `initial`,
  `every`, `separation`, `deadline`, `budget`, `vector`, `clock`, `core`.
  Reused: `on`, `offset`, `range`, `program`.
- Refused (decided, LN-510): `within`.
- Built-in names, not keywords: `latest`, `publish`, `send`, `received`,
  `release_time`, `clock_time`, `Send_Result`, `.dropped()`.

### Hardware and calibration (LN-573, proposal section 10)

- Source, as the last word of a name: `device` (decided: the ending is
  `_device`, not `_register`).
- Built-in names: `read_device`, `write_device`.
- Bakery, target, and layout block kinds: `chip`, `region`,
  `dma_stream`, `calibration`, `axis`, `calibration_tool`, `layout`,
  `field`.
- Their keys: `address`, `at`, `reads`, `writes`, `reset`,
  `read_clears`, `set_and_clear`, `owner`, `data_register`, `sender`,
  `receiver`, `mode`, `check`, `points`, `working_region`. (`encoding`
  is also a key; it is already a keyword.)

### Bit packing (LN-278)

- `unused`, for bits that are not a field: built (design notes 5.9); renamed from `reserved` (K1, decided).

### Prover (proposal section 4.11)

- Now reserved (prover phase 1, in section 1): `decreases` (LN-012;
  spelling K3), `invariant` (LN-546), `derives` (LN-543; replaces
  `depends`), `from` (needed by `derives x from (a, b)`), `recursion`
  (LN-550).
- Now reserved (prover phase 2): `narrow` (LN-547), with `to` (K9), so
  `into` is not needed.
- Reused: `on`, `for`, `all` (LN-551: `for all k in a .. b: c`).
- Dropped: `depends`, `global`, `assume`.

### Text formatting and commands (proposal section 6, LN-248)

- Decided: no `as` in holes and no format keywords. Option names mean
  something only inside a format. (`as` renames an import, R119,
  LN-1011, LN-668; LN-248 refused it only in holes.)
- Still listed by the proposal and still to confirm (K11):
  `command`, `positional` (decided over "operand", LN-240), `option`,
  `short`, `long`, `obsolete`, `placeholder`, `default`, `invalid`,
  `conflict`, `missing`, `bare`, `help`, `summary`, `usage_status`,
  `word`. Rejected with it: `format`, `hex`, `binary`, `octal`,
  `places`, `grouped`, `signed`, `width`, `left`, `right`, `zeros`,
  `labelled`, `label`.

### Bakery redesign (LN-473, proposal section 5)

- `package` (decided: one word for a `.liner` spec plus a `.lane` body;
  "library" and "package" are dropped). Needs the `use` word: K12.
- Block kinds the redesign proposes: `project`, `dependency`, `format`,
  `target`, `program`, `lints`, `limits`, `profile`. Bakery only, with
  `start` allowed as a key.

### Array operations (LN-590 to LN-599)

- No keywords. `where` was not chosen.
- Reserved helper names, not keywords: `sum`, `minimum`, `maximum`,
  `count_of`, `all_of`, `any_of`, `each` (K18).
- `count`: the one built-in unitless unit (LN-471), not a keyword (K18).

### Totals

- Source words: 7 still to add (`channel`, `shared`, `device`,
  `package`, `command`, `positional`, `option`);
  `unused` (K1), `decreases`, `invariant`, `derives`, `from`, `recursion`,
  and `narrow` are built, and `into` is not needed (K9).
- Bakery-only words: about 42.
- Helper names: 7.
- Command words still to confirm: 14.

---

## 3. Questions for the owner

Each question has options, a small Lane example, how other languages say
it, and a recommendation. The examples are sketches, not final syntax.

### K1. The word for unused bits (LN-278)

**Answer:** decided (owner, 2026-11-27): `unused`.

What do we call bits that are not a field? Options:

- (a) `reserved`.
  `reserved := bits[first + 13 for 3],` (built)
- (b) `unused`.
  `unused := bits[first + 13 for 3],`
- (c) `unassigned`.
  `unassigned := bits[first + 13 for 3],`

Others: SVD and datasheets say "reserved". CAN DBC says "unused". C
bit-fields use a field named `reserved`. Ada has no word; people name a
field `Unused`. Rust and SPARK have none.

"Reserved" clashes with our own meaning of "reserved word" and, in a
datasheet, it means "do not touch". We write 0 and ignore it, which is
"unused". Recommend (b) `unused`. If you want the datasheet word, (a).

### K2. One word for both kinds of constant (LN-003)

**Answer:** decided (owner, 2026-11-27): (a) `constant` for both.

`constant` is the word for a value known when compiling and for one
worked out while running. Both are UPPER. The compiler tells them
apart. Is one word right? Options:

- (a) `constant` for both.
  `constant LIMIT__COUNT_I := 10;` and `constant TOTAL__COUNT_I := f(x);`
- (b) a second word for run-time ones, such as `fixed`.
  `fixed TOTAL__COUNT_I := f(x);`
- (c) one word, with the compiler saying which in `lane check` output
  only.

Others: Ada `constant` covers both (static or not). C `const` covers
both. Rust `const` is compile-time and `let` is run-time. SPARK is like
Ada.

Recommend (a): it is the Ada way, and the reader needs to know "fixed
after this line", not when. A second word breaks "one way" (R27).

### K3. The word for a loop's shrinking measure (LN-012, LN-548)

**Answer:** decided (owner, 2026-11-27): (a) `decreases`.

Today's decision is `-- decreases n;`. Is it the right word? Options:

- (a) `decreases`.
  `-- decreases remaining__count_i;`
- (b) `variant`.
  `-- variant remaining__count_i;`
- (c) `bound`.
  `-- bound remaining__count_i;`

Others: Dafny `decreases`. SPARK `Loop_Variant (Decreases => N)`.
Why3 and ACSL `variant`. Ada, C, Rust have none.

Recommend (a). It says what must happen: the number goes down. `variant`
needs a maths course. `bound` reads like a limit, which it is not.

### K4. `positional` (LN-240)

**Answer:** decided (owner, 2026-11-27): (a) `positional` for command arguments only; docs and messages call `grid[][]` "unnamed dimensions".

Decided over "operand". Does the word fit, given it also names a
second thing in our docs (a positional `grid[][]` declaration, L0633)?
Options:

- (a) keep `positional` for command-line arguments only; call the other
  thing "unnamed dimensions" in docs and messages.
  `positional files__text_queue;`
- (b) keep it, and keep the other use. Two meanings for the reader.
- (c) `argument` for the command word.
  `argument files__text_queue;`

Others: Python `argparse` and Rust `clap` say "positional". GNU and
POSIX say "operand". Ada has "positional association".

Recommend (a): only the doc wording changes.

### K5. Word order of `encoding` (LN-301)

**Answer:** decided (owner, 2026-11-27): (b) type first, `encoding Head_Status exit_code { ... }`; `of` then keeps one meaning (`reading of`).

Today: `encoding exit_code of Head_Status { SUCCESS__HEAD_STATUS := 0, }`.
Options:

- (a) keep: boundary first, then `of`, then the type.
  `encoding exit_code of Head_Status { ... }`
- (b) type first.
  `encoding Head_Status exit_code { ... }`
- (c) type first, with `of` kept.
  `encoding of Head_Status exit_code { ... }`

Others: Ada puts the type first: `for Head_Status use (SUCCESS => 0);`.
C writes the values inside the enum. Rust attaches `#[repr(u8)]` to
the type.

The use site is `encoded(value, exit_code)`, boundary last. Recommend
(a): it reads as English, "the exit_code encoding of Head_Status". It
also gives `of` a second meaning with `reading of`; both mean "belonging
to".

### K6. `out` (LN-007)

**Answer:** decided (owner, 2026-11-27): (b) retire `out`; the parser still explains `in`/`out` before a parameter.

`out` has no meaning in Lane. It is reserved so `procedure f(out x)`
gets a clear error. Options:

- (a) keep it reserved.
  `out` can never be a name.
- (b) retire it. The parser spots `in` or `out` before a parameter name
  and gives the same message.
  `out` becomes a free word.
- (c) keep `out`, and give it a real meaning later (no).

Others: Ada has `in`, `out`, `in out`. C# has `out`. C, Rust, SPARK
don't use it as a mode word; SPARK has Ada's.

Recommend (b): it breaks R27 less. A word with no meaning is a trap.

### K7. `shared` and its verbosity (LN-512, LN-503)

**Answer:** decided (owner, 2026-11-27): keep `shared` (shorter alternatives were not shorter enough).

A shared value has one writer and the latest value is read. In source it
is a name ending: `speed__knots_shared`. Options:

- (a) `shared`. `speed__knots_shared`
- (b) `latest`. `speed__knots_latest`
- (c) `sampled`. `speed__knots_sampled`
- (d) no word in source: the bakery says it is shared and the name is
  plain. `speed__knots`

Others: ARINC 653 says "sampling port" (a message that replaces the
last), and "queuing port" for a queue. AUTOSAR says "sender-receiver,
last is best". Rust's `tokio::sync::watch`. Ada uses a protected
object, not a word on the name. C uses `volatile` and `_Atomic`.
`shared` is D's keyword and Java's `synchronized`, and in both it
suggests a lock. Ours has none.

The reader needs to know the value changes between jobs. (d) loses that
at the use site, and LN-512 option (c) has the same problem. `latest` is
already a built-in name. Recommend (c) `sampled`: it is the ARINC word
and it matches the logical-time reading (LN-503). (a) is the fallback.

### K8. `channel` (LN-512)

Options:

- (a) `channel`. `commands__text_channel`
- (b) `mailbox`. `commands__text_mailbox`
- (c) reuse `queue`. `commands__text_queue`, with the bakery saying it
  crosses tasks.

Others: Go and Rust say "channel". ARINC says "queuing port". Ada has
no word.

Recommend (a). (c) has one fewer word but gives `queue` two meanings, a
local queue and a crossing one, which have different rules (a full one
drops its oldest item, LN-504).

### K9. `into` (LN-547) and the fate of `to`

**Answer:** decided (owner, 2026-11-27): `to`, freed by `..` (`narrow(raw to dest)`).

`on narrow(raw into dest)` needs a word between the two. Ranges are now
`a .. b`, so `to` is free once `range 0 to 9` becomes `range 0 .. 9`.
Options:

- (a) new word `into`. `on narrow(raw into dest)`
- (b) reuse `to` (one meaning again, not two).
  `on narrow(raw to dest)`
- (c) a comma, no word. `on narrow(raw, dest)`

Others: Rust `x.into()`. Ada converts with `T(x)`. C casts. Python
`as`.

Recommend (b): no new word, and `to` keeps one meaning. If you want
`to` gone entirely, (a).

### K10. `start` and `end` (LN-007)

**Answer:** decided (owner, 2026-11-27): (b), the entry point is `main` (bakery `main: run__flight_log`); `start`/`end` stay for contexts. Built (LN-1140): the command line's flag is `--main`.

`start context_x ... end context_x`. `start` also names the program's
entry point (the "start procedure", the bakery key `start:`). Options:

- (a) keep both meanings as they are.
- (b) keep `start`/`end` for contexts, and rename the entry point to
  `main` (bakery `main: run__flight_log`, prose "the main procedure").
- (c) rename the context opener to `context`.
  `context context_x ... end context_x` (the name repeats the word).
- (d) `begin ... end`, as Ada and Pascal. `begin context_x`.

Others: C and Rust and Ada's entry point is `main`. Ada's `begin`
opens a body. C uses `{ }`. `start` in Ada is an unrelated word.

Recommend (b): the context word stays, and the entry point gets the
name every engineer expects.

### K11. Words reserved only in one place (LN-512, LN-248)

**Answer:** decided (owner, 2026-11-27): (b). Words are reserved everywhere in their own kind of file: bakery words in the bakery, proof words after `-- `, command words inside `command`; source words everywhere (precedent: SPARK aspect names, Frama-C ACSL annotations).

R93 says every keyword is reserved everywhere. Bakery words (`core`,
`clock`, `step`, `budget`), proof-line words (`invariant`, `decreases`,
`derives`, `from`, `recursion`), and command words (`option`, `short`,
`default`, `help`) would break R93 or take names from types (a record
called `Core`, a choice called `Default`). Options:

- (a) every word is reserved everywhere. About 80 words. A type called
  `Clock` is an error.
- (b) the bakery's words are reserved only in the bakery; a proof line's
  words only after `--`; command words only inside a `command`. Source
  words stay reserved everywhere.
- (c) (b) for the bakery only; the rest everywhere.

Others: Ada and C reserve everywhere, and C adds `_Name` forms to avoid
clashes. Rust and Python have soft keywords (`union`, `match`) and
accept the cost. SPARK's aspect names (`Pre`, `Post`) are ordinary
names in an aspect.

Recommend (b), and R93 reads "reserved everywhere in its own kind of
file". A file's grammar tells you which words are live. The editors
colour them by file kind.

### K12. The `use` word for a pinned set (LN-473)

LN-473 chose "package" for a `.liner` plus `.lane` pair. So `lib` is
now the wrong word for "from the bakery's pinned dependencies". Options:

- (a) `use pinned`. `use pinned geodesy { distance__metres_q };`
- (b) `use dependency`.
- (c) `use external`.
- (d) no word: `use geodesy { ... }` if the name is a dependency.

Today's: `use local common.parsing { ... };`.

Others: Rust `use` plus Cargo dependencies, no word at the import. Ada
`with`. Python `import`.

Recommend (a): the pair `local` and `pinned` are both adjectives, and
the bakery proposal already recommends it. The keyword count stays the
same.

### K13. `all` (LN-482, LN-010)

After LN-010 `all` means "every" in: a fill `{ all := 0 }`, a whole
dimension `[all]`, and a proof quantifier `for all k in a .. b: c`.
The view length `[6 for all]` goes. Is this one meaning? Options:

- (a) yes, "every": keep.
- (b) rename the whole dimension to `[..]`, leaving `all` for fills and
  proofs.
  `row[..]`
- (c) rename the fill: `{ every := 0 }` (no).

Others: Ada `for all` (quantifier) and `(others => 0)` for a fill.
MATLAB `x(:)`, Python `x[:]`. Rust `[..]`.

Recommend (a): one idea, one word. A check against `[..]`: with LN-010
ranges `a .. b`, `[..]` would read as an open range, which is neat but
a second way.

### K14. `for` (LN-007, LN-551)

After LN-010, `for` is the for-each head, and the quantifier `for all`.
`for n` in views goes. Options:

- (a) keep both: `start c for x in a { }` and
  `-- invariant for all k in a .. b: c`.
- (b) a quantifier without `for`: `-- invariant all k in a .. b: c`.
- (c) `forall` as one word.

Others: SPARK/Ada `for all K in A .. B => ...`. Dafny `forall`.
Python `all(...)`. Rust `iter().all(...)`.

Recommend (a): it is SPARK's own spelling, and the position (a proof
line) shows which is which.

### K15. `is` (LN-007)

One word, many uses: `x is null`, `x is row`, `unit a is b`, `type T is
text[40]`, `NAME is 0`, `0 is bits[...]`. Options:

- (a) keep: it always reads "is" or "stands for".
- (b) move the dimension mapping to another word (`x as row`: no, `as`
  renames an import, LN-668, and keeps that one meaning).
- (c) move the null test to `== null`. (`x is null` stays for no other
  test.)

Others: Python `is None`. Ada `is` in declarations (`type T is ...`).
C#: `x is null`.

Recommend (a). Every use is "this is that", and Python and C# readers
read the null test correctly.

### K16. `on` (LN-007)

`on` heads a branch (`start c on value`). The bakery uses it as a key
(`on: samples__adc_block_channel`). Options:

- (a) keep both; the bakery is another file kind (K11).
- (b) rename the bakery key (`source:`, `when:`).

Others: Ada `when`. Rust `match`. C `switch`.

Recommend (b): the bakery is being redesigned (LN-249), so renaming
costs nothing, and R27 holds without an exception.

### K17. `first` and `last` (LN-007)

An anchor in an index (`x[first + i]`) and a collection method
(`q.first()`). Options:

- (a) keep both. They mean "the first position" and "the first item".
- (b) rename the method: `q.front()` and `q.back()`.

Others: C++ `front()`/`back()`. Ada `'First`. Rust `first()`/`last()`.

Recommend (a): the same idea in two places, and the reader sees `.`.

### K18. Helper names and `count` (LN-590 to LN-599, LN-471)

`sum`, `minimum`, `maximum`, `count_of`, `all_of`, `any_of`, `each`
are built-in helpers, as `find` is. `count` is the built-in unit.
Options:

- (a) reserved names, not keywords. A function may not use them.
  `grid__count_i.sum()`
- (b) ordinary names that a package may shadow.
- (c) real keywords.

Others: Rust and Python have these as methods (`.sum()`, `sum(...)`,
`.min()`, `.max()`). Ada 2022 has `'Reduce`. C has none.

Recommend (a), as decided for `find`. Names hold `__` or `.` so nothing
clashes in practice. `count` stays a built-in name, and the recipe
shows it. `each` should be on the same list; LN-007 still names it as a
multi-role keyword, which is stale.

---

## 4. Words to retire

- `to`: goes with `range 0 .. 9` (LN-010). Or reused: K9.
- `out`: retired (K6); the parser still explains `in`/`out` before a parameter (L0624).
- `lib`: replaced by the K12 word, after LN-473.
- `for` as a view length (`[i for n]`) and `[6 for all]`: go with
  LN-010.
- `depends`: replaced by `derives` (LN-543).
- `global`, `assume`: refused (LN-545, no assume).
- `within`: refused (LN-510).
- `register`: replaced by `device` (LN-573).
- The format words: refused (LN-248). `as`: refused in holes (LN-248);
  a source keyword that renames an import on its `use` line (R119,
  LN-1011, built as LN-668).
- `otherwise`, `print`: already gone (LN-031, LN-244). Their errors
  remain.
- `compare`: kept. It is reserved and not built (LN-008); retire it if
  the three-way comparison is dropped.
- `each`: not a keyword; LN-007 should say so.
