//! A library C calls (R54, LN-023, design notes 13.4): each routine a
//! package's `.liner` lists, behind a wrapper that follows the target's C
//! calling convention, with an initialization entry point, the boundary's
//! checks, and a C header describing it all.
//!
//! **The wrapper.** Each exported routine `f` of package `p` becomes the C
//! function `p_f`, which returns a status (`int32_t`) and gives the
//! routine's result, if any, through a pointer its caller passes last.
//! The wrapper:
//! 1. saves every register the C convention says a callee keeps (System V:
//!    rbx, rbp, r12 to r15; Microsoft x64: rdi and rsi too; Lane's code
//!    uses only xmm0 and xmm1, so xmm6 to xmm15 are never touched), and
//!    stores its register arguments in its frame;
//! 2. moves the library from ready to busy in one `lock cmpxchg`: before
//!    `p__init` that fails as `P__NOT_INITIALISED`, during another call
//!    (a signal handler, a second thread) as `P__BUSY`, after a stop as
//!    `P__HALTED`; none of them runs any Lane code;
//! 3. copies each record argument into its frame on Lane's own stack (a
//!    static block sized from the call graph as an executable's) field by
//!    field over zeroes (Lane compares records by their bytes, so C's
//!    padding never reaches Lane), a nullable argument too, with its
//!    presence byte (all zeroes for null), and checks every argument
//!    against its type and declared range (a flag is 0 or 1, a character
//!    0 to 127, a member of a choice one of its positions, a float finite,
//!    a whole number in its range, a pointer not null, a length not
//!    negative), each element of an array and each field of a record
//!    too, the copies where there are copies: the first that fails
//!    returns `P__BAD_ARGUMENT`, with its C position (1 for the first
//!    argument) in `p__detail()`, and nothing has run;
//! 4. moves to Lane's stack (on Windows the thread's stack bounds in its
//!    TEB are moved with it, as a fibre library does), and calls the
//!    routine as Lane code calls it (`stmts.rs`: one word per scalar, a
//!    record's address, an array's address and lengths, the result's
//!    address last);
//! 5. writes what Lane printed, and moves back; then copies the result
//!    to C's buffer (and an array's length, or whether a nullable result
//!    is present, to the place after it) and returns `P__OK`.
//!
//! An array argument is read in place, for the call only: Lane has no
//! pointers, so it can't keep one (LN-2324).
//!
//! **A stop** (a failed run-time check, L10xx) writes its message to
//! standard error as a program's does, then, instead of ending the
//! process, returns from the wrapper with `P__STOPPED`, the stop's code
//! (1040 for L1040) in `p__detail()`. The library is then halted: every
//! call returns `P__HALTED` until `p__init` sets its static data up again
//! (LN-2322). A failed write to standard output returns
//! `P__OUTPUT_FAILED` the same way.

use super::*;
use crate::native::object::Export as ObjExport;
use crate::native::runtime::LibraryHooks;

/// The library's states, in its state word.
const NOT_INITIALISED: i32 = 0;
const READY: i32 = 1;
const BUSY: i32 = 2;
const HALTED_STATE: i32 = 3;

/// The statuses a wrapper returns (`P__OK` ...).
pub const STATUSES: [(&str, i32, &str); 7] = [
    ("OK", 0, "the call ran; its result, if any, was written"),
    (
        "NOT_INITIALISED",
        1,
        "the library's initialization has not run: call `P__init` first",
    ),
    (
        "BAD_ARGUMENT",
        2,
        "an argument is outside its type or range: `P__detail()` is its position, 1 for the first; nothing ran",
    ),
    (
        "STOPPED",
        3,
        "a run-time check stopped the call (its message is on standard error): `P__detail()` is its code, 1040 for L1040; the library is halted until `P__init` runs again",
    ),
    (
        "BUSY",
        4,
        "another call is running (a signal handler or a second thread): the library runs one call at a time; nothing ran",
    ),
    (
        "HALTED",
        5,
        "an earlier call stopped: call `P__init` to set the library up again; `P__detail()` is still the stop's code; nothing ran",
    ),
    (
        "OUTPUT_FAILED",
        6,
        "standard output could not be written; the library is halted until `P__init` runs again",
    ),
];
const OK: i32 = 0;
const S_NOT_INITIALISED: i32 = 1;
const S_BAD_ARGUMENT: i32 = 2;
const S_STOPPED: i32 = 3;
const S_BUSY: i32 = 4;
const S_HALTED: i32 = 5;
const S_OUTPUT_FAILED: i32 = 6;

/// The most argument words a wrapper passes to a Lane routine.
const MAX_WORDS: usize = 64;
/// The C frame's spill area: six general registers, then eight xmm.
const SPILL: i32 = 0x70;
const C_FRAME: u32 = 0x78;

/// One routine to export: its index in the IR's functions, and its Lane
/// signature as the `.liner` writes it (for the header's comment).
pub struct Exported {
    pub func: usize,
    pub signature: String,
    /// Each parameter's, then the result's, fixed-point delta 1/N and range
    /// in steps, `(N, low, high)`, when it is a fixed-point number whose
    /// range is written in numbers (LN-2327): the IR keeps neither.
    pub fixed: Vec<Option<FixedSteps>>,
    pub fixed_result: Option<FixedSteps>,
}

/// A fixed-point value at the boundary: the N of its delta 1/N, and its
/// range in steps of the delta.
pub type FixedSteps = (u64, i128, i128);

/// What a library build gives: the object file, the C header, and sizes.
pub struct LibraryOutput {
    pub object: Vec<u8>,
    pub header: String,
    pub code_bytes: usize,
    pub stack_bytes: u64,
    pub symbols: Vec<String>,
    /// What a proven build checks (`--checks none`, LN-2335): the
    /// run-time checks the code keeps and the stops it reaches.
    pub trace: listing::Trace,
}

/// What the boundary needs that the IR doesn't keep: each record field's
/// declared range, by record and field (lowercased); and each fixed-point
/// field's delta and range in steps (LN-2327).
#[derive(Default)]
pub struct FieldRanges {
    pub whole: HashMap<(String, String), (i128, i128)>,
    pub fixed: HashMap<(String, String), FixedSteps>,
}

impl FieldRanges {
    /// A whole-number field's range.
    pub fn get(&self, key: &(String, String)) -> Option<&(i128, i128)> {
        self.whole.get(key)
    }

    /// What the field `name` of record `record` crosses as, a fixed-point
    /// one included.
    fn leaf_of(&self, cg: &Cg<'_>, sc: Sc, record: &str, name: &str) -> Option<BLeaf> {
        let key = (record.to_string(), name.to_string());
        cg.boundary_leaf(sc, name, self.get(&key).copied())
            .or_else(|| {
                let f = self.fixed.get(&key)?;
                (sc == Sc::Int).then_some(BLeaf::Fixed(*f))
            })
    }
}

/// A C argument's machine class.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum CClass {
    Int,
    Sse,
}

/// How one C argument is read: its class and width in bytes.
#[derive(Clone, Copy, Debug)]
struct CArg {
    class: CClass,
}

/// What a scalar crosses as.
#[derive(Clone, Debug)]
enum BLeaf {
    Whole(Option<(i128, i128)>),
    /// A fixed-point number (LN-108), as its stored whole number of steps
    /// of 1/N: checked against its range in steps, as a whole number is.
    Fixed(FixedSteps),
    Float,
    Float32,
    Flag,
    Character,
    Bits(u8),
    Choice(u16, u32),
}

/// One parameter at the boundary.
#[derive(Clone, Debug)]
enum BParam {
    Scalar(BLeaf),
    Record(Sc),
    /// A nullable value (`sc`, Lane's: the value, then a presence byte)
    /// of a scalar (`leaf`) or a record (`leaf` none): C passes a pointer
    /// to the value, or null for null (LN-2328).
    Nullable {
        sc: Sc,
        base: Sc,
        leaf: Option<BLeaf>,
    },
    /// An array of scalars: its element, its number of dimensions, text
    /// (which takes its capacity after its length), and steps (a
    /// parameter that may be passed a view with steps of its own).
    Array {
        elem: BLeaf,
        sc: Sc,
        dims: usize,
        text: bool,
        steps: bool,
    },
}

/// The result at the boundary.
#[derive(Clone, Debug)]
enum Result_ {
    None,
    Scalar(BLeaf, Sc),
    Record(Sc),
    /// A nullable value, as `BParam::Nullable`: C passes a place for the
    /// value and one for whether there is one.
    Nullable {
        sc: Sc,
        base: Sc,
        leaf: Option<BLeaf>,
    },
    /// An array: C passes a buffer of its lengths (LN-2328). When
    /// `varying`, its one length is known only when running (text, or an
    /// array whose `return`s differ in length, LN-452): `dims` is the
    /// longest, and C passes a place for the length too.
    Array {
        elem: BLeaf,
        sc: Sc,
        dims: Vec<u64>,
        varying: bool,
        text: bool,
    },
}

impl Result_ {
    /// Bytes the result takes in Lane's frame (and in C's buffer).
    fn bytes(&self) -> u64 {
        match self {
            Result_::Record(sc) | Result_::Nullable { sc, .. } => u64::from(sc.size()),
            Result_::Array { sc, dims, .. } => dims
                .iter()
                .fold(u64::from(sc.size()), |n, d| n.saturating_mul(*d)),
            _ => 8,
        }
    }
}

/// The most an array result may take: Lane's frame holds it.
const MAX_RESULT_BYTES: u64 = 1 << 24;

/// One export, worked out.
struct Plan {
    func: usize,
    c_name: String,
    params: Vec<BParam>,
    result: Result_,
    signature: String,
}

fn refuse(span: Span, msg: String, help: &str) -> Diagnostic {
    Diagnostic::error("L1421", span, msg).with_help(help.to_string())
}

/// The C type a scalar crosses as.
fn c_scalar(leaf: &BLeaf, prefix: &str, choices: &[String]) -> String {
    match leaf {
        BLeaf::Whole(_) | BLeaf::Fixed(_) => "int64_t".into(),
        BLeaf::Float => "double".into(),
        BLeaf::Float32 => "float".into(),
        BLeaf::Flag => "uint8_t".into(),
        BLeaf::Character => "char".into(),
        BLeaf::Bits(w) => format!("uint{w}_t"),
        BLeaf::Choice(id, _) => format!("{prefix}_{}", choices[*id as usize]),
    }
}

/// A comment saying what values a scalar may take.
fn leaf_note(leaf: &BLeaf) -> String {
    match leaf {
        BLeaf::Whole(Some((lo, hi))) => format!("{} .. {}", group(*lo), group(*hi)),
        BLeaf::Whole(None) => "any".into(),
        BLeaf::Fixed((den, lo, hi)) => format!(
            "steps of {} ({} .. {} steps: {} .. {})",
            crate::fixed::delta_text(*den),
            group(*lo),
            group(*hi),
            crate::fixed::show(*lo, *den),
            crate::fixed::show(*hi, *den)
        ),
        BLeaf::Float => "finite".into(),
        BLeaf::Float32 => "finite".into(),
        BLeaf::Flag => "0 false, 1 true".into(),
        BLeaf::Character => "0 .. 127".into(),
        BLeaf::Bits(_) => "any bits".into(),
        BLeaf::Choice(_, n) => format!("0 .. {}", n - 1),
    }
}

/// A number with `_` between groups of three digits, as Lane writes it.
fn group(v: i128) -> String {
    let digits = v.unsigned_abs().to_string();
    let mut out = String::new();
    for (k, c) in digits.chars().enumerate() {
        if k > 0 && (digits.len() - k).is_multiple_of(3) {
            out.push('_');
        }
        out.push(c);
    }
    if v < 0 {
        format!("-{out}")
    } else {
        out
    }
}

impl<'p> Cg<'p> {
    /// The boundary type of a scalar of machine type `sc` named `name`
    /// with declared range `range`; `None` if it can't cross.
    fn boundary_leaf(&self, sc: Sc, name: &str, range: Option<(i128, i128)>) -> Option<BLeaf> {
        Some(match sc {
            // A fixed-point value (LN-108) crosses as its stored whole
            // number once its range is in steps (LN-2327); not yet.
            Sc::Int if names::unit(name).is_some_and(|u| u.ends_with("_q") || u == "q") => {
                return None
            }
            Sc::Int => BLeaf::Whole(range),
            Sc::Float => BLeaf::Float,
            Sc::Float32 => BLeaf::Float32,
            Sc::Bool => BLeaf::Flag,
            Sc::Char => BLeaf::Character,
            Sc::Bits(w) if w > 0 => BLeaf::Bits(w),
            Sc::Choice(id) => BLeaf::Choice(id, self.choices[id as usize].len() as u32),
            _ => return None,
        })
    }

    /// Whether every field of record `sc` can cross, and why not.
    fn record_crosses(&self, sc: Sc, ranges: &FieldRanges, depth: u32) -> Result<(), String> {
        let Some(AggKind::Record { text, fields }) = self.agg_kind(sc).cloned() else {
            return Err("it is not a record".into());
        };
        if depth > 8 {
            return Err(format!("record `{text}` nests too deeply"));
        }
        for f in &fields {
            if f.coll.is_some() {
                return Err(format!("field `{}` of `{text}` is a collection", f.norm));
            }
            if f.dims.len() > 1 {
                return Err(format!(
                    "field `{}` of `{text}` is an array of more than one dimension",
                    f.norm
                ));
            }
            match f.elem {
                Sc::Agg(..) => match self.agg_kind(f.elem) {
                    Some(AggKind::Record { .. }) if f.dims.is_empty() => {
                        self.record_crosses(f.elem, ranges, depth + 1)?
                    }
                    Some(AggKind::Text(_)) if f.dims.is_empty() => {}
                    _ => {
                        return Err(format!(
                            "field `{}` of `{text}` is a nullable value, a wide number, or an array of records or texts",
                            f.norm
                        ))
                    }
                },
                Sc::Int => {
                    let rec = text.to_ascii_lowercase();
                    match ranges.leaf_of(self, Sc::Int, &rec, &f.norm) {
                        None => {
                            return Err(format!(
                                "field `{}` of `{text}` is a fixed-point number whose range isn't written in numbers (LN-2327)",
                                f.norm
                            ))
                        }
                        Some(BLeaf::Fixed(_)) => continue,
                        Some(_) => {}
                    }
                    if ranges.get(&(rec, f.norm.clone())).is_none() {
                        return Err(format!(
                            "field `{}` of `{text}` has no range of constants to check it against",
                            f.norm
                        ));
                    }
                }
                s if self.boundary_leaf(s, &f.norm, None).is_some() => {}
                _ => return Err(format!("field `{}` of `{text}` can't cross", f.norm)),
            }
        }
        Ok(())
    }

    /// What a nullable value of `base` crosses as: `Some(leaf)` for a
    /// scalar, `None` for a record; or why it can't.
    fn nullable_crosses(
        &self,
        base: Sc,
        name: &str,
        range: Option<(i128, i128)>,
        ranges: &FieldRanges,
    ) -> Result<Option<BLeaf>, String> {
        match self.agg_kind(base) {
            Some(AggKind::Record { .. }) => {
                self.record_crosses(base, ranges, 0)
                    .map_err(|w| format!("record's {w}"))?;
                Ok(None)
            }
            Some(_) => Err("value is text, a wide number or another nullable value".into()),
            // The value's name is the nullable one's without its `_n`.
            None => match self.boundary_leaf(base, name.strip_suffix("_n").unwrap_or(name), range) {
                Some(l) => Ok(Some(l)),
                None => Err(
                    "value is a fixed-point number (LN-2327) or a type the boundary doesn't take"
                        .into(),
                ),
            },
        }
    }

    /// Work out an export's parameters and result, or why it can't cross.
    fn plan(
        &mut self,
        e: &Exported,
        prefix: &str,
        ranges: &FieldRanges,
    ) -> Result<Plan, Diagnostic> {
        let unwrap = |r: CR<()>| match r {
            Ok(()) => Ok(()),
            Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
        };
        unwrap(self.ensure_fn(e.func))?;
        let entry = &self.funcs[e.func];
        let info = entry.info;
        let tys = entry.params.clone();
        let strided = entry.strided.clone();
        let result_ty = entry.result.clone();
        let result_cap = entry.result_cap;
        let help = "the boundary takes whole numbers (`_i`, with ranges), fixed-point numbers (`_q`, with ranges in numbers), floats, flags, characters, bit patterns, bytes, members of a choice, records of those, arrays and text of scalars, and nullable values and records; give the C side a routine that takes those, and call the rest from it";
        let mut params = Vec::new();
        for (k, ty) in tys.iter().enumerate() {
            let slot = &info.locals[k];
            let why = |what: &str| {
                refuse(
                    slot.name.span,
                    format!(
                        "`{}` can't cross to C: parameter `{}` {what}",
                        info.name, slot.name.text
                    ),
                    help,
                )
            };
            let p = match ty {
                Ty::S(s) if s.is_agg() => match self.agg_kind(*s) {
                    Some(AggKind::Record { .. }) => {
                        if let Err(w) = self.record_crosses(*s, ranges, 0) {
                            return Err(why(&format!("is a record whose {w}")));
                        }
                        BParam::Record(*s)
                    }
                    Some(AggKind::Nullable(base)) => {
                        let (sc, base) = (*s, *base);
                        match self.nullable_crosses(base, &slot.name.norm, slot.range, ranges) {
                            Ok(leaf) => BParam::Nullable { sc, base, leaf },
                            Err(w) => return Err(why(&format!("is a nullable value whose {w}"))),
                        }
                    }
                    _ => return Err(why("is a 128-bit number or a named text type (LN-2328)")),
                },
                Ty::S(s) => {
                    match (
                        self.boundary_leaf(*s, &slot.name.norm, slot.range),
                        e.fixed.get(k).copied().flatten(),
                    ) {
                        (Some(l), _) => BParam::Scalar(l),
                        (None, Some(f)) if *s == Sc::Int => BParam::Scalar(BLeaf::Fixed(f)),
                        (None, _) => return Err(why(
                            "is a fixed-point number whose range isn't written in numbers, or a type the boundary doesn't take (LN-2327)",
                        )),
                    }
                }
                Ty::A(sc, dims) => {
                    let text = self.param_text(e.func, k).is_some();
                    if text && !matches!(self.param_text(e.func, k), Some(None)) {
                        return Err(why("is a named text type (LN-2328)"));
                    }
                    let Some(elem) = self.boundary_leaf(*sc, &slot.name.norm, slot.range) else {
                        return Err(why("is an array whose elements can't cross (an array of records, texts or nullable values: LN-2328)"));
                    };
                    let steps = self.takes_steps(&strided, k, ty);
                    BParam::Array {
                        elem,
                        sc: *sc,
                        dims: dims.len(),
                        text,
                        steps,
                    }
                }
                Ty::C(..) => return Err(why("is a collection")),
            };
            params.push(p);
        }
        let why_result = |what: &str| {
            refuse(
                info.span,
                format!("`{}` can't cross to C: its result {what}", info.name),
                help,
            )
        };
        let result = match (&result_ty, info.gives) {
            (_, false) => Result_::None,
            (None, true) => return Err(why_result("has no type the back end gave it")),
            (Some(Ty::S(s)), true) if s.is_agg() => match self.agg_kind(*s) {
                Some(AggKind::Record { .. }) => {
                    if let Err(w) = self.record_crosses(*s, ranges, 0) {
                        return Err(why_result(&format!("is a record whose {w}")));
                    }
                    Result_::Record(*s)
                }
                Some(AggKind::Nullable(base)) => {
                    let (sc, base) = (*s, *base);
                    match self.nullable_crosses(base, &info.fname.norm, info.result_range, ranges) {
                        Ok(leaf) => Result_::Nullable { sc, base, leaf },
                        Err(w) => return Err(why_result(&format!("is a nullable value whose {w}"))),
                    }
                }
                _ => return Err(why_result("is a 128-bit number or a named text type (LN-2328)")),
            },
            (Some(Ty::S(s)), true) => {
                match (
                    self.boundary_leaf(*s, &info.fname.norm, info.result_range),
                    e.fixed_result,
                ) {
                    (Some(l), _) => Result_::Scalar(l, *s),
                    (None, Some(f)) if *s == Sc::Int => Result_::Scalar(BLeaf::Fixed(f), *s),
                    (None, _) => {
                        return Err(why_result(
                            "is a fixed-point number whose range isn't written in numbers (LN-2327)",
                        ))
                    }
                }
            }
            (Some(Ty::A(sc, dims)), true)
                if result_cap.is_some()
                    || (!matches!(info.ty, Type::Text(_))
                        && dims.iter().all(|d| matches!(d, Dim::Fixed(_)))) =>
            {
                let Some(elem) = self.boundary_leaf(*sc, &info.fname.norm, info.result_range)
                else {
                    return Err(why_result(
                        "is an array whose elements can't cross (an array of records, texts or nullable values: LN-2328)",
                    ));
                };
                let dims = match result_cap {
                    Some(cap) => vec![cap],
                    None => dims
                        .iter()
                        .map(|d| match d {
                            Dim::Fixed(n) => *n,
                            Dim::Dynamic => 0,
                        })
                        .collect(),
                };
                let r = Result_::Array {
                    elem,
                    sc: *sc,
                    dims,
                    varying: result_cap.is_some(),
                    text: matches!(info.ty, Type::Text(_)),
                };
                if r.bytes() > MAX_RESULT_BYTES {
                    return Err(why_result(&format!(
                        "is an array of {} bytes, past the {MAX_RESULT_BYTES} a result may take",
                        r.bytes()
                    )));
                }
                r
            }
            (Some(_), true) => {
                return Err(why_result(
                    "is text whose capacity isn't known when compiling, or a collection: those cross later (LN-2328)",
                ))
            }
        };
        Ok(Plan {
            func: e.func,
            c_name: format!("{prefix}_{}", info.name.to_ascii_lowercase()),
            params,
            result,
            signature: e.signature.clone(),
        })
    }

    /// The C arguments a plan's wrapper takes, in order.
    fn c_args(&self, plan: &Plan) -> Vec<CArg> {
        let int = CArg { class: CClass::Int };
        let mut out = Vec::new();
        for p in &plan.params {
            match p {
                BParam::Scalar(BLeaf::Float | BLeaf::Float32) => {
                    out.push(CArg { class: CClass::Sse })
                }
                BParam::Scalar(_) | BParam::Record(_) | BParam::Nullable { .. } => out.push(int),
                BParam::Array { dims, .. } => {
                    out.push(int);
                    for _ in 0..*dims {
                        out.push(int);
                    }
                }
            }
        }
        if !matches!(plan.result, Result_::None) {
            out.push(int);
        }
        if let Result_::Array { varying: true, .. } | Result_::Nullable { .. } = plan.result {
            out.push(int);
        }
        out
    }

    /// Where each C argument is once the registers are spilled, as an
    /// rbp-relative memory operand (rbp is the C frame's).
    fn c_places(&self, args: &[CArg], saved: i32) -> Vec<Mem> {
        let spill = -(saved * 8) - C_FRAME as i32;
        let mut out = Vec::new();
        match self.target {
            Target::LinuxX64 => {
                let (mut ints, mut sses, mut stack) = (0, 0, 0);
                for a in args {
                    match a.class {
                        CClass::Int if ints < 6 => {
                            out.push(Mem::Base(Rbp, spill + 8 * ints));
                            ints += 1;
                        }
                        CClass::Sse if sses < 8 => {
                            out.push(Mem::Base(Rbp, spill + 48 + 8 * sses));
                            sses += 1;
                        }
                        _ => {
                            out.push(Mem::Base(Rbp, 16 + 8 * stack));
                            stack += 1;
                        }
                    }
                }
            }
            Target::WindowsX64 => {
                for (i, a) in args.iter().enumerate() {
                    let i = i as i32;
                    out.push(match (i < 4, a.class) {
                        (true, CClass::Int) => Mem::Base(Rbp, spill + 8 * i),
                        (true, CClass::Sse) => Mem::Base(Rbp, spill + 48 + 8 * i),
                        (false, _) => Mem::Base(Rbp, 16 + 8 * i),
                    });
                }
            }
        }
        out
    }

    /// The registers a wrapper saves after rbp, in push order.
    fn saved_regs(&self) -> Vec<Reg> {
        match self.target {
            Target::LinuxX64 => vec![Rbx, R12, R13, R14, R15],
            Target::WindowsX64 => vec![Rbx, R12, R13, R14, R15, Rdi, Rsi],
        }
    }

    /// The wrapper's prologue: save the callee-saved registers, keep the
    /// register arguments in the spill area.
    fn wrapper_prologue(&mut self) {
        self.a.push(Rbp);
        self.a.mov_rr(W64, Rbp, Rsp);
        for r in self.saved_regs() {
            self.a.push(r);
        }
        self.a.sub_rsp_imm32(C_FRAME);
        let (ints, sses): (&[Reg], u8) = match self.target {
            Target::LinuxX64 => (&[Rdi, Rsi, Rdx, Rcx, R8, R9], 8),
            Target::WindowsX64 => (&[Rcx, Rdx, R8, R9], 4),
        };
        for (k, r) in ints.iter().enumerate() {
            self.a.store(W64, Mem::Base(Rsp, 8 * k as i32), *r);
        }
        for k in 0..sses {
            self.a.movq_from_xmm(Rax, crate::native::x86::Xmm(k));
            self.a.store(W64, Mem::Base(Rsp, 48 + 8 * k as i32), Rax);
        }
        debug_assert!(48 + 8 * 8 <= SPILL);
    }

    /// Return eax to the C caller: restore the saved registers from rbp.
    fn wrapper_epilogue(&mut self) {
        let saved = self.saved_regs();
        self.a.lea(Rsp, Mem::Base(Rbp, -8 * saved.len() as i32));
        for r in saved.iter().rev() {
            self.a.pop(*r);
        }
        self.a.pop(Rbp);
        self.a.ret();
    }

    /// Windows keeps the thread's stack bounds in its TEB (`gs:[8]` the
    /// base, `gs:[0x10]` the limit), which the system checks: keep the C
    /// stack's, and give it Lane's (`to_lane`), or put them back.
    fn teb_swap(&mut self, lib: &Lib, to_lane: bool) {
        if self.target != Target::WindowsX64 {
            return;
        }
        // mov rax, gs:[disp32] / mov gs:[disp32], rax
        let load = |a: &mut Asm, disp: u8| a.bytes(&[0x65, 0x48, 0x8B, 0x04, 0x25, disp, 0, 0, 0]);
        let store = |a: &mut Asm, disp: u8| a.bytes(&[0x65, 0x48, 0x89, 0x04, 0x25, disp, 0, 0, 0]);
        if to_lane {
            load(&mut self.a, 0x08);
            self.a.store(W64, Mem::Symbol(lib.teb_base, 0), Rax);
            load(&mut self.a, 0x10);
            self.a.store(W64, Mem::Symbol(lib.teb_limit, 0), Rax);
            self.a
                .lea(Rax, Mem::Symbol(lib.stack, lib.stack_bytes as i32));
            store(&mut self.a, 0x08);
            self.a.lea(Rax, Mem::Symbol(lib.stack, 0));
            store(&mut self.a, 0x10);
        } else {
            self.a.load(W64, Rax, Mem::Symbol(lib.teb_base, 0));
            store(&mut self.a, 0x08);
            self.a.load(W64, Rax, Mem::Symbol(lib.teb_limit, 0));
            store(&mut self.a, 0x10);
        }
    }

    /// Check the scalar in rax (read with its C width) as `leaf`; jump to
    /// `bad` if it is outside. Uses r11.
    fn check_leaf(&mut self, leaf: &BLeaf, bad: Label) {
        match leaf {
            BLeaf::Whole(Some((lo, hi))) | BLeaf::Fixed((_, lo, hi)) => {
                if *lo > i64::MIN as i128 {
                    self.a.mov_ri64(R11, *lo as i64);
                    self.a.cmp_rr(W64, Rax, R11);
                    self.a.jcc(Cond::L, bad);
                }
                if *hi < i64::MAX as i128 {
                    self.a.mov_ri64(R11, *hi as i64);
                    self.a.cmp_rr(W64, Rax, R11);
                    self.a.jcc(Cond::G, bad);
                }
            }
            BLeaf::Whole(None) | BLeaf::Bits(_) => {}
            BLeaf::Float => {
                // Finite: the exponent's 11 bits are not all ones.
                self.a.mov_rr(W64, R11, Rax);
                self.a.shift_ri(Shift::Shr, W64, R11, 52);
                self.a.alu_ri(Alu::And, W32, R11, 0x7FF);
                self.a.cmp_ri(W32, R11, 0x7FF);
                self.a.jcc(Cond::E, bad);
            }
            BLeaf::Float32 => {
                self.a.mov_rr(W32, R11, Rax);
                self.a.shift_ri(Shift::Shr, W32, R11, 23);
                self.a.alu_ri(Alu::And, W32, R11, 0xFF);
                self.a.cmp_ri(W32, R11, 0xFF);
                self.a.jcc(Cond::E, bad);
            }
            BLeaf::Flag => {
                self.a.cmp_ri(W64, Rax, 1);
                self.a.jcc(Cond::A, bad);
            }
            BLeaf::Character => {
                self.a.cmp_ri(W64, Rax, 127);
                self.a.jcc(Cond::A, bad);
            }
            BLeaf::Choice(_, n) => {
                self.a.cmp_ri(W64, Rax, *n as i32);
                self.a.jcc(Cond::Ae, bad);
            }
        }
    }

    /// Load a scalar of machine type `sc` from memory into rax, zero
    /// extended (a float32 as its 32 bits).
    fn load_sc(&mut self, sc: Sc, mem: Mem) {
        match sc.size() {
            1 => self.a.load_u8(Rax, mem),
            2 => self.a.load_u16(Rax, mem),
            4 => self.a.load(W32, Rax, mem),
            _ => self.a.load(W64, Rax, mem),
        }
    }

    /// Store rax as a scalar of type `sc` at `mem`, in its width.
    fn store_sc(&mut self, sc: Sc, mem: Mem) {
        match sc.size() {
            1 => self.a.store8(mem, Rax),
            2 => self.a.store16(mem, Rax),
            4 => self.a.store(W32, mem, Rax),
            _ => self.a.store(W64, mem, Rax),
        }
    }

    /// Walk the value of type `sc` at `[src + off]`: check each scalar in
    /// it (`dst` none), jumping to `bad`; or copy each scalar to `[dst +
    /// off]` (over zeroes), a text's characters in use only. `pool` holds
    /// the registers loops may use.
    #[allow(clippy::too_many_arguments)]
    fn boundary_walk(
        &mut self,
        sc: Sc,
        name: &str,
        record: Option<&str>,
        src: Reg,
        dst: Option<Reg>,
        off: i32,
        bad: Label,
        ranges: &FieldRanges,
        pool: &[Reg],
    ) {
        match self.agg_kind(sc).cloned() {
            Some(AggKind::Record { text, fields }) => {
                let rec = text.to_ascii_lowercase();
                for f in &fields {
                    let count: u64 = f.dims.iter().product();
                    let field_off = off + f.offset as i32;
                    if f.dims.is_empty() {
                        self.boundary_walk(
                            f.elem,
                            &f.norm,
                            Some(&rec),
                            src,
                            dst,
                            field_off,
                            bad,
                            ranges,
                            pool,
                        );
                        continue;
                    }
                    // An array of scalars: a loop over its elements.
                    let (p, q, n) = (pool[0], pool[1], pool[2]);
                    let top = self.a.new_label();
                    self.a.lea(p, Mem::Base(src, field_off));
                    if let Some(d) = dst {
                        self.a.lea(q, Mem::Base(d, field_off));
                    }
                    self.a.mov_ri64(n, count as i64);
                    self.a.bind(top);
                    self.boundary_walk(
                        f.elem,
                        &f.norm,
                        Some(&rec),
                        p,
                        dst.map(|_| q),
                        0,
                        bad,
                        ranges,
                        &pool[3..],
                    );
                    self.a.alu_ri(Alu::Add, W64, p, f.elem.size() as i32);
                    if dst.is_some() {
                        self.a.alu_ri(Alu::Add, W64, q, f.elem.size() as i32);
                    }
                    self.a.alu_ri(Alu::Sub, W64, n, 1);
                    self.a.jcc(Cond::Ne, top);
                }
            }
            Some(AggKind::Text(cap)) => {
                // The length, then that many characters.
                let (p, n) = (pool[0], pool[1]);
                let (top, done) = (self.a.new_label(), self.a.new_label());
                self.a.load(W64, n, Mem::Base(src, off));
                // Checked when copying too: the copy never runs past the
                // text, whatever C's memory holds.
                self.a.cmp_ri(W64, n, cap as i32);
                self.a.jcc(Cond::A, bad);
                if let Some(d) = dst {
                    self.a.store(W64, Mem::Base(d, off), n);
                }
                self.a.lea(p, Mem::Base(src, off + 8));
                let q = pool[2];
                if let Some(d) = dst {
                    self.a.lea(q, Mem::Base(d, off + 8));
                }
                self.a.bind(top);
                self.a.test_rr(W64, n, n);
                self.a.jcc(Cond::E, done);
                self.a.load_u8(Rax, Mem::Base(p, 0));
                match dst {
                    None => self.check_leaf(&BLeaf::Character, bad),
                    Some(_) => {
                        self.a.store8(Mem::Base(q, 0), Rax);
                        self.a.alu_ri(Alu::Add, W64, q, 1);
                    }
                }
                self.a.alu_ri(Alu::Add, W64, p, 1);
                self.a.alu_ri(Alu::Sub, W64, n, 1);
                self.a.jmp(top);
                self.a.bind(done);
            }
            Some(_) => unreachable!("checked by record_crosses"),
            None => {
                let leaf = ranges
                    .leaf_of(self, sc, record.unwrap_or(""), name)
                    .expect("checked by record_crosses");
                self.load_sc(sc, Mem::Base(src, off));
                match dst {
                    None => self.check_leaf(&leaf, bad),
                    Some(d) => match sc.size() {
                        1 => self.a.store8(Mem::Base(d, off), Rax),
                        2 => self.a.store16(Mem::Base(d, off), Rax),
                        4 => self.a.store(W32, Mem::Base(d, off), Rax),
                        _ => self.a.store(W64, Mem::Base(d, off), Rax),
                    },
                }
            }
        }
    }

    /// Emit the wrapper of `plan`; returns its label.
    fn emit_wrapper(
        &mut self,
        plan: &Plan,
        lib: &Lib,
        ranges: &FieldRanges,
    ) -> Result<Label, Diagnostic> {
        let info = self.funcs[plan.func].info;
        let args = self.c_args(plan);
        let saved = self.saved_regs().len() as i32;
        let places = self.c_places(&args, saved);
        let label = self.a.new_label();
        self.a.bind(label);
        self.a.name_label(label, &plan.c_name);
        self.wrapper_prologue();
        let ret = self.a.new_label();
        self.acquire(lib, ret);
        // 3. Lane's frame, at the top of its stack, laid out now: each
        // record and nullable argument is copied into it from C's memory,
        // over zeroes, and checked there, so what is checked is what Lane
        // reads, whatever C's memory does meanwhile.
        let second_out = matches!(
            plan.result,
            Result_::Array { varying: true, .. } | Result_::Nullable { .. }
        );
        // The frame: the outgoing words at its bottom, then the copies and
        // the result.
        let mut words = 0usize;
        for p in &plan.params {
            words += match p {
                BParam::Scalar(_) | BParam::Record(_) | BParam::Nullable { .. } => 1,
                BParam::Array {
                    dims, text, steps, ..
                } => 1 + dims + usize::from(*text) + if *steps { *dims } else { 0 },
            };
        }
        if matches!(
            plan.result,
            Result_::Record(_) | Result_::Array { .. } | Result_::Nullable { .. }
        ) {
            words += 1;
        }
        if words > MAX_WORDS {
            return Err(refuse(
                info.span,
                format!("`{}` takes too many argument words to cross to C ({words}; at most {MAX_WORDS})", info.name),
                "pass a record instead of many values",
            ));
        }
        let out_bytes = (words.max(4) * 8) as u32;
        let mut objs = Vec::new();
        let mut top = out_bytes;
        for p in &plan.params {
            if let BParam::Record(sc) | BParam::Nullable { sc, .. } = p {
                top = top.div_ceil(16) * 16;
                objs.push(top);
                top += sc.size();
            }
        }
        let result_at = top.div_ceil(16) * 16;
        top = result_at + plan.result.bytes() as u32;
        let length_at = top.div_ceil(8) * 8;
        if second_out {
            top = length_at + 8;
        }
        let frame = top.div_ceil(16) * 16;
        let lane_at =
            |off: u32| Mem::Symbol(lib.stack, (lib.stack_bytes as u32 - frame + off) as i32);
        if frame > out_bytes {
            self.a.lea(Rdi, lane_at(out_bytes));
            self.a.mov_ri(W32, Rcx, (frame - out_bytes) as i32);
            self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
            self.a.bytes(&[0xF3, 0xAA]); // rep stosb
        }
        // The checks, on the C stack. A refusal's detail is the C
        // argument's position (an array's, its pointer's).
        let mut bads: Vec<(Label, usize)> = Vec::new();
        let mut c = 0usize;
        let mut obj = 0usize;
        let pool = [R8, R9, R10, R12, R13, R14, R15, Rbx];
        for p in plan.params.iter() {
            let bad = self.a.new_label();
            bads.push((bad, c + 1));
            match p {
                BParam::Scalar(leaf) => {
                    self.load_c(leaf, places[c]);
                    self.check_leaf(leaf, bad);
                    c += 1;
                }
                BParam::Record(sc) => {
                    self.a.load(W64, Rsi, places[c]);
                    self.a.test_rr(W64, Rsi, Rsi);
                    self.a.jcc(Cond::E, bad);
                    self.a.lea(Rdi, lane_at(objs[obj]));
                    self.boundary_walk(*sc, "", None, Rsi, Some(Rdi), 0, bad, ranges, &pool);
                    self.a.lea(Rsi, lane_at(objs[obj]));
                    self.boundary_walk(*sc, "", None, Rsi, None, 0, bad, ranges, &pool);
                    obj += 1;
                    c += 1;
                }
                BParam::Nullable { base, leaf, .. } => {
                    // Null is null (all zeroes); otherwise the value, checked
                    // as one that isn't nullable, and its presence byte.
                    let null = self.a.new_label();
                    let at = objs[obj];
                    self.a.load(W64, Rsi, places[c]);
                    self.a.test_rr(W64, Rsi, Rsi);
                    self.a.jcc(Cond::E, null);
                    match leaf {
                        Some(l) => {
                            // Each leaf's C width is its width in Lane's
                            // memory (a binary32 float as its bits).
                            self.load_c(l, Mem::Base(Rsi, 0));
                            self.store_sc(*base, lane_at(at));
                            self.load_sc(*base, lane_at(at));
                            self.check_leaf(l, bad);
                        }
                        None => {
                            self.a.lea(Rdi, lane_at(at));
                            self.boundary_walk(
                                *base,
                                "",
                                None,
                                Rsi,
                                Some(Rdi),
                                0,
                                bad,
                                ranges,
                                &pool,
                            );
                            self.a.lea(Rsi, lane_at(at));
                            self.boundary_walk(*base, "", None, Rsi, None, 0, bad, ranges, &pool);
                        }
                    }
                    self.a.mov_ri(W32, Rax, 1);
                    self.a.store8(lane_at(at + base.size()), Rax);
                    self.a.bind(null);
                    obj += 1;
                    c += 1;
                }
                BParam::Array { elem, sc, dims, .. } => {
                    // Each length at least 0 and below 2^40, their product
                    // (the element count) too; the pointer not null unless the
                    // count is 0; then each element.
                    self.a.mov_ri(W32, Rcx, 1);
                    for d in 0..*dims {
                        self.a.load(W64, Rax, places[c + 1 + d]);
                        self.a.mov_ri64(R11, 1 << 40);
                        self.a.cmp_rr(W64, Rax, R11);
                        self.a.jcc(Cond::Ae, bad);
                        self.a.imul_rr(W64, Rcx, Rax);
                        self.a.jcc(Cond::O, bad);
                        self.a.cmp_rr(W64, Rcx, R11);
                        self.a.jcc(Cond::Ae, bad);
                    }
                    let (top, done) = (self.a.new_label(), self.a.new_label());
                    self.a.load(W64, Rsi, places[c]);
                    self.a.test_rr(W64, Rcx, Rcx);
                    self.a.jcc(Cond::E, done);
                    self.a.test_rr(W64, Rsi, Rsi);
                    self.a.jcc(Cond::E, bad);
                    if !matches!(elem, BLeaf::Whole(None) | BLeaf::Bits(_)) {
                        self.a.mov_rr(W64, Rdx, Rcx);
                        self.a.bind(top);
                        self.load_sc(*sc, Mem::Base(Rsi, 0));
                        self.check_leaf(elem, bad);
                        self.a.alu_ri(Alu::Add, W64, Rsi, sc.size() as i32);
                        self.a.alu_ri(Alu::Sub, W64, Rdx, 1);
                        self.a.jcc(Cond::Ne, top);
                    }
                    self.a.bind(done);
                    c += 1 + dims;
                }
            }
        }
        let result_place = (!matches!(plan.result, Result_::None)).then(|| places[c]);
        if let Some(rp) = result_place {
            let bad = self.a.new_label();
            bads.push((bad, c + 1));
            self.a.load(W64, Rax, rp);
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::E, bad);
        }
        // Where a varying result's length goes, or whether a nullable one
        // is present: after the result.
        let length_place = second_out.then(|| places[c + 1]);
        if let Some(lp) = length_place {
            let bad = self.a.new_label();
            bads.push((bad, c + 2));
            self.a.load(W64, Rax, lp);
            self.a.test_rr(W64, Rax, Rax);
            self.a.jcc(Cond::E, bad);
        }
        // 4. Onto Lane's stack, where the frame is, and the outgoing words.
        self.a.store(W64, Mem::Symbol(lib.c_rsp, 0), Rsp);
        self.a.store(W64, Mem::Symbol(lib.c_rbp, 0), Rbp);
        self.teb_swap(lib, true);
        self.a
            .lea(Rsp, Mem::Symbol(lib.stack, lib.stack_bytes as i32));
        self.a.sub_rsp_imm32(frame);
        let (mut c, mut w, mut obj) = (0usize, 0i32, 0usize);
        for p in &plan.params {
            match p {
                BParam::Scalar(leaf) => {
                    self.load_c(leaf, places[c]);
                    if matches!(leaf, BLeaf::Float32) {
                        // In a register Lane keeps a binary32 value as the
                        // binary64 value equal to it.
                        let x = crate::native::x86::Xmm(0);
                        self.a.movq_to_xmm(x, Rax);
                        self.a.cvtss2sd(x, x);
                        self.a.movq_from_xmm(Rax, x);
                    }
                    self.a.store(W64, Mem::Base(Rsp, 8 * w), Rax);
                    c += 1;
                    w += 1;
                }
                BParam::Record(_) | BParam::Nullable { .. } => {
                    // Copied and checked already.
                    self.a.lea(Rax, Mem::Base(Rsp, objs[obj] as i32));
                    self.a.store(W64, Mem::Base(Rsp, 8 * w), Rax);
                    obj += 1;
                    c += 1;
                    w += 1;
                }
                BParam::Array {
                    sc,
                    dims,
                    text,
                    steps,
                    ..
                } => {
                    self.a.load(W64, Rax, places[c]);
                    self.a.store(W64, Mem::Base(Rsp, 8 * w), Rax);
                    for d in 0..*dims {
                        self.a.load(W64, Rax, places[c + 1 + d]);
                        self.a
                            .store(W64, Mem::Base(Rsp, 8 * (w + 1 + d as i32)), Rax);
                    }
                    w += 1 + *dims as i32;
                    if *text {
                        // Text's capacity: its length, here.
                        self.a.load(W64, Rax, places[c + 1]);
                        self.a.store(W64, Mem::Base(Rsp, 8 * w), Rax);
                        w += 1;
                    }
                    if *steps {
                        // Laid out row after row: each dimension's step is
                        // the element's size times the lengths after it.
                        for d in 0..*dims {
                            self.a.mov_ri(W32, Rax, sc.size() as i32);
                            for later in d + 1..*dims {
                                self.a.load(W64, Rcx, places[c + 1 + later]);
                                self.a.imul_rr(W64, Rax, Rcx);
                            }
                            self.a.store(W64, Mem::Base(Rsp, 8 * (w + d as i32)), Rax);
                        }
                        w += *dims as i32;
                    }
                    c += 1 + dims;
                }
            }
        }
        if matches!(
            plan.result,
            Result_::Record(_) | Result_::Array { .. } | Result_::Nullable { .. }
        ) {
            self.a.lea(Rax, Mem::Base(Rsp, result_at as i32));
            self.a.store(W64, Mem::Base(Rsp, 8 * w), Rax);
        }
        // Called from C: "called from line 0", as the main procedure is.
        self.a.store_imm(W64, Mem::Symbol(self.rt.call_line, 0), 0);
        self.a.call(self.funcs[plan.func].label);
        if let Result_::Scalar(..) = plan.result {
            self.a.store(W64, Mem::Base(Rsp, result_at as i32), Rax);
        }
        if let Result_::Array { varying: true, .. } = plan.result {
            // The length of a varying result comes back in rax (LN-452).
            self.a.store(W64, Mem::Base(Rsp, length_at as i32), Rax);
        }
        // 5. What Lane printed, then back to the C stack and the result.
        self.a.call(self.rt.flush);
        if let Some(rp) = result_place {
            self.a.load(W64, Rdi, rp);
            match &plan.result {
                Result_::Scalar(leaf, sc) => {
                    self.a.load(W64, Rax, Mem::Base(Rsp, result_at as i32));
                    match (leaf, sc.size()) {
                        (BLeaf::Float32, _) => {
                            let x = crate::native::x86::Xmm(0);
                            self.a.movq_to_xmm(x, Rax);
                            self.a.cvtsd2ss(x, x);
                            self.a.movq_from_xmm(Rax, x);
                            self.a.store(W32, Mem::Base(Rdi, 0), Rax);
                        }
                        (_, 1) => self.a.store8(Mem::Base(Rdi, 0), Rax),
                        (_, 2) => self.a.store16(Mem::Base(Rdi, 0), Rax),
                        (_, 4) => self.a.store(W32, Mem::Base(Rdi, 0), Rax),
                        _ => self.a.store(W64, Mem::Base(Rdi, 0), Rax),
                    }
                }
                Result_::Record(_) | Result_::Array { .. } => {
                    self.a.lea(Rsi, Mem::Base(Rsp, result_at as i32));
                    self.a.mov_ri(W32, Rcx, plan.result.bytes() as i32);
                    self.a.rep_movsb();
                }
                Result_::Nullable { base, .. } => {
                    // The value (zeroes for null), without its presence
                    // byte, which goes to the second place.
                    self.a.lea(Rsi, Mem::Base(Rsp, result_at as i32));
                    self.a.mov_ri(W32, Rcx, base.size() as i32);
                    self.a.rep_movsb();
                }
                Result_::None => {}
            }
        }
        if let (Some(lp), Result_::Array { .. }) = (length_place, &plan.result) {
            self.a.load(W64, Rdi, lp);
            self.a.load(W64, Rax, Mem::Base(Rsp, length_at as i32));
            self.a.store(W64, Mem::Base(Rdi, 0), Rax);
        }
        if let (Some(lp), Result_::Nullable { base, .. }) = (length_place, &plan.result) {
            self.a.load(W64, Rdi, lp);
            self.a
                .load_u8(Rax, Mem::Base(Rsp, result_at as i32 + base.size() as i32));
            self.a.store8(Mem::Base(Rdi, 0), Rax);
        }
        self.teb_swap(lib, false);
        self.a.load(W64, Rsp, Mem::Symbol(lib.c_rsp, 0));
        self.a.store_imm(W32, Mem::Symbol(lib.state, 0), READY);
        self.a.mov_ri(W32, Rax, OK);
        self.a.bind(ret);
        self.wrapper_epilogue();
        // Each argument's refusal: its position, and back to ready.
        for (bad, k) in bads {
            self.a.bind(bad);
            self.a.store_imm(W64, Mem::Symbol(lib.detail, 0), k as i32);
            self.a.store_imm(W32, Mem::Symbol(lib.state, 0), READY);
            self.a.mov_ri(W32, Rax, S_BAD_ARGUMENT);
            self.a.jmp(ret);
        }
        Ok(label)
    }

    /// Load a scalar argument of C type `leaf` from `mem`, zero extended
    /// from its C width (a C caller leaves the bits above it undefined).
    fn load_c(&mut self, leaf: &BLeaf, mem: Mem) {
        match leaf {
            BLeaf::Whole(_) | BLeaf::Fixed(_) | BLeaf::Float | BLeaf::Bits(64) => {
                self.a.load(W64, Rax, mem)
            }
            BLeaf::Float32 | BLeaf::Bits(32) | BLeaf::Choice(..) => self.a.load(W32, Rax, mem),
            BLeaf::Bits(16) => self.a.load_u16(Rax, mem),
            BLeaf::Flag | BLeaf::Character | BLeaf::Bits(_) => self.a.load_u8(Rax, mem),
        }
    }

    /// From ready to busy in one `lock cmpxchg`; otherwise return the
    /// status the state gives (to `ret`, with rax set). The detail is the
    /// running call's while busy, and the stop's while halted.
    fn acquire(&mut self, lib: &Lib, ret: Label) {
        let (got, busy, not_init) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.mov_ri(W32, Rax, READY);
        self.a.mov_ri(W32, Rcx, BUSY);
        self.a.lea(Rdx, Mem::Symbol(lib.state, 0));
        self.a.bytes(&[0xF0, 0x0F, 0xB1, 0x0A]); // lock cmpxchg [rdx], ecx
        self.a.jcc(Cond::E, got);
        self.a.cmp_ri(W32, Rax, NOT_INITIALISED);
        self.a.jcc(Cond::E, not_init);
        self.a.cmp_ri(W32, Rax, BUSY);
        self.a.jcc(Cond::E, busy);
        self.a.mov_ri(W32, Rax, S_HALTED);
        self.a.jmp(ret);
        self.a.bind(not_init);
        self.a.store_imm(W64, Mem::Symbol(lib.detail, 0), 0);
        self.a.mov_ri(W32, Rax, S_NOT_INITIALISED);
        self.a.jmp(ret);
        self.a.bind(busy);
        self.a.mov_ri(W32, Rax, S_BUSY);
        self.a.jmp(ret);
        self.a.bind(got);
        self.a.store_imm(W64, Mem::Symbol(lib.detail, 0), 0);
    }

    /// `p__init`: from any state but busy, set the standard handles and
    /// the static data up, and become ready.
    fn emit_init(&mut self, lib: &Lib, init: Label, name: &str) -> Label {
        let label = self.a.new_label();
        self.a.bind(label);
        self.a.name_label(label, name);
        self.wrapper_prologue();
        let (ret, again, busy) = (self.a.new_label(), self.a.new_label(), self.a.new_label());
        self.a.bind(again);
        self.a.load(W32, Rax, Mem::Symbol(lib.state, 0));
        self.a.cmp_ri(W32, Rax, BUSY);
        self.a.jcc(Cond::E, busy);
        self.a.mov_ri(W32, Rcx, BUSY);
        self.a.lea(Rdx, Mem::Symbol(lib.state, 0));
        self.a.bytes(&[0xF0, 0x0F, 0xB1, 0x0A]); // lock cmpxchg [rdx], ecx
        self.a.jcc(Cond::Ne, again);
        self.a.store_imm(W64, Mem::Symbol(lib.detail, 0), 0);
        self.a.store(W64, Mem::Symbol(lib.c_rsp, 0), Rsp);
        self.a.store(W64, Mem::Symbol(lib.c_rbp, 0), Rbp);
        self.teb_swap(lib, true);
        self.a
            .lea(Rsp, Mem::Symbol(lib.stack, lib.stack_bytes as i32));
        self.a.sub_rsp_imm32(0x20);
        self.rt.emit_library_handles(&mut self.a);
        self.a.call(init);
        self.a.call(self.rt.flush);
        self.teb_swap(lib, false);
        self.a.load(W64, Rsp, Mem::Symbol(lib.c_rsp, 0));
        self.a.store_imm(W32, Mem::Symbol(lib.state, 0), READY);
        self.a.mov_ri(W32, Rax, OK);
        self.a.bind(ret);
        self.wrapper_epilogue();
        self.a.bind(busy);
        self.a.mov_ri(W32, Rax, S_BUSY);
        self.a.jmp(ret);
        label
    }

    /// `p__detail`: the detail of the last status (a leaf).
    fn emit_detail(&mut self, lib: &Lib, name: &str) -> Label {
        let label = self.a.new_label();
        self.a.bind(label);
        self.a.name_label(label, name);
        self.a.load(W64, Rax, Mem::Symbol(lib.detail, 0));
        self.a.ret();
        label
    }

    /// The stop (every exit of the runtime, with the status in rcx): the
    /// stop's code from its failure record, then back to the C caller of
    /// the wrapper that is running, halted.
    fn emit_stop(&mut self, lib: &Lib) {
        self.a.bind(lib.hooks_exit);
        let (failed, parse, next, digits, done, out) = (
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
            self.a.new_label(),
        );
        self.a
            .cmp_ri(W32, Rcx, i32::from(crate::diag::exit::CHECK_FAILED));
        self.a.jcc(Cond::Ne, failed);
        // The record's first part is text: tag 0, its length (4 bytes),
        // then "error[L1040]: ..."; its code is the digits after "[L".
        self.a.load(W64, Rsi, Mem::Symbol(lib.record, 0));
        self.a.alu_rr(Alu::Xor, W32, Rax, Rax);
        self.a.load_u8(Rdx, Mem::Base(Rsi, 0));
        self.a.test_rr(W32, Rdx, Rdx);
        self.a.jcc(Cond::Ne, done);
        self.a.load(W32, Rcx, Mem::Base(Rsi, 1));
        self.a.alu_ri(Alu::Add, W64, Rsi, 5);
        self.a.bind(parse);
        self.a.cmp_ri(W64, Rcx, 2);
        self.a.jcc(Cond::L, done);
        self.a.load_u8(Rdx, Mem::Base(Rsi, 0));
        self.a.cmp_ri(W32, Rdx, b'[' as i32);
        self.a.jcc(Cond::Ne, next);
        self.a.load_u8(Rdx, Mem::Base(Rsi, 1));
        self.a.cmp_ri(W32, Rdx, b'L' as i32);
        self.a.jcc(Cond::E, digits);
        self.a.bind(next);
        self.a.alu_ri(Alu::Add, W64, Rsi, 1);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
        self.a.jmp(parse);
        self.a.bind(digits);
        self.a.alu_ri(Alu::Add, W64, Rsi, 2);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 2);
        let more = self.a.new_label();
        self.a.bind(more);
        self.a.test_rr(W64, Rcx, Rcx);
        self.a.jcc(Cond::E, done);
        self.a.load_u8(Rdx, Mem::Base(Rsi, 0));
        self.a.alu_ri(Alu::Sub, W32, Rdx, b'0' as i32);
        self.a.cmp_ri(W32, Rdx, 9);
        self.a.jcc(Cond::A, done);
        self.a.imul_rri(W64, Rax, Rax, 10);
        self.a.alu_rr(Alu::Add, W64, Rax, Rdx);
        self.a.alu_ri(Alu::Add, W64, Rsi, 1);
        self.a.alu_ri(Alu::Sub, W64, Rcx, 1);
        self.a.jmp(more);
        self.a.bind(done);
        self.a.store(W64, Mem::Symbol(lib.detail, 0), Rax);
        self.a.mov_ri(W32, Rax, S_STOPPED);
        self.a.jmp(out);
        self.a.bind(failed);
        self.a.store_imm(W64, Mem::Symbol(lib.detail, 0), 0);
        self.a.mov_ri(W32, Rax, S_OUTPUT_FAILED);
        self.a.bind(out);
        self.a.mov_rr(W32, Rbx, Rax);
        self.teb_swap(lib, false);
        self.a.mov_rr(W32, Rax, Rbx);
        self.a.load(W64, Rsp, Mem::Symbol(lib.c_rsp, 0));
        self.a.load(W64, Rbp, Mem::Symbol(lib.c_rbp, 0));
        self.a
            .store_imm(W32, Mem::Symbol(lib.state, 0), HALTED_STATE);
        self.wrapper_epilogue();
    }
}

/// The library's static state and labels.
struct Lib {
    state: Symbol,
    detail: Symbol,
    c_rsp: Symbol,
    c_rbp: Symbol,
    teb_base: Symbol,
    teb_limit: Symbol,
    record: Symbol,
    stack: Symbol,
    stack_bytes: u64,
    hooks_exit: Label,
}

/// The process built-ins a library may not call: the process belongs to
/// the C program (its arguments, its files, its exit), and tasks belong to
/// a program with tasks.
fn process_builtin(name: &str) -> bool {
    crate::builtins::EFFECT_FUNCTIONS.contains(&name)
        || crate::builtins::READ_FUNCTIONS.contains(&name)
        || crate::builtins::TASK_BUILTINS.contains(&name)
        || crate::builtins::DEVICE_BUILTINS.contains(&name)
        || crate::builtins::CONNECTION_BUILTINS.contains(&name)
        || crate::builtins::SCENARIO_BUILTINS.contains(&name)
        || name == "close_file"
}

/// Build the library: `exports` in the order the `.liner` lists them,
/// each C name starting `prefix`.
pub fn build_library(
    ir: &Ir,
    exports: &[Exported],
    prefix: &str,
    files: Vec<(String, String)>,
    target: Target,
    ranges: &FieldRanges,
) -> Result<LibraryOutput, Diagnostic> {
    for (at, op) in ir.code.iter().enumerate() {
        if let Op::CallBuiltin(b, _) = op {
            let name = ir::builtin_name(*b);
            if process_builtin(&name) {
                return Err(Diagnostic::error(
                    "L1422",
                    ir.spans[at],
                    format!("a library C calls can't use `{name}`: the process, its arguments, files and exit belong to the C program, and tasks to a program with tasks"),
                )
                .with_help("pass what the routine needs as parameters, and give its result back; the C side reads the files and arguments"));
            }
        }
    }
    // The runtime's every exit goes to the library's stop, and `fail`
    // keeps its record's address in static memory: both exist before the
    // runtime is emitted.
    let mut a = Asm::new();
    let exit = a.new_label();
    let mut img = Image::new();
    let record = img.bss(8, 8);
    let hooks = LibraryHooks { exit, record };
    let mut cg = new_cg_with(ir, files, target, Some(&hooks), a, img);
    let unwrap = |r: CR<()>| match r {
        Ok(()) => Ok(()),
        Err(CErr::Compile(d)) | Err(CErr::Trap(d)) => Err(d),
    };
    let init = cg.a.new_label();
    unwrap(cg.compile_init(init))?;
    let init_stack = cg.f.callee_stack;
    let mut plans = Vec::new();
    for e in exports {
        plans.push(cg.plan(e, prefix, ranges)?);
    }
    cg.emit_support();
    if cg.io.used {
        return Err(Diagnostic::error(
            "L1422",
            Span::default(),
            "a library C calls can't use the process built-ins: the process belongs to the C program",
        ));
    }
    // Each entry point's frame on Lane's stack: the argument words, the
    // records' copies and the result, below what the routine needs.
    let lane_stack = plans
        .iter()
        .map(|p| {
            let copies: u64 = p
                .params
                .iter()
                .map(|q| match q {
                    BParam::Record(sc) | BParam::Nullable { sc, .. } => u64::from(sc.size()) + 16,
                    _ => 0,
                })
                .sum();
            cg.funcs[p.func].stack + copies + p.result.bytes() + 16
        })
        .fold(init_stack, u64::max)
        + 0x400;
    let stack = (lane_stack + STACK_BYTES + OS_STACK_BYTES).div_ceil(0x1_0000) * 0x1_0000;
    let lib = Lib {
        state: cg.img.bss(8, 8),
        detail: cg.img.bss(8, 8),
        c_rsp: cg.img.bss(8, 8),
        c_rbp: cg.img.bss(8, 8),
        teb_base: cg.img.bss(8, 8),
        teb_limit: cg.img.bss(8, 8),
        record,
        stack: cg.img.bss(stack as u32, 16),
        stack_bytes: stack,
        hooks_exit: exit,
    };
    cg.section = cg.tracer.section("C entry points (R54)".into());
    cg.tag(What::Inserted(Ins::Entry), Span::default());
    let mut symbols = Vec::new();
    let init_name = format!("{prefix}__init");
    let detail_name = format!("{prefix}__detail");
    symbols.push((cg.emit_init(&lib, init, &init_name), init_name));
    symbols.push((cg.emit_detail(&lib, &detail_name), detail_name));
    for p in &plans {
        symbols.push((cg.emit_wrapper(p, &lib, ranges)?, p.c_name.clone()));
    }
    cg.emit_stop(&lib);
    let end = cg.a.new_label();
    cg.a.bind(end);
    let header = cg.header(prefix, &plans, stack, ranges);
    let code = std::mem::take(&mut cg.a).finish().map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("internal code generation error: {e}"),
        )
    })?;
    // Each symbol's size: to the next symbol's start, the last to the end
    // of the entry points.
    let mut starts: Vec<(usize, String)> = symbols
        .iter()
        .map(|(l, n)| (code.label_offset(*l), n.clone()))
        .collect();
    starts.sort();
    let end_at = code.label_offset(end);
    let exports_out: Vec<ObjExport> = starts
        .iter()
        .enumerate()
        .map(|(k, (at, name))| ObjExport {
            name: name.clone(),
            at: *at,
            size: starts.get(k + 1).map_or(end_at, |n| n.0) - at,
        })
        .collect();
    let mut trace = std::mem::take(&mut cg.tracer.trace);
    trace.stubs = cg
        .stub_labels
        .iter()
        .map(|&(l, c, s)| (code.label_offset(l), c, s))
        .collect();
    let object = match target {
        Target::LinuxX64 => crate::native::object::elf(&cg.img, &code, &exports_out),
        Target::WindowsX64 => crate::native::object::coff(&cg.img, &code, &exports_out),
    }
    .map_err(|e| {
        Diagnostic::error(
            "L0701",
            Span::default(),
            format!("cannot write the object file: {e}"),
        )
    })?;
    Ok(LibraryOutput {
        object,
        header,
        code_bytes: code.code.len(),
        stack_bytes: stack,
        symbols: symbols.into_iter().map(|(_, n)| n).collect(),
        trace,
    })
}

impl<'p> Cg<'p> {
    /// The C type of a scalar or a record field's element.
    fn c_type(&self, sc: Sc, name: &str, prefix: &str) -> String {
        match self.agg_kind(sc) {
            Some(AggKind::Record { text, .. }) => format!("{prefix}_{}", text.to_ascii_lowercase()),
            Some(AggKind::Text(n)) => format!("{prefix}_text_{n}"),
            _ => match self.boundary_leaf(sc, name, None) {
                Some(l) => c_scalar(&l, prefix, &self.choice_names()),
                None => "int64_t".into(),
            },
        }
    }

    fn choice_names(&self) -> Vec<String> {
        self.ir
            .choices
            .iter()
            .map(|(n, _)| n.norm.clone())
            .collect()
    }

    /// Records (and texts) a type needs declared first, in order.
    fn needs(&self, sc: Sc, out: &mut Vec<Sc>) {
        if out.contains(&sc) {
            return;
        }
        match self.agg_kind(sc).cloned() {
            Some(AggKind::Record { fields, .. }) => {
                for f in &fields {
                    if f.elem.is_agg() {
                        self.needs(f.elem, out);
                    }
                }
                out.push(sc);
            }
            Some(AggKind::Text(_)) => out.push(sc),
            _ => {}
        }
    }

    /// The C header: the statuses, the boundary's types with their layout
    /// checked by the compiler, and each entry point, its Lane signature
    /// (contracts and ranges) above it as a comment.
    fn header(&self, prefix: &str, plans: &[Plan], stack: u64, ranges: &FieldRanges) -> String {
        let up = prefix.to_ascii_uppercase();
        let guard = format!("{up}_LANE_H");
        let choices = self.choice_names();
        let mut h = String::new();
        h.push_str(&format!(
            "/* {prefix}.h: the C interface of the Lane package `{prefix}`, written by\n   `lane build --library` (design notes 13.4, R54). Don't edit it: build again.\n\n   Call {prefix}__init() once before anything else, and again after a call\n   returns {up}__STOPPED or {up}__OUTPUT_FAILED. Every entry point returns a\n   status and gives its result, if any, through the pointers it takes last.\n   The library runs one call at a time on a stack of its own ({} KiB), and\n   keeps no pointer it is given after the call returns. */\n\n",
            stack / 1024
        ));
        h.push_str(&format!("#ifndef {guard}\n#define {guard}\n\n#include <stddef.h>\n#include <stdint.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n"));
        h.push_str(&format!(
            "/* What a call did. */\ntypedef int32_t {prefix}__status;\n"
        ));
        for (name, value, what) in STATUSES {
            h.push_str(&format!(
                "#define {up}__{name} {value} /* {} */\n",
                what.replace("P__", &format!("{prefix}__"))
            ));
        }
        h.push_str(&format!(
            "\n/* Set up the static data: before any other call, and after a stop.\n   Returns {up}__OK, {up}__BUSY, or {up}__STOPPED if the set-up stops. */\n{prefix}__status {prefix}__init(void);\n\n/* The detail of the last status: after {up}__BAD_ARGUMENT the C argument's\n   position (1 for the first; an array's pointer for the array), after {up}__STOPPED the stop's code (1040\n   for L1040), and after {up}__HALTED still the code of the stop that halted\n   it; otherwise 0. */\nint64_t {prefix}__detail(void);\n\n"
        ));
        // The choices and records the entry points use.
        let mut used_choices: Vec<u16> = Vec::new();
        let mut records: Vec<Sc> = Vec::new();
        let note_leaf = |l: &BLeaf, used: &mut Vec<u16>| {
            if let BLeaf::Choice(id, _) = l {
                if !used.contains(id) {
                    used.push(*id);
                }
            }
        };
        for p in plans {
            for q in &p.params {
                match q {
                    BParam::Scalar(l) | BParam::Array { elem: l, .. } => {
                        note_leaf(l, &mut used_choices)
                    }
                    BParam::Record(sc) => self.needs(*sc, &mut records),
                    BParam::Nullable { leaf: Some(l), .. } => note_leaf(l, &mut used_choices),
                    BParam::Nullable { base, .. } => self.needs(*base, &mut records),
                }
            }
            match &p.result {
                Result_::Scalar(l, _) | Result_::Array { elem: l, .. } => {
                    note_leaf(l, &mut used_choices)
                }
                Result_::Record(sc) => self.needs(*sc, &mut records),
                Result_::Nullable { leaf: Some(l), .. } => note_leaf(l, &mut used_choices),
                Result_::Nullable { base, .. } => self.needs(*base, &mut records),
                Result_::None => {}
            }
        }
        for sc in &records {
            if let Some(AggKind::Record { fields, .. }) = self.agg_kind(*sc) {
                for f in fields {
                    if let Sc::Choice(id) = f.elem {
                        if !used_choices.contains(&id) {
                            used_choices.push(id);
                        }
                    }
                }
            }
        }
        used_choices.sort_unstable();
        for id in used_choices {
            let (name, members) = &self.ir.choices[id as usize];
            h.push_str(&format!(
                "/* choice {}: a member's position, 0 to {}. */\ntypedef int32_t {prefix}_{};\n",
                name.text,
                members.len() - 1,
                choices[id as usize]
            ));
            for (k, m) in members.iter().enumerate() {
                h.push_str(&format!(
                    "#define {up}_{} {k}\n",
                    m.text.to_ascii_uppercase()
                ));
            }
            h.push('\n');
        }
        for sc in &records {
            match self.agg_kind(*sc).cloned() {
                Some(AggKind::Text(n)) => {
                    h.push_str(&format!(
                        "/* Text of capacity {n}: its length (0 to {n}), then its characters\n   (each 0 to 127; those past the length are ignored). */\ntypedef struct {prefix}_text_{n} {{\n    int64_t length;\n    char characters[{n}];\n}} {prefix}_text_{n};\n"
                    ));
                    h.push_str(&format!(
                        "typedef char {prefix}_text_{n}_is_lane_layout[(sizeof({prefix}_text_{n}) == {}) ? 1 : -1];\n\n",
                        sc.size()
                    ));
                }
                Some(AggKind::Record { text, fields }) => {
                    let rec = text.to_ascii_lowercase();
                    let cname = format!("{prefix}_{rec}");
                    h.push_str(&format!(
                        "/* record {text}: Lane's layout, each field at its natural alignment. */\ntypedef struct {cname} {{\n"
                    ));
                    for f in &fields {
                        let ty = self.c_type(f.elem, &f.norm, prefix);
                        let dims: String = f.dims.iter().map(|d| format!("[{d}]")).collect();
                        let note = match (self.agg_kind(f.elem), f.elem) {
                            (Some(_), _) => String::new(),
                            (None, Sc::Int) => match ranges.leaf_of(self, Sc::Int, &rec, &f.norm) {
                                Some(l) => format!(" /* {} */", leaf_note(&l)),
                                None => " /* any */".into(),
                            },
                            (None, s) => match self.boundary_leaf(s, &f.norm, None) {
                                Some(l) => format!(" /* {} */", leaf_note(&l)),
                                None => String::new(),
                            },
                        };
                        h.push_str(&format!("    {ty} {}{dims};{note}\n", f.norm));
                    }
                    h.push_str(&format!("}} {cname};\n"));
                    // The compiler checks the layout: an array of size -1
                    // is an error (C89 and C++ have no `_Static_assert`).
                    h.push_str(&format!(
                        "typedef char {cname}_is_lane_layout[(sizeof({cname}) == {}",
                        sc.size()
                    ));
                    for f in &fields {
                        h.push_str(&format!(
                            "\n    && offsetof({cname}, {}) == {}",
                            f.norm, f.offset
                        ));
                    }
                    h.push_str(") ? 1 : -1];\n\n");
                }
                _ => {}
            }
        }
        for p in plans {
            h.push_str("/* Lane:\n");
            for line in p.signature.lines() {
                h.push_str(&format!("   {}\n", line.replace("*/", "* /")));
            }
            let info = self.funcs[p.func].info;
            let mut args = Vec::new();
            for (k, q) in p.params.iter().enumerate() {
                let name = &info.locals[k].name.norm;
                match q {
                    BParam::Scalar(l) => {
                        args.push(format!("{} {name}", c_scalar(l, prefix, &choices)));
                        h.push_str(&format!("   {name}: {}\n", leaf_note(l)));
                    }
                    BParam::Record(sc) => {
                        args.push(format!("const {} *{name}", self.c_type(*sc, name, prefix)));
                    }
                    BParam::Nullable { base, leaf, .. } => {
                        let ty = match leaf {
                            Some(l) => c_scalar(l, prefix, &choices),
                            None => self.c_type(*base, name, prefix),
                        };
                        args.push(format!("const {ty} *{name}"));
                        match leaf {
                            Some(l) => h.push_str(&format!(
                                "   {name}: NULL for null, else points to {}\n",
                                leaf_note(l)
                            )),
                            None => h.push_str(&format!("   {name}: NULL for null\n")),
                        }
                    }
                    BParam::Array {
                        elem, dims, text, ..
                    } => {
                        args.push(format!(
                            "const {} *{name}",
                            c_scalar(elem, prefix, &choices)
                        ));
                        if *dims == 1 {
                            args.push(format!("int64_t {name}_length"));
                        } else {
                            for d in 1..=*dims {
                                args.push(format!("int64_t {name}_length_{d}"));
                            }
                        }
                        h.push_str(&format!(
                            "   {name}: {}{}, read in place for the call only\n",
                            if *text { "text, " } else { "each " },
                            leaf_note(elem)
                        ));
                    }
                }
            }
            match &p.result {
                Result_::Scalar(l, _) => {
                    args.push(format!("{} *result", c_scalar(l, prefix, &choices)));
                    h.push_str(&format!("   result: {}\n", leaf_note(l)));
                }
                Result_::Record(sc) => {
                    args.push(format!("{} *result", self.c_type(*sc, "", prefix)));
                }
                Result_::Nullable { base, leaf, .. } => {
                    let ty = match leaf {
                        Some(l) => c_scalar(l, prefix, &choices),
                        None => self.c_type(*base, "", prefix),
                    };
                    args.push(format!("{ty} *result"));
                    args.push("uint8_t *result_present".into());
                    let note = match leaf {
                        Some(l) => leaf_note(l),
                        None => "the record".into(),
                    };
                    h.push_str(&format!(
                        "   result: {note} or null: result_present is 1 when there is a value,\n   0 for null (and the result all zeroes)\n"
                    ));
                }
                Result_::Array {
                    elem,
                    dims,
                    varying: false,
                    ..
                } => {
                    args.push(format!("{} *result", c_scalar(elem, prefix, &choices)));
                    let shape: Vec<String> = dims.iter().map(|d| group(i128::from(*d))).collect();
                    h.push_str(&format!(
                        "   result: each {}, written to a buffer of {} elements, row after row\n",
                        leaf_note(elem),
                        shape.join(" by ")
                    ));
                }
                Result_::Array {
                    elem,
                    dims,
                    varying: true,
                    text,
                    ..
                } => {
                    args.push(format!("{} *result", c_scalar(elem, prefix, &choices)));
                    args.push("int64_t *result_length".into());
                    let cap = group(i128::from(dims[0]));
                    h.push_str(&if *text {
                        format!("   result: text of at most {cap} characters (each 0 to 127), written to a\n   buffer of {cap}, and its length to result_length\n")
                    } else {
                        format!(
                            "   result: each {}, at most {cap} written to a buffer of {cap}, and how\n   many to result_length\n",
                            leaf_note(elem)
                        )
                    });
                }
                Result_::None => {}
            }
            if args.is_empty() {
                args.push("void".into());
            }
            h.push_str("*/\n");
            if let Result_::Array { dims, varying, .. } = &p.result {
                let up_name = p.c_name.to_ascii_uppercase();
                if *varying {
                    h.push_str(&format!("#define {up_name}_RESULT_CAPACITY {}\n", dims[0]));
                } else if dims.len() == 1 {
                    h.push_str(&format!("#define {up_name}_RESULT_LENGTH {}\n", dims[0]));
                } else {
                    for (d, n) in dims.iter().enumerate() {
                        h.push_str(&format!("#define {up_name}_RESULT_LENGTH_{} {n}\n", d + 1));
                    }
                }
            }
            h.push_str(&format!(
                "{prefix}__status {}({});\n\n",
                p.c_name,
                args.join(", ")
            ));
        }
        h.push_str(&format!(
            "#ifdef __cplusplus\n}}\n#endif\n\n#endif /* {guard} */\n"
        ));
        h
    }
}
