# Mutation testing

Use `cargo mutants` to see whether a test has teeth: it changes the code under test one small way at a time (a `!` deleted, `==` turned into `!=`, a function returning `vec![]`) and reports each change no test caught as `MISSED`. ADR-0056 also runs it on `mm-dice` and `mm-engine` before each encoding milestone. Install it once with `cargo install cargo-mutants --locked`.

## One file, tested from another crate

The usual case: code in `mm-testkit` (a strategy, the relation catalogue) whose tests live in another crate's `tests/`.

```sh
cargo mutants --file crates/mm-testkit/src/relations.rs \
  --test-package mm-engine --baseline skip --timeout 300 -j 4 \
  -o /tmp/mutants -- --test relations
```

- `--test-package` names the crate whose tests run against each mutant. cargo-mutants 27's baseline run ignores it and tests the mutated crate instead, which fails when that crate has no such test target; `--baseline skip` avoids that, so run the test once yourself first, and give `--timeout`, since the baseline normally sets it.
- Everything after `--` goes to `cargo test`: `--test relations` runs one test target.
- `-o` puts `mutants.out/` in a directory outside the repo (any scratch directory will do); without it, cargo-mutants writes it at the repo root.

Code tested in its own crate needs only `--file <path>` and `-- --test <target>`.

## Reading the result

The last line counts the mutants `caught`, `missed` and `unviable` (they do not compile). Each `MISSED` line names the file, line and change; the diffs are under `<output>/mutants.out/diff/`. A miss in scoring code is a missing test (ADR-0056). In a catalogue declaration (`mm_testkit::relations`), a miss usually means the table of declarations in `crates/mm-engine/tests/relations.rs` has no row that tells the mutant apart: add one, with its expected relations written out from the module doc. If the kind is excluded from a relation, add a worked kit beside the others in that file that shows the relation failing.
