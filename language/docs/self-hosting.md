# Self-hosting Lane: the plan

Status: milestones 1 (the lexer) and 2 (the parser) are built, in
`language/stage1/`. This file is the plan for the rest. It is kept as
the current state: when a part changes, it is rewritten here, and git
history keeps the old text.

## 1. The idea in one page

Today one compiler exists, **stage 0**: about 113,700 lines of Rust in
`language/stage0/src/`. Self-hosting means Lane compiles itself:

- **Stage 1** is a Lane compiler written in Lane. Stage 0 compiles it.
- **Stage 2** is stage 1's source compiled *by stage 1*. It must give
  exactly the same output as stage 1, byte for byte. When it does, the
  compiler has reached a **fixed point**: compiling it again changes
  nothing.

A small picture, with `lane0` for stage 0 and `lane1.lane` for stage 1's
source:

```
lane0  compiles lane1.lane  ->  lane1-a      (stage 1, built by Rust)
lane1-a compiles lane1.lane ->  lane1-b      (stage 2, built by Lane)
lane1-b compiles lane1.lane ->  lane1-c      (stage 3)
fixed point:  lane1-b and lane1-c are identical files
```

Why bother: a compiler written in its own language is the largest Lane
program there will be, so it finds what Lane makes hard (it already has:
section 11); Lane then stands alone (R15, R52), with no Rust needed to
build it; and the fixed point plus "diverse double-compiling" (section
7) give evidence that the compiler's binary is what its source says.

How it is tested at every step: **stage 1 must agree with stage 0.** For
each milestone, both compilers produce the same intermediate result
(tokens, then syntax, then diagnostics, then IR), and a script compares
them on every `.lane` file in the repository. Milestones 1 and 2 do this
already: every file gives identical token listings and identical syntax
trees.

## 2. What stage 1 must do

A compiler is a pipeline. For one line, `total__count_i := a__count_i + 1__count_i;`:

1. **Lex**: bytes to tokens. `total__count_i` is a name, `:=` a symbol,
   `1` a whole number, each with its line and column.
2. **Parse**: tokens to a syntax tree: an assignment whose target is a
   name and whose value is a `+` of a name and a literal.
3. **Check names**: `total__count_i` and `a__count_i` are declared, in
   scope, and don't clash (names ignore case, R28).
4. **Check types and units**: both sides are whole numbers in `count`;
   `+` needs one unit on both sides.
5. **Check ranges and nullables**: if `total__count_i` is `range 0 ..
   99`, can `a__count_i + 1` be 100? If the ranges prove it can't, no
   run-time check is needed; otherwise one is kept. A nullable value is
   used only where it is known present (L0815).
6. **Lower to IR**: the Lane IR (design notes 13.11), stack code:
   `load a`, `const 1`, `add`, `store total`.
7. **Emit**: the IR becomes machine code (stage 0's native back end
   writes Windows and Linux executables), or the VM runs it.

### Where each job lives in stage 0, and where it goes in stage 1

Line counts are of stage 0's files today and include their tests where a
file has them (about 30,000 of the 113,700 lines are tests and test
tools).

| Job | Stage 0 files (lines) | Stage 1 package | First version |
|-----|-----------------------|----------------|---------------|
| Lex | `lexer.rs` 1,405 | `lexer` (built: about 670 lines) | done; diagnostics next |
| Parse | `parser.rs` 3,958, `ast.rs` 1,435, `literals.rs` 310, `limits.rs` 122 | `syntax`, `parser` | the subset's grammar |
| Files, project, bakery, imports | `project.rs` 1,920, `bakery.rs` 1,657, `start.rs` 442, `fetch.rs` 273 | `files`, `project` | one program, `use local`, `program` and `format` keys |
| Names, scopes, contexts, flow | `check.rs` 7,709, `flow.rs` 855, `definite.rs` 674, `names.rs` 285, `walk.rs` 281, `recursion.rs` 219, `outcomes.rs` 217 | `names`, `contexts`, `checks` | the subset's checks |
| Types and built-ins | `typed.rs` 1,792, `scalars.rs` 920, `types.rs` 870, `builtins.rs` 562 | `types` | whole numbers, flags, bytes, characters, `bits64`, text constants |
| Units | `units.rs` 4,653 (with 1,207 of tests in `units/`) | `units` | `count` and declared units, no conversions |
| Ranges, nullables, proofs | `ranges.rs` 6,951 and `ranges/` 2,831, `decide.rs` 925, `proofcheck.rs` 1,240, `narrow.rs` 338 | `ranges` | declared ranges, nullables; every check kept |
| Arrays, views, sizes | `arrays/` 1,769, `dims.rs` 1,589, `sizes.rs` 840, `check/array_ops.rs` 906, `arrays.rs` 122 | `arrays` | one dimension, views |
| Text holes and formats | `formats.rs` 811 | `holes` | holes, one `base`/`digits` format |
| Bit encodings | `bitpack.rs` 2,028 | later | not in the subset |
| Floats, fixed point | `floats.rs` 555, `fixed.rs` 264 | later | not in the subset |
| Lower to IR | `ir/lower.rs` 2,135, `ir/mod.rs` 1,062, `ir/print.rs` 388, `ir/analysis.rs` 356, `arrays/lower.rs` 1,139 | `lower`, `ir_text` | IR text equal to `lane ir` |
| VM | `vm.rs` 1,014, `value.rs` 702, `operators.rs` 450, `collections.rs` 1,151, `semantics.rs` 203 | not ported | stage 0's VM runs stage 1's IR |
| Native back end | `native/` 24,728 (about 14,000 of it the code generator, encoder, runtime and file writers; the rest tests, listings, disassembler) | `x86`, `codegen`, `runtime`, `pe`, `elf` | milestone 9 |
| Diagnostics and help | `diag.rs` 2,979, `help.rs` 687 | `diagnostics` | same codes, words, and positions |
| Tools | `taster/` 2,639, `fuzz/` 5,339, `process.rs` 580, `sha256.rs` 143 | not ported first | |
| Command line | `main.rs` 6,211 (about 940 without its tests) | `lane1` | `check`, `ir`, later `build` |

The milestone 1 lexer gives a ratio to plan with: about 1,200 lines of
Rust (without tests) became about 670 lines of Lane for the lexer plus 420 for
its driver and listing, and it does not yet report diagnostics. Lane is
longer per idea (names carry types, records are rebuilt, every branch
ends explicitly), but has no tests or keyword-table machinery inline.
Expect stage 1's front end for the subset at 25,000 to 35,000 lines of
Lane, and the back end at about 15,000.

## 3. The subset strategy

Wirth's Pascal-P (1973) was a Pascal compiler written in a subset of
Pascal, "Pascal-P", that emitted P-code for a small stack machine; to
bring Pascal to a new computer you wrote only a P-code interpreter. Go
1.5 (2015) translated its C compiler to Go mechanically, and to this day
the Go compiler must build with an older Go (first 1.4, now two releases
back), so it is written in a smaller, older language than it compiles.
Rust builds each release with the previous beta (its own "stage 0"), and
OCaml keeps a compiled bytecode compiler in its repository to start from.

Lane takes the same two ideas:

- **Stage 1 is written in a subset**, small enough that stage 1 can
  compile it early. The subset is what the lexer already uses:
  - whole numbers (`_i`) in `count`, with declared ranges and no
    `range ?`; flags; bytes; characters; `bits64` for bit patterns;
  - one-dimensional fixed arrays and their views; text constants;
  - records (nested), choices, the built-in outcomes (`open_result`,
    `read_result`), nullable whole numbers (`_i_n`);
  - contexts, `for` over arrays, `on`, guards, `-- decreases` lines;
  - functions, procedures, `.liner` packages, one recipe;
  - `write_output`, `write_error` with holes, `open_file`,
    `read_chunk`, `create_file`, `write_file`, `close_file`,
    `argument`.

  Not in it: floats, fixed point, other units and their conversions,
  collections, arrays of two or more dimensions, array operations, bit
  encodings, `narrow`, recursion, and formats beyond one hex format.
- **Stage 1 compiles that subset first, and nothing more.** Anything
  else gets one clear error, "not in stage 1 yet", never a wrong
  program. The subset grows only after the fixed point (milestone 11),
  one feature at a time, each checked against stage 0 on the projects
  that use it.

A small example of the rule: the lexer prints a byte as `\x0a` with a
bakery format (`format hex2 { base: 16, digits: 2, }`). So stage 1 must
compile holes with that one format; it need not compile `places` or
`rounding` until a program it compiles uses them.

## 4. Data structures with no heap

Lane has no heap, no pointers, and bounded recursion. A compiler
usually leans on all three: trees of boxed nodes, strings that grow, and
a recursive walk. Stage 1 uses the classic replacements, the ones stage
0 should adopt too (LN-359).

### Tokens (built)

A token holds no text. It is a kind and two places in the source:

```
record token {
    kind__token_kind;
    keyword__count_i range 0 .. 63;    // which keyword, for a keyword
    value__bits64;                     // a bit pattern's value
    start__cursor;                     // offset, line, column
    end__cursor;
}
```

Its text is the source between its two places, read again when needed:
the printer and the parser do it. The tokens of a file go in a fixed
array, `tokens__token[262_144__count_i]` for the lexer's listing and
twice that for the parser, which puts each value hole's tokens after
the file's (LN-2095).

### The syntax tree as node arrays linked by index (built)

Every node is a fixed-size record in one big array, and "pointers" are
positions in that array. A node points to its first child and its next
sibling, so any number of children fit in a fixed record:

```
record node {
    kind__node_kind;
    line__count_i ...;                     // where it starts, or 0
    column__count_i ...;
    word_at__count_i ...;                  // its word: a name, a number's text
    word_length__count_i ...;
    token__count_i range 0 .. 524_288;     // the token it was read from
    extra__count_i ...;                    // an operator, a last token, a direction
    child__count_i range 0 .. 262_144;     // first child, 0 for none
    sibling__count_i range 0 .. 262_144;   // next sibling, 0 for none
}
```

For `total__count_i := a__count_i + 1__count_i;` (position 0 means "none"):

| node | kind | child | sibling |
|-----:|------|------:|--------:|
| 1 | assignment | 2 | 0 |
| 2 | name `total__count_i` | 0 | 3 |
| 3 | chain of `+` | 4 | 0 |
| 4 | name `a__count_i` | 0 | 5 |
| 5 | literal `1` | 0 | 0 |

Nodes are only added, never freed, so the array is a stack that grows
until the file is done. Later passes keep their facts in arrays indexed
by node position (each node's type, unit, range), as stage 0's
`typed.rs` keeps a table keyed by node.

### Interned names in a text pool

Every name is stored once, in one byte array (the pool), and is then a
small number. A hash table finds a name's number from its bytes:

```
names__byte[2_097_152]           the pool: every name's bytes, end to end
record name {                    one per name
    at__count_i ...;             where its bytes start in the pool
    length__count_i ...;
}
slots__count_i[131_072]          hash table: a name's number, or 0
```

To intern `total__count_i`: hash its bytes *lowercased* (names ignore
case, R28), for example FNV-1a with `xor` and the wrapping multiply `*%`
on a `bits64`; look in `slots` from that position on until an empty slot
or a name with the same lowercased bytes. Comparing two names is then
comparing two numbers. Each token of kind name gets its name's number in
a side array, so later passes never touch bytes. Text literal values go
in a second pool as bytes and a length: a padded `text` would lose a
value's trailing spaces (LN-195).

### Work stacks instead of deep recursion (built for the parser)

A recursive walk's depth is the program's nesting, which a hostile or
generated file makes deep. Stage 1 walks with explicit stacks instead,
arrays with a fixed depth. The parser has two:

```
frames__frame[4_096]             the routines being run: which, its step, its marks
values__count_i[262_144]         finished nodes waiting for their parent
```

Each of stage 0's parsing functions is a routine with numbered steps. A
step looks at the next tokens, moves past some, and asks for at most
one node, one call, or its own end; the loop does it. A node takes its
children from the top of the value stack. Lane's grammar helps: there is
no operator precedence, a chain repeats one operator (`a + b + c`), and
anything else is parenthesized, so the parser needs no precedence
climbing. The printer walks the finished tree with a third stack. Lane
allows recursion with `-- recursion <= N;`, but an explicit stack keeps
the limit in one place and the frame small; the price is LN-2096. Stage
0's own nesting limits (L0120, L0121) come from counting its
recursion, so each frame also keeps that count's part (LN-2100).

### How a phase is written: a step function and a loop

A Lane procedure can't fill an array its caller holds (parameters are
read-only, LN-400), and there are no package-level variables (LN-545).
So each phase is written as the lexer is: a **pure step function** that
takes the small state and gives the next result, and **one loop** in
the procedure that owns the tables, storing each result:

```
start context_lex {
    -- decreases source__byte.capacity() - state__lexer_state.cursor__cursor.at__count_i;
    constant SCAN__SCAN := scanned__scan(source__byte, state__lexer_state);
    state__lexer_state := SCAN__SCAN.state__lexer_state;
    ... store SCAN__SCAN.token__token in tokens__token ...
} end context_lex;
```

The parser is the same shape, with the step written inline: each pass
of its loop runs one routine's step, which sets what it wants (a node,
a call, an error), and the end of the pass applies it. All tables are
locals of one procedure, which makes a very large frame (60 MiB of
stack natively; LN-1125 asks to make that frame static memory by rule).

### Limits, reported cleanly

Every table has a named limit, and passing it stops the compile with a
message that names the limit, never a crash and never a partial
result. The lexer does this for its three tables:

```
$ tokens huge.lane
tokens: the file has more than 262144 tokens, the lexer's limit
(exit status 65)
```

Stage 1 will have about thirty tables. A budget for stage 1 compiling
itself (about 30,000 lines, 1.2 MB of source):

| Table | Items | Bytes |
|-------|------:|------:|
| source of all files | 1.2 M bytes | 2 MiB |
| tokens | 300,000 | 15 MiB (5 MiB if a token keeps only its offset and a line table gives lines) |
| syntax nodes | 300,000 | 10 MiB |
| names and their hash table | 20,000 | 1 MiB |
| symbols and types | 50,000 | 3 MiB |
| IR instructions | 600,000 | 40 MiB |
| total | | about 70 MiB |

Each limit should become a diagnostic with its own code and the position
where it was passed (LN-1122).

## 5. Milestones 1 and 2: the lexer and the parser (built)

### Milestone 1: the lexer

In `language/stage1/`:

- `stage1.recipe`: the token kinds, `token`, the lexer's state.
- `lexer.liner`, `lexer.lane`: the lexer, about 670 lines, pure functions.
  Each part names the part of stage 0's `lex` it mirrors.
- `tokens.lane`: reads a file, lexes it into fixed arrays, and prints
  one token per line.
- `listing.liner`, `listing.lane`: how a number, a bit pattern, and a
  byte of text are written, shared by both listings.
- `stage0-tokens/`: a tiny Rust program that compiles stage 0's own
  `lexer.rs` unchanged (by path, with a stand-in for its diagnostics) and
  prints the same listing, since stage 0 has no `lane tokens` (LN-1120).
- `difftest.sh`: runs stage 0's lexer, stage 1 on the VM, and stage 1
  built natively, on every `.lane` file in the repository, and compares
  the listings byte for byte.
- `tests/`: inputs stage 0 reports errors for (every symbol, bad
  numbers, bad escapes, broken holes, proof lines, control bytes,
  UTF-8, files that end inside a string or a comment).

The listing, for these two lines of a file:

```
constant X__COUNT_I := 20_000;
    write_output("a {X__COUNT_I} b {r.f:col} \t\"q\" {{x}}\n");
```

is one line per token: where it starts and ends (line:column), its kind,
and its text (a number without `_`, a text's value with other bytes as
`\xHH`, each hole's names with the places they start):

```
2:1-2:9 keyword constant
2:10-2:20 name X__COUNT_I
2:21-2:23 symbol :=
2:24-2:30 int 20000
2:30-2:31 symbol ;
8:5-8:17 name write_output
8:17-8:18 symbol (
8:18-8:62 holes "a " {X__COUNT_I@8:22} " b " {r@8:37.f@8:39:col@8:41} " \x09\"q\" {x}\x0a"
8:62-8:63 symbol )
8:63-8:64 symbol ;
```

Results: all 536 files match on both engines, with no known
differences. The largest file, `numfmt.lane` (135 KB, 13,975
tokens), lexes in 0.05 s natively and 0.4 s on the VM, compile included;
262,144 tokens take 0.2 s natively and 7 s on the VM. The whole test
takes a few minutes.

Run it:

```
cd language/stage1
lane run tokens.lane -- ../../projects/coreutils/cat.lane
lane build tokens.lane -o tokens.exe
LANE=path/to/lane.exe ./difftest.sh          # both engines; --vm or --native for one
```

It took about 1.5 agent hours and 3M tokens, with this plan.

### Milestone 2: the parser

In `language/stage1/`, beside the lexer:

- `parser.liner`, `parser.lane`: the parser, about 4,600 lines. It reads
  the tokens as stage 0's `parser.rs` does, one routine for each of its
  parsing functions, with no recursion (section 4): the routines being
  run are a stack of frames, and finished nodes wait on a value stack.
  It stops at the first syntax error. Each routine names the stage 0
  function it mirrors.
- `syntax.lane`: reads a file, lexes it and each value hole, parses it,
  and prints the tree.
- `syntaxtest.sh`: runs `lane syntax` and stage 1 (built natively, or
  on the VM with `--vm`) on every `.lane` file and compares the
  listings byte for byte.

Stage 0 prints the same listing itself: `lane syntax FILE.lane`
(`stage0/src/syntax.rs`, LN-2091). For

```
constant LIMIT__COUNT_I := 20_000__count_i;
procedure main(void) {
    write_output("total {total__count_i}\n");
} end main;
```

it is one node a line, indented by depth, with its kind, its word, and
where it starts:

```
program
  constant LIMIT__COUNT_I 1:1
    value
      int 20000 count_i 1:28
  procedure main 2:1
    block 2:22
      call write_output 3:5
        holes 3:18
          text "total "
          name total__count_i 3:26
          text "\x0a"
```

A file with a syntax error lists only the first, `error L0201 2:10`,
code, line, and column, and both exit 65. An error token from the lexer
is skipped as stage 0 skips it (LN-358); the lexer's own diagnostics are
milestone 1b's. Stage 0's limits on nesting (L0120) and on an
expression's operators (L0121) are given where stage 0 gives them:
stage 1 can't recurse, so it copies stage 0's count of heights, a
level and a peak, with what each routine set aside in its frame
(LN-2100).

The listing shows what stage 0's tree keeps, so stage 1 copies its
shapes: a declaration's children in stage 0's order (sizes, dimensions,
range, delta, order, value), joined text literals as one (LN-343), a
chain that takes in a same-operator chain in parentheses on its left
(LN-2093), a rounding method folded into its division (LN-2094), and a
view's end only as `end last` or `end bounded`, since stage 0 keeps its
length instead (LN-2092).

Results: all 536 files match natively: the repository's 186, programs
and lexer tests, and 350 small files in `tests/syntax/`, most with one
syntax error each. One difference is known, and no file has it: in
`((-x__metre_f / y).round_down())` stage 1 doesn't see the float behind
the `-`, so it reports L0718 where stage 0 lists a tree (LN-2094). The
largest file, `numfmt.lane`, is parsed and listed in 0.16 s natively,
about what `lane syntax` takes. The native build takes about 80 s on a
quiet machine, and the whole test a few minutes.

Run it:

```
cd language/stage1
lane run syntax.lane -- ../../projects/coreutils/cat.lane
lane syntax ../../projects/coreutils/cat.lane
LANE=path/to/lane.exe ./syntaxtest.sh        # native; --vm for the VM
```

It took about 7 agent hours and 25M tokens, a little over the estimate
in section 8.

## 6. What stage 1 emits first

| | (a) Stage 0's IR as text | (b) x86-64 directly | (c) C |
|---|---|---|---|
| What stage 1 writes | the IR `lane ir` prints | executables | C source |
| First program built end to end | milestone 7 | milestone 9 | — |
| What it is compared with | `lane ir`, line by line | `lane build`, byte for byte | — |
| Stands alone | not until milestone 9: stage 0's back end builds the IR | yes | no: needs a C compiler |
| Certification | the IR is already the reviewed seam (13.11) | the templates are ported and reviewed again | a C compiler joins the trusted chain |
| Stage 0 work needed | none: built (LN-1129), `lane build --ir`, `lane run --ir`, `lane ir --checks all` | none | none |

**(c) C is rejected by R52, Lane stands alone.** Three reasons, in plain
words. A C compiler would sit between Lane and the machine, so it would
have to be qualified as a certification tool, and the promise that every
machine instruction traces to a Lane line (R15) would pass through a
program Lane doesn't control. C's own rules (overflow is undefined,
evaluation order is loose) would need care in every line written, the
opposite of Lane's exact semantics. And Lane would need a C compiler on
every new computer forever, which is the dependency self-hosting removes.
R52 says it directly: a self-hosted native toolchain takes priority over
using existing tools as a certification shortcut.

**(b) x86-64 directly** is the end state, but it puts about 14,000 lines
of back end (encoder, templates, runtime, PE and ELF writers) before the
first program stage 1 can build, and until then nothing tests the
front end end to end.

**Recommendation: (a), then (b).** Stage 1 first writes the IR text, and
stage 0's back end builds it: Pascal-P's plan, with the Lane IR as the
P-code. The IR text is an excellent oracle, since stage 0 prints it for
any program, and the first self-compile (milestone 8) comes about 20
agent hours sooner. Stage 0 has the two changes it needs (LN-1129):
it reads the IR text back (`lane run --ir file.ir`, `lane build --ir
file.ir`, the same executable as the source's), and `lane ir
--checks all` writes the IR with every run-time check kept, so stage
1's IR matches before stage 1 has a range prover. The reader takes only
the text `lane ir` writes, byte for byte, so `lane ir --checks all` is
stage 1's oracle line by line. Then milestone 9 ports the back end,
checked by byte-identical executables.

## 7. The bootstrap and the fixed point

With the IR first, the bootstrap is:

```
1. lane0 build lane1.lane                 -> lane1-a.exe     (built by Rust)
2. lane1-a lane1.lane                     -> a.ir
   lane0 build --ir a.ir                  -> lane1-b.exe     (Lane's front end)
3. lane1-b lane1.lane                     -> b.ir
fixed point:  a.ir and b.ir are the same file
check:        lane0 ir lane1.lane gives a.ir too
```

After milestone 9 stage 1 writes executables itself, and the fixed point
is on executables: `lane1-b` builds `lane1-c.exe`, `lane1-c` builds
`lane1-d.exe`, and `c` and `d` must be identical. Nothing in Lane's
output may depend on time, paths, or memory addresses, so they can be.

**Diverse double-compiling** (David A. Wheeler, 2005 and 2009) answers
Ken Thompson's "trusting trust": a compiler binary could add a hidden
back door to programs, and to its own successors, with nothing in the
source. The test: take a second, independent compiler, compile stage 1's
source with it, use that result to compile the source again, and compare
with the binary everyone uses. If they are identical, the binary is what
the source says, unless both compilers were subverted in the same way.
Lane has the second compiler already: **stage 0, in Rust, built by
rustc**, a different language and toolchain. So:

```
lane0 build lane1.lane        -> X        (different bytes, same behaviour)
X lane1.lane                  -> Y
Y must equal the released lane1, byte for byte
```

Lane adds one cheap diversity of its own: stage 1 runs on the VM and as
a native executable, and the two must give the same output (the lexer's
test already checks this).

## 8. Milestones

Each milestone has its own test against stage 0 and is useful alone.
Estimates are agent hours and tokens, as the decision sheet gives them,
calibrated on milestone 1; their spread is about 40 percent either way.

| # | Milestone | Its test | Hours | Tokens |
|--:|-----------|----------|------:|-------:|
| 0 | Stage 0 hooks, in Rust: `lane tokens` (LN-1120); `lane syntax` (LN-2091), IR text read back and `--checks all` are built (LN-1129) | stage 0's own tests | 4 | 10M |
| 1 | **Lexer** (built) | 536 of 536 files identical, VM and native | 1.5 | 3M |
| 1b | Lexer diagnostics L0101 to L0116 | codes, lines, columns equal on the test inputs | 1 | 2M |
| 2 | **Parser into node arrays** (built) | `lane syntax` equal on every file: 536 of 536, native | 7 | 25M |
| 3 | Files and project: bakery keys of the subset, recipes, liners, `use local` | the items each program loads equal | 4 | 10M |
| 4 | Names, scopes, contexts, flow, purity, definite assignment | `lane check --format json` equal on the subset corpus | 10 | 25M |
| 5 | Types and units of the subset | the same, with type and unit errors | 6 | 15M |
| 6 | Ranges and nullables, development level (every check kept) | the same, with range and nullable errors | 5 | 12M |
| 7 | Lower to IR text | IR equal to stage 0's; stage 0 builds and runs it | 8 | 20M |
| 8 | **Self-compile**: stage 1 compiles itself | `a.ir` equals `b.ir` | 3 | 8M |
| 9 | Native back end in Lane | executables identical to `lane build` | 20 | 50M |
| 10 | Fixed point on executables, and diverse double-compiling | `lane1-c` equals `lane1-d`; DDC equal | 2 | 5M |
| 11 | The rest of Lane: floats, fixed point, collections, bit encodings, formats, the range prover, the proof checker | difftests over every project | 40 | 100M |

Totals: to a self-hosted front end (milestone 8), about 48 agent hours
and 120M tokens; to a stand-alone compiler at its fixed point
(milestone 10), about 70 hours and 175M tokens; the whole language,
about 110 hours and 275M tokens. Migrations for syntax changes (section
9) come on top.

## 9. What must be stable first

The owner's pending syntax decisions are being built over the next days.
Each changes stage 1's source, and the first two change what stage 1
must accept, so the lexer and the checker follow them. What each costs
today, on milestone 1's 1,300 lines:

| Change | What it touches in stage 1 today | Kind of rewrite |
|--------|----------------------------------|-----------------|
| Nullable `_i_n` instead of `_ni` | done (LN-005): the names are migrated; the checker's reading of names (milestone 5) follows the new rule | mechanical |
| `..` ranges | 45 `range a .. b`; both lexers' number rule (LN-1127) | mechanical, plus a lexer change in stage 0 and stage 1 together |
| `main` instead of `start` | done (K10): the bakery's key is `main:`; `start` stays the context keyword | mechanical |
| `.capacity()` and `.used()` | 16 uses of `.length` and `.size()` | mechanical |
| Literals carrying names | about 120 uses of `0`, `1`, `-1` | mechanical; may remove LN-1131's constants |
| One return point | 149 `return`s, about 90 of them guards (`return x if c;`) | **not mechanical**: each function is restructured |
| No package-level variables | none used; but see LN-1125 | none now |

Text as its own type (LN-195, LN-230, decision sheet batch 3) will also
change how stage 1 holds source and literal values.

Plan: milestone 0 and milestone 1b can go ahead now. Each change, once
built in stage 0, is applied to stage 1 by a migration subagent, as the
other Lane code is (about 0.3 hours and 1M tokens each; one return point
about 1 hour and 3M). Milestone 2 was built before the surface freeze,
at the owner's call, and stage 1 is now about 6,800 lines. The parser
has about 100 `return`s, most in small helpers; its steps end in
`leave`, so one return point would cost it little. **Milestone 3 and
later should wait for the surface freeze** (decision sheet, part 3):
rewriting 6,800 lines is cheap, rewriting 30,000 is not.

## 10. Risks

1. **The language moves under stage 1.** Every change is built twice,
   in Rust and in Lane. The surface freeze first, and the difftests
   after, keep the two from drifting silently.
2. **Matching stage 0 means matching its quirks.** Exact comparison
   finds them (LN-1128, LN-1163), and each must be fixed in stage 0 or
   stage 1, or listed as a known difference; a long list would weaken
   the test.
3. **The range analysis is the hardest port.** About 10,000 lines of
   stage 0 decide which checks are left out, and the IR records each
   decision, so stage 1's IR can't match until it is ported. The
   keep-every-check mode (LN-1129) moves it to milestone 11.
4. **Lane's structure for big programs.** A phase can't fill its
   caller's tables (LN-400), and with no package-level variables every
   table is a local of one procedure (LN-1125): the step-function shape
   in section 4 works for the lexer, but the parser and checker will
   test it harder, and copying state records each step costs time.
5. **The compiler can't be a proven build yet** (LN-1124): the lexer
   alone has 75 unproven checks. Stage 1 will run as a development
   build, with every check in place, until the prover reads guards on
   lengths.
6. **The VM is slow for a compiler.** The lexer runs at about 36,000
   tokens a second on the VM; a whole compile of stage 1 there would
   take minutes. Day to day, stage 1 runs natively.
7. **The oracles are fragile.** `stage0-tokens` works only while
   `lexer.rs` needs nothing else of stage 0 (LN-1120); later milestones
   need stage 0's own dump commands (milestone 0).
8. **Budget.** About 175M tokens to a stand-alone fixed point, with a
   wide spread; and about 50,000 lines of Lane for someone to review.
9. **No unit tests** below whole programs (LN-1130): a 30,000-line
   compiler tested only end to end finds bugs late.

## 11. What Lane made hard, so far

Each is in the [findings register](findings.md). From the lexer, source
"stage 1 lexer":

- Stage 0 has no token dump (LN-1120); it now prints its syntax tree
  (LN-2091) and reads its IR text back (LN-1129).
- A choice-indexed array has no `others` (LN-1121); a brace character is
  `"{{"` (LN-1123); small offsets need names (LN-1131).
- Limits are checked by hand (LN-1122); reading a named file is a long
  loop (LN-1126); there are no unit tests (LN-1130).
- The prover can't use a view's length (LN-1124); the tables' home
  (LN-1125).
- `..` changed both lexers (LN-1127); stage 1 had no float exponent
  until LN-1163.
- Already in the register, with this source added: a result can't be
  named like its function (LN-004), changing one field rebuilds a record
  (LN-054), padded text loses trailing spaces (LN-195), a bit pattern
  has no hex form (LN-293), a recipe can't name a constant (LN-370), a
  procedure can't fill its caller's array (LN-400).

From the parser, source "building the stage 1 parser":

- With no recursion, and no procedure that can add to its caller's
  arrays, stage 0's 40 parsing functions became one 3,400-line state
  machine whose steps are numbered by hand (LN-2096).
- Each syntax error takes three statements and a `leave`, about 160
  times, since no helper can set the caller's variables or leave its
  context (LN-2097).
- A value hole can't be lexed when the parser meets it, so its tokens
  are made first and must be met in order (LN-2095).
- Names that differ only in case, or that spell a choice member, clash
  (LN-2098); thirty silent `else` arms each need a comment (LN-2099).
- Keeping up: stage 0 took two keywords the stage 1 lexer didn't know
  (LN-2090) and a fraction's `_r` numbers (LN-1944), each found only
  when a file used them outside a comment; then `::` as one symbol and
  names qualified by their module (LN-2208), and a lexer warning that
  stopped stage 0's token lister from building (LN-2102).
- What the syntax listing can't compare: a view's end (LN-2092),
  parentheses on a chain's left (LN-2093), and a rounding method folded
  into its division (LN-2094).
- Stage 0's nesting limits fall out of its recursion; with none, stage
  1 counts stage 0's heights by hand, in two variables and seven frame
  fields, to give L0120 and L0121 at the same places (LN-2100).
- Stage 0 takes 10 to 30 minutes, on a shared machine, to check the
  parser's one large procedure (LN-2101), so each change costs about an
  hour to test, and the parser is tested natively.
