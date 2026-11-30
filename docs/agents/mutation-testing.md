# Mutation testing

Use `cargo mutants` to see whether a test has teeth: it changes the code under test one small way at a time (a `!` deleted, `==` turned into `!=`, a function returning `vec![]`) and reports each change no test caught as `MISSED`. ADR-0056 also runs it on `mm-dice` and `mm-engine` before each encoding milestone. Install it once with `cargo install cargo-mutants --locked`. It mutates a copy of the tree, so the repo is left as it was; a mutation made by hand in the working tree leaves behind the `.proptest-regressions` seeds its failing proptests save, as #93's did. The `commit-msg` hook's `cargo xtask proptest-seeds` refuses a commit that changes a seed file its message doesn't name: restore a tracked seed file, delete a new one, or name the file to keep a real failure's seed.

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

## Several test filters

A second `--` passes what follows to the test binary, and libtest runs every test whose name contains any of the words after it:

```sh
cargo mutants --file crates/mm-testkit/src/relations.rs \
  --test-package mm-engine --baseline skip --timeout 300 -j 4 \
  -o /tmp/mutants -- --test relations -- declare never_lower
```

This runs the `declare` table tests and the `never_lower` proptests, and nothing else in `relations`. Before trusting a filtered run, run the same `cargo test -p <crate> --test <target> -- <filters>` yourself and check that it runs every test you meant: a filter that matches nothing fails nothing, it just runs fewer tests, and every mutant only the dropped tests would catch is reported `MISSED`. #56's first filtered run tested the wrong tests, and its rerun dropped the `declare` tests.

## The scheduled run

`.github/workflows/deep.yml` runs `cargo mutants` weekly, and on demand from the Actions tab (**Deep**, **Run workflow**), on each target in its matrix. The same workflow runs the proptests at `PROPTEST_CASES=2000`.

Each target's job uploads an artifact named `mutants-<target>`: open the run, then **Artifacts** at the foot of its summary page, or `gh run download <run-id> -n mutants-<target>`. `mm-engine` runs in four shards (`--shard k/4`), as targets `mm-engine-0` to `mm-engine-3`, each with its own artifact; a local run of the whole crate is `cargo mutants --package mm-engine -j 4 -o <dir>`, timed in `deep.yml`'s comment on the shards. Its `summary.md` holds the caught, missed, timeout and unviable counts, which the run's summary page shows too; `mutants.out/missed.txt` has the `MISSED` lines, and `mutants.out/diff/` each change. A missed mutant fails its job, so a red scheduled run is the sign to read them.

## Reading the result

The last line counts the mutants `caught`, `missed` and `unviable` (they do not compile). Each `MISSED` line names the file, line and change; the diffs are under `<output>/mutants.out/diff/`. A miss in scoring code is a missing test (ADR-0056). In a catalogue declaration (`mm_testkit::relations`), a miss usually means the table of declarations in `crates/mm-engine/tests/relations.rs` has no row that tells the mutant apart: add one, with its expected relations written out from the module doc. If the kind is excluded from a relation, add a worked kit beside the others in that file that shows the relation failing.

A run on one package (`--package mm-engine`) runs that package's tests only, so a check that lives in another crate's tests does not count. #97 found a third of its misses that way: `KitLabels`, `rulings_read` and the hand-counted Time-to-kill were checked in `mm-cli`'s tests. Before writing a test for a miss, `git grep` the other crates for one; if it exists, put the same check in the package under test, which is the target the scheduled run uses.

A mutant no test can catch, because it changes nothing observable (an equivalent mutant), goes in `.cargo/mutants.toml`'s `exclude_re`, matched by its change and function rather than its line number, with the argument for its equivalence in a comment beside it.

A `TIMEOUT` fails the run as a miss does. A mutant that makes a loop run forever (a worklist that is never empty) goes in `exclude_re` too, with that reason. One that tests do catch, but only after a slow test finishes, needs a fast test in a test target that runs first: `cargo test` stops at the first failing target, in name order, while a failing target still waits for all its own tests. #97's `Horizons::days` mutant timed out waiting on `oracles` until `compile.rs` checked the roots directly.
