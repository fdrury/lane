# Lane

Lane is a programming language for safety-critical systems in automotive
(ISO 26262) and aerospace (DO-178C).

Status: **early design**. No compiler exists yet. Decisions and open
questions are recorded in [docs/design-notes.md](docs/design-notes.md).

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

## Contributing

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/),
for example `feat(parser): add context syntax` or
`docs: record no-generics decision`.
