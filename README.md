# Lane

Lane is a programming language for safety-critical systems in automotive
(ISO 26262) and aerospace (DO-178C).

Status: **early design**. The Stage 0 bootstrap can check and run simple
programs. The current design is in
[language/docs/design-notes.md](language/docs/design-notes.md), and git
history holds earlier versions. The adversarial design review is in
[language/docs/review-2026-11-18.md](language/docs/review-2026-11-18.md).

## Principles

- Units and types are part of every value. All arithmetic between
  quantities is explicitly declared and dimensionally checked.
- Every number has a declared range and accuracy. Absence of runtime
  errors is proven at compile time. No floating point (under review).
- All memory is static: no heap, no recursion, no program-wide globals.
- Nothing hidden: no operator precedence, no hidden optimizations, and
  no representation changes behind the programmer's back. Unit
  conversions declared once in `.recipe` files are the one deliberate
  implicit step, and each one is reported.
- Every loop and conditional is a named context with explicit exits.
- Stand-alone native compiler, designed to compile itself, and callable
  from C.

## Repository layout

| Path | Contents |
|------|----------|
| `language/docs/` | Design notes and, later, the language reference |
| `language/stage0/` | Stage 0 bootstrap compiler, written in Rust (temporary; replaced once Lane compiles itself) |
| `language/examples/` | Small example programs |
| `projects/advent-of-code/` | Advent of Code solutions in Lane (2015 practice; see its README) |
| `projects/` | Other Lane programs (coreutils later) |

## Stage 0 compiler

```
cd language/stage0
cargo build
cargo test
./target/debug/lane check ../examples/mistakes.lane
./target/debug/lane check ../examples/mistakes.lane --format json
./target/debug/lane explain L0301
./target/debug/lane run ../../projects/advent-of-code/2015/day01.lane --start solve
```

Implemented so far: lexer, parser, checker, and a tree-walking
interpreter. Run-time checks stand in for the future prover. Types,
units, `.recipe` files, the bakery, and proofs are not implemented yet.

## Contributing

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/),
for example `feat(parser): add context syntax` or
`docs: record no-generics decision`.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
