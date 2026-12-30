# Lane

Lane is a programming language for safety-critical systems in automotive
(ISO 26262) and aerospace (DO-178C).

Status: **early design**. The Stage 0 bootstrap can check and run simple
programs. The current design is in
[language/docs/design-notes.md](language/docs/design-notes.md), and git
history holds earlier versions. The normative syntax, in EBNF, is
[language/docs/grammar.md](language/docs/grammar.md). The adversarial design review is in
[language/docs/review-2026-11-18.md](language/docs/review-2026-11-18.md).

## Why Lane

Today's systems languages carry decades of backward compatibility. C and
C++ keep every old way of doing things beside the new ones, so
safety-critical teams add coding standards (MISRA, AUTOSAR, CERT) whose
main job is to forbid most of the language. Lane starts again from what
those standards want, and builds it in:

- **Fast and safe.** Lane compiles to native code with no heap and no
  hidden run-time machinery. Mistakes such as overflow, out-of-range
  indexing, and mixed-up units are caught before the program runs.
- **One way to do each thing.** No legacy forms, no synonyms, and no
  style left to taste: one loop construct, one way to change a value
  (`name := ...`), one grammar for names. A reviewer never has to ask
  which of several equivalent forms the author meant.
- **Written fast by agents, read easily by people.** Lane is explicit,
  even verbose: units and types in every name, no operator precedence,
  every exit named. That costs little when an AI coding agent writes
  much of the code, and it pays back every time a person reads, reviews,
  or certifies it. Lane is designed for reading, not for typing.
- **Built for collaboration.** Code reads the same whoever, or whatever,
  wrote it, so teams, reviewers, and auditors share one style without a
  separate style guide.

## Principles

- Units and types are part of every value. All arithmetic between
  quantities is explicitly declared and dimensionally checked.
- Every number has a declared range and accuracy. Absence of runtime
  errors is proven at compile time. Floating point is allowed but
  discouraged.
- All memory is static: no heap, no program-wide globals, and recursion
  only with a stated depth, so the stack is known.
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
| `language/docs/` | Design notes, the normative grammar, the one-page [reference card](language/docs/reference-card.md), and, later, the language reference |
| `language/stage0/` | Stage 0 bootstrap compiler, written in Rust (temporary; replaced once Lane compiles itself) |
| `language/examples/` | Small example programs |
| `editors/` | Syntax colouring for VS Code, Vim, and Notepad++, and a VS Code extension that also checks on save (see its README) |
| `tools/` | Repository tools: `publish.sh` makes the published repositories |

Programs written in Lane live in repositories of their own:

| Repository | Contents |
|------------|----------|
| [`lane-examples`](https://github.com/fdrury/lane-examples) | Showcase programs: ring buffer and CRC, a state machine, Project Euler, Rosetta Code, fannkuch-redux |
| [`lane-coreutils`](https://github.com/fdrury/lane-coreutils) | GNU coreutils' tools, reimplemented in Lane and compared case by case with GNU's |

In the Lane monorepo, from which these repositories are published, they
sit under `projects/`, and the compiler's tests also run them.

## Stage 0 compiler

```
cd language/stage0
cargo build
cargo test
./target/debug/lane check ../examples/mistakes.lane
./target/debug/lane check ../examples/mistakes.lane --format json
./target/debug/lane explain L0301
./target/debug/lane run ../examples/temperature.lane --main main
./target/debug/lane build ../examples/temperature.lane --main main
```

Implemented so far: lexer, parser, and checker (types and units from
the names, `.recipe` files, ranges, contracts, and proof lines), the
bakery, the Lane IR virtual machine, and a native back end that writes
Windows and Linux x86-64 executables itself (no C compiler or linker).
Run-time checks stand in for what the prover can't yet show, and
`--checks none` builds refuse any that remain.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md): trunk-based development with
`main` always green, and commit messages in
[Conventional Commits](https://www.conventionalcommits.org/) style, for
example `feat(parser): add context syntax`.

## License

Copyright 2026 Fred Drury

Licensed under the [Apache License, Version 2.0](LICENSE).
