//! Lane's static types, and the typing rules of its operators and
//! built-ins (design notes 4.8).
//!
//! `Type` is what `typed.rs` records for every expression and declaration
//! of a checked program. The rules here are pure functions of types: they
//! give an operation's result type, or the error every engine stops with
//! when the operation's types don't fit (L1010, L1017), with the VM's own
//! message. Nothing here evaluates a value: the test
//! `rules_agree_with_the_engines` checks every rule against the VM's
//! operators (`operators.rs`, `value.rs`, `builtins.rs`) on one value of
//! each type, so the rules and the engines can't drift apart.
//!
//! Who uses them: `typed.rs`, to type expressions and to report the type
//! errors certain from the program (L0834, L0835); native code generation,
//! to choose a template and to refuse to compile a statement that can only
//! stop (R100); and the checker (`check.rs`), for the kind of a single
//! value.

use std::rc::Rc;

use crate::ast::{BinOp, UnOp};
use crate::diag::Diagnostic;
use crate::names::CollKind;
use crate::span::Span;

/// How many bits a whole number beyond 64 bits is held in (LN-1403,
/// LN-1940): the narrowest of 128 and 256 (doubling, up to
/// `semantics::MAX_BITS`) that holds its range, fixed when compiling.
/// Natively it is held in that many bits of memory, worked out a 64-bit
/// word at a time, so its size and every operation's steps are known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Width(u16);

impl Width {
    pub const W128: Width = Width(128);
    /// The widest a program may hold.
    pub const MAX: Width = Width(crate::semantics::MAX_BITS as u16);

    pub fn bits(self) -> u32 {
        u32::from(self.0)
    }

    /// Its 64-bit words.
    pub fn words(self) -> usize {
        usize::from(self.0 / 64)
    }

    /// The narrowest width that holds a whole number needing `need` bits
    /// (two's complement, its sign included), if any does; 128 for one
    /// that 64 bits hold too.
    pub fn holding(need: u32) -> Option<Width> {
        let mut w = 128;
        while w < need {
            w *= 2;
        }
        (w <= crate::semantics::MAX_BITS).then_some(Width(w as u16))
    }

    /// The width a whole number of `bits` bits is held in, beyond 64.
    pub fn of_bits(bits: u32) -> Option<Width> {
        (bits > 64).then(|| Width::holding(bits)).flatten()
    }

    /// The narrowest width beyond 64 bits holding every value from `lo`
    /// to `hi`: `None` if 64 bits hold them, `Some(None)` if no width
    /// does.
    pub fn of_range(
        lo: crate::semantics::Huge,
        hi: crate::semantics::Huge,
    ) -> Option<Option<Width>> {
        let need = lo.min_width().max(hi.min_width());
        (need > 64).then(|| Width::holding(need))
    }
}

impl std::fmt::Display for Width {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The static type of a value or an expression.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// A whole number (`_i`, R70): 64 bits, signed, on every engine
    /// (LN-350). Its unit is checked by `units.rs` and its range by
    /// `ranges.rs`.
    Whole,
    /// A whole number whose range goes beyond 64 bits (LN-1403, LN-1940):
    /// 128 or 256 bits, signed, on every engine, the narrowest that holds
    /// its range. Its declared range chooses it, as Ada lets a range
    /// choose its type; a constant's value or a literal beyond 64 bits is
    /// one, and so is an operation with one as an operand (as wide as its
    /// widest). A narrower value widens to it exactly; it narrows only
    /// where it is stored into a narrower range, which is checked.
    Wide(Width),
    /// A float (`_f`, R59, R70): an IEEE 754 binary64 number, always
    /// finite (`floats.rs`). Its unit is checked as a whole number's is.
    Float,
    /// A float of a unit whose recipe says `float 32` (LN-620): an IEEE
    /// 754 binary32 number, always finite. It never meets a binary64 one
    /// in an operation (L0899).
    Float32,
    /// One character (`__character`), 0 to 127.
    Character,
    /// A condition (`__flag`): `true` or `false`.
    Flag,
    /// A bit pattern of 8, 16, 32 or 64 bits (R61); 0 is a literal
    /// (`0x0f`), which takes the width of where it is used.
    Bits(u8),
    /// A byte of raw data (`__byte`, LN-246), held as an 8-bit pattern but
    /// only compared with another byte and converted (`to_byte`,
    /// `to_count`).
    Byte,
    /// A member of a choice (R80), by the choice's lowercased name.
    Choice(Rc<str>),
    /// A record (R79), by its lowercased name. Outcomes (R38) are records
    /// once lowered (`outcomes.rs`).
    Record(Rc<str>),
    /// A value that may be `null` (R82).
    Nullable(Box<Type>),
    /// An array: its element and one size per dimension, outermost first.
    /// An array of characters (`row__character[5__count_i]`) is a plain array.
    Array(Box<Type>, Vec<Dim>),
    /// Text (LN-195, LN-230): a capacity and the characters in use. The
    /// dimension is the capacity (`line__text[80__count_i]`, a named text type's,
    /// R95; a literal's is its length). Indexed, it gives a character in
    /// use; an array of texts is an array of `Text` elements.
    Text(Dim),
    /// A queue, set, or map (R92).
    Collection(Rc<Coll>),
    /// A connection between tasks (LN-502): a shared value or a channel,
    /// and what it carries. Never a value: only a step's parameter, used
    /// by the connection built-ins (`tasks.rs`).
    Connection(crate::names::ConnKind, Box<Type>),
    /// The literal `null`.
    Null,
    /// What a procedure with no result gives: nothing.
    Void,
    /// Not known: only in a program with errors, never in a checked one.
    Unknown,
}

/// One size of an array.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dim {
    /// Known when compiling.
    Fixed(u64),
    /// Known only when the program runs: a parameter's (`x[]`), a text
    /// read from a file, a view whose length is computed.
    Dynamic,
}

/// What a collection holds (R92, R103).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Coll {
    pub kind: CollKind,
    /// The items of a queue or set, the keys of a map.
    pub item: Type,
    /// A map's values.
    pub value: Option<Type>,
    /// A set's order, as `OrderSpec::canonical` writes it (`None`: the
    /// default). Part of the type.
    pub order: Option<String>,
    /// The capacity, when known when compiling.
    pub capacity: Option<u64>,
}

impl Type {
    /// The value a nullable holds when present (anything else is itself).
    pub fn present(&self) -> &Type {
        match self {
            Type::Nullable(t) => t,
            t => t,
        }
    }

    /// An array of `dims` around this element; the element itself if
    /// there are none.
    pub fn array(self, dims: Vec<Dim>) -> Type {
        if dims.is_empty() {
            return self;
        }
        Type::Array(Box::new(self), dims)
    }

    /// The element after `n` indices (`Unknown` past the last dimension).
    pub fn indexed(&self, n: usize) -> Type {
        if n == 0 {
            return self.clone();
        }
        match self {
            Type::Array(e, dims) if n < dims.len() => Type::Array(e.clone(), dims[n..].to_vec()),
            Type::Array(e, dims) if n == dims.len() => (**e).clone(),
            // An array of texts indexed once more: a character.
            Type::Array(e, dims) => e.indexed(n - dims.len()),
            Type::Text(_) if n == 1 => Type::Character,
            _ => Type::Unknown,
        }
    }

    /// The number of dimensions (0 for a single value).
    pub fn rank(&self) -> usize {
        match self {
            Type::Array(_, d) => d.len(),
            _ => 0,
        }
    }

    /// Text, or a nullable one.
    pub fn is_text(&self) -> bool {
        matches!(self.present(), Type::Text(_))
    }

    pub fn is_known(&self) -> bool {
        match self {
            Type::Unknown => false,
            Type::Nullable(t) => t.is_known(),
            Type::Array(e, _) => e.is_known(),
            Type::Collection(c) => c.item.is_known() && c.value.as_ref().is_none_or(Type::is_known),
            _ => true,
        }
    }

    /// The operand the rules see for a value of this type.
    pub fn operand(&self, literal: Option<u64>) -> Operand {
        match self.present() {
            Type::Whole => Operand::Whole,
            Type::Wide(w) => Operand::Wide(*w),
            Type::Float => Operand::Float,
            Type::Float32 => Operand::Float32,
            Type::Character => Operand::Character,
            Type::Flag => Operand::Flag,
            Type::Bits(w) => Operand::Bits {
                width: *w,
                literal: if *w == 0 { literal } else { None },
            },
            Type::Byte => Operand::Bits {
                width: 8,
                literal: None,
            },
            Type::Choice(_) => Operand::Choice,
            Type::Record(_) => Operand::Record,
            Type::Array(..) => Operand::Array,
            Type::Text(_) => Operand::Text,
            Type::Collection(c) => Operand::Collection(c.kind),
            Type::Null => Operand::Null,
            Type::Nullable(_) | Type::Connection(..) | Type::Void | Type::Unknown => {
                Operand::Unknown
            }
        }
    }
}

/// A value as the operators see it: its kind, and a bit-pattern literal's
/// value (which decides whether it fits where it is used).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operand {
    Whole,
    /// A whole number of 128 bits or more (LN-1403, LN-1940).
    Wide(Width),
    Float,
    /// A binary32 float (LN-620).
    Float32,
    Character,
    Flag,
    Bits {
        width: u8,
        literal: Option<u64>,
    },
    Choice,
    Record,
    Array,
    Text,
    Collection(CollKind),
    Null,
    /// Not known (an expression with errors).
    Unknown,
}

impl Operand {
    /// The word every engine's messages use (`Value::kind`).
    pub fn kind(self) -> &'static str {
        match self {
            Operand::Whole | Operand::Wide(_) => "number",
            Operand::Float => "float",
            Operand::Float32 => "binary32 float",
            Operand::Character => "character",
            Operand::Flag => "condition",
            Operand::Bits { .. } => "bit pattern",
            Operand::Choice => "choice",
            Operand::Record => "record",
            Operand::Array => "array",
            Operand::Text => "text",
            Operand::Collection(k) => k.word(),
            Operand::Null => "null",
            Operand::Unknown => "value",
        }
    }

    /// The wider of two whole numbers (a 64-bit one widens to meet a
    /// wider one, LN-1403).
    pub fn wider(a: Operand, b: Operand) -> Operand {
        match (a, b) {
            (Operand::Wide(x), Operand::Wide(y)) => Operand::Wide(x.max(y)),
            (Operand::Wide(x), _) | (_, Operand::Wide(x)) => Operand::Wide(x),
            _ => a,
        }
    }

    fn bits(width: u8) -> Operand {
        Operand::Bits {
            width,
            literal: None,
        }
    }

    /// The type of a result the rules give.
    pub fn ty(self) -> Type {
        match self {
            Operand::Whole => Type::Whole,
            Operand::Wide(w) => Type::Wide(w),
            Operand::Float => Type::Float,
            Operand::Float32 => Type::Float32,
            Operand::Character => Type::Character,
            Operand::Flag => Type::Flag,
            Operand::Bits { width, .. } => Type::Bits(width),
            _ => Type::Unknown,
        }
    }
}

/// Why an operation can't be done on these types: the error every engine
/// stops with when it gets there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub code: &'static str,
    pub message: String,
    pub help: Option<String>,
}

impl Fault {
    fn new(code: &'static str, message: impl Into<String>) -> Fault {
        Fault {
            code,
            message: message.into(),
            help: None,
        }
    }

    fn help(mut self, help: impl Into<String>) -> Fault {
        self.help = Some(help.into());
        self
    }

    /// The diagnostic, at `span`, as the VM reports it.
    pub fn at(&self, span: Span) -> Diagnostic {
        let d = Diagnostic::error(self.code, span, self.message.clone());
        match &self.help {
            Some(h) => d.with_help(h.clone()),
            None => d,
        }
    }
}

pub type Rule = Result<Operand, Fault>;

fn is_shift(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::ShiftLeft | BinOp::ShiftRight | BinOp::RotateLeft | BinOp::RotateRight
    )
}

/// `l op r` for every operator except `and` and `or` on conditions
/// (`operators::binary`).
pub fn binary(op: BinOp, l: Operand, r: Operand) -> Rule {
    if let Operand::Bits { .. } = l {
        if !matches!(op, BinOp::Eq | BinOp::Ne) {
            return bits(op, l, r);
        }
    }
    match op {
        BinOp::Eq | BinOp::Ne => equal(l, r).map(|_| Operand::Flag),
        BinOp::Lt | BinOp::Ge => less(l, r).map(|_| Operand::Flag),
        BinOp::Gt | BinOp::Le => less(r, l).map(|_| Operand::Flag),
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => match (l, r) {
            (Operand::Whole, Operand::Whole) => Ok(Operand::Whole),
            // A narrower operand widens to meet a wider one (LN-1403).
            (Operand::Whole | Operand::Wide(_), Operand::Whole | Operand::Wide(_)) => {
                Ok(Operand::wider(l, r))
            }
            (Operand::Float, Operand::Float) => Ok(Operand::Float),
            (Operand::Float32, Operand::Float32) => Ok(Operand::Float32),
            (Operand::Float, Operand::Float32) | (Operand::Float32, Operand::Float) => {
                Err(widths(l, r))
            }
            (Operand::Whole | Operand::Wide(_), Operand::Float | Operand::Float32)
            | (Operand::Float | Operand::Float32, Operand::Whole | Operand::Wide(_)) => {
                Err(mixed(l, r))
            }
            _ => Err(Fault::new(
                "L1010",
                format!(
                    "arithmetic needs numbers, found a {} and a {}",
                    l.kind(),
                    r.kind()
                ),
            )),
        },
        BinOp::Rem | BinOp::Mod => match (l, r) {
            (Operand::Whole, Operand::Whole) => Ok(Operand::Whole),
            (Operand::Whole | Operand::Wide(_), Operand::Whole | Operand::Wide(_)) => {
                Ok(Operand::wider(l, r))
            }
            _ => Err(Fault::new(
                "L1010",
                format!("`{}` needs whole numbers", op.symbol()),
            )),
        },
        // `xor` of two flags (LN-144): true when exactly one is true. It
        // never stops early, since both sides decide it.
        BinOp::Xor if l == Operand::Flag => match r {
            Operand::Flag => Ok(Operand::Flag),
            _ => Err(condition(r)),
        },
        BinOp::Xor
        | BinOp::ShiftLeft
        | BinOp::ShiftRight
        | BinOp::RotateLeft
        | BinOp::RotateRight
        | BinOp::WrapAdd
        | BinOp::WrapSub
        | BinOp::WrapMul => Err(Fault::new(
            "L1010",
            format!("`{}` needs bit patterns, found a {}", op.symbol(), l.kind()),
        )
        .help("bit operations work on `__bits8/16/32/64` values")),
        BinOp::And | BinOp::Or => logic(op, l, r),
    }
}

/// A float and a whole number in one operation (R59): never mixed.
pub fn mixed(l: Operand, r: Operand) -> Fault {
    Fault::new(
        "L1010",
        format!(
            "arithmetic needs two numbers of one kind, found a {} and a {}",
            l.kind(),
            r.kind()
        ),
    )
    .help("make a float of a whole number with `to_float(n)`, or a whole number of a float with a rounding method: `x.round_nearest_even()`")
}

/// A binary32 and a binary64 float in one operation (LN-620): never
/// mixed, since either way one of them would round unseen (L0899 when
/// checking).
pub fn widths(l: Operand, r: Operand) -> Fault {
    Fault::new(
        "L1010",
        format!(
            "binary32 and binary64 floats don't meet in one operation, found a {} and a {}",
            l.kind(),
            r.kind()
        ),
    )
    .help("store one in a name of the other's width first: to binary64 exactly, to binary32 with `.round_nearest_even()`")
}

/// Floats are compared only with `compare` (R17, R20, LN-025).
pub fn float_order() -> Fault {
    Fault::new(
        "L1010",
        "a float is compared only with `compare`, never with `==`, `!=`, `<`, `<=`, `>` or `>=`",
    )
    .help("`start context_x on compare(a, b) { above { ... } overlap { ... } below { ... } } end context_x;` (R20)")
}

/// `l and r`, `l or r`: on conditions they stop early and give a
/// condition (the right side must be one); on bit patterns they work per
/// bit.
pub fn logic(op: BinOp, l: Operand, r: Operand) -> Rule {
    match l {
        Operand::Flag => match r {
            Operand::Flag => Ok(Operand::Flag),
            _ => Err(condition(r)),
        },
        _ => bits(op, l, r),
    }
}

/// The error for a value used as a condition that isn't one.
pub fn condition(found: Operand) -> Fault {
    Fault::new(
        "L1010",
        format!("expected a condition, found a {}", found.kind()),
    )
}

/// `a == b` (`operators::equal`): any two values of the same kind, bit
/// patterns of one width, and `null` with anything.
pub fn equal(a: Operand, b: Operand) -> Rule {
    use Operand::*;
    match (a, b) {
        (Null, _) | (_, Null) => Ok(Flag),
        (Float | Float32, _) | (_, Float | Float32) => Err(float_order()),
        (
            Bits {
                width: wx,
                literal: _,
            },
            Bits {
                width: wy,
                literal: _,
            },
        ) => {
            if wx != 0 && wy != 0 && wx != wy {
                return Err(Fault::new(
                    "L1017",
                    format!("cannot compare {wx}-bit and {wy}-bit patterns"),
                ));
            }
            Ok(Flag)
        }
        (Collection(_), Collection(_)) => Ok(Flag),
        // Whole numbers of different widths (LN-1403).
        (Whole | Wide(_), Whole | Wide(_)) => Ok(Flag),
        // Text against characters, through a window as long as the text
        // (LN-233): the lengths are checked as an array's are.
        (Text, Array) | (Array, Text) => Ok(Flag),
        _ if std::mem::discriminant(&a) == std::mem::discriminant(&b) => Ok(Flag),
        _ => Err(Fault::new(
            "L1010",
            format!("cannot compare a {} and a {}", a.kind(), b.kind()),
        )),
    }
}

/// `a < b` (`operators::less`): whole numbers, or characters.
pub fn less(a: Operand, b: Operand) -> Rule {
    match (a, b) {
        (Operand::Whole | Operand::Wide(_), Operand::Whole | Operand::Wide(_))
        | (Operand::Character, Operand::Character) => Ok(Operand::Flag),
        // Two members of one ordered choice, by position (LN-300); the
        // checker sees that the choice is the same and is `ordered`.
        (Operand::Choice, Operand::Choice) => Ok(Operand::Flag),
        (Operand::Float | Operand::Float32, _) | (_, Operand::Float | Operand::Float32) => {
            Err(float_order())
        }
        _ => Err(Fault::new(
            "L1010",
            format!("cannot order a {} and a {}", a.kind(), b.kind()),
        )),
    }
}

/// The operators on bit patterns (`operators::bits_op`).
pub fn bits(op: BinOp, l: Operand, r: Operand) -> Rule {
    let Operand::Bits {
        width: wa,
        literal: la,
    } = l
    else {
        return Err(Fault::new(
            "L1010",
            format!("`{}` needs bit patterns", op.symbol()),
        ));
    };
    if is_shift(op) {
        if r != Operand::Whole {
            return Err(Fault::new(
                "L1010",
                "a shift or rotation amount is a number of bits",
            ));
        }
        if wa == 0 {
            return Err(Fault::new(
                "L1017",
                "store the literal in a `__bitsN` value before shifting it",
            ));
        }
        return Ok(Operand::bits(wa));
    }
    let Operand::Bits {
        width: wb,
        literal: lb,
    } = r
    else {
        return Err(Fault::new(
            "L1010",
            format!(
                "`{}` needs two bit patterns, found a {}",
                op.symbol(),
                r.kind()
            ),
        )
        .help("convert numbers with `to_bits32(n)`; write literals as `0x...`"));
    };
    let width = match (wa, wb) {
        (0, w) | (w, 0) => w,
        (x, y) if x == y => x,
        (x, y) => {
            return Err(Fault::new(
                "L1017",
                format!("cannot combine {x}-bit and {y}-bit patterns"),
            ))
        }
    };
    if width == 0 {
        return Err(Fault::new(
            "L1017",
            "store a literal in a `__bitsN` value first",
        ));
    }
    let m = mask(width);
    if la.unwrap_or(0) > m || lb.unwrap_or(0) > m {
        return Err(Fault::new(
            "L1017",
            format!("a literal does not fit in {width} bits"),
        ));
    }
    match op {
        BinOp::And | BinOp::Or | BinOp::Xor | BinOp::WrapAdd | BinOp::WrapSub | BinOp::WrapMul => {
            Ok(Operand::bits(width))
        }
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div(_) => Err(Fault::new(
            "L1010",
            format!("`{}` is not defined on bit patterns", op.symbol()),
        )
        .help("bit patterns wrap: use `+%`, `-%`, `*%`")),
        _ => Err(Fault::new(
            "L1010",
            format!("`{}` is not defined on bit patterns", op.symbol()),
        )),
    }
}

/// `-x` and `not x`.
pub fn unary(op: UnOp, x: Operand) -> Rule {
    match (op, x) {
        (UnOp::Neg, Operand::Whole) => Ok(Operand::Whole),
        (UnOp::Neg, Operand::Wide(w)) => Ok(Operand::Wide(w)),
        (UnOp::Neg, Operand::Float) => Ok(Operand::Float),
        (UnOp::Neg, Operand::Float32) => Ok(Operand::Float32),
        (UnOp::Not, Operand::Flag) => Ok(Operand::Flag),
        (UnOp::Not, Operand::Bits { width, .. }) if width != 0 => Ok(Operand::bits(width)),
        _ => Err(Fault::new(
            "L1010",
            format!("invalid operand: a {}", x.kind()),
        )),
    }
}

/// A value stored where a `__bits{width}` value is held, as a declaration
/// sizes it (`value::size_bits`).
pub fn size_bits(v: Operand, width: u8) -> Rule {
    match v {
        Operand::Null => Ok(Operand::Null),
        Operand::Bits {
            width: 0,
            literal: value,
        } => {
            let value = value.unwrap_or(0);
            if value <= mask(width) {
                Ok(Operand::bits(width))
            } else {
                Err(Fault::new(
                    "L1017",
                    format!("0x{value:x} does not fit in {width} bits"),
                ))
            }
        }
        Operand::Bits { width: w, .. } if w == width => Ok(v),
        Operand::Bits { width: w, .. } => Err(Fault::new(
            "L1017",
            format!("a {w}-bit pattern can't be stored as {width} bits"),
        )
        .help(format!(
            "convert explicitly with `to_bits{width}(to_count(x))`"
        ))),
        // An array's items are sized one by one: by the type alone, every
        // one fits or none does, and the engines check each.
        Operand::Array => Ok(Operand::Array),
        Operand::Text => Ok(Operand::Text),
        other => Err(Fault::new(
            "L1010",
            format!(
                "a `__bits{width}` value needs a bit pattern, found a {}",
                other.kind()
            ),
        )
        .help("write `0x...`/`0b...`, or convert with `to_bits32(n)`")),
    }
}

/// A single value `v` stored where a `want` is held (`value::store_into`):
/// the same kind, a bit pattern of the same width, a character into text,
/// and `null` anywhere (the checker allows it only in nullable names).
pub fn store(want: Operand, v: Operand) -> Result<(), Fault> {
    if v == Operand::Null || want == Operand::Null {
        return Ok(());
    }
    if let (Operand::Collection(_), Operand::Collection(_)) = (want, v) {
        return Ok(());
    }
    if let Operand::Bits { width, .. } = want {
        if let Operand::Bits { .. } = v {
            return size_bits(v, width).map(|_| ());
        }
    }
    // A single character stored in text is a text of one (R21), and
    // text stored in a character array of its length is its characters
    // (LN-234).
    if (want, v) == (Operand::Text, Operand::Array) {
        return Err(text_from_characters());
    }
    let v = match (want, v) {
        (Operand::Text, Operand::Character) => Operand::Text,
        // A whole number widens, or narrows where its range is checked
        // (LN-1403).
        (Operand::Wide(w), Operand::Whole | Operand::Wide(_)) => Operand::Wide(w),
        (Operand::Whole, Operand::Wide(_)) => Operand::Whole,
        (Operand::Array, Operand::Text) => Operand::Array,
        (_, v) => v,
    };
    if std::mem::discriminant(&want) != std::mem::discriminant(&v) {
        return Err(Fault::new(
            "L1010",
            format!(
                "cannot store a {} where a {} is held",
                v.kind(),
                want.kind()
            ),
        ));
    }
    Ok(())
}

/// A character array stored where text is held (LN-195): a hole makes
/// text of it (LN-234).
pub fn text_from_characters() -> Fault {
    Fault::new("L1010", "cannot store a array where a text is held")
        .help("a hole makes text of a character array: `\"{row__character}\"` (LN-234)")
}

/// The bits a pattern of `width` can hold.
pub fn mask(width: u8) -> u64 {
    crate::value::mask(width)
}

/// What a built-in function gives, from its arguments' types, or the
/// error it stops with on these types (`builtins::run`). Process
/// built-ins and those giving arrays or records are typed in `typed.rs`.
pub fn builtin(name: &str, args: &[Operand]) -> Option<Rule> {
    let whole = |a: Operand| match a {
        Operand::Whole => Ok(()),
        // LN-1403: a built-in that takes a number takes a 64-bit one,
        // but for `minimum`, `maximum`, `absolute_value` and `to_count`.
        Operand::Wide(w) => Err(Fault::new(
            "L1010",
            format!("expected a 64-bit number, found one of {w} bits"),
        )
        .help("store it where a range of 64 bits is declared first, which checks that it fits")),
        a => Err(Fault::new(
            "L1010",
            format!("expected a number, found a {}", a.kind()),
        )),
    };
    let first = args.first().copied().unwrap_or(Operand::Unknown);
    Some(match name {
        "character_code" => match first {
            Operand::Character => Ok(Operand::Whole),
            a => Err(Fault::new(
                "L1010",
                format!("expected a character, found a {}", a.kind()),
            )),
        },
        "character_from_code" => whole(first).map(|_| Operand::Character),
        "minimum" | "maximum" => {
            let second = args.get(1).copied().unwrap_or(Operand::Unknown);
            less(first, second).map(|_| {
                if matches!(first, Operand::Wide(_)) || matches!(second, Operand::Wide(_)) {
                    Operand::wider(first, second)
                } else {
                    first
                }
            })
        }
        "to_bits8" => whole(first).map(|_| Operand::bits(8)),
        "to_bits16" => whole(first).map(|_| Operand::bits(16)),
        "to_bits32" => whole(first).map(|_| Operand::bits(32)),
        "to_bits64" => whole(first).map(|_| Operand::bits(64)),
        "to_byte" => match first {
            Operand::Whole | Operand::Character => Ok(Operand::bits(8)),
            a => Err(Fault::new(
                "L1010",
                format!("expected a number or a character, found a {}", a.kind()),
            )),
        },
        "to_count" => match first {
            Operand::Bits { .. } | Operand::Whole => Ok(Operand::Whole),
            Operand::Wide(w) => Ok(Operand::Wide(w)),
            a => Err(Fault::new(
                "L1010",
                format!("expected a bit pattern or a number, found a {}", a.kind()),
            )),
        },
        "absolute_value" if matches!(first, Operand::Wide(_)) => Ok(first),
        "absolute_value" => whole(first).map(|_| Operand::Whole),
        // A 128-bit one too (LN-1575).
        "to_float" if matches!(first, Operand::Wide(_)) => Ok(Operand::Float),
        crate::floats::TO_FLOAT32 if matches!(first, Operand::Wide(_)) => Ok(Operand::Float32),
        "to_float" => whole(first).map(|_| Operand::Float),
        crate::floats::TO_FLOAT32 => whole(first).map(|_| Operand::Float32),
        // LN-923: a fixed-point value's stored whole number and its
        // delta's N; a float and the destination's N.
        crate::floats::FIXED_TO_FLOAT | crate::floats::FIXED_TO_FLOAT32 => {
            let second = args.get(1).copied().unwrap_or(Operand::Unknown);
            // A 128-bit one too (LN-1573).
            let stored = if matches!(first, Operand::Wide(_)) {
                Ok(())
            } else {
                whole(first)
            };
            stored.and_then(|_| whole(second)).map(|_| {
                if name == crate::floats::FIXED_TO_FLOAT {
                    Operand::Float
                } else {
                    Operand::Float32
                }
            })
        }
        n if crate::floats::to_fixed_rounding(n).is_some() => {
            let second = args.get(1).copied().unwrap_or(Operand::Unknown);
            match first {
                Operand::Float | Operand::Float32 => whole(second).map(|_| Operand::Whole),
                a => Err(Fault::new(
                    "L1010",
                    format!("expected a float, found a {}", a.kind()),
                )),
            }
        }
        "square_root" => match first {
            Operand::Float => Ok(Operand::Float),
            Operand::Float32 => Ok(Operand::Float32),
            a => Err(Fault::new(
                "L1010",
                format!("expected a float, found a {}", a.kind()),
            )),
        },
        // `on compare(a, b)` (R20): two whole numbers or two floats.
        "compare" => {
            let second = args.get(1).copied().unwrap_or(Operand::Unknown);
            match (first, second) {
                (Operand::Whole | Operand::Wide(_), Operand::Whole | Operand::Wide(_))
                | (Operand::Float, Operand::Float)
                | (Operand::Float32, Operand::Float32) => Ok(Operand::Choice),
                (Operand::Float, Operand::Float32) | (Operand::Float32, Operand::Float) => {
                    Err(widths(first, second))
                }
                (Operand::Whole | Operand::Wide(_), Operand::Float | Operand::Float32)
                | (Operand::Float | Operand::Float32, Operand::Whole | Operand::Wide(_)) => {
                    Err(mixed(first, second))
                }
                (a, b) => Err(Fault::new(
                    "L1010",
                    format!(
                        "`compare` needs two numbers, found a {} and a {}",
                        a.kind(),
                        b.kind()
                    ),
                )),
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::Rounding;
    use crate::value::Value;
    use std::rc::Rc;

    /// One value of each operand, as the engines hold it.
    fn sample(o: Operand) -> Value {
        match o {
            Operand::Whole => Value::Int(1),
            Operand::Wide(_) => Value::Wide(1),
            Operand::Float => Value::Float(1.5),
            Operand::Float32 => Value::Float32(1.5),
            Operand::Character => Value::Char(b'a'),
            Operand::Flag => Value::Bool(true),
            Operand::Bits { width, literal } => Value::Bits {
                value: literal.unwrap_or(0),
                width,
            },
            Operand::Choice => Value::Choice {
                index: 0,
                member: Rc::from(""),
            },
            Operand::Array => Value::array(vec![]),
            Operand::Text => Value::text_of(b""),
            Operand::Null => Value::Null,
            Operand::Record | Operand::Collection(_) | Operand::Unknown => {
                unreachable!("not sampled")
            }
        }
    }

    fn of(v: &Value) -> Operand {
        match v {
            Value::Int(_) => Operand::Whole,
            Value::Wide(_) => Operand::Wide(Width::W128),
            Value::Float(_) => Operand::Float,
            Value::Float32(_) => Operand::Float32,
            Value::Char(_) => Operand::Character,
            Value::Bool(_) => Operand::Flag,
            Value::Bits { width, .. } => Operand::bits(*width),
            Value::Array(a) if a.is_text() => Operand::Text,
            Value::Array(_) => Operand::Array,
            Value::Null => Operand::Null,
            Value::Choice { .. } => Operand::Choice,
            _ => Operand::Unknown,
        }
    }

    fn operands() -> Vec<Operand> {
        let mut all = vec![
            Operand::Whole,
            Operand::Wide(Width::W128),
            Operand::Float,
            Operand::Float32,
            Operand::Character,
            Operand::Flag,
            Operand::Choice,
            Operand::Array,
            Operand::Text,
            Operand::Null,
        ];
        for width in [0, 8, 16, 32, 64] {
            all.push(Operand::bits(width));
        }
        for literal in [0x0f, 0x1ff, 0x1_0000, 0x1_0000_0000] {
            all.push(Operand::Bits {
                width: 0,
                literal: Some(literal),
            });
        }
        all
    }

    fn same(rule: Rule, engine: crate::value::R<Value>, what: &str) {
        match (rule, engine) {
            (Ok(t), Ok(v)) => assert_eq!(t.ty(), of(&v).ty(), "{what}"),
            (Err(f), Err(d)) => {
                assert_eq!((f.code, &f.message), (d.code, &d.message), "{what}");
                assert_eq!(f.help.as_deref(), d.help.as_deref(), "{what}");
            }
            (r, e) => panic!("{what}: the rule gives {r:?}, the engines {e:?}"),
        }
    }

    const OPS: [BinOp; 23] = [
        BinOp::Add,
        BinOp::Sub,
        BinOp::Mul,
        BinOp::Div(Rounding::TowardZero),
        BinOp::Eq,
        BinOp::Ne,
        BinOp::Lt,
        BinOp::Le,
        BinOp::Gt,
        BinOp::Ge,
        BinOp::And,
        BinOp::Or,
        BinOp::Xor,
        BinOp::ShiftLeft,
        BinOp::ShiftRight,
        BinOp::RotateLeft,
        BinOp::RotateRight,
        BinOp::WrapAdd,
        BinOp::WrapSub,
        BinOp::WrapMul,
        BinOp::Rem,
        BinOp::Mod,
        BinOp::Div(Rounding::Exact),
    ];

    #[test]
    fn rules_agree_with_the_engines() {
        let span = Span::default();
        for l in operands() {
            for r in operands() {
                for op in OPS {
                    let what = format!("{l:?} {} {r:?}", op.symbol());
                    if matches!(op, BinOp::And | BinOp::Or) {
                        // The VM: a condition on the left stops early and
                        // needs a condition on the right; anything else is
                        // per bit.
                        let engine = match sample(l) {
                            Value::Bool(_) => match sample(r) {
                                Value::Bool(b) => Ok(Value::Bool(b)),
                                v => Err(crate::value::rt(
                                    "L1010",
                                    span,
                                    format!("expected a condition, found a {}", v.kind()),
                                )),
                            },
                            lv => crate::operators::bits_op(op, lv, sample(r), span),
                        };
                        same(logic(op, l, r), engine, &what);
                        continue;
                    }
                    let engine = crate::operators::binary(op, sample(l), sample(r), span);
                    same(binary(op, l, r), engine, &what);
                }
                // Text and arrays hold one character.
                let mut want = match l {
                    Operand::Array => Value::array(vec![]),
                    Operand::Text => Value::text(b"a", 1),
                    _ => sample(l),
                };
                let engine = crate::value::store_into(&mut want, sample(r), span);
                let rule = store(l, r).map(|_| l);
                same(
                    rule,
                    engine.map(|_| sample(l)),
                    &format!("store {r:?} in {l:?}"),
                );
                for name in [
                    "character_code",
                    "character_from_code",
                    "to_bits8",
                    "to_bits16",
                    "to_bits32",
                    "to_bits64",
                    "to_byte",
                    "to_count",
                    "absolute_value",
                    "to_float",
                    crate::floats::TO_FLOAT32,
                    "square_root",
                ] {
                    let id = crate::builtins::Id::from_name(name).unwrap();
                    let engine = run(id, vec![sample(l)]);
                    let rule = builtin(name, &[l]).unwrap();
                    same(rule, engine, &format!("{name}({l:?})"));
                }
                for name in ["minimum", "maximum", "compare"] {
                    let id = crate::builtins::Id::from_name(name).unwrap();
                    let engine = run(id, vec![sample(l), sample(r)]);
                    let rule = builtin(name, &[l, r]).unwrap();
                    same(rule, engine, &format!("{name}({l:?}, {r:?})"));
                }
            }
            for op in [UnOp::Neg, UnOp::Not] {
                let engine = match (op, sample(l)) {
                    (UnOp::Neg, Value::Int(i)) => crate::operators::negate(i, span),
                    (UnOp::Neg, Value::Wide(i)) => crate::operators::negate_wide(i, span),
                    (UnOp::Neg, Value::Float(x)) => Ok(Value::Float(-x)),
                    (UnOp::Neg, Value::Float32(x)) => Ok(Value::Float32(-x)),
                    (UnOp::Not, Value::Bool(b)) => Ok(Value::Bool(!b)),
                    (UnOp::Not, Value::Bits { value, width }) if width != 0 => {
                        Ok(Value::Bits { value, width })
                    }
                    (_, v) => Err(crate::value::rt(
                        "L1010",
                        span,
                        format!("invalid operand: a {}", v.kind()),
                    )),
                };
                same(unary(op, l), engine, &format!("{op:?} {l:?}"));
            }
            for width in [8, 16, 32, 64] {
                let engine = crate::value::size_bits(sample(l), width, span);
                same(
                    size_bits(l, width),
                    engine,
                    &format!("{l:?} as bits{width}"),
                );
            }
        }
    }

    fn run(id: crate::builtins::Id, args: Vec<Value>) -> crate::value::R<Value> {
        let mut out = Vec::new();
        let mut process = crate::process::Process::real(Vec::new());
        let world = crate::builtins::World {
            out: &mut out,
            base_dir: std::path::Path::new("."),
            process: &mut process,
            records: &|_| None,
        };
        crate::builtins::run(id, args, world, Span::default()).map(|v| v.unwrap())
    }
}
