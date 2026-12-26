# Proposal: direct FPGA synthesis

Status: **decided (LN-890), first slices built** in stage 0: `lane fpga
<file> --top <function>` writes synthesizable Verilog-2005 for one pure
function, straight from the Lane IR. The design notes (13.12) describe
what is built; this file keeps the mapping in full, what is not built
yet, and how other languages and tools do it.

The owner's decisions (2026-11-28): target FPGA logic by **direct
synthesis** (Lane straight to Verilog or VHDL), not by writing C for an
HLS tool; no floats on the FPGA target at first; fixed point (`_q`) and
whole numbers (`_i`) are the number types.

---

## 1. Why Lane suits hardware

A high-level synthesis tool spends most of its effort recovering facts
a C program hides: how wide each value really is, whether two pointers
alias, how many times a loop runs, whether recursion is bounded. Lane
states them:

- **Exact widths.** Every whole number has a range, so a value's width
  is known: `range 0 .. 120` is 7 bits. Vitis HLS needs `ap_uint<7>`
  written by hand to get the same; plain C `int` is 32 bits of logic.
- **No pointers, static memory.** Arrays have sizes known when
  compiling. Nothing aliases.
- **Bounded loops.** A loop runs over an array, a counted number of
  times, or under a `-- decreases` measure.
- **Fixed point with exact rounding.** A `_q` value is a whole number of
  steps of its delta; rescaling by a binary delta is a shift.
- **Run-time checks known one by one.** The IR records each check as
  kept or proved away, so the hardware knows exactly which ones it
  needs.

## 2. The mapping

| Lane | Hardware | Built |
|---|---|---|
| A pure function | A Verilog module; its parameters are input ports, its result an output port named after the function | yes |
| Whole number, `range a .. b` | A wire of the fewest bits that hold `a` and `b`: unsigned at a port when `a >= 0`, signed otherwise; inside, signed two's complement with one more bit where needed | yes |
| Fixed point (`_q`) | Its stored whole number, at the width its range and delta give (`0.0 .. 60.0 delta 0.001` is 16 bits) | yes |
| Flag, character, byte | 1, 7, 8 bits | yes |
| Bit pattern (`bits8` to `bits64`) | Its bits: `and or xor not`, shifts and rotations by a constant (wiring), wrapping `+% -% *%` (the low bits) | yes |
| Choice | Its member's position, from 0, in the fewest bits | yes |
| `+`, `-`, `*` | An adder or multiplier at the exact width of the result: nothing wraps, as nothing does in Lane | yes |
| `/` with a rounding, `rem`, `mod` | A divider and a fix-up step for the rounding; by a constant, no divider: a shift for a power of two, otherwise a multiply by a constant and a shift, then the fix-up | yes |
| A conversion (delta or unit) | A multiply by a constant, an add, and a division by a constant with its rounding (a shift for binary deltas) | yes |
| Comparisons, `minimum`, `maximum`, `absolute_value` | Comparators and multiplexers | yes |
| `if` / `else if` / `else`, guards, `on` over a choice, `and`/`or` | Multiplexers: every path is computed, the conditions choose | yes |
| A call of a function | Inlined: its own copy of the logic at each call | yes |
| A local array | A register file: one register per element; an index is a multiplexer, a store an enable per element | yes |
| A module-level constant (a value or an array) | Constants, folded into the logic | yes |
| A loop (`restart`, a for-each, `restarts() < N`) | A finite state machine: one state per loop start, one clock cycle per pass | yes |
| A call of a function with a loop | Its states join the caller's machine; values the caller has pending are held in registers | yes |
| A kept run-time check | A `fault__flag` output, sticky until reset; the result is 0 | yes |
| A proven build (`--proven`) | No `fault__flag`; refused (L1205) while any check remains | yes |
| A constant-count loop unrolled into logic | Logic for every pass, no state | no |
| A large array in block RAM | One read and one write port a cycle, passes scheduled around it | no |
| An array as the top function's parameter or result | Ports per element, or a memory interface | no |
| Records, outcomes | Each field its own wire | no |
| Tasks | Parallel processes, each its own machine | no |
| Channels | FIFOs between processes, with full and empty | no |
| Shared values | Registers written by one process, read by others | no |
| Floats | Refused (L1200), as decided | refused |
| Text, collections, nullable values, procedures, files | Refused (L1200, L1201) | refused |
| Recursion | Refused (L1203): a circuit has no stack | refused |

## 3. Why from the IR

Two forms could feed the back end: the typed tree (`typed.rs`, the
syntax with every name and type resolved) or the IR (`ir/`, linear stack
code with jumps). The FPGA target reads the **IR**:

- The IR is the one form every engine reads (LN-322); a stage 1 compiler
  that writes it gets the FPGA target with no work of its own, as it
  gets the VM and native code.
- It already holds every decision the hardware needs and must not make
  again: which checks are kept and which are proved away (with the
  proof), each conversion's exact factor and rounding, every slot's
  range, the omitted code, and the loops.
- Its jumps all go forward except a loop's jump back. So merging paths
  is one pass in instruction order, the way an HLS tool works from a
  control-flow graph (Vitis HLS starts from LLVM IR, not from C syntax).
  Stack code with each value used once is an expression tree, so no
  expression structure is lost.

The typed tree would give `if` and loops as syntax, which is tempting
for a state machine, but it would mean deciding the checks, the
conversions and the ranges a second time.

## 4. How it works

**Symbolic execution with merged paths.** The back end runs the IR with
graph nodes for values. A conditional jump splits the path; where paths
meet (an instruction some jump targets), their states merge: each slot
becomes a multiplexer chosen by the paths' conditions. A call pushes the
callee's frame and runs its instructions inside the caller's; a state's
place is its list of call sites and its instruction, which sorts in the
order of the inlined code, so every join still comes after its paths.

**Intervals give widths.** Every node carries an exact interval worked
out from its operands' (exactly, for `+`, `-`, `*`), and the interval
gives the width. Comparisons the intervals decide fold to constants, as
do operations on constants. Equal operations on equal operands are one
node.

**Loops are clock cycles.** The target of a jump back is a state. A
*segment* is what one clock cycle computes: from a state (or the entry)
to the next loop start, reached forward or by the jump back, or to the
`return`. Every slot and pending stack value at a loop start is a
register. A register's width is the union of what is written to it,
found by running the segments again until nothing changes: the first
run starts each register at 0, each run grows it to hold what the last
one wrote, a bound still growing after three runs jumps to its slot's
declared range (or 64 bits), and up to three more runs then narrow it
again while every write still fits. This is abstract interpretation
over intervals with widening and narrowing, as a static analyser such
as Astrée works out ranges; the result holds every value the machine
can reach.

**Division by a constant needs no divider.** By a power of two it is a
shift; otherwise `x / d` is `(x * m) >> s` with `m` the smallest whole
number at or above `2^s / d` and `2^s` larger than the largest `x` times
`d` (the method of Granlund and Montgomery that C compilers use), then
the rounding fix-up from the floor and the remainder. A decimal fixed
point conversion (`delta 0.001` to `delta 0.01`) is one of these.

**The handshake.** A sequential module has `clock`, `reset__flag`
(synchronous, active high), `start__flag`, `busy__flag` and
`done__flag`. The inputs are read in the cycle `start__flag` is set;
`done__flag` is set for one cycle when the result is ready, and the
result holds until the next `done__flag`. This is the shape of Vitis
HLS's `ap_ctrl_hs` (`ap_start`, `ap_done`, `ap_idle`) and of Bluespec's
method ready/enable pairs, with Lane names.

**Run-time checks.** Where the IR keeps a check (a division by zero, a
range, an index, an overflow beyond 64 bits, a proof line in a
development build) and the circuit's own intervals can't rule it out,
the hardware computes the condition and sets `fault__flag`. In a
combinational module `fault__flag` follows the inputs; in a state
machine it is sticky until reset, and the machine stops at once with
`done__flag` (a Lane program stops at a failed check, so the hardware
does too, and its latency stays bounded). The result is 0 when
`fault__flag` is set: a defined value, never an undefined one (a
Verilog `x`). A division's divisor is never 0 in the circuit: where it
could be, 1 is used, and the check raises `fault__flag`. A proven build
emits no check at all and has no `fault__flag`.

## 5. Compared

- **Vitis HLS and Intel HLS (C and C++ subsets).** The nearest tools in
  purpose. They start from C, so widths need `ap_int<N>` or `ac_int`,
  loop bounds need pragmas (`LOOP_TRIPCOUNT`) for reports, and pointers
  need interface pragmas. Floats are allowed and become large cores.
  Neither is qualified for DO-254 or ISO 26262 part 5 work as a tool: its
  output is verified as hardware. The decision to skip HLS-ready C
  (LN-890) keeps Lane's ranges and checks in the output instead of
  re-deriving them in another tool.
- **Clash (Haskell).** Hardware is a pure function of its inputs and a
  state, a `Signal` of values; types such as `Unsigned 7` and `SFixed`
  give exact widths. Lane's model of a function as a combinational
  module and a loop as a machine is the same idea, with the clock
  hidden: Lane code says nothing about cycles.
- **Chisel (Scala).** A hardware construction language: Scala code
  builds a circuit, so the circuit is whatever the generator writes.
  Widths are inferred from operations, as Lane's are from intervals,
  but Chisel's `+` wraps (`+&` widens); Lane's never wraps.
- **Bluespec.** Rules that fire atomically, and methods with ready and
  enable signals. Its handshake discipline is the model for the start/
  done ports; its scheduling of rules is the model for tasks later.
- **VHDL's Ada heritage.** VHDL took Ada's syntax, strong typing, and
  ranged integer types (`integer range 0 to 120` synthesizes to 7
  bits), which is exactly Lane's range rule. Lane writes Verilog-2005
  first because the free tools read it best (Yosys's VHDL front end
  needs a plug-in); a VHDL writer would be a second, small printer of
  the same graph.

## 6. Verification

The tests (`src/fpga/tests.rs`) run each test function on the VM, the
reference, and as the circuit Yosys synthesizes from the Verilog,
simulated gate by gate from the BLIF netlist (`src/fpga/blif.rs`), and
compare every answer and every fault. Yosys is the YoWASP build
(`pip install --user yowasp-yosys`), found on the path or in Python's
user scripts folder; without it the tests say so and pass. Section 13.12
of the design notes gives the synthesis numbers: from 103 iCE40 LUTs
for a 7-by-7-bit multiply to 718 for a rounded decimal fixed point step,
and 29 to 35 flip-flops for the small state machines.

Hardware certification (DO-254 for airborne hardware, ISO 26262 part 5
for road vehicles) treats generated logic as hardware to verify, not as
software: the tests here are a start, and the generated Verilog carries
which checks it keeps in its header.

## 7. Open

Decisions the owner hasn't made, each built as option (a) for now:
whether a module with no check left still has a `fault__flag`
(LN-1800), what a failed check does (LN-1801), the handshake (LN-1802),
how a choice is encoded (LN-1803), and VHDL beside Verilog (LN-1804).

Not built yet: unrolling constant-count loops, block RAM for large
arrays, array ports, records, tasks as processes and channels as FIFOs
(LN-1805); the proof-line comparators a development build keeps
(LN-1806); a multi-cycle divider (LN-1807); a clock target and
pipelining (LN-1808); proving the proof lines in `--proven` (LN-1809).
