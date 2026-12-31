//! Built-in procedures and functions provided by the stage 0 language.
//! These are language-provided (verified once), standing in for the
//! eventual standard library (R16: no user generics, so the language
//! supplies operations that work on any type).

#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    pub name: &'static str,
    pub is_procedure: bool,
    pub arity: usize,
}

impl Builtin {
    /// Whether a call gives a value: every function, and the procedures
    /// that give a result ([`EFFECT_FUNCTIONS`]).
    pub fn gives(&self) -> bool {
        !self.is_procedure || EFFECT_FUNCTIONS.contains(&self.name)
    }
}

/// The built-in procedures that give a result (R37): they act on the world
/// outside the program (opening a file, reading on from where the last read
/// stopped), so only procedures may call them, and their result is read
/// only as the whole value of a declaration, an assignment, or a `return`.
/// Provisional (13.10).
pub const EFFECT_FUNCTIONS: &[&str] = &[
    "open_file",
    "read_chunk",
    "create_file",
    "append_file",
    "write_file",
    "current_folder",
    // A channel's oldest item, taken from it (LN-502).
    "received",
];

/// The built-ins that read the world outside the program and change
/// nothing (LN-015, LN-201): a file, its length, the arguments, the file
/// number of standard input. Only procedures call them (L0622), and no
/// proof line does (L0908), so a function's result depends on its
/// parameters alone (R37). A read may stand anywhere in a procedure's
/// expression, as a view does (`argument(k)[first + 1__count_i .. first + n]`): unlike
/// [`EFFECT_FUNCTIONS`], it changes nothing a later read sees.
pub const READ_FUNCTIONS: &[&str] = &[
    "read_file",
    "file_length",
    "argument_count",
    "argument",
    "standard_input",
    // Concurrency (LN-502, LN-509): a shared value as it was at the job's
    // release, and the time.
    "latest",
    "release_time",
    "clock_time",
    // A register's bytes (LN-561): one access of its width, which the
    // compiler wraps in `decoded` (`devices/expand.rs`).
    "read_device",
];

/// The built-ins that use a connection between tasks (LN-502, LN-504):
/// each takes the connection first. `publish` and `send` write one,
/// `latest` and `received` read one.
pub const CONNECTION_BUILTINS: &[&str] = &["latest", "publish", "send", "received"];

/// The concurrency built-ins (LN-502, LN-509), which only a job of a
/// program with tasks or a test program's scenario runs (LN-1265).
pub const TASK_BUILTINS: &[&str] = &[
    "latest",
    "publish",
    "send",
    "received",
    "release_time",
    "clock_time",
    "run_until",
    "raise",
    "overrun",
    "watch",
    // Device registers (LN-561, LN-573), on the VM a simulated device.
    "read_device",
    "write_device",
];

/// The built-ins that use a device register (LN-561), each taking the
/// device first: `read_device(d)` gives its bytes, `write_device(d,
/// bytes)` stores them, each one access of the register's width. The
/// source writes records; `devices/expand.rs` adds the `decoded` and
/// `encoded`.
pub const DEVICE_BUILTINS: &[&str] = &["read_device", "write_device"];

/// The built-ins a test program's scenario drives the system with
/// (LN-1265), which only its own file's routines call: run until a time,
/// raise an interrupt, make a task's next job overrun its budget, and
/// watch a connection.
pub const SCENARIO_BUILTINS: &[&str] = &["run_until", "raise", "overrun", "watch"];

/// The built-ins whose result is a type the language provides in its own
/// recipe (`process::RECIPE`): (built-in, type, lowercased).
pub const TYPED_RESULTS: &[(&str, &str)] = &[
    ("open_file", "open_result"),
    ("read_chunk", "read_result"),
    ("create_file", "open_result"),
    ("append_file", "open_result"),
    ("write_file", "write_result"),
    ("current_folder", "folder_result"),
];

pub const ALL: &[Builtin] = &[
    Builtin {
        name: "read_file",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "file_length",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "character_code",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "character_from_code",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "minimum",
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: "maximum",
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: "to_bits8",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "to_bits16",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "to_bits32",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "to_bits64",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "to_byte",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "to_count",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "absolute_value",
        is_procedure: false,
        arity: 1,
    },
    // Floats (R59, `floats.rs`): a whole number as a float. A float
    // becomes a whole number only by a rounding method (R25).
    Builtin {
        name: "to_float",
        is_procedure: false,
        arity: 1,
    },
    // `to_float(n)` where binary32 is wanted (LN-620): the unit checker
    // renames the call; no program can write the name.
    Builtin {
        name: crate::floats::TO_FLOAT32,
        is_procedure: false,
        arity: 1,
    },
    // The correctly rounded square root of a float (LN-906), in the
    // square root of its unit.
    Builtin {
        name: "square_root",
        is_procedure: false,
        arity: 1,
    },
    // Fixed point (LN-108, `fixed.rs`): a whole number as a fixed-point
    // value of delta 1, exact, converted to its destination's delta where
    // it is stored. The unit checker removes the call (the stored whole
    // number is the number itself), so no engine sees it. Of a float
    // (LN-923), it is renamed below.
    Builtin {
        name: "to_fixed",
        is_procedure: false,
        arity: 1,
    },
    // LN-923: `to_float(x)` of a fixed-point value and `to_fixed(y)` of a
    // float, as the unit checker renames them, each with the N of the
    // delta 1/N as a second argument (`floats::FIXED_TO_FLOAT`,
    // `floats::TO_FIXED`); no program can write the names.
    Builtin {
        name: crate::floats::FIXED_TO_FLOAT,
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::FIXED_TO_FLOAT32,
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::TO_FIXED[0],
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::TO_FIXED[1],
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::TO_FIXED[2],
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::TO_FIXED[3],
        is_procedure: false,
        arity: 2,
    },
    Builtin {
        name: crate::floats::TO_FIXED[4],
        is_procedure: false,
        arity: 2,
    },
    // `on compare(a, b)` (R20): only that head writes it, since `compare`
    // is a keyword.
    Builtin {
        name: "compare",
        is_procedure: false,
        arity: 2,
    },
    // The process interface (provisional, design notes 13.10).
    Builtin {
        name: "argument_count",
        is_procedure: false,
        arity: 0,
    },
    Builtin {
        name: "argument",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "write_output",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "write_error",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "standard_input",
        is_procedure: false,
        arity: 0,
    },
    Builtin {
        name: "open_file",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "read_chunk",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "close_file",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "create_file",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "append_file",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "write_file",
        is_procedure: true,
        arity: 2,
    },
    Builtin {
        name: "current_folder",
        is_procedure: true,
        arity: 0,
    },
    // Concurrency (LN-502 to LN-504, LN-509): procedures only, since they
    // act on the world (LN-015).
    Builtin {
        name: "latest",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "publish",
        is_procedure: true,
        arity: 2,
    },
    Builtin {
        name: "send",
        is_procedure: true,
        arity: 2,
    },
    Builtin {
        name: "received",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "release_time",
        is_procedure: false,
        arity: 0,
    },
    Builtin {
        name: "clock_time",
        is_procedure: false,
        arity: 0,
    },
    // A test program's scenario (LN-1265): procedures, since they drive
    // the system.
    Builtin {
        name: "run_until",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "raise",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "overrun",
        is_procedure: true,
        arity: 1,
    },
    Builtin {
        name: "watch",
        is_procedure: true,
        arity: 1,
    },
    // Device registers (LN-561, LN-573). A read, like `latest`, is a read
    // function: only procedures call it (L0622), and `devices/expand.rs`
    // makes it the whole value of a declaration, an assignment or a
    // `return` (L1264), so a read that clears a field is one effect in
    // plain order (R37) though `decoded` wraps it. A write is a procedure.
    Builtin {
        name: "read_device",
        is_procedure: false,
        arity: 1,
    },
    Builtin {
        name: "write_device",
        is_procedure: true,
        arity: 2,
    },
];

pub fn find(norm: &str) -> Option<&'static Builtin> {
    ALL.iter().find(|b| b.name == norm)
}

/// The language-provided type a built-in gives, if any (lowercased).
pub fn typed_result(norm: &str) -> Option<&'static str> {
    TYPED_RESULTS
        .iter()
        .find(|(b, _)| *b == norm)
        .map(|(_, t)| *t)
}

/// Language-provided methods (R85 call style): the collection methods
/// (R92) and the text helpers. None of them changes its receiver: `add` and
/// the `without_*` methods give a new collection, so a change is written
/// `q := q.add(item);` (R37). Their names are reserved, so no procedure may
/// use them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `q.add(item)`: the collection with the item at the end of a queue,
    /// or in its place in a set.
    Add,
    /// `q.first()`: the first item (oldest; smallest key), or null.
    First,
    /// `q.last()`: the last item (newest; largest key), or null.
    Last,
    /// `q.without_first()`: the collection without its first item (an
    /// empty one stays empty).
    WithoutFirst,
    /// `q.without_last()`: the collection without its last item.
    WithoutLast,
    /// `s.index_of(item)`: the position in sorted order, or null.
    IndexOf,
    /// `s.contains(item)` on a set, `m.contains(key)` on a map: a flag.
    Contains,
    /// `t.starts_with(other)`: a flag.
    StartsWith,
    /// `t.find(other)`: the first position of `other` in `t`, or null.
    Find,
    /// `t.find_last(other)`: the last position of `other` in `t`, or null.
    FindLast,
    /// `t.parse_integer()`: an optional sign (`-` or `+`) and digits at the
    /// start.
    ParseInteger,
    /// `c.dropped()`: how many items a full channel has dropped so far
    /// (LN-504), read by its senders and its receiver.
    Dropped,
    /// `t.find_basic(PATTERN)`: the leftmost-longest match of a POSIX
    /// basic pattern known when compiling, or null (LN-476, 10.6a).
    FindBasic,
    /// `t.find_extended(PATTERN)`: the same, in POSIX extended syntax.
    FindExtended,
    /// `t.find_backtracking_basic(PATTERN, BUDGET__COUNT_I)`: a basic
    /// pattern that may hold back-references, searched within a budget of
    /// steps; a `backtracked_match` outcome.
    FindBacktrackingBasic,
    /// `t.find_backtracking_extended(PATTERN, BUDGET__COUNT_I)`.
    FindBacktrackingExtended,
    /// `t.matches_basic(PATTERN)`: whether a basic pattern known when
    /// compiling matches anywhere in `t`, a flag, found without working out
    /// the match (LN-1837).
    MatchesBasic,
    /// `t.matches_extended(PATTERN)`: the same, in extended syntax.
    MatchesExtended,
    /// `t.find_compiled(p)`: the leftmost-longest match of a pattern
    /// compiled while running (`compile_basic`, LN-1836), or null.
    FindCompiled,
    /// `t.find_backtracking_compiled(p, BUDGET__COUNT_I)`: a compiled
    /// pattern searched by backtracking; a `backtracked_match` outcome.
    FindBacktrackingCompiled,
    /// `t.matches_compiled(p)`: whether a compiled pattern matches, a flag.
    MatchesCompiled,
    /// `t.find_compiled_from(p, AT__INDEX_I)`: `find_compiled` starting at
    /// position `AT`, where `^` doesn't match (LN-1838).
    FindCompiledFrom,
    /// `t.find_backtracking_compiled_from(p, BUDGET__COUNT_I, AT__INDEX_I)`:
    /// `find_backtracking_compiled` starting at position `AT`.
    FindBacktrackingCompiledFrom,
    /// `t.find_compiled_within(p, AT__INDEX_I, END__INDEX_I)`: a match from
    /// `AT` up to `END`, where `$` matches only at `t`'s own end (LN-2084).
    FindCompiledWithin,
    /// `t.find_backtracking_compiled_within(p, BUDGET__COUNT_I, AT__INDEX_I,
    /// END__INDEX_I)`: the same, by backtracking.
    FindBacktrackingCompiledWithin,
}

pub const METHODS: &[(&str, Method, usize)] = &[
    ("add", Method::Add, 1),
    ("first", Method::First, 0),
    ("last", Method::Last, 0),
    ("without_first", Method::WithoutFirst, 0),
    ("without_last", Method::WithoutLast, 0),
    ("index_of", Method::IndexOf, 1),
    ("contains", Method::Contains, 1),
    ("starts_with", Method::StartsWith, 1),
    ("find", Method::Find, 1),
    ("find_last", Method::FindLast, 1),
    ("parse_integer", Method::ParseInteger, 0),
    ("dropped", Method::Dropped, 0),
    ("find_basic", Method::FindBasic, 1),
    ("find_extended", Method::FindExtended, 1),
    ("find_backtracking_basic", Method::FindBacktrackingBasic, 2),
    (
        "find_backtracking_extended",
        Method::FindBacktrackingExtended,
        2,
    ),
    ("matches_basic", Method::MatchesBasic, 1),
    ("matches_extended", Method::MatchesExtended, 1),
    ("find_compiled", Method::FindCompiled, 1),
    (
        "find_backtracking_compiled",
        Method::FindBacktrackingCompiled,
        2,
    ),
    ("matches_compiled", Method::MatchesCompiled, 1),
    ("find_compiled_from", Method::FindCompiledFrom, 2),
    (
        "find_backtracking_compiled_from",
        Method::FindBacktrackingCompiledFrom,
        3,
    ),
    ("find_compiled_within", Method::FindCompiledWithin, 3),
    (
        "find_backtracking_compiled_within",
        Method::FindBacktrackingCompiledWithin,
        4,
    ),
];

/// The collection methods replaced when methods stopped changing their
/// receiver (R92): how to write each now, for a receiver shown as `x`.
pub fn replaced_method(norm: &str, x: &str) -> Option<String> {
    let end = norm.strip_prefix("take_").or(norm.strip_prefix("peek_"))?;
    if end != "first" && end != "last" {
        return None;
    }
    Some(if norm.starts_with("take_") {
        format!(
            "`{norm}` was replaced: read with `{x}.{end}()`, then `{x} := {x}.without_{end}();`"
        )
    } else {
        format!("`{norm}` was replaced by `{end}()`, which only reads: `{x}.{end}()`")
    })
}

impl Method {
    pub fn find(norm: &str) -> Option<Method> {
        METHODS.iter().find(|m| m.0 == norm).map(|m| m.1)
    }

    pub fn name(self) -> &'static str {
        METHODS.iter().find(|m| m.1 == self).map_or("", |m| m.0)
    }

    pub fn arity(self) -> usize {
        METHODS.iter().find(|m| m.1 == self).map_or(0, |m| m.2)
    }

    /// The methods that give their receiver's collection, changed: `add`
    /// and the `without_*` methods. `x := x.add(item);` (the same variable
    /// on both sides) runs in place, since nothing else sees `x` meanwhile.
    pub fn gives_collection(self) -> bool {
        matches!(
            self,
            Method::Add | Method::WithoutFirst | Method::WithoutLast
        )
    }

    /// The text helpers (the others belong to collections).
    pub fn is_text(self) -> bool {
        matches!(
            self,
            Method::StartsWith
                | Method::Find
                | Method::FindLast
                | Method::ParseInteger
                | Method::FindBasic
                | Method::FindExtended
                | Method::FindBacktrackingBasic
                | Method::FindBacktrackingExtended
                | Method::MatchesBasic
                | Method::MatchesExtended
                | Method::FindCompiled
                | Method::FindBacktrackingCompiled
                | Method::MatchesCompiled
                | Method::FindCompiledFrom
                | Method::FindBacktrackingCompiledFrom
                | Method::FindCompiledWithin
                | Method::FindBacktrackingCompiledWithin
        )
    }

    /// A pattern method whose pattern is known when compiling (LN-476):
    /// its syntax, and whether it backtracks.
    pub fn pattern(self) -> Option<(crate::regex::Flavour, bool)> {
        use crate::regex::Flavour;
        match self {
            Method::FindBasic | Method::MatchesBasic => Some((Flavour::Basic, false)),
            Method::FindExtended | Method::MatchesExtended => Some((Flavour::Extended, false)),
            Method::FindBacktrackingBasic => Some((Flavour::Basic, true)),
            Method::FindBacktrackingExtended => Some((Flavour::Extended, true)),
            _ => None,
        }
    }

    /// A search of a pattern compiled while running (LN-1836): whether it
    /// backtracks.
    pub fn compiled(self) -> Option<bool> {
        match self {
            Method::FindCompiled
            | Method::MatchesCompiled
            | Method::FindCompiledFrom
            | Method::FindCompiledWithin => Some(false),
            Method::FindBacktrackingCompiled
            | Method::FindBacktrackingCompiledFrom
            | Method::FindBacktrackingCompiledWithin => Some(true),
            _ => None,
        }
    }

    /// A compiled search that starts at a given position (LN-1838): the
    /// position is its last argument, or the one before the end.
    pub fn starts_at(self) -> bool {
        matches!(
            self,
            Method::FindCompiledFrom
                | Method::FindBacktrackingCompiledFrom
                | Method::FindCompiledWithin
                | Method::FindBacktrackingCompiledWithin
        )
    }

    /// A compiled search that ends at a given position (LN-2084), its last
    /// argument, after its start.
    pub fn ends_at(self) -> bool {
        matches!(
            self,
            Method::FindCompiledWithin | Method::FindBacktrackingCompiledWithin
        )
    }

    /// Any pattern search, its pattern known when compiling or compiled.
    pub fn searches(self) -> bool {
        self.pattern().is_some() || self.compiled().is_some()
    }

    /// A pattern search that gives only whether it matched (LN-1837).
    pub fn only_whether(self) -> bool {
        matches!(
            self,
            Method::MatchesBasic | Method::MatchesExtended | Method::MatchesCompiled
        )
    }
}

/// `x := x.add(item);`, `x := x.without_first();`, or `x := x.without_last();`
/// with the same variable on both sides: the method runs on `x` in place
/// instead of on a copy. Nothing can see `x` between reading and storing
/// it, so the result is the same (R92). Gives `x`, the method, and its
/// arguments.
pub fn in_place_method<'e>(
    target: &'e crate::ast::Expr,
    value: &'e crate::ast::Expr,
) -> Option<(&'e crate::ast::Name, Method, &'e [crate::ast::Expr])> {
    use crate::ast::ExprKind;
    let (
        ExprKind::Name(x),
        ExprKind::MethodCall {
            receiver,
            method,
            args,
        },
    ) = (&target.kind, &value.kind)
    else {
        return None;
    };
    let ExprKind::Name(r) = &receiver.kind else {
        return None;
    };
    let m = Method::find(&method.norm).filter(|m| m.gives_collection())?;
    (r.norm == x.norm).then_some((x, m, &args[..]))
}

// ----- running them -------------------------------------------------------------

use std::io::Write;
use std::path::Path;
use std::rc::Rc;

use crate::span::Span;
use crate::value::{mask, rt, RecordInfo, Value, R};

/// A built-in, as the VM runs it (LN-355): one table and one
/// implementation. Their typing rules are `types::builtin`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Id {
    ReadFile,
    FileLength,
    CharacterCode,
    CharacterFromCode,
    Minimum,
    Maximum,
    ToBits(u8),
    ToCount,
    ToByte,
    AbsoluteValue,
    /// `to_float(n)`.
    ToFloat,
    /// `to_float(n)` in a binary32 place (LN-620), never written: the unit
    /// checker renames the call (`floats::TO_FLOAT32`).
    ToFloat32,
    /// `square_root(x)`, of a float.
    SquareRoot,
    /// `compare(a, b)`, giving a `compare_outcome`.
    Compare,
    /// `x.round_toward_zero()` and the other methods on a float: a whole
    /// number (R25, LN-202). Never written as a call.
    ToWhole(crate::ast::Rounding),
    /// `to_float(x)` of a fixed-point value (LN-923): its stored whole
    /// number and the N of its delta, as the nearest binary64 or, in a
    /// binary32 place, binary32 (`floats::fixed_to_float`). Never written.
    FixedToFloat,
    FixedToFloat32,
    /// `to_fixed(y).round_x()` of a float (LN-923): `y` and the N of the
    /// destination's delta, as its stored whole number, rounded as written
    /// (`floats::to_fixed`). Never written.
    FloatToFixed(crate::ast::Rounding),
    /// A process built-in: its position in `process::NAMES`.
    Process(u8),
    /// A concurrency built-in (LN-502, LN-509): its position in
    /// [`TASK_BUILTINS`]. Only a job of a running system runs one
    /// (`tasks::run`).
    Task(u8),
}

impl Id {
    pub fn from_name(name: &str) -> Option<Id> {
        Some(match name {
            "read_file" => Id::ReadFile,
            "file_length" => Id::FileLength,
            "character_code" => Id::CharacterCode,
            "character_from_code" => Id::CharacterFromCode,
            "minimum" => Id::Minimum,
            "maximum" => Id::Maximum,
            "to_bits8" => Id::ToBits(8),
            "to_bits16" => Id::ToBits(16),
            "to_bits32" => Id::ToBits(32),
            "to_bits64" => Id::ToBits(64),
            "to_count" => Id::ToCount,
            "to_byte" => Id::ToByte,
            "absolute_value" => Id::AbsoluteValue,
            "to_float" => Id::ToFloat,
            crate::floats::TO_FLOAT32 => Id::ToFloat32,
            crate::floats::FIXED_TO_FLOAT => Id::FixedToFloat,
            crate::floats::FIXED_TO_FLOAT32 => Id::FixedToFloat32,
            _ if crate::floats::to_fixed_rounding(name).is_some() => {
                Id::FloatToFixed(crate::floats::to_fixed_rounding(name)?)
            }
            "square_root" => Id::SquareRoot,
            "compare" => Id::Compare,
            _ if TASK_BUILTINS.contains(&name) => {
                Id::Task(TASK_BUILTINS.iter().position(|n| *n == name)? as u8)
            }
            _ => Id::Process(crate::process::NAMES.iter().position(|n| *n == name)? as u8),
        })
    }
}

/// What a built-in may touch: the program's output, its folder (paths
/// are relative to it), its process (arguments, files, status), and the
/// record types a process built-in's result is made of.
pub struct World<'w, 'p> {
    pub out: &'w mut dyn Write,
    pub base_dir: &'w Path,
    pub process: &'w mut crate::process::Process<'p>,
    pub records: &'w dyn Fn(&str) -> Option<Rc<RecordInfo>>,
}

/// Run built-in `id` on its arguments, already evaluated left to right.
/// Every error is at `span`, the call, on every engine and natively.
pub fn run(id: Id, args: Vec<Value>, world: World, span: Span) -> R<Option<Value>> {
    if let Id::Process(k) = id {
        let name = crate::process::NAMES[k as usize];
        return world
            .process
            .call(name, args, world.out, world.records, span);
    }
    if let Id::Task(k) = id {
        let name = TASK_BUILTINS[k as usize];
        return match world.process.tasks.as_mut() {
            Some(live) => live.call(name, args, span),
            None => Err(rt(
                "L1050",
                span,
                format!("`{name}` runs only in a job of a program with tasks"),
            )),
        };
    }
    let mut args = args.into_iter();
    let mut next = || args.next().expect("checked argument count");
    let int =
        |v: Value| -> R<i64> {
            match v {
            Value::Int(i) => Ok(i),
            // LN-1403: as `types::builtin` says.
            Value::Wide(_) | Value::Huge(_) => Err(rt(
                "L1010",
                span,
                format!(
                    "expected a 64-bit number, found one of {} bits",
                    if matches!(v, Value::Wide(_)) { 128 } else { crate::semantics::MAX_BITS }
                ),
            )
            .with_help(
                "store it where a range of 64 bits is declared first, which checks that it fits",
            )),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a number, found a {}", v.kind()),
            )),
        }
        };
    match id {
        Id::ReadFile | Id::FileLength => {
            let path = next().display();
            let full = world.base_dir.join(&path);
            let bytes = std::fs::read(&full).map_err(|e| {
                rt(
                    "L1008",
                    span,
                    format!("cannot read `{}`: {e}", full.display()),
                )
            })?;
            if let Some(pos) = bytes.iter().position(|b| !b.is_ascii()) {
                return Err(rt(
                    "L1008",
                    span,
                    format!("`{path}` is not ASCII (byte {pos})"),
                ));
            }
            if id == Id::FileLength {
                return Ok(Some(Value::Int(bytes.len() as i64)));
            }
            // Text, as long as the file (LN-195).
            Ok(Some(Value::text_of(&bytes)))
        }
        Id::CharacterCode => match next() {
            Value::Char(c) => Ok(Some(Value::Int(i64::from(c)))),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a character, found a {}", v.kind()),
            )),
        },
        Id::CharacterFromCode => {
            let n = int(next())?;
            crate::collections::character_from_code(n, span).map(Some)
        }
        Id::Minimum | Id::Maximum => {
            let a = next();
            let b = next();
            let less = crate::operators::less(&a, &b, span)?;
            // A 128-bit one makes the result 128 bits (LN-1403).
            let wide = matches!(a, Value::Wide(_)) || matches!(b, Value::Wide(_));
            let v = if (id == Id::Minimum) == less { a } else { b };
            Ok(Some(if wide { v.widened() } else { v }))
        }
        Id::ToBits(width) => {
            let n = int(next())?;
            match u64::try_from(n) {
                Ok(v) if v <= mask(width) => Ok(Some(Value::Bits { value: v, width })),
                _ => Err(rt(
                    "L1017",
                    span,
                    format!("{n} does not fit in {width} bits"),
                )),
            }
        }
        Id::ToByte => to_byte(next(), span).map(Some),
        Id::ToCount => match next() {
            // A pattern of 64 bits may not fit a whole number (LN-350).
            Value::Bits { value, .. } => crate::semantics::from_bits(value)
                .map(|v| Some(Value::Int(v)))
                .map_err(|f| rt(f.code(), span, f.message())),
            // A whole number in any unit: the same number, as a count.
            Value::Int(n) => Ok(Some(Value::Int(n))),
            Value::Wide(n) => Ok(Some(Value::Wide(n))),
            Value::Huge(n) => Ok(Some(Value::Huge(n))),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a bit pattern or a number, found a {}", v.kind()),
            )),
        },
        Id::AbsoluteValue => {
            let a = match next() {
                // LN-1403: in 128 bits.
                Value::Wide(w) => {
                    return crate::semantics::wide::absolute(w)
                        .map(|v| Some(Value::Wide(v)))
                        .map_err(|f| rt(f.code(), span, f.message()))
                }
                // LN-1940: in the widest (the VM passes it so where the
                // instruction is wider than 128 bits).
                Value::Huge(h) => {
                    return crate::semantics::huge::absolute(*h, crate::semantics::MAX_BITS)
                        .map(|v| Some(Value::of_whole(v)))
                        .map_err(|f| rt(f.code(), span, f.message()))
                }
                v => int(v)?,
            };
            crate::semantics::absolute(a)
                .map(|v| Some(Value::Int(v)))
                .map_err(|f| rt(f.code(), span, f.message()))
        }
        // A 128-bit one too (LN-1575), rounded once to the nearest float.
        Id::ToFloat => match next() {
            Value::Wide(w) => Ok(Some(Value::Float(crate::floats::from_wide(w)))),
            // Beyond 128 bits too (LN-1940), rounded once.
            Value::Huge(h) => Ok(Some(Value::Float(h.to_f64()))),
            v => Ok(Some(Value::Float(crate::floats::from_whole(int(v)?)))),
        },
        Id::ToFloat32 => match next() {
            Value::Wide(w) => Ok(Some(Value::Float32(crate::floats::from_wide32(w)))),
            // Refused when compiling beyond 128 bits (L0866); a value
            // held so that fits 128 bits is one.
            Value::Huge(h) => match h.to_i128() {
                Some(w) => Ok(Some(Value::Float32(crate::floats::from_wide32(w)))),
                None => Err(rt("L1009", span, "arithmetic overflow")),
            },
            v => Ok(Some(Value::Float32(crate::floats::from_whole32(int(v)?)))),
        },
        Id::FixedToFloat | Id::FixedToFloat32 => {
            let k = match next() {
                // A 128-bit one (LN-1573).
                Value::Wide(k) => k,
                v => i128::from(int(v)?),
            };
            let den = int(next())?;
            Ok(Some(if id == Id::FixedToFloat {
                Value::Float(crate::floats::fixed_to_float(k, den))
            } else {
                Value::Float32(crate::floats::fixed_to_float32(k, den))
            }))
        }
        Id::FloatToFixed(rounding) => {
            let y = match next() {
                // Every binary32 value is a binary64 value (LN-620).
                Value::Float32(x) => f64::from(x),
                Value::Float(x) => x,
                v => {
                    return Err(rt(
                        "L1010",
                        span,
                        format!("expected a float, found a {}", v.kind()),
                    ))
                }
            };
            let den = int(next())?;
            crate::floats::to_fixed(y, den, rounding)
                .map(|v| Some(Value::Int(v)))
                .map_err(|f| rt(f.code(), span, f.message()))
        }
        Id::SquareRoot => match next() {
            Value::Float(x) => crate::floats::square_root(x)
                .map(|v| Some(Value::Float(v)))
                .map_err(|f| rt(f.code(), span, f.message())),
            Value::Float32(x) => crate::floats::square_root32(x)
                .map(|v| Some(Value::Float32(v)))
                .map_err(|f| rt(f.code(), span, f.message())),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a float, found a {}", v.kind()),
            )),
        },
        Id::Compare => {
            let a = next();
            let b = next();
            let index = crate::operators::compare(&a, &b, span)?;
            Ok(Some(Value::Choice {
                index,
                member: Rc::from(crate::process::COMPARE_OUTCOMES[index as usize]),
            }))
        }
        Id::ToWhole(rounding) => match next() {
            // Every binary32 value is a binary64 value (LN-620).
            Value::Float32(x) => crate::floats::to_whole(f64::from(x), rounding)
                .map(|v| Some(Value::Int(v)))
                .map_err(|f| rt(f.code(), span, f.message())),
            Value::Float(x) => crate::floats::to_whole(x, rounding)
                .map(|v| Some(Value::Int(v)))
                .map_err(|f| rt(f.code(), span, f.message())),
            v => Err(rt(
                "L1010",
                span,
                format!("expected a float, found a {}", v.kind()),
            )),
        },
        Id::Process(_) | Id::Task(_) => unreachable!("run above"),
    }
}

/// `to_byte(x)`: a byte (held as an 8-bit pattern) from a whole number in
/// 0..255 or a character.
fn to_byte(v: Value, span: Span) -> R<Value> {
    match v {
        Value::Int(n) if (0..=255).contains(&n) => Ok(Value::Bits {
            value: n as u64,
            width: 8,
        }),
        Value::Int(n) => Err(rt("L1017", span, format!("{n} does not fit in a byte"))),
        Value::Char(c) => Ok(Value::Bits {
            value: c as u64,
            width: 8,
        }),
        v => Err(rt(
            "L1010",
            span,
            format!("expected a number or a character, found a {}", v.kind()),
        )),
    }
}
