# Lane decision sheet and build list

Status: written 2026-11-21 from the [findings register](findings.md).
It lists every item whose status is `decision needed`, and the one open
item that waits on the owner (LN-249). It does not change the language.

How to use it. Fill in each `Answer:` line with `yes` (take my
recommendation), a letter, or a short note. Part 1 is the decisions. Part
2 is what is decided but not built, with estimates. Part 3 is the short
list of decisions that must come first, before a reference card or any
training corpus is written.

How to read the numbers. A register ID can stand for several entries that
are really one question; each entry says which IDs it covers. 82 IDs
become 55 entries. Estimates are agent hours and tokens, not person-time.
They have a spread of about 30 percent either way.

Where I recommend something that the register does not already carry, I
say so. Where the owner has leaned a direction, I say that too.

---

## At the top

### The groups

Ordered by how much they block writing Lane programs. Language surface
first, certification process last.

| # | Group | Entries | Register IDs | Risk of my recommendations |
|--:|-------|--------:|-------------:|----------------------------|
| 1 | Names and literals | 6 | 7 | Medium: three change every file |
| 2 | Operators, keywords, punctuation | 5 | 5 | Medium |
| 3 | Control flow and choices | 5 | 5 | Low to medium |
| 4 | Text and formatting | 4 | 13 | Medium: big change, owner shaped it |
| 5 | Program start, arguments, files, bakery | 7 | 15 | Low, except the bakery |
| 6 | Bit packing and encodings | 2 | 8 | Low |
| 7 | Data, memory, arithmetic | 7 | 7 | Medium (floats, full collections) |
| 8 | Recipes, libraries, limits | 6 | 7 | Low |
| 9 | Proof, effects, hardware | 7 | 9 | Medium (effects), rest deferred |
| 10 | Certification process | 6 | 6 | Low |
| | **Total** | **55** | **82** | |

### Approve in one word

Say the word and every entry in the set takes my recommendation.

| Word | Covers | Risk |
|------|--------|------|
| `CERT` | Group 10 (LN-146 to LN-151) | Low. These are the recommendations already in the certification notes, and Taster follows most of them. |
| `BITS` | Group 6 (LN-207, 274 to 279, 301) | Low. You decided option C already; these are the details. |
| `PROCESS` | Group 5 except the bakery (LN-163, 166 to 169, 240 to 243, 245, 247) | Low. You decided declared arguments (LN-198); these follow the proposal. |
| `SMALL` | LN-004, 009, 011, 033, 034, 073, 075, 144, 300, 310, 473 | Low. Each is a one-line "keep" or "retire". |
| `DEFER` | LN-016, 024, 026, 028, 058, 065, 066, 068, 070, 071, 072, 170, 181, 184, 333 | Low for the next stretch of work, but see the warning below. |
| `TEXT` | Group 4 (LN-189, 195, 196, 205, 230 to 234, 236, 248, 292), UTF-8 deferred | Medium. You shaped this proposal, but it rewrites text in every file and reserves about 30 new words. Read LN-248 and LN-292 first. |

Warning on `DEFER`. Deferring is safe while the work is showcase programs
and the language surface. Three deferred items will block real ECU code:
concurrency (LN-072), frame contracts (LN-016), and wrapping arithmetic
(LN-028). Defer them on purpose, with a date.

### The risky ones

These I would not approve without a look:
- LN-003 (case rule), LN-005 with LN-193 (nullable marker), LN-317
  (typed literals), LN-006 (`.length` and `.size()` renamed), LN-039
  (parentheses). Each rewrites every Lane file, and each makes the code
  look different.
- LN-310. You already decided names carry the type. I recommend leaving it
  closed, but a different answer reshapes the language.
- LN-015 with LN-201 (effects), LN-032 (full collections), LN-025
  (floats). They change what a program may do, not just how it looks.
- LN-248 and LN-292. About 30 new reserved words, and 285 call sites.

---

## Part 1: Decisions

### Group 1. Names and literals

**LN-003. One case rule.**
Capitals mean "fixed" for some things and "type" for others. A constant
worked out on each pass looks like a compile-time constant, but a
for-each item does not.
```
constant LIMIT__COUNT_I := 80;                  // compile-time
constant WHEEL__WHEEL_SPEED := decoded(...);    // worked out on each pass
variable wheel__wheel_speed;                    // a record variable
```
Options: (a) UPPER only for compile-time constants. Everything else
lower, including run-time constants and record variables. Types keep a
capital first letter. (b) Keep today's rules and add a lint. (c) UPPER for
every constant, as now.
Recommendation: (a). A reader can then tell "known when compiling" from
the case alone, and it is one rule. Cost: a rewrite of every file.
Medium risk.
Answer: A. Do we need runtime constants or can we do without?
Superseded by K2 (keyword-review.md, 2026-11-27): one word, `constant`,
for both kinds, and every constant UPPER; variables, record values
included, lower; types keep a capital first letter. Built (LN-003).

**LN-004. A parameter or local with the same name as a module constant.**
Names are case-insensitive, so `TOTAL__TEASPOONS_I` and
`total__teaspoons_i` clash. It is the most common first error of a new
day.
```
constant TOTAL__TEASPOONS_I := 10;
function f(total__teaspoons_i) ...    // error today
```
Options: (a) keep the error. (b) let parameters and locals shadow module
constants.
Recommendation: (a). Hiding a name is what MISRA forbids, and with LN-003
(a) the case rule makes a clash rarer. The reference card lists it.
Answer: A

**LN-005 with LN-193. Where the "nullable" marker goes, and what it
marks.**
Today the marker sits before the letter (`_ni`) for numbers and
stands alone (`_n`) for other types. `name__text_n[20]` is one nullable
text, but `xs__count_ni[8]` is an array of nullable items. `null` is also
a value, a branch label and a discard target.
Options: (a) one placement: the marker always last, after the
representation letter (`speed__metres_i_n`, exact spelling to settle when
built). The marker always describes the value the name's type names: an
array is never null as a whole (LN-205), so `_n` on an array names its
items. Text, as its own type, may be nullable as a whole. (b) keep both
spellings.
Recommendation: (a). One suffix, one meaning. Medium risk: rewrites every
nullable name.
Answer: A

**LN-317. The literal `1` takes whatever unit is around it.**
`d__metres_i + 1` adds one metre. Change the unit to feet and the
meaning changes with no error. You asked that a literal carry its kind
(`1__count_i` was your example), but felt `count` is more like C's `i`
than a unit. LN-471 now makes `count` the one built-in unitless unit, so
the two views agree.
```
next__count_i := index__count_i + 1__count_i;
next__metres_i := distance__metres_i + 1__metres_i;
```
Options: (a) only `0` is unitless. Every other literal in an expression
carries a name (`1__count_i`). (b) only `0` takes any unit, and `1` takes
only `count`, as the register proposed. (c) keep today's rule.
Recommendation: (a). It is explicit, it is your lean, and it removes the
Kennedy-class error. Cost: every `+ 1` and `- 1` changes. Medium risk.
Answer: A

**LN-011. `count` holds indices, positions, lengths, IDs and sentinels.**
Options: (a) one `count` unit (as decided in LN-471), nullable results
instead of `-1` sentinels, and the sentinel lint you already decided
(LN-315). (b) add an `index` unit, so an index and a length cannot mix.
Recommendation: (a). A second unit doubles the conversions between the two,
and the lint covers the sentinel bug. Revisit after the showcase
programs.
Answer: B. Is "count" still the right word?

**LN-310. Types come from names, which rules out abstraction.**
You decided names carry type and unit (LN-002). The review asks to revisit
it: changing an integer to fixed point renames every use, and a range
cannot be named, so the same 64-bit range repeats across signatures.
Options: (a) leave LN-002 closed, and add named ranges and domain types
in recipes later as an addition (LN-370, LN-070). (b) reopen LN-002 now.
Recommendation: (a). Named ranges can be added without breaking any
program. Reopening now would delay everything else in this sheet. This is
the one entry where a different answer reshapes the language.
Answer: A. Unless you can make a strong case for changing this - I will give you one chance.

### Group 2. Operators, keywords, punctuation

**LN-006. The dot does seven jobs, and `.length` and `.size()` differ only
by their parentheses.**
```
name.length          // capacity
name.size()          // used part
other_module.f(x)    // module qualifier
```
Options: (a) `.capacity()` and `.used()`, and `::` for modules. (b) rename
only `.length` and `.size()`. (c) keep.
Recommendation: (a) for the two renames, and (c) for the module dot.
`::` changes every import use for little gain, and a module name never
looks like a method. Decide together with text (LN-231), which fixes what
`.size()` means. Medium risk: touches every file.
Answer: A

**LN-007. Keywords with more than one meaning.**
`start`, `gives`, `all`, `each`, `for`, `null` and `not` each have more
than one job. `out` is still a lexer keyword. `not a and b` depends on an
order nobody wrote down. You review the keywords by hand (LN-314).
Options: (a) fix three things now: drop `out`, write that `not` binds
tighter than `and` and `or`, and give `all` one meaning (see LN-010). Leave
the rest to your keyword review. (b) wait for the review.
Recommendation: (a). The three are cheap and certain.
Answer: No binding tightness - brackets required everywhere. After this could you prep the keyword review for me?

**LN-010. Views: `all` means two things, and views have aliasing and
timing questions.**
```
x := data[6 for all];     // from 6 to the end
x := data[6 for rest];    // proposed
```
Options: (a) `for rest` for "to the end", and keep `{ all 0 }` for fills.
Document aliasing; no strides yet. (b) keep.
Recommendation: (a). One meaning per word (R27). Bit layouts use the same
form (`bits[first + 15 for rest]`).
Answer: Could we be closer to MATLAB? E.g. data[6..end]

**LN-039. Parentheses around a comparison inside `and` and `or`.**
```
if (a < b) and (c < d)     // today
if a < b and c < d         // proposed
```
Every language binds a comparison tighter than `and`, so no reader is
surprised. It would be the one precedence rule in Lane, against the
"no operator precedence" principle.
Options: (a) drop the parentheses, and make the parenthesised form an
error (one way). (b) keep them.
Recommendation: (a). It saves width against the 90-column limit
(LN-374), and the rule is universal. Medium risk: it is a principle, so
you may say no.
Answer: B

**LN-144. `xor`, `==` and `!=` on flags (certification D2).**
`xor` on flags is refused today, though the notes allow it.
Options: (a) `xor` works on flags. `==` and `!=` between flags count as
Boolean operators for coverage. A comparison with `true` or `false` is an
error. (b) `xor` only. (c) as now.
Recommendation: (a), the certification notes' own choice.
Answer: I need a longer explanation.

### Group 3. Control flow and choices

**LN-008. The syntax of `compare` (a three-way comparison for values that
carry error).**
Decided in principle (R20), not built, and it has no `start` like `on`
does.
```
start context_x on compare(a, b) {
    ...        // one arm each for above, overlap and below
} end context_x
```
Options: (a) as above: `compare` becomes a third head beside `if`,
`for` and `on`. (b) fold it into `on`.
Recommendation: (a), the register's own proposal. Three heads stay easy to
teach.
Answer: A

**LN-009. The dispatch-header form (arms on the `start` line).**
Your earlier alternative to arms inside the braces. Decide it or retire
it.
Recommendation: retire it. `on` with arms is one way, and it is built.
Answer: I need a longer description (maybe example code).

**LN-300. Order on choices for `minimum` and `maximum`.**
Nine coreutils each declare the same `worse__...` helper to combine two
statuses.
Options: (a) `minimum`, `maximum` and `<` on two members of one choice, by
member order, listed best to worst on purpose. (b) keep choices
unordered. (c) a library function per status.
Recommendation: (a). Sets already sort choices (R88), so the order exists.
Answer: I don't get it.

**LN-012. A bound on restarting contexts.**
A loop with no variant hung on bad input (2016 day 10). `.restarts()` can
overflow in a never-ending context, like the 787 and Patriot counters.
Your decisions on proof lines (LN-206, LN-311) already put variants on a
`-- ` line at the loop head.
```
start loop_find on ... {
    -- variant remaining__count_i;
    ...
}
```
Options: (a) every `restart` must decrease a declared variant, and
`.restarts()` in a never-ending context needs a declared bound. (b) the
same, for development builds only as a warning.
Recommendation: (a). It matches certification D7. The proof-line spelling
above is my guess; you settle it when the grammar change is built.
Answer: B. I am not familiar with the term "variant". Can you expand or provide alternatives? I suppose if this is the term SPARK uses, we should consider it.

**LN-065. Bounded recursion syntax.**
Lane forbids recursion (R5), and recursive grammars become hand-written
stack machines (LN-456).
Recommendation: defer. If recursion is ever allowed, write its bound on a
proof line (`-- recursion at most 64;`) so it needs no new keyword.
Answer: I thought we already agreed recurssion was allowed with an explicit limit?

### Group 4. Text and formatting

**LN-195, 189, 205, 230 to 234. What text is.**
Today text is padded with spaces: `.size()` scans, `find` drops trailing
spaces, and `"ab" == "ab "` is true. The proposal splits it: character
arrays are plain arrays; text is its own type with a capacity and a
stored length.
```
variable line__text[80] := "";
line__text := line__text.add(character__text_c);
if line__text.size() == 0 ...
```
Options, with my recommendation on each (all follow the proposal, and you
shaped it in discussion):
- LN-230, own type, character arrays plain: (a) yes. (b) keep padded text,
  cache the length. (c) text in a library.
- LN-231, declared as `[80]`, `.length` capacity and `.size()` used,
  positions only inside the used part: (a) yes. (b) a `capacity N` clause.
- LN-232, text too long for its destination: (a) a compile error when
  the size is known, otherwise a proof on `.size()`; checked at run time
  in development builds, refused by `--proven`. (b) an outcome. (c)
  truncate. Recommend (a). Truncation hides loss, and an outcome needs a
  generic payload.
- LN-233, comparing: (a) text by used characters; character arrays only at
  equal lengths; text against characters through a window. (b) different
  lengths simply unequal.
- LN-234, building: (a) `t := t.add(x)`, `to_text`, `to_characters`; `+`
  stays arithmetic. (b) a joining `+`.
- LN-205, null: text may be nullable as a whole; arrays and collections
  never are.
- LN-189: stored length, not padding (settled by LN-230 (a)).
Recommendation: (a) throughout. Medium risk: this rewrites text in every
file and changes what `==` means on text. It is the biggest single change
in the sheet.
Answer: 230: A, 231: Irrelevant after 230? 232: A. with --proven would we want to use outcomes in that case? 233: A, 234: I don't love any of these. 205: Agreed. 189: Agreed.

**LN-170. UTF-8 and multibyte text.**
Text is 7-bit ASCII; tools see bytes. It blocks `wc -m` and `cut -c`.
Options: (a) keep ASCII text and bytes now; decide characters after the new
text type exists. (b) make text UTF-8 now.
Recommendation: (a). The text type changes first; UTF-8 adds a second
meaning to "length" and should wait for it. Bytes already hold UTF-8 data.
Answer: A but that's decided now so we should start designing.

**LN-196, 236, 248. Formatting text, its words, and the new reserved
words.**
Holes are built (`{x}` for whole numbers, characters and text). Other
formats are not.
```
write_output("{distance__metres_i as feet width 6} ft\n");
write_output("{mask__bits32 as hex grouped}\n");
```
Options:
- LN-236: (a) words after `as` in a fixed order (unit, base, `places`,
  rounding, `grouped`, `signed`, `width`, `labelled`). (b) a code
  mini-language like `{x:>6.2}`. Recommend (a): readable without a
  manual, checked when compiling.
- LN-248: (a) accept about 30 new reserved words, `as` for holes. (b)
  another word than `as` (`shown`). (c) commands as record literals, no
  command keywords. Recommend (a). `as` is read correctly by Rust and
  Python readers. Say (b) if you dislike the Rust cast meaning. Medium
  risk: reserved words cannot be used as type names later.
Answer: Maybe no word, just key value pairs e.g. grouped:true width:5. Formatter should force an order (and help correct it).

**LN-292. Should `write_output` keep its whole-number form?**
```
write_output(total__count_i(...));     // number form
constant TOTAL__COUNT_I := total__count_i(...);
write_output("{TOTAL__COUNT_I}\n");    // one way
```
Options: (a) drop it; name the value, then use a hole. (b) keep it for
computed numbers.
Recommendation: (a). One way to write a number. It is mechanical: about 55
sites in Advent of Code and 230 in the test programs. Medium risk only
because of the count.
Answer: A

**LN-960, 961, 966. Three choices left by named formats.**
Named formats are built: `format two { places: 2, rounding: nearest_even, }`
in the bakery, and `{x__metres_f:two}` in a hole shows `2.67`.
- LN-960, what a float shows with no format. Today `{x}` for `0.1f` shows
  `0.1000000000000000055511151231257827021181583404541015625`, its exact
  value. (a) keep that. (b) show the shortest text that reads back as the
  same float, `0.1`, as Rust, Python and Java do. (c) no plain form: a
  float always names a format. Recommend (b): it is what a reader
  expects and loses nothing. It changes the output of programs that show
  floats with no format (the float tests; the showcases now use formats).
- LN-961, the separator in `grouped: true`. Today `1_234_567.89`, as
  Lane writes numbers, so the output reads back. (a) keep `_`. (b) add a
  key, `separator: ","`, for reports. (c) `,` by default. Recommend (a)
  now, (b) when a program needs it. A locale is never read.
- LN-966, a value that rounds to zero. `-0.001` with two places shows
  (a) `0.00`, as built, or (b) `-0.00`, as C, Python, Rust and Java do.
  Recommend (a): the text shows the rounded number, and `-0.00` reads as a
  different number from `0.00`.
Low risk: each is one rule in one place (`formats.rs` and its native twin).

### Group 5. Program start, arguments, files, bakery

**LN-163, 240, 241, 242, 243. Command-line arguments.**
You decided (LN-198) that arguments are declared in a recipe and the
runtime parses them. These are the details.
```
command Head_Command {
    option lines__count_i range 0 to 999 { short "-n"; long "--lines"; default 10; }
    operand files__file_name_queue[1024] { placeholder "FILE"; }
}
procedure main(command__head_command) gives Head_Status { ... }
```
Options and recommendations:
- LN-240, where declared: (a) a `command` in a recipe, one record
  parameter. (b) separate parameters. (c) a `getopt` library. Recommend
  (a).
- LN-241, long-name prefixes (`--verb` for `--verbose`): (a) accept, as GNU.
  (b) exact only. Recommend (a); coreutils need it.
- LN-242, different shapes: (a) defaults, nullable fields, queues, choice
  options. (b) declared alternative shapes. Recommend (a).
- LN-243, help and usage errors: (a) generated from the declaration, in
  GNU's words. (b) each program writes its own. Recommend (a).
- LN-163: retire `argument_count()` and `argument(k)` once commands exist,
  except for programs that read words raw (a text queue operand).
Answer: What other options for "operand"? How is it different from option? 240:A, 241:A, 242: I don't understand. 243: I don't understand. 163: I don't understand.

**LN-166. Writing to standard output and standard error, and a failed
write.**
A closed pipe stops `lane run` with L1022 but kills a native program by
`SIGPIPE` (LN-361).
Options: (a) a failed write is the outside world's failure, not a check:
every engine exits 1, quietly, as GNU tools do. (b) a native program
exits 70 like a run-time stop.
Recommendation: (a). It matches what users of `head` and `yes` expect, and
the VM and native code then agree.
Answer: A

**LN-167, 168, 245. Files.**
File numbers are plain whole numbers a program could forge. Paths are
relative to the current folder for `open_file` but not for `read_file`.
Options: (a) keep the outcomes; an opaque `File` handle; procedures only;
one path base, the current folder. Keep mode 0666 less the umask for new
files. (b) keep plain numbers.
Recommendation: (a). The handle cannot be forged, and it matches Ada's
`File_Type`.
Answer: A

**LN-169, 247. The current folder, and "folder" or "directory".**
On Windows `current_folder()` is UTF-8 but `open_file` reads the ANSI code
page.
Options: (a) keep `current_folder()` as a procedure, say "folder"
throughout, and use UTF-8 for every path on every system. (b) say
"directory", as C, Rust, Go and Ada do.
Recommendation: (a) for the paths. For the word, I would choose (b):
every language and every reader says "directory", and `IS_A_DIRECTORY` is
what GNU prints. The register recommends "folder". Your call; it renames
a few members.
Answer: Your recommendation.

**LN-333. One policy for malformed input.**
12 files report "malformed line N", 17 return silently with exit 0.
Options: (a) one shared line reader, a failure status, and CRLF accepted
(one trailing CR removed). (b) leave as it is.
Recommendation: defer. Advent of Code and coreutils are paused (LN-472),
so nothing is blocked. Decide when they restart.
Answer: A. Could be a library?

**LN-181, 184. Input larger than static memory.**
`sort` holds 16 MiB; beyond it, a stop. R5 forbids a heap.
Options: (a) keep R5: every tool declares its limit, and an external
merge sort is a library task later. (b) allow a growable buffer.
Recommendation: (a), and defer the library. Growing memory defeats the
static-memory claim.
Answer: A

**LN-249. The bakery syntax (open; waits for you).**
You do not like it. It holds formats (LN-237), version pins (LN-200,
LN-470), the program start, and soon the array limits (LN-352, LN-353)
and encodings. Each decision above adds to it.
Options: (a) one redesign session now, before more is added. I draft a
short proposal from what the decided items need. (b) later.
Recommendation: (a). It blocks formats, array limits and the reference
card.
Answer: A

### Group 6. Bit packing and encodings

**LN-207, 274 to 279. Bit packing details (option C is decided).**
A record keeps its ordinary shape; an encoding maps it to a frame.
```
encoding chassis_can of Wheel_Speed {
    byte[8], LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    speed__sixteenth_kilometres_per_hour_i is bits[first + 3 for 12],
    0 is bits[first + 15 for rest],
}
```
All follow the proposal; I recommend (a) on each.
- LN-274, order and numbering: (a) two built-in choices, both required on
  every layout, only the two consecutive pairs (Intel, Motorola). (b) all
  four pairs. (c) keywords. (d) one word per pair.
- LN-275, DBC start bits: (a) Lane's positions only; an importer converts;
  `lane layout` shows DBC's. Refuse mixed-order frames until a real one
  needs them. (b) accept DBC numbering too.
- LN-276, raw values with no meaning: (a) every raw pattern must decode
  (a value, a member, or `null`), checked when compiling. (b) an outcome.
- LN-277, scale and offset: (a) scale through the unit; `offset` on a
  field line only for a bias; two's complement named on a signed field.
  (b) DBC-style `scale` and `offset` clauses.
- LN-278, reserved bits: (a) every bit is a field or a fixed value. (b)
  unlisted bits are reserved. (c) a checked must-be-zero form.
- LN-279, conversion built-ins: (a) `encoded(value, boundary)` and
  `decoded(frame, boundary)`, shape on the first line. (b) boundaries
  declared once in the bakery. Take (a) now.
- LN-207: answered by LN-273 (option C).
One note: LN-010's `for rest` replaces `for all` in these examples.
Answer: Seems like the encoding should be one comma per line. 274: I don't get it. 275: I don't understand the implications. 276: Need more context. 277: What is DBC? 278: A with a special word or syntax for unused bits? 279: Might need to see an example of each. 207: If you say so.

**LN-301. The syntax of an encoding, beyond exit codes.**
```
encoding exit_code of Head_Status { SUCCESS__HEAD_STATUS is 0, ... }
encoding http of Reply_Code { MOVED__REPLY_CODE is 301, ... }
```
Options: (a) keep `encoding <boundary> of <Type>`, one declaration per
boundary, each with its own declared range; named values in recipes later.
(b) move boundaries to the bakery or an interface now.
Recommendation: (a). It is built, and bit packing uses the same shape. It
depends on LN-249: if the bakery is redesigned, the word order may move.
Answer: I need more context. Maybe code samples?

### Group 7. Data, memory, arithmetic

**LN-032. `add` on a full queue, set or map.**
It stops the program (L1018). A build with no run-time checks (D3, decided)
needs another answer.
```
if names__text_queue.size() < names__text_queue.length {
    names__text_queue := names__text_queue.add(name__text);
}
```
Options: (a) a proof that there is room, as an index guard works. (b) an
outcome (`full`). (c) keep the stop.
Recommendation: (a). It is how ranges and indices work already, and it adds
no outcome form. Medium risk: every `add` needs its guard in a proven
build.
Answer: A

**LN-025. Floating-point rules.**
You decided: no NaN, nearest-even, no fused multiply-add, no
flush-to-zero, float to whole only by the five rounding methods (LN-202).
Open: infinity, which formats, and comparisons.
Options: (a) an opt-in profile: binary32 and binary64, no infinity (proved
absent as division by zero is), and `compare` only (R17). (b) allow
infinity.
Recommendation: (a). It finishes your decision, and a PID or Kalman
showcase needs floats or fixed point (LN-108 is not built). Medium risk.
Answer: A

**LN-033. Sorted collections.**
Options: (a) exact keys only (no error-carrying keys); a separate heap
later; timing stated in the docs as a function of capacity. (b) allow
error-carrying keys with `compare`.
Recommendation: (a).
Answer: Exact keys only. In the docs should we have a recommendation for folks that think they need keys with error?

**LN-034. Array parameters of any length.**
`f(data[])` proofs depend on the call sites.
Options: (a) a certified build requires a maximum length on a `requires`
line. (b) none.
Recommendation: (a), for `--proven` builds only. Development builds stay
as they are.
Answer: I may need more details here.

**LN-058. A local shaped like an argument.**
2016 day 8's screen is always 6 by 50; day 16 builds a 35-million
character array. Needs a way to declare a local as a copy of a parameter's
shape, and to state an array result's size.
Recommendation: defer. The showcase queue uses fixed sizes. Decide when
Advent of Code resumes.
Answer: I need more details.

**LN-028. Wrapping arithmetic for angles and timers.**
Wrapping bit patterns exist for hashes only.
Options: (a) a wrapping range type. (b) bit patterns for timers and a
normalised range for angles, documented.
Recommendation: defer, and use (b) in the meantime. It will be needed for
real control code.
Answer: A

**LN-066. Bounded fractions (`_r`).**
Recommendation: defer. Nobody needs it; fixed point (`_q`, LN-108) comes
first.
Answer: Please expand.

### Group 8. Recipes, libraries, limits

**LN-473. Library and module wording.**
Options: (a) keep both words: module is one `.lane` and `.liner` pair;
library is a published set of modules; a library's own name must not
contain `lib` or `library`. (b) one word.
Recommendation: (a). The two things differ, and `use lib` stays.
Answer: I'd rather just have one if that's workable.

**LN-073. Two libraries whose recipes conflict.**
The register gives no options. My proposal: two recipes that define the
same unit or conversion differently are a compile error that names both,
resolved by pinning versions or renaming with `as`, as for LN-470.
Recommendation: yes. It matches LN-470, which you decided.
Answer: yes

**LN-075. Complexity limits.**
Options: (a) HIS-style limits on nesting, complexity and size, enforced by
a lint, with thresholds set in the bakery. (b) none.
Recommendation: (a), thresholds later. LN-474 already fixes how nesting
counts.
Answer: A

**LN-067 with LN-069. Units with SI prefixes, and units of intermediate
results.**
The register gives LN-069 no text, so I cannot tell what is asked.
Recommendation: for prefixes, declare each prefixed unit in a recipe
(`unit kilometres equals 1000 * metres;`, your LN-390 form), with no
automatic prefixes, so each one is visible and reported. For LN-069:
restate it, or close it.
Answer: I don't understand.

**LN-068. Syntax for array operations, variants and test doubles.**
Recommendation: defer. Nothing in the showcase queue needs it.
Answer: We could work on this in chat. My only concern with deferring is that the design could change how we do something else.

**LN-070. Domain types, quantity kinds and declared operations.**
Torque and energy share a dimension and cannot be told apart.
Recommendation: defer, and design it together with named ranges (LN-310 (a),
LN-370). It is an addition, so it breaks nothing.
Answer: I don't think we need to design against this. This is on the developer.

### Group 9. Proof, effects, hardware

**LN-015 with LN-201. Effects: functions must not read the outside world.**
`read_file` and `file_length` can be called from functions, so a pure
result can depend on the file system.
Options: (a) every outside-world built-in is procedure-only, reads
included. User effect functions callable only from procedures come later.
(b) keep as is.
Recommendation: (a). It is how the newer file built-ins already work
(L0622). Medium risk: a few programs move a read into a procedure.
Answer: Do we need to differentiate between functions and procedures? If yes then A.

**LN-017 with LN-018. Escape hatches for proof, and validating outside
values.**
Input-driven code cannot be proved without checks. One mechanism covers
both: a checked narrowing, where a validated value then counts as proved.
```
on narrow(raw__count_i, SPEED__RANGE) {
    FITS { ... }
    TOO_LOW, TOO_HIGH { ... }
}
```
Options: (a) a checked `narrow` with an outcome (fits, too low, too
high), now; per-variable predicates and `assume ... because "..."` after
the prover exists. (b) all three now.
Recommendation: (a). `assume` is a safety risk; it should wait until there
is a prover to report it against. The syntax above is only a sketch.
Answer: I like the general idea here but don't understand what you want me to choose between.

**LN-016. Frame contracts (`global`, `depends`).**
Recommendation: defer until the prover exists (LN-080). Needed for modular
proofs.
Answer: Need more info.

**LN-024. A `calibration` storage class.**
Recommendation: defer. It is an addition for automotive tuning (A2L).
Answer: May as well build now?

**LN-026. Frozen widths and atomic access.**
Recommendation: defer. Add with the layout report.
Answer: May as well build now?

**LN-071. Hardware addresses without pointers (DMA).**
Recommendation: defer.
Answer: May as well build now?

**LN-072. Concurrency and timing architecture.**
Tasks, channels and protected objects are proposed, not designed.
Recommendation: defer, but not past the first showcase. It is the largest
language gap for real ECU code. It adds keywords, so settle the reserved
words (LN-248) with it in mind.
Answer: Get started on this.

**LN-1260 to LN-1271. Choices made while building tasks.** Tasks are
built on the VM (LN-500 to LN-512). Where the decisions left a detail
open, the build chose the form closest to today's bakery. Each is
working now; say "keep" or name another.
- LN-1260: a time names its unit in its key, as `memory__mebibytes`
  does: `every__milliseconds: 5,`. Other: `every: 5__milliseconds_i,`
  once named literals exist.
- LN-1261: a program with tasks writes `clock: release_microseconds,`
  instead of `main:`, and a bakery has one such program. The keys:
  `step`, `initial`, `every__`, `offset__`, `on`, `separation__`,
  `deadline__`, `budget__`, `vector`, `capacity`.
- LN-1262: `outside: true,` on a shared value or channel says hardware
  (or, on the VM, the test script) writes it, so no step may.
- LN-1263: a connection's range is written on each step's parameter,
  `speed__rpm_i_shared range 0 .. 8000`, and must be the same on every
  step.
- LN-1265: the test script is written like the bakery:
  `publish raw_speed__rpm_i_shared {` then `at__milliseconds: 40,`,
  `value: 950,`; also `run`, `send`, `interrupt`, `watch` blocks.
- LN-1270: the bakery's words are refused only as a block's name
  (`format step` is an error), with no keyword token.
- LN-1271: the clock counts from 0 at start-up.

**LN-1300 to LN-1311. Choices made while building the health step and
timing.** The health step, WCET, and `lane timing` are built (LN-508,
LN-510). Each choice works now; say "keep" or name another.
- LN-1300: the health step is a `health monitor {` block with a task's
  keys (`step`, `initial`, `separation__`, `deadline__`, `budget__`)
  and `capacity` for its fault channel, but no `on`.
- LN-1301: it is told a `Task_Fault`: what went wrong (a job stopped at
  its budget, a channel's first drop, an interrupt raised again too
  soon), a number for which task or channel (bakery order, as ARINC 653
  numbers processes), and when. Other: a choice made of the bakery's
  names.
- LN-1302: on the VM, a script's `overrun idle_control {
  at__milliseconds: 30, }` runs that job, then stops it before it
  returns: old state kept, publications dropped, sends kept.
- LN-1303: the `health` block is optional, and every fault is written
  to the run's output. Other: required, or required in proven builds.
- LN-1306: a core's timing is in a `target` block:
  `cycles_per__microseconds: 100,` and `cost_div: 40,`; such a target
  needs no `system`. Other: a target file a vendor ships.
- LN-1307: with no speed given, the abstract core runs one cycle per
  unit of the clock. Other: no times, cycles only.
- LN-1308: a `-- decreases` measure not yet proved still bounds its
  loop for timing in a development build, which checks it as it runs.
- LN-1310: only `lane timing` reports timing problems (L0873 to L0875),
  as warnings, and as errors with `--proven`.
- LN-1311: the coupling report (connections, their writers and readers,
  the steps that read the clock) is part of `lane timing`. Other: a
  `lane coupling` command.

### Group 10. Certification process

All six follow the certification notes. `CERT` approves them.

| ID | Question | My recommendation |
|----|----------|-------------------|
| LN-146 | What source do requirements trace to, once modules merge? | (a) the files as written. Stage 0 does this. |
| LN-147 | Level A coverage of shared `on` branches, `compare` and choice tables | (b) each member once. Taster does it for `on` only. |
| LN-148 | A flag computed with operators and used later | (a) counted where written, and again where it steers control flow. |
| LN-149 | Restart counters | (b) a counter only where `.restarts()` is read. Native code does this. Pairs with LN-012. |
| LN-150 | Contracts in certified builds | (a) proof obligations only, no code. |
| LN-151 | Packaging the qualified tools | (b) a second small executable in the same download. |

Answer: Tough to sign off on w/o multiple options.

---

## Part 2: Build list

What is decided but not built, plus the open compiler gaps you named. I
have not checked in the source whether LN-380, LN-470 and LN-471 are
fully built; the register does not say. Each is marked `verify`.

"Rewrite" means a change to the roughly 119 Lane files, 15 recipes and 14
interfaces, and the tests. Rewrites are grouped so there are two. Batches
run in order.

### Batch 1. Compiler fixes. No Lane file changes. Start now.

| # | Item | Depends on | Agent hours | Tokens |
|--:|------|-----------|------------:|-------:|
| 1 | LN-474: count real nesting, not a chain of one operator | none | 0.5 | 1M |
| 2 | LN-410: VM stops on a fill assigned to an empty view | none | 0.5 | 1M |
| 3 | LN-430: `last` in a later dimension is checked too soon | none | 1 | 2M |
| 4 | LN-431: a view's constant length past its array; native for-each | none | 1 | 2M |
| 5 | LN-433: a grid parameter with no rows loses its columns | none | 1 | 2M |
| 6 | LN-361: a failed write, VM and native agree | LN-166 answer | 0.5 | 1M |
| 7 | LN-443: native code reads the IR's types | LN-382 | 2.5 | 6M |
| 8 | LN-475: dimension names in a call, `x is row` | none | 2 | 4M |
| 9 | LN-390: `unit feet equals 381/1250 * metres;` (removes the LL(1) conflicts; touches recipes only) | none | 1.5 | 3M |
| 10 | LN-394: remove the trailing comma in parameters and arguments (no file writes one) | none | 0.5 | 1M |
| 11 | LN-380: a name with no unit is a compile error (`verify`) | none | 1.5 | 3M |
| 12 | LN-352, LN-353: dimension and element limits derived from the target's memory | LN-249 (or an interim flag) | 2.5 | 5M |
| 13 | LN-470: two versions of one library refused, with the docs walk-through (`verify`) | none | 0.5 | 1M |

Batch 1 total: about 15.5 hours, 32M tokens.

### Batch 2. Rewrite one: the surface

One migration tool, one pass over every file. Items marked (D) are
decided. Items marked (C) are conditional on your answers in Part 1.

| # | Item | Depends on | Agent hours | Tokens |
|--:|------|-----------|------------:|-------:|
| 14 | Migration tool: rewrites Lane source, shared by the items below (D) | none | 3 | 6M |
| 15 | `-- ` proof lines for variants, `requires`, `ensures`; grammar and every compiler; editor colouring (LN-206, D). Done (prover phase 1) | 14 | 4 | 10M |
| 16 | `loop_` names at the loop head (LN-311, D) | 15, LN-012 | 3 | 7M |
| 17 | `count` built in as the one unitless unit; recipe lines removed (LN-471, D, `verify`) | 14 | 1.5 | 3M |
| 18 | Case rule (LN-003, C) | 14 | 2 | 5M |
| 19 | Nullable marker (LN-005, 193, C) | 14 | 2.5 | 6M |
| 20 | Typed literals (LN-317, C) | 14, LN-471 | 2 | 5M |
| 21 | `.capacity()`, `.used()` (LN-006, C) | 14, text answer | 3 | 7M |
| 22 | `for rest` (LN-010, C) and `not` and `out` fixes (LN-007, C). `not` done | 14 | 1 | 2M |
| 23 | No parentheses on comparisons (LN-039, C) | 14 | 1 | 2M |
| 24 | `xor` on flags (LN-144, C; not a rewrite). Done | none | 1 | 2M |
| 25 | Bakery syntax: proposal, then build (LN-249, C) | answers in Group 5 | 6 | 14M |
| 26 | Effects: reads procedure-only (LN-015, 201, C). Done | none | 1.5 | 3M |

Batch 2 total: about 31.5 hours, 72M tokens. Of that, decided items
(14 to 17) are 11.5 hours and 26M tokens.

### Batch 3. Rewrite two: text and formatting

Run after batch 2 so the names are already final. It could be merged into
batch 2 if you want a single rewrite, but then it is one change of about
48 hours that no one can review in pieces.

| # | Item | Depends on | Agent hours | Tokens |
|--:|------|-----------|------------:|-------:|
| 27 | Text and bytes as types: checker, VM, native, layouts (LN-195, 230 to 234, C) | batch 2 | 8 | 22M |
| 28 | Migrate Advent of Code and coreutils to the new text (C) | 27 | 2.5 | 5M |
| 29 | Holes with format words, `lane formats`, reserved words (LN-196, 236, 248, C) | 27, LN-249 | 5 | 12M |
| 30 | `write_output` number form dropped (LN-292, C) | 29 | 1 | 2M |

Batch 3 total: about 16.5 hours, 41M tokens.

### Batch 4. Additions. No existing file changes.

| # | Item | Depends on | Agent hours | Tokens |
|--:|------|-----------|------------:|-------:|
| 31 | Regular expressions: non-backtracking POSIX matcher, patterns checked when compiling, budgeted backtracking function (LN-476, D) | batch 3 | 6 | 15M |
| 32 | Bit encodings: parse and check, `encoded`, `decoded` (LN-273 to 279; built, design notes 5.9), `lane layout` and DBC start bits (LN-641, not yet) | 274 to 279 answers, batch 2 | 9 | 20M |
| 33 | DBC importer that writes recipes (LN-640) | 32 | 2.5 | 5M |
| 34 | Declared commands: declaration, runtime parser, `--help`, messages (LN-198, D) | 240 to 243, LN-249, batch 3 | 8 | 20M |
| 35 | Rewrite the 48 coreutils on commands (paused; optional) | 34 | 8 | 20M |
| 36 | Checked `narrow` (LN-017, 018, C) | none | 3 | 7M |
| 37 | `add` needs room, proved (LN-032, C) | none | 2.5 | 5M |
| 38 | Float profile (LN-025, C) | none | 4 | 9M |

Batch 4 total: about 43 hours, 101M tokens. Decided only (31 to 34):
25.5 hours, 60M tokens.

### Batch 5. The card

| # | Item | Depends on | Agent hours | Tokens |
|--:|------|-----------|------------:|-------:|
| 39 | One-page reference card (LN-480, D) | the surface freeze in Part 3, and batches 2 and 3 | 1.5 | 3M |

### Totals

| | Items | Agent hours | Tokens |
|-|------:|------------:|-------:|
| Decided already (items 1 to 17, 31 to 34, 39) | 22 | about 54 | about 120M |
| Conditional on your answers (items 18 to 30, 35 to 38) | 17 | about 54 | about 130M |
| **All 39** | **39** | **about 108** | **about 250M** |

Not counted: the prover (LN-080), fixed point (LN-108), the Taster
condition table (LN-155), the other open compiler gaps in the register,
and anything you defer. The two rewrites in batches 2 and 3 are the only
points that touch every file. Coreutils and Advent of Code migrations are
inside those batches and can be dropped if those projects stay paused.

---

## Part 3: The surface freeze

Write no reference card, training corpus or showcase set before these are
answered. Each changes what Lane code looks like. Anything not on the
list can be decided later without invalidating that material.

Minimum set:
1. LN-003 case rule.
2. LN-005 with LN-193, nullable marker.
3. LN-317 typed literals.
4. LN-006 `.length` and `.size()` names.
5. LN-010 and LN-007, `for rest` and the keyword fixes.
6. LN-039 parentheses.
7. LN-008 `compare`, and LN-009 (retire the dispatch-header form).
8. Text: LN-195, 230 to 234 (declaration, `add`, comparison).
9. Formats: LN-236, 248, 292 (the words, `as`, and the number form).
10. LN-012 and the proof-line spelling (variants in loops).
11. LN-249 bakery syntax, since every complete program shows one.

Needed too if the showcase set includes CAN frames or programs with
arguments (it does, in LN-472):
12. Encodings: LN-274 to 279 and LN-301.
13. Commands: LN-240 (the declaration shape) and the start's signature.
14. LN-473, since `use lib` appears in any program that uses a library.

Confirm as closed so nobody reopens them mid-corpus: LN-310 (names carry
types), LN-004 (the clash stays an error), LN-011 (`count` only).

Everything else (groups 7 to 10 and the process interface) can wait, with
two exceptions to watch. LN-032 changes how every `add` is written in a
proven build. LN-015 and 201 move reads out of functions.
