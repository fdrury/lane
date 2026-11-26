//! The fixed limits every engine and the checker share (LN-351, LN-352,
//! LN-353), so a program the checker accepts never meets a different
//! limit on the VM or natively.

/// How deeply a program may nest (L0120): parentheses, brackets, calls,
/// each step of a postfix chain (`a.f.g`), list literals, and blocks each
/// add a level; a chain of one operator adds one, however long (LN-474,
/// and `MAX_CHAIN`). It bounds the recursion of every
/// pass over the syntax tree, here and in the self-hosted compiler, which
/// has no recursion (R5) and so needs a static bound for its explicit work
/// stacks.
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
/// A project could raise it later from its bakery (the build file's
/// syntax is being redesigned): `Parser::with_max_nesting` is the hook.
pub const MAX_NESTING: usize = 256;

/// How many operators deep an expression may be when each operator of a
/// chain counts (L0121). A chain of one associative operator, `a + b + c
/// + …`, is flat: it is one level of the nesting above (LN-474), so a
/// generated sum of a thousand terms is accepted. Stage 0 still holds a
/// chain as a tree leaning left, and its passes recurse into it, so its
/// operators, with those of the chains inside its operands, are bounded
/// here instead: 10,000, forty times the nesting, far below what the
/// compiler's stack (main.rs) holds, and small enough that every pass
/// stays fast (each is linear in a chain's length).
///
/// How others do it: C and C++ set no limit on an expression's length
/// (C11 5.2.4.1 bounds only nesting), and compilers that recurse into a
/// left-leaning tree (`javac`, CPython's compiler) can run out of stack,
/// or stop with a `RecursionError`, on a long enough generated sum; Go's
/// parser reads a chain in a loop. Lane reads a chain in a loop, as Go
/// does, and gives the backstop a number and a message of its own.
pub const MAX_CHAIN: usize = 10_000;

/// The most dimensions an array may have (L0870), a named text type's
/// characters included. The VM indexes through a fixed buffer of this
/// size. C11 requires at least 12 declarators modifying a type (C89: 12),
/// C++ recommends 256, Fortran 2008 allows 15 ranks (Fortran 90: 7), Ada
/// and Java set none. Lane takes 8: more than any program here uses (3),
/// and few enough for a fixed buffer.
pub const MAX_DIMENSIONS: usize = 8;

/// The most elements an array may have in all, the product of its sizes
/// (L0871), and the largest capacity of a queue, set, or map. 2^27 is
/// 1 GiB of 8-byte elements, inside the native back end's largest object
/// (1.5 GiB). C requires objects of at least 65,535 bytes and allows up to
/// `PTRDIFF_MAX`; Rust allows `isize::MAX` bytes; Java arrays hold at most
/// 2^31 - 1 elements; GNAT raises `Storage_Error` when one can't be
/// allocated. Lane checks it when compiling, so every engine agrees.
pub const MAX_ELEMENTS: u64 = 1 << 27;
