<div align="center">

# MinMax5e

**A build solver for 5th-edition characters. It searches the space of legal builds and ranks them by exact, probability-grounded damage, not white-room guesses.**

![status: walking skeleton](https://img.shields.io/badge/status-walking%20skeleton-orange)
![language: Rust](https://img.shields.io/badge/language-Rust-b7410e?logo=rust)
![UI: egui](https://img.shields.io/badge/UI-egui-4b8bbe)
![runs in: browser + native](https://img.shields.io/badge/runs%20in-browser%20%2B%20native-0a7bbb)
![rules: 2024 first](https://img.shields.io/badge/rules-2024%20first-6f42c1)
[![license: MIT](https://img.shields.io/badge/license-MIT-green)](LICENSE)

</div>

---

Character builders record the choices you make. Optimization guides rate options under fixed assumptions. **MinMax5e solves instead.** You set the constraints (level, classes, multiclassing, target AC, how many rounds a fight lasts) and it searches every legal combination of species, background, feats, class levels, and weapons. It returns the strongest builds, with the exact turn-by-turn play that produces their numbers.

## What it will do

- **Solve, not template.** A real search over legal builds, with level orderings, feat picks, and Weapon Mastery loadouts, to surface combinations a hand-written guide would miss.
- **Exact probability.** Damage is computed as exact distributions, not averages or Monte Carlo noise: hit and crit chances, advantage, Graze floors, once-per-turn riders, and resource spending across rounds.
- **Reliability you can read.** Time-to-kill and kill chance sit alongside mean DPR, so a steady 45 DPR build and a swingy 45 DPR build look as different as they play.
- **2024 rules first.** Weapon Mastery chains (Vex into Nick), Divine Smite as a Bonus Action spell, the one-slot-per-turn rule, and per-attack weapon swaps are all enforced by a turn state machine. The 2014 rules run in a separate, isolated ruleset.
- **Assumptions out in the open.** Disputed rules are named, versioned rulings you can toggle, and every result shows which ones it used.

### The dashboard (planned)

- **Top 3 builds**, chosen to be meaningfully different rather than near-copies of the winner.
- **AC sensitivity curve** from AC 10 to 25, marking where one build overtakes another.
- **Reliability band**: p10–p90 damage, the floor, and the chance to kill within *N* rounds.
- **Damage source breakdown**: weapon, mastery, feat, and class or spell riders.
- **Combat script**: setup, round 1 opener, and the sustained loop, with every Action, Bonus Action, and weapon draw spelled out.

## Status

**Building the walking skeleton:** build-order steps 1–3 of [`docs/architecture.md`](docs/architecture.md) §11, specified in [#12](https://github.com/SamSilmarilData/MinMax5e/issues/12). There is no solver or UI yet. What works today:

- the Cargo workspace, its CI and its repo guards ([#13](https://github.com/SamSilmarilData/MinMax5e/issues/13));
- `mm-dice`, exact damage distributions checked against a `BigRational` oracle ([#14](https://github.com/SamSilmarilData/MinMax5e/issues/14));
- `mm-cli evaluate`, which gives exact Nova DPR and its SD at every AC from 10 to 25 ([#15](https://github.com/SamSilmarilData/MinMax5e/issues/15)), now for the full level-5 synthetic warrior, reproducing research 03 §7.2's worked example and its variants ([#18](https://github.com/SamSilmarilData/MinMax5e/issues/18)), and its Reliability Band, with Time-to-kill and Kill probability ([#19](https://github.com/SamSilmarilData/MinMax5e/issues/19)), against the Encounter Baseline for the Build's level unless `--ac`, `--hp` or an `--assumptions` file say otherwise ([#20](https://github.com/SamSilmarilData/MinMax5e/issues/20)), listing the Rulings each result read, with a `--rulings` file to choose their options ([#21](https://github.com/SamSilmarilData/MinMax5e/issues/21)), and for the synthetic crusader, which spends spell slots on an optional smite under the one-slot rule, decided per hit or crit by the optimal Policy, beside a Vex-like mastery property ([#22](https://github.com/SamSilmarilData/MinMax5e/issues/22));
- the cross-target result hash, which shows that evaluation gives the same bits natively and in WebAssembly ([#16](https://github.com/SamSilmarilData/MinMax5e/issues/16));
- `mm-cli validate-packs`, with diagnostics and a coverage report ([#17](https://github.com/SamSilmarilData/MinMax5e/issues/17)).

Try it on the synthetic fixtures:

```sh
cargo run -p mm-cli -- evaluate crates/mm-testkit/fixtures/builds/warrior-5.ron \
  --pack-dir crates/mm-testkit/fixtures/pack
# or pick the target yourself: --ac 16 --hp 40, or --assumptions <file.ron>
# and flip a Ruling: --rulings crates/mm-testkit/fixtures/ruling-sets/hew-with-pb.ron
# or a Build that spends slots: crates/mm-testkit/fixtures/builds/crusader-5.ron
```

Every evaluation prints Nova DPR and Sustained DPR over the default Adventuring Day Model (`--mode nova|sustained|both`, default `both`). Next come the rest of the skeleton's tickets (#24–#27): Turn Plans and the independent oracles. Then the Tape (step 4) and the solver (step 5).

The design is written up:

| | |
|---|---|
| [`docs/architecture.md`](docs/architecture.md) | The map: the pipeline, the crates, and the build order |
| [`docs/adr/`](docs/adr/README.md) | The Architecture Decision Records, indexed with their status and decision: accepted, proposed (each to be accepted at the build-order step that needs it), and superseded or deprecated, kept for history |
| [`docs/research/`](docs/research/README.md) | Fifteen research notes: rules mechanics, probability maths, solver design, rules-engine prior art, the Rust stack, data ingestion and web delivery, plus three with measurements (the tape spike, prior art, and the problems ahead) |
| [`GLOSSARY.md`](GLOSSARY.md) | Project vocabulary |

### Working on the code

The toolchain is pinned in `rust-toolchain.toml` (Rust 1.100.0, with the `wasm32-unknown-unknown` and `wasm32-wasip1` targets, and `x86_64-unknown-linux-gnu` for `cargo xtask lint`); rustup installs it on first use.

Enable the git hooks once per clone. Before every commit the pre-commit hook runs `cargo xtask check`, the fast guards below, on what the commit records, and the commit-msg hook runs `cargo xtask proptest-seeds` against the message:

```sh
git config core.hooksPath .githooks
```

The repo guards. This table is the one list of them; a test in `xtask/tests/guard_list.rs` fails when an `xtask` subcommand has no row, or is missing from CI without being marked local only. Each guard's module doc in `xtask/src/` holds its full scope.

| Command | Runs in | Checks |
|---|---|---|
| `cargo xtask check` | hook; local only | Runs the guards marked _check_, in the table's order, stopping at the first failure and naming it. The guards read the index, so it first names each tracked file with unstaged changes, which they do not check. `wasm` runs only when a staged change touches the build configuration (`touches_build_configuration` in `xtask/src/wasm.rs`) |
| `cargo xtask hook` | Claude Code hook; local only | `merge-guard` denies a `gh pr merge` that follows anything but `&&`, or whose required checks are failing, unreported, or pending with no `&&`-joined `gh pr checks --watch` gating it, or whose head commit has no `mac-gate` status at `success`. `rust-skills` names the rust-skills that `xtask/rust-skills.toml` maps to a file, on its first edit in a session, by Edit or Write or by a Bash command naming a tracked `.rs` file beside a write form. Both are registered in `.claude/settings.json` and run through `xtask/hook.sh`, which falls back to the last xtask that built while an edit to xtask is half done |
| `cargo xtask proptest-seeds` | commit-msg hook; local only | A commit changes a `*.proptest-regressions` file only when its message names the file's path, so the seeds a hand-made mutation saves stay out ([`docs/agents/mutation-testing.md`](docs/agents/mutation-testing.md)). Reads staged paths |
| `cargo fmt --all --check` | check, CI | Formatting |
| `cargo xtask leak-scan` | check, CI | No upstream rules data in tracked files ([ADR-0028](docs/adr/0028-no-upstream-bytes-in-public-repo.md)). Exemptions, each with a reason, live in `xtask/leak-allow.toml`. Reads staged contents |
| `cargo xtask comment-width` | check, CI | No comment in a tracked Rust file is wider than 100 columns, rustfmt's width for code, which stable rustfmt does not apply to comments. Reads staged contents |
| `cargo xtask snapshot-header` | check, CI | No tracked insta snapshot's header records an `assertion_line`, which moves with the test's code when no number did. Reads staged contents |
| `cargo xtask variant-list` | check; local only | When the staged diff adds a variant to a `pub enum`, no doc line (under `docs/`, `README.md`, `GLOSSARY.md`) names two or more of its other variants in code spans without the new one; each such line is reported as `path:line`. Reads the staged diff and staged contents, so CI has nothing to check |
| `cargo xtask glossary` | check, CI | No content kind name (Content ID kind, `Kind::NAME`, `Record` or `Encoding` variant) is a term [`GLOSSARY.md`](GLOSSARY.md) says to avoid. Reads staged contents |
| `cargo xtask tolerance` | check, CI | No test code compares an `abs` call with a float literal; bounds live in `mm_testkit::tolerance`. Its module doc names what it misses. Reads staged contents |
| `cargo xtask oracle-day` | check, CI | The oracles in `crates/mm-testkit/src/` cross the day by `mm_testkit::day`, never by the engine's `Boundary::after` or `Boundary::cross`, so they check the Tape's day independently. Its module doc names what it misses. Reads staged contents |
| `cargo xtask adr-check` | check, CI | Accepted or amended ADRs change only by dated amendment, compared with `main`, and [the ADR index](docs/adr/README.md) has a row for each ADR, under its title |
| `cargo xtask deps` | check, CI | The crate dependency rules of [ADR-0034](docs/adr/0034-cargo-workspace.md), against `cargo metadata` |
| `cargo xtask wasm` | check (on a build change), CI | Every crate but `mm-cli` and `xtask` builds for `wasm32-unknown-unknown` ([ADR-0042](docs/adr/0042-web-build-kept-possible.md)), and `.cargo/config.toml`'s simd128 reaches both wasm targets |
| `cargo clippy --workspace --all-targets` | CI | Lints, as `-D warnings` |
| `cargo doc --workspace --no-deps` | CI | Every doc link resolves, and none goes from a public doc to a private item, as `-D rustdoc::broken_intra_doc_links -D rustdoc::private_intra_doc_links` |
| `cargo xtask lint` | local only | Clippy for CI's lint target, `x86_64-unknown-linux-gnu`, from any host, so `#[cfg]`-gated code is linted as CI lints it, then rustdoc's check that every doc link resolves and none goes from a public doc to a private item; run before the first push (CLAUDE.md). Its module doc, `xtask/src/lint.rs`, says why |
| `cargo xtask stale` | local only | Not a guard: finds each phrase given in the tracked text files, even where a line or comment wraps it, and fails if any is found; with `--issues`, in the open issues' bodies and comments too, through `gh`. For the old wording of a concept a diff changed (CLAUDE.md's "Before review"). Reads the working tree |
| `cargo xtask amendments` | local only | Each dated amendment on the branch's ticket (the number its name starts with, or `--issue`) is linked from a commit message since the merge base with `main`, as [`CODING_STANDARDS.md`](CODING_STANDARDS.md)'s "Deviations travel with their record" asks; reads the ticket through `gh`, so CI does not run it (CLAUDE.md's "Before review"). With `--list`, it checks nothing and prints each amendment's URL and reason, for the first commit to link |
| `cargo xtask bump` | local only | Not a guard: `cargo xtask bump <tag> [--from <folder>]` rewrites `upstream.lock.toml` to pin a 5e.tools release ([ADR-0027](docs/adr/0027-5etools-local-corpus.md)), hashing that tag's files with `mm-cli lock`, over the network or from a local `5etools-src` checkout of the tag. Its module doc, `xtask/src/bump.rs`, says what it checks |
| `cargo xtask corpus-check` | local only | The real Corpus through the pipeline: `mm-cli fetch`, `import` and `validate-packs` on the committed `upstream.lock.toml` and `rulesets.toml`, then, with coverage complete, `mm-cli solve` on the four S2′ Queries, each killed past a memory ceiling (`ceiling::DEFAULT_CEILING_GIB` GiB unless `--ceiling-gib` says otherwise) or a time limit (`ceiling::DEFAULT_LIMIT`), both in `xtask/src/ceiling.rs`, printing counts only, for a pull request's local-only criteria (specs [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150) and [#152](https://github.com/SamSilmarilData/MinMax5e/issues/152)). Fails while an in-scope record has no encoding or one is stale. CI never fetches the Corpus, and it posts no commit status. Its module doc, `xtask/src/corpus_check.rs`, lists what it prints |
| `cargo xtask capped` | local only | Not a guard: `cargo xtask capped [--ceiling-gib <n>] [--limit-secs <n>] -- <command>` runs a command and kills it past a memory ceiling (`ceiling::DEFAULT_CEILING_GIB` GiB unless `--ceiling-gib` says otherwise) or a time limit (`ceiling::DEFAULT_LIMIT` unless `--limit-secs` says otherwise), both in `xtask/src/ceiling.rs` ([#176](https://github.com/SamSilmarilData/MinMax5e/issues/176)), the way to run `mm-cli` on real content by hand: an unbounded Solve once took the machine down. Its module doc, `xtask/src/ceiling.rs`, says what it reads as memory |
| `cargo xtask mac-gate` | owner's Mac; local only | A pull request's macOS gate, run on its head at close-out as `--pr <n>` (without it, on HEAD): the commands of CI's macOS test job (its `STEPS`: the workspace tests, `xhash` and its ignored tests) on aarch64 macOS, in a clean worktree of the commit, with the wasmtime `ci.yml` pins. Posts the `mac-gate` commit status, which branch protection on `main` requires, to the commit it tested. Its module doc, `xtask/src/mac_gate.rs`, holds its scope and when it refuses to run |
| `cargo xtask xhash` | local (`mac-gate`) + CI on main | Solve Jobs give the same bits natively and in WebAssembly ([ADR-0050](docs/adr/0050-solve-as-deterministic-job-plan.md)). Needs [wasmtime](https://wasmtime.dev) on PATH. The fixed job set, every fixture Build and the fixture Queries' plans, is listed in `xtask/xhash.toml`, which says how to add to it |
| `cargo test -p mm-rules-2024 --test encodings` | CI (in the tests) | Each Encoding under `data/rules-2024/` parses, has a 2024 `xphb` Content ID and a `reviewed` hash, and cites no Synthetic tier, an empty one citing the record. They load only beside an imported pack, so ADR-0002's coverage check and their hashes are `corpus-check`'s, run locally |
| `cargo deny check` | CI | Advisories, licences and banned crates (needs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny)) |
| `PROPTEST_CASES=2000 cargo test --workspace --no-fail-fast` | scheduled | The proptests at 2000 cases, against CI's 256 (why: [`CODING_STANDARDS.md`](CODING_STANDARDS.md), "Generate the case; don't filter for it") |
| `cargo mutants` | scheduled | Each mutant of the targets in `deep.yml`'s matrix fails a test ([ADR-0056](docs/adr/0056-differential-metamorphic-mutation-testing.md)). [`docs/agents/mutation-testing.md`](docs/agents/mutation-testing.md) says where its artifact is |

Rows marked _scheduled_ are not guards: `.github/workflows/deep.yml` runs them weekly, or by hand from the Actions tab, and nothing waits on them.

Guards that read staged contents see a change once it is staged (`git add`); the others read the working tree. (The leak scan's check for the banned WASM target feature also reads untracked files.)

`cargo test --workspace` runs the tests. The `xhash` process tests build two targets and need wasmtime, so they are ignored by default; run them with `cargo test -p xtask --test xhash -- --ignored`, as `cargo xtask mac-gate` and CI on `main` do.

Snapshot tests use [insta](https://insta.rs). After a deliberate change in output, `INSTA_UPDATE=always cargo test` rewrites the snapshots in place. Review them with `git diff`; `cargo-insta` isn't needed.

### Crates

| Crate | Role |
|---|---|
| `mm-dice` | The distribution kernel: exact damage distributions, moments, d20 outcomes and AC lanes |
| `mm-core` | The shared vocabulary: Rulesets, Content IDs, the Effect DSL, records, Builds and fingerprints |
| `mm-load` | Loads records and RON encodings into a Rules Pack for one Ruleset |
| `mm-import` | Verifies the pinned Corpus and imports it into a Rules Pack's records, behind its `Fetcher` port, with no I/O of its own |
| `mm-engine` | Compiles a Build into a Combat Kit and evaluates it exactly over AC lanes |
| `mm-solver` | Solves a Query: plans it into Jobs, runs them and merges their results |
| `mm-rules-2024` | The 2024 Ruleset: its economy and its embedded encodings |
| `mm-cli` | The command-line shell: `evaluate`, `solve`, `validate-packs`, and `lock`, `fetch` and `import` for the Corpus |
| `mm-testkit` | Test oracles and synthetic fixtures, used only from integration tests, and `xhash-jobs`, the runner `cargo xtask xhash` hashes |
| `xtask` | The repo guards and the cross-target hash |

The rest of the crate map (`mm-app-core`, `mm-gui`, `mm-worker` and others) arrives with the build-order step that needs it.

### Planned architecture

```
mm-gui (egui) ─┐                         ┌─ mm-rules-2024
mm-cli ────────┴─► mm-app-core ─► mm-solver ─► mm-engine ─► mm-core ◄─┤
                     │                          │                     └─ mm-rules-2014
                     └─► mm-import ─► local cache          mm-dice (exact distributions)
```

One Rust codebase, two ways to run it:

- **In the browser:** the egui app compiled to WebAssembly, with the solver on a pool of Web Workers. Friends open a personal invite link; there's nothing to install.
- **Native:** the same app with the solver on all cores (rayon).

The UI is egui with egui_plot charts. Everything is computed on your own device; there's no server-side solving.

## Rules data

This repository, and the web app once it is deployed, contain **no rules content**. The tests use invented, synthetic fixtures. On first launch, the app will download a pinned version of the community 5e.tools data from its public mirror and build its rule packs on your device. Mechanics are encoded by hand, in our own words. Quoted rules text comes only from the System Reference Documents, under CC-BY-4.0.

## License

[MIT](LICENSE) © 2026 Samyak Meshram

MinMax5e is unofficial fan software, compatible with fifth edition. It is not affiliated with, endorsed by, or sponsored by Wizards of the Coast. Dungeons & Dragons and D&D are trademarks of Wizards of the Coast LLC. Portions of the research notes include material from the System Reference Documents 5.1 and 5.2.1 by Wizards of the Coast LLC, licensed under [CC-BY-4.0](https://creativecommons.org/licenses/by/4.0/legalcode). See the [attribution](docs/research/README.md#attribution-and-quoting-policy).
