# Lane

Lane is a programming language for safety-critical systems in automotive
(ISO 26262) and aerospace (DO-178C).

Status: **early design**. The Stage 0 bootstrap can check and run simple
programs. Decisions and open
questions are recorded in [language/docs/design-notes.md](language/docs/design-notes.md).

## Principles

- Units and types are part of every variable. All arithmetic between
  quantities is explicitly declared and dimensionally checked.
- Every numeric value has a declared range and accuracy. No floating point.
- Formal verification is built in. Absence of runtime errors is proven at
  compile time.
- All memory is static. No heap and no recursion.
- Nothing happens behind the scenes: no implicit conversions, no
  precedence rules, no hidden optimizations.
- Stand-alone native compiler, designed to compile itself.

## Repository layout

| Path | Contents |
|------|----------|
| `language/docs/` | Design notes and, later, the language reference |
| `language/stage0/` | Stage 0 bootstrap compiler, written in Rust (temporary; replaced once Lane compiles itself) |
| `language/examples/` | Small example programs |
| `projects/` | Programs written in Lane (Advent of Code, and later coreutils) |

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
interpreter. Run-time checks stand in for the future prover. Types, units,
the bakery, and proofs are not implemented yet.

## Contributing

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/),
for example `feat(parser): add context syntax` or
`docs: record no-generics decision`.

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
