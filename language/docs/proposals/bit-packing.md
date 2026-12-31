# Proposal: bit packing

Status: **decided and built** (option C, LN-273 to LN-279, 2026-11-25
and 26; built 2026-11-27). The language as built is in the design
notes, 5.9, which differ from this text in four places: field lines
are written `:=` (LN-301), unused bits are `unused := bits[...]`
rather than `0 is bits[...]` (LN-278), all four byte-order and
numbering pairs are allowed (LN-274, LN-644), and frames are bytes only
for now (`bits32` is LN-645). It answers LN-207 (and the bit-packing
part of LN-318). What remains is LN-640 to LN-652 in the [findings
register](../findings.md). The text below keeps the options as they
were weighed.

The owner's direction so far:
- No new kind of record and no extra keyword just for this. Saying
  where the bits go is **optional** on an ordinary field or value.
- The syntax should feel like `this.bits[0 to 11] := message`, but in
  Lane's own view and index syntax: anchored positions
  (`[first + 3 .. first + 14]`), named dimensions (R56), and whole
  dimensions left out (R84).
- **Byte order and bit numbering are always explicit.** Lane never
  assumes either.

Rules this touches: R22 (ranges; interface types declare their layout),
R23 (no bit packing in the first version: this proposal would replace
it), R24 (interface records keep their declared layout), R25 and R101
(conversions, readings), R56 (named dimensions), R61 and R63 (bit
patterns), R80 and R122 (encodings), R84 (views), R93 (reserved words),
R96 (built-in types), R99 (anchored positions), R100 (validate at
entry, no dead checks), R108 (named numbers).

How to read it. Section 1 lists the problems. Section 2 shows how other
languages and tools solve them. Section 3 gives three options for Lane,
each on the same three worked examples. Section 4 is about byte order
and bit numbering on their own. Section 5 recommends one option and
lists the open questions.

---

## 1. The problems

### 1.1 Where packed data appears

- **CAN and other bus frames.** A classic CAN frame carries up to 8
  bytes (CAN FD up to 64). Signals sit at any bit and have any width. A
  wheel speed may be 12 bits starting at bit 3, scaled by 1/16 km/h. A
  frame is described in a DBC file, and both ends of the bus must agree
  on it bit for bit. LIN, FlexRay, and ARINC 429 words have the same
  shape.
- **Memory-mapped hardware registers.** A 32-bit control register holds
  an enable bit, a 2-bit mode, an 8-bit prescaler, unused bits, and a
  status bit that is cleared by writing 1. The layout comes from the
  datasheet or an SVD file.
- **Network headers.** IPv4, UDP, and many field-bus protocols pack
  4-bit, 6-bit, and 13-bit fields into big-endian words. RFC diagrams
  number bit 0 as the most significant bit.
- **Files with packed fields.** Image, audio, and log formats store
  fixed headers, some little-endian (WAV, BMP), some big-endian (PNG),
  some with sub-byte fields.

### 1.2 What a layout must say

For each field:
- **position and width:** where the field starts and how many bits it
  takes;
- **signedness:** unsigned, two's complement, or stored with an offset;
- **scale and offset:** the physical value is raw × factor + offset.
  In Lane the factor is a unit (R25), and an offset on a reading is a
  reading's zero (R101);
- **meaning of each raw value:** a choice's members (a DBC value table),
  "not available" codes, and values that mean nothing.

For the whole frame or register:
- **size:** 8 bytes, or one 32-bit word;
- **byte order:** least significant byte first (Intel, little-endian)
  or most significant byte first (Motorola, big-endian, network order);
- **bit numbering:** whether bit 0 is the least significant bit of its
  byte or the most significant. DBC files, datasheets, and RFCs differ
  here (section 4);
- **unused bits:** bits that must be written as 0, may be ignored
  when read, or must be checked;
- **for registers:** volatile access, access width, order of accesses,
  read-modify-write, and fields that clear on read or on writing 1.
  This proposal notes these and leaves them to LN-035 (section 3.5).

### 1.3 What Lane already has

- Bit patterns `bits8` to `bits64` with `and`, `or`, `xor`, `not`, and
  shifts (R63). Every shift amount is defined.
- Bytes as data, `data__byte[65_536]`, with `to_count` and `to_byte`
  (13.10).
- Ranged whole numbers (R22). A range already says how many bits a
  value needs.
- Units with exact scale factors and reading offsets (R25, R101).
- Choices with an encoding declared apart from the choice:
  `encoding head_status exit_code { SUCCESS__HEAD_STATUS is 0, ... }`
  (R80, R122). LN-301 records the owner's wish to generalise it to other
  boundaries, each with its own declared range.
- Views with anchored starts and ends, whole dimensions left out, and a
  view of a variable as a place of `:=` (R84, R99).

What is missing is a way to say "this field is these bits of that frame,
in this byte order and this numbering", and to have the compiler check
it and generate the shifts and masks.

---

## 2. How others do it

**Ada** separates the type from its layout. A record representation
clause places each component:
```ada
for Wheel_Speed use record
   Braking   at 0 range 0 .. 0;
   Direction at 0 range 1 .. 2;
   Speed     at 0 range 3 .. 14;
end record;
for Wheel_Speed'Size use 64;
for Wheel_Speed'Bit_Order use System.Low_Order_First;
```
`Bit_Order` says whether bit 0 is the least or most significant.
GNAT adds `Scalar_Storage_Order` for the byte order of the stored
fields; standard Ada has no portable byte order. The compiler checks
that components fit and don't overlap. Fields that cross a storage
unit with the non-default bit order follow subtle "machine scalar" rules
that surprise many users. Registers add `Volatile`, `Atomic`, and
`Volatile_Full_Access`. Lane already follows Ada for choice encodings
(R80).

**C bitfields** (`unsigned speed : 12;`) look simple, but the standard
leaves almost everything to the compiler: the order of fields in a
unit, whether a field may cross a unit, the signedness of a plain `int`
field, and padding (C11 6.7.2.1). Byte order is the target's. So the
same source gives different frames on different compilers. MISRA C:2004
rule 3.5 required any reliance on bitfield layout to be documented, and
MISRA C:2012 rules 6.1 and 6.2 restrict bitfield types. In practice,
generated CAN code uses shift-and-mask macros instead, and register
headers use masks and shift constants.

**Rust** has no bitfields. Code shifts and masks by hand
(`(u64::from_le_bytes(frame) >> 3) & 0xFFF`). Crates add them with
macros: `bitfield` and `modular-bitfield` for structs, `bitflags` for
flags, and `packed_struct` with explicit `bit_numbering = "msb0"` and
`endian = "msb"`. `svd2rust` generates typed register APIs from SVD
(`cr.modify(|_, w| w.en().set_bit())`), which Lane's notes already
point to (11.3).

**Zig** has `packed struct(u32)`. Fields are laid out from the least
significant bit of a backing integer, in declaration order, with any
integer width (`u12`, `u2`, `bool`). `@bitCast` turns it into the
integer. Positions are implied by order, not written. Byte order is the
host's in memory; wire formats read the integer first with
`std.mem.readInt(u64, bytes, .big)`. There is no Motorola numbering.

**CAN DBC files** describe each signal in one line:
```
SG_ SPEED : 3|12@1+ (0.0625,0) [0|255.9375] "km/h" GATEWAY
```
That is: start bit 3, 12 bits, `@1` Intel (`@0` Motorola), `+`
unsigned (`-` signed), factor and offset, physical range, unit, and
receivers. `VAL_` tables name raw values, as a choice's members do.
DBC numbers bits one way only: bit `8 × byte + k`, where k = 0 is the
least significant bit of the byte. For an Intel signal the start bit is
its least significant bit. For a Motorola signal it is its most
significant bit, and the signal runs down through the byte and on to
the top of the next one. Tools disagree on how to show Motorola start
bits, which is a common source of bugs (section 4.3). Multiplexed
signals (one frame, several layouts) are out of scope here.

**Erlang bit syntax** matches and builds binaries by segments:
`<<Braking:1, Direction:2, Speed:12/unsigned-little, _:49>> = Frame`.
Segments run in order from the most significant bit of the first byte,
with types, signedness, and byte order per segment. Positions are
implied by order. It is good for network formats and awkward for Intel
CAN signals, whose bit 3 is not the fourth bit Erlang reads.

**CMSIS-SVD files** describe registers in XML: an address offset, a
size, a reset value, and per field a `bitOffset` and `bitWidth` (or
`[msb:lsb]`), an access mode (`read-write`, `read-only`,
`write-only`), `modifiedWriteValues` (such as `oneToClear`), a
`readAction` (such as `clear`), and enumerated values. Reserved bits
are the gaps between fields. The device states its byte order once
(`<endian>little</endian>`).

What to take:
- From Ada: the layout apart from the type, and the compiler checking
  fit and overlap. Lane already does this for choices.
- From DBC and SVD: positions and widths written as numbers that a
  reviewer can compare with the source document line by line.
- From `packed_struct`: byte order and bit numbering written on every
  layout, never inherited from the target.
- From C's history: never leave a layout to the compiler.
- From Zig and Erlang: a field's place could follow from its order, but
  Lane writes positions, since a reviewer checks them against a DBC file
  or a datasheet that gives positions.

---

## 3. Three options for Lane

### 3.1 The worked examples

All three options are shown on the same three examples.

**(a) A CAN frame in Intel order.** 8 bytes. A braking flag at bit 0, a
2-bit direction at bit 1, and a 12-bit speed at bit 3 in 1/16 km/h. The
rest is unused and sent as 0. In DBC:
```
BO_ 291 WHEEL_SPEED: 8 BRAKE_ECU
 SG_ BRAKING : 0|1@1+ (1,0) [0|1] "" GATEWAY
 SG_ DIRECTION : 1|2@1+ (1,0) [0|3] "" GATEWAY
 SG_ SPEED : 3|12@1+ (0.0625,0) [0|255.9375] "km/h" GATEWAY
VAL_ 291 DIRECTION 0 "Standstill" 1 "Forward" 2 "Reverse" 3 "Not available" ;
```
With bit 0 the least significant bit of byte 0 (B is braking, D1 D0
direction, S11 to S0 speed):
```
           bit 7  bit 6  bit 5  bit 4  bit 3  bit 2  bit 1  bit 0
byte 0     S4     S3     S2     S1     S0     D1     D0     B
byte 1     0      S11    S10    S9     S8     S7     S6     S5
bytes 2-7  0 ...
```

**(b) The same signals in Motorola order.** The same three signals,
sent most significant byte first, as a big-endian ECU sends them. With
bit 0 the most significant bit of byte 0, each signal holds the same
positions as in (a):
```
           bit 7  bit 6  bit 5  bit 4  bit 3  bit 2  bit 1  bit 0
byte 0     B      D1     D0     S11    S10    S9     S8     S7
byte 1     S6     S5     S4     S3     S2     S1     S0     0
bytes 2-7  0 ...
```
In DBC this is `BRAKING : 7|1@0+`, `DIRECTION : 6|2@0+`, and
`SPEED : 4|12@0+`: DBC gives a Motorola signal's most significant bit
in its own numbering, so the speed starts at "4", not "3" (section 4.3).

**(c) A 32-bit hardware register.** A timer control register, numbered
as most microcontroller datasheets number them (bit 0 is the least
significant):

| Bits | Field | Access | Meaning |
|---|---|---|---|
| 0 | ENABLE | read-write | the timer runs |
| 2:1 | MODE | read-write | 0 one-shot, 1 periodic, 2 capture, 3 reserved |
| 7:3 | - | reserved | write 0, ignore when read |
| 15:8 | PRESCALE | read-write | divide the clock by PRESCALE + 1 |
| 30:16 | - | reserved | write 0, ignore when read |
| 31 | PENDING | read, write 1 to clear | an interrupt is pending |

**The shared recipe.** Every option uses these types, in a recipe:
```
unit metres;
unit seconds;
unit metres_per_second is metres / seconds;
unit kilometres_per_hour equals 1_000/3_600 * metres_per_second;
// The speed signal's step: one count is 1/16 km/h (DBC factor 0.0625).
unit sixteenth_kilometres_per_hour equals 1/16 * kilometres_per_hour;

choice wheel_direction {
    STANDSTILL__WHEEL_DIRECTION,
    FORWARD__WHEEL_DIRECTION,
    REVERSE__WHEEL_DIRECTION,
}

choice timer_mode {
    ONE_SHOT__TIMER_MODE,
    PERIODIC__TIMER_MODE,
    CAPTURE__TIMER_MODE,
}
```
The scale lives in the unit. A field in `sixteenth_kilometres_per_hour`
holds the raw count, and storing it into a `kilometres_per_hour` value
is an ordinary conversion (R25): `× 1/16`, with a rounding method when
the destination is a whole number of km/h, and exact into a fixed-point
value fine enough. Storing km/h into the field is `× 16`, always exact,
and the field's range then checks the value fits (R22).

### 3.2 Option A: bit views in code

No declarations. A byte array or a bit pattern has a built-in view,
`.bits(order, numbering)`, over its bits. The view's brackets are an
ordinary view: an index for one bit, `[start .. start + (length - 1)]` for a run,
no bracket for the whole. `to_count` reads a run as an unsigned number,
`to_signed_count` as two's complement, and `to_bits(n)` writes a whole
number into a run whose width holds its range.

The order and numbering are values of two built-in choices (section 4),
so they are written on every view. A program names them once:
```
constant CHASSIS__BYTE_ORDER := LEAST_SIGNIFICANT_FIRST__BYTE_ORDER;
constant CHASSIS__BIT_NUMBERING := ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING;

// Where each signal is in the frame, from its first bit (R108).
constant DIRECTION_WIDTH__COUNT_I := 2;
constant SPEED_AT__COUNT_I := 3;
constant SPEED_WIDTH__COUNT_I := 12;
constant FRAME_LENGTH__COUNT_I := 8;
// The direction's raw values.
constant REVERSE_CODE__COUNT_I := 2;
// Gives a raw count its unit (4.3).
constant ONE__SIXTEENTH_KILOMETRES_PER_HOUR_I := 1;
```

**(a) Unpacking and packing:**
```
// The wheel speed in a frame from the chassis bus.
function wheel_speed__wheel_speed(frame__byte[])
requires frame__byte.capacity() == FRAME_LENGTH__COUNT_I;
{
    constant DIRECTION__COUNT_I := to_count(frame__byte.bits(CHASSIS__BYTE_ORDER,
            CHASSIS__BIT_NUMBERING)[first + 1 .. first + DIRECTION_WIDTH__COUNT_I]);
    constant SPEED__COUNT_I := to_count(frame__byte.bits(CHASSIS__BYTE_ORDER,
            CHASSIS__BIT_NUMBERING)[first + SPEED_AT__COUNT_I .. first + SPEED_AT__COUNT_I + (SPEED_WIDTH__COUNT_I - 1)]);
    variable direction__wheel_direction_n;
    start context_direction if DIRECTION__COUNT_I == 0 {
        direction__wheel_direction_n := STANDSTILL__WHEEL_DIRECTION;
        leave context_direction;
    } else if DIRECTION__COUNT_I == 1 {
        direction__wheel_direction_n := FORWARD__WHEEL_DIRECTION;
        leave context_direction;
    } else if DIRECTION__COUNT_I == REVERSE_CODE__COUNT_I {
        direction__wheel_direction_n := REVERSE__WHEEL_DIRECTION;
        leave context_direction;
    } else {
        // 3 is "not available".
        direction__wheel_direction_n := null;
        leave context_direction;
    } end context_direction
    return wheel_speed {
        braking__flag := frame__byte.bits(CHASSIS__BYTE_ORDER,
                CHASSIS__BIT_NUMBERING)[first] == 0b1,
        direction__wheel_direction_n := direction__wheel_direction_n,
        speed__sixteenth_kilometres_per_hour_i :=
                SPEED__COUNT_I * ONE__SIXTEENTH_KILOMETRES_PER_HOUR_I,
    };
}
```
Packing writes each run into a zeroed frame:
```
variable frame__byte[8] := { all := 0x00 };
frame__byte.bits(CHASSIS__BYTE_ORDER, CHASSIS__BIT_NUMBERING)[first + SPEED_AT__COUNT_I
        for SPEED_WIDTH__COUNT_I] :=
        to_bits(to_count(speed__sixteenth_kilometres_per_hour_i));
```

**(b) Motorola:** the same code with the other two constants:
```
constant BODY__BYTE_ORDER := MOST_SIGNIFICANT_FIRST__BYTE_ORDER;
constant BODY__BIT_NUMBERING := ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING;
```

**(c) The register:** a `bits32` value has the same view:
```
constant PRESCALE_AT__COUNT_I := 8;
constant PRESCALE_WIDTH__COUNT_I := 8;
constant TIMER__BYTE_ORDER := LEAST_SIGNIFICANT_FIRST__BYTE_ORDER;
constant TIMER__BIT_NUMBERING := ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING;

variable control__bits32 := read_register(TIMER_CONTROL);   // 11.3, not designed
control__bits32.bits(TIMER__BYTE_ORDER, TIMER__BIT_NUMBERING)[first + PRESCALE_AT__COUNT_I
        for PRESCALE_WIDTH__COUNT_I] := to_bits(divider__count_i - 1);
```
The unused bits are whatever the program leaves in them.

**Units and scale.** A view holds bits, not a quantity. `to_count`
strips the unit, and multiplying by `ONE__SIXTEENTH_KILOMETRES_PER_HOUR_I`
gives it back (4.3). Every strip is listed by `lane units`.

**Checks.** Each view's start and width are counts, so its bounds are
checked as any view's are (R84): proved from constants, or checked when
the program runs. `to_bits(n)` into a run checks that `n`'s range fits
its width. Nothing checks that two runs don't overlap, that every bit is
accounted for, or that two functions agree on a layout: the layout is
spread over statements. A lint could compare the views in one function.

**What it generates.** Each view is a load, a shift, and a mask; a
Motorola view adds a byte swap. With template code generation (LN-124)
each view loads the frame again.

**For and against.** It is closest to the owner's sketch, and it needs
nothing new but a view and three conversions. It also handles layouts
that depend on values (an IPv4 header's options, a length field
followed by data). But a layout is no longer one thing a reviewer can
hold beside the DBC file. R108 turns every position and width into a
named constant, so a frame of 20 signals takes 40 constants. The order
must be repeated on every view or carried in constants that could
differ between functions. And choices are decoded by hand.

### 3.3 Option B: bit placement on record fields

A record in a recipe may give its packed layout. Its first lines say the
frame's shape, byte order, and numbering, each by its value. Each field
then says where it is, with `is bits[...]`, a view of the frame's bits.
Bits that hold no field are written as fixed values. The record stays
an ordinary record: no new kind, no new keyword.

**(a) Intel:**
```
record wheel_speed_frame {
    byte[8];
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER;
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING;
    braking__flag is bits[first];
    direction__wheel_direction_n is bits[first + 1 .. first + 2];
    speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095 is bits[first + 3 .. first + 14];
    0 is bits[first + 15 .. last];
}
```
The direction's raw values come from an encoding of the choice, as
exit codes do (R80); its boundary is the record's name:
```
encoding wheel_direction wheel_speed_frame {
    STANDSTILL__WHEEL_DIRECTION is 0,
    FORWARD__WHEEL_DIRECTION is 1,
    REVERSE__WHEEL_DIRECTION is 2,
    null is 3,
}
```
`null is 3` gives the "not available" code. Only a nullable field may use
an encoding with a `null` line.

Unpacking and packing are two built-ins. The record's type comes from
the destination's name, as every value's type does:
```
variable wheel__wheel_speed_frame := decoded(message__byte);
constant FRAME__BYTE := encoded(wheel__wheel_speed_frame);
```
After `decoded` the record is ordinary: its fields are read and written
as any field, and the compiler may lay it out as it likes (R24). Only
`encoded` and `decoded` follow the layout.

**(b) Motorola:** a second record with the other two lines and the same
fields. A program that reads one bus and writes the other copies field
by field between `wheel_speed_frame` and `wheel_speed_body_frame`.

**(c) The register:**
```
record timer_control {
    bits32;
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER;
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING;
    enabled__flag is bits[first];
    mode__timer_mode_n is bits[first + 1 .. first + 2];
    0 is bits[first + 3 .. first + 7];
    divider__count_i range 1 .. 256 is bits[first + 8 .. first + 15] offset 1;
    0 is bits[first + 16 .. first + 30];
    pending__flag is bits[last];
}
```
`offset 1` says the stored 0 stands for 1, as a reading's offset says
where its 0 is (R101). `bits[last]` is bit 31: anchors work as in any
view (R99).

**Units and scale.** The field's unit carries the scale, so
`speed__sixteenth_kilometres_per_hour_i` is the raw count and converts
to km/h where it is stored. An offset on a physical reading (a
temperature with DBC factor 0.5 and offset -40) is a reading unit
(R101):
```
unit kelvin;
unit celsius is reading of kelvin offset 27_315/100;
unit half_kelvin equals 1/2 * kelvin;
// 0 on this scale is -40 °C, 233.15 K, in half kelvin.
unit coolant_half_celsius is reading of half_kelvin offset 46_630/100;
```
A field `coolant__coolant_half_celsius_i range 0 .. 255 is bits[...]`
(-40 to 87.5 °C) then converts to `celsius` where it is stored: exactly
into a fixed-point value of half degrees or finer, and with a rounding
method into whole degrees (R25). `offset` on a
field line is only for offsets that aren't a reading's zero, such as the
prescaler's "+ 1" or a torque sent with a bias.

**Checks**, all when compiling, each with its own message:
- **Fit.** Every value of a field's range has a raw pattern: an unsigned
  field of width w holds 0 to 2^w - 1; a two's complement one
  -2^(w-1) to 2^(w-1) - 1; with an offset, those plus the offset. A flag
  is one bit, placed by an index. A choice field's encoding covers every
  member, and each code fits the width. A field's range wider than its
  bits names the largest value that fits.
- **Cover.** Every raw pattern has a meaning when read: a value in the
  range, a member, or `null` in a nullable field. Otherwise the message
  lists the raw values with no meaning and offers a nullable field or a
  wider range (LN-276). So `decoded` can't fail, and needs no check
  when the program runs (R100).
- **Place.** Every view lies inside the frame. Every bit belongs to
  exactly one field or fixed value: no overlaps and no gaps, as `on`
  lists every member exactly once (R81). The message names the bits
  and both claimants, or the uncovered bits.
- **Signedness.** A field whose range has negative values must say how
  they are stored: two's complement (`TWOS_COMPLEMENT__SIGNEDNESS` after
  its view) or an offset. A field with no negatives is read as unsigned.
  `Signedness` is a third built-in choice. Its other member,
  `UNSIGNED__SIGNEDNESS`, is what a line without one means, so writing
  it is refused, as an `order` clause equal to the default is (R103).
  Two's complement on a field with no negatives is allowed: the raw
  patterns with the top bit set then decode to negative values, which
  the cover check sends to `null`.
- **Stores into a field** are checked against its range as any store is
  (R22). Storing `speed__kilometres_per_hour_i range 0 .. 255` into the
  field (`× 16`, 0 to 4_080) is proved to fit; `range 0 .. 300` is not,
  and the message says the frame holds at most 255.9375 km/h.

**What it generates.** `decoded` loads the frame once (one 64-bit load;
a Motorola frame adds a byte swap), then per field a shift and a mask, a
sign extension for two's complement, an add for an offset, and a table
for a choice (its last entry `null`). `encoded` does the reverse into
one register and stores it. Fixed bits are one `or` of a constant. No
loops and no branches. `lane build --listing` shows each field's
template, and `lane layout` draws the frame (section 4.4).

**For and against.** The layout sits beside the fields, close to the
owner's sketch, and is checked as a whole. But a record with a layout is
tied to one frame: a record sent on two buses, or on a bus and into a
log file, is declared once per layout and copied between them. Placement
is optional per record, not per field: once a record has a layout, every
field must have a place (otherwise some bits are guessed).

### 3.4 Option C: a bit encoding of a record

The record stays exactly as it is today. A separate encoding, the same
form as R122's `encoding head_status exit_code`, maps it to a frame.
Its first lines say the frame's shape, byte order, and numbering; then
one line per field or fixed value, with `is bits[...]`. A record may
have one encoding per boundary, as a choice may (L0836).

**The record:**
```
record wheel_speed {
    braking__flag;
    direction__wheel_direction_n;
    speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095;
}
```

**(a) Intel**, on the chassis bus:
```
encoding wheel_speed chassis_can {
    byte[8],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag is bits[first],
    direction__wheel_direction_n is bits[first + 1 .. first + 2],
    speed__sixteenth_kilometres_per_hour_i is bits[first + 3 .. first + 14],
    0 is bits[first + 15 .. last],
}

encoding wheel_direction chassis_can {
    STANDSTILL__WHEEL_DIRECTION is 0,
    FORWARD__WHEEL_DIRECTION is 1,
    REVERSE__WHEEL_DIRECTION is 2,
    null is 3,
}
```
Every line reads the same way as R122's: the Lane value on the left,
what it is at the boundary on the right. `0 is bits[first + 15 for
all]` says those bits are 0 (section 3.6). A field of a choice uses the
choice's encoding at the same boundary.

**(b) Motorola**, the same record on the body bus. Only the two order
lines differ, and the positions are the same, since each counts in its
own numbering (section 4):
```
encoding wheel_speed body_can {
    byte[8],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag is bits[first],
    direction__wheel_direction_n is bits[first + 1 .. first + 2],
    speed__sixteenth_kilometres_per_hour_i is bits[first + 3 .. first + 14],
    0 is bits[first + 15 .. last],
}
```
(plus `encoding wheel_direction body_can`, the same codes.)

A gateway that forwards the signal from one bus to the other decodes
with one encoding and encodes with the other. The record in between is
one ordinary value:
```
// Forwards the wheel speed from the chassis bus to the body bus.
procedure forward_wheel_speed(message__byte[])
requires message__byte.capacity() == FRAME_LENGTH__COUNT_I;
{
    constant WHEEL__WHEEL_SPEED := decoded(message__byte, chassis_can);
    constant FRAME__BYTE := encoded(WHEEL__WHEEL_SPEED, body_can);
    // A bus driver, not designed yet.
    send_frame(BODY_BUS, WHEEL_SPEED_ID__COUNT_I, FRAME__BYTE);
}
```
Reading a value from it is ordinary Lane:
```
// 4_095 / 16 is 255.94, which rounds to 256.
variable speed__kilometres_per_hour_i range 0 .. 256 :=
        wheel__wheel_speed.speed__sixteenth_kilometres_per_hour_i.round_nearest_even();
start context_direction on wheel__wheel_speed.direction__wheel_direction_n {
    null {
        // The sender doesn't know the direction.
        leave context_direction;
    }
    not null {
        ...
        leave context_direction;
    }
} end context_direction
```

**(c) The register:**
```
record timer_control {
    enabled__flag;
    mode__timer_mode_n;
    divider__count_i range 1 .. 256;
    pending__flag;
}

encoding timer_control timer_register {
    bits32,
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    enabled__flag is bits[first],
    mode__timer_mode_n is bits[first + 1 .. first + 2],
    0 is bits[first + 3 .. first + 7],
    divider__count_i is bits[first + 8 .. first + 15] offset 1,
    0 is bits[first + 16 .. first + 30],
    pending__flag is bits[last],
}

encoding timer_mode timer_register {
    ONE_SHOT__TIMER_MODE is 0,
    PERIODIC__TIMER_MODE is 1,
    CAPTURE__TIMER_MODE is 2,
    null is 3,
}
```
A register declaration (11.3, not designed) would bind an address to
this encoding, so a read gives a `timer_control` and a write takes one,
each as one 32-bit access. The same `timer_control` could also have an
encoding for a test bench or a log, without a second record.

**Arrays and named dimensions.** An array field takes one run, split
evenly by the compiler, in the order of its dimensions, which are named
when there are several (R56):
```
// in the record: speeds__sixteenth_kilometres_per_hour_i[wheel: 4] range 0 .. 4_095;
speeds__sixteenth_kilometres_per_hour_i is bits[first + 16 .. first + 63],
```
Each wheel takes 12 bits, `wheel: first` lowest. Whether arrays should
be allowed in the first version is part of LN-279.

**Units, scale, checks, and generated code** are those of option B
(section 3.3): the scale is the field's unit, a reading's offset is its
unit's, `offset` on a line is a bias, and the fit, cover, place, and
signedness checks apply to each encoding. In addition:
- every field of the record has exactly one line in each encoding (an
  encoding can't drop a field silently), and
- a choice field's choice must have an encoding at the same boundary.

**For and against.** It keeps types and layouts apart, as Ada does and
as Lane already does for choices (R80, R122), and it is LN-301's
"generalise the encoding" applied to records. One record can have many
layouts: two buses, a register and a test bench, a frame and a log
file. It adds no keyword: `encoding`, `of`, `is`, `offset`, `for`,
`all`, `first`, `last`, and `null` exist; `bits`, `encoded`, and
`decoded` are reserved built-in names, as `length` and `add` are. The
cost: a reader looks in two places for a frame, the record and its
encoding. The record is ordinary, so it says nothing about bits, which
is the point, and `lane layout` shows both together.

### 3.5 Registers: what this doesn't solve

A register is more than a layout. These stay with LN-035 and the
register storage class (11.3):
- **volatile access:** every read and write in the source happens, in
  order, and none is merged or removed;
- **access width:** a 32-bit register read as one 32-bit load, never as
  bytes;
- **order and barriers** between accesses to different registers;
- **read-modify-write:** changing one field writes the whole register,
  and bits written as 0 may have effects (option C's `0 is` writes 0;
  SVD also has "preserve when written");
- **side effects of access:** fields that clear on read, clear on writing
  1 (`PENDING`), or are read-only or write-only.

The layout part (positions, widths, choices, unused bits) is the same
in all three options. Access modes per field would extend an encoding's
lines later, perhaps from SVD.

### 3.6 Reserved bits

In options B and C, every bit is a field or a fixed value. `0 is
bits[...]` means: write 0, and ignore the bits when reading. That is
what DBC unused bits and SVD unused bits want: a receiver that
refused a frame with a 1 in an unused bit would break when the sender
adds a signal. A bit that must be checked when read (a protocol's
must-be-zero bit, a fixed marker) is a field of the record, a bit
pattern such as `unused__bits8` placed on those bits, which the
program compares where it validates the frame (R100). Some OEMs fill
unused CAN bits with 1: `0b111 is bits[first + 13 .. first + 15]` would say so.
LN-278 asks whether this is enough.

### 3.7 Comparison

| | A: bit views | B: placement on fields | C: encoding of a record |
|---|---|---|---|
| Where the layout is | spread over code | in the record | beside the record, one per boundary |
| Positions as numbers | named constants (R108) | written in the recipe | written in the recipe |
| Overlap and gap check | no | yes | yes |
| Ranges fit bits | per statement | per field | per field |
| Choice codes | by hand | encoding (R80) | encoding (R80) |
| One record, two layouts | yes (two sets of code) | no (two records) | yes |
| Layouts that depend on values | yes | no | no |
| New keywords | none | none | none |
| New built-in names | `bits`, `to_signed_count`, `to_bits` | `bits`, `encoded`, `decoded` | `bits`, `encoded`, `decoded` |
| Closest to | Rust by hand, Erlang | C bitfields, Zig, `packed_struct` | Ada representation clauses, DBC, SVD |

---

## 4. Byte order and bit numbering

### 4.1 The two questions

- **Byte order**: in a field that spans bytes, does the least
  significant byte come first (Intel, little-endian) or the most
  significant (Motorola, big-endian, network order)?
- **Bit numbering**: which bit of a byte is bit 0, the least significant
  (DBC, most datasheets) or the most significant (RFC diagrams, PowerPC
  datasheets)?

Lane answers both on every layout, with the values of two built-in
choices, declared in the language's recipe like `file_error` (13.10):
```
choice byte_order {
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
}

choice bit_numbering {
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
}
```
No new keywords, the names say what they mean in plain words, and
neither is a brand name: "Intel" and "Motorola" mean different things in
different tools, and "little-endian" is often misremembered. The names
are long, but they appear once per layout.

### 4.2 How positions count

A frame is a sequence of bits, numbered from `first` by the stated
numbering: byte 0's bits, then byte 1's, and so on. With
`ZERO_IS_LEAST_SIGNIFICANT`, position p is bit p mod 8 of byte p / 8,
counting from the least significant. With `ZERO_IS_MOST_SIGNIFICANT`, it
counts from the most significant.

A field is always a run of consecutive positions, `bits[first + p for
w]`, as every view is (R84). The byte order says which end of the run is
the field's most significant bit:
- `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT`: the run's
  first bit is the field's least significant. A run that crosses bytes
  has its low byte first. This is Intel order (example (a)).
- `MOST_SIGNIFICANT_FIRST` with `ZERO_IS_MOST_SIGNIFICANT`: the run's
  first bit is the field's most significant. A run that crosses bytes
  has its high byte first. This is Motorola and network order (example
  (b)).

These two pairs are the ones where a field is a run, so a position and
a width say where it is. The two mixed pairs are refused in the first
version, with a message naming the matching pair (LN-274). A frame that
mixes Intel and Motorola signals is LN-275.

With these rules, Lane's positions are the numbers in the source
documents:
- an Intel DBC signal's start bit (`3|12@1+` is `bits[first + 3 .. first + 14]`);
- a datasheet's bit numbers, in either numbering;
- an RFC diagram's bit numbers. The first word of an IPv4 header, as
  RFC 791 draws it (the record `ipv4_start` gives each field a range
  that its bits cover, such as `version__count_i range 0 .. 15`):
  ```
  encoding ipv4_start ipv4 {
      bits32,
      MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
      ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
      version__count_i is bits[first .. first + 3],
      header_words__count_i is bits[first + 4 .. first + 7],
      service__count_i is bits[first + 8 .. first + 13],
      congestion__count_i is bits[first + 14 .. first + 15],
      total_length__count_i is bits[first + 16 .. first + 31],
  }
  ```

The one exception is a Motorola DBC signal (section 4.3).

### 4.3 DBC's Motorola start bits

DBC numbers every bit with 0 as the least significant bit of its byte,
whatever the signal's order. For a Motorola signal it gives the
position of the signal's most significant bit in that numbering. So
example (b)'s speed is `4|12@0+` in DBC: its top bit is bit 4 of byte
0. In Lane's `ZERO_IS_MOST_SIGNIFICANT` numbering the same bit is
position 3, and the run is `bits[first + 3 .. first + 14]`.

The conversion is exact: DBC Motorola start bit s is Lane position
`8 × (s / 8) + (7 - s mod 8)`. A DBC importer would write it, and
`lane layout` would show both numbers on every field. Whether a Lane
encoding should also accept DBC's own numbering, so a reviewer can match
start bits without converting, is LN-275.

### 4.4 Where each is declared, and how a reader sees it

- **Per frame (proposed).** Both lines are required in every layout,
  right after its shape. A layout without either is an error that lists
  both choices. Every position in the layout counts in its numbering.
- **Per field (not proposed for now).** DBC allows each signal its own
  order. Lane would need positions in one block to count two ways, which
  a reader can't check by eye. LN-275 asks whether mixed frames need
  it.
- **Per project (rejected).** A default in the bakery would be invisible
  in the recipe, and copying a recipe to another project would change
  its frames silently. The target's own byte order is never used for a
  layout either: it only changes the code generated (a byte swap or
  not).

So a reader always finds the order on the layout's first lines, a few
lines above every position. Tools add:
- `lane layout <recipe>` draws each layout as a table of bytes and bits,
  with the field in each bit, both numberings, and the DBC start bit
  (as the tables in section 3.1);
- the editor shows a field's bits, raw range, and physical range on
  hover;
- every message about a layout names its numbering
  (`bits[first + 3 .. first + 14]` in `ZERO_IS_MOST_SIGNIFICANT` numbering is
  bits 4 to 0 of byte 0 and bits 7 to 1 of byte 1).

---

## 5. Recommendation and open questions

### 5.1 Recommendation

**Option C: a bit encoding of a record**, with option B's line syntax
inside it.

- It meets the owner's three directions. The record is ordinary and its
  layout optional. No keyword is added. Positions are views
  (`bits[first + 3 .. first + 14]`, `bits[last]`, `bits[first + 15 .. last]`)
  with anchors and counts. Byte order and numbering are written on every
  layout.
- It is the encoding Lane already has for choices (R80, R122), widened
  as LN-301 asks, so there is one way to give a Lane value its outside
  form.
- One record serves several layouts. A gateway between an Intel and a
  Motorola bus, or a register and its test bench, uses one type.
- The compiler checks the whole layout: fit, cover, place, and
  signedness. `decoded` can't fail and needs no check when the program
  runs.
- Positions and widths in a recipe are layout numbers, like unit
  factors, so R108 doesn't turn each into a constant.

Option A's bit views are not needed for fixed layouts. Formats whose
layout depends on their values (IPv4 options, length-prefixed data)
could use them later, on bytes already received; that is part of
LN-273.

R23 ("no bit packing in the first version") would be replaced, and 5.2's
"interface types declare an explicit layout" would point here.

### 5.2 Effort

Rough, in agent time and tokens, for option C:

| Piece | Agent time | Tokens |
|---|---|---|
| Parsing and checking record encodings (fit, cover, place, signedness, messages) | 3 to 5 hours | 8 to 12 million |
| `encoded` and `decoded` on the VM and natively, with listings | 3 to 4 hours | 6 to 10 million |
| `lane layout` and the DBC start-bit conversion | 1 to 2 hours | 2 to 4 million |
| A DBC importer that writes recipes | 2 to 3 hours | 4 to 6 million |

### 5.3 Open questions

Each has an entry in the findings register with status `decision
needed`.

| ID | Question | Options | Recommended |
|---|---|---|---|
| LN-273 | Which syntax | (a) bit views in code; (b) placement on record fields; (c) a bit encoding of a record, one per boundary; and whether bit views come later for layouts that depend on values | (c), views deferred |
| LN-274 | Spelling and pairing of byte order and numbering | (a) values of built-in choices `byte_order` and `bit_numbering`, both required per layout, only the two matching pairs allowed; (b) the same with all four pairs; (c) keywords; (d) one word for each pair | (a) |
| LN-275 | DBC Motorola start bits and mixed frames | (a) Lane's positions only, an importer converts and `lane layout` shows DBC's; (b) also accept DBC's numbering in an encoding; mixed frames: refuse, or allow a per-field order with its own numbering | (a); refuse mixed frames until a real one needs them |
| LN-276 | Decoding raw values with no meaning | (a) every raw pattern must decode (a value, a member, or `null` in a nullable field), so decoding never fails; (b) `decoded` gives an outcome; plus how a number's "not available" code is written | (a) |
| LN-277 | Signedness, scale, and offset | (a) scale only through units, a reading's offset through its unit, `offset` on a field line for a bias, and two's complement named on the line when the range has negatives; (b) `scale` and `offset` clauses on each line, as DBC writes them | (a) |
| LN-278 | Unused and fixed bits | (a) every bit is a field or a fixed value; `0 is bits[...]` writes 0 and ignores the bits when read; bits to check are fields; (b) unlisted bits are unused; (c) a separate checked form for must-be-zero bits | (a) |
| LN-279 | Conversions, frame shape, and arrays | (a) `encoded(value, boundary)` and `decoded(frame, boundary)`, the shape on the encoding's first line, array fields split evenly; (b) a boundary declared once (in the bakery or an interface, LN-301) with its shape and order; and whether a choice's codes can be shared between boundaries | (a) for now, (b) when LN-301 is settled |

Register access (volatile, width, order, read-modify-write, fields that
clear) stays with LN-035.
