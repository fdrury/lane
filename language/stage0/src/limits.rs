//! The fixed limits every engine and the checker share (LN-351, LN-352,
//! LN-353), so a program the checker accepts never meets a different
//! limit on the VM or natively.

/// How deeply a program may nest (L0120): parentheses, brackets, calls,
/// each step of a postfix chain (`a.f.g`), list literals, and blocks each
/// add a level; a chain of one operator adds one, however long (LN-474,
/// and `MAX_CHAIN`). It bounds the recursion of every
/// pass over the syntax tree, here and in the self-hosted compiler, which
/// recurses only to a stated depth (R5) and so needs a static bound for
/// its recursion or its explicit work stacks.
///
/// How others do it: C11 (5.2.4.1) requires at least 63 levels of
/// parenthesized expressions and 127 of blocks (C89: 32, and 15 of
/// compound statements); C++'s Annex B recommends 256 of each; Clang stops
/// at a bracket depth of 256 (`-fbracket-depth=N` raises it); GCC has no
/// fixed limit; CPython's tokenizer allows 200 levels of parentheses and
/// Go's parser 100,000; MISRA C:2012 Rule 1.1 only forbids exceeding the
/// implementation's limits. Lane takes Clang's and Annex B's 256: far
/// above what a person writes, and a number every tool can rely on.
///
/// A project changes it in its bakery's `limits` block (`nesting: 64,`,
/// LN-525), up to `NESTING_CEILING`; more than 256 is for generated code.
pub const MAX_NESTING: usize = 256;

/// The most the bakery may raise the nesting limit to: what the
/// compiler's own stack (`COMPILER_STACK` in main.rs) holds with room to
/// spare, tested in `tests/bakery.rs` (`limits_up_to_the_ceilings_hold`). Clang's `-fbracket-depth` has no ceiling, so a large
/// enough value overflows its stack; Lane's bakery refuses one (L0884).
pub const NESTING_CEILING: usize = 4096;

/// How many operators deep an expression may be when each operator of a
/// chain counts (L0121). A chain of one associative operator, `a + b + c
/// + …`, is flat: it is one level of the nesting above (LN-474), so a
/// generated sum of a thousand terms is accepted. Stage 0 holds a chain as
/// a tree leaning left, which its passes read in a loop (LN-758), so the
/// compiler's stack (main.rs) is no reason for a bound; the passes' time
/// is. Its operators, with those of the chains inside its operands, are
/// bounded here instead: 10,000, forty times the nesting, and small enough
/// that every pass stays fast (each is linear in a chain's length).
///
/// How others do it: C and C++ set no limit on an expression's length
/// (C11 5.2.4.1 bounds only nesting), and compilers that recurse into a
/// left-leaning tree (`javac`, CPython's compiler) can run out of stack,
/// or stop with a `RecursionError`, on a long enough generated sum; Go's
/// parser reads a chain in a loop. Lane reads a chain in a loop, as Go
/// does, and gives the backstop a number and a message of its own. A
/// project changes it in its bakery's `limits` block (`operators:
/// 20_000,`, LN-582), up to `OPERATORS_CEILING`.
pub const MAX_CHAIN: usize = 10_000;

/// The most the bakery may raise the operator limit to, tested as
/// `NESTING_CEILING` is. Each operator of a chain costs stage 0's deepest
/// passes about 2.5 KiB of stack in a release build and 13.6 KiB in a
/// debug build, so this is what sizes `COMPILER_STACK` (LN-754).
pub const OPERATORS_CEILING: usize = 100_000;

/// The most dimensions an array may have (L0870), a named text type's
/// characters included. The VM indexes through a fixed buffer of this
/// size. C11 requires at least 12 declarators modifying a type (C89: 12),
/// C++ recommends 256, Fortran 2008 allows 15 ranks (Fortran 90: 7), Ada
/// and Java set none. Lane takes 8: more than any program here uses (3),
/// and few enough for a fixed buffer. A project may lower it in its
/// bakery's `limits` block (`dimensions: 3,`, LN-525), never raise it.
pub const MAX_DIMENSIONS: usize = 8;

/// The bytes stage 0 counts for each element of an array: the largest
/// scalar, so an array that fits by this count fits on every engine.
pub const ELEMENT_BYTES: u64 = 8;

/// A target's memory when its bakery block doesn't give it, and when there
/// is no bakery: 1 GiB, so 2^27 elements.
pub const DEFAULT_MEMORY_MEBIBYTES: u64 = 1024;

/// The most memory an x86-64 target may give: the native back end's
/// largest object (`MAX_OBJECT` in `native/codegen.rs`, 1.5 GiB).
pub const MAX_MEMORY_MEBIBYTES: u64 = 1536;

/// A target's stack when its bakery block doesn't give it: 1 GiB, more
/// than the native back end ever computes for a frame it accepts.
pub const DEFAULT_STACK_KIBIBYTES: u64 = 1024 * 1024;

/// The limits one build checks against: the defaults above, or the
/// bakery's `limits` block and the chosen target's memory (LN-525,
/// LN-582). Every package of a build is checked against its root's, as
/// Cargo applies only the root's profile settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// L0120.
    pub nesting: usize,
    /// L0121.
    pub operators: usize,
    /// L0870.
    pub dimensions: usize,
    /// The target's memory, which gives L0871's element limit.
    pub memory_mebibytes: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            nesting: MAX_NESTING,
            operators: MAX_CHAIN,
            dimensions: MAX_DIMENSIONS,
            memory_mebibytes: DEFAULT_MEMORY_MEBIBYTES,
        }
    }
}

impl Limits {
    /// The most elements an array may have in all, the product of its
    /// sizes (L0871), and the largest capacity of a queue, set, or map:
    /// as many 8-byte elements as the target's memory holds, 2^27 (1 GiB)
    /// by default, inside the native back end's largest object (1.5 GiB).
    /// C requires objects of at least 65,535 bytes and allows up to
    /// `PTRDIFF_MAX`; Rust allows `isize::MAX` bytes; Java arrays hold at
    /// most 2^31 - 1 elements; GNAT raises `Storage_Error` when one can't
    /// be allocated. Lane checks it when compiling, so every engine agrees.
    pub fn elements(&self) -> u64 {
        self.memory_mebibytes * 1024 * 1024 / ELEMENT_BYTES
    }
}
