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
has one, if it is there). The target's name says the system first, then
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
  run (`same_with` in `../native/differential.rs`).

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
| `show.rs` | Numbers in holes: a float's exact decimal, fixed point, bakery formats |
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
type, and put back where the next block starts.

### Values

| Lane | WebAssembly |
|------|-------------|
| whole number, character, choice (its position), bit pattern, byte | `i64` |
| flag | `i32` |
| float (`_f`), binary32 float (`unit volts float 32;`) | `f64`, `f32` |
| nullable scalar (`_i_n`, `__flag_n`, `__state_n`) | the value, then an `i32` presence (1 present, 0 null) |
| array, text, record | `i32`: the address of its object in static memory |

A nullable scalar is two WebAssembly values, as Rust passes an `Option`
in two registers: no memory is involved. Where the checker has proved a
nullable value present (R82), only the value is kept; where it is
stored, passed, returned or tested (`is null`, `on`), both are.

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
text holes written out (`write_output("{x}")`) of numbers, floats,
fixed point, characters, flags, bit patterns, choices and text, and of
whole numbers and floats with a bakery format; `write_output`,
`write_error`, `minimum`, `maximum`, `absolute_value`, `character_code`,
`to_count`, `to_bits`, `to_byte`.

## What isn't yet

Each is refused with L1320:

- fixed point beyond storing it and showing it (range checks, its
  conversions to and from floats, products), fractions (`_r`), 128-bit
  whole numbers, and conversions with an offset or a fraction;
- holes with a format of a converted number or of text, and text with
  holes kept as a value;
- views (R84), transposes, collections, named text types (R95);
- reading files, arguments and standard input (the process built-ins);
- nullable records, text and arrays, and arrays of nullable values;
- tasks and connections.
