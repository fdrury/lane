//! Bit encodings of records (LN-207, LN-273 to LN-279): `encoding
//! wheel_speed chassis_can { byte[8], LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,
//! ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING, speed__count_i := bits[first +
//! 3 .. first + 14], unused := bits[first + 15 .. last], }` in a recipe, and the
//! built-ins `encoded(value, boundary)` and `decoded(frame, boundary)`.
//!
//! **Checks** (`check`), all when compiling, each with its code: the frame
//! lines (L0890), where each field's bits are (L0891: inside the frame, no
//! bit claimed twice, every bit a field's or `unused`), every field once
//! (L0893), and each field's values against its bits (L0892: a value
//! always fits, and every raw value decodes, LN-276).
//!
//! **Positions.** A frame is a run of bits numbered from `first` by the
//! encoding's bit numbering: position p is in byte p / 8, at bit p mod 8
//! counted from the byte's least significant bit
//! (`ZERO_IS_LEAST_SIGNIFICANT`) or from its most significant
//! (`ZERO_IS_MOST_SIGNIFICANT`). The byte order says which end of a
//! field's run is its most significant bit: the first position with
//! `MOST_SIGNIFICANT_FIRST`, the last with `LEAST_SIGNIFICANT_FIRST`. The
//! two matching pairs are Intel and Motorola order; all four are allowed
//! (LN-274), and the two mixed ones warn (L0321, LN-910).
//!
//! **What runs** (`expand`). Each call is replaced, before anything else
//! checks the program, by a call to a Lane function the compiler writes
//! here, from text: whole-number arithmetic on `to_count` of each byte the
//! field touches, `if` arms for a choice's codes and for two's complement,
//! and a record literal (or a `byte` array) at the end. So the checker,
//! the ranges, the VM, and native code all see ordinary Lane, and the
//! engines agree by construction. Each call gets its own function, every
//! token at the call's span, so whatever it reports (a frame of the wrong
//! length, L1013) points at the call.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::ast::*;
use crate::diag::Diagnostic;
use crate::lexer;
use crate::names;
use crate::parser;
use crate::span::Span;
use crate::walk::{self, VisitMut};

/// The byte orders (`byte_order`), lowercased: least significant first,
/// then most significant first.
pub const BYTE_ORDERS: [&str; 2] = [
    "least_significant_first__byte_order",
    "most_significant_first__byte_order",
];

/// The bit numberings (`bit_numbering`), lowercased: bit 0 is the least
/// significant of its byte, then the most significant.
pub const BIT_NUMBERINGS: [&str; 2] = [
    "zero_is_least_significant__bit_numbering",
    "zero_is_most_significant__bit_numbering",
];

/// Two's complement, written after a signed field's place (LN-277).
pub const TWOS_COMPLEMENT: &str = "twos_complement__signedness";
/// What a field line without a signedness means; never written.
pub const UNSIGNED: &str = "unsigned__signedness";

/// The largest frame: 65_536 bytes, the size of a read's data.
pub const MAX_FRAME_BYTES: i128 = 65_536;
/// The widest whole number a field holds: its raw values, and the powers
/// of two that pick them apart, stay well inside 64-bit whole numbers.
pub const MAX_WHOLE_BITS: u32 = 62;
/// The widest choice field: every raw value is listed when it is checked.
pub const MAX_CHOICE_BITS: u32 = 16;

/// A checked bit layout: a record's encoding at one boundary.
#[derive(Debug, Clone)]
pub struct Layout {
    /// The boundary and the record, as written.
    pub boundary: String,
    pub record: String,
    pub bytes: u32,
    /// `MOST_SIGNIFICANT_FIRST__BYTE_ORDER`.
    pub msb_first: bool,
    /// `ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING`.
    pub zero_is_msb: bool,
    /// Every field of the record, in the record's order.
    pub fields: Vec<Plan>,
}

/// Where one field is, and what its raw value means.
#[derive(Debug, Clone)]
pub struct Plan {
    /// The field's name, as written in the record.
    pub field: String,
    pub start: u32,
    pub width: u32,
    pub kind: Kind,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Flag,
    Byte,
    /// `bits8`, `bits16`, or `bits32`.
    Bits(u32),
    /// A whole number in `unit` (lowercased, without `_i`), stored with
    /// two's complement or not, and moved by `offset`.
    Whole {
        unit: String,
        signed: bool,
        offset: i128,
        low: i128,
        high: i128,
    },
    /// A choice: its unit in the field's name (`wheel_direction_n`), and
    /// each raw code with the member it decodes to (`None`: `null`).
    Choice {
        unit: String,
        nullable: bool,
        codes: Vec<(Option<String>, i128)>,
    },
}

/// One stretch of a field inside one byte: value bits `shift ..
/// shift + count` are byte `byte`'s bits `low .. low + count`, counted
/// from the byte's least significant bit, in the same direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Chunk {
    pub byte: u32,
    pub low: u32,
    pub count: u32,
    pub shift: u32,
}

impl Layout {
    /// Where position `p` is: its byte, and its bit counted from the
    /// byte's least significant bit.
    pub fn locate(&self, p: u32) -> (u32, u32) {
        let bit = p % 8;
        (p / 8, if self.zero_is_msb { 7 - bit } else { bit })
    }

    /// The field's value bits, least significant first, as stretches of
    /// bytes. In the two matching pairs a field crossing no byte is one
    /// stretch; in the mixed pairs each bit is its own.
    pub fn chunks(&self, plan: &Plan) -> Vec<Chunk> {
        let mut out: Vec<Chunk> = Vec::new();
        for k in 0..plan.width {
            let p = if self.msb_first {
                plan.start + plan.width - 1 - k
            } else {
                plan.start + k
            };
            let (byte, bit) = self.locate(p);
            match out.last_mut() {
                Some(c) if c.byte == byte && c.low + c.count == bit => c.count += 1,
                _ => out.push(Chunk {
                    byte,
                    low: bit,
                    count: 1,
                    shift: k,
                }),
            }
        }
        out
    }
}

/// The layouts of a program: by (boundary, record), lowercased; `None`
/// when the encoding has errors (already reported), so its calls are left
/// alone and nothing follows from them.
pub type Layouts = HashMap<(String, String), Option<Layout>>;

/// Check every record's bit encoding in `items`.
pub fn check(items: &[Item]) -> (Layouts, Vec<Diagnostic>) {
    let mut records: HashMap<&str, &RecordDecl> = HashMap::new();
    let mut choices: HashMap<&str, &ChoiceDecl> = HashMap::new();
    let mut readings: HashSet<&str> = HashSet::new();
    let mut choice_encodings: HashMap<(String, String), &EncodingDecl> = HashMap::new();
    for item in items {
        match item {
            Item::Record(r) => {
                records.entry(&r.name.norm).or_insert(r);
            }
            Item::Choice(c) => {
                choices.entry(&c.name.norm).or_insert(c);
            }
            Item::Unit(u) if u.reading_of.is_some() => {
                readings.insert(&u.name.norm);
            }
            _ => {}
        }
    }
    for item in items {
        if let Item::Encoding(e) = item {
            if choices.contains_key(e.of.norm.as_str()) {
                choice_encodings
                    .entry((e.target.norm.clone(), e.of.norm.clone()))
                    .or_insert(e);
            }
        }
    }
    let cx = Context {
        choices: &choices,
        readings: &readings,
        choice_encodings: &choice_encodings,
    };
    let mut layouts = Layouts::new();
    let mut diags = Vec::new();
    for item in items {
        let Item::Encoding(e) = item else { continue };
        let Some(record) = records.get(e.of.norm.as_str()) else {
            continue;
        };
        let key = (e.target.norm.clone(), e.of.norm.clone());
        // A second encoding at one boundary is L0836 (`check.rs`).
        if layouts.contains_key(&key) || e.target.norm == crate::start::EXIT_CODE {
            continue;
        }
        let start = diags.len();
        let layout = cx.layout(e, record, &mut diags);
        for d in &mut diags[start..] {
            d.file = e.file.clone();
        }
        layouts.insert(key, layout);
    }
    (layouts, diags)
}

struct Context<'a> {
    choices: &'a HashMap<&'a str, &'a ChoiceDecl>,
    readings: &'a HashSet<&'a str>,
    choice_encodings: &'a HashMap<(String, String), &'a EncodingDecl>,
}

/// L0321, a warning (LN-910): a byte order and a bit numbering that don't
/// match, while a field is wider than one bit. Most significant first
/// with bit 0 the least significant (or the reverse) puts a field's bits
/// in the opposite order to its byte's own, so every byte it touches reads
/// reversed. Buses pair them: Intel (little-endian) is
/// `LEAST_SIGNIFICANT_FIRST` with `ZERO_IS_LEAST_SIGNIFICANT`, Motorola
/// (big-endian, a DBC file's `@0`) is `MOST_SIGNIFICANT_FIRST` with
/// `ZERO_IS_MOST_SIGNIFICANT`. Still allowed (LN-274): a warning says so.
fn unusual_pairing(
    e: &EncodingDecl,
    msb_first: bool,
    zero_is_msb: bool,
    fields: &[Plan],
) -> Option<Diagnostic> {
    if msb_first == zero_is_msb {
        return None;
    }
    let wide = fields.iter().find(|f| f.width > 1)?;
    let numbering = e
        .frame
        .iter()
        .find(|w| BIT_NUMBERINGS.contains(&w.name.norm.as_str()))?;
    let (order, bit0, usual, family) = if msb_first {
        (
            "MOST_SIGNIFICANT_FIRST__BYTE_ORDER",
            "ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING",
            "ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING",
            "big-endian (Motorola)",
        )
    } else {
        (
            "LEAST_SIGNIFICANT_FIRST__BYTE_ORDER",
            "ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING",
            "ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING",
            "little-endian (Intel)",
        )
    };
    Some(
        Diagnostic::warning(
            "L0321",
            numbering.name.span,
            format!(
                "`{order}` with `{bit0}` reverses the bits within each byte: `{}` ({} bits at position {}) reads its bits in the opposite order to its bytes'",
                wide.field, wide.width, wide.start
            ),
        )
        .with_help(format!(
            "a {family} frame pairs `{order}` with `{usual}`; positions then count from the first byte's {} bit, so move each field's `first + k` to match (`lane explain L0321` shows both conventions and a DBC file's numbering)",
            if msb_first { "most significant" } else { "least significant" }
        )),
    )
}

fn err(code: &'static str, span: Span, msg: String, help: String) -> Diagnostic {
    Diagnostic::error(code, span, msg).with_help(help)
}

/// Whether `a` is written before `b`.
fn before(a: Span, b: Span) -> bool {
    (a.line, a.col) < (b.line, b.col)
}

/// 2 to the `n`.
fn pow2(n: u32) -> i128 {
    1i128 << n
}

/// The value of a whole number written in a recipe's range: a literal,
/// perhaps after `-`.
fn literal_value(e: &Expr) -> Option<i128> {
    match &e.kind {
        ExprKind::Int(s) => s.replace('_', "").parse().ok(),
        ExprKind::Unary {
            op: UnOp::Neg,
            operand,
        } => literal_value(operand).map(|v| -v),
        _ => None,
    }
}

/// `bits[first + a .. first + b]` for the positions `a` to `b` (LN-010),
/// as Lane writes it.
fn place_text(start: u32, width: u32) -> String {
    let at = |k: u32| {
        if k == 0 {
            "first".to_string()
        } else {
            format!("first + {k}")
        }
    };
    if width == 1 {
        format!("bits[{}]", at(start))
    } else {
        format!("bits[{} .. {}]", at(start), at(start + width - 1))
    }
}

impl Context<'_> {
    fn layout(
        &self,
        e: &EncodingDecl,
        record: &RecordDecl,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<Layout> {
        let before_errors = diags.len();
        for m in &e.members {
            diags.push(err(
                "L0893",
                m.name.span,
                format!(
                    "`{} := ...` gives a choice's member its value, and `{}` is a record",
                    m.name.text, record.name.text
                ),
                "a record's encoding places each field: `speed__count_i := bits[first + 3 .. first + 14],`"
                    .into(),
            ));
        }
        for n in &e.nulls {
            diags.push(err(
                "L0893",
                n.span,
                "`null := ...` belongs to a choice's encoding".into(),
                format!(
                    "a code that means `null` is a line of the choice's own encoding at `{}`",
                    e.target.text
                ),
            ));
        }
        let (bytes, msb_first, zero_is_msb) = self.frame(e, record, diags)?;
        let total = bytes * 8;
        // Where each line's bits are (L0891).
        let mut runs: Vec<Option<(u32, u32)>> = Vec::new();
        for f in &e.fields {
            runs.push(self.run(f, total, zero_is_msb, diags));
        }
        let mut owner: Vec<Option<usize>> = vec![None; total as usize];
        let mut clashed: HashSet<(usize, usize)> = HashSet::new();
        for (i, run) in runs.iter().enumerate() {
            let Some((start, width)) = *run else { continue };
            for p in start..start + width {
                if let Some(j) = owner[p as usize] {
                    if clashed.insert((j, i)) {
                        diags.push(err(
                            "L0891",
                            e.fields[i].place.span,
                            format!(
                                "{} and {} (line {}) both claim position {p}",
                                line_name(&e.fields[i]),
                                line_name(&e.fields[j]),
                                e.fields[j].span.line
                            ),
                            "each bit belongs to one field or to `unused`: move one of them".into(),
                        ));
                    }
                } else {
                    owner[p as usize] = Some(i);
                }
            }
        }
        if runs.iter().all(|r| r.is_some()) {
            let mut gaps: Vec<(u32, u32)> = Vec::new();
            for p in 0..total {
                if owner[p as usize].is_none() {
                    match gaps.last_mut() {
                        Some((s, w)) if *s + *w == p => *w += 1,
                        _ => gaps.push((p, 1)),
                    }
                }
            }
            if !gaps.is_empty() {
                let shown: Vec<String> = gaps
                    .iter()
                    .take(3)
                    .map(|&(s, w)| format!("`unused := {},`", place_text(s, w)))
                    .collect();
                let more = if gaps.len() > 3 {
                    format!(" (and {} more)", gaps.len() - 3)
                } else {
                    String::new()
                };
                diags.push(err(
                    "L0891",
                    e.of.span,
                    format!(
                        "the `{}` encoding of `{}` leaves {} of its {total} bits to no field",
                        e.target.text,
                        record.name.text,
                        gaps.iter().map(|g| g.1).sum::<u32>()
                    ),
                    format!(
                        "every bit is a field's or `unused`, so nothing about the frame is guessed (LN-278): if they are unused, write {}{more}",
                        shown.join(", ")
                    ),
                ));
            }
        }
        // Every field once (L0893), and each field's values (L0892).
        let mut placed: HashMap<&str, (usize, Span)> = HashMap::new();
        for (i, f) in e.fields.iter().enumerate() {
            let Some(name) = &f.name else { continue };
            if let Some((_, first)) = placed.get(name.norm.as_str()) {
                diags.push(err(
                    "L0893",
                    name.span,
                    format!(
                        "`{}` is placed twice (first on line {})",
                        name.text, first.line
                    ),
                    "each field has one place: drop one line".into(),
                ));
                continue;
            }
            if !record.fields.iter().any(|r| r.name.norm == name.norm) {
                diags.push(err(
                    "L0893",
                    name.span,
                    format!("`{}` is not a field of `{}`", name.text, record.name.text),
                    format!(
                        "its fields are {}",
                        record
                            .fields
                            .iter()
                            .map(|r| format!("`{}`", r.name.text))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                ));
                continue;
            }
            placed.insert(&name.norm, (i, name.span));
        }
        let missing: Vec<String> = record
            .fields
            .iter()
            .filter(|r| !placed.contains_key(r.name.norm.as_str()))
            .map(|r| format!("`{}`", r.name.text))
            .collect();
        if !missing.is_empty() {
            diags.push(err(
                "L0893",
                e.of.span,
                format!(
                    "the `{}` encoding of `{}` must place every field: missing {}",
                    e.target.text,
                    record.name.text,
                    missing.join(", ")
                ),
                "give each field its line, `speed__count_i := bits[first + 3 .. first + 14],`: an encoding can't drop a field".into(),
            ));
        }
        let mut fields = Vec::new();
        for r in &record.fields {
            let Some(&(i, _)) = placed.get(r.name.norm.as_str()) else {
                continue;
            };
            let line = &e.fields[i];
            let Some((start, width)) = runs[i] else {
                continue;
            };
            if let Some(kind) = self.kind(e, r, line, width, diags) {
                fields.push(Plan {
                    field: r.name.text.clone(),
                    start,
                    width,
                    kind,
                });
            }
        }
        if diags.len() > before_errors || fields.len() != record.fields.len() {
            return None;
        }
        if let Some(w) = unusual_pairing(e, msb_first, zero_is_msb, &fields) {
            diags.push(w);
        }
        Some(Layout {
            boundary: e.target.text.clone(),
            record: record.name.text.clone(),
            bytes,
            msb_first,
            zero_is_msb,
            fields,
        })
    }

    /// The frame lines (L0890): `byte[N]`, a byte order, and a bit
    /// numbering, first and in that order. Gives (bytes, most significant
    /// byte first, bit 0 the most significant).
    fn frame(
        &self,
        e: &EncodingDecl,
        record: &RecordDecl,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<(u32, bool, bool)> {
        let mut shape: Option<u32> = None;
        let mut order: Option<(bool, Span)> = None;
        let mut numbering: Option<(bool, Span)> = None;
        let mut ok = true;
        for w in &e.frame {
            let n = w.name.norm.as_str();
            if let Some(k) = BYTE_ORDERS.iter().position(|o| *o == n) {
                if let Some((_, first)) = order {
                    diags.push(err(
                        "L0890",
                        w.name.span,
                        format!(
                            "the byte order is written twice (first on line {})",
                            first.line
                        ),
                        "a frame has one byte order: drop one line".into(),
                    ));
                    ok = false;
                } else {
                    order = Some((k == 1, w.name.span));
                }
                continue;
            }
            if let Some(k) = BIT_NUMBERINGS.iter().position(|o| *o == n) {
                if let Some((_, first)) = numbering {
                    diags.push(err(
                        "L0890",
                        w.name.span,
                        format!(
                            "the bit numbering is written twice (first on line {})",
                            first.line
                        ),
                        "a frame has one bit numbering: drop one line".into(),
                    ));
                    ok = false;
                } else {
                    numbering = Some((k == 1, w.name.span));
                }
                continue;
            }
            if n == "byte" {
                match w.size {
                    Some((Some(size), at)) if (1..=MAX_FRAME_BYTES).contains(&size) => {
                        if shape.is_some() {
                            diags.push(err(
                                "L0890",
                                w.name.span,
                                "the frame's shape is written twice".into(),
                                "a frame has one shape: drop one line".into(),
                            ));
                            ok = false;
                        }
                        shape = Some(size as u32);
                        let _ = at;
                    }
                    Some((_, at)) => {
                        diags.push(err(
                            "L0890",
                            at,
                            "a frame holds 1 to 65_536 bytes".into(),
                            "write its size in bytes: `byte[8]` for a classic CAN frame".into(),
                        ));
                        ok = false;
                    }
                    None => {
                        diags.push(err(
                            "L0890",
                            w.name.span,
                            "the frame's size is missing".into(),
                            "write it in brackets: `byte[8]`".into(),
                        ));
                        ok = false;
                    }
                }
                continue;
            }
            let (msg, help) = if matches!(n, "bits8" | "bits16" | "bits32" | "bits64") {
                (
                    format!("a frame that is one bit pattern (`{}`) isn't built yet (LN-645)", w.name.text),
                    format!(
                        "write the frame as bytes, `byte[{}]`, with its byte order and bit numbering",
                        n.trim_start_matches("bits").parse::<u32>().unwrap_or(32) / 8
                    ),
                )
            } else if w.size.is_some() {
                (
                    format!("a frame is bytes, not `{}`", w.name.text),
                    "write `byte[8]` for 8 bytes".to_string(),
                )
            } else if n == TWOS_COMPLEMENT || n == UNSIGNED {
                (
                    format!("`{}` belongs on a field's line, after its place", w.name.text),
                    "write it after the field's bits: `temperature__count_i := bits[first + 8 .. first + 15] TWOS_COMPLEMENT__SIGNEDNESS,`".to_string(),
                )
            } else {
                (
                    format!("`{}` is not a line of a bit encoding", w.name.text),
                    "a bit encoding starts with its shape (`byte[8]`), its byte order (`LEAST_SIGNIFICANT_FIRST__BYTE_ORDER` or `MOST_SIGNIFICANT_FIRST__BYTE_ORDER`), and its bit numbering (`ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING` or `ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING`); then each field, `name := bits[...]`".to_string(),
                )
            };
            diags.push(err("L0890", w.name.span, msg, help));
            ok = false;
        }
        let what = format!("the `{}` encoding of `{}`", e.target.text, record.name.text);
        if shape.is_none() && ok {
            diags.push(err(
                "L0890",
                e.of.span,
                format!("{what} doesn't say the frame's shape"),
                "start it with the frame's size in bytes: `byte[8],`".into(),
            ));
            ok = false;
        }
        if order.is_none() {
            diags.push(err(
                "L0890",
                e.of.span,
                format!("{what} doesn't say its byte order"),
                "write `LEAST_SIGNIFICANT_FIRST__BYTE_ORDER,` (Intel, little-endian) or `MOST_SIGNIFICANT_FIRST__BYTE_ORDER,` (Motorola, big-endian, network order) after its shape: Lane never assumes one (LN-274)".into(),
            ));
            ok = false;
        }
        if numbering.is_none() {
            diags.push(err(
                "L0890",
                e.of.span,
                format!("{what} doesn't say its bit numbering"),
                "write `ZERO_IS_LEAST_SIGNIFICANT__BIT_NUMBERING,` (bit 0 is each byte's least significant, as DBC and most datasheets count) or `ZERO_IS_MOST_SIGNIFICANT__BIT_NUMBERING,` (as RFC diagrams count) after its byte order (LN-274)".into(),
            ));
            ok = false;
        }
        // The first three lines: the shape, the byte order, the numbering.
        let in_order = ok
            && e.frame.len() == 3
            && e.frame[0].name.norm == "byte"
            && BYTE_ORDERS.contains(&e.frame[1].name.norm.as_str())
            && BIT_NUMBERINGS.contains(&e.frame[2].name.norm.as_str());
        if ok && !in_order {
            diags.push(err(
                "L0890",
                e.frame[0].name.span,
                "the frame's lines are out of order".into(),
                "a bit encoding's first three lines are its shape (`byte[8]`), its byte order, and its bit numbering, in that order".into(),
            ));
            ok = false;
        }
        if let (Some(last), Some(field)) = (e.frame.last(), e.fields.first()) {
            if before(field.span, last.name.span) && ok {
                diags.push(err(
                    "L0890",
                    last.name.span,
                    "the frame's lines come before its fields".into(),
                    "write the shape, the byte order, and the bit numbering first, so every position below is read in a numbering already stated".into(),
                ));
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        Some((shape?, order?.0, numbering?.0))
    }

    /// A line's run of positions (L0891): (start, width), inside a frame
    /// of `total` bits.
    fn run(
        &self,
        f: &PlacedField,
        total: u32,
        zero_is_msb: bool,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<(u32, u32)> {
        let place = &f.place;
        let total_i = total as i128;
        let start = if place.from_last {
            (total_i - 1).saturating_add(place.plus)
        } else {
            place.plus
        };
        let width = match place.end {
            None => 1,
            Some((from_last, plus)) => {
                let end = if from_last {
                    (total_i - 1).saturating_add(plus)
                } else {
                    plus
                };
                end.saturating_sub(start).saturating_add(1)
            }
        };
        if width < 1 && start >= 0 && start < total_i {
            diags.push(err(
                "L0891",
                place.span,
                "a field's run holds at least one bit".into(),
                "write its last bit after `..`, at or after its first: `bits[first + 3 .. first + 14]`".into(),
            ));
            return None;
        }
        if start < 0 || start >= total_i || start.saturating_add(width) > total_i {
            let numbering = if zero_is_msb {
                "ZERO_IS_MOST_SIGNIFICANT"
            } else {
                "ZERO_IS_LEAST_SIGNIFICANT"
            };
            let last = start.saturating_add(width.max(1)) - 1;
            diags.push(err(
                "L0891",
                place.span,
                format!(
                    "{} reaches past the frame: positions {start} to {last}, and a frame of {} bytes has positions 0 to {}",
                    line_name(f),
                    total / 8,
                    total - 1
                ),
                format!("positions count from `first`, bit 0 of byte 0 in `{numbering}` numbering; shorten the run or move it"),
            ));
            return None;
        }
        Some((start as u32, width as u32))
    }

    /// What a field's raw value means (L0892), checking its values against
    /// its bits.
    fn kind(
        &self,
        e: &EncodingDecl,
        r: &FieldDecl,
        line: &PlacedField,
        width: u32,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<Kind> {
        let name = &r.name;
        let at = line.place.span;
        let fail = |diags: &mut Vec<Diagnostic>, msg: String, help: String| {
            diags.push(err("L0892", at, msg, help));
            None
        };
        if !r.dims.is_empty() {
            return fail(
                diags,
                format!(
                    "`{}` is an array, and array fields can't be placed in bits yet (LN-646)",
                    name.text
                ),
                "place each value in a field of its own, for now".into(),
            );
        }
        let unit = names::unit(&name.norm).unwrap_or("");
        let signed = match &line.signedness {
            None => false,
            Some(s) if s.norm == TWOS_COMPLEMENT => true,
            Some(s) if s.norm == UNSIGNED => {
                diags.push(err(
                    "L0892",
                    s.span,
                    "`UNSIGNED__SIGNEDNESS` is what a line without a signedness means".into(),
                    "drop it: only two's complement is written (LN-277)".into(),
                ));
                return None;
            }
            Some(s) => {
                diags.push(err(
                    "L0892",
                    s.span,
                    format!("`{}` is not a signedness", s.text),
                    "a signed field is written with `TWOS_COMPLEMENT__SIGNEDNESS` after its place; an unsigned one with nothing".into(),
                ));
                return None;
            }
        };
        let offset = match line.offset {
            None => 0,
            Some((Some(v), _)) => v,
            Some((None, span)) => {
                diags.push(err(
                    "L0892",
                    span,
                    "the offset is too long".into(),
                    "an offset is a whole number of the field's unit".into(),
                ));
                return None;
            }
        };
        let whole = unit
            .rsplit_once('_')
            .filter(|(_, letter)| *letter == "i")
            .and_then(|_| names::number_unit(unit));
        if whole.is_none() && (signed || line.offset.is_some()) {
            return fail(
                diags,
                format!(
                    "a signedness or an offset belongs to a whole number, and `{}` isn't one",
                    name.text
                ),
                "drop it: only a whole number's raw value is signed or moved".into(),
            );
        }
        let exact = |diags: &mut Vec<Diagnostic>, bits: u32, what: &str| {
            if width == bits {
                return true;
            }
            diags.push(err(
                "L0892",
                at,
                format!(
                    "`{}` is {what}, which takes {bits} bit{}, and its run holds {width}",
                    name.text,
                    if bits == 1 { "" } else { "s" }
                ),
                format!("give it {}", place_text(line_start_hint(line), bits)),
            ));
            false
        };
        match unit {
            "flag" => return exact(diags, 1, "a flag").then_some(Kind::Flag),
            "byte" => return exact(diags, 8, "a byte").then_some(Kind::Byte),
            "bits8" | "bits16" | "bits32" => {
                let n: u32 = unit[4..].parse().unwrap_or(8);
                return exact(diags, n, &format!("a `{unit}`")).then_some(Kind::Bits(n));
            }
            _ => {}
        }
        let (choice_unit, nullable) = if self.choices.contains_key(unit) {
            (Some(unit), false)
        } else {
            match names::nullable_base(unit) {
                Some(base) if self.choices.contains_key(base.as_str()) => (
                    self.choices.get_key_value(base.as_str()).map(|(k, _)| *k),
                    true,
                ),
                _ => (None, false),
            }
        };
        if let Some(choice_norm) = choice_unit {
            return self.choice_kind(e, r, line, width, choice_norm, nullable, diags);
        }
        let Some(base) = whole else {
            if names::letter(unit) == Some('i')
                && names::nullable_base(unit).is_some()
                && width <= MAX_WHOLE_BITS
            {
                return fail(
                    diags,
                    format!(
                        "`{}` can't be placed in bits: a number field has no `null` code (LN-647)",
                        name.text
                    ),
                    reserved_code_help(&name.text, &e.of.norm, width),
                );
            }
            let what = if unit.ends_with("_n") {
                "a nullable field can't be placed in bits: a number or flag field has no `null` code (LN-647); place a plain one, and give the program's own nullable its value where the frame is read"
            } else if names::number_unit(unit).is_some() {
                "only a whole number (`_i`) can be placed in bits yet; fixed-point and other numbers wait for their raw form (LN-647)"
            } else {
                "a field placed in bits is a flag, a whole number (`_i`), a choice, a `byte`, or a `bits8` to `bits32`"
            };
            return fail(
                diags,
                format!("`{}` can't be placed in bits", name.text),
                what.into(),
            );
        };
        if self.readings.contains(base) {
            return fail(
                diags,
                format!("`{}` is a reading, which can't be placed in bits yet (LN-647)", name.text),
                "place its difference from a known zero, a whole number of a difference unit, and convert where it is used".into(),
            );
        }
        if width > MAX_WHOLE_BITS {
            return fail(
                diags,
                format!(
                    "`{}` takes {width} bits, and a whole number takes at most {MAX_WHOLE_BITS}",
                    name.text
                ),
                "split it into two fields (wide unsigned numbers are LN-459)".into(),
            );
        }
        let (low, high) = match &r.range {
            Some(RangeSpec::Bounds { low, high, .. }) => {
                match (literal_value(low), literal_value(high)) {
                    (Some(l), Some(h)) => (l, h),
                    // The checker reports a range it can't read.
                    _ => return None,
                }
            }
            // A field with no range is L0720 (the checker).
            _ => return None,
        };
        let (raw_low, raw_high) = if signed {
            (-pow2(width - 1), pow2(width - 1) - 1)
        } else {
            (0, pow2(width) - 1)
        };
        let (fit_low, fit_high) = (raw_low + offset, raw_high + offset);
        let how = if signed {
            format!("{width} bits in two's complement")
        } else {
            format!("{width} bits")
        };
        let moved = if offset != 0 {
            format!(" with offset {}", literal(offset))
        } else {
            String::new()
        };
        let (sl, sh, fl, fh) = (
            literal(low),
            literal(high),
            literal(fit_low),
            literal(fit_high),
        );
        if low < fit_low || high > fit_high {
            let help = if low < 0 && !signed && offset == 0 {
                "a range with negative values says how they are stored: write `TWOS_COMPLEMENT__SIGNEDNESS` after the place, or an `offset` (LN-277)".to_string()
            } else {
                format!("widen its run, or declare `range {fl} .. {fh}` in the record")
            };
            return fail(
                diags,
                format!(
                    "`{}` holds {sl} to {sh}, which doesn't fit its {how}{moved}: they hold {fl} to {fh}",
                    name.text
                ),
                help,
            );
        }
        if low > fit_low || high < fit_high {
            return fail(
                diags,
                format!(
                    "raw values of `{}` would decode outside its range: its {how}{moved} hold {fl} to {fh}, and it holds {sl} to {sh}",
                    name.text
                ),
                format!(
                    "every raw value must decode (LN-276): declare `range {fl} .. {fh}` in the record (a number's \"not available\" code is LN-647)"
                ),
            );
        }
        Some(Kind::Whole {
            unit: base.to_string(),
            signed,
            offset,
            low,
            high,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn choice_kind(
        &self,
        e: &EncodingDecl,
        r: &FieldDecl,
        line: &PlacedField,
        width: u32,
        choice_norm: &str,
        nullable: bool,
        diags: &mut Vec<Diagnostic>,
    ) -> Option<Kind> {
        let at = line.place.span;
        let choice = self.choices[choice_norm];
        let Some(enc) = self
            .choice_encodings
            .get(&(e.target.norm.clone(), choice_norm.to_string()))
        else {
            diags.push(err(
                "L0893",
                at,
                format!(
                    "`{}` has no `{}` encoding, which gives each member of the field `{}` its code",
                    choice.name.text, e.target.text, r.name.text
                ),
                format!(
                    "declare one in a recipe: `encoding {} {} {{ {} }}`",
                    choice.name.text,
                    e.target.text,
                    choice
                        .members
                        .iter()
                        .enumerate()
                        .map(|(k, m)| format!("{} := {},", m.text, binary_code(k as i128, width)))
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            ));
            return None;
        };
        if width > MAX_CHOICE_BITS {
            diags.push(err(
                "L0892",
                at,
                format!(
                    "`{}` takes {width} bits, and a choice takes at most {MAX_CHOICE_BITS}",
                    r.name.text
                ),
                "a choice's codes are listed one per line; place a wider code as a whole number"
                    .into(),
            ));
            return None;
        }
        // The choice's encoding is checked on its own (L0836): one code
        // per member and per `null` line, each once. Any problem there is
        // reported, and nothing is generated from it.
        let mut codes: Vec<(Option<String>, i128)> = Vec::new();
        let mut seen: HashSet<i128> = HashSet::new();
        for c in &choice.members {
            let mut lines = enc.members.iter().filter(|m| m.name.norm == c.norm);
            let (Some(m), None) = (lines.next(), lines.next()) else {
                return None;
            };
            let Some(v) = m.value.filter(|v| *v >= 0) else {
                return None;
            };
            if !seen.insert(v) {
                return None;
            }
            codes.push((Some(c.text.clone()), v));
        }
        if enc.members.len() != choice.members.len() {
            return None;
        }
        for n in &enc.nulls {
            let Some(v) = n.value.filter(|v| *v >= 0) else {
                return None;
            };
            if !seen.insert(v) {
                return None;
            }
            codes.push((None, v));
        }
        let room = pow2(width);
        let mut ok = true;
        for (member, v) in &codes {
            if *v >= room {
                let what = member
                    .as_ref()
                    .map_or("`null`".to_string(), |m| format!("`{m}`"));
                diags.push(err(
                    "L0892",
                    at,
                    format!(
                        "{what}'s code {v} doesn't fit `{}`'s {width} bit{}, which hold 0 to {}",
                        r.name.text,
                        if width == 1 { "" } else { "s" },
                        room - 1
                    ),
                    format!(
                        "widen the run, or give it a smaller code in the `{}` encoding of `{}`",
                        e.target.text, choice.name.text
                    ),
                ));
                ok = false;
            }
        }
        if !ok {
            return None;
        }
        if !nullable && codes.iter().any(|c| c.0.is_none()) {
            diags.push(err(
                "L0892",
                at,
                format!(
                    "the `{}` encoding of `{}` has codes that mean `null`, and `{}` isn't nullable",
                    e.target.text, choice.name.text, r.name.text
                ),
                format!(
                    "make the field nullable (`{}_n`), or drop the `null` lines",
                    r.name.text
                ),
            ));
            return None;
        }
        let missing: Vec<i128> = (0..room).filter(|v| !seen.contains(v)).collect();
        if !missing.is_empty() {
            let shown: Vec<String> = missing.iter().take(8).map(|v| v.to_string()).collect();
            let more = if missing.len() > 8 { ", ..." } else { "" };
            let help = if nullable {
                format!(
                    "every raw value must decode (LN-276): give them `null`, `null := {},` in the `{}` encoding of `{}`, or narrow the run",
                    binary_code(missing[0], width), e.target.text, choice.name.text
                )
            } else {
                format!(
                    "every raw value must decode (LN-276): make the field nullable (`{}_n`) and give them `null := {},` in the `{}` encoding of `{}`, or narrow the run",
                    r.name.text, binary_code(missing[0], width), e.target.text, choice.name.text
                )
            };
            diags.push(err(
                "L0892",
                at,
                format!(
                    "raw value{} {}{more} of `{}` decode{} to no member",
                    if missing.len() == 1 { "" } else { "s" },
                    shown.join(", "),
                    r.name.text,
                    if missing.len() == 1 { "s" } else { "" }
                ),
                help,
            ));
            return None;
        }
        codes.sort_by_key(|c| c.1);
        Some(Kind::Choice {
            unit: names::unit(&r.name.norm).unwrap_or("").to_string(),
            nullable,
            codes,
        })
    }
}

/// A line as messages name it: its field, or `unused`.
fn line_name(f: &PlacedField) -> String {
    match &f.name {
        Some(n) => format!("`{}`", n.text),
        None => "`unused`".to_string(),
    }
}

/// Where a line's run starts, for a fix that keeps it there.
fn line_start_hint(f: &PlacedField) -> u32 {
    if f.place.from_last {
        0
    } else {
        f.place.plus.clamp(0, u32::MAX as i128) as u32
    }
}

// ---------------------------------------------------------------------
// The calls: `encoded(value, boundary)` and `decoded(frame, boundary)`.
// ---------------------------------------------------------------------

/// What `expand` did: its diagnostics, and the calls it left alone because
/// their encoding has errors (the checker's complaints about them are
/// dropped: they follow from errors already reported).
pub struct Expanded {
    pub diags: Vec<Diagnostic>,
    pub untouched: Vec<Span>,
}

/// Check every bit encoding, and replace each `encoded` and `decoded`
/// call by a call to a function written for it, added to the program.
pub fn expand(program: &mut Program) -> Expanded {
    let (layouts, mut diags) = check(&program.items);
    let mut taken: HashSet<String> = HashSet::new();
    let mut boundaries: HashSet<String> = HashSet::new();
    for item in &program.items {
        match item {
            Item::Function(f) => {
                taken.insert(f.name.norm.clone());
                if matches!(f.name.norm.as_str(), "encoded" | "decoded") {
                    diags.push(err(
                        "L0894",
                        f.name.span,
                        format!("`{}` is a built-in name", f.name.text),
                        "`encoded` and `decoded` convert records at a boundary (LN-279); name this procedure otherwise".into(),
                    ));
                }
            }
            Item::Decl(d) => {
                taken.insert(d.name.norm.clone());
            }
            Item::Encoding(e) => {
                boundaries.insert(e.target.norm.clone());
            }
            _ => {}
        }
    }
    let mut rw = Rewriter {
        layouts: &layouts,
        boundaries: &boundaries,
        taken,
        count: 0,
        result: None,
        made: Vec::new(),
        diags: Vec::new(),
        untouched: Vec::new(),
    };
    for item in &mut program.items {
        match item {
            Item::Function(f) => {
                rw.result = f.result.as_ref().map(|n| n.norm.clone());
                walk::walk_function(&mut rw, f);
                rw.result = None;
            }
            Item::Decl(d) => {
                if let Some(Init::Expr(value)) = &mut d.init {
                    if is_call(value, "decoded") {
                        let dest = d.name.norm.clone();
                        rw.decoded(value, &dest);
                    }
                }
                walk::walk_decl(&mut rw, d, true);
            }
            _ => {}
        }
    }
    diags.append(&mut rw.diags);
    let untouched = std::mem::take(&mut rw.untouched);
    program.items.append(&mut rw.made);
    Expanded { diags, untouched }
}

fn is_call(e: &Expr, name: &str) -> bool {
    matches!(&e.kind, ExprKind::Call { callee, .. } if callee.norm == name)
}

/// The name whose unit gives an expression's type: a name, an element's
/// array, a field, a call (R1, R66).
fn last_name(e: &Expr) -> Option<&Name> {
    match &e.kind {
        ExprKind::Name(n) => Some(n),
        ExprKind::Index { base, .. } => Some(base),
        ExprKind::Field { field, .. } => Some(field),
        ExprKind::Call { callee, .. } => Some(callee),
        ExprKind::MethodCall { method, .. } => Some(method),
        ExprKind::Element { base, .. } => last_name(base),
        _ => None,
    }
}

struct Rewriter<'a> {
    layouts: &'a Layouts,
    boundaries: &'a HashSet<String>,
    /// The names declared at the top of the program, which a written
    /// function's name must not take.
    taken: HashSet<String>,
    count: u32,
    /// The current function's result name (`return decoded(...)`).
    result: Option<String>,
    made: Vec<Item>,
    diags: Vec<Diagnostic>,
    untouched: Vec<Span>,
}

impl VisitMut for Rewriter<'_> {
    fn stmt(&mut self, s: &mut Stmt) {
        match &mut s.kind {
            StmtKind::Decl(d) => {
                if let Some(Init::Expr(value)) = &mut d.init {
                    if is_call(value, "decoded") {
                        let dest = d.name.norm.clone();
                        self.decoded(value, &dest);
                    }
                }
            }
            StmtKind::Assign { target, value } if is_call(value, "decoded") => {
                match last_name(target).map(|n| n.norm.clone()) {
                    Some(dest) => self.decoded(value, &dest),
                    None => self.misplaced(value),
                }
            }
            StmtKind::Return {
                value: Some(value), ..
            } if is_call(value, "decoded") => match self.result.clone() {
                Some(dest) => self.decoded(value, &dest),
                None => self.misplaced(value),
            },
            _ => {}
        }
        walk::walk_stmt(self, s);
    }

    fn expr(&mut self, e: &mut Expr) {
        walk::walk_expr(self, e);
        if is_call(e, "encoded") {
            self.encoded(e);
        } else if is_call(e, "decoded") && !self.untouched.contains(&e.span) {
            // (One left as written after a problem already reported is not
            // reported again.)
            self.misplaced(e);
        }
    }
}

impl Rewriter<'_> {
    /// `decoded` anywhere but the whole value of a declaration, an
    /// assignment, or a `return`.
    fn misplaced(&mut self, e: &Expr) {
        self.untouched.push(e.span);
        self.diags.push(err(
            "L0894",
            e.span,
            "`decoded` takes its record's type from where its value goes".into(),
            "make it the whole value of a declaration, an assignment, or a `return`: `constant WHEEL__WHEEL_SPEED := decoded(frame__byte, chassis_can);`".into(),
        ));
    }

    /// The boundary a call names, as its second argument; reports why not.
    fn boundary(&mut self, e: &Expr, what: &str, first: &str) -> Option<String> {
        let ExprKind::Call { args, .. } = &e.kind else {
            return None;
        };
        let example = format!("`{what}({first}, chassis_can)`");
        let boundary = match args.as_slice() {
            [_, b] => match &b.kind {
                ExprKind::Name(n) => n,
                _ => {
                    self.untouched.push(e.span);
                    self.diags.push(err(
                        "L0894",
                        b.span,
                        format!("`{what}`'s second argument names a boundary"),
                        format!("write the boundary's name, as its encodings name it: {example}"),
                    ));
                    return None;
                }
            },
            _ => {
                self.untouched.push(e.span);
                self.diags.push(err(
                    "L0894",
                    e.span,
                    format!("`{what}` takes {first} and a boundary"),
                    format!("write {example}"),
                ));
                return None;
            }
        };
        if !self.boundaries.contains(&boundary.norm) {
            self.untouched.push(e.span);
            let mut known: Vec<&str> = self
                .layouts
                .keys()
                .map(|(b, _)| b.as_str())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            known.truncate(8);
            let help = if known.is_empty() {
                "declare a record's bit encoding in a recipe: `encoding wheel_speed chassis_can { byte[8], ... }`".to_string()
            } else {
                format!(
                    "the boundaries with record encodings are {}",
                    known
                        .iter()
                        .map(|b| format!("`{b}`"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            };
            self.diags.push(err(
                "L0894",
                boundary.span,
                format!("no record has an encoding at `{}`", boundary.text),
                help,
            ));
            return None;
        }
        Some(boundary.norm.clone())
    }

    /// The layout of `record` (lowercased) at `boundary`, or why not.
    fn layout(&mut self, e: &Expr, boundary: &str, record: &str, said: &str) -> Option<Layout> {
        match self
            .layouts
            .get(&(boundary.to_string(), record.to_string()))
        {
            Some(Some(l)) => Some(l.clone()),
            Some(None) => {
                // Its encoding has errors, reported where it is.
                self.untouched.push(e.span);
                None
            }
            None => {
                self.untouched.push(e.span);
                let records: Vec<String> = self
                    .layouts
                    .keys()
                    .filter(|(b, _)| b == boundary)
                    .map(|(_, r)| format!("`{r}`"))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect();
                self.diags.push(err(
                    "L0894",
                    e.span,
                    format!("{said}, which has no `{boundary}` encoding"),
                    format!(
                        "the records with a `{boundary}` encoding are {}",
                        records.join(", ")
                    ),
                ));
                None
            }
        }
    }

    /// A fresh name for a written function: `decoded_chassis_can_1__wheel_speed`.
    fn fresh(&mut self, word: &str, boundary: &str, unit: &str) -> (String, u32) {
        loop {
            self.count += 1;
            let name = format!("{word}_{boundary}_{}__{unit}", self.count);
            if self.taken.insert(name.clone()) {
                return (name, self.count);
            }
        }
    }

    /// `decoded(frame, boundary)` stored into `dest` (lowercased).
    fn decoded(&mut self, e: &mut Expr, dest: &str) {
        let Some(boundary) = self.boundary(e, "decoded", "the frame") else {
            return;
        };
        let unit = names::unit(dest).unwrap_or("");
        let record = unit.strip_suffix("_n").unwrap_or(unit).to_string();
        let said = format!(
            "`decoded` gives the record its destination names, and `{dest}` names `{record}`"
        );
        let Some(layout) = self.layout(e, &boundary, &record, &said) else {
            return;
        };
        let (name, k) = self.fresh("decoded", &boundary, &record);
        let length = format!(
            "DECODED_{}_{k}_LENGTH__COUNT_I",
            boundary.to_ascii_uppercase()
        );
        let text = decode_text(&layout, &name, &length);
        let said = format!(
            "`decoded(..., {})` takes a frame of exactly {} byte{} for `{}`",
            layout.boundary,
            layout.bytes,
            if layout.bytes == 1 { "" } else { "s" },
            layout.record
        );
        self.call(e, name, text, said);
    }

    /// `encoded(value, boundary)`.
    fn encoded(&mut self, e: &mut Expr) {
        let Some(boundary) = self.boundary(e, "encoded", "the record") else {
            return;
        };
        let ExprKind::Call { args, .. } = &e.kind else {
            return;
        };
        let value = &args[0];
        let record = match &value.kind {
            ExprKind::RecordLit { ty, .. } => ty.norm.clone(),
            _ => match last_name(value) {
                Some(n) => {
                    let unit = names::unit(&n.norm).unwrap_or("");
                    if names::nullable_base(unit).is_some() {
                        self.untouched.push(e.span);
                        self.diags.push(err(
                            "L0894",
                            value.span,
                            format!("`{}` may be `null`, which has no frame", n.text),
                            "act on both cases first, `on x { null { ... } not null { ... } }`, and encode a present record".into(),
                        ));
                        return;
                    }
                    unit.to_string()
                }
                None => {
                    self.untouched.push(e.span);
                    self.diags.push(err(
                        "L0894",
                        value.span,
                        "`encoded` reads the record's type from its value's name".into(),
                        "pass a record by its name, a field, a call, or a record literal".into(),
                    ));
                    return;
                }
            },
        };
        let said = format!("`encoded` is given a `{record}`");
        let Some(layout) = self.layout(e, &boundary, &record, &said) else {
            return;
        };
        let (name, _) = self.fresh("encoded", &boundary, "byte");
        let text = encode_text(&layout, &name, &record);
        let said = format!("`encoded(..., {})` of `{}`", layout.boundary, layout.record);
        self.call(e, name, text, said);
    }

    /// Parse a written function, every token at the call's span, add it to
    /// the program, and make the call call it with its first argument.
    fn call(&mut self, e: &mut Expr, name: String, text: String, said: String) {
        let span = e.span;
        let ExprKind::Call { callee, args } = &mut e.kind else {
            return;
        };
        let items = match parse_written(&text, span) {
            Ok(items) => items,
            Err(problems) => {
                // The writer's mistake, never the program's: said loudly.
                self.untouched.push(span);
                self.diags.push(err(
                    "L0894",
                    span,
                    format!("internal error: the function written for this call doesn't parse: {problems}"),
                    format!("please report it, with the encoding; the text was:\n{text}"),
                ));
                return;
            }
        };
        for mut item in items {
            if let Item::Function(f) = &mut item {
                f.generated = Some(said.clone());
            }
            self.made.push(item);
        }
        args.truncate(1);
        *callee = Name {
            text: name.clone(),
            norm: name,
            span: callee.span,
            id: NodeId::NONE,
        };
    }
}

/// The items of a written function's text, every token at `span`.
fn parse_written(text: &str, span: Span) -> Result<Vec<Item>, String> {
    let mut diags = Vec::new();
    let mut tokens = lexer::lex(text, &mut diags, &mut Vec::new());
    for t in &mut tokens {
        t.span = span;
    }
    let mut p = parser::Parser::new(&tokens);
    let program = p.parse_program();
    // Every token is on the call's line, so the parser's "one per line"
    // (L0904) says nothing here; anything else is the writer's mistake.
    diags.extend(p.diags.into_iter().filter(|d| d.code != "L0904"));
    if diags.is_empty() {
        Ok(program.items)
    } else {
        Err(diags
            .iter()
            .map(|d| format!("{} {}", d.code, d.message))
            .collect::<Vec<_>>()
            .join("; "))
    }
}

// ---------------------------------------------------------------------
// The text of the written functions.
// ---------------------------------------------------------------------

/// A whole number as a recipe or constant writes it (R105, LN-1402): four
/// digits or more grouped by threes.
/// A raw code as a recipe writes it, in binary as wide as its field's
/// `width` bits (LN-985): `0b11`, `0b0000_0101`.
fn binary_code(v: i128, width: u32) -> String {
    let digits = format!("{v:0w$b}", w = width as usize);
    format!("0b{}", crate::lexer::grouped(&digits, 4))
}

/// L0892's help for a nullable whole number placed in `width` bits
/// (LN-647): the field is a plain whole number whose range is exactly what
/// its bits hold, and the program compares it with the reserved code
/// (written in binary, LN-985) and gives its own nullable its value.
fn reserved_code_help(field: &str, record: &str, width: u32) -> String {
    let plain = field.strip_suffix("_n").unwrap_or(field).to_string();
    let ones = crate::lexer::grouped(&"1".repeat(width as usize), 4);
    let description = plain
        .split("__")
        .next()
        .unwrap_or("value")
        .to_ascii_uppercase();
    let unit = plain.split_once("__").map_or("count_i", |(_, u)| u);
    let reserved = format!("{description}_NOT_AVAILABLE__{}", unit.to_ascii_uppercase());
    format!(
        "declare `{plain} range 0 .. {}__{unit}` in the record, exactly what its {width} bits hold, and place that; where the frame is read, compare it with the reserved code and give your own nullable its value: `constant {reserved} := 0b{ones};` (LN-994) and `return null if frame__{record}.{plain} == {reserved};`",
        literal(pow2(width) - 1)
    )
}

fn literal(v: i128) -> String {
    let digits = v.unsigned_abs().to_string();
    let grouped = if digits.len() <= 3 {
        digits
    } else {
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 {
                out.push('_');
            }
            out.push(c);
        }
        out
    };
    if v < 0 {
        format!("-{grouped}")
    } else {
        grouped
    }
}

/// The numbers a written function uses, each a named constant (R108).
#[derive(Default)]
struct Numbers {
    used: BTreeSet<i128>,
    units: BTreeSet<String>,
}

impl Numbers {
    fn num(&mut self, v: i128) -> String {
        if v == 0 || v == 1 {
            return v.to_string();
        }
        self.used.insert(v);
        Self::name(v)
    }

    fn name(v: i128) -> String {
        if v < 0 {
            format!("ENCODING_MINUS_{}__COUNT_I", v.unsigned_abs())
        } else {
            format!("ENCODING_N_{v}__COUNT_I")
        }
    }

    /// 1 in `unit`, which gives a raw count its unit and takes it away.
    fn one(&mut self, unit: &str) -> String {
        self.units.insert(unit.to_string());
        format!("ENCODING_ONE__{}_I", unit.to_ascii_uppercase())
    }

    fn declarations(&self) -> String {
        let mut out = String::new();
        for v in &self.used {
            out.push_str(&format!(
                "    constant {} := {};\n",
                Self::name(*v),
                literal(*v)
            ));
        }
        for u in &self.units {
            out.push_str(&format!(
                "    constant ENCODING_ONE__{}_I := 1;\n",
                u.to_ascii_uppercase()
            ));
        }
        out
    }

    /// `frame[first + i]`'s position.
    fn index(&mut self, i: u32) -> String {
        match i {
            0 => "first".to_string(),
            1 => "first + 1".to_string(),
            _ => format!("first + {}", self.num(i as i128)),
        }
    }
}

/// `(x)` unless `x` is one name or call.
fn wrap(x: String) -> String {
    if x.contains(' ') {
        format!("({x})")
    } else {
        x
    }
}

/// The text of `decoded`'s function for one call.
fn decode_text(l: &Layout, name: &str, length: &str) -> String {
    let mut n = Numbers::default();
    let mut raws = String::new();
    let mut vars = String::new();
    let mut stmts = String::new();
    let mut values = String::new();
    for (k, f) in l.fields.iter().enumerate() {
        let raw = format!("ENCODING_RAW_{k}__COUNT_I");
        let parts: Vec<String> = l
            .chunks(f)
            .iter()
            .map(|c| {
                let mut t = format!("to_count(encoding_frame__byte[{}])", n.index(c.byte));
                if c.low > 0 {
                    t = format!("({t} / {}).round_toward_negative()", n.num(pow2(c.low)));
                }
                if c.low + c.count < 8 {
                    t = format!("{t} mod {}", n.num(pow2(c.count)));
                }
                if c.shift > 0 {
                    t = format!("{} * {}", wrap(t), n.num(pow2(c.shift)));
                }
                t
            })
            .collect();
        let sum = if parts.len() == 1 {
            parts[0].clone()
        } else {
            parts.into_iter().map(wrap).collect::<Vec<_>>().join(" + ")
        };
        raws.push_str(&format!("    constant {raw} := {sum};\n"));
        let context = format!("context_field_{k}");
        let value = match &f.kind {
            Kind::Flag => format!("{raw} == 1"),
            Kind::Byte => format!("to_byte({raw})"),
            Kind::Bits(b) => format!("to_bits{b}({raw})"),
            Kind::Whole {
                unit,
                signed: false,
                offset,
                ..
            } => {
                let one = n.one(unit);
                if *offset == 0 {
                    format!("{raw} * {one}")
                } else {
                    format!("({raw} + {}) * {one}", n.num(*offset))
                }
            }
            Kind::Whole {
                unit,
                signed: true,
                offset,
                low,
                high,
            } => {
                let var = format!("encoding_field_{k}__count_i");
                vars.push_str(&format!(
                    "    variable {var} range {} .. {};\n",
                    literal(*low),
                    literal(*high)
                ));
                let half = n.num(pow2(f.width - 1));
                let full = n.num(pow2(f.width));
                let (neg, pos) = if *offset == 0 {
                    (format!("{raw} - {full}"), raw.clone())
                } else {
                    let off = n.num(*offset);
                    (
                        format!("({raw} - {full}) + {off}"),
                        format!("{raw} + {off}"),
                    )
                };
                stmts.push_str(&format!(
                    "    start {context} if {raw} >= {half} {{\n        {var} := {neg};\n        leave {context};\n    }} else {{\n        {var} := {pos};\n        leave {context};\n    }} end {context};\n"
                ));
                format!("{var} * {}", n.one(unit))
            }
            Kind::Choice { unit, codes, .. } => {
                let var = format!("encoding_field_{k}__{unit}");
                vars.push_str(&format!("    variable {var};\n"));
                let mut arms = Vec::new();
                for (i, (member, code)) in codes.iter().enumerate() {
                    let what = member.clone().unwrap_or_else(|| "null".to_string());
                    let body =
                        format!(" {{\n        {var} := {what};\n        leave {context};\n    }}");
                    if i + 1 == codes.len() {
                        arms.push(format!(" else{body}"));
                    } else {
                        let head = if i == 0 { "if" } else { " else if" };
                        arms.push(format!("{head} {raw} == {}{body}", n.num(*code)));
                    }
                }
                stmts.push_str(&format!(
                    "    start {context} {} end {context};\n",
                    arms.concat()
                ));
                var
            }
        };
        values.push_str(&format!("        {} := {value},\n", f.field));
    }
    let record_unit = l.record.to_ascii_lowercase();
    let _ = record_unit;
    format!(
        "constant {length} := {};\n\nfunction {name}(encoding_frame__byte[])\n-- requires encoding_frame__byte.capacity() == {length};\n{{\n{}{raws}{vars}{stmts}    return {} {{\n{values}    }};\n}} end {name};\n",
        literal(l.bytes as i128),
        n.declarations(),
        l.record
    )
}

/// The text of `encoded`'s function for one call.
fn encode_text(l: &Layout, name: &str, record_unit: &str) -> String {
    let mut n = Numbers::default();
    let value = format!("encoding_value__{record_unit}");
    let mut consts = String::new();
    let mut vars = String::new();
    let mut stmts = String::new();
    let mut raws: Vec<String> = Vec::new();
    for (k, f) in l.fields.iter().enumerate() {
        let field = format!("{value}.{}", f.field);
        let context = format!("context_field_{k}");
        let raw = match &f.kind {
            Kind::Flag => {
                let raw = format!("encoding_raw_{k}__count_i");
                vars.push_str(&format!("    variable {raw} range 0 .. 1 := 0;\n"));
                stmts.push_str(&format!(
                    "    start {context} if {field} {{\n        {raw} := 1;\n        leave {context};\n    }} end {context};\n"
                ));
                raw
            }
            Kind::Byte | Kind::Bits(_) => {
                let raw = format!("ENCODING_RAW_{k}__COUNT_I");
                consts.push_str(&format!("    constant {raw} := to_count({field});\n"));
                raw
            }
            Kind::Whole {
                unit,
                signed,
                offset,
                ..
            } => {
                let raw = format!("ENCODING_RAW_{k}__COUNT_I");
                let mut x = format!("{field} / {}", n.one(unit));
                if *offset != 0 {
                    x = format!("({x}) - {}", n.num(*offset));
                }
                if *signed {
                    x = format!("({x}) mod {}", n.num(pow2(f.width)));
                }
                consts.push_str(&format!("    constant {raw} := {x};\n"));
                raw
            }
            Kind::Choice {
                unit,
                nullable,
                codes,
            } => {
                let raw = format!("encoding_raw_{k}__count_i");
                let held = format!("ENCODING_FIELD_{k}__{}", unit.to_ascii_uppercase());
                consts.push_str(&format!("    constant {held} := {field};\n"));
                let null_code = codes.iter().find(|c| c.0.is_none()).map(|c| c.1);
                let members: Vec<(&String, i128)> = codes
                    .iter()
                    .filter_map(|(m, c)| m.as_ref().map(|m| (m, *c)))
                    .collect();
                let max = literal(pow2(f.width) - 1);
                let mut cases: Vec<(String, i128)> = Vec::new();
                if *nullable {
                    if let Some(c) = null_code {
                        cases.push((format!("{held} is null"), c));
                    }
                    for (m, c) in &members {
                        cases.push((format!("({held} is not null) and ({held} == {m})"), *c));
                    }
                } else {
                    for (m, c) in &members {
                        cases.push((format!("{held} == {m}"), *c));
                    }
                }
                if cases.len() == 1 {
                    let code = n.num(cases[0].1);
                    vars.push_str(&format!("    variable {raw} range 0 .. {max} := {code};\n"));
                } else {
                    vars.push_str(&format!("    variable {raw} range 0 .. {max};\n"));
                    let mut arms = Vec::new();
                    for (i, (cond, code)) in cases.iter().enumerate() {
                        let body = format!(
                            " {{\n        {raw} := {};\n        leave {context};\n    }}",
                            n.num(*code)
                        );
                        if i + 1 == cases.len() {
                            arms.push(format!(" else{body}"));
                        } else {
                            let head = if i == 0 { "if" } else { " else if" };
                            arms.push(format!("{head} {cond}{body}"));
                        }
                    }
                    stmts.push_str(&format!(
                        "    start {context} {} end {context};\n",
                        arms.concat()
                    ));
                }
                raw
            }
        };
        raws.push(raw);
    }
    // Each byte: the stretches of every field inside it (reserved bits
    // are 0).
    let mut bytes: Vec<Vec<String>> = vec![Vec::new(); l.bytes as usize];
    for (f, raw) in l.fields.iter().zip(&raws) {
        for c in l.chunks(f) {
            let mut t = raw.clone();
            if c.shift > 0 {
                t = format!("({t} / {}).round_toward_negative()", n.num(pow2(c.shift)));
            }
            if c.shift + c.count < f.width {
                t = format!("{t} mod {}", n.num(pow2(c.count)));
            }
            if c.low > 0 {
                t = format!("{} * {}", wrap(t), n.num(pow2(c.low)));
            }
            bytes[c.byte as usize].push(t);
        }
    }
    for (i, parts) in bytes.iter().enumerate() {
        if parts.is_empty() {
            continue;
        }
        let sum = if parts.len() == 1 {
            parts[0].clone()
        } else {
            parts
                .iter()
                .cloned()
                .map(wrap)
                .collect::<Vec<_>>()
                .join(" + ")
        };
        stmts.push_str(&format!(
            "    encoding_frame__byte[{}] := to_byte({sum});\n",
            n.index(i as u32)
        ));
    }
    format!(
        "function {name}({value}) {{\n{}{consts}    variable encoding_frame__byte[{}] := {{ all := 0x00 }};\n{vars}{stmts}    return encoding_frame__byte;\n}} end {name};\n",
        n.declarations(),
        literal(l.bytes as i128)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(msb_first: bool, zero_is_msb: bool, start: u32, width: u32) -> (Layout, Plan) {
        let plan = Plan {
            field: "x__count_i".into(),
            start,
            width,
            kind: Kind::Flag,
        };
        (
            Layout {
                boundary: "b".into(),
                record: "R".into(),
                bytes: 8,
                msb_first,
                zero_is_msb,
                fields: vec![plan.clone()],
            },
            plan,
        )
    }

    #[test]
    fn intel_and_motorola_runs_cross_bytes_as_dbc_draws_them() {
        // Intel, 12 bits at 3: byte 0's bits 3 to 7 are the low 5 bits,
        // byte 1's bits 0 to 6 the high 7 (proposal 3.1 (a)).
        let (l, p) = layout(false, false, 3, 12);
        assert_eq!(
            l.chunks(&p),
            vec![
                Chunk {
                    byte: 0,
                    low: 3,
                    count: 5,
                    shift: 0
                },
                Chunk {
                    byte: 1,
                    low: 0,
                    count: 7,
                    shift: 5
                },
            ]
        );
        // Motorola, 12 bits at 3 numbered from each byte's top: the
        // signal's top bit is byte 0's bit 4 (DBC `4|12@0+`), and its low
        // 7 bits are byte 1's bits 1 to 7 (proposal 3.1 (b)).
        let (l, p) = layout(true, true, 3, 12);
        assert_eq!(
            l.chunks(&p),
            vec![
                Chunk {
                    byte: 1,
                    low: 1,
                    count: 7,
                    shift: 0
                },
                Chunk {
                    byte: 0,
                    low: 0,
                    count: 5,
                    shift: 7
                },
            ]
        );
        // The mixed pairs run each bit against its byte's own order.
        let (l, p) = layout(false, true, 0, 3);
        assert_eq!(
            l.chunks(&p),
            vec![
                Chunk {
                    byte: 0,
                    low: 7,
                    count: 1,
                    shift: 0
                },
                Chunk {
                    byte: 0,
                    low: 6,
                    count: 1,
                    shift: 1
                },
                Chunk {
                    byte: 0,
                    low: 5,
                    count: 1,
                    shift: 2
                },
            ]
        );
    }

    #[test]
    fn numbers_are_written_as_recipes_write_them() {
        assert_eq!(literal(999), "999");
        assert_eq!(literal(4095), "4_095");
        assert_eq!(literal(65_536), "65_536");
        assert_eq!(literal(-2048), "-2_048");
        assert_eq!(literal(-1_000_000), "-1_000_000");
    }
}
