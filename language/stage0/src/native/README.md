# Native back end (phase 1): x86-64 for Windows and Linux, and the Cortex-M4

`lane build <file.lane> --main <procedure> [--target <target>] [-o out]
[--listing <file> [--listing-format json]] [--debug-info[=embedded]]` compiles a program to an
x86-64 executable: a Windows console executable
(`windows-x86-64`, the default on Windows) or a static Linux executable
(`linux-x86-64`). Nothing else is involved: no C compiler, no linker, no
libc (R15, R52). A bare-metal Arm Cortex-M4 target, `--target cortex-m4`, has its own
code generator over the same IR (see "The Cortex-M4 target" below).
The executable goes next to the `.lane` file by default
(`.exe` on Windows, no extension on Linux), because the files `read_file`
reads are found relative to the executable's own folder.

The goal is that a native program behaves exactly as `lane run` does on
the VM: the same standard output, the same coded run-time errors printed
to standard error (rendered as `lane run` renders them, with the source
line), and exit code 70 when a run-time check fails (`diag::exit::CHECK_FAILED`); otherwise 0, or the main procedure's result (R37). `differential.rs` checks
this on every stage 0 test program (including those for records,
choices, outcomes, nullable values, `on`, methods, named text types,
collections, views, and the text helpers) and on the ten Advent of Code
2015 days, read from disk with their project (recipes and the shared
`common::parsing` module); days 6, 7, and 9 also run in their earlier
versions (`testdata/`), as extra coverage. Every program is built for
both targets; the Linux executable runs through `wsl.exe` when WSL is
installed (otherwise those runs are skipped, with a note). Beyond those,
`agree.rs` builds every program the other tests run on the VM
(`tests::run_in` and its kin) for the machine running the tests, unless
native code doesn't support it yet (L0701), and requires the same
output, rendered errors, and exit status: native code is the VM's
cross-check.

The input is the Lane IR (`../ir/mod.rs`, design notes 13.11), lowered
once from the checked program: the same instructions `lane run` executes
and `lane taste` measures (`lane ir` prints them). The back end makes no
lowering decision of its own: which checks are left out and why, the
copies a for-each needs, restart counters, the compares of an `on`,
which parameters take views with steps, constant sizes and values are
all read from the IR. What is left to it is choosing a template for
each tree of instructions (the IR's stack code read as triples), the
frame and static-memory layout, and the encoding.

| File | Role |
|------|------|
| `codegen.rs` | Machine types, and the templates of values: expressions, arrays, records, calls |
| `codegen/stmts.rs` | Functions and statements, walking the IR: declarations, assignments, contexts, returns |
| `codegen/places.rs` | Paths (`a[i].b.c[j]`), views' bases and brackets, receivers, and constants, read from the IR |
| `codegen/coll.rs` | Named text types, the text helpers, and collections |
| `codegen/views.rs` | Views (R84): blocks, columns, and rows with steps of their own |
| `codegen/io.rs` | The process built-ins (provisional, design notes 13.10) |
| `codegen/holes.rs` | Text holes (LN-253): written part by part, or built as text of the literal's longest length |
| `runtime.rs` | Support routines that don't depend on the system: buffered output, number printing, text helpers, error reports, the entry point |
| `windows.rs` | The Windows part of the runtime: writing, exiting, `read_file`, the entry point (kernel32) |
| `linux.rs` | The Linux part of the runtime, the same routines with raw `syscall`s |
| `io_runtime.rs` | Routines of the process built-ins for both systems, emitted only when a program uses them |
| `kernel/` | Oven, Lane's kernel (LN-511): the tables a program with tasks needs, from the bakery, and its tests against the VM |
| `codegen/oven/clock.rs` | Oven's clock layer for `--real-time` (LN-2248): the host's monotonic clock and the wait for an instant, the kernel's only operating-system calls |
| `codegen/oven.rs` | Oven's routines on x86-64: the concurrency built-ins, the instant, the queues, each task's job, device registers, and programs run together over links |
| `target.rs` | The targets, and what differs between them |
| `x86.rs` | The x86-64 encoder; it records where each instruction starts, and its tag |
| `disasm.rs` | A decoder for the forms the encoder writes, sharing no code with it, for the listing |
| `listing.rs` | `--listing`: the code traced to its source, the catalogue of inserted code, the summary |
| `dwarf.rs` | `--debug-info`: DWARF 4 sections from a plain description of the program |
| `pdb.rs` | `--debug-info` on Windows: a PDB (MSF 7.0, CodeView) from the same description |
| `codegen/debuginfo.rs` | That description: lines from the listing's tags, routines and frames, values and their types |
| `dwarf_tests.rs` | The DWARF read back by a decoder sharing no code with `dwarf.rs`, the `.debug` file, and the loaded bytes unchanged |
| `pdb_tests.rs` | The PDB read back by a reader sharing no code with `pdb.rs`, and the executable that names it |
| `certify.rs` | `--checks none` (R115): the checks the listing keeps, as errors with their kind and why (L0853) |
| `pe.rs` | The PE32+ executable writer (kernel32 and shell32 imports only) |
| `elf.rs` | The ELF64 executable writer (static, no interpreter; section headers only with `--debug-info`), and the `.debug` file |
| `object.rs` | Relocatable objects for a library C calls (R54): ELF64 `.o` and COFF `.obj`, the code's RIP-relative references as PC-relative relocations |
| `library.rs` | `lane build <package.lane> --library` and `lane header`: the package's `.liner` routines, built as a library |
| `codegen/export.rs` | The library's C entry points (the boundary's checks, Lane's own stack, the stop that returns to C) and its header |
| `library_tests.rs` | The objects read back, and a C program compiled with gcc (WSL) and the Microsoft C compiler and run against them |
| `differential.rs` | VM-versus-native tests (on Windows; Linux through WSL) |
| `agree.rs` | The tests' second engine: each program the tests run on the VM, built and run natively too |
| `listing_tests.rs` | The listing against the executable, and scans for code that can never run |

## Targets

The code generator, its templates, and the system-neutral runtime are the
same for both targets; runtime routines keep one internal convention (the
Windows x64 one: arguments in rcx, rdx, r8, r9, 32 bytes of shadow space)
everywhere. What differs:

| | `windows-x86-64` | `linux-x86-64` |
|---|---|---|
| File | PE32+ console executable (`pe.rs`) | static ELF64, `ET_DYN` (position independent), no interpreter, no section headers (`elf.rs`) |
| System calls | kernel32 imports | `syscall`: `read`, `write`, `openat`, `close`, `readlink`, `exit_group` |
| Stack | the PE stack, reserved and committed up front | the program's own, in zeroed static memory, switched to at the entry point; `ulimit -s` doesn't matter |
| `read_file` paths | relative to the executable (`GetModuleFileNameA`) | relative to the executable (`/proc/self/exe`) |
| L1008 reasons | Windows' texts ("The system cannot find the file specified.") | glibc's ("No such file or directory"), as `lane run` there |
| Arguments | `CommandLineToArgvW`, then UTF-8 | `argv` from the initial stack, as bytes |
| A failed write to standard output (a closed pipe, a full disk) | exit status 1, nothing written (LN-361) | `SIGPIPE` ends the program (its default action); if ignored, or for another failure, exit status 1, nothing written |

The ELF layout: headers in the first page, then code (read and execute),
read-only data (read), and data followed by zeroed data (read and write),
each on its own page at the same file offset as its address. Code reaches
data only RIP-relatively, so no relocations are needed and the kernel can
load the executable anywhere.

The Linux `write` keeps rsi and rdi, as kernel32's `WriteFile` does:
`out` keeps its source pointer in rsi across a flush.

## Libraries C calls (R54, LN-023)

`lane build pkg.lane --library [--target linux-x86-64|windows-x86-64]`
builds a package's body, with its `.liner`, into a relocatable object
(`pkg.o` or `pkg.obj`) and a C header (`pkg.h`); design notes 13.4 says
what crosses and how. The code generator, the templates and the runtime
are a program's (`new_cg_with`, `Runtime::emit_with`): what differs is
the glue in `codegen/export.rs`. The runtime's every exit (a failure
record written, or a failed write to standard output) jumps to the
library's stop instead of ending the process, and `fail` keeps its
record's address, whose code (`error[L1001]`) the stop reads. The stop
puts back the entry point's stack pointer and frame pointer, saved
before it moved to Lane's stack, marks the library halted, and returns
through the entry point's epilogue. Each entry point saves the C
convention's callee-saved registers (Lane's code may change any but rsp
and rbp), stores its register arguments, and reads every argument from
there or from the caller's stack, so the two conventions differ only in
where each argument is (`c_places`). The result goes to a slot in the
entry point's frame on Lane's stack, and a record, an array or text is
copied from there to C's buffer once the call returns (with the length
Lane gives in rax when it is known only when running, LN-452). A
proven build (`--checks none`) checks the library's trace as an
executable's is checked (`certify_trace`).

## The Cortex-M4 target (`thumb/`, LN-1879)

`lane build file.lane --main main --target cortex-m4 [-o out.elf]`
writes an ELF32 Arm image for a bare-metal Cortex-M4 (ARMv7E-M,
Thumb-2). `--target <name>` also takes a bakery `target` block whose
`chip` is a target file with `core: "cortex-m4"` (or `"cortex-m4f"`);
any other core is L1302 (LN-2002). The image goes next to the `.lane`
file as `.elf` by default, and the build line gives its sizes and the
memory it uses. `--checks all` keeps every run-time check, and a range
check the ranges proved stays out of the code, as on x86-64;
`--checks none` (a proven build) is refused for now (LN-2009).

It is a separate code generator over the same IR, smaller than the
x86-64 one: one template per IR instruction, each value kept in a frame
slot between instructions (no register allocation yet), and a refusal
(L1300, naming what) for anything it doesn't build (LN-2000). It never
compiles a program partly: a kept run-time check that a template doesn't
ask about is refused too, so no check is dropped unseen.

| File | Role |
|------|------|
| `thumb/asm.rs` | The Thumb-2 encoder: 32-bit forms, labels, `movw`/`movt` address fixups (no literal pools) |
| `thumb/gen.rs` | IR to Thumb-2: values, frames, AAPCS calls, arrays, texts, records, checks, holes |
| `thumb/runtime.rs` | Output through semihosting, 64-bit division and multiplication, copying, the stop, the reset handler |
| `thumb/data.rs` | Read-only data (deduplicated texts) and zeroed data |
| `thumb/layout.rs` | Where flash and RAM are: the chip file's regions, or the default map |
| `thumb/elf32.rs` | The ELF32 writer: two loadable segments, sections and function symbols |
| `thumb/device.rs` | A register access as one `ldr`/`ldrh`/`ldrb` or `str`/`strh`/`strb` (LN-2006) |
| `thumb/tests.rs` | Capstone encoding checks, and programs run in Unicorn against the VM |
| `../../tools/run_thumb.py` | The Unicorn runner: semihosting, device regions, an instruction limit |

**Memory.** Flash holds the vector table (32 words: the initial stack
pointer, reset, the system exceptions, SysTick, 16 interrupts), the
code, read-only data, and the initial values of `.data`; RAM holds
`.data`, `.bss` and the stack, which grows down from the top of RAM. A
chip file's first region that isn't `writable` is flash and its first
writable one is RAM (LN-1887). With no chip file the default is flash at
`0x0000_0000` (1 MiB) and RAM at `0x2000_0000` (128 KiB), LN-2001. The
stack is sized from the call graph (each routine's frame along the
deepest chain, plus 256 bytes for the runtime); a program whose static
memory and stack don't fit RAM, or whose image doesn't fit flash, is
L1301. There is no heap. A recursion cycle (`-- recursion <= N;`, R5)
counts N + 1 of its largest frame, then the deepest chain any of its
routines calls outside it: the VM's depth check stops a call past N
below the first, so the stack can't be outrun. Its checks (each measure
at least 0, smaller in order than the running call's, the depth,
L1040 and L1041) are the x86-64 back end's, on a static block per cycle
holding the calls running and the current measures; each call keeps
the outer measures in its frame and puts them back as it returns.

**Reset.** The reset handler copies `.data` from flash, zeroes `.bss`,
turns on the FPU's coprocessors only if the program uses floats, opens
standard output and standard error through semihosting, runs the
module-level initialisation and the entry procedure, and exits with its
status. Every other exception goes to the fault path.

**Numbers.** A whole number is 64 bits in a register pair (low word
first), as on the VM (LN-2008); `adds`/`adcs` and `subs`/`sbcs` with
the V flag check overflow, a product checks through a runtime routine
using `umull`, and division uses `udiv` when both values fit 32 bits and
a shift-and-subtract loop otherwise, with every rounding the VM has.
Comparisons are `cmp` and `sbcs` on the pair. Bit patterns of 8 to 64
bits, with shifts and rotations of any count, as `operators::shifted`
defines them. A unit conversion is `(x * num + add) / den`, exact in
128 bits and rounded once as written (`semantics::convert`): a product
alone checks through `lane_mul64`, and one that divides goes through
`lane_convert64` (a 64 by 64 multiply with `umull` and `umlal`, the
offset, then a 128-bit shift-and-subtract division and the rounding),
with L1009 when the result doesn't fit 64 bits. A fixed-point value
(`_q`) is its stored whole number; a hole shows its exact decimal
through `lane_out_fixed`, as `fixed::show` does, and a range check that
fails shows the value and bounds the same way. A fixed-point product
stored at a coarser delta is rounded once (`product convert`, LN-1746)
through `lane_product64`, which shares `lane_convert64`'s division: the
product of two 64-bit values is below 2^126. A product whose factor
isn't 1 or -1 (its 192-bit middle) is refused, as are 128-bit whole
numbers and fractions. binary32 floats (a unit with `float 32` in its
recipe) run on the FPU (FPv4-SP): `vadd`, `vsub`, `vmul`, `vdiv`,
`vsqrt` and `vcmp` on `s0` and `s1`, with the bits moved to and from
core registers by `vmov`. A divisor of zero is L1002, a non-finite
result L1009 and the root of a negative L1110, tested on the bits as
the VM does; `compare` is `vcmp` then `vmrs`. The five roundings to a
whole number are the runtime's `lane_f32_whole`, which works on the
bits (no FPU rounding mode is changed), and a hole shows the exact
decimal through `lane_out_f32`, as `floats::show`. binary64 is refused
with L1304: the FPU does binary32 only (LN-2004).

**Nullable values and views.** A nullable scalar or record (`_n`) is
its value, then a presence byte in the next double word: 16 bytes for
a scalar, and the record's size plus 8 for a record. `null` is all
zeros, `is null` and `on null` read the presence byte, and a hole
shows `null` or the value, as the VM writes it. A view (R84) is the
address of its first element and each dimension's length, in the
frame: index brackets, then at most one range, then whole dimensions,
so the elements are next to each other. Its bounds checks are the VM's
(L1001, with the same messages). A store into a view of a local array
(`xs[a .. b] := ys;` or `:= { all := v };`) copies an array of the
view's length (L1011 when the lengths differ) or fills every element.
A view whose elements aren't next to each other, and a checked range
over an array parameter, are refused. A whole row is stored as an
array of the remaining dimensions; an array of records or texts is
filled by copying the value into each element. `==` and `!=` on two
records of one type, two texts, or two arrays of one layout compare as
`operators::equal` does: field by field through `lane_memeq`, a text by
its characters in use, a nullable field null on both sides or present
and equal. A nullable value's range check runs only when it is
present, and a character passed for a text parameter is a text of one.

**Calls.** AAPCS for scalars: each one (a whole number, flag,
character, choice or bit pattern) is a double word, in an even register
pair (r0:r1 or r2:r3) or an 8-byte-aligned stack slot, and a result
comes back in r0:r1. An array is its address and
each dimension's length, a text its address and capacity, a record its
address, and an aggregate result goes through an address the caller
passes first (LN-2007). Each routine saves r3 to r11 and lr, and r11 is
its frame pointer. A routine with a contract that names its caller reads
the calling line from a static word the caller sets (`called from line
N`), as the x86-64 back end does.

**Stops.** A failed check writes the VM's exact report (code, message,
source line, help) to standard error through semihosting, then exits
with status 70 (SYS_EXIT_EXTENDED), then turns interrupts off and waits
in a loop. Semihosting is for debugging only: it needs a debugger or an
emulator, and on a board running alone `bkpt` faults; what a stop does
in the field is LN-2003.

**Output.** `write_output` and text holes go through a 256-byte buffer
written with semihosting's SYS_WRITE, flushed at exit and before a
stop's report. Semihosting output is slow and debug-only too.

**Testing.** `tests.rs` checks every encoder form against Capstone, and
runs each stage 0 test program, the programs written for this target,
and a slice of the fuzzer's seeds (`LANE_THUMB_FUZZ_SEEDS`, 60 by
default) on the VM and in Unicorn (`tools/run_thumb.py`, Cortex-M4 CPU
model): standard output, standard error and the exit status must match.
Programs the target doesn't build yet are listed, not failed. The tests
skip, saying so once, when Python lacks `unicorn` or `capstone` (`py
-3.14 -m pip install --user unicorn capstone`). The runner maps the
peripheral (`0x4000_0000`) and system (`0xE000_0000`) areas as device
memory: `--trace-devices` prints each access and `--device ADDR=VALUE`
gives a register's value; `--limit N` stops after N instructions (exit
124).

Compared: GCC and Clang need a linker script and a start-up file from
the vendor or CMSIS; Rust's cortex-m-rt provides the reset handler and
vector table and takes `memory.x`; GNAT's ravenscar runtimes are built
per board. Lane writes the vector table, reset handler and layout
itself from the chip's target file, with no linker.

## Proven builds (R115)

`lane build ... --checks none [--format json]` compiles as usual, then
refuses to write the executable while any run-time check remains: every
failure path in the code (`CHK-...` in the listing) and every statement
that stops each time it runs (`STOP-...`). Each is an error, L0853, with
its file, line, kind (range, bounds, overflow, division, length, file,
...), and why it couldn't be proven: for a range check, the stored
value's interval against the declared range (`lane ranges`); for the
others, what stage 0 proves of that kind. `lane check --checks none
--main <procedure>` reports the same without building. A build with
none writes the development build's executable, byte for byte (R110).

## Declared with no value, and whole-array assignment (R112, R113)

A variable declared with no value gets storage and no store where it is
declared: the checker proved it is assigned before it is read
(`definite.rs`), so a store there would write a value nobody reads
(R100). A collection or a named text still starts as its type's empty
value. `grid := { all 0 };` finds the place (a variable, a row after its
bounds check, or a record's array field) and fills it with `rep stos`,
or a record element by element; a list is built in a temporary first,
since its items may read the place, then copied in.

## The process built-ins

`argument_count`, `argument`, `write_output`, `write_error`,
`standard_input`, `open_file`, `create_file`, `append_file`,
`read_chunk`, `write_file`, `close_file`, and `current_folder` (design
notes 13.10) are compiled by `codegen/io.rs`, with their routines in
`io_runtime.rs`. `argument(k)` is a view (a pointer and a length slot):
the argument is copied into a 64 KiB buffer of its call site's own in
static memory (UTF-8 from `CommandLineToArgvW` on Windows, `argv` as
bytes on Linux); a view is read where it is written and nothing
recurses, so the buffer is free again when the call site runs again.
The three opens, `read_chunk`, `write_file`, and `current_folder` give an
outcome of the language's recipe (`open_result`, `read_result`,
`write_result`, and `folder_result`, lowered to records), built in place:
zeroed (so its bytes are canonical), then filled by the routine: `read`
and `folder` write straight into `data__byte` or `folder__byte` and store
the count beside it. `write_output` goes through the output buffer,
`write_error` straight to standard error, `write_file` straight to its
file (`write` on Linux, `WriteFile` on Windows, until every byte is
written). The three opens share one routine: `openat` with their flags
on Linux, `CreateFileA` with their access and disposition on Windows.
`current_folder` is `getcwd` on Linux, and `GetCurrentDirectoryW` then
`WideCharToMultiByte` (UTF-8, as the arguments) on Windows. The exit
status is a word of static memory that the entry point passes to the
exit call: 0, or the main procedure's result (in rax when it returns, R37). File
numbers are Linux descriptors or Windows handles; standard input is
never closed.

## Static types

Each value's machine type is fixed when compiling:

| Type | Machine form |
|------|--------------|
| whole number (`_i`, or a name with no type) | 64-bit signed whatever its declared range (widths from ranges come next, R86), every `+ - *` and `/` checked for overflow (L1009) |
| 128-bit whole number (`_i` whose declared range goes beyond 64 bits, LN-1403) | its low word, then its high word, two's complement, kept in memory as a record is (`AggKind::Wide`, `codegen/wide.rs`): stored, copied, passed by address and returned through a result slot by the record code; worked out in a register pair (LN-1577): `+ -` and negation with `add`/`adc`, `sub`/`sbb` (the high word's overflow flag), comparisons and range checks with `cmp`/`sbb`, `*` of numbers within 64 bits with one `imul`, `/` toward zero and `rem` of such numbers by a positive divisor with one `idiv`; a larger product, the other roundings, `mod`, a unit conversion (exact in 256 bits, LN-1574), `to_float` (LN-1575), text (a fixed-point value's too, LN-1573) and `parse_integer` by the routines of `wide_runtime.rs`; a 64-bit operand widens (`cqo`), and a 128-bit value narrows to its low word only where a 64-bit range is checked or proved |
| 256-bit whole number (`_i` whose range goes beyond 128 bits, LN-1940) | its four words, least significant first, two's complement, kept in memory as a 128-bit one is (`AggKind::Wide(256)`, 32 bytes): `+ -` and negation as a carry chain of four `adc`s or `sbb`s (the top word's overflow flag), comparisons and range checks with `cmp` and three `sbb`s (equality with `xor`s and `or`s), inline; `*` (sixteen `mul`s into eight words), every rounding of `/`, `rem`, `mod` (shift and subtract over all 256 bits), a unit conversion (exact inside in five words), `to_float` (binary64), text and `parse_integer` by the routines of `huge_runtime.rs`; a narrower operand widens (its top word's sign copied up), and a value narrows to its low words only where a narrower range is checked or proved |
| float (`_f`, R116) | the 64 bits of an IEEE 754 binary64 value, held like a whole number and computed in `xmm0` and `xmm1` by SSE2 scalar instructions only (no x87, no FMA; `codegen/floats.rs`); a divisor of zero is L1002 and an infinite result L1009; shown by `fmt_f64` (`runtime.rs`) as its exact decimal, as `floats::show` |
| `__flag` | 0 or 1; one byte in arrays |
| `__character` | one byte |
| `__text[N]` (LN-195) | its length (8 bytes), then its N characters, those past the length 0 (`AggKind::Text`, 8 + N rounded up to 8); read as an array whose length is the stored one |
| a named text type (`__wire_name`, R95) | text of the type's capacity, kept the same way: a variable, a field, an element of an array of them, a collection item, and what a nullable one holds |
| `__character[N]` | an array of N characters, all of them data |
| `__bits8/16/32/64` | exact-width unsigned, 1/2/4/8 bytes in arrays |
| `__byte` (raw data, LN-246) | as `__bits8`: one byte in arrays; the checker keeps the two apart |
| bit-pattern literal | width 0, as in the VM: it takes the width of where it is used |
| a choice (`__gate`) | the member's position (0, 1, ...), 4 bytes in arrays and records |
| a record (`__wheel_state`) | its fields in memory (below) |
| nullable (`_i_n`, `_n`) | the value, then a presence byte (below) |
| a collection (`__point_queue`, R92) | a block of memory: a header, then its items (below) |
| a view (`line__text[first + 6__count_i .. first + 12__count_i]`, R84) | a pointer and a length per dimension, like an array parameter; a block or a column (`grid[y: first + 2__count_i .. first + 4__count_i][x: first + 4__count_i .. first + 8__count_i]`, `grid[x: first + 2__count_i]`, its brackets in any order) has a step per dimension too (`codegen/views.rs`) |

A declaration's type is its initializer's type, as in the VM; the name
must agree with it (a mismatch is a build error, L0701), and `__bitsN`
names size their literals as the VM does. A name whose unit is a record,
a choice, or nullable has that type, whatever its initializer.
Parameters have no initializer, so their type comes from the name alone
(no type means whole number). A function's result type is that of its
`return` values, which must all agree (one-dimensional arrays may
differ in length: the caller keeps room for the longest, and the
function gives the length, LN-452), or the record or nullable type
its name gives. A fixed-point (`_q`) value is its stored whole number
(LN-108), and a fraction (`_r`) is held as a whole number, as the VM
holds it until bounded fractions are built (LN-066). Nullable plain
text (`__text_n[16__count_i]`) is compiled as a variable (text and a presence
byte) but not as a parameter, a field, or a result (L0701, LN-1205); a
nullable bit pattern (`__bits8_n`) is a bit pattern and a presence
byte, and a nullable named text type (`__wire_name_n`) is text and a
presence byte. Every value is in
a numbered slot of the IR, which carries the slot's declared name (for
what its unit implies) and its static type from the type table
(`typed.rs`); each instruction's static type is in the IR too.

## Records, choices, and nullable values

Choices are scalars like numbers: `on` over a choice is a compare chain
on the position, and `==` compares positions. A choice has no default
format in a hole (LN-253), so nothing maps a position to its name.

Records and nullable values live in memory and are never held in a
register:

- **Record layout:** the fields in declaration order, each at the next
  offset that is a multiple of its alignment (its element size: 8 for
  whole numbers, 4 for choices, 1 for flags and characters, the width
  for bit patterns, and the largest field's for a record); the size is
  rounded up to the record's alignment. Array fields are laid out in
  place (`names__character[city: 10__count_i][letter: 16__count_i]` is 160 bytes). There is no
  reordering (R24 allows it; this keeps the layout readable from the
  recipe). Records are laid out when first used, so a recipe record the
  program doesn't use can't stop a build.
- **Nullable layout:** the value at offset 0, then one presence byte
  (1 present, 0 null), padded to the value's alignment: `_i_n` is 16
  bytes, `_n` on a flag 2 bytes. A nullable record holds the record at
  offset 0, so a nullable record known present is used in place.
- **Canonical bytes:** a null value is all zero bytes, and every record
  is zeroed before its fields are written, so padding is always zero.
  Equal values therefore have equal bytes: record `==` (field by field,
  R79), array `==` on records, and nullable fields compare with one
  `repe cmpsb`.
- **Copies are by value:** a declaration, assignment, element, or
  field store copies the bytes. A record literal or a call is built
  straight into a declaration's storage, a record literal's field, or a
  function's result slot (nothing else can see them); an assignment
  builds the new value apart first, since it may read the old one.
- **Passing and returning:** a record or nullable argument is passed by
  address, read-only (a copy for a procedure when it is module-level,
  as for arrays); a value of another type (a number for a nullable
  parameter, `null`) goes to a temporary first. A record or nullable
  result uses the result slot, like an array.
- **Nullable values:** `is null` reads the presence byte; `on x`
  branches on it, and a guard (`leave`/`restart`/`return ... if x is
  null;`) is a conditional jump on it. There is no null default (R91). Anywhere a single value is needed, a nullable value is known
  present (the checker proves it, R82), so its value is read without a
  check. Storing a value sets the presence byte; storing `null` zeroes
  the whole value.
- **Methods** are plain calls: `x.f(args)` is `f(x, args)` (R85); there
  is no statement form. `null := f(args);` evaluates the call into a
  temporary.
- **Paths** (`a[i].b.c[j]`): each part's address is computed in turn;
  an assignment evaluates the value first, then the path, then stores,
  as the VM does.

## Outcomes and modules

- **Outcomes (R38)** never reach the back end: after checking, each one
  is lowered (`outcomes.rs`) to a choice of its members and a record
  whose first field holds the member, followed by one field per payload.
  A member is built as a record literal naming the member and its own
  payload; the other payload fields stay zero bytes, as in any record
  literal, and the checker allows a payload to be read only in its own
  member's `on` branch. So an outcome is laid out as a record: the tag
  (a choice, 4 bytes) plus every payload, not yet the planned tag plus
  the largest payload with the payloads overlapping.
- **Modules (R26, R43)** are linked into one executable: `project.rs`
  merges the program and every module it imports into one program
  before code generation (modules first, private module items renamed
  `module:name`, which no Lane name can spell). Each span carries the
  number of its source file, and `build_files` takes every file's path
  and text, so a run-time error in a module is reported in the module's
  file, as `lane run` reports it.

## Named text types, views, collections, and text helpers

`codegen/coll.rs` compiles them with the semantics of
`crate::collections`, which the VM uses.

- **Text** (LN-195, `line__text[80__count_i]`, a named text type, R95): its
  length, then its characters, the rest of its capacity 0, so equal
  texts have equal bytes and a record of texts compares byte for byte.
  It is read as an array of its characters in use (`text_ref`: for one
  reached through an address, the characters' address and the length go
  to slots first), so an index, a view, a for-each, `last`, `==`, a hole
  and `write_output` see only the used part. Every store is one routine
  (`store_text`, VM: `fit_into_text`): a character is a text of one, a
  character array is not text (L1010), text longer than the capacity
  stops with L1011 (never cut), the characters are copied, what the old
  text had past the new length is cleared, and the length is written. A
  text parameter takes the characters' address, their count, and the
  capacity (a named text type's own, its length checked against it at
  the call once every argument is known, as the VM's `FitText`). A text
  result's characters go to the caller's room for the largest `return`
  and their count comes back in rax (LN-452, LN-1202). Text against text
  compares the lengths first, then the characters (LN-233); in a set or
  a map's keys, the characters decide, then the length.
- **Views** (R84) are made only where they are read (an argument, a
  for-each, the right of `:=`, `==`, a text method, `write_output`) or written
  (the place of `:=`): a pointer into the array and a length slot per
  dimension, like an array parameter's. A view whose only range is its
  first bracket keeps the array's layout; a block or a column has a
  step in bytes per dimension (`ArrRef::steps`), and is read, copied,
  compared, filled, and looped over element by element in
  place (`codegen/views.rs`). Each bracket is checked when the view is
  made, with the VM's messages (L1001), unless a constant or the ranges
  (`lane ranges`) prove it inside. A view of text is text, as long as
  the view; a view written as a place keeps its length, so it takes an
  array or text of exactly that length (L1011 otherwise), as in the VM.
- **Arrays indexed by a choice** (R102) arrive as plain arrays (the
  checker replaces the dimension with the member count and puts the list
  in member order); a choice index is its member's position.
- **Anchors** (R99): `first` is 0 (`xor eax, eax`); `restarts()` is
  compiled as everywhere else. `last` is the length of what is indexed
  (for text, its characters in use), less one: a constant for a declared array and for
  a function's result (whose size is always known when compiling, so
  the function isn't called again for its length, as the VM does), the
  length slot of a parameter or view.
- **Positions known when compiling** (`first`, `last`, `last - 1__count_i`,
  constants) inside a declared array, and a choice index (R102), have
  no bounds check: it could never fail (R100). Nor does a view whose
  start and length are constant and inside.
- **Checks the ranges prove** (design notes 5.2a): an overflow check
  (`jo`) where the operands' intervals prove the result fits 64 bits, a
  zero-divisor check where the divisor's interval excludes 0, and a
  bounds check on an index, a view, or `argument(k)` the intervals (or
  the relational bound against a length) prove inside are left out; the
  ranges give each proof by position (`Report::proofs`).
- **Text helpers:** `starts_with`, `find`, `find_last`, and
  `parse_integer` are runtime routines on a pointer and a length: every
  character in use is data, trailing spaces too (a single character is
  itself). `find_last` searches from the last position back;
  `starts_with`, `find`, and `parse_integer` read from the start only as
  far as they need, so a view to the end of a long input costs no more
  than a short one.
  `find`, `find_last`, and `parse_integer` give a nullable whole number; `parse_integer` gives
  null beyond 64 bits (beyond 128 or 256 where it is stored straight into a number that wide, LN-1571, LN-1940), as the VM does (the value is built negative, so
  `-9_223_372_036_854_775_808` parses). `character_from_code` checks
  0..127 (L1019).
- **Collection layout:** one block, `[count][head][capacity]` (8 bytes
  each), then `capacity` item slots, then (a map) `capacity` value slots
  from the next multiple of 8. The capacity is in the block because a
  parameter takes a collection of any capacity; a variable's is known
  when compiling. A collection is a variable or parameter like an array:
  a parameter is passed by address, read-only (a copy for a procedure
  when it is module-level). A function's collection result has the
  capacity of the collection it returns, in a result slot.
- **Changes in place:** `q := q.add(x);`, `q := q.without_first();`,
  and `q := q.without_last();` with the same variable on both sides
  change `q`'s block in place (R92). Elsewhere the method works on a
  copy with the receiver's capacity (a frame temporary), which needs a
  capacity known when compiling: a collection parameter is copied into
  a variable first.
- **Queue:** a ring buffer; its oldest item is at `head`. `add` writes at
  `head + count` (wrapping), `without_first` moves the head on,
  `without_last` only lowers the count.
- **Set and map:** the items (a map's keys) are kept sorted in the slots
  from `head` on (never wrapping), with a map's value at the same
  position. A lookup is a binary search from `head`; `without_first`
  moves `head` up one place and `without_last` lowers the count, both
  O(1). `add`
  and a new key move the nearer side: the items before the position down
  one place (with `head`) when there is room below and they are fewer or
  the end is full, otherwise the later items up one place (`std; rep
  movsq` or `movsb; cld`). An emptied set or map starts at slot 0 again.
- **Order (R88):** one generated comparison routine per key type, and a
  search routine that calls it, emitted after the program: whole numbers
  signed; characters, flags, bit patterns, and choices unsigned; named
  text by its bytes; records field by field in declaration order (not by
  the layout's bytes), each array field item by item; a null field before
  any value. A set with its own order (R103) has its own routines: each
  key compares a field (or the whole item) as above, a descending key
  negates the result, and the first key that differs decides. The order
  is part of the collection's type (`CollTy::order`, numbered in
  `Codegen::orders`), as in the checker.

- **Copies:** `a := b;` and `variable a[n] := b;` copy the items (a queue
  from its oldest, so the copy's head is 0) into `a`'s own capacity, and
  stop with L1018 if they don't fit. A for-each copies the collection
  first only when its body mentions it (or calls a procedure, for a
  module-level one), since the VM walks a copy of the items.
- **Full collections:** adding to a full queue or set, a new key to a
  full map, or copying into a smaller collection stops with L1018, at the
  same point as the VM (after the item is fitted and, for a set, after
  the search).

Arrays have static sizes from their declarations. A `name[]` parameter
takes any length: the caller passes a pointer and one length per
dimension, and the parameter is read-only. A parameter that may be
passed a block or a column (R84; found before compiling by following
the calls from every view with a bracket after its first range) takes
a step in bytes per dimension after its lengths; the caller computes
them for an array laid out row after row. Every other parameter takes
no steps, so its calls and its code are as they were. An array result uses a result
slot: the caller passes the destination's address. If the destination is
also named in the arguments (`grid := step(grid);`), or is module-level,
the result goes to a temporary first and is copied once. `return f(x);`
hands the caller's destination straight to `f`.

## Unit conversions

Units are checked when compiling (R96); what reaches code generation is
a conversion node (`ExprKind::Convert`, R25, R101) around a whole number
stored where a unit of the same dimension and another scale (or, for a
reading, another zero) is wanted: `(v × num + add) / den` with the
rounding the program wrote. It is compiled like the VM's
`Interp::convert`: `imul` by `num` into the 128-bit rdx:rax, a reading's
offset added to all 128 bits (`add`, then `adc` of its sign), then the
magnitude is divided by `den` with an unsigned `div` (its high half is
checked against the divisor first, so `div` can't fault). The quotient
is rounded by the remainder and the sign: toward negative infinity (a
negative value with a remainder grows in magnitude), toward positive
infinity (a positive one does), toward zero (the magnitude stays), away
from zero (it grows), or to nearest with ties to even, then given its
sign back. A result outside 64 bits
stops with L1009 ("arithmetic overflow converting feet to metres"), as
on the VM (`semantics::convert`: the product is exact, only the rounded
result must fit).

A whole-number division (R104) is an `idiv`, whose quotient (truncated
toward zero) is moved one step away from zero when the remainder isn't
0 and the method written after it says so: by the sign of the remainder
against the divisor's, and for nearest by `|r|` against `|d| - |r|`
(unsigned, so a divisor of `i64::MIN` works). A remainder means a
divisor of at least 2 in size, so the step can't overflow.

## Code generation

One fixed template per operation, shaped only by the six fixed rules of
design notes 13.1a (13.1):

- Values are computed in rax, with a right operand in rcx. A right
  operand that is a literal, `first`, a module-level constant given by a
  literal, or a variable's single value is read straight into rcx
  (rule 2); any other right operand is evaluated while the left one
  waits in a frame slot. A module-level constant given by a literal is
  an immediate inside functions (rule 3).
- Up to four scalar locals of each function live in r12 to r15 (rule 1,
  `stmts.rs`: `choose_homes`, by how often each is named, weighted by
  the loops around it); every other local and temporary is in the stack
  frame (`[rbp - n]`), module-level values in `.bss`, literals and error
  records in `.rdata`. A value in a register is `Loc::Reg`, which only
  `load_loc` and `store_loc` read and write: it has no address.
- Functions use an internal convention: argument words at `[rsp + 8k]`
  (callee: `[rbp + 16 + 8k]`), scalar results in rax, every register
  except rsp, rbp and r12 to r15 clobbered. A function saves the home
  registers it uses in its frame on entry and restores them before
  `ret`. Runtime routines use the Windows x64 convention, which keeps
  r12 to r15; the one generated routine that uses them (a collection's
  binary search) pushes and pops them.
- An arm's condition, a guard, and `leave`/`restart ... if` that compare
  two single values (not floats) jump on the compare's flags (rule 4);
  other conditions are 0 or 1 in rax, then a test and a jump.
- An element's address with a step of 1, 2, 4 or 8 bytes known when
  compiling is one scaled `lea` (rule 5); an index that is a literal or
  a local is read at the bounds check, and the last index stays in rax
  when nothing is evaluated before the check. A shift by a literal is
  one shift instruction (rule 6); its negative-amount check stays when
  the IR keeps it.
- Contexts are jumps in the IR, laid out by the lowering for every
  engine: `restart` re-checks the arms, `leave` jumps past the end. A
  for-each counts its position, and a context whose `.restarts()` is
  read counts its passes (`restart` increments the counter); any other
  context has no counter (R100, certification.md D7). No jump follows a
  branch that never reaches its end (it returns, leaves, or restarts),
  nor goes to the very next instruction. A for-each walks a copy of its
  array only when the lowering found the body could change the original
  (an assignment to it, or a procedure call for module-level arrays);
  parameters never need one. A for-each's test and its item compile as
  one compare and jump, then the item's address (the counter stays in
  rcx between them).
- `on` compares the value with each branch's members but the last's:
  the checker makes it exhaustive (L0811), so the lowering makes the last
  branch the fall-through with nothing after the branches. Nor does
  anything follow a function's body: every path ends in `return`
  (L0504), as the IR records.
- A parameter's own checks and fits, which the VM makes on entry (a
  character as text of one, a named text's length, an exact size), are
  made by the caller here: the fits when every argument is known, the
  sizes when compiling.
- A function is compiled the first time a call to it is compiled (the
  call needs what compiling it finds: its result's type and capacity,
  its parameters, its stack), in the middle of its caller; its code
  then moves to just before its caller's (`Asm::end_routine`), so each
  function's code is one stretch, and the functions it calls come
  before it, in the order of their first calls, as a post-order walk of
  the calls from the entry point would lay them out. The same goes for
  the functions the initialization of module-level values calls. No
  jump goes over anything. Functions nobody calls are not compiled.

## Run-time checks

Bounds (L1001, also of views), division by zero (L1002), overflow
(L1009, also of a unit conversion), `requires`/`ensures` (L1013/L1014, with "called from line N"),
negative shifts (L1015), bit-pattern sizes (L1017), array and text lengths
(L1011, also text that doesn't fit a named text type), full collections
(L1018), `character_from_code` (L1019), files (L1008), and ranges
(L1020: a whole number stored outside its declared range, where the
checker couldn't prove it in range; a compare and a branch each way, and
`null` passes for a nullable value). A store proved in range has no check. Each check jumps to a stub at the end of its function,
which calls `fail` with a *failure record*: the diagnostic rendered at
compile time by `render_human`, with placeholders for the values only
known at run time (the index, the length, the path). `fail` flushes
standard output, writes the record to standard error, and exits with 70.

Type errors that the VM finds while running (L1010, L1017: `"a" + 1`, a
number as a condition, `+` on bit patterns) depend only on types here,
so they are never compiled into a stop, code with no other path (R100).
The checker reports the ones certain from the names' units and the
literals, L0834 (`scalars.rs`); any other is a build error here, with the
VM's message. Both take it from the typing rules of the operators,
storing and the built-ins (`types.rs`), pure functions of types that the
tests check against the VM's own operators; nothing evaluates a sample
value. Every name is a slot of the IR, and a declaration's type is its
slot's static type.
A length or size known when compiling not to fit (L1011, L0620, a
literal beyond 64 bits) is still a compiled stop at the same point as
the VM's, and the code after it is not compiled.

## Listing

`--listing <file>` writes, beside the build, every instruction of the
code section (address, bytes, instruction) under the source line it was
compiled from, or named as catalogued inserted code: a prologue or
epilogue, a check (its compare, jump, and failure path, by diagnostic
code), a conversion, `rem`/`mod`, a shift amount, a copy the source
doesn't write, a generated routine, a runtime routine, the entry point.
Then the catalogue entries used, with what each does, and a summary:
instructions and bytes per class and entry, every check kept (each
failure path and its jumps, and why it couldn't be proven), and every
check left out with the reason.
`--listing-format json` writes the same as JSON.

The code generator tags each instruction while emitting it (`Asm::
set_tag`); the encoder records where each starts. The listing is made
from the finished executable: its code section, cut at those starts and
decoded by `disasm.rs`, which shares no code with the encoder and
refuses any form the encoder doesn't write. A tested property: the
listed bytes, concatenated, are the code section, on both targets. The
executable is the same with or without `--listing` (R34).

## Debug information (`--debug-info`, LN-1586, LN-1610)

`lane build ... --debug-info` writes debug information in a file of its
own beside the executable, so debuggers (and the editors that drive
them) stop on a Lane line, step a statement at a time, show the call
stack by routine name and line, and print values by their names as
written: `x.pdb` beside `x.exe` on Windows (LN-1587), for Visual Studio,
WinDbg and VS Code's C/C++ debugger; `x.debug` beside `x` on Linux, DWARF
for gdb and LLDB. The executable names the file by its name alone, not
its folder, so the two can be moved together. `--debug-info=embedded`
writes DWARF into the executable instead, as before (for tools that read
it only there: MinGW's gdb on Windows, a board's probe).

Without the flag the executable is what it always was, byte for byte.
With either, the code and the data are the same bytes at the same
addresses (`dwarf_tests.rs` and `pdb_tests.rs` check both targets), so
the listing, `--checks none` and R110's promise (a proven build is the
development build) hold for the code that runs. A build is the same
bytes each time, the executable and the debug file: the PDB's GUID and
signature come from a SHA-256 of both files, never the clock.

- **What the executable gains, Windows:** a section `.dbgdir` after the
  image's own (after `.bss`), holding a debug directory entry (data
  directory 6) and its CodeView record (`RSDS`, the PDB's GUID, age 1,
  and the file name), as MSVC's `/DEBUG` names a PDB; it takes 512 bytes
  of the file and a page of the image. The headers differ in the number
  of sections, `SizeOfInitializedData`, `SizeOfImage`, data directory 6,
  the new section header, and, when the section table outgrows 512
  bytes of headers (a program with no `.data`), `SizeOfHeaders`, which
  moves each section 512 bytes on in the file, never in memory. For
  example, a 5,120-byte program becomes 6,144 bytes, with a 65,536-byte
  PDB. Then `.pdata` and `.xdata`, the x64 unwind tables (data directory
  3), each on pages of its own, so that Windows debuggers walk Lane's
  stack (LN-1628, see Unwinding below); they add their file bytes, a
  page or more each of the image, and data directory 3 to what differs.
- **What the executable gains, Linux:** `.gnu_debuglink` (the `.debug`
  file's name, and its CRC-32, which gdb checks) and section headers
  naming it and the loaded parts, after the last loaded page; only the
  ELF header's three section-header fields change, and the header page
  isn't loaded. The `.debug` file is what `objcopy --only-keep-debug`
  writes: the same ELF header and program headers (each segment with
  no file bytes), the loaded sections as headers only (`SHT_NOBITS`) at
  the executable's addresses, then the DWARF sections. For example, an
  8,199-byte program becomes 12,744 bytes (most of it the padding to
  the next page), with a 4,272-byte `.debug` file.
- **Embedded, Linux:** the DWARF sections are after the last loaded
  byte, from a page boundary, and never loaded; section headers name
  them and the loaded parts (`.text`, `.rodata`, `.data`, `.bss`), which
  the file had none of; only the ELF header's three section-header
  fields change. **Embedded, Windows:** they are sections after `.bss`,
  named through the COFF string table (`/4`, as MinGW names its DWARF
  sections), read-only and discardable. PE has no section the loader
  skips, so Windows maps them too, after the data; the headers differ as
  for the PDB's section, with the string table's place too (LN-1611).
  `.pdata` and `.xdata` follow them, as in the PDB build (LN-1633), so a
  debugger that walks the stack by the image's unwind tables finds them
  here too, as in every executable MinGW's GCC and Clang write; they add
  data directory 3 and `SizeOfInitializedData` to what differs.
- **DWARF sections:** DWARF 4 (`dwarf.rs` says why not 5):
  `.debug_abbrev`, `.debug_info`, `.debug_line`, `.debug_str`,
  `.debug_ranges`, `.debug_loc`, `.debug_aranges` and `.debug_frame`. The compile unit
  is the whole program, in C99's terms (Lane names are C identifiers).
- **PDB streams:** the PDB info stream (version, signature, age, GUID,
  the named streams with `/names`, the IPI feature); TPI (the types) and
  IPI (the module's build information), each with its hash stream; DBI,
  with one module for the program (as DWARF has one compile unit: the
  routines of different files are interleaved, each just before the
  routine that first calls it, and debuggers find a `file:line` through
  every module's file list), its section contributions, the section
  map, the source files, and the optional debug header naming the
  section headers stream; the module's symbols (after `S_OBJNAME` and
  `S_COMPILE3`, an `S_BUILDINFO` naming an `LF_BUILDINFO` in IPI: the
  build's folder, the tool `lane`, the main source file, the PDB and an
  empty command line, each an `LF_STRING_ID`, as clang-cl writes them
  with `-gno-codeview-command-line`, so the build stays repeatable,
  LN-1764; LLDB names the compile unit by the folder and the file,
  LN-1735) and C13 lines (each file with its SHA-256, a `DEBUG_S_LINES`
  block per routine); the global symbols (`S_PROCREF`, `S_GDATA32`,
  `S_UDT`) and public symbols (`S_PUB32`, one per routine) with their
  hash tables.
  `llvm-pdbutil dump --all` reads every stream without a warning.
- **Lines:** from the tags the listing gives every instruction: a source
  operation is on its own line; inserted code (a prologue, a check's
  compare, its failure path at the end of the routine, a conversion) is
  on the line that caused it, as the listing attributes it, so a
  backtrace from a failed check names the check's line. A row is a
  statement start (DWARF's `is_stmt`, CodeView's statement flag) only
  where a statement's code starts and at a routine's first instruction;
  the failure paths never are. In DWARF, a statement written over
  several lines that holds no statement has a statement row of no
  length, at its start, for each later line no statement starts on, so
  a breakpoint there stops where the statement starts, as in `lane
  debug` (LN-1596; gdb does, LLDB keeps one row per address and goes to
  the next statement, LN-1736); a PDB has one line per address, the
  statement's own (LN-1626). Each Lane routine's first statement row is
  DWARF's `prologue_end`, where a breakpoint on the routine stops
  (LN-1731). The runtime and generated routines have no rows, so
  stepping goes over them; code of no line is CodeView's hidden line
  (0xF00F00).
- **Routines:** each Lane routine by its name as written, with its code
  (one stretch: DWARF's `DW_AT_low_pc` and `DW_AT_high_pc`, the PDB's
  `S_GPROC32`), and the initialization of module-level values; each runtime routine by
  its name (`fail`, `out`, `start`). A routine that gives a whole
  number, fixed point, a flag, a character or a choice has its result's
  type (DWARF's `DW_AT_type`, the return type of the PDB's procedure
  type, LN-1623), so `finish` in gdb shows what it gives (`Value
  returned is $1 = 300`); one that gives a float, a record, text, an
  array or a collection doesn't, since the code doesn't leave those
  where debuggers read a result (a float in rax, not xmm0; no address
  in rax), and a debugger would show a wrong value (LN-1710). In the
  PDB, each is an `S_GPROC32` whose type lists its parameters' types,
  with its frame (`S_FRAMEPROC`: rbp is the frame pointer).
- **Unwinding:** `.debug_frame` describes every routine, Lane's and the
  runtime's and the generated ones, from the machine code, by the same
  analysis the Windows tables come from (`unwind.rs`, below, LN-1617):
  each stretch of code whose instructions the paths reach has an FDE,
  with a row wherever the stack changes. A Lane routine's CFA is rsp + 16
  after `push rbp`, rbp + 16 after `mov rbp, rsp`, with rbp and the home
  registers saved below it, and rsp + 8 again after each return's `pop
  rbp`; a runtime routine's CFA moves with its pushes and reserves, each
  pushed register saved where it is; a leaf's is the CIE's (rsp + 8). So
  a backtrace from any instruction of a runtime routine (`break
  out_i64`, `stepi` into `fmt_i64`) reaches its Lane caller. The entry
  point isn't followed (on Linux it moves rsp to its own stack): its FDE
  says the return address is undefined, so it ends every backtrace. The
  same applies on Linux, whose runtime keeps a path (`/proc/self/exe`)
  among its code: only what control reaches is decoded. With either
  `--debug-info` form a code shape the analysis doesn't know stops the
  build (L0701), on Linux and with `--debug-info=embedded` too
  (LN-1711).
- **Unwinding, Windows (`unwind.rs`, LN-1628):** Windows unwinds x64
  through the image's `.pdata` (a sorted table of code ranges, each
  naming its unwind information) and `.xdata` (the unwind information:
  the prologue's codes, newest first). They are worked out from the
  machine code itself, with the crate's decoder: every path from each
  routine's entry is followed, and each instruction's stack state
  (what is pushed, reserved, and whether rbp is the frame) is known; an
  instruction that moves `rsp` or `rbp` in a way no unwind code
  describes stops the build (L0701), so a table is never wrong in
  silence. A model of Windows' own unwinder (`RtlVirtualUnwind`'s
  rules: the prologue's codes, the epilogue read from the code, chained
  information) then checks every instruction reached, and
  `unwind_tests.rs` has Windows itself (`RtlVirtualUnwind`) walk the
  stack from every instruction that `values` and `fails` run. A Lane
  routine's prologue (`push rbp; mov rbp, rsp; sub rsp, N`, then
  `mov [rbp-8], r12` and so on) is described as the equivalent `push
  rbp; sub rsp, 16F; lea rbp, [rsp+16F]`, since Windows counts saved
  registers up from `rsp`, not down from `rbp` (F is the frame offset,
  enough 16-byte steps to cover the saves). The `sub rsp, N` has no
  code: Windows would ignore one after the frame pointer, and LLDB
  would add it to the frame (LN-1730).
  The runtime routines are described as their prologues are written
  (`start`: `sub rsp, 0x28`; `fail`: `push rbx; push rsi; sub rsp,
  0x88`); the routines that touch neither `rsp` nor a kept register
  (`fmt_i64`, `text_size`, ...) are leaves, with no entry, as Windows
  allows. A stretch of a routine's body where it has pushed or reserved
  more (an argument area, a value pushed for a while) has an entry of
  its own, chained to the routine's first (`UNW_FLAG_CHAININFO`), as
  MSVC chains the parts of a routine it splits; Windows then takes them
  as one routine, so a jump between them isn't read as a return.
  The runtime's `open` has three entries (reading, writing, appending),
  each with the same prologue, that jump into one body: each entry's
  prologue is an entry of its own, and the code past it is `open`'s,
  chained.
  The main procedure keeps its caller's r12 to r15 in static memory
  (LN-1125), which no unwind code can say (LN-1630).
- **Values:** each parameter and local where the code keeps it: a frame
  slot, a home register (r12 to r15, 13.1a rule 1, for the whole
  routine), static memory (module-level values and the main procedure's
  locals, LN-1125), or the address in an argument word (a parameter
  passed by address; in the PDB, a pointer to it). A routine's frame
  base is its CFA (`DW_OP_call_frame_cfa`), so a parameter in its
  argument word is right from the routine's first instruction; a
  parameter the prologue loads into a home register has a location
  list: its argument word up to the load, then the register.
- **Scopes (LN-1615):** a local is described only where its name means
  something and it has its value, as `lane debug` shows it: from the end
  of its declaration's code to the end of its block's code (a for-each's
  item: its loop's), and in each failure path of a check made there, so
  a backtrace from a failed check shows the locals the check saw. In
  DWARF, the locals in scope over the same code are a
  `DW_TAG_lexical_block` (one range, or a range list), inside the block
  of the locals declared before them; gdb then lists none before its
  declaration has run (`break` on `variable doubled__metres_i := ...`,
  `info locals`: `No locals.`; `next`: `doubled__metres_i = 300`). A
  lexical block per declaration is the simplest form that hides a
  name: a location list alone leaves it listed as `<optimized out>`;
  `DW_AT_start_scope` would say where a scope starts in one attribute,
  but GCC and Clang don't write it, and it wasn't tried with gdb. In the PDB, a local or
  parameter is an `S_LOCAL` (which says which are parameters) with
  `S_DEFRANGE_FRAMEPOINTER_REL` or `S_DEFRANGE_REGISTER` over each
  stretch of its scope's code, as Clang writes them; a scope is an
  `S_BLOCK32` around its locals, as MSVC writes a C++ block, but
  CodeView's block is one stretch of code, so a scope in several (its
  block's code and the failure paths of the checks made there, at the
  routine's end) is a block per stretch, each with the scope's locals
  over that stretch, as C's sibling blocks each declare their own
  (LN-1713): LLDB lists a local only where it is in scope (before, it
  listed one before its declaration as `<variable not available>`),
  and from `fail` the locals the check saw. A static
  one is `S_LDATA32` (which has no ranges, so a block is all that limits
  where it is listed), a module-level value `S_GDATA32`.
- **Types:** a whole number is a signed base type named by its unit
  (`metres_i`; `whole` for a name with none), sized as stored; fixed
  point is `DW_ATE_signed_fixed` with `DW_AT_binary_scale` (delta
  1/2^k), `DW_AT_decimal_scale` (1/10^k) or `DW_AT_small` (1/N, GNAT's
  numerator and denominator), so a debugger that knows them shows the
  real value; floats, flags (`DW_ATE_boolean`) and characters; text as a
  structure of its length and its characters (`text[16]`), or, as a
  parameter, its characters in use; records as structures with their
  fields as written; arrays with their counts (a count known only when
  running, a parameter's or text's characters in use, is an artificial
  variable `counts__count_i__length`, `__length_0`, `__length_1`, ... for
  several, whose place is the length word, and the array's type beside
  the value names it by `DW_AT_count`, as Clang describes a C
  variable-length array with `__vla_expr0`, LN-1734: LLDB reads a count
  only so, and took an expression's own length for it; gdb lists the
  variable among the locals, LLDB doesn't, LN-1763; LLDB shows only one such
  dimension, LN-1760), and, for a parameter that may be passed a block or
  a column (R84), each dimension's `DW_AT_byte_stride` read from its
  step word, as gfortran describes an array section (LN-1616: gdb 10
  and LLDB here read the steps but show the elements as if laid out
  row after row, LN-1712; CodeView has no steps at all, LN-1714); choices as enumerations of their members; nullable
  values as their value and a `present` flag; collections as their
  count, head and capacity, then their items (and a map's values);
  outcomes (LN-1703) as `lane debug` shows them (LN-1600), not as the
  record they are lowered to: a structure of their member (`member`, an
  enumeration) and a variant part naming it, with a variant per member
  holding a structure named by the member of that member's payloads
  only, where they are in the record, as Rust describes an enum (the
  member a member of the structure, as GNAT writes an Ada record's
  discriminant: Rust's inside the variant part is lost with it in
  LLDB), so gdb shows the variant in use alone (`{member =
  PAIR__PROBE_READ, PAIR__PROBE_READ = {low__count_i = 3, high__count_i
  = 4}}`; `MISSING__PROBE_READ = {<No data fields>}`); LLDB reads a
  variant part only in a Rust compile unit, so it shows the member
  alone (`(member = PAIR__PROBE_READ)`, LN-1761). In
  the PDB, a whole number is CodeView's integer of its size, and its
  unit a typedef of it (`S_UDT`), since every value's name ends in its
  unit already; fixed point, which CodeView lacks, is its stored whole
  number in a structure named by its delta (`fixed_delta_0_05 {
  stored }`, LN-1625); stored text is its whole form, length then
  characters to its capacity; an array whose length is known only when
  running is a pointer to its first element (LN-1624); an outcome, as
  CodeView has no variant, is a union (`LF_UNION`) of its member and a
  structure per member holding that member's payloads, each at offset
  0, as Rust writes an enum for Windows: a debugger shows the member and
  every member's structure, the one the member names holding the
  payloads (LLDB: `member = PAIR__PROBE_READ`, `PAIR__PROBE_READ =
  (low__count_i = 3, high__count_i = 4)`, the others' empty or zero);
  Rust adds natvis files that show the member in use alone in Visual
  Studio and WinDbg, which Lane doesn't write (LN-1762).

What the debuggers show, checked with gdb 10.2 on Windows (DWARF,
`--debug-info=embedded`): breakpoints by `file.lane:line` and by routine,
`next`, `step`, `finish`, `bt` with Lane names and lines, and every value
above but fixed point, which gdb shows from 11 on (LN-1612); `info
locals` lists a local from its declaration to its block's end, `finish`
shows a whole-number result, `bt` works from inside a runtime
routine, an outcome shows its member and that member's payloads alone,
and `info locals` also lists the artificial variables a length known
only when running is read through (`counts__count_i__length = 5`,
LN-1734), but a block or column parameter prints row after row, its
steps not applied (LN-1712; LLDB doesn't apply them either). No debugger
was run on Linux (LN-1614): WSL has `readelf` and `objdump`, which read
the `.debug` file's sections, lines and DWARF without a warning, and the
executable runs with `.gnu_debuglink`. There is no Visual Studio, WinDbg
or cdb here; LLVM's tools read the PDB through the executable
(`llvm-symbolizer --obj=x.exe 0x...` gives `x.lane:LINE` for every
statement and names its routine; `llvm-readobj --coff-debug-directory`
the record; `llvm-pdbutil dump --all` every stream).

**LLDB** (22.1.2, LLVM's Windows build) reads both builds: the PDB with
its native PDB reader, the default here (`image dump symfile` says
`SymbolFile native-pdb`; with `LLDB_USE_NATIVE_PDB_READER=0` or
`plugin.symbol-file.pdb.reader dia` it loads no symbols from the PDB at
all), and the DWARF. LLVM's `lldb.exe` needs Python 3.11's
`python311.dll` and standard library; with Python 3.11 installed by
`uv python install 3.11`, from Git Bash:

```sh
PY="$APPDATA/uv/python/cpython-3.11.17-windows-x86_64-none"   # the folder uv made
export PATH="$(cygpath -u "$PY"):$PATH" PYTHONHOME="$PY"
"/c/Program Files/LLVM/bin/lldb.exe" -b \
  -O "settings set interpreter.stop-command-source-on-error false" \
  -o "b values.lane:5" -o run -o bt -o "frame variable" -o "thread step-out" -o kill values.exe
```

`lldb_tests.rs` runs these checks on `values`, `fails` and `outcomes`, both builds,
when LLDB and Python 3.11 are here (`LANE_LLDB` names `lldb.exe`,
`LANE_LLDB_PYTHONHOME` the Python folder; otherwise the newest 3.11 that
`uv` installed), and says it skipped them when not. What LLDB shows, on
`values`, `fails` and `temperature`:

- **Both builds:** breakpoints by `file.lane:line` and by routine (at
  the first statement, LN-1731); `run`, `next`, `finish` and `thread
  step-out` from a routine; `bt` from a Lane routine through
  `main` to `start` (the PDB build through the unwind tables, LN-1730,
  then Windows' own `BaseThreadInitThunk` and `RtlUserThreadStart`;
  the DWARF build ends at `start`, the outermost frame), and from `fail`
  through the routine whose check failed, at the check's line; `frame
  variable` with parameters, locals, whole numbers, flags, choices
  (`GREEN__COLOUR`), nullable values (`(value = 0, present = false)`),
  records and arrays of a known length; `image lookup -a` names the
  routine and line of an address anywhere in a Lane routine's code
  (LN-1627). A breakpoint on a statement's later line goes to the next
  statement (LN-1736), and in the frame above `main` r12 to r15 show
  `main`'s values (LN-1630). `step` goes into a call, and `b main` sets
  one location.
- **PDB build:** fixed point as its stored whole number
  (`(fixed_delta_0_05) level__metres_q = (stored = 47)`, LN-1625); an
  array or text parameter as a pointer (LN-1624; `parray 3
  counts__count_i` shows the elements); none of the main procedure's
  values in static memory (LN-1733). The compile unit is named by its
  source file (`image dump line-table values.lane` lists its lines,
  LN-1735). An outcome shows its member and every member's structure
  (LN-1703); a local isn't listed before its declaration where its scope
  is several stretches (LN-1713).
- **DWARF build:** fixed point not at all (`(void) level__metres_q =
  <type does not have a size>`, and a record's fixed-point field is
  left out, LN-1612); an array whose length is known only when running
  with its length (`(long long[]) counts__count_i = ([0] = 7, ..., [4] =
  4)`, `(unsigned char[]) words__text = "hello there"`, LN-1734), but one
  with two such lengths (a block parameter) as rows of unknown length
  (LN-1760); an outcome by its member alone, its payloads not at all
  (LN-1761); the main procedure's values in static
  memory only with `frame variable -g` (LN-1733).

## Stack

Each function's stack need is exact: its frame plus the deepest of its
callees (and the runtime routines). A recursive routine (R5, LN-065) is
compiled once, with a frame per call like any other; the routines of
its cycle need `N + 1` frames of the cycle's largest, where `N` is the
stated depth (`-- recursion <= N;`), above the deepest any of them calls
outside the cycle, since no more than `N` calls of it run below the
first. A development build checks that as each call enters
(`RecursionEnter`: the measure at least 0 and smaller than the
caller's, L1040, and the calls running, L1041, kept in 16 bytes of
static memory per cycle; RECURSION-EXIT puts them back before each
return). A proven build proves it, with no code. The PE stack
reserve and commit are set to the entry procedure's need plus 256 KiB for
Windows, rounded up to 64 KiB; on Linux the same size is reserved in
zeroed static memory, which the kernel maps lazily. The whole stack is committed up front, so no
stack probes are needed even for large frames (day 10 has 128 MB of local
arrays).

## Differences from `lane run`

- None in whole numbers: every engine is 64-bit by the same rules
  (`semantics.rs`, LN-350), so results outside `i64` (`-i64::MIN`,
  `i64::MIN / -1`, `absolute_value(i64::MIN)`, `to_count` of a 64-bit
  pattern with the top bit set) stop with L1009 on the VM too, and
  `i64::MIN rem -1` is 0 everywhere.
- The file in an L1008 report is the path as written; `lane run` puts the
  program's folder in front of it.
- Some programs the VM runs are build errors (L0701): values whose type
  changes, a name that disagrees with its value's type, arguments that
  don't match a parameter's type (including a bit-pattern literal passed
  to a `__bitsN` parameter), heterogeneous array lists, arrays whose rows
  differ in length, `read_file` anywhere but as the whole value assigned
  to a character array, array, record, and nullable results with
  `ensures`, functions that return arrays of a size not known when
  compiling, nullable text and bit patterns, writing a view with steps
  of its own with `write_output` (LN-294), record fields whose names
  don't say their
  type, a collection result returned from a parameter (its capacity
  isn't known), `ensures` on a function with a collection result, a
  for-each over a view of an array that its body changes when the
  view's lengths aren't constants, a nullable plain text parameter,
  field, or result (LN-1205), and an array of named text started from
  texts of another length.
- When a program has more than one error, the native program may report a
  different one first in a few cases: the VM checks the entry procedure
  only after initializing module-level values, and checks a row's length
  in copies (`grid := other;`) only for the first dimension. In a path
  with several indexed parts (`a[i].b[j]`), each index is checked as soon
  as it is computed; the VM computes all of them first.
