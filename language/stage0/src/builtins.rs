//! Built-in procedures and functions provided by the stage 0 language.
//! These are language-provided (verified once), standing in for the
//! eventual standard library (R16: no user generics, so the language
//! supplies operations that work on any type).

#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    pub name: &'static str,
    pub is_procedure: bool,
    pub arity: usize,
    pub summary: &'static str,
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
];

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
        name: "print",
        is_procedure: true,
        arity: 1,
        summary: "print(value): print a number, character, or text, then a newline",
    },
    Builtin {
        name: "read_file",
        is_procedure: false,
        arity: 1,
        summary: "read_file(path): the text of an ASCII file (path relative to the \
                  program). Assigning it to a longer character array pads with spaces",
    },
    Builtin {
        name: "file_length",
        is_procedure: false,
        arity: 1,
        summary: "file_length(path): the number of characters in a file",
    },
    Builtin {
        name: "character_code",
        is_procedure: false,
        arity: 1,
        summary: "character_code(character): ASCII code of a character",
    },
    Builtin {
        name: "character_from_code",
        is_procedure: false,
        arity: 1,
        summary: "character_from_code(code): the character with an ASCII code in 0..127 \
                  (the inverse of character_code)",
    },
    Builtin {
        name: "minimum",
        is_procedure: false,
        arity: 2,
        summary: "minimum(a, b)",
    },
    Builtin {
        name: "maximum",
        is_procedure: false,
        arity: 2,
        summary: "maximum(a, b)",
    },
    Builtin {
        name: "to_bits8",
        is_procedure: false,
        arity: 1,
        summary: "to_bits8(count): a bit pattern from a number in 0..255",
    },
    Builtin {
        name: "to_bits16",
        is_procedure: false,
        arity: 1,
        summary: "to_bits16(count): a bit pattern from a number in 0..65535",
    },
    Builtin {
        name: "to_bits32",
        is_procedure: false,
        arity: 1,
        summary: "to_bits32(count): a bit pattern from a number in 0..2^32-1",
    },
    Builtin {
        name: "to_bits64",
        is_procedure: false,
        arity: 1,
        summary: "to_bits64(count): a bit pattern from a number in 0..2^64-1",
    },
    Builtin {
        name: "to_byte",
        is_procedure: false,
        arity: 1,
        summary: "to_byte(x): a byte (raw data, 0..255) from a whole number in 0..255 or an \
                  ASCII character",
    },
    Builtin {
        name: "to_count",
        is_procedure: false,
        arity: 1,
        summary: "to_count(x): the number a bit pattern or a byte represents, or a whole \
                  number with its unit deliberately stripped (listed by `lane units`)",
    },
    Builtin {
        name: "absolute_value",
        is_procedure: false,
        arity: 1,
        summary: "absolute_value(a)",
    },
    // The process interface (provisional, design notes 13.10).
    Builtin {
        name: "argument_count",
        is_procedure: false,
        arity: 0,
        summary: "argument_count(): how many arguments the program was given (after its name)",
    },
    Builtin {
        name: "argument",
        is_procedure: false,
        arity: 1,
        summary: "argument(position): an argument's bytes (`byte`), exactly as long as the \
                  argument, read where it is written, as a view is (positions count from 0, \
                  the first argument after the program's name)",
    },
    Builtin {
        name: "write_output",
        is_procedure: true,
        arity: 1,
        summary: "write_output(value): write bytes (`byte` or `bits8`), text (every \
                  character, padding too), a character, or a number to standard output, with \
                  no newline",
    },
    Builtin {
        name: "write_error",
        is_procedure: true,
        arity: 1,
        summary: "write_error(value): write_output, to standard error",
    },
    Builtin {
        name: "standard_input",
        is_procedure: false,
        arity: 0,
        summary: "standard_input(): the file number of standard input, for read_chunk",
    },
    Builtin {
        name: "open_file",
        is_procedure: true,
        arity: 1,
        summary: "open_file(path): a procedure giving an Open_Result, the file's number or \
                  why it can't be opened (path relative to the current folder)",
    },
    Builtin {
        name: "read_chunk",
        is_procedure: true,
        arity: 1,
        summary: "read_chunk(file): a procedure giving a Read_Result: DATA with the next \
                  bytes of a file (`data__byte`, up to 65_536) and how many (`size__count_i`), \
                  ENDED, or FAILED with why it can't be read",
    },
    Builtin {
        name: "close_file",
        is_procedure: true,
        arity: 1,
        summary: "close_file(file): close a file that open_file opened",
    },
    Builtin {
        name: "create_file",
        is_procedure: true,
        arity: 1,
        summary: "create_file(path): a procedure giving an Open_Result, a file emptied (or \
                  created) for write_file, or why it can't be",
    },
    Builtin {
        name: "append_file",
        is_procedure: true,
        arity: 1,
        summary: "append_file(path): a procedure giving an Open_Result, a file (created if \
                  missing) that write_file adds to at its end, or why it can't be",
    },
    Builtin {
        name: "write_file",
        is_procedure: true,
        arity: 2,
        summary: "write_file(file, bytes): a procedure giving a Write_Result, WRITTEN once \
                  all the bytes (or text, or a character) are written, or why they can't be",
    },
    Builtin {
        name: "current_folder",
        is_procedure: true,
        arity: 0,
        summary: "current_folder(): a procedure giving a Folder_Result: FOUND with the \
                  current folder's path (`folder__byte`, UTF-8 on Windows) and its length \
                  (`folder_size__count_i`), or FAILED with why it can't be found",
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
            Method::StartsWith | Method::Find | Method::FindLast | Method::ParseInteger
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
