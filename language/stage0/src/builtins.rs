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
        summary: "to_count(bits): the number a bit pattern represents",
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
