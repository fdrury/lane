//! Built-in procedures and functions provided by the stage 0 language.
//! These are language-provided (verified once), standing in for the
//! eventual standard library (R16: no user generics, so the language
//! supplies operations that work on any type).

use crate::ast::Mode;

#[derive(Debug, Clone, Copy)]
pub struct Builtin {
    pub name: &'static str,
    pub is_procedure: bool,
    pub modes: &'static [Mode],
    pub summary: &'static str,
}

const IN: Mode = Mode::In;
const OUT: Mode = Mode::Out;

pub const ALL: &[Builtin] = &[
    Builtin {
        name: "print",
        is_procedure: true,
        modes: &[IN],
        summary: "print(in value): print a number, character, or text, then a newline",
    },
    Builtin {
        name: "read_file",
        is_procedure: true,
        modes: &[IN, OUT, OUT],
        summary: "read_file(in path, out text, out length__count): read an ASCII file \
                  (path relative to the program) into a character array",
    },
    Builtin {
        name: "character_code",
        is_procedure: false,
        modes: &[IN],
        summary: "character_code(in character): ASCII code of a character",
    },
    Builtin {
        name: "floor_divide",
        is_procedure: false,
        modes: &[IN, IN],
        summary: "floor_divide(in a, in b): a / b rounded toward negative infinity",
    },
    Builtin {
        name: "modulo",
        is_procedure: false,
        modes: &[IN, IN],
        summary: "modulo(in a, in b): remainder with the sign of b",
    },
    Builtin {
        name: "minimum",
        is_procedure: false,
        modes: &[IN, IN],
        summary: "minimum(in a, in b)",
    },
    Builtin {
        name: "maximum",
        is_procedure: false,
        modes: &[IN, IN],
        summary: "maximum(in a, in b)",
    },
    Builtin {
        name: "absolute_value",
        is_procedure: false,
        modes: &[IN],
        summary: "absolute_value(in a)",
    },
];

pub fn find(norm: &str) -> Option<&'static Builtin> {
    ALL.iter().find(|b| b.name == norm)
}
