# Native back end (phase 1): Windows x86-64

`lane build <file.lane> --start <procedure> [-o out.exe]` compiles a
program to a Windows x86-64 console executable. Nothing else is involved:
no C compiler, no linker, no libc (R15, R52). The executable goes next to
the `.lane` file by default, because the files it reads are found relative
to the executable's own folder.

The goal is that a native program behaves exactly as `lane run` does on
the VM: the same standard output, the same coded run-time errors printed
to standard error (rendered as `lane run` renders them, with the source
line), and exit code 1 on error, 0 on success. `differential.rs` checks
this on every stage 0 test program (including those for records,
choices, nullable values, `on`, and methods) and on the ten Advent of
Code 2015 days; days 7 and 9 also run in their versions from before
records (`testdata/`), as extra coverage.

| File | Role |
|------|------|
| `codegen.rs` | Static types and template code generation |
| `runtime.rs` | Support routines: buffered output, number printing, files, error reports, the entry point |
| `x86.rs` | The x86-64 encoder |
| `pe.rs` | The PE32+ executable writer (kernel32 imports only) |
| `differential.rs` | VM-versus-native tests (Windows only) |

## Static types

Each value's machine type is fixed when compiling:

| Type | Machine form |
|------|--------------|
| whole number (`_i`, or a name with no type) | 64-bit signed, every `+ - *` and `/` checked for overflow (L1009) |
| `__flag` | 0 or 1; one byte in arrays |
| `__character` | one byte |
| `__text` | an array of characters |
| `__bits8/16/32/64` | exact-width unsigned, 1/2/4/8 bytes in arrays |
| bit-pattern literal | width 0, as in the VM: it takes the width of where it is used |
| a choice (`__gate`) | the member's position (0, 1, ...), 4 bytes in arrays and records |
| a record (`__wheel_state`) | its fields in memory (below) |
| nullable (`_ni`, `_n`) | the value, then a presence byte (below) |

A declaration's type is its initializer's type, as in the VM; the name
must agree with it (a mismatch is a build error, L0701), and `__bitsN`
names size their literals as the VM does. A name whose unit is a record,
a choice, or nullable has that type, whatever its initializer.
Parameters have no initializer, so their type comes from the name alone
(no type means whole number). A function's result type is that of its
`return` values, which must all agree, or the record or nullable type
its name gives. `_q`, `_r` and `_f` names are rejected (L0701), and so
are nullable text and bit patterns (`__text_n`, `__bits8_n`: the VM
stores into a null one without sizing it).

## Records, choices, and nullable values

Choices are scalars like numbers: `on` over a choice is a compare chain
on the position, `==` compares positions, and `print` maps the position
to the member's name.

Records and nullable values live in memory and are never held in a
register:

- **Record layout:** the fields in declaration order, each at the next
  offset that is a multiple of its alignment (its element size: 8 for
  whole numbers, 4 for choices, 1 for flags and characters, the width
  for bit patterns, and the largest field's for a record); the size is
  rounded up to the record's alignment. Array fields are laid out in
  place (`names__character[10][16]` is 160 bytes). There is no
  reordering (R24 allows it; this keeps the layout readable from the
  recipe). Records are laid out when first used, so a recipe record the
  program doesn't use can't stop a build.
- **Nullable layout:** the value at offset 0, then one presence byte
  (1 present, 0 null), padded to the value's alignment: `_ni` is 16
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
- **Nullable values:** `is null` reads the presence byte; `x otherwise
  d` reads it and evaluates `d` only when it is 0; `on x` branches on
  it. Anywhere a single value is needed, a nullable value is known
  present (the checker proves it, R82), so its value is read without a
  check. Storing a value sets the presence byte; storing `null` zeroes
  the whole value.
- **Methods** are plain calls: `x.f(args)` is `f(x, args)`, and the
  statement `x.f(args);` is the assignment `x := f(x, args);` (R85).
  `null := f(args);` evaluates the call into a temporary.
- **Paths** (`a[i].b.c[j]`): each part's address is computed in turn;
  an assignment evaluates the value first, then the path, then stores,
  as the VM does.

Named text types, collections (`queue`, `set`, `map`), views
(`line__text[6 for 7]`), the text methods (`starts_with`, `find`,
`parse_integer`), and `character_from_code` (R84, R92, R95) are not
compiled natively yet: a check before compiling names the first use
(L0701). The AoC 2015 days 6, 7, and 9 use them, so the differential
tests also run their earlier versions from `testdata/`.

Arrays have static sizes from their declarations. A `name[]` parameter
takes any length: the caller passes a pointer and one length per
dimension, and the parameter is read-only. An array result uses a result
slot: the caller passes the destination's address. If the destination is
also named in the arguments (`grid := step(grid);`), or is module-level,
the result goes to a temporary first and is copied once. `return f(x);`
hands the caller's destination straight to `f`.

## Code generation

One fixed template per operation, no optimisation (13.1):

- Values are computed in rax; every intermediate goes to a frame slot.
  Nothing lives in a register across a call or a statement.
- Locals and temporaries are in the stack frame (`[rbp - n]`), module-level
  values in `.bss`, literals and error records in `.rdata`.
- Functions use an internal convention: argument words at `[rsp + 8k]`
  (callee: `[rbp + 16 + 8k]`), scalar results in rax, every register
  except rsp and rbp clobbered. Runtime routines use the Windows x64
  convention.
- Contexts become jumps exactly as in the VM: a restart counter per
  context (`.restarts()`), `restart` increments it and re-checks the arms,
  `leave` jumps past the end. A for-each walks a copy of its array only
  when the body could change the original (an assignment to it, or a
  procedure call for module-level arrays); parameters never need one.
- A function is emitted the first time it is needed (its result type is
  needed at the call), with a jump over it when that is in the middle of
  another function. Functions nobody calls are not compiled.

## Run-time checks

Bounds (L1001), division by zero (L1002), overflow (L1009),
`requires`/`ensures` (L1013/L1014, with "called from line N"), negative
shifts (L1015), bit-pattern sizes (L1017), array and text lengths (L1011),
and files (L1008). Each check jumps to a stub at the end of its function,
which calls `fail` with a *failure record*: the diagnostic rendered at
compile time by `render_human`, with placeholders for the values only
known at run time (the index, the length, the path). `fail` flushes
standard output, writes the record to standard error, and exits with 1.

Type errors that the VM finds while running (L1010, L1017: `"a" + 1`, a
number as a condition, `+` on bit patterns) depend only on types here, so
the message is computed when compiling by asking the VM's own semantics
(`Interp::binary`, `store_into`, `size_bits`) about sample values, and the
program stops with it at the same point. Code after such a statement is
unreachable and is not compiled.

## Stack

Lane has no recursion, so each function's stack need is exact: its frame
plus the deepest of its callees (and the runtime routines). The PE stack
reserve and commit are set to the entry procedure's need plus 256 KiB for
Windows, rounded up to 64 KiB. The whole stack is committed up front, so no
stack probes are needed even for large frames (day 10 has 128 MB of local
arrays).

## Differences from `lane run`

- Whole numbers are 64-bit, the VM's 128-bit: results outside
  `i64` stop with L1009 (including `-i64::MIN`, `i64::MIN / -1`,
  `absolute_value(i64::MIN)`, `to_count` of a 64-bit pattern with the top
  bit set) where the VM would go on. Literals beyond `i64` stop with L1009.
- The file in an L1008 report is the path as written; `lane run` puts the
  program's folder in front of it.
- Some programs the VM runs are build errors (L0701): values whose type
  changes, a name that disagrees with its value's type, arguments that
  don't match a parameter's type (including a bit-pattern literal passed
  to a `__bitsN` parameter), heterogeneous array lists, arrays whose rows
  differ in length, `read_file` anywhere but as the whole value assigned
  to a character array, array, record, and nullable results with
  `ensures`, functions that return arrays of a size not known when
  compiling, nullable text and bit patterns, printing an array of
  nullable characters, and record fields whose names don't say their
  type.
- When a program has more than one error, the native program may report a
  different one first in a few cases: the VM checks the entry procedure
  only after initializing module-level values, and checks a row's length
  in copies (`grid := other;`) only for the first dimension. In a path
  with several indexed parts (`a[i].b[j]`), each index is checked as soon
  as it is computed; the VM computes all of them first.
