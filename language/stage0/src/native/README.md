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
this on every stage 0 test program and on the ten Advent of Code 2015 days.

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

A declaration's type is its initializer's type, as in the VM; the name
must agree with it (a mismatch is a build error, L0701), and `__bitsN`
names size their literals as the VM does. Parameters have no initializer,
so their type comes from the name alone (no type means whole number).
A function's result type is that of its `return` values, which must all
agree. `_q`, `_r` and `_f` names are rejected (L0701), and so are
records, choices, nullable values, `on`, methods (`x.f(...)`), and
`null := ...` (R79-R85, R91, R94): a check before compiling names the
first use. The AoC 2015 days 7 and 9 now use them, so the differential
tests run their earlier versions from `testdata/`.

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
  to a character array, array results with `ensures`, and functions that
  return arrays of a size not known when compiling.
- When a program has more than one error, the native program may report a
  different one first in a few cases: the VM checks the entry procedure
  only after initializing module-level values, and checks a row's length
  in copies (`grid := other;`) only for the first dimension.
