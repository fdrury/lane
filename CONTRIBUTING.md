# Contributing to Lane

Lane is a language for safety-critical software, so its own repository is
run the way a certified project would want its tools run: every change
reviewed, every commit on `main` green, and every released compiler
reproducible from a tag.

## Branches

Lane is developed **trunk-based**.

- **`main` is always green.** Every commit on `main` builds, passes
  `cargo fmt --check` and `cargo test` in `language/stage0`, and passes
  CI on Linux, Windows, and macOS. Nothing is merged that breaks it, and a
  break that slips through is fixed or reverted first, before other work.
- **Feature branches are short-lived.** Branch from `main`, keep the
  branch to one change, and merge it back within days, not weeks. Rebase
  your own branch onto `main` before merging if you like, but never
  rewrite `main`'s history: no force-push, no amend, no squash of commits
  already on `main`. A fix to a merged commit is a new commit.
- **Releases are tags.** A release is an annotated tag on `main`, named
  for its version (`v0.1.0`). A tag is never moved or deleted.
- **A maintenance branch for each qualified compiler version.** When a
  compiler version is qualified for use on a certified project (a tool
  qualification under DO-330, or a tool confidence level under
  ISO 26262-8), that version gets its own branch from its release tag,
  `maint/v0.1`, and lives as long as any certified project uses it.
  Only fixes go there: a fix lands on `main` first and is cherry-picked
  back, with the cherry-pick's commit naming the original (`git
  cherry-pick -x`). Each fix there is a new release tag (`v0.1.1`), so a
  project can name exactly the compiler it qualified. Versions that are
  not qualified get no maintenance branch; their users move to a newer
  release.

## Commit messages

Commits follow [Conventional Commits](https://www.conventionalcommits.org/):
`type(scope): summary`, in the imperative, with an optional body saying
why.

```
feat(parser): add context syntax
fix(native): keep the stack aligned across calls
docs: record the no-generics decision
test(stage0): skip the project tests when a project is absent
chore: regenerate the published mirrors
```

Types: `feat`, `fix`, `docs`, `test`, `refactor`, `perf`, `build`, `ci`,
`chore`. A breaking change says so with `!` (`feat(checker)!: ...`) and a
`BREAKING CHANGE:` line in the body.

## Before you open a pull request

- `cargo fmt --check` and `cargo test` pass in `language/stage0`.
- Verification goes in tiers:
  - **Every change:** `cargo test --release` (unit tests, showcases,
    the reference card, 200 random programs on the VM and natively) and
    the coreutils comparison (`projects/coreutils/tests/compare.sh`,
    in Linux or WSL).
  - **Compiler-core changes** (back end, IR, prover, semantics): also
    `LANE_FUZZ_SEEDS=2000 cargo test --release fuzz`, and the fast
    Advent of Code days on the VM and natively (monorepo only).
  - **Occasionally** (weekly, or before a release): everything,
    including plain `cargo test` (debug), `LANE_AUDIT_CHECKS=1`, and the
    slow native-only Advent of Code days.
- A new diagnostic has an explanation (`lane explain <code>`).
- If a language rule changed, the design notes
  (`language/docs/design-notes.md`) say so, rewritten in place: they
  describe the language as it is now, and git history keeps the old text.
- A bug, gap, or open question you found has an entry, with an ID, in
  the findings register (`language/docs/findings.md`).

## What never goes in

- **Licensed standards.** DO-178C, ISO 26262, and the like are licensed
  texts. Cite them by section or table number and say what Lane does in
  your own words; never quote them.
- **Advent of Code puzzle text, inputs, examples, and answers.** Link to
  the puzzle instead. A compiler test that needs one reads it from
  `projects/advent-of-code/testdata` (private; the test skips when it is
  absent), and `tools/publish-scrub.txt` strips any older copy from the
  `lane` mirror's history.
- **Secrets and local paths**: tokens, keys, and paths such as
  `C:\Users\<name>\...`.

## Repositories

Lane is developed in one monorepo, the source of truth. Four public or
private GitHub repositories are mirrors made from it with their history
by `tools/publish.sh`: `lane` (the compiler, docs, editors, and tools),
`lane-coreutils`, `lane-examples`, and `lane-advent-of-code` (private).
Pull requests against a mirror are welcome; they are applied to the
monorepo and come back to the mirror at the next publish.

## License

By contributing, you agree that your contributions are licensed under the
[Apache License, Version 2.0](LICENSE), the license of the project.
