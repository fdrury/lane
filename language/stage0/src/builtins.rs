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
        name: "floor_divide",
        is_procedure: false,
        arity: 2,
        summary: "floor_divide(a, b): a / b rounded toward negative infinity",
    },
    Builtin {
        name: "modulo",
        is_procedure: false,
        arity: 2,
        summary: "modulo(a, b): remainder with the sign of b",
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
        name: "absolute_value",
        is_procedure: false,
        arity: 1,
        summary: "absolute_value(a)",
    },
];

pub fn find(norm: &str) -> Option<&'static Builtin> {
    ALL.iter().find(|b| b.name == norm)
}
