# Proposal: hardware access and calibration

Status: **proposal for the owner to review**, 2026-11-26. Nothing here
is decided or built. The owner asked for one proposal that covers three
findings: LN-024 (calibration), LN-026 (frozen widths and atomic
access), and LN-071 (hardware addresses without pointers, DMA). It also
answers most of LN-035 (no hardware access model). The decisions it
asks for are at the end, and each one has an entry in the
[findings register](../findings.md) (LN-560 to LN-573).

It builds on two proposals:
- [bit-packing.md](bit-packing.md), decided as option C: an
  `encoding <boundary> of <Record> { … }` maps an ordinary record to
  bits, with byte order and bit numbering both stated, `reserved` for
  unused bits, and `decoded(frame, boundary)` and
  `encoded(value, boundary)`. A register's layout is one of these
  encodings.
- [concurrency-and-timing.md](concurrency-and-timing.md): a task is a
  step procedure declared in the bakery; its connections (shared values
  and channels) are its parameters; interrupts are steps too. Registers,
  DMA transfers, and calibration values all become connections here.

Rules used throughout: R5 (static memory), R22 and R86 (ranges and
widths), R24 (layout of internal records), R34 (no build scripts;
target files), R37 (functions are pure; procedures have effects), R53
(no program-wide globals), R62 (DMA buffers), R63 (bit patterns), R80
and R122 (encodings), R93 (reserved words), R100 (validate where values
enter; no dead code), R108 (named numbers), R110 (proofs never change
the code), and R115 (`--proven` builds).

How to read it. Section 1 states the problems. Section 2 shows how
other languages and standards solve them. Section 3 sets up one running
example. Sections 4 to 7 take each part in turn: registers, atomic
access and frozen widths, DMA, and calibration. Each part gives options
and a recommendation, with Lane examples. Sections 8 to 12 list the
checks, the effects on existing rules, the new words, the effort, and
what is left for later. The decisions come last.

**The examples** follow today's rules and the owner's decisions that
are not built yet:
- ranges written `a .. b`, in declarations and views (LN-010);
- proof lines that start with `-- ` (LN-206);
- looping contexts named `loop_` (LN-311);
- a literal in an expression carries its name, `1__count_i` (LN-317);
- fills written `{ all := 0 }` (LN-482);
- constants UPPER, everything else lower case, records too (LN-003);
- one return point, after guards (LN-483);
- encoding lines with `:=` and one comma per line (LN-301);
- bakery blocks of `key: value` (LN-520).

The bakery holds things the bakery proposal hasn't covered (tasks,
registers, calibration), so every bakery and target file here is a
sketch in that form.

---

## 1. The problems

### 1.1 Memory-mapped registers

A microcontroller's peripherals (timers, ADCs, CAN controllers, GPIO)
are controlled through registers at fixed addresses. A C program writes
`TIM2->CR1 |= TIM_CR1_CEN;`. Behind that one line are six problems:
- **Address.** The register is at a number, such as `0x4000_0000`. In
  C the number becomes a pointer. Lane has no pointers.
- **Width.** A 32-bit register must be read with one 32-bit load. A
  compiler that reads it as four bytes, or merges two 16-bit writes into
  one, breaks the device. C leaves the width of a volatile access to the
  compiler.
- **Volatile.** Every read and write in the source must happen, once,
  in order. A read whose value looks unused may still clear a flag. An
  optimizer that removes or reorders it breaks the device.
- **Field access.** Some fields are read-only, some write-only. Some
  clear when read. Some clear when 1 is written to them ("write 1 to
  clear"). Unused bits must be written with a fixed value.
- **Read-modify-write.** Changing one field means reading the whole
  register, changing the field, and writing the whole register back.
  Two hazards: another task or interrupt may write the register between
  the read and the write; and writing back a "write 1 to clear" field as
  it was read clears it by accident.
- **Order and barriers.** Cores with write buffers may finish a store
  late. An interrupt handler that clears its flag as its last action can
  return before the store lands, and is entered again at once.

### 1.2 Atomic access

A value written by one task and read by another (or by an interrupt)
must never be seen half-written. A 64-bit value on a 32-bit core takes
two stores. A record takes many. LN-026 also notes that a range change
in a recipe can silently change a value's width, which breaks every
layout outside the program that depends on it.

### 1.3 DMA

A DMA controller copies data between memory and a peripheral without
the CPU. It needs the buffer's address and length. While it runs, it
writes memory that the program can see, which is a race exactly like an
interrupt. On cores with a data cache, the buffer must be cleaned before
the device reads it and invalidated before the program reads what the
device wrote, and no other data may share its cache lines. Some memory
can't be reached by DMA at all (tightly coupled memory on some parts).
R62 decided the direction: DMA buffers are static, with ownership, and
user code never sees an address.

### 1.4 Calibration

An engine or brake controller has hundreds to thousands of tuning
values: gains, limits, curves, and maps. Engineers change them while the
vehicle runs, on a test bench or a test track, without rebuilding the
software. Then the final set is flashed into every production unit as a
separate block of data. The problems:
- **Not constants.** The compiler must not fold them into the code.
- **Ranges.** A tool may write any value. The code must be correct for
  every value it can receive.
- **A fixed layout.** The tool finds each value by address and type
  from a description file. If a value's address or width changes, every
  saved data set breaks.
- **Consistency.** A tool writes a curve while a task reads it. The task
  must never see half of an old curve and half of a new one.
- **The description file** must be generated, not written by hand, or
  it drifts from the code.
- **Certification.** Aerospace calls such data loadable parameter data
  and has rules for verifying it apart from the code (section 2.7).

### 1.5 What Lane has already

- Encodings that map a record to bits, with every bit accounted for,
  fit and cover checked when compiling, and `decoded` that can't fail
  (bit-packing option C).
- Ranges on every whole number, and widths that follow from them by a
  fixed rule (R22, R86).
- No pointers, no globals (R53), and functions that can't read the
  outside world (LN-015).
- Proposed: steps, shared values (one writer, read as at the job's
  release), channels, and interrupt steps, all wired in the bakery
  (concurrency proposal).
- Code generated by fixed templates with no optimizer (13.1), and a
  listing that maps each instruction to its line.

---

## 2. How others do it

### 2.1 Ada and SPARK

- **`Volatile`.** Every read and write of the object goes to memory, in
  the order of the source.
- **`Atomic`.** Reads and writes are indivisible, and imply `Volatile`.
  The compiler refuses `Atomic` on an object it can't access in one
  instruction.
- **`Full_Access_Only`** (Ada 2022, GNAT's `Volatile_Full_Access`
  before it). Every access to a component reads or writes the whole
  object, so changing one field of a register record is one full read
  and one full write. Without it, GNAT may touch only the bytes of the
  field.
- **Address clauses.** `for Timer_Control'Address use
  System.Storage_Elements.To_Address (16#4000_0000#);` places an object
  at an address. `System.Storage_Elements` gives `Storage_Offset`,
  `To_Address`, `To_Integer`, and address arithmetic. `Import` stops
  the compiler initializing the object.
- **Record representation clauses** give the register's bits (see the
  bit-packing proposal, section 2).
- **SPARK** adds four properties for external state: `Async_Writers`
  (the outside may change it), `Async_Readers` (the outside may read
  it), `Effective_Reads` (a read has an effect, as clear on read), and
  `Effective_Writes` (every write matters). The prover treats each read
  of an `Async_Writers` object as a new, unknown value in its type.
- **svd2ada** generates register types and objects from SVD files.
- **Calibration:** nothing in the language. Projects place objects in a
  section with `Linker_Section` and handle the rest outside Ada.

**Lane takes:** the access rules of `Volatile`, `Atomic`, and
`Full_Access_Only` as fixed rules for every register access, with no
aspect to forget; SPARK's view of a read as a new value. **Lane
rejects:** addresses in the source, and address arithmetic.

### 2.2 Rust embedded

- **svd2rust** turns an SVD file into a peripheral access crate. Each
  peripheral is a struct of registers at its base address. Each
  register has `read()`, `write(|w| …)`, and `modify(|r, w| …)`, with
  separate reader (`R`) and writer (`W`) types, so a read-only field has
  no writer method. Writing a raw value with `bits()` is `unsafe`.
  Recent versions mask "write 1 to clear" fields in `modify`, so a
  read-modify-write doesn't clear them by accident.
- **Ownership.** `Peripherals::take()` gives the peripherals once, so
  only one owner exists. Drivers take a peripheral by value.
- **volatile-register** wraps a register as `RO<T>`, `RW<T>`, or
  `WO<T>`, using `read_volatile` and `write_volatile`. Writes are
  `unsafe`.
- **RTIC** binds tasks to interrupts. Shared resources are locked by
  raising the priority to a ceiling computed when compiling (the Stack
  Resource Policy). A resource used at one priority needs no lock.
- **DMA.** HAL crates move a `'static` buffer into a transfer object.
  The buffer comes back from `wait()` when the transfer ends, so the
  program can't touch it meanwhile. Fences around the transfer keep the
  compiler from moving accesses across it.
- **Atomics:** `core::sync::atomic` (`AtomicU32` and others). Some
  small cores have loads and stores but no compare-and-swap.

**Lane takes:** separate read and write types for a register, one owner
per peripheral, and DMA buffers that move to the device and back.
**Lane rejects:** raw pointers behind `unsafe`, and closures for
`modify` (R69).

### 2.3 C with CMSIS and SVD

- **CMSIS-SVD** files describe each peripheral: base address,
  registers with offsets, sizes, reset values, and fields with bit
  offsets, widths, access modes, `modifiedWriteValues` (such as
  `oneToClear`), and `readAction` (such as `clear`).
- **Device headers** are generated from SVD: a `struct` per peripheral
  with fields marked `__IM` (read), `__OM` (write), or `__IOM` (both),
  all `volatile`; a macro that casts the base address to a pointer
  (`#define TIM2 ((TIM_TypeDef *) TIM2_BASE)`); and `_Pos` and `_Msk`
  macros per field.
- **`volatile`** forces each access, but the C standard leaves "what is
  an access" to the compiler, so width is not guaranteed. Bitfields on
  volatile registers are worse: GCC needs `-fstrict-volatile-bitfields`
  (the ARM ABI's rule) to use the declared width.
- **CMSIS-Core** gives barrier intrinsics (`__DSB`, `__DMB`, `__ISB`),
  cache functions (`SCB_CleanDCache_by_Addr`,
  `SCB_InvalidateDCache_by_Addr`), and interrupt masking.
- **Atomics:** C11 `_Atomic`, or masking interrupts by hand.
- **DMA:** a pointer and a length written into DMA registers.
  Ownership is a comment.
- **Calibration:** `const volatile` objects placed in a section by a
  `#pragma` or `__attribute__((section(…)))`, and a linker script that
  puts the section in flash. A tool then builds the A2L file from the
  map or debug information.

**Lane takes:** SVD as the source of truth, imported by a tool.
**Lane rejects:** everything that depends on the compiler's reading of
`volatile`.

### 2.4 AUTOSAR

- **MCAL** (the microcontroller abstraction layer) is a set of
  standard drivers supplied by the chip vendor: ADC, DIO, PWM, SPI, CAN,
  GPT, and others. Application code never sees a register. It calls
  APIs such as `Adc_SetupResultBuffer` (which hands the driver a buffer)
  and `Adc_StartGroupConversion`. Each driver is configured by generated
  tables.
- **Exclusive areas** (`SchM_Enter_…` and `SchM_Exit_…`) protect
  read-modify-write sequences inside the basic software.
- **Memory mapping** (`MemMap.h`) places variables in named sections,
  with section kinds for calibration data.
- **Calibration** through the RTE: a software component reads a
  calibration parameter with an `Rte_Prm` or `Rte_CData` call. The RTE
  supports several methods to let a tool change it: in place, through
  one pointer, through two pointers (switching pages), or from
  initialized RAM.

**Lane takes:** application code that sees typed data and never a
register's address; calibration read through a call that the runtime
controls. **Lane rejects:** vendor C drivers in the build (R15); Lane's
runtime has its own small drivers.

### 2.5 Zig

- A register is a pointer made from an integer:
  `const ctrl: *volatile u32 = @ptrFromInt(0x4000_0000);`.
- A `packed struct(u32)` gives the layout; a volatile pointer to it
  loads and stores the whole backing integer.
- `@atomicLoad`, `@atomicStore`, `@atomicRmw`, and `@fence` give
  atomics and barriers.
- `linksection(".dma")` and `align(32)` place buffers.
- microzig's `regz` generates register code from SVD.

**Lane takes:** the whole-word access of a packed struct. **Lane
rejects:** integer-to-pointer casts.

### 2.6 Calibration standards: A2L, XCP, and CCP

- **A2L** (ASAM MCD-2 MC, first called ASAP2) is a text file that
  describes an ECU's memory to a tool: each tuning value
  (`CHARACTERISTIC`: a `VALUE`, `CURVE`, `MAP`, or `VAL_BLK`), each
  value to observe (`MEASUREMENT`), its address, its storage type
  (`RECORD_LAYOUT`), its conversion from raw to physical
  (`COMPU_METHOD`), its unit, and its lower and upper limits. Curves and
  maps have axes (`AXIS_DESCR`, `AXIS_PTS`). An `EPK` string identifies
  the software build, so a tool doesn't load a data set into the wrong
  build.
- **XCP** (ASAM MCD-1 XCP) is the protocol a tool uses to read and
  write ECU memory while it runs, over CAN, Ethernet, FlexRay, or a
  serial link. It reads values on a schedule (DAQ lists), writes them
  (`DOWNLOAD`), and switches between a working page in RAM and a
  reference page in flash (`SET_CAL_PAGE`).
- **CCP** (the CAN Calibration Protocol) is XCP's older predecessor, for
  CAN only. Many existing tools still speak it.
- **Workflow.** A development ECU allows tool writes. The final data
  set is saved by the tool and flashed into production ECUs, where tool
  writes are disabled.

### 2.7 DO-178C: parameter data

DO-178C (2011) introduced the parameter data item. The standard's text
is licensed, so this is a paraphrase in our own words, not a quotation.

The idea: some data that the executable code uses, such as limits,
tables, or configuration, may be kept as a separate item, changed, and
loaded on its own. For that to be safe:
1. the data item has its own definition: its structure, the attributes
   of each element, and the values each element may take;
2. the executable code is verified to behave correctly for every value
   the definition allows, not only for the values that ship;
3. each data item is verified against its definition;
4. then, when only the data changes, the data is verified again, and
   the code is not.

Section 2.5.1 of DO-178C introduces parameter data items; other
sections set their verification. ISO 26262-6 has an annex on
configuration and calibration data with the same intent.

Automotive calibration and aerospace parameter data are the same thing
seen from two industries. Point 2 is what proofs over the whole declared
range give (section 7.4).

### 2.8 Summary

| Source | Lane takes | Lane rejects |
|---|---|---|
| Ada, SPARK | full-width, ordered, never-removed access as fixed rules; each read a new value | addresses in source, address arithmetic |
| Rust embedded | separate read and write types; one owner per register; DMA buffers that move and come back | `unsafe` pointers, closures for `modify` |
| C, CMSIS, SVD | SVD as the source of truth, imported by a tool | relying on the compiler's `volatile` |
| AUTOSAR | typed data in application code; calibration read through the runtime; page switching | vendor C drivers in the build |
| Zig | whole-word access to a packed layout | integer-to-pointer casts |
| A2L, XCP | generated A2L with limits and an identifier; tool writes over XCP | hand-written descriptions |
| DO-178C | code verified for every allowed value; data verified on its own | (nothing) |

---

## 3. The running example

The brake unit of the concurrency proposal, with three pieces of
hardware added:
- a **timer** whose interrupt counts ticks. Its control register is
  example (c) of the bit-packing proposal;
- an **ADC** that samples the pedal sensor 16 times, and a **DMA**
  stream that copies each block of 16 samples into memory;
- a set of **calibration** values for the brake control law: the
  largest step of the force per release, and a curve from pedal travel
  to force.

The timer's control register, from its datasheet:

| Bits | Field | Access | Meaning |
|---|---|---|---|
| 0 | ENABLE | read-write | the timer runs |
| 2:1 | MODE | read-write | 0 one-shot, 1 periodic, 2 capture, 3 reserved |
| 7:3 | - | reserved | write 0, ignore when read |
| 15:8 | PRESCALE | read-write | divide the clock by PRESCALE + 1 |
| 30:16 | - | reserved | write 0, ignore when read |
| 31 | PENDING | read; write 1 to clear | an interrupt is pending |

---

## 4. Memory-mapped registers

### 4.1 Where registers are declared

Three things describe a register:
- **its layout** (which bits mean what): a record and an encoding, in a
  recipe, exactly as the bit-packing proposal decided;
- **its place** (address, reset value, which records it reads and
  writes): part of the device, not of the program;
- **its owner** (which step uses it): part of the system, wired in the
  bakery, as tasks and connections are.

Options for the place:
- **(a) A target file** in the bakery's `key: value` form, one per
  device, named by the bakery's `target` block. It holds the memory
  regions, the registers, and the DMA streams. It is generated from
  the vendor's SVD file by an explicit step (`lane import svd`), then
  checked in and reviewed, as R34 asks of generated sources.
- **(b) The bakery itself.** Every register in the project's bakery.
- **(c) Address clauses in recipes or `.lane` code**, as Ada does:
  `record Timer_Control at 0x4000_0000 { … }`.

**Recommended: (a).** A device has hundreds of registers. They belong
to the chip, not to the project, and one target file serves every
project on that chip. R34 already lists target files (memory map,
partitions, timing model). (c) puts addresses in source, which is what
LN-071 asks Lane to avoid, and needs a new keyword.

The layout, in a recipe:
```
// timer.recipe

choice Timer_Mode {
    ONE_SHOT__TIMER_MODE,
    PERIODIC__TIMER_MODE,
    CAPTURE__TIMER_MODE,
}

/// The timer's control register, as read.
record Timer_Control {
    enabled__flag;
    mode__timer_mode_n;
    divider__count_i range 1 .. 256;
    pending__flag;
}

/// The timer's control register, as written.
record Timer_Setting {
    enabled__flag;
    mode__timer_mode_n;
    divider__count_i range 1 .. 256;
    clear_pending__flag;
}

encoding timer_control of Timer_Control {
    bits32,
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    enabled__flag := bits[first],
    mode__timer_mode_n := bits[first + 1 .. first + 2],
    reserved := bits[first + 3 .. first + 7],
    divider__count_i := bits[first + 8 .. first + 15] offset 1,
    reserved := bits[first + 16 .. last - 1],
    pending__flag := bits[last],
}

encoding timer_control of Timer_Setting {
    bits32,
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    enabled__flag := bits[first],
    mode__timer_mode_n := bits[first + 1 .. first + 2],
    reserved := bits[first + 3 .. first + 7],
    divider__count_i := bits[first + 8 .. first + 15] offset 1,
    reserved := bits[first + 16 .. last - 1],
    clear_pending__flag := bits[last],
}

encoding timer_control of Timer_Mode {
    ONE_SHOT__TIMER_MODE := 0,
    PERIODIC__TIMER_MODE := 1,
    CAPTURE__TIMER_MODE := 2,
    null := 3,
}
```
Why two records is section 4.4. The boundary, `timer_control`, names
the kind of register, not one instance: a chip with four such timers
uses these encodings four times.

The place, in a target file:
```
// devices/brake_mcu.target: written by `lane import svd` from the
// vendor's SVD file, then checked in and reviewed (R34).

chip brake_mcu {
    core: "cortex-m7",
    cache_line__bytes: 32,
}

region flash {
    start: 0x0800_0000,
    size__kibibytes: 384,
    writable: false,
}

// The rest of flash holds calibration data sets (section 7).
region calibration_flash {
    start: 0x0806_0000,
    size__kibibytes: 640,
    writable: false,
}

// Tightly coupled RAM: fast, never cached, and out of DMA's reach.
region dtcm {
    start: 0x2000_0000,
    size__kibibytes: 128,
    cached: false,
    dma: false,
}

region sram1 {
    start: 0x2002_0000,
    size__kibibytes: 368,
    cached: true,
    dma: true,
}

register timer2_control {
    address: 0x4000_0000,
    encoding: timer_control,
    reads: Timer_Control,
    writes: Timer_Setting,
    reset: 0x0000_0000,
}
```
The register's width is the encoding's shape (`bits32`): one 32-bit
access, always. A register's shape must be `bits8`, `bits16`, `bits32`,
or `bits64`, and the core must access that width in one instruction
(section 5.2). The importer turns SVD's fields into records and
encodings, and SVD's access modes into the `reads` and `writes` records
(section 4.4). `reset` is checked against the read record (every raw
value decodes, LN-276) and starts the register's model in tests
(section 4.7).

The bakery names the target and wires each register to a step's
parameter by name, as it wires shared values and channels:
```
target brake_ecu {
    chip: "devices/brake_mcu.target",
}

register control__timer_control_register {
    at: timer2_control,
}

shared ticks__count_i_shared {
    initial: 0,
}

interrupt timer_tick {
    step: ticked__count_i,
    initial: 0,
    vector: TIM2,
    separation: 1__milliseconds_i,
    deadline: 1__milliseconds_i,
    budget: 2__microseconds_i,
}
```

### 4.2 Reaching a register from code

Lane has no globals (R53), so a procedure can't name a register out of
nowhere. Options:
- **(a) A connection parameter**, named with the ending `_register`, as
  shared values end in `_shared` and channels in `_channel`. The type
  part of the name is the register's read record
  (`control__timer_control_register` reads a `Timer_Control`), or its
  write record if it can't be read. Two built-in procedures use it:
  `read_register(r)` and `write_register(r, value)`.
- **(b) A peripheral as one parameter**: all of a timer's registers in
  one connection, `timer__timer_peripheral`, with the register named at
  each use.
- **(c) Registers by name from any procedure**, as C's `TIM2->CR1`,
  with ownership worked out by the compiler from the call graph.

**Recommended: (a) now, (b) later** for peripherals with many
registers. (a) puts every register a step touches in its signature, so
data coupling is the parameter list, as for every other connection. A
step rarely touches more than three or four registers. (c) is a global
in all but name.

The rules for a register parameter are those of every connection:
- it can be passed on to a procedure the step calls;
- it can't be stored, returned, compared, or put in a channel;
- a function can't take one, since `read_register` and `write_register`
  act on the world and are procedure-only (LN-015).

Generated code passes the register's address with the call, as it
passes an array's length with an array parameter (R75). Application
code never sees it.

A complete interrupt step:
```
// timer.lane
constant TICKS__COUNT_I := 65_536;
constant LAST_TICK__COUNT_I := TICKS__COUNT_I - 1;

// On each timer interrupt: counts the tick, wrapping, publishes the
// count, and clears the pending flag. The other fields are written
// back as they were read.
procedure ticked__count_i(old__count_i range 0 .. LAST_TICK__COUNT_I,
        control__timer_control_register,
        ticks__count_i_shared) range 0 .. LAST_TICK__COUNT_I {
    constant NOW__TIMER_CONTROL := read_register(control__timer_control_register);
    constant NEW__COUNT_I := (old__count_i + 1__count_i) mod TICKS__COUNT_I;
    // A spurious interrupt: nothing is pending, so nothing is counted.
    return old__count_i if not NOW__TIMER_CONTROL.pending__flag;
    write_register(control__timer_control_register, Timer_Setting {
        enabled__flag := NOW__TIMER_CONTROL.enabled__flag,
        mode__timer_mode_n := NOW__TIMER_CONTROL.mode__timer_mode_n,
        divider__count_i := NOW__TIMER_CONTROL.divider__count_i,
        clear_pending__flag := true,
    });
    publish(ticks__count_i_shared, NEW__COUNT_I);
    return NEW__COUNT_I;
}
```
And a procedure that a start-up step would call (how start-up is
declared is left for later, section 12):
```
// Starts the timer in periodic mode with the given divider, and clears
// any interrupt left pending from before.
procedure start_timer(control__timer_control_register,
        divider__count_i range 1 .. 256) {
    write_register(control__timer_control_register, Timer_Setting {
        enabled__flag := true,
        mode__timer_mode_n := PERIODIC__TIMER_MODE,
        divider__count_i := divider__count_i,
        clear_pending__flag := true,
    });
}
```
Proposed here: the ending `_register`, and the built-ins
`read_register` and `write_register`. Everything else is decided or
proposed elsewhere.

### 4.3 Access: width, volatile, and order

These are fixed rules, not options. Every register access follows them,
and nothing in the source can turn them off.
- **One access of the exact width.** `read_register` is one load of the
  encoding's width at the register's address, then `decoded`.
  `write_register` is `encoded`, then one store of that width. Never
  split into bytes, never merged with a neighbour, never widened.
- **Every access happens, once.** A read whose value is unused still
  happens; the source says so with `null := read_register(x);` (the
  discard statement). Nothing is removed, repeated, or cached in a
  machine register between two reads.
- **In source order.** Register accesses happen in the order of the
  source, relative to each other, to DMA hand-overs, and to
  `publish` and `send`. Lane has no optimizer (13.1), so this is how its
  templates already work. R110 keeps it so: no proof can remove one.
- **Byte order.** The access is one word, so the encoding's byte order
  says how the device numbers the word. Where it differs from the
  core's (a big-endian peripheral on a little-endian bus), the code
  swaps bytes after the load and before the store, and the listing says
  so.
- **Listed.** `lane build --listing` shows each access with its width
  and register:
  ```
  timer.lane:11  read_register(control__timer_control_register)
                 ldr   r3, [r0]          ; one 32-bit load, timer2_control
  ```

These rules are SPARK's `Volatile`, `Atomic`, and `Full_Access_Only`
together, applied to every register, with no aspect to forget.

### 4.4 Fields with effects, and read-modify-write

The hard case is a field whose meaning differs between reading and
writing. In the timer, bit 31 read means "an interrupt is pending";
written as 1 it means "clear it". If the program reads the register,
changes the divider, and writes it all back, a pending interrupt is
cleared by accident. This is a classic driver bug.

Options:
- **(a) A read record and a write record.** The target file names the
  record a read gives (`reads:`) and the record a write takes
  (`writes:`). They are the same record when every field reads and
  writes alike, as for most configuration registers. Otherwise they
  differ, as `Timer_Control` and `Timer_Setting` do. Access modes
  follow from which records a field is in:
  - read-write: in both;
  - read-only: only in the read record (`reserved` in the write
    encoding, written as 0, which the device ignores);
  - write-only: only in the write record (`reserved` in the read
    encoding);
  - write 1 to clear: a different field in each
    (`pending__flag` and `clear_pending__flag`);
  - a bit that must be written back as read (SVD's "preserve"): a field
    in both, which the program copies.

  Nothing is masked or added behind the program's back. Every write
  builds a whole write record, naming every field (R87), so the
  program decides each bit, and a reviewer sees it.
- **(b) One record, with access marks.** Each encoding line carries a
  built-in choice member, such as `pending__flag := bits[last]
  WRITE_ONE_TO_CLEAR__FIELD_ACCESS,`. The compiler writes 0 into such
  fields whenever the written value came from a read, as recent
  svd2rust does in `modify`.
- **(c) Raw bit patterns.** A register reads and writes a `bits32`, and
  the program decodes and encodes it with `decoded` and `encoded`.

**Recommended: (a).** It needs no new word and no hidden rule. The
types make the hazard visible: in `ticked__count_i` above, the program
had to write `clear_pending__flag := true` on purpose. (b) writes a
value different from the one the program gave. (c) loses the typing of
fields.

**Fields that change on a read** (clear on read, a FIFO pop) need one
more mark: a debugger or calibration tool must never read them, since
its read would destroy data. The target file says so with
`read_clears: true` on the register, and the A2L generator and debugger
skip it. In code, nothing changes: every `read_register` is an access
anyway.

### 4.5 Who may use a register

A read-modify-write is safe only if nothing else writes the register
between the read and the write. Options:
- **(a) One step per register.** The bakery wires each register to
  exactly one step's parameter, and the compiler refuses a second
  (the concurrency proposal's rule for register blocks). Other steps
  that need a change send the owner a message on a channel. The one
  exception: a write-only register that the target marks
  `set_and_clear: true` (such as a GPIO bit set and reset register,
  where writing 1 to a bit changes only that bit and 0 changes nothing)
  may be wired to several steps, since no write depends on a read.
- **(b) Any number of steps**, each `write_register` after a
  `read_register` of the same register run under a ceiling lock.
- **(c) One step per register, with no exception.**

**Recommended: (a).** It matches "one writer per shared value", needs no
lock, and so adds no blocking. The exception covers the common case of
many steps driving pins of one port. (b) would need the compiler to
find each read-modify-write pair and hold a lock across the code in
between.

Registers the runtime itself uses (the interrupt controller, the system
timer, the DMA controller, the cache, the memory protection unit) are
marked `owner: runtime` in the target file, and the wiring check refuses
them to steps.

### 4.6 Barriers

Options:
- **(a) Fixed points chosen by the compiler.** The target file states
  the core's memory model. At fixed points the code waits for
  outstanding writes (a `DSB` on Arm): at the end of an interrupt step
  that wrote a register, before a DMA hand-over, and at the end of a
  start-up step. User code has no barrier built-in. The listing shows
  each barrier and why.
- **(b) A built-in, `wait_for_writes()`,** that the programmer writes
  where a barrier is needed, as CMSIS's `__DSB()`.
- **(c) A barrier after every register write.**

**Recommended: (a).** The cases that need a barrier are few and known:
the interrupt that returns before its flag clears, and the device that
starts before its buffer is written. (b) leaves the classic bug to each
programmer. (c) is correct but slow on cores where a barrier costs
tens of cycles. A device that needs a barrier elsewhere (an unlock
sequence) is handled by the runtime's own drivers (section 12).

### 4.7 Proofs and tests

- **Proofs.** A read is a procedure call that gives a new value each
  time, as SPARK treats an `Async_Writers` object. Two reads of one
  register are never assumed equal. The value has the read record's
  declared ranges. Since every raw pattern decodes (the cover check,
  LN-276), a read can't give a value outside them: the encoding is the
  validation at entry that R100 asks for, and it is complete when
  compiling.
- **Writes** can't fail: the fit check proves every value of the write
  record has a raw pattern.
- **Tests on a host.** A test bakery wires a register to a register
  model: a package whose `.liner` matches a device double (R43) and
  whose procedures say what a read gives and what a write does. The VM
  runs steps against it. The model starts at the target's `reset`
  value.

---

## 5. Atomic access and frozen widths

### 5.1 Lane has no shared variables

In C, Ada, Rust, and Zig, atomics exist because tasks share variables.
In Lane, tasks share nothing but connections, and each connection kind
has a fixed way to move data that never tears:

| Path | Why it never tears |
|---|---|
| Shared value | The writer fills a buffer no reader is using; the runtime switches one index, a single aligned word, at the deadline (concurrency 3.5) |
| Channel | Each slot belongs to the sender or the receiver, never both; the head and tail are single words, one writer each, or a ceiling lock when several send |
| Register | One access of the register's width; widths the core can't access in one instruction are refused (5.2) |
| DMA buffer | A slot belongs to the device or to one job, never both (section 6) |
| Calibration value | Applied whole by the runtime, never while a job holds it (section 7.2) |

So user code never needs an atomic type, a lock, or interrupt masking.
Options:
- **(a) No user atomics.** Atomicity is a property of each connection
  kind. The runtime uses the target's single-copy atomic widths for its
  indices and nothing else.
- **(b) Also built-in atomic counters** (a `_atomic` connection with
  fetch-and-add), for statistics updated by several steps.
- **(c) An `atomic` mark on shared values,** as Ada's aspect.

**Recommended: (a).** Several steps that count into one total send to
its owner on a channel, which is the concurrency proposal's rule for
several writers. (b) can come later if a measured case needs it.

### 5.2 Widths the core can't access at once

The target file gives the widths the core reads and writes in one
instruction (Cortex-M: 8, 16, and 32 bits, aligned). A register whose
encoding is wider is refused. A 64-bit hardware counter on a 32-bit core
is two 32-bit registers, and the program reads the high word, the low
word, and the high word again, and reads again if the high word
changed. The two reads are visible in the source, which is the point:
the device's datasheet asks for exactly that sequence.

### 5.3 Frozen widths (LN-026)

Widths follow from ranges (R86). That is right for data inside the
program, and wrong for data whose layout someone outside depends on: a
calibration tool, a saved data set, a device, another core with its own
build. Changing `range 0 .. 200` to `range 0 .. 300` turns an 8-bit value
into a 16-bit one, moves everything after it, and silently breaks every
saved data set.

Registers and bus frames already have an explicit layout (their
encoding). The rest needs one. Options:
- **(a) A layout file.** `lane layout --freeze` writes `lane.layout`, a
  generated file in the bakery's form, checked in and reviewed. It holds
  the address, offset, width, signedness, byte order, and range of
  every value that crosses a boundary without an encoding: calibration
  values, items of channels to and from devices, shared values between
  cores, and (later) data kept in non-volatile memory. A build whose
  layout would differ stops, names each change, and says to run
  `lane layout --freeze` again on purpose. The file's hash is the
  **layout identifier**, stored in every data set and in the A2L as its
  `EPK`.
- **(b) An encoding for every such value.** Calibration records and DMA
  items each get an encoding with `bits[…]` lines.
- **(c) A width on the declaration,** `range 0 .. 200 width 16`, which
  adds a keyword and breaks R22's "declare only a range".

**Recommended: (a).** The layout is still chosen by the fixed rule, but
a change to it is a reviewed event, not a side effect of a range edit.
(b) asks for hand-written bit positions in a curve of 64 entries. In
(a), a range that narrows without changing the width still changes the
file (the range is in it), because a saved data set may hold a value
the new range refuses.

```
// lane.layout: written by `lane layout --freeze`. A configuration
// item: a build whose layout differs stops until this is written again.

layout tuning__brake_tuning_shared {
    region: calibration_flash,
    address: 0x0806_0000,
    size__bytes: 26,
    identifier: "9c41e07b",
}

field tuning__brake_tuning_shared.step__newtons_i {
    offset__bytes: 0,
    width__bits: 16,
    signed: false,
    range: "50 .. 500",
}

field tuning__brake_tuning_shared.forces__newtons_i {
    offset__bytes: 2,
    width__bits: 16,
    signed: false,
    count: 8,
    range: "0 .. 8000",
}

field tuning__brake_tuning_shared.travels__millimetres_i {
    offset__bytes: 18,
    width__bits: 8,
    signed: false,
    count: 8,
    range: "0 .. 120",
}
```

---

## 6. DMA buffers

### 6.1 A DMA transfer is a channel with a device at one end

R62 decided static buffers with ownership. This proposal gives the
ownership a concrete form, with no new keyword: **a DMA stream is a
channel whose sender or receiver is a device**, declared in the target
file. Each channel slot is a DMA buffer.

- **Device to memory** (ADC, UART receive, SPI receive). The device
  fills a slot. When the slot is full, the DMA interrupt (inside the
  runtime) puts it in the channel, which releases the receiving step.
  The step gets the item as its parameter, **read in place**: no copy.
  The slot belongs to that job until the job ends; then the runtime
  gives it back to the device.
- **Memory to device** (UART transmit, SPI transmit). A step calls
  `send` as for any channel. `send` copies the item into a free slot,
  cleans its cache lines, and hands the slot to the device. When the
  device is done, the runtime frees the slot. A full channel gives
  `FULL__SEND_RESULT`, which the sender handles.

Ownership is never in doubt, and the compiler needs no flow analysis
for it:
- a received slot exists in the program only as the step's parameter,
  which lives for one job. After the job, no name refers to it;
- a sent slot is a copy; the program keeps its own value;
- the device is armed only with slots no job holds.

Parameters are read-only values (R37). Reading the slot in place is
correct because the runtime guarantees the device does not write it
during the job, so the value can't change: value semantics hold.

### 6.2 Placement, alignment, and caches

The target file gives each stream its region, and the bakery may name
another region that is also reachable by DMA. The compiler places each
channel's slots statically:
- **reachable.** The region must be marked `dma: true`. Tightly coupled
  memory on parts where DMA can't reach it is refused, with a message
  naming the regions that work;
- **aligned.** Each slot starts at the largest of: the element's
  alignment, the device's required alignment, and the cache line size
  if the region is cached;
- **alone in its lines.** In a cached region, each slot's size is
  rounded up to whole cache lines, so cleaning or invalidating it never
  touches another value;
- **cache maintenance by the runtime.** Before the device writes a slot,
  the runtime invalidates its lines (so no dirty line is later written
  over the device's data). Before a job reads a filled slot, it
  invalidates them again. After `send` copies into a slot, it cleans
  them. Then it waits for the writes (a barrier, 4.6) and starts the
  device. A region marked `cached: false` needs none of this;
- **listed.** The layout report shows each slot's address, padding, and
  the maintenance done; the listing shows the instructions.

### 6.3 What a slot holds

The device writes raw words, so a slot's item must have a frozen layout
that matches the device:
- an item is a record with one array field (the samples or bytes);
- the element's width (from its range, frozen in `lane.layout`) must
  equal the stream's transfer width, checked when compiling;
- the element's range must cover every raw value the device can write
  (as an encoding's cover check does), so the job reads values it can
  trust without a check. If the device's words need decoding, the
  element is a `bits16` or `bits32`, and the step decodes it.

### 6.4 The example

The recipe:
```
// pedal_adc.recipe
unit adc_counts;

/// One block of 16 samples, written by the ADC's DMA stream. The ADC
/// gives 12 bits, but the stream copies 16-bit words, so each element
/// takes any 16-bit value and is checked where it is read.
record Adc_Block {
    raw__adc_counts_i[16] range 0 .. 65_535;
}

record Adc_Reading {
    mean__adc_counts_i range 0 .. 4095;
    valid__flag;
}
```
The step, released by each filled block:
```
// pedal_adc.lane
constant FULL_SCALE__ADC_COUNTS_I := 4095;
constant SAMPLES__COUNT_I := 16;

// Publishes the mean of one block of samples. The reading is invalid
// when any sample is beyond the ADC's full scale.
procedure average_block(block__adc_block, pedal__adc_reading_shared) {
    variable sum__adc_counts_i range 0 .. 65_520 := 0;
    variable valid__flag := true;
    start loop_samples for sample__adc_counts_i in block__adc_block.raw__adc_counts_i {
        valid__flag := valid__flag and (sample__adc_counts_i <= FULL_SCALE__ADC_COUNTS_I);
        sum__adc_counts_i := sum__adc_counts_i
                + minimum(sample__adc_counts_i, FULL_SCALE__ADC_COUNTS_I);
        restart loop_samples;
    } end loop_samples
    publish(pedal__adc_reading_shared, Adc_Reading {
        mean__adc_counts_i := (sum__adc_counts_i / SAMPLES__COUNT_I).round_toward_zero(),
        valid__flag := valid__flag,
    });
}
```
Nothing in it is about DMA. It is an ordinary event step whose item
happens to come from a device. It can be tested by calling it with an
`Adc_Block`.

The target file adds the data register (its record and encoding are
not shown) and the stream, whose `width__bits` is the size of each
transfer:
```
register adc1_data {
    address: 0x4001_204C,
    encoding: adc_data,
    reads: Adc_Data,
    read_clears: true,
    owner: runtime,
}

dma_stream adc1_stream {
    controller: dma2,
    stream: 0,
    request: 0,
    data_register: adc1_data,
    direction: device_to_memory,
    width__bits: 16,
}
```
The bakery wires it:
```
channel samples__adc_block_channel {
    capacity: 2,
    sender: adc1_stream,
    region: sram1,
}

shared pedal__adc_reading_shared {
    initial: NO_READING__ADC_READING,
}

task pedal_samples {
    step: average_block,
    on: samples__adc_block_channel,
    separation: 500__microseconds_i,
    deadline: 500__microseconds_i,
    budget: 20__microseconds_i,
}
```
With `capacity: 2`, the device fills one slot while the job reads the
other: double buffering is the case of two slots, not a separate
feature. The deadline is at most the time the device takes to fill a
slot (16 samples at 32 kHz, 500 µs). `lane timing` checks that every
job finishes before the device needs its slot again: R62's checked
deadline for the streaming form.

Sending is ordinary too. A status frame sent through a UART's DMA
stream:
```
variable sent__send_result := send(status__uart_frame_channel, frame__uart_frame);
```
with `receiver: uart2_tx_stream` on the channel in the bakery.

### 6.5 When the device can't wait

Some DMA controllers run in a circular mode that keeps writing whatever
happens. The runtime can't stop them in time to protect a slot a late
job still holds. Each stream says which mode it uses:
- `mode: rearmed` (the default): the runtime arms each slot in the
  completion interrupt, and never one a job holds. A late job makes the
  device stop and count an overrun, which goes to the health step. No
  slot is ever overwritten under a job;
- `mode: circular`: the device never stops, so no sample is lost
  between blocks. A job's slot is protected only by its deadline, which
  `lane timing` must prove and the runtime's budget enforces. If a job
  overruns anyway, the runtime detects the overwrite (the slot's
  completion flag set twice) and reports it; it can't prevent it.

### 6.6 Options

- **(a) DMA streams are channels with a device at one end**, as above.
  Ownership comes from job scope and the runtime. No new word, and no
  DMA built-in in application code.
- **(b) A buffer connection with explicit hand-over**, R62's first
  sketch: a `_dma` parameter, `start_transfer(buffer)` and a completion
  that hands it back, with the compiler refusing reads in between by
  flow analysis.
- **(c) A raw address built-in**, `address_of(buffer)`, written into the
  DMA controller's registers by the program, ownership by hand.

**Recommended: (a).** It reuses channels, so ownership, release by
arrival, separation, deadlines, and the full outcome are already
designed and analyzed. (b) has to track ownership across jobs, which a
step's flow analysis can't see (the hand-back happens in another step).
(c) is C. (a) changes R62's wording from "a storage class" to "channel
slots", and keeps all of its intent.

### 6.7 Addresses without pointers (LN-071)

With (a), application code never needs an address. The runtime's own
DMA driver does: it writes each slot's address into the DMA
controller. Options:
- **(a) Generated tables.** Lane places every slot itself (it has no
  separate linker, R15), so every address is known when compiling. The
  build generates a package of `bits32` constants (one per slot, per
  stream register) for the runtime's drivers. Only the runtime's
  packages may import it; the bakery marks them. Every address is in
  the layout report.
- **(b) A restricted built-in,** `address_of(x)`, that gives a slot's
  address as a `bits32`, allowed only in packages the bakery marks as
  target support, and listed in the report.
- **(c) `address_of` anywhere,** listed in the report.

**Recommended: (a).** There is then no language feature that turns a
name into an address at all. An address is a constant written by the
build from the target file, which a reviewer checks against the
layout report. (b) is the "one restricted, reported built-in" of
LN-071's first proposal; it is not needed if the build writes the
tables.

---

## 7. Calibration

### 7.1 A calibration is a shared value the tool writes

The concurrency proposal already has the right shape: a **shared value**
has one writer, any number of readers, a declared type with ranges, and
is read with `latest()` as it was at the job's release. A calibration
value is a shared value whose writer is the calibration tool instead of
a step.

The values, in a recipe:
```
// brake_tuning.recipe
unit newtons;
unit millimetres;

/// The brake control law's tuning values.
record Brake_Tuning {
    /// The most the force moves in one release.
    step__newtons_i range 50 .. 500;
    /// The pedal travel at each point of the force curve.
    travels__millimetres_i[8] range 0 .. 120;
    /// The force at each point of the curve.
    forces__newtons_i[8] range 0 .. 8000;
}
```
The default data set, in a package:
```
// brake_defaults.lane
constant BRAKE_DEFAULTS__BRAKE_TUNING := Brake_Tuning {
    step__newtons_i := 250,
    travels__millimetres_i := {
        0,
        10,
        20,
        35,
        50,
        70,
        95,
        120,
    },
    forces__newtons_i := {
        0,
        200,
        600,
        1200,
        2000,
        3200,
        5000,
        8000,
    },
};

constant AXIS_STEPS__COUNT_I := 7;

// The axis must rise, or the curve has two forces for one travel.
function usable__flag(tuning__brake_tuning) {
    variable rising__flag := true;
    start loop_axis if loop_axis.restarts() < AXIS_STEPS__COUNT_I {
        -- decreases AXIS_STEPS__COUNT_I - loop_axis.restarts();
        constant HERE__MILLIMETRES_I :=
                tuning__brake_tuning.travels__millimetres_i[first + loop_axis.restarts()];
        constant NEXT__MILLIMETRES_I := tuning__brake_tuning.travels__millimetres_i[
                first + loop_axis.restarts() + 1__count_i];
        rising__flag := rising__flag and (HERE__MILLIMETRES_I < NEXT__MILLIMETRES_I);
        restart loop_axis;
    } end loop_axis
    return rising__flag;
}
```
The bakery declares the calibration:
```
calibration tuning__brake_tuning_shared {
    initial: BRAKE_DEFAULTS__BRAKE_TUNING,
    check: usable__flag,
    region: calibration_flash,
    working_region: sram1,
}

axis tuning__brake_tuning_shared.forces__newtons_i {
    points: travels__millimetres_i,
}

calibration_tool xcp {
    transport: chassis_can,
    writes: true,
}
```
The step reads it like any shared value and passes the record on to
pure functions. It is a shorter form of the concurrency proposal's
brake control step (3.2), whose records `Pedal_Reading`, `Brake_State`,
and `Brake_Demand` it uses:
```
// control.lane
use local brake.law { force_for__newtons_i, limited__newtons_i };

// Turns the pedal reading into a force, moving by at most the tuned
// step, and publishes it. An invalid reading keeps the last force.
procedure controlled__brake_state(old__brake_state,
        pedal__pedal_reading_shared,
        tuning__brake_tuning_shared,
        demand__brake_demand_shared) {
    constant PEDAL__PEDAL_READING := latest(pedal__pedal_reading_shared);
    constant TUNING__BRAKE_TUNING := latest(tuning__brake_tuning_shared);
    variable new__brake_state := old__brake_state;
    return old__brake_state if not PEDAL__PEDAL_READING.valid__flag;
    new__brake_state.force__newtons_i := limited__newtons_i(
            force_for__newtons_i(PEDAL__PEDAL_READING.travel__millimetres_i,
                    TUNING__BRAKE_TUNING),
            old__brake_state.force__newtons_i,
            TUNING__BRAKE_TUNING.step__newtons_i);
    publish(demand__brake_demand_shared, Brake_Demand {
        force__newtons_i := new__brake_state.force__newtons_i,
    });
    return new__brake_state;
}
```
```
// law.lane
constant MAX_FORCE__NEWTONS_I := 8000;

// The force moves toward the goal by at most the tuned step.
function limited__newtons_i(goal__newtons_i range 0 .. MAX_FORCE__NEWTONS_I,
        was__newtons_i range 0 .. MAX_FORCE__NEWTONS_I,
        step__newtons_i range 50 .. 500) range 0 .. MAX_FORCE__NEWTONS_I
-- ensures (limited__newtons_i - was__newtons_i) <= step__newtons_i;
-- ensures (was__newtons_i - limited__newtons_i) <= step__newtons_i;
{
    return minimum(goal__newtons_i, was__newtons_i + step__newtons_i)
            if goal__newtons_i > was__newtons_i;
    return maximum(goal__newtons_i, was__newtons_i - step__newtons_i);
}

// The force for a pedal travel: the curve's value at the last axis
// point at or below the travel.
function force_for__newtons_i(travel__millimetres_i range 0 .. 120,
        tuned__brake_tuning) range 0 .. MAX_FORCE__NEWTONS_I {
    variable force__newtons_i range 0 .. MAX_FORCE__NEWTONS_I :=
            tuned__brake_tuning.forces__newtons_i[first];
    start loop_axis for at__millimetres_i in tuned__brake_tuning.travels__millimetres_i {
        leave loop_axis if at__millimetres_i > travel__millimetres_i;
        force__newtons_i :=
                tuned__brake_tuning.forces__newtons_i[first + loop_axis.restarts()];
        restart loop_axis;
    } end loop_axis
    return force__newtons_i;
}
```
Proposed here: the bakery blocks `calibration`, `axis`, and
`calibration_tool`. In `.lane` code, nothing: the step uses `latest`,
and the law is ordinary pure functions.

Options for how code reads a calibration:
- **(a) A shared value whose writer is the tool**, as above. Its name
  ends in `_shared`; the bakery's `calibration` block says the tool
  writes it.
- **(b) A connection kind of its own,** ending `_calibration`, read with
  `latest`, so a reader of the code sees which values are tuned.
- **(c) A `calibration` storage class,** declared in a package and
  readable anywhere like a constant, as C (`const volatile` in a
  section) and AUTOSAR (`Rte_CData`) do.

**Recommended: (a).** No new word in source. Everything a shared value
already guarantees is what calibration needs: one writer, a value that
doesn't change during a job, ranges checked at the write and assumed at
the read, and the data coupling in the step's signature. (b) adds a
reserved word for a difference that only matters to the bakery; the
coupling report and the A2L already list which shared values are
calibrations. (c) makes every function that reads a tuning value read
the outside world, which LN-015 forbids, and hides the coupling.

### 7.2 Memory, consistency, and tool writes

- **Where it lives.** Each calibration block is placed in a
  calibration region in flash (the reference page). When the bakery
  allows tool writes, it also has a working copy in RAM (the working
  page), and readers read that. With tool writes off, readers read
  flash directly. The code is the same in both cases; only the address
  table differs.
- **A tool write is staged, checked, and applied whole.** The runtime's
  XCP server starts a staging copy of the block from the live one, and
  collects the tool's writes into it until the tool's download sequence
  ends. Then it checks the staged value: every
  field in its declared range, and the block's `check` function true. A
  value that fails is refused with an XCP error reply, and the working
  page is unchanged. A value that passes is applied as a whole.
- **A job sees one version.** As for any shared value, a job reads the
  version current at its release. The runtime applies a staged value
  only to a page no running job holds, and switches the readers' page
  index at a release boundary. With two RAM pages (working and
  staging), a write waits at most until the longest reader's job ends.
  Tool writes are rare and slow, so the wait doesn't matter.
- **Measurement.** Shared values may also be listed for the tool to
  read (A2L `MEASUREMENT`, XCP DAQ). The XCP server reads published
  buffers, so a measured value is never torn either.
- **CCP.** XCP only at first. CCP uses the same A2L and the same
  checks, so a CCP server can be added if a customer's tools need it.

### 7.3 Proofs over the whole range

A calibration value is never a constant. The compiler never folds it,
never uses its default to remove a check, and never chooses code by its
value (R110). Every proof treats it as any value in its declared range:
- `limited__newtons_i` is proved for every `step__newtons_i` from 50 to
  500. Its `-- ensures` lines hold for all of them;
- a division by a calibration value is proved only if its range
  excludes 0. Had the recipe declared a divisor `range 0 .. 16`, the
  division would be refused (L1002, "may be by zero"), and the fix is
  to declare `range 1 .. 16`;
- a loop bounded by a calibration value is bounded by its range's upper
  end, for WCET and for `-- decreases`;
- a calibration value can't be an array size or a range bound, which
  must be known when compiling.

So **the declared range is the contract** between the code and the
tuning engineer. It is proved on one side, checked on every tool write
on the other, and written into the A2L as the value's limits, so the
tool shows the engineer exactly what the code was proved for.

The `check` function adds facts that ranges can't say (the axis
rises). The runtime checks it on every write and at start-up. Whether
proofs may also assume it, as one of LN-017's per-variable predicates,
is LN-571.

### 7.4 Loadable data, and the DO-178C angle

Section 2.7's four points, in Lane terms:
1. **The definition** of the data item is the recipe record with its
   ranges, the `check` function, and its frozen layout (5.3).
   `lane calibration describe` writes it out as a document for review.
2. **The code is verified for every allowed value**: proofs over the
   whole declared range (7.3), and no code that depends on a value
   (R110). The default data set is built as a separate file from
   `initial`; it is not compiled into the code.
3. **Each data set is verified against the definition** by
   `lane calibration check <data set>`: layout identifier, every value
   in range, and `check` true. This small tool can ship in the second,
   qualified executable (LN-151).
4. **Changing only the data** needs only step 3 again. The code, its
   proofs, and its timing are unchanged.

At start-up the runtime checks the data set in flash the same way:
its layout identifier matches the code's, its CRC is right, every value
is in range, and `check` holds. This is live validation at entry, not a
defensive check (R100): the data was loaded apart from the code. Options
for a data set that fails:
- **(a) Do not run the steps.** The system stays in its safe state and
  the health step reports why.
- **(b) Run with the default data set** and report.
- **(c) Check only in the tool,** not at start-up.

**Recommended: (a).** A wrong data set is a configuration fault, and
defaults tuned for another vehicle can be as unsafe as bad data. (c)
trusts the loading process with a safety property. The data set's hash
goes into the configuration index with the code's.

### 7.5 Generating the A2L

`lane calibration a2l` writes the A2L file from the recipes, the
bakery, and `lane.layout`. Lane places every value itself, so the A2L is
complete when the build ends: no separate step patches addresses from a
map file.

| Lane | A2L |
|---|---|
| a whole-number field | `CHARACTERISTIC … VALUE`, record layout from the frozen width and signedness |
| a one-dimensional array field with an `axis` block | `CURVE` with `AXIS_DESCR`, and `AXIS_PTS` for the axis field |
| a two-dimensional array field with two `axis` blocks | `MAP` |
| any other array field | `VAL_BLK` |
| a field's range | lower and upper limits |
| a field's unit | `COMPU_METHOD`: identical, or linear when the field's unit is a scaled unit (`sixteenth_kilometres_per_hour` shown in km/h) |
| a choice field | a verbal table (`TAB_VERB`) from the choice's members |
| a field's `///` comment | the long identifier |
| the layout identifier | `EPK` |
| a shared value listed for measurement | `MEASUREMENT` |

An example, abridged:
```
/begin CHARACTERISTIC tuning__brake_tuning_shared.step__newtons_i
    "The most the force moves in one release."
    VALUE 0x08060000 RL_UWORD 0 CM_NEWTONS 50 500
/end CHARACTERISTIC

/begin CHARACTERISTIC tuning__brake_tuning_shared.forces__newtons_i
    "The force at each point of the curve."
    CURVE 0x08060002 RL_CURVE_UWORD 0 CM_NEWTONS 0 8000
    /begin AXIS_DESCR COM_AXIS NO_INPUT_QUANTITY CM_MILLIMETRES 8 0 120
        AXIS_PTS_REF tuning__brake_tuning_shared.travels__millimetres_i
    /end AXIS_DESCR
/end CHARACTERISTIC

/begin AXIS_PTS tuning__brake_tuning_shared.travels__millimetres_i
    "The pedal travel at each point of the force curve."
    0x08060012 NO_INPUT_QUANTITY RL_AXIS_UBYTE 0 CM_MILLIMETRES 8 0 120
/end AXIS_PTS
```
The addresses and storage types are those frozen in `lane.layout`
(5.3).
The `axis` block in the bakery says which field is a curve's axis. A
naming rule could say it instead (a map's named dimensions matching
its axis fields), but a one-dimensional array has no dimension name
(R56), so the bakery block is the one form for both.

---

## 8. What the compiler and runtime check

| Property | How | When |
|---|---|---|
| Every register has one owner (or is set-and-clear) | Wiring check over the bakery and step signatures | Compiling |
| Runtime registers are not wired to steps | `owner: runtime` in the target | Compiling |
| Register width is one access on this core | Encoding shape against the target's atomic widths | Compiling |
| A read gives the read record; a write takes the write record | Types from the connection's name and the target | Compiling |
| Read and write records cover and fit their encodings | Bit-packing's checks (LN-276 to LN-278) | Compiling |
| Register accesses: one each, exact width, in order | Fixed templates; shown in the listing | Code generation |
| Barriers at the fixed points | Target memory model; shown in the listing | Code generation |
| DMA slots reachable, aligned, alone in their cache lines | Target regions and cache line size | Placement |
| DMA item matches the stream's width and covers its raw values | Frozen layout against the stream | Compiling |
| A job finishes before the device needs its slot | Deadline against fill time | `lane timing` |
| Layouts that cross a boundary haven't changed | `lane.layout` | Every build |
| Calibration code proved over the whole range | Ordinary proofs; values never folded | Proven build |
| A tool write is whole, in range, and passes `check` | XCP server | Running |
| The flashed data set matches the code | Layout identifier, CRC, ranges, `check` | Start-up |
| A data set matches its definition | `lane calibration check` | Before loading |

New diagnostics would get codes in the L08xx range when built; none are
assigned here.

---

## 9. Effects on existing rules and notes

- **R53** changes wording: "External data uses the calibration and
  register storage classes" becomes "Registers, DMA streams, and
  calibration values reach code as connections, like shared values and
  channels."
- **R62** changes wording: DMA buffers are the slots of channels with a
  device at one end (6.1). Its intent stands: static buffers, ownership
  checked, no address in user code, cache maintenance by the runtime,
  and a checked deadline for streaming.
- **R22, R86**: widths still follow ranges; values that cross a
  boundary are frozen by `lane.layout` (5.3). The open item in 5.2 of
  the design notes ("freeze widths for calibrated, persisted, or shared
  data") is answered.
- **R100**: a register read is validated by its encoding, completely,
  when compiling; a data set is validated at start-up and on each tool
  write; both are live code.
- **R110**: calibration values are never folded; nothing about the code
  depends on a value.
- **Design notes 11.2, 11.3, and 11.3a** would be rewritten from this
  proposal once decided.
- **LN-035** is answered except for unlock sequences and watchdogs
  (section 12).
- **The bakery grammar** (bakery proposal 4.1) would grow: a value may
  be a hex bit pattern (`0x4000_0000`) or a literal with its unit
  (`500__microseconds_i`, as the concurrency proposal already needs),
  and `on` joins `start` as a keyword allowed as a key. Target and
  layout files use the same grammar.

---

## 10. New words, for the keyword review

R93 reserves every keyword everywhere. This proposal adds one word to
`.lane` source:
- **`register`**, used only as the last word of a connection's name
  (`control__timer_control_register`), as `channel` and `shared` are
  (LN-512) and `queue`, `set`, and `map` are for collections (R89).

  R27 says no keyword is a false friend in C, C++, Ada, MATLAB, Python,
  or Rust. `register` is a C and C++ keyword: a hint to keep a variable
  in a processor register (its meaning was removed in C++17, and the
  word stays reserved). Lane's meaning, a hardware register, is the one
  every embedded engineer uses in speech and in datasheets, and C's
  hint is never written where Lane's name ending would be. Still, it
  needs the owner's explicit exception under R27. If not granted, the
  next best word is **`device`** (`control__timer_control_device`);
  `port` is taken by GPIO ports, and `io` is too short to read.

The bakery grammar must then allow `register`, `shared`, and `channel`
(all keywords) as block kinds, as it allows `start` as a key.

Built-in names, not keywords: `read_register` and `write_register`.

Not added: no `volatile`, `atomic`, `address`, `at`, `dma`, or
`calibration` in source. DMA uses `send` and channel release;
calibration uses `latest`.

Bakery, target, and layout words, which LN-512 recommends reserving
only in those files: the block kinds `chip`, `region`, `dma_stream`,
`calibration`, `axis`, `calibration_tool`, `layout`, and `field`, and
keys such as `address`, `at`, `encoding`, `reads`, `writes`, `reset`,
`read_clears`, `set_and_clear`, `owner`, `data_register`, `sender`,
`receiver`, `mode`, `check`, `points`, and `working_region`.

Already pending review from the bit-packing decision, used here:
`reserved` (LN-278; alternatives `unused`, `unassigned`).

---

## 11. Effort

Rough, in agent time and tokens:

| Piece | Agent time | Tokens |
|---|---|---|
| Target files, `lane import svd`, and the register wiring check | 4 to 6 hours | 10 to 15 million |
| `read_register` and `write_register` on the VM with register models, and in the listing | 3 to 5 hours | 8 to 12 million |
| `lane.layout`: freezing, checking, the layout identifier | 2 to 3 hours | 5 to 8 million |
| Calibration blocks, defaults as a data file, `lane calibration check` and `describe` | 3 to 5 hours | 8 to 12 million |
| A2L generation | 3 to 5 hours | 8 to 12 million |
| Runtime: DMA streams as channels, cache maintenance, barriers (needs the Oven kernel and an Arm back end, not counted) | 5 to 8 hours | 12 to 20 million |
| Runtime: an XCP server over CAN with staged, checked writes | 6 to 10 hours | 15 to 25 million |

The first five can be built and used on a host (the VM, with register
models and a simulated tool) before any embedded back end exists.

---

## 12. Left for later

- **Unlock sequences** (AURIX ENDINIT, watchdog keys): timed write
  sequences that must not be interrupted. They belong in the runtime's
  own drivers, written once in Lane and reviewed.
- **Start-up configuration**: how the bakery names a step that runs
  once, before any task, to set clocks, pins, and peripherals.
- **A peripheral as one parameter** (4.2 (b)).
- **Several instances of one step** (four wheels, four timers), with a
  mapping of connections; the same open item as in the concurrency
  proposal.
- **Data kept in non-volatile memory** (NvM): the same frozen layouts,
  with versions and migration.
- **Memory protection** (MPU regions per task) and multicore caches.
- **Maps with shared axes** (A2L `COM_AXIS` used by several maps), and
  fixed-point (`_q`) calibration values once fixed point is designed.

---

## Decisions for the owner

Each has an entry in the findings register with status `decision
needed`.

| ID | Decision | Options | Recommended |
|---|---|---|---|
| LN-560 | Where devices and registers are declared | (a) a target file generated from SVD; (b) the bakery; (c) address clauses in source | (a) |
| LN-561 | How code reaches a register | (a) a `_register` connection parameter with `read_register` and `write_register`; (b) a peripheral as one parameter; (c) registers by name anywhere | (a), (b) later |
| LN-562 | Fields with effects, read-modify-write | (a) a read record and a write record; (b) one record with access marks and hidden masking; (c) raw bit patterns | (a) |
| LN-563 | Who may use a register | (a) one step, except set-and-clear registers; (b) any steps, with locks; (c) one step, no exception | (a) |
| LN-564 | Barriers | (a) at fixed points chosen by the compiler; (b) a built-in the programmer writes; (c) after every write | (a) |
| LN-565 | Atomic access | (a) no user atomics, each connection never tears; (b) also atomic counters; (c) an `atomic` mark | (a) |
| LN-566 | Frozen widths | (a) a checked-in `lane.layout`; (b) encodings for everything; (c) a `width` clause | (a) |
| LN-567 | DMA | (a) channels with a device at one end; (b) a buffer connection with explicit hand-over; (c) a raw address built-in | (a) |
| LN-568 | Addresses in Lane code | (a) none: generated tables for the runtime; (b) a restricted `address_of`; (c) `address_of` anywhere | (a) |
| LN-569 | How code reads a calibration | (a) a shared value the tool writes; (b) a `_calibration` connection; (c) a `calibration` storage class | (a) |
| LN-570 | Tool writes and consistency | (a) staged, checked, applied whole to a page no job holds; (b) written in place under a lock; (c) written in place, unchecked | (a) |
| LN-571 | Proofs over calibration values | (a) the whole declared range, and the `check` function as a predicate proofs may assume; (b) the whole range only | (a) |
| LN-572 | A data set that fails at start-up | (a) do not run the steps; (b) run with defaults; (c) check only in the tool | (a) |
| LN-573 | A2L generation and new words | (a) generated by `lane calibration a2l`, axes from `axis` blocks; `register` as a name ending, with an R27 exception; (b) a Lane description and an outside converter; `device` instead of `register` | (a); `device` if no exception |

### LN-560. Where are devices and registers declared?

(a) **A target file** per device, in the bakery's `key: value` form:
regions, registers (address, encoding, read and write records, reset
value), and DMA streams. Generated from the vendor's SVD file by
`lane import svd`, checked in, and reviewed. The bakery's `target`
block names it.
(b) **In the bakery** of each project.
(c) **In source**, with address clauses on records, as Ada does.

Recommended: (a). Registers belong to the chip, and one file serves
every project on it. R34 already plans target files. (c) puts addresses
in source.

### LN-561. How does code reach a register?

(a) **A connection parameter** ending `_register`, wired by name in the
bakery like shared values and channels, used only by `read_register`
and `write_register`, each one access of the encoding's width.
(b) **A peripheral as one parameter**, with the register named at each
use.
(c) **Registers by name** from any procedure.

Recommended: (a) now, (b) later for large peripherals. The registers a
step touches are in its signature. (c) is a global under another name.

### LN-562. How are fields with effects and read-modify-write handled?

(a) **A read record and a write record** per register, the same record
when all fields read and write alike. A "write 1 to clear" bit is a
different field in each. Every write names every field. Nothing hidden.
(b) **One record with access marks** on encoding lines, and the
compiler writes 0 into "write 1 to clear" fields of a value that came
from a read.
(c) **Raw bit patterns**, decoded by hand.

Recommended: (a). The hazard shows in the types, the program decides
every bit, and no word is added.

### LN-563. Who may use a register?

(a) **One step per register**, refused otherwise. A write-only register
the target marks `set_and_clear` may go to several steps.
(b) **Any steps**, with each read-modify-write under a ceiling lock.
(c) **One step**, with no exception.

Recommended: (a). No locks and no blocking, the same rule as one writer
per shared value, and the common GPIO case still works.

### LN-564. Where do barriers go?

(a) **At fixed points chosen by the compiler** from the target's memory
model: after the last register write of an interrupt step, before a DMA
hand-over, at the end of start-up. Shown in the listing.
(b) **A built-in**, `wait_for_writes()`, written by the programmer.
(c) **After every register write.**

Recommended: (a). The known cases are covered without each programmer
remembering them. (c) is correct but slow.

### LN-565. How is atomic access provided?

(a) **No user atomics.** Each connection kind never tears (5.1). The
runtime alone uses the core's atomic widths. A register wider than one
access is refused.
(b) **(a), plus atomic counters** several steps may add to.
(c) **An `atomic` mark** on shared values, as Ada.

Recommended: (a). Lane has no shared variables, so it needs no atomic
variables. Several writers send to an owner.

### LN-566. How are widths frozen?

(a) **A layout file**, `lane.layout`, written by `lane layout
--freeze`, checked in and reviewed. It freezes the address, offset,
width, signedness, byte order, and range of every value that crosses a
boundary without an encoding. A build that would change it stops. Its
hash is the layout identifier in data sets and the A2L.
(b) **An encoding for every such value.**
(c) **A `width` clause** on declarations.

Recommended: (a). Widths keep following ranges, but a change to a
boundary's layout becomes a reviewed event. (b) is too much hand work
for large curves and maps; (c) adds a keyword and a second way to say
width.

### LN-567. How does DMA work?

(a) **A DMA stream is a channel** with a device as its sender or
receiver. A received slot is read in place by one job, then goes back
to the device. `send` copies into a free slot and hands it over. The
runtime places, aligns, and pads slots, and does the cache maintenance
and barriers. R62's wording changes from "storage class" to "channel
slots".
(b) **A buffer connection** with `start_transfer` and a hand-back,
tracked by flow analysis.
(c) **A raw address** given to the DMA controller by the program.

Recommended: (a). It reuses channels, so ownership, release, deadlines,
and the full outcome are already designed, and it adds no word.

### LN-568. Can Lane code hold a hardware address?

(a) **No.** The build writes every address the runtime's drivers need
into a generated package of `bits32` constants, importable only by the
runtime's packages, and lists them in the layout report.
(b) **A restricted `address_of(x)`**, only in packages the bakery marks
as target support, listed in the report.
(c) **`address_of` anywhere**, listed in the report.

Recommended: (a). No language feature turns a name into an address.
This replaces LN-071's first idea of one restricted built-in.

### LN-569. How does code read a calibration value?

(a) **As a shared value whose writer is the tool**: a `calibration`
block in the bakery, `latest()` in the step, the name ending `_shared`,
and the record passed on to pure functions.
(b) **A connection of its own**, ending `_calibration`.
(c) **A `calibration` storage class** readable anywhere, as C and
AUTOSAR.

Recommended: (a). No new word, and every guarantee calibration needs is
one a shared value already has. (c) breaks function purity (LN-015).

### LN-570. How are tool writes applied?

(a) **Staged, checked, and applied whole.** The XCP server collects a
block's writes, checks ranges and the `check` function, refuses a bad
value with an XCP error, and applies a good one to a RAM page no
running job holds. Jobs see the version current at their release.
(b) **In place under a lock**, each XCP write as it arrives.
(c) **In place, unchecked**, as many C systems do.

Recommended: (a). No job ever sees a half-written curve or a value
outside its range. Tool writes are rare, so the short wait costs
nothing.

### LN-571. What may proofs assume about a calibration value?

(a) **Its whole declared range, and its `check` function**, which the
runtime enforces on every write and at start-up, used as a
per-variable predicate (LN-017).
(b) **Its whole declared range only**; facts across fields are checked
in code by each reader.

In both, a calibration value is never folded, and the ranges are the
A2L limits. Recommended: (a): the check is enforced at every entry, so
assuming it is sound, and it saves each reader from checking again.

### LN-572. What happens when the flashed data set fails its check?

(a) **The steps don't run.** The system stays in its safe state and
the health step reports which check failed.
(b) **The steps run with the default data set**, and a fault is
reported.
(c) **No check at start-up**; only `lane calibration check` before
loading.

Recommended: (a). Defaults for another vehicle can be as unsafe as bad
data, and (c) leaves a safety property to the loading process.

### LN-573. A2L generation and the new words

(a) **`lane calibration a2l`** writes the A2L from recipes, the bakery,
and `lane.layout`: values, curves, maps, and blocks from field shapes,
limits from ranges, conversions from units, verbal tables from choices,
axes from `axis` blocks, addresses from Lane's own placement, and the
layout identifier as the `EPK`. One new source word, `register`, as a
name ending only, which needs an exception under R27 since C and C++
reserve it with another meaning; `read_register` and `write_register`
as built-in names; bakery and target words reserved only there.
(b) **A Lane description file** and an outside converter to A2L; and
`device` instead of `register` (`read_device`, `write_device`).

Recommended: (a). The A2L can't drift from the code, and the source
gains one word. If the owner keeps R27 strict, take `device` instead.
