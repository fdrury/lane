//! Tests of bit encodings of records (LN-207, `bitpack.rs`): the classic
//! frames (an Intel signal, a Motorola signal crossing a byte, a signed
//! signal, a scaled one, reserved bits, a register with a bias), round
//! trips, the two mixed orders, and every compile-time rule. Each program
//! runs on the VM and natively, with the same output (`tests::run_in`).

use crate::diag::Severity;
use crate::tests::{run_in, run_shown};
use crate::Recipe;

/// The proposal's worked examples (`proposals/bit-packing.md` 3.1), and a
/// few more.
pub(crate) const TYPES: &str = "unit metres;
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

record wheel_speed {
    braking__flag;
    direction__wheel_direction_n;
    speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095__sixteenth_kilometres_per_hour_i;
}

// Intel order, as the chassis bus sends it (DBC `3|12@1+`).
encoding wheel_speed chassis_can {
    byte[8],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag := bits[first],
    direction__wheel_direction_n := bits[first + 1 .. first + 2],
    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],
    unused := bits[first + 15 .. last],
}

encoding wheel_direction chassis_can {
    STANDSTILL__WHEEL_DIRECTION := 0b00,
    FORWARD__WHEEL_DIRECTION := 0b01,
    REVERSE__WHEEL_DIRECTION := 0b10,
    null := 0b11,
}

// Motorola order, as the body bus sends it (DBC `4|12@0+`).
encoding wheel_speed body_can {
    byte[8],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    braking__flag := bits[first],
    direction__wheel_direction_n := bits[first + 1 .. first + 2],
    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],
    unused := bits[first + 15 .. last],
}

encoding wheel_direction body_can {
    STANDSTILL__WHEEL_DIRECTION := 0b00,
    FORWARD__WHEEL_DIRECTION := 0b01,
    REVERSE__WHEEL_DIRECTION := 0b10,
    null := 0b11,
}

// Signed signals in Motorola order, with an alive counter and a checksum.
record steering {
    counter__count_i range 0 .. 15__count_i;
    angle__count_i range -32_768__count_i .. 32_767__count_i;
    rate__count_i range -2_048__count_i .. 2_047__count_i;
    checksum__byte;
}

encoding steering body_can {
    byte[6],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    counter__count_i := bits[first .. first + 3],
    angle__count_i := bits[first + 4 .. first + 19] TWOS_COMPLEMENT__SIGNEDNESS,
    rate__count_i := bits[first + 20 .. first + 31] TWOS_COMPLEMENT__SIGNEDNESS,
    checksum__byte := bits[first + 32 .. first + 39],
    unused := bits[first + 40 .. last],
}

// A timer's control register, as datasheets number it.
record timer_control {
    enabled__flag;
    mode__timer_mode_n;
    divider__count_i range 1__count_i .. 256__count_i;
    pending__flag;
}

encoding timer_control timer_register {
    byte[4],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    enabled__flag := bits[first],
    mode__timer_mode_n := bits[first + 1 .. first + 2],
    unused := bits[first + 3 .. first + 7],
    divider__count_i := bits[first + 8 .. first + 15] offset 1,
    unused := bits[first + 16 .. first + 30],
    pending__flag := bits[last],
}

encoding timer_mode timer_register {
    ONE_SHOT__TIMER_MODE := 0b00,
    PERIODIC__TIMER_MODE := 0b01,
    CAPTURE__TIMER_MODE := 0x2,
    null := 0b11,
}

// The two mixed pairs: a field's bits run against its bytes' order.
record mixed {
    level__count_i range 0 .. 1_023__count_i;
    tag__bits8;
}

encoding mixed lsb_stream {
    byte[3],
    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    level__count_i := bits[first + 3 .. first + 12],
    tag__bits8 := bits[first + 13 .. first + 20],
    unused := bits[first + 21 .. last],
    unused := bits[first .. first + 2],
}

encoding mixed msb_stream {
    byte[3],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    unused := bits[first .. first + 2],
    level__count_i := bits[first + 3 .. first + 12],
    tag__bits8 := bits[first + 13 .. first + 20],
    unused := bits[first + 21 .. last],
}
";

fn types() -> Vec<Recipe> {
    types_with(TYPES)
}

fn types_with(source: &str) -> Vec<Recipe> {
    vec![Recipe {
        file: "frames.recipe".into(),
        source: source.into(),
    }]
}

/// Writes a frame's bytes on one line.
const SHOW: &str = "procedure show(frame__byte[]) {
    start loop_bytes for byte__byte in frame__byte {
        write_output(\"{to_count(byte__byte)}\");
        write_output(\" \");
        restart loop_bytes;
    } end loop_bytes;
    write_output(\"\\n\");
    return;
} end show;

// A nullable direction as its code, to print it.
function direction_code__count_i(direction__wheel_direction_n) range 0 .. 3__count_i {
    constant REVERSE_CODE__COUNT_I := 2__count_i;
    constant NONE_CODE__COUNT_I := 3__count_i;
    return NONE_CODE__COUNT_I if direction__wheel_direction_n is null;
    return 0 if direction__wheel_direction_n == STANDSTILL__WHEEL_DIRECTION;
    return 1__count_i if direction__wheel_direction_n == FORWARD__WHEEL_DIRECTION;
    return REVERSE_CODE__COUNT_I;
} end direction_code__count_i;
";

/// Runs `main` on the VM and natively, after checking that the program
/// compiles without a word (the written functions say nothing either).
fn run(main: &str) -> Result<String, Vec<&'static str>> {
    run_with(&types(), main)
}

fn run_with(recipes: &[Recipe], main: &str) -> Result<String, Vec<&'static str>> {
    let src = format!("{SHOW}\n{main}");
    let (_, diags) = crate::front_end_with(&src, recipes);
    let errors = diags.iter().any(|d| d.severity == Severity::Error);
    // The two mixed encodings are meant (L0321, a warning).
    let said: Vec<_> = diags.iter().filter(|d| d.code != "L0321").collect();
    assert!(errors || said.is_empty(), "{diags:#?}");
    run_in(recipes, &src, "main", ".".into())
}

/// The compile-time diagnostics of `main` with these recipes: (code,
/// message).
fn problems(recipe: &str, main: &str) -> Vec<(&'static str, String)> {
    let src = format!("{SHOW}\n{main}");
    let (_, diags) = crate::front_end_with(&src, &types_with(recipe));
    diags
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.code, d.message))
        .collect()
}

const NOTHING: &str = "procedure main(void) {\n    return;\n} end main;\n";

#[test]
fn an_intel_and_a_motorola_signal_are_where_dbc_puts_them() {
    // The proposal's example: braking, reverse, and 3194/16 km/h. Intel:
    // byte 0 is S4..S0 D1 D0 B, byte 1 is 0 S11..S5. Motorola: byte 0 is B
    // D1 D0 S11..S7, byte 1 is S6..S0 0, so the speed crosses the byte
    // boundary from the top of byte 0 to the top of byte 1.
    let out = run("procedure main(void) {
    constant SPEED__SIXTEENTH_KILOMETRES_PER_HOUR_I := 3_194__sixteenth_kilometres_per_hour_i;
    constant WHEEL__WHEEL_SPEED := wheel_speed {
        braking__flag := true,
        direction__wheel_direction_n := REVERSE__WHEEL_DIRECTION,
        speed__sixteenth_kilometres_per_hour_i := SPEED__SIXTEENTH_KILOMETRES_PER_HOUR_I,
    };
    constant INTEL__BYTE := encoded(WHEEL__WHEEL_SPEED, chassis_can);
    constant MOTOROLA__BYTE := encoded(WHEEL__WHEEL_SPEED, body_can);
    show(INTEL__BYTE);
    show(MOTOROLA__BYTE);
    return;
} end main;
")
    .unwrap();
    assert_eq!(out, "213 99 0 0 0 0 0 0 \n216 244 0 0 0 0 0 0 \n");
}

#[test]
fn a_motorola_frame_decodes_and_its_scale_is_the_unit() {
    // 0x5F 0xFE: braking off, reverse, speed 4095, the largest, which is
    // 255.9375 km/h; stored into whole km/h it rounds as written (R25).
    // Reserved bits set to 1 are ignored when decoding, and written 0.
    let out = run("procedure main(void) {
    constant TOP__COUNT_I := 95__count_i;
    constant NEXT__COUNT_I := 255__count_i;
    variable frame__byte[8__count_i] := { all := to_byte(NEXT__COUNT_I) };
    variable wheel__wheel_speed;
    variable speed__kilometres_per_hour_i range 0 .. 256__kilometres_per_hour_i;
    frame__byte[first] := to_byte(TOP__COUNT_I);
    frame__byte[first + 1__count_i] := to_byte(NEXT__COUNT_I);
    wheel__wheel_speed := decoded(frame__byte, body_can);
    speed__kilometres_per_hour_i := wheel__wheel_speed.speed__sixteenth_kilometres_per_hour_i.round_nearest_even();
    write_output(\"{wheel__wheel_speed.speed__sixteenth_kilometres_per_hour_i} {speed__kilometres_per_hour_i} \");
    write_output(\"{direction_code__count_i(wheel__wheel_speed.direction__wheel_direction_n)}\");
    write_output(\"\\n\");
    show(encoded(wheel__wheel_speed, body_can));
    show(encoded(wheel__wheel_speed, chassis_can));
    return;
} end main;
")
    .unwrap();
    assert_eq!(
        out,
        "4095 256 2\n95 254 0 0 0 0 0 0 \n252 127 0 0 0 0 0 0 \n"
    );
}

#[test]
fn signed_signals_round_trip_in_twos_complement() {
    // -300 is 0xFED4 in 16 bits, -1 is 0xFFF in 12: in Motorola order the
    // counter 9, the angle, the rate, and the checksum 0xA5 are the bytes
    // 1001_1111 1110_1101 0100_1111 1111_1111 1010_0101 0.
    let out = run("procedure main(void) {
    constant ANGLE__COUNT_I := -300__count_i;
    constant COUNTER__COUNT_I := 9__count_i;
    constant CHECKSUM__COUNT_I := 165__count_i;
    constant STEERING__STEERING := steering {
        counter__count_i := COUNTER__COUNT_I,
        angle__count_i := ANGLE__COUNT_I,
        rate__count_i := -1__count_i,
        checksum__byte := to_byte(CHECKSUM__COUNT_I),
    };
    constant FRAME__BYTE := encoded(STEERING__STEERING, body_can);
    constant BACK__STEERING := decoded(FRAME__BYTE, body_can);
    show(FRAME__BYTE);
    write_output(\"{BACK__STEERING.counter__count_i} {BACK__STEERING.angle__count_i} {BACK__STEERING.rate__count_i} \");
    write_output(\"{to_count(BACK__STEERING.checksum__byte)}\");
    write_output(\"\\n\");
    return;
} end main;
")
    .unwrap();
    assert_eq!(out, "159 237 79 255 165 0 \n9 -300 -1 165\n");
}

#[test]
fn every_value_round_trips_through_both_orders() {
    // Every speed, through Intel and Motorola, and every angle's sign and
    // size through two's complement: none comes back changed.
    let out = run("function wheel_round_trips__flag(speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095__sixteenth_kilometres_per_hour_i) {
    constant WHEEL__WHEEL_SPEED := wheel_speed {
        braking__flag := false,
        direction__wheel_direction_n := FORWARD__WHEEL_DIRECTION,
        speed__sixteenth_kilometres_per_hour_i := speed__sixteenth_kilometres_per_hour_i,
    };
    constant INTEL__WHEEL_SPEED := decoded(encoded(WHEEL__WHEEL_SPEED, chassis_can), chassis_can);
    constant MOTOROLA__WHEEL_SPEED := decoded(encoded(WHEEL__WHEEL_SPEED, body_can), body_can);
    return (INTEL__WHEEL_SPEED.speed__sixteenth_kilometres_per_hour_i == speed__sixteenth_kilometres_per_hour_i)
            and (MOTOROLA__WHEEL_SPEED.speed__sixteenth_kilometres_per_hour_i == speed__sixteenth_kilometres_per_hour_i)
            and (direction_code__count_i(INTEL__WHEEL_SPEED.direction__wheel_direction_n) == 1__count_i)
            and (direction_code__count_i(MOTOROLA__WHEEL_SPEED.direction__wheel_direction_n) == 1__count_i)
            and (not INTEL__WHEEL_SPEED.braking__flag)
            and (not MOTOROLA__WHEEL_SPEED.braking__flag);
} end wheel_round_trips__flag;

function angle_round_trips__flag(angle__count_i range -32_768__count_i .. 32_767__count_i) {
    constant STEERING__STEERING := steering {
        counter__count_i := 0,
        angle__count_i := angle__count_i,
        rate__count_i := 0,
        checksum__byte := to_byte(0),
    };
    constant BACK__STEERING := decoded(encoded(STEERING__STEERING, body_can), body_can);
    return BACK__STEERING.angle__count_i == angle__count_i;
} end angle_round_trips__flag;

procedure main(void) {
    constant SPEEDS__COUNT_I := 4_096__count_i;
    constant ONE__SIXTEENTH_KILOMETRES_PER_HOUR_I := 1__sixteenth_kilometres_per_hour_i;
    constant ANGLE_STEP__COUNT_I := 7__count_i;
    constant LOWEST__COUNT_I := -32_768__count_i;
    constant ANGLES__COUNT_I := 9_363__count_i;
    variable failures__count_i range 0 .. 20_000__count_i := 0;
    start loop_speed if loop_speed.restarts() < SPEEDS__COUNT_I {
        start context_check if not wheel_round_trips__flag(loop_speed.restarts() * ONE__SIXTEENTH_KILOMETRES_PER_HOUR_I) {
            failures__count_i := failures__count_i + 1__count_i;
            leave context_check;
        } end context_check;
        restart loop_speed;
    } end loop_speed;
    start loop_angle if loop_angle.restarts() < ANGLES__COUNT_I {
        start context_check_2 if not angle_round_trips__flag(LOWEST__COUNT_I + (loop_angle.restarts() * ANGLE_STEP__COUNT_I)) {
            failures__count_i := failures__count_i + 1__count_i;
            leave context_check_2;
        } end context_check_2;
        restart loop_angle;
    } end loop_angle;
    write_output(\"{failures__count_i}\\n\");
    return;
} end main;
")
    .unwrap();
    assert_eq!(out, "0\n");
}

#[test]
fn a_register_has_a_bias_a_null_code_and_reserved_bits() {
    // Enabled, periodic, divide by 256 (written 255: the raw 0 is 1),
    // pending: bytes 0b011, 255, 0, 0x80. A register read with every
    // reserved bit set decodes the same fields, and is written back with
    // them 0; mode 3 decodes to `null`, and `null` is written 3.
    let out = run("procedure main(void) {
    constant DIVIDER__COUNT_I := 256__count_i;
    constant ALL_SET__COUNT_I := 255__count_i;
    constant LOW_BYTE__COUNT_I := 251__count_i;
    constant MODE_NONE__COUNT_I := 7__count_i;
    constant TOP_BYTE__COUNT_I := 127__count_i;
    constant TIMER__TIMER_CONTROL := timer_control {
        enabled__flag := true,
        mode__timer_mode_n := PERIODIC__TIMER_MODE,
        divider__count_i := DIVIDER__COUNT_I,
        pending__flag := true,
    };
    variable register__byte[4__count_i] := { all := to_byte(ALL_SET__COUNT_I) };
    variable read__timer_control;
    show(encoded(TIMER__TIMER_CONTROL, timer_register));
    register__byte[first] := to_byte(LOW_BYTE__COUNT_I);
    register__byte[first + 1__count_i] := to_byte(0);
    register__byte[last] := to_byte(TOP_BYTE__COUNT_I);
    read__timer_control := decoded(register__byte, timer_register);
    write_output(\"{read__timer_control.divider__count_i}\\n\");
    show(encoded(read__timer_control, timer_register));
    register__byte[first] := to_byte(MODE_NONE__COUNT_I);
    register__byte[first + 1__count_i] := to_byte(ALL_SET__COUNT_I);
    read__timer_control := decoded(register__byte, timer_register);
    start context_mode if read__timer_control.mode__timer_mode_n is null {
        write_output(\"no mode\\n\");
        leave context_mode;
    } else {
        write_output(\"a mode\\n\");
        leave context_mode;
    } end context_mode;
    show(encoded(read__timer_control, timer_register));
    return;
} end main;
")
    .unwrap();
    assert_eq!(out, "3 255 0 128 \n1\n3 0 0 0 \nno mode\n7 255 0 0 \n");
}

#[test]
fn the_mixed_orders_run_each_field_against_its_bytes() {
    // 513 is 10_0000_0001 and the tag 0x81 is 1000_0001. Least
    // significant first, numbered from each byte's top: the level's bit 0
    // is position 3 (byte 0's bit 4) and its bit 9 position 12 (byte 1's
    // bit 3); the tag's bit 0 is byte 1's bit 2 and its bit 7 byte 2's bit
    // 3. Most significant first, numbered from each byte's bottom: the
    // level's bit 9 is byte 0's bit 3 and its bit 0 byte 1's bit 4; the
    // tag's bit 7 is byte 1's bit 5 and its bit 0 byte 2's bit 4.
    let out = run("procedure main(void) {
    constant LEVEL__COUNT_I := 513__count_i;
    constant MIXED__MIXED := mixed {
        level__count_i := LEVEL__COUNT_I,
        tag__bits8 := 0x81,
    };
    constant LSB__MIXED := decoded(encoded(MIXED__MIXED, lsb_stream), lsb_stream);
    constant MSB__MIXED := decoded(encoded(MIXED__MIXED, msb_stream), msb_stream);
    show(encoded(MIXED__MIXED, lsb_stream));
    show(encoded(MIXED__MIXED, msb_stream));
    write_output(\"{LSB__MIXED.level__count_i} {MSB__MIXED.level__count_i} \");
    write_output(\"{to_count(LSB__MIXED.tag__bits8)}\");
    write_output(\" \");
    write_output(\"{to_count(MSB__MIXED.tag__bits8)}\");
    write_output(\"\\n\");
    return;
} end main;
")
    .unwrap();
    assert_eq!(out, "16 12 8 \n8 48 16 \n513 513 129 129\n");
}

/// LN-910: a byte order and a bit numbering that don't match (the two
/// mixed encodings above) warn, at the numbering's line, naming a field
/// wider than one bit and the matching numbering; Intel and Motorola
/// order, and a mixed frame of flags only, say nothing.
#[test]
fn a_mixed_byte_order_and_bit_numbering_warns() {
    let src = format!(
        "{SHOW}
{NOTHING}"
    );
    let (_, diags) = crate::front_end_with(&src, &types());
    let warned: Vec<(u32, &str, &str)> = diags
        .iter()
        .map(|d| {
            assert_eq!(d.code, "L0321", "{d:#?}");
            assert_eq!(d.severity, Severity::Warning);
            (
                d.span.line,
                d.message.as_str(),
                d.help.as_deref().unwrap_or(""),
            )
        })
        .collect();
    let line = |text: &str| {
        TYPES
            .lines()
            .position(|l| l.contains(text))
            .map(|k| k as u32 + 1)
            .unwrap()
    };
    let lsb = line("encoding mixed lsb_stream") + 3;
    let msb = line("encoding mixed msb_stream") + 3;
    assert_eq!(warned.len(), 2, "{warned:#?}");
    assert_eq!(warned[0].0, lsb);
    assert!(
        warned[0].1.contains("`level__count_i` (10 bits"),
        "{}",
        warned[0].1
    );
    assert!(warned[0]
        .2
        .contains("`ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING`"));
    assert!(warned[0].2.contains("little-endian (Intel)"));
    assert_eq!(warned[1].0, msb);
    assert!(warned[1]
        .2
        .contains("`ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING`"));
    assert!(warned[1].2.contains("big-endian (Motorola)"));
    let flags = "record lights {
    left__flag;
    right__flag;
}
encoding lights wire {
    byte[1],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,
    left__flag := bits[first],
    right__flag := bits[first + 1],
    unused := bits[first + 2 .. last],
}
";
    let (_, diags) = crate::front_end_with(&src, &types_with(&format!("{TYPES}{flags}")));
    assert_eq!(diags.len(), 2, "{diags:#?}");
}

#[test]
fn a_named_index_inside_what_last_indexes_is_lowered() {
    // `last` reads the length of a copy of what it indexes, here a call
    // whose argument holds a named index: it is lowered too (LN-653; the
    // random programs found it, seed 455).
    let out = run("procedure main(void) {
    constant TAG__BITS8 := 0x80;
    variable grid__count_i[row: 2__count_i, col: 3__count_i] range 0 .. 1_023__count_i := { all := 0 };
    grid__count_i[row: last, col: first + 1__count_i] := 1__count_i;
    write_output(encoded(mixed {
        level__count_i := grid__count_i[row: last, col: first + 1__count_i],
        tag__bits8 := TAG__BITS8,
    }, msb_stream)[last]);
    write_output(\"\\n\");
    return;
} end main;
")
    .unwrap();
    // The level 1's bit 0 is byte 1's bit 4 (16) in `msb_stream`; the
    // tag's bit 7 is byte 1's bit 5, and its bit 0 byte 2's bit 4: 0,
    // written as the byte it is.
    assert_eq!(out, "\u{0}\n");
}

#[test]
fn a_frame_of_another_length_stops_at_the_call() {
    let src = format!(
        "{SHOW}\nprocedure main(void) {{
    variable frame__byte[7__count_i] := {{ all := 0x00 }};
    variable wheel__wheel_speed;
    wheel__wheel_speed := decoded(frame__byte, chassis_can);
    write_output(\"{{wheel__wheel_speed.speed__sixteenth_kilometres_per_hour_i}}\\n\");
    return;
}} end main;
"
    );
    // The frame's length is a precondition the call can't show (LN-601);
    // with that error off, the run-time check still stops it.
    let (_, refused) = run_shown(&types(), &src, "main", ".".into());
    assert_eq!(refused.unwrap_err()[0].code, "L0909");
    crate::ranges::allow_unshown_here(true);
    let (_, r) = run_shown(&types(), &src, "main", ".".into());
    crate::ranges::allow_unshown_here(false);
    let d = r.unwrap_err();
    assert_eq!(d.len(), 1, "{d:?}");
    assert_eq!(d[0].code, "L1013");
    assert_eq!(
        d[0].message,
        "`decoded(..., chassis_can)` takes a frame of exactly 8 bytes for `wheel_speed`"
    );
    // The call's own line, where the frame was given.
    let line = src
        .lines()
        .position(|l| l.contains("decoded(frame__byte"))
        .unwrap() as u32
        + 1;
    assert_eq!(d[0].span.line, line);
}

/// `TYPES` with `from` replaced by `to` (which must be there).
fn changed(from: &str, to: &str) -> String {
    assert!(TYPES.contains(from), "{from}");
    TYPES.replacen(from, to, 1)
}

#[test]
fn a_layout_is_checked_whole() {
    let speed = "    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 15 .. last],\n}\n\nencoding wheel_direction chassis_can";
    let cases: Vec<(String, &str, &str)> = vec![
        (
            changed(speed, "    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 14 .. last],\n}\n\nencoding wheel_direction chassis_can"),
            "L0891",
            "`unused` and `speed__sixteenth_kilometres_per_hour_i` (line 33) both claim position 14",
        ),
        (
            changed(speed, "    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 16 .. last],\n}\n\nencoding wheel_direction chassis_can"),
            "L0891",
            "the `chassis_can` encoding of `wheel_speed` leaves 1 of its 64 bits to no field",
        ),
        (
            changed(speed, "    speed__sixteenth_kilometres_per_hour_i := bits[first + 60 .. first + 71],\n    unused := bits[first + 3 .. first + 59],\n}\n\nencoding wheel_direction chassis_can"),
            "L0891",
            "`speed__sixteenth_kilometres_per_hour_i` reaches past the frame: positions 60 to 71, and a frame of 8 bytes has positions 0 to 63",
        ),
        (
            changed("speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095__sixteenth_kilometres_per_hour_i;", "speed__sixteenth_kilometres_per_hour_i range 0 .. 5_000__sixteenth_kilometres_per_hour_i;"),
            "L0892",
            "`speed__sixteenth_kilometres_per_hour_i` holds 0 to 5_000, which doesn't fit its 12 bits: they hold 0 to 4_095",
        ),
        (
            changed("speed__sixteenth_kilometres_per_hour_i range 0 .. 4_095__sixteenth_kilometres_per_hour_i;", "speed__sixteenth_kilometres_per_hour_i range 0 .. 4_000__sixteenth_kilometres_per_hour_i;"),
            "L0892",
            "raw values of `speed__sixteenth_kilometres_per_hour_i` would decode outside its range: its 12 bits hold 0 to 4_095, and it holds 0 to 4_000",
        ),
        (
            changed("    angle__count_i := bits[first + 4 .. first + 19] TWOS_COMPLEMENT__SIGNEDNESS,", "    angle__count_i := bits[first + 4 .. first + 19],"),
            "L0892",
            "`angle__count_i` holds -32_768 to 32_767, which doesn't fit its 16 bits: they hold 0 to 65_535",
        ),
        (
            changed("    angle__count_i := bits[first + 4 .. first + 19] TWOS_COMPLEMENT__SIGNEDNESS,", "    angle__count_i := bits[first + 4 .. first + 19] UNSIGNED__SIGNEDNESS,"),
            "L0892",
            "`UNSIGNED__SIGNEDNESS` is what a line without a signedness means",
        ),
        (
            changed("    braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 15 .. last],\n}\n\nencoding wheel_direction chassis_can", "    braking__flag := bits[first .. first + 1],\n    direction__wheel_direction_n := bits[first + 2 .. first + 3],\n    speed__sixteenth_kilometres_per_hour_i := bits[first + 4 .. first + 15],\n    unused := bits[first + 16 .. last],\n}\n\nencoding wheel_direction chassis_can"),
            "L0892",
            "`braking__flag` is a flag, which takes 1 bit, and its run holds 2",
        ),
        (
            changed("    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := 0b11,\n}\n\n// Motorola", "    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := 0b100,\n}\n\n// Motorola"),
            "L0892",
            "`null`'s code 4 doesn't fit `direction__wheel_direction_n`'s 2 bits, which hold 0 to 3",
        ),
        (
            changed("    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := 0b11,\n}\n\n// Motorola", "    REVERSE__WHEEL_DIRECTION := 0b10,\n}\n\n// Motorola"),
            "L0892",
            "raw value 3 of `direction__wheel_direction_n` decodes to no member",
        ),
        (
            changed("    direction__wheel_direction_n;\n    speed__", "    direction__wheel_direction;\n    speed__").replace("direction__wheel_direction_n := bits", "direction__wheel_direction := bits"),
            "L0892",
            "the `chassis_can` encoding of `wheel_direction` has codes that mean `null`, and `direction__wheel_direction` isn't nullable",
        ),
        (
            changed("    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,\n    braking", "    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,\n    braking"),
            "L0890",
            "the `chassis_can` encoding of `wheel_speed` doesn't say its byte order",
        ),
        (
            changed("    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,\n    braking", "    LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,\n    braking"),
            "L0890",
            "the `chassis_can` encoding of `wheel_speed` doesn't say its bit numbering",
        ),
        (
            changed("    byte[4],\n", "    bits32,\n"),
            "L0890",
            "a frame that is one bit pattern (`bits32`) isn't built yet (LN-645)",
        ),
        (
            changed("    braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 15 .. last],\n}\n\nencoding wheel_direction chassis_can", "    braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    unused := bits[first + 3 .. last],\n}\n\nencoding wheel_direction chassis_can"),
            "L0893",
            "the `chassis_can` encoding of `wheel_speed` must place every field: missing `speed__sixteenth_kilometres_per_hour_i`",
        ),
        (
            changed("    braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    unused := bits[first + 15 .. last],\n}\n\nencoding wheel_direction chassis_can", "    braking__flag := bits[first],\n    direction__wheel_direction_n := bits[first + 1 .. first + 2],\n    speed__sixteenth_kilometres_per_hour_i := bits[first + 3 .. first + 14],\n    gear__count_i := bits[first + 15],\n    unused := bits[first + 16 .. last],\n}\n\nencoding wheel_direction chassis_can"),
            "L0893",
            "`gear__count_i` is not a field of `wheel_speed`",
        ),
        (
            changed("encoding timer_mode timer_register {", "encoding timer_mode other_register {"),
            "L0893",
            "`timer_mode` has no `timer_register` encoding, which gives each member of the field `mode__timer_mode_n` its code",
        ),
    ];
    for (recipe, code, message) in cases {
        // A field of both buses' records is reported in each encoding.
        let found = problems(&recipe, NOTHING);
        assert!(
            found.contains(&(code, message.to_string())) && found.iter().all(|f| f.0 == code),
            "{found:#?}\n{recipe}"
        );
    }
    // A record's encoding is never an exit code.
    let found = problems(
        &format!("{TYPES}\nencoding mixed exit_code {{\n    byte[1],\n}}\n"),
        NOTHING,
    );
    assert_eq!(
        found,
        vec![(
            "L0836",
            "`exit_code` encodes a choice, and `mixed` is a record".to_string()
        )]
    );
}

#[test]
fn encoded_and_decoded_name_their_boundary_and_their_type() {
    let cases = [
        (
            "procedure main(void) {
    show(encoded(mixed {
        level__count_i := 0,
        tag__bits8 := 0x0,
    }, wire));
    return;
} end main;
",
            "no record has an encoding at `wire`",
        ),
        (
            "procedure main(void) {
    variable frame__byte[3__count_i] := { all := 0x00 };
    variable level__count_i range 0 .. 1_023__count_i;
    level__count_i := decoded(frame__byte, lsb_stream);
    write_output(\"{level__count_i}\");
    return;
} end main;
",
            "`decoded` gives the record its destination names, and `level__count_i` names `count_i`, which has no `lsb_stream` encoding",
        ),
        (
            "procedure main(void) {
    variable frame__byte[3__count_i] := { all := 0x00 };
    write_output(decoded(frame__byte, lsb_stream).level__count_i);
    return;
} end main;
",
            "`decoded` takes its record's type from where its value goes",
        ),
        (
            "procedure transmit(mixed__mixed_n) {
    show(encoded(mixed__mixed_n, lsb_stream));
    return;
} end transmit;

procedure main(void) {
    transmit(null);
    return;
} end main;
",
            "`mixed__mixed_n` may be `null`, which has no frame",
        ),
        (
            "procedure main(void) {
    variable frame__byte[3__count_i] := { all := 0x00 };
    variable mixed__mixed;
    mixed__mixed := decoded(frame__byte);
    return;
} end main;
",
            "`decoded` takes the frame and a boundary",
        ),
    ];
    for (main, message) in cases {
        assert_eq!(
            problems(TYPES, main),
            vec![("L0894", message.to_string())],
            "{main}"
        );
    }
}

#[test]
fn a_number_field_has_no_null_code_and_the_help_shows_the_pattern() {
    // LN-647: a nullable number can't be placed; the help shows the
    // plain field, its full range, and the program's own compare with
    // the reserved code, in binary (LN-985).
    let recipe = "unit kilopascals;

record oil_frame {
    oil__kilopascals_i_n range 0 .. 4_094__kilopascals_i;
}

encoding oil_frame engine_can {
    byte[2],
    MOST_SIGNIFICANT_FIRST__BYTE_ORDER,
    ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,
    oil__kilopascals_i_n := bits[first .. first + 11],
    unused := bits[first + 12 .. last],
}
";
    let (_, diags) = crate::front_end_with(NOTHING, &types_with(recipe));
    let d: Vec<_> = diags.iter().filter(|d| d.code == "L0892").collect();
    assert_eq!(d.len(), 1, "{diags:#?}");
    assert_eq!(
        d[0].message,
        "`oil__kilopascals_i_n` can't be placed in bits: a number field has no `null` code (LN-647)"
    );
    assert_eq!(
        d[0].help.as_deref(),
        Some(
            "declare `oil__kilopascals_i range 0 .. 4_095__kilopascals_i` in the record, exactly what its 12 bits hold, and place that; where the frame is read, compare it with the reserved code and give your own nullable its value: `constant OIL_NOT_AVAILABLE__KILOPASCALS_I := 0b1111_1111_1111;` (LN-994) and `return null if frame__oil_frame.oil__kilopascals_i == OIL_NOT_AVAILABLE__KILOPASCALS_I;`"
        )
    );
}

#[test]
fn the_order_before_k5_gives_the_type_first_in_its_help() {
    // K5: the type first, no `of`.
    let recipe = changed(
        "encoding wheel_direction chassis_can",
        "encoding chassis_can of wheel_direction",
    );
    let (_, diags) = crate::front_end_with(NOTHING, &types_with(&recipe));
    let found: Vec<(&str, String, Option<String>)> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.code, d.message.clone(), d.help.clone()))
        .collect();
    assert_eq!(
        found,
        vec![(
            "L0235",
            "an encoding names its type first, with no `of`".to_string(),
            Some("write `encoding wheel_direction chassis_can { ... }` (K5); `of` belongs to a reading scale only".to_string()),
        )]
    );
}

#[test]
fn a_raw_code_is_binary_or_hex_and_an_exit_code_decimal() {
    // LN-985: a choice's code at a bit boundary is bits, written in binary
    // (preferred) or hex; an exit code is a status number, in decimal.
    let recipe = changed(
        "    FORWARD__WHEEL_DIRECTION := 0b01,\n    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := 0b11,\n",
        "    FORWARD__WHEEL_DIRECTION := 1,\n    REVERSE__WHEEL_DIRECTION := 0b10,\n    null := 3,\n",
    );
    let (_, diags) = crate::front_end_with(NOTHING, &types_with(&recipe));
    let found: Vec<(&str, String, Option<String>)> = diags
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| (d.code, d.message.clone(), d.help.clone()))
        .collect();
    assert_eq!(
        found,
        vec![
            (
                "L0837",
                "`FORWARD__WHEEL_DIRECTION`'s raw code is written in decimal, and a raw code is bits, written in binary or hex".to_string(),
                Some("write `FORWARD__WHEEL_DIRECTION := 0b01,` (or in hex, `0x1`) (LN-985)".to_string()),
            ),
            (
                "L0837",
                "`null`'s raw code is written in decimal, and a raw code is bits, written in binary or hex".to_string(),
                Some("write `null := 0b11,` (or in hex, `0x3`) (LN-985)".to_string()),
            ),
        ]
    );
    // An exit code in binary is refused; in decimal it is the rule.
    let status = format!(
        "{TYPES}\nchoice run_status {{\n    OK__RUN_STATUS,\n    BAD__RUN_STATUS,\n}}\n\nencoding run_status exit_code {{\n    OK__RUN_STATUS := 0,\n    BAD__RUN_STATUS := 0b1,\n}}\n"
    );
    assert_eq!(
        problems(&status, NOTHING),
        vec![(
            "L0837",
            "`BAD__RUN_STATUS`'s exit code is written in binary or hex, and an exit code is a process status number, written in decimal".to_string()
        )]
    );
}
