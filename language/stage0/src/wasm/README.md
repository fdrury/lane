# WebAssembly back end: `wasi-wasm32`

`lane build <file.lane> --target wasi-wasm32 [--main <procedure>] [-o out.wasm]`
compiles a program to a WebAssembly module, written straight in the
binary format, with no crate, assembler or linker. The module imports
WASI preview 1 (`wasi_snapshot_preview1`) and exports `_start` and its
memory, so it runs under any WASI runtime:

```text
lane build hello.lane --main main --target wasi-wasm32
wasmtime hello.wasm
```

or in a browser, with a small WASI shim (`../../../tools/playground/`
has one, if it is there). `lane run hello.lane --main main --target
wasi-wasm32` builds the module and runs it under a WASI engine found on
the machine (see "Targets" below). The target's name says the system first, then
the machine, as `windows-x86-64` and `linux-x86-64` do.

The goal is the one native code has: a module behaves exactly as
`lane run` does on the VM. It writes the same standard output, and the
same coded run-time errors on standard error, rendered as `lane run`
renders them (with the source line and its caret). It exits with status
70 when a run-time check fails, otherwise 0, or the main procedure's
result (R37). A program the back end can't compile yet is refused whole
with L1320, naming what it met first. It is never built with a part
left out.

## How it is checked

`tests.rs` builds each program, runs it on the VM, then runs the module
under wasmtime (through wasmtime's Python bindings, `tools/wasm/run_wasi.py`)
and requires the same output, errors and exit status. wasmtime validates
every module as it compiles it, so every module built is also checked to
be valid WebAssembly. The corpus:

- programs of `tests.rs`'s own: each feature, and each run-time stop;
- the shared stage 0 test programs (`crate::tests`);
- bounded recursion (`tests_recursion.rs`), including a depth exceeded;
- the showcase programs of `projects/examples` and the Advent of Code
  2015 days with their example inputs;
- a slice of the random-program generator's seeds
  (`LANE_WASM_FUZZ_SEEDS`, 300 by default, from `LANE_WASM_FUZZ_START`);
- with `LANE_WASM_DIFF=1`, every program the native differential tests
  run (`same_with` in `../native/differential.rs`);
- the fuzz oracle (`../fuzz/oracle.rs`): every random program the fuzz
  tests run on the VM is also built and run as WebAssembly, in batches
  of 400 modules a wasmtime process, and must agree exactly
  (`LANE_FUZZ_WASM=0` leaves it out); a refusal is counted by reason in
  the summary. `LANE_WASM_FUZZ_KEEP=<folder>` keeps each seed's program
  in `fuzz_seeds_agree_with_the_vm`, and `LANE_WASM_ONE=<folder>` runs
  one kept program (`one_kept_program_agrees_with_the_vm`).

Each test prints how many programs were built and agreed, and how many
were refused, by reason. Without wasmtime (or Python) the modules are
still built, and the runs are skipped with a note saying so. Install the
bindings with `py -3 -m pip install --user wasmtime`; `LANE_WASM_PYTHON`
names another Python.

## Design

The input is the Lane IR (`../ir/mod.rs`), as for native code and the VM:
the same instructions, the same decisions on which checks are left out
(R100), the same failure messages. The typed tree would have meant a
second lowering, with its own chance of disagreeing.

| File | Role |
|------|------|
| `mod.rs` | The command, and the checks on the main procedure |
| `encode.rs` | The binary format: LEB128 numbers, sections, one function's instructions |
| `cfg.rs` | Basic blocks, dominators, loop headers and merge points |
| `gen.rs` | The IR to WebAssembly, instruction by instruction, with every run-time check |
| `arrays.rs` | Arrays and text: objects in static memory, indexing, copying, lengths |
| `records.rs` | Records: their layout, and paths into them (`a[i].b.c[j]`) |
| `floats.rs` | Floats: arithmetic and its checks, roundings to whole numbers, conversions |
| `show.rs` | Numbers in holes: a float's exact decimal, fixed point, 128-bit numbers, bakery formats |
| `wide.rs` | 128-bit whole numbers, and conversions worked out in 128 bits |
| `views.rs` | Views of arrays and text (R84) and rows of arrays, made and assigned to |
| `text.rs` | The text methods (`find`, `parse_integer`, ...), and fitting text to a named text type |
| `files.rs` | `read_file` and `file_length` under WASI |
| `colls.rs` | Queues, sets and maps (R92): their layout, methods, look-ups and loops |
| `stack.rs` | The bound of the engine's call stack the module can use (LN-2034) |
| `run.rs` | `lane run --target wasi-wasm32`: build, then run under a WASI engine |
| `runtime.rs` | The routines every module carries: buffered output, numbers, stops |
| `tests.rs` | The differential tests |

### Control flow

The IR is stack code with jumps; WebAssembly has no jumps, only nested
`block`, `loop` and `if`. The back end rebuilds the structure the way
Ramsey's "Beyond Relooper" (2022) does, which is what Binaryen and the
Go and Zig compilers do in their own ways: find the basic blocks, their
dominator tree, the loop headers (targets of backward jumps) and the
merge points (blocks with more than one forward predecessor); then walk
the dominator tree, opening a `loop` at each header and a `block` before
each merge point, so every jump is a `br` to an enclosing label. Lane
code is reducible by construction (every loop and context is entered at
its top), so this always works; a graph that isn't (a jump into the
middle of a loop) is refused with L1321 rather than handled by Emscripten's
relooper fallback of a dispatch variable.

A value the IR leaves on the stack across a jump (the left side of
`and`/`or`, a value under a branch) is kept in a local for its depth and
type, and put back where the next block starts; a nullable scalar, two
values, is kept in two (LN-2310).

### Values

| Lane | WebAssembly |
|------|-------------|
| whole number, character, choice (its position), bit pattern, byte | `i64` |
| flag | `i32` |
| float (`_f`), binary32 float (`unit volts float 32;`) | `f64`, `f32` |
| nullable scalar (`_i_n`, `__flag_n`, `__state_n`) | the value, then an `i32` presence (1 present, 0 null) |
| array, text, record | `i32`: the address of its object in static memory |
| nullable array, text or record (`_pair_n`) | its address, then an `i32` presence |

A nullable scalar is two WebAssembly values, as Rust passes an `Option`
in two registers: no memory is involved. Where the checker has proved a
nullable value present (R82), only the value is kept; where it is
stored, passed, returned or tested (`is null`, `on`), both are. A
nullable array, text or record is the same pair with an address for the
value (LN-2038); a variable of the type has its own object, and a
present value stored in it is copied there, so it never changes when
what it came from does.

Every overflow, division, bounds, range, shift and contract check the IR
keeps is a compare and a branch to a stop: standard output is flushed,
the message is written to standard error (its text laid out when
compiling, the numbers in it filled in when it fails), and the module
calls `proc_exit(70)`.

### Memory

Memory is laid out entirely when compiling; there is no allocator and
no heap. The first kilobyte holds the runtime's scratch words (the
`fd_write` vector, number digits), then a 64 KiB output buffer, then
the static data: literals, messages, and every object. Memory's minimum
and maximum are the same, so the module can't grow.

Objects (`arrays.rs`, `records.rs`):

- an array starts with a header of its lengths (a 32-bit word each,
  padded to 8 bytes), then its elements, row after row; a text starts
  with the characters in use and its capacity, then the characters. So a
  text and a character array read the same way.
- a record's fields are laid out as natively (`../native/README.md`):
  in declaration order, each aligned to its size, an array or text field
  in place with its header.
- each variable that holds an object has its own, in static memory: a
  routine that doesn't recurse has one frame at a time, as the main
  procedure's are natively (LN-1125). Each instruction that makes an
  object (a list, a fill, a record literal, a call's result) has its own
  buffer. A parameter is the caller's object, read in place (Lane's
  parameters are read-only).

### Recursion

WebAssembly's own call stack gives each call its locals, so a routine
that recurses (R5) keeps its scalars in locals as any other does. A
development build's checks run as on the VM: each cycle has globals for
the calls running and the innermost call's measures; `RecursionEnter`
stops if a measure is below 0, isn't smaller than its caller's, or if the
depth is exceeded, and each return puts the caller's back. A routine
that recurses can't hold an object of its own (its one static copy
would be shared by every call), so such a routine with an array, text
or record variable, or one that makes one, is refused (L1320).

### Floats

WebAssembly's float instructions are IEEE 754's, rounded to nearest even
with subnormals kept, so `f64.add`, `f64.mul` and `f64.sqrt` give the
bits the VM's Rust arithmetic gives, and `f32.add` those of its `f32`.
What Lane adds is its checks, made where the VM makes them: a result
that would be infinite stops (L1009), as does a divisor of zero
(L1002, `-0.0` too) and a negative square root (L1110). So no NaN or
infinity is ever a value, and WebAssembly's freedom over NaN bit
patterns never matters. Rounding to a whole number is `floats::to_whole`
step by step: a range test, `i64.trunc_f64_s` (which can't trap once the
range is tested), and the exact fraction left over for the direction.
A conversion multiplies by the factor's nearest float, worked out when
compiling (`floats::ratio`).

A float in a hole is its exact decimal (`floats::show`): the whole part
divided by ten over 34 limbs of 32 bits, the fraction multiplied by ten
over as many limbs as it has bits, one digit a step (`show.rs`). A
bakery format then rounds those digits, by its method, as
`formats::apply` does, so `{x:money}` gives the same text on every
engine without a C library. Compared: Rust's and Zig's `std` format
floats with Ryu or Grisu tables and Clang's with the C library; neither
is in a Lane module, which carries only these few routines, and only
when a hole needs them.

### 128-bit whole numbers

A whole number whose range passes 64 bits (LN-1403) is held in memory,
16 bytes, its low word then its high word, as natively: an object of
its own, which the code for records stores, copies, passes and keeps in
arrays and records. Each instruction that computes one has its own 16
bytes. Sums, differences, negations and comparisons are inline, in two
`i64`s with a carry; products and quotients call routines the module
carries only when it needs them, as Clang calls compiler-rt's `__multi3`
and `__divti3`, with Lane's checks (L1009, L1002) and the five roundings.
A 64-bit value meeting a 128-bit one is widened; a 128-bit value stored
in a 64-bit place is narrowed after its range check. Unit conversions
with an offset or a fraction, and fixed-point products converted where
they are stored (LN-1746), are worked out exactly in 128 bits by the
same routines, then narrowed.

### Views

A view (`a[first + 1 .. first + 3]`, `grid[y: first + 2]`) is made as a
copy, into a buffer of the instruction's own that has room for every
element of what it views; its lengths go into the buffer's header when
it is made, so it reads as any array does. That is what the VM does: a
view keeps the elements it was made with (LN-1103). A constant holding a
view holds the buffer. A view assigned to copies the value's rows into
the array, after the VM's checks of its lengths. Every bracket is
checked as the VM checks it, with its message. Compared: native code
reads a view in place where nothing writes the array, and a Rust slice
is a pointer and a length; a copy costs the elements' bytes but needs no
strides in every later read.

A view of text reads its characters in use as an array of characters
(the count in use sits where an array's length does), and is text. A
view of a parameter whose length is known only when running is copied
into room for the most any call passes it, worked out over the whole
program (LN-2040).

### Text methods and named text types

`starts_with`, `find`, `find_last` and `parse_integer` are two small
routines the module carries once a method needs them; they read text
and character arrays alike, as the VM does, and a character where text
is wanted is a text of one. A named text type (`type city_name is
text[16__count_i];`, R95) is text of that capacity: a value given one
is copied into a text of it, a parameter of one at the routine's start,
and text too long stops with the VM's message, at the call for a
parameter (the call running is known from `call_site`). A nullable
field that is text, an array or a record is a presence byte then the
object, in the record (LN-2038).

### Files

`read_file` and `file_length` open the file in the folder WASI hands
the module, and read it in pieces, checking each byte is ASCII, so each
stop is the VM's (LN-2039). Only a module that reads a file imports
`path_open`, `fd_read` and `fd_close`. The text is read into a buffer
the size of the place it is stored in. A file that can't be opened
gives WASI's words for why, with the name as written.

### Collections

A queue, set or map is an object laid out when compiling from its type,
as a record is (LN-2041): bytes 0 to 3 hold the count, 4 to 7 the
capacity, 8 to 11 a queue's start; the items (a map's keys) begin at
byte 16, each as a record field of its type, and a map's values follow
from the next multiple of 8. Each collection type is registered as a
record type with no fields, so variables, parameters, copies and
results need nothing new. A queue is a ring. A set's items and a map's
keys are kept sorted from the start of the block and found by binary
search, a routine carried once per collection type that compares
numbers, text, records field by field and nullable values with null
first, as the VM orders them. A parameter of unknown capacity reads
the capacity from the header. A copy takes the items, a queue's from
its ring's start, and keeps the target's capacity. A full collection stops with the VM's
message (L1018), and a key too long for its named text type with
L1011.

### Text with holes as a value

Text with holes written straight out (`write_output("n={n}")`) is
written part by part. Kept as a value (`label__text := "n={n}";`,
passed, or written to standard error), it is made by the same code
into a text object of the instruction's own, sized by the text's
longest form: while it is made, the runtime's `out` and `out_byte`
append to that object instead of the output buffer (`Rt::sink`).

### Targets and the call stack

`--target wasi-wasm32` builds for wasmtime's defaults; a bakery block
with `system: "wasi-wasm32",` names a target of its own (LN-2031):

```text
target web {
    system: "wasi-wasm32",
    stack__kibibytes: 256,
    memory__mebibytes: 16,
}
```

The program is checked as for the machine running the compiler.
`memory__mebibytes` bounds the module's memory (L1461). The call stack
is the engine's: the module can't reserve it, so the compiler bounds
the deepest stack the module can use (`stack.rs`): along the deepest
chain of calls from the main procedure and the module-level values'
code, each routine's frame by a stated model (64 bytes, and 16 for each
parameter and local and for 16 operands in flight), a recursion cycle
at its stated depth plus one times its largest frame, then 8 KiB for
the runtime and a WASI call. The bound goes into the module as a custom
section, `lane.stack` ("deepest call stack: 9312 bytes, 1 calls ..."),
and a module whose bound passes the target's `stack__kibibytes`
(512 KiB, wasmtime's default, when not written) is refused (L1460).
`lane build` prints the bound.

`lane run --target web` builds the module and runs it with the
program's folder as its own and the target's stack: under
`LANE_WASM_RUNNER` (a command; the module and its arguments follow) if
set, else the `wasmtime` command (`-W max-wasm-stack=...`), else
Python's wasmtime bindings with `tools/wasm/run_wasi.py`, which `lane`
carries in itself (`--stack`). With none of them it says what to
install and exits with status 69.

### Output

Standard output is buffered in memory and written with `fd_write` when
the buffer fills, before a stop, and at exit. Standard error is written
at once. A failed write to standard output exits with status 1, as the
VM's L1022 does.

## What is compiled

Whole numbers (64-bit), flags, characters, choices, bit patterns
(8 to 64 bits, with wrapping and shifts), bytes, nullable scalars; `on`,
contexts, loops, restarts, for-each, `and`/`or`; every arithmetic check
and the five roundings of division; range checks; contracts (`requires`,
`ensures`, `called from line N`); unit conversions that scale by a whole
number; arrays of any rank and text, with bounds checks, `.capacity()`,
`.used()`, copies, fills and lists; records, their fields and paths;
calls, including results that are arrays, text or records; bounded
recursion; module-level values; floats at both widths, with their
checks, roundings, conversions and `square_root`, `compare`, `to_float`;
text with holes, written out or kept as a value, of numbers, floats,
fixed point, characters, flags, bit patterns, choices, text, and null,
and of whole numbers and floats with a bakery format; 128-bit whole numbers,
with every operator, `minimum`, `maximum`, `absolute_value` and range
checks; fixed point's range checks, `to_float` of it, and products
converted where they are stored; unit conversions with an offset or a
fraction; views, made and assigned to, and rows of arrays as values;
`{ all := ... }` and lists stored into a place of known lengths;
for-each over an array of rows; nullable arrays, text and records as
variables, parameters, results and fields; a character passed for text;
`to_fixed` of a float; `compare` of whole numbers; views of text, and
of parameters of unknown length; the text methods `starts_with`,
`find`, `find_last` and `parse_integer`; named text types;
`read_file` and `file_length` of a name known when compiling;
queues, sets and maps, with `add`, `without_first`, `without_last`,
`first`, `last`, `index_of`, `contains`, look-ups and stores by key,
`for each`, `.used()` and `.capacity()`; `==` and `/=` of text;
`write_output`, `write_error`, `minimum`, `maximum`, `absolute_value`,
`character_code`, `to_count`, `to_bits`, `to_byte`.

## What isn't yet

Each is refused with L1320:

- 256-bit whole numbers (a range beyond 128 bits, LN-1940), named by
  their width;
- fractions (`_r`), conversions of 128-bit numbers and 128-bit
  products, and holes of 128-bit numbers with a format;
- holes with a format of a converted number or of text;
- views whose base's size is known only when running and isn't a
  parameter every call bounds (LN-2040), transposes, arrays of text and
  of named text types;
- sets with an order of their own (`order by`), and making a
  collection whose capacity is known only when running;
- a file name made when running, arguments and standard input (the
  process built-ins), and the outcome built-ins (`read_chunk`, ...);
- module-level nullable records, text and arrays, and arrays of
  nullable values;
- `{ all := ... }` stored in an array whose size is known only when
  running, for-each over some arrays (of nullable values, of rows of
  a view), `==` of some records;
- tasks and connections.

A proven build, `--checks none`, lists each run-time check left in the
module (L0853), every one x86-64 lists and some fit checks
x86-64 leaves out (LN-2404), and writes the module only
when none is left (LN-2403).

Of 2,000 random programs, 1,882 build and agree with the VM, and 42
are refused (the other 76 never reach the VM: the checker refuses them
as generated): 17 for `{ all :=
... }` in an array of unknown size, 6 for arrays of nullable values, 6
for for-each over such arrays, 7 for arrays and views of unknown size,
3 for `==` of records, 1 for a view in a routine that recurses.
