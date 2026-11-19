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
        name: "to_count",
        is_procedure: false,
        arity: 1,
        summary: "to_count(x): the number a bit pattern represents, or a whole number                   with its unit deliberately stripped (listed by `lane units`)",
    },
    Builtin {
        name: "absolute_value",
        is_procedure: false,
        arity: 1,
        summary: "absolute_value(a)",
    },
];

pub fn find(norm: &str) -> Option<&'static Builtin> {
    ALL.iter().find(|b| b.name == norm)
}

/// Language-provided methods (R85 call style): the collection methods
/// (R92) and the text helpers. `x.add(item)` is a statement; the others
/// give a value. Their names are reserved, so no procedure may use them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// `q.add(item);`: at the end of a queue, in order in a set.
    Add,
    /// Remove and return the first item (oldest; smallest key), or null.
    TakeFirst,
    /// Remove and return the last item (newest; largest key), or null.
    TakeLast,
    PeekFirst,
    PeekLast,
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
    ("take_first", Method::TakeFirst, 0),
    ("take_last", Method::TakeLast, 0),
    ("peek_first", Method::PeekFirst, 0),
    ("peek_last", Method::PeekLast, 0),
    ("index_of", Method::IndexOf, 1),
    ("contains", Method::Contains, 1),
    ("starts_with", Method::StartsWith, 1),
    ("find", Method::Find, 1),
    ("find_last", Method::FindLast, 1),
    ("parse_integer", Method::ParseInteger, 0),
];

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

    /// Methods that change the collection they are called on.
    pub fn changes(self) -> bool {
        matches!(self, Method::Add | Method::TakeFirst | Method::TakeLast)
    }

    pub fn is_take(self) -> bool {
        matches!(self, Method::TakeFirst | Method::TakeLast)
    }

    /// The text helpers (the others belong to collections).
    pub fn is_text(self) -> bool {
        matches!(
            self,
            Method::StartsWith | Method::Find | Method::FindLast | Method::ParseInteger
        )
    }
}
