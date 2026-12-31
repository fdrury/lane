//! Tests of whole numbers wider than 128 bits (LN-1940): a whole number
//! whose range goes beyond 128 bits is held in 256 on the VM and natively
//! (`tests::run_in` runs both, which must agree, and the IR read back
//! from its text too). The expected numbers come from Python's own whole
//! numbers and `fractions`, worked out apart from both engines.

use crate::tests::run_in;
use crate::Recipe;

fn diags(src: &str) -> Vec<crate::diag::Diagnostic> {
    crate::front_end_with(src, &[]).1
}

fn codes(src: &str) -> Vec<&'static str> {
    diags(src).iter().map(|d| d.code).collect()
}

fn run(src: &str) -> Result<String, Vec<&'static str>> {
    run_in(&[], src, "main", ".".into())
}

/// The largest and smallest 256-bit numbers, as constants a program
/// declares, and the largest 128-bit one.
const LIMITS: &str = "constant MAX__COUNT_I := 57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967__count_i;
constant MIN__COUNT_I := -57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968__count_i;
constant LARGE__COUNT_I := 170_141_183_460_469_231_731_687_303_715_884_105_727__count_i;
";

#[test]
fn every_division_and_rounding_in_256_bits() {
    let pairs = [
        ("57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967", "2"),
        ("57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967", "-2"),
        ("-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968", "3"),
        ("-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968", "-2"),
        ("-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967", "-1"),
        ("57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967", "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967"),
        ("-57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968", "57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967"),
        ("10_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_003", "7"),
        ("-10_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_005", "10"),
        ("10_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_005", "-10"),
        ("-7", "2"),
        ("7", "1_606_938_044_258_990_275_541_962_092_341_162_602_522_202_993_782_792_835_301_376"),
        ("-1_606_938_044_258_990_275_541_962_092_341_162_602_522_202_993_782_792_835_301_379", "803_469_022_129_495_137_770_981_046_170_581_301_261_101_496_891_396_417_650_688"),
        ("1_809_251_394_333_065_553_493_296_640_760_748_560_207_343_510_400_633_813_116_524_750_123_642_650_624", "-340_282_366_920_938_463_463_374_607_431_768_211_457"),
        ("57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967", "170_141_183_460_469_231_731_687_303_715_884_118_073"),
        ("-28_948_022_309_329_048_855_892_746_252_171_976_963_317_496_166_410_141_009_864_396_001_978_282_409_984", "515_377_520_732_011_331_036_461_129_765_621_272_702_107_522_001"),
        ("369_988_485_035_126_972_924_700_782_451_696_644_186_473_100_389_722_973_815_184_405_301_748_249", "867_361_737_988_403_547_205_962_240_695_953_369_140_625"),
        ("-369_988_485_035_126_972_924_700_782_451_696_644_186_473_100_389_722_973_815_184_405_301_748_249", "-867_361_737_988_403_547_205_962_240_695_953_369_140_625"),
    ];
    let mut dividends = String::new();
    let mut divisors = String::new();
    for (a, b) in pairs {
        dividends.push_str(&format!("    {a}__count_i,\n"));
        divisors.push_str(&format!("    {b}__count_i,\n"));
    }
    let src = format!(
        "{LIMITS}constant DIVIDENDS__COUNT_I := {{\n{dividends}}};
constant DIVISORS__COUNT_I := {{\n{divisors}}};

procedure show(a__count_i range MIN__COUNT_I .. MAX__COUNT_I, b__count_i range MIN__COUNT_I .. MAX__COUNT_I) {{
    constant FLOOR__COUNT_I := (a__count_i / b__count_i).round_toward_negative();
    constant CEILING__COUNT_I := (a__count_i / b__count_i).round_toward_positive();
    constant TRUNCATED__COUNT_I := (a__count_i / b__count_i).round_toward_zero();
    constant AWAY__COUNT_I := (a__count_i / b__count_i).round_away_from_zero();
    constant NEAREST__COUNT_I := (a__count_i / b__count_i).round_nearest_even();
    constant REMAINDER__COUNT_I := a__count_i rem b__count_i;
    constant MODULO__COUNT_I := a__count_i mod b__count_i;
    write_output(\"{{FLOOR__COUNT_I}} {{CEILING__COUNT_I}} {{TRUNCATED__COUNT_I}} {{AWAY__COUNT_I}} {{NEAREST__COUNT_I}} {{REMAINDER__COUNT_I}} {{MODULO__COUNT_I}}\\n\");
    return;
}} end show;

procedure main(void) {{
    start loop_each for dividend__count_i in DIVIDENDS__COUNT_I {{
        show(dividend__count_i, DIVISORS__COUNT_I[first + loop_each.restarts()]);
        restart loop_each;
    }} end loop_each;
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(run(&src), Ok("28948022309329048855892746252171976963317496166410141009864396001978282409983 28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409983 28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409984 1 1\n-28948022309329048855892746252171976963317496166410141009864396001978282409984 -28948022309329048855892746252171976963317496166410141009864396001978282409983 -28948022309329048855892746252171976963317496166410141009864396001978282409983 -28948022309329048855892746252171976963317496166410141009864396001978282409984 -28948022309329048855892746252171976963317496166410141009864396001978282409984 1 -1\n-19298681539552699237261830834781317975544997444273427339909597334652188273323 -19298681539552699237261830834781317975544997444273427339909597334652188273322 -19298681539552699237261830834781317975544997444273427339909597334652188273322 -19298681539552699237261830834781317975544997444273427339909597334652188273323 -19298681539552699237261830834781317975544997444273427339909597334652188273323 -2 1\n28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409984 28948022309329048855892746252171976963317496166410141009864396001978282409984 0 0\n57896044618658097711785492504343953926634992332820282019728792003956564819967 57896044618658097711785492504343953926634992332820282019728792003956564819967 57896044618658097711785492504343953926634992332820282019728792003956564819967 57896044618658097711785492504343953926634992332820282019728792003956564819967 57896044618658097711785492504343953926634992332820282019728792003956564819967 0 0\n1 1 1 1 1 0 0\n-2 -1 -1 -2 -1 -1 57896044618658097711785492504343953926634992332820282019728792003956564819966\n1428571428571428571428571428571428571428571428571428571428571428571429 1428571428571428571428571428571428571428571428571428571428571428571429 1428571428571428571428571428571428571428571428571428571428571428571429 1428571428571428571428571428571428571428571428571428571428571428571429 1428571428571428571428571428571428571428571428571428571428571428571429 0 0\n-1000000000000000000000000000000000000000000000000000000000000000000001 -1000000000000000000000000000000000000000000000000000000000000000000000 -1000000000000000000000000000000000000000000000000000000000000000000000 -1000000000000000000000000000000000000000000000000000000000000000000001 -1000000000000000000000000000000000000000000000000000000000000000000000 -5 5\n-1000000000000000000000000000000000000000000000000000000000000000000001 -1000000000000000000000000000000000000000000000000000000000000000000000 -1000000000000000000000000000000000000000000000000000000000000000000000 -1000000000000000000000000000000000000000000000000000000000000000000001 -1000000000000000000000000000000000000000000000000000000000000000000000 5 -5\n-4 -3 -3 -4 -4 -1 1\n0 1 0 1 0 7 7\n-3 -2 -2 -3 -2 -3 803469022129495137770981046170581301261101496891396417650685\n-5316911983139663491615228241121378304 -5316911983139663491615228241121378303 -5316911983139663491615228241121378303 -5316911983139663491615228241121378304 -5316911983139663491615228241121378304 334965454937798799971759379190646833153 -5316911983139663491615228241121378304\n340282366920938463463374607431768186766 340282366920938463463374607431768186767 340282366920938463463374607431768186766 340282366920938463463374607431768186767 340282366920938463463374607431768186766 304798049 304798049\n-56168577683040993995440550668 -56168577683040993995440550667 -56168577683040993995440550667 -56168577683040993995440550668 -56168577683040993995440550667 -161988972280865517415479068576722256860024685317 353388548451145813620982061188899015842082836684\n426567680853906475753701362149 426567680853906475753701362150 426567680853906475753701362149 426567680853906475753701362150 426567680853906475753701362150 499121493152848315677844694834521268545124 499121493152848315677844694834521268545124\n426567680853906475753701362149 426567680853906475753701362150 426567680853906475753701362149 426567680853906475753701362150 426567680853906475753701362150 -499121493152848315677844694834521268545124 -499121493152848315677844694834521268545124\n".to_string()));
}

/// A program whose `main` stops with this code, on both engines.
fn stops(body: &str) -> Vec<&'static str> {
    let src = format!(
        "{LIMITS}procedure work(a__count_i range MIN__COUNT_I .. MAX__COUNT_I, b__count_i range MIN__COUNT_I .. MAX__COUNT_I) {{
{body}
    return;
}} end work;

procedure main(void) {{
    work(MAX__COUNT_I, -1__count_i);
    work(MIN__COUNT_I, 0);
    return;
}} end main;
"
    );
    run(&src).expect_err("it stops")
}

#[test]
fn every_operator_stops_where_256_bits_overflow() {
    let line = |e: &str| {
        format!("    constant R__COUNT_I := {e};\n    write_output(\"{{R__COUNT_I}}\\n\");")
    };
    assert_eq!(stops(&line("a__count_i + 1__count_i")), ["L1009"]);
    assert_eq!(stops(&line("a__count_i - b__count_i")), ["L1009"]);
    assert_eq!(stops(&line("a__count_i * 2__count_i")), ["L1009"]);
    assert_eq!(stops(&line("a__count_i * a__count_i")), ["L1009"]);
    assert_eq!(
        stops(&line("-(a__count_i + b__count_i) - 2__count_i")),
        ["L1009"]
    );
    let second = |e: &str| {
        format!("    start context_a if b__count_i == 0 {{\n        constant R__COUNT_I := {e};\n        write_output(\"{{R__COUNT_I}}\\n\");\n        leave context_a;\n    }} end context_a;")
    };
    assert_eq!(stops(&second("-a__count_i")), ["L1009"]);
    assert_eq!(stops(&second("absolute_value(a__count_i)")), ["L1009"]);
    assert_eq!(
        stops(&second("(a__count_i / -1__count_i).round_toward_zero()")),
        ["L1009"]
    );
    assert_eq!(
        stops(&line(
            "(1__count_i / (b__count_i + 1__count_i)).round_toward_zero()"
        )),
        ["L1002"]
    );
    assert_eq!(
        stops(&line("a__count_i mod (b__count_i + 1__count_i)")),
        ["L1002"]
    );
    // `MIN rem -1` and `MIN mod -1` are 0.
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable m__count_i range MIN__COUNT_I .. MAX__COUNT_I := MIN__COUNT_I;
    variable d__count_i range -1__count_i .. 1__count_i := -1__count_i;
    constant R__COUNT_I := m__count_i rem d__count_i;
    constant S__COUNT_I := m__count_i mod d__count_i;
    write_output(\"{{R__COUNT_I}} {{S__COUNT_I}}\\n\");
    return;
}} end main;
"
    );
    assert_eq!(run(&src), Ok("0 0\n".to_string()));
}

#[test]
fn powers_products_factorials_and_parsing_in_256_bits() {
    // 2^200, (2^127)^2 = 2^254, a product of two 97-bit numbers (2^96 +
    // 11_945 and 2^96 - 7_189, 193 bits), 50!, a 70-digit number parsed into a 256-bit name and divided,
    // and the comparisons of 256-bit numbers with 128-bit and 64-bit ones.
    let src = format!(
        "{LIMITS}function factorial__count_i(n__count_i range 0 .. 57__count_i) range 1__count_i .. MAX__COUNT_I {{
    variable product__count_i range 1__count_i .. MAX__COUNT_I := 1__count_i;
    variable k__count_i range 1__count_i .. 58__count_i := 1__count_i;
    start loop_k if k__count_i <= n__count_i {{
        product__count_i := product__count_i * k__count_i;
        k__count_i := k__count_i + 1__count_i;
        restart loop_k;
    }} end loop_k;
    return product__count_i;
}} end factorial__count_i;

procedure main(void) {{
    variable two__count_i range 0 .. MAX__COUNT_I := 1__count_i;
    variable i__count_i range 0 .. 200__count_i := 0;
    variable h__count_i range 0 .. MAX__COUNT_I := 85_070_591_730_234_615_865_843_651_857_942_052_864__count_i;
    variable square__count_i range 0 .. MAX__COUNT_I := 0;
    variable a__count_i range 0 .. MAX__COUNT_I := 79_228_162_514_264_337_593_543_962_281__count_i;
    variable b__count_i range 0 .. MAX__COUNT_I := 79_228_162_514_264_337_593_543_943_147__count_i;
    variable product__count_i range 0 .. MAX__COUNT_I := 0;
    variable p__count_i_n range MIN__COUNT_I .. MAX__COUNT_I := \"9999999999999999999999999999999999999999999999999999999999999999999999 and more\".parse_integer();
    variable third__count_i range MIN__COUNT_I .. MAX__COUNT_I := 0;
    variable small__count_i range -5__count_i .. 5__count_i := 3__count_i;
    start loop_double if i__count_i < 200__count_i {{
        two__count_i := two__count_i * 2__count_i;
        i__count_i := i__count_i + 1__count_i;
        restart loop_double;
    }} end loop_double;
    h__count_i := h__count_i + h__count_i;
    square__count_i := h__count_i * h__count_i;
    product__count_i := a__count_i * b__count_i;
    write_output(\"{{two__count_i}}\\n{{square__count_i}}\\n{{product__count_i}}\\n{{factorial__count_i(50__count_i)}}\\n\");
    return if p__count_i_n is null;
    third__count_i := (p__count_i_n / 3__count_i).round_toward_zero();
    write_output(\"{{p__count_i_n}} {{third__count_i}}\\n\");
    start context_c0 if square__count_i > h__count_i {{
        write_output(\"0\");
        leave context_c0;
    }} end context_c0;
    start context_c1 if h__count_i < square__count_i {{
        write_output(\"1\");
        leave context_c1;
    }} end context_c1;
    start context_c2 if small__count_i < square__count_i {{
        write_output(\"2\");
        leave context_c2;
    }} end context_c2;
    start context_c3 if square__count_i != h__count_i {{
        write_output(\"3\");
        leave context_c3;
    }} end context_c3;
    start context_c4 if -square__count_i <= small__count_i {{
        write_output(\"4\");
        leave context_c4;
    }} end context_c4;
    start context_c5 if square__count_i >= two__count_i {{
        write_output(\"5\");
        leave context_c5;
    }} end context_c5;
    start context_c6 if square__count_i == h__count_i {{
        write_output(\"6\");
        leave context_c6;
    }} end context_c6;
    start context_c7 if small__count_i > square__count_i {{
        write_output(\"7\");
        leave context_c7;
    }} end context_c7;
    write_output(\"\\n\");
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    assert_eq!(
        run(&src),
        Ok("1606938044258990275541962092341162602522202993782792835301376
28948022309329048855892746252171976963317496166410141009864396001978282409984
6277101735386680763835789800016807333943545039358976438307
30414093201713378043612608166064768844377641568960512000000000000
9999999999999999999999999999999999999999999999999999999999999999999999 3333333333333333333333333333333333333333333333333333333333333333333333
012345
"
        .to_string())
    );
}

#[test]
fn a_range_question_mark_local_takes_256_bits_from_a_cube() {
    // The example of LN-1940: the cube of a number near 2^64 is
    // calculated past 128 bits, so the local holds 256 and the whole
    // calculation is done in 256 bits (LN-1570, LN-1572).
    let src = "procedure cube(p__count_i range 0 .. 18_446_744_073_709_551_616__count_i) {
    variable q__count_i range ? := p__count_i * p__count_i * p__count_i;
    write_output(\"{q__count_i}\\n\");
    return;
} end cube;

procedure main(void) {
    cube(18_446_744_073_709_551_615__count_i);
    cube(18_446_744_073_709_551_616__count_i);
    return;
} end main;
";
    assert!(diags(src).is_empty(), "{:#?}", diags(src));
    assert_eq!(
        run(src),
        Ok("6277101735386680762814942322444851025767571854389858533375
6277101735386680763835789423207666416102355444464034512896
"
        .to_string())
    );
}

#[test]
fn a_256_bit_number_narrows_only_where_a_narrower_range_is_checked() {
    // Into a 128-bit range and a 64-bit one: checked in 256 bits, then
    // narrowed; one too large stops (L1020) with its value in the message,
    // on both engines. A 128-bit number widens where 256 bits are held.
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable big__count_i range MIN__COUNT_I .. MAX__COUNT_I := 1_000__count_i;
    variable wide__count_i range -LARGE__COUNT_I .. LARGE__COUNT_I := 0;
    variable n__count_i range 0 .. 1_000__count_i := 0;
    wide__count_i := big__count_i * 1_000_000_000_000_000_000_000_000_000_000__count_i;
    n__count_i := big__count_i;
    big__count_i := wide__count_i * LARGE__COUNT_I;
    write_output(\"{{wide__count_i}} {{n__count_i}} {{big__count_i}}\\n\");
    big__count_i := wide__count_i;
    big__count_i := big__count_i * 1_000_000_000__count_i;
    wide__count_i := big__count_i;
    return;
}} end main;
"
    );
    assert!(diags(&src).is_empty(), "{:#?}", diags(&src));
    let (out, r) = crate::tests::run_shown(&[], &src, "main", ".".into());
    assert_eq!(
        out,
        "1000000000000000000000000000000000 1000 170141183460469231731687303715884105727000000000000000000000000000000000\n"
    );
    let d = r.expect_err("it stops");
    assert_eq!(d[0].code, "L1020");
    assert!(
        d[0].message.starts_with(
            "1000000000000000000000000000000000000000000 is outside the range -170141183460469231731687303715884105727 to 170141183460469231731687303715884105727"
        ),
        "{}",
        d[0].message
    );
    // Where only 64 bits will do, a 256-bit number is L0866.
    let index = format!(
        "{LIMITS}procedure main(void) {{
    variable big__count_i range 0 .. MAX__COUNT_I := 1__count_i;
    variable xs__count_i[3__count_i] range 0 .. 9__count_i := {{ all := 0 }};
    xs__count_i[first + big__count_i] := 1__count_i;
    return;
}} end main;
"
    );
    assert_eq!(codes(&index), vec!["L0866"]);
    assert!(
        diags(&index)[0].message.contains("256-bit whole number"),
        "{}",
        diags(&index)[0].message
    );
}

#[test]
fn arrays_records_collections_and_nullable_ones_hold_256_bits() {
    let recipe = vec![Recipe {
        file: "huge.recipe".into(),
        source: "record vault {
    cents__count_i range 0 .. 57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967__count_i;
    id__count_i range 0 .. 99__count_i;
}
"
        .into(),
    }];
    let src = format!(
        "{LIMITS}constant BIG__COUNT_I := 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000__count_i;

function twice__count_i(x__count_i range 0 .. BIG__COUNT_I) range 0 .. MAX__COUNT_I {{
    return x__count_i + x__count_i;
}} end twice__count_i;

function richer__vault(a__vault, b__vault) {{
    return a__vault if a__vault.cents__count_i >= b__vault.cents__count_i;
    return b__vault;
}} end richer__vault;

procedure main(void) {{
    variable xs__count_i[3__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{ all := 0 }};
    variable s__count_i_set[8__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{}};
    variable m__count_i_to_count_i_map[4__count_i] range MIN__COUNT_I .. MAX__COUNT_I := {{}};
    variable n__count_i_n range MIN__COUNT_I .. MAX__COUNT_I := null;
    variable acc__vault := vault {{
        cents__count_i := BIG__COUNT_I,
        id__count_i := 7__count_i,
    }};
    variable other__vault := vault {{
        cents__count_i := LARGE__COUNT_I,
        id__count_i := 8__count_i,
    }};
    variable top__vault := richer__vault(acc__vault, other__vault);
    xs__count_i[first + 1__count_i] := twice__count_i(BIG__COUNT_I);
    xs__count_i[first] := -5__count_i;
    xs__count_i[last] := MIN__COUNT_I;
    s__count_i_set := s__count_i_set.add(BIG__COUNT_I);
    s__count_i_set := s__count_i_set.add(-BIG__COUNT_I);
    s__count_i_set := s__count_i_set.add(3__count_i);
    s__count_i_set := s__count_i_set.add(MAX__COUNT_I);
    s__count_i_set := s__count_i_set.add(MIN__COUNT_I);
    s__count_i_set := s__count_i_set.add(LARGE__COUNT_I);
    s__count_i_set := s__count_i_set.add(-1__count_i);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(BIG__COUNT_I, MIN__COUNT_I);
    m__count_i_to_count_i_map := m__count_i_to_count_i_map.add(-1__count_i, 4__count_i);
    acc__vault.cents__count_i := acc__vault.cents__count_i * 2__count_i;
    write_output(\"{{xs__count_i[first]}} {{xs__count_i[first + 1__count_i]}} {{xs__count_i[last]}} {{n__count_i_n}}\\n\");
    n__count_i_n := MAX__COUNT_I;
    write_output(\"{{n__count_i_n}}\\n\");
    start loop_each for v__count_i in s__count_i_set {{
        write_output(\"{{v__count_i}}\\n\");
        restart loop_each;
    }} end loop_each;
    start loop_keys for k__count_i in m__count_i_to_count_i_map {{
        constant V__COUNT_I_N := m__count_i_to_count_i_map[k__count_i];
        restart loop_keys if V__COUNT_I_N is null;
        write_output(\"{{k__count_i}} {{V__COUNT_I_N}}\\n\");
        restart loop_keys;
    }} end loop_keys;
    write_output(\"{{top__vault.id__count_i}} {{acc__vault.cents__count_i}}\\n\");
    start context_same if acc__vault != other__vault {{
        write_output(\"different\\n\");
        leave context_same;
    }} end context_same;
    return;
}} end main;
"
    );
    let d = crate::front_end_with(&src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, &src, "main", ".".into()),
        Ok("-5 2000000000000000000000000000000000000000000000000 -57896044618658097711785492504343953926634992332820282019728792003956564819968 null
57896044618658097711785492504343953926634992332820282019728792003956564819967
-57896044618658097711785492504343953926634992332820282019728792003956564819968
-1000000000000000000000000000000000000000000000000
-1
3
170141183460469231731687303715884105727
1000000000000000000000000000000000000000000000000
57896044618658097711785492504343953926634992332820282019728792003956564819967
-1 4
1000000000000000000000000000000000000000000000000 -57896044618658097711785492504343953926634992332820282019728792003956564819968
7 2000000000000000000000000000000000000000000000000
different
"
            .to_string())
    );
}

#[test]
fn parse_integer_stored_into_256_bits_parses_256_bits() {
    // LN-1571 (a): the destination decides the width. The extremes parse;
    // one beyond either is null, as is no digit at all.
    let cases = [
        ("57896044618658097711785492504343953926634992332820282019728792003956564819967", "57896044618658097711785492504343953926634992332820282019728792003956564819967"),
        ("-57896044618658097711785492504343953926634992332820282019728792003956564819968", "-57896044618658097711785492504343953926634992332820282019728792003956564819968"),
        ("57896044618658097711785492504343953926634992332820282019728792003956564819968", "null"),
        ("-57896044618658097711785492504343953926634992332820282019728792003956564819969", "null"),
        ("+000000000000000000000000000000000000000000000000000000000000000000000000000000000000000012", "12"),
        ("170141183460469231731687303715884105728", "170141183460469231731687303715884105728"),
        ("x1", "null"),
    ];
    let mut decls = String::new();
    let mut body = String::new();
    let mut out = String::new();
    let letter = |k: usize| (b'a' + k as u8) as char;
    for (k, (text, want)) in cases.iter().enumerate() {
        let l = letter(k);
        decls.push_str(&format!(
            "    variable n{l}__count_i_n range MIN__COUNT_I .. MAX__COUNT_I := \"{text}\".parse_integer();\n"
        ));
        body.push_str(&format!(
            "    start context_{l} on n{l}__count_i_n {{\n        null {{\n            write_output(\"null\\n\");\n            leave context_{l};\n        }}\n        not null {{\n            write_output(\"{{n{l}__count_i_n}}\\n\");\n            leave context_{l};\n        }}\n    }} end context_{l};\n"
        ));
        out.push_str(want);
        out.push('\n');
    }
    let src = format!("{LIMITS}procedure main(void) {{\n{decls}{body}    return;\n}} end main;\n");
    assert_eq!(run(&src), Ok(out));
}

#[test]
fn to_float_of_a_256_bit_number_rounds_once_to_nearest_even() {
    // Ties at 2^200 (whose step is 2^148): 2^200 + 2^147 rounds down to
    // the even 2^200, one more up, 2^200 + 3 * 2^147 up to the even one;
    // and the extremes, 2^255 - 1 rounding to 2^255.
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable n0__count_i range MIN__COUNT_I .. MAX__COUNT_I := 57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967__count_i;
    variable n1__count_i range MIN__COUNT_I .. MAX__COUNT_I := -57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_968__count_i;
    variable n2__count_i range MIN__COUNT_I .. MAX__COUNT_I := 1_606_938_044_258_990_453_947_923_680_586_147_734_807_949_174_969_684_883_144_704__count_i;
    variable n3__count_i range MIN__COUNT_I .. MAX__COUNT_I := 1_606_938_044_258_990_453_947_923_680_586_147_734_807_949_174_969_684_883_144_705__count_i;
    variable n4__count_i range MIN__COUNT_I .. MAX__COUNT_I := 1_606_938_044_258_990_810_759_846_857_076_117_999_379_441_537_343_468_978_831_360__count_i;
    variable n5__count_i range MIN__COUNT_I .. MAX__COUNT_I := -21_847_450_052_839_212_624_230_656_502_990_235_142_567_050_104_912_751_880_812_823_948_662_932_355_201__count_i;
    variable n6__count_i range MIN__COUNT_I .. MAX__COUNT_I := 340_282_366_920_938_463_463_374_607_431_768_211_457__count_i;
    variable n7__count_i range MIN__COUNT_I .. MAX__COUNT_I := -1_361_129_467_683_754_004_969_225_881_555_719_684_097__count_i;
    write_output(\"{{to_float(n0__count_i):exact}}\\n\");
    write_output(\"{{to_float(n1__count_i):exact}}\\n\");
    write_output(\"{{to_float(n2__count_i):exact}}\\n\");
    write_output(\"{{to_float(n3__count_i):exact}}\\n\");
    write_output(\"{{to_float(n4__count_i):exact}}\\n\");
    write_output(\"{{to_float(n5__count_i):exact}}\\n\");
    write_output(\"{{to_float(n6__count_i):exact}}\\n\");
    write_output(\"{{to_float(n7__count_i):exact}}\\n\");
    return;
}} end main;
"
    );
    assert!(
        crate::front_end_formats(&src, &[], &crate::tests::exact_format())
            .1
            .is_empty()
    );
    assert_eq!(
        crate::tests::run_in_formats(&[], &crate::tests::exact_format(), &src),
        Ok("57896044618658097711785492504343953926634992332820282019728792003956564819968.0\n-57896044618658097711785492504343953926634992332820282019728792003956564819968.0\n1606938044258990275541962092341162602522202993782792835301376.0\n1606938044258990632353885268831132867093695356156576930988032.0\n1606938044258990989165808445321103131665187718530361026674688.0\n-21847450052839211367527126369139247687795838803023901372790198065538019622912.0\n340282366920938463463374607431768211456.0\n-1361129467683754156084953333384366522368.0\n".to_string()));
    // Only binary64 is near enough: a binary32 place for one is L0866.
    let units = vec![Recipe {
        file: "units.recipe".into(),
        source: "unit volts float 32;\n".into(),
    }];
    let single = format!(
        "{LIMITS}procedure main(void) {{
    variable big__volts_i range 0 .. 57_896_044_618_658_097_711_785_492_504_343_953_926_634_992_332_820_282_019_728_792_003_956_564_819_967__volts_i := 1__volts_i;
    variable f__volts_f := 0.0__volts_f;
    f__volts_f := to_float(big__volts_i);
    write_output(\"{{f__volts_f:exact}}\\n\");
    return;
}} end main;
"
    );
    let d = crate::front_end_formats(&single, &units, &crate::tests::exact_format()).1;
    assert_eq!(
        d.iter().map(|d| d.code).collect::<Vec<_>>(),
        vec!["L0866"],
        "{d:#?}"
    );
}

#[test]
fn a_256_bit_unit_conversion_is_exact_inside() {
    // `(x * num + add) / den` exact inside (its product here passes 256
    // bits) and rounded as written; the expected values are Python's
    // `fractions`.
    let recipe = vec![Recipe {
        file: "units.recipe".into(),
        source: "unit metres;\nunit feet equals 381/1_250 * metres;\n".into(),
    }];
    let src = "procedure main(void) {
    variable a__metres_i range ? := 1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_007__metres_i;
    variable c__metres_i range ? := -1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_007__metres_i;
    variable b0__feet_i range ? := 0;
    variable b1__feet_i range ? := 0;
    variable b2__feet_i range ? := 0;
    variable b3__feet_i range ? := 0;
    variable b4__feet_i range ? := 0;
    b0__feet_i := a__metres_i.round_toward_negative();
    b1__feet_i := a__metres_i.round_toward_positive();
    b2__feet_i := a__metres_i.round_toward_zero();
    b3__feet_i := a__metres_i.round_away_from_zero();
    b4__feet_i := a__metres_i.round_nearest_even();
    write_output(\"{b0__feet_i} {b1__feet_i} {b2__feet_i} {b3__feet_i} {b4__feet_i}\\n\");
    b0__feet_i := c__metres_i.round_toward_negative();
    b1__feet_i := c__metres_i.round_toward_positive();
    b2__feet_i := c__metres_i.round_toward_zero();
    b3__feet_i := c__metres_i.round_away_from_zero();
    b4__feet_i := c__metres_i.round_nearest_even();
    write_output(\"{b0__feet_i} {b1__feet_i} {b2__feet_i} {b3__feet_i} {b4__feet_i}\\n\");
    return;
} end main;
";
    let d = crate::front_end_with(src, &recipe).1;
    assert!(d.is_empty(), "{d:#?}");
    assert_eq!(
        run_in(&recipe, src, "main", ".".into()),
        Ok("3280839895013123359580052493438320209973753280839895013123359580052493438343 3280839895013123359580052493438320209973753280839895013123359580052493438344 3280839895013123359580052493438320209973753280839895013123359580052493438343 3280839895013123359580052493438320209973753280839895013123359580052493438344 3280839895013123359580052493438320209973753280839895013123359580052493438343\n-3280839895013123359580052493438320209973753280839895013123359580052493438344 -3280839895013123359580052493438320209973753280839895013123359580052493438343 -3280839895013123359580052493438320209973753280839895013123359580052493438343 -3280839895013123359580052493438320209973753280839895013123359580052493438344 -3280839895013123359580052493438320209973753280839895013123359580052493438343\n".to_string())
    );
}

#[test]
fn a_range_beyond_256_bits_is_l0723_and_says_the_widest() {
    // A declared range whose bound is calculated past 256 bits, and a
    // `range ?` local whose calculated range passes it.
    let src = format!(
        "{LIMITS}procedure main(void) {{
    variable a__count_i range 0 .. MAX__COUNT_I := 1__count_i;
    variable b__count_i range ? := a__count_i * a__count_i;
    write_output(\"{{b__count_i}}\\n\");
    return;
}} end main;
"
    );
    let d = diags(&src);
    assert_eq!(codes(&src), vec!["L0723"], "{d:#?}");
    assert!(
        d[0].message.contains("wider than 256 bits"),
        "{}",
        d[0].message
    );
}
