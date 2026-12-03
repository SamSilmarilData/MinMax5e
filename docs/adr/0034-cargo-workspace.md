---
status: accepted
---

# A Cargo workspace with UI-agnostic core crates and thin GUI and CLI shells

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

> *Amended 2026-12-03 (retro after #150):* **`adr-check` also holds an amended proposed ADR to amendment only.** An ADR that is accepted at the base, or that already holds a dated amendment block there, may gain amendment blocks and change its `status:`, and nothing else; a proposed ADR never amended may still be edited as a draft. #161 amended the then-proposed ADR-0041 inline, inside a Considered Options bullet, and only spec #150's review caught it. This widens the 2026-11-27 amendment's "An ADR accepted at the base commit". The scope is in [`xtask/src/adr.rs`](../../xtask/src/adr.rs)'s module doc.

> *Amended 2026-12-01 (retro after #129):* **The toolchain also pins `x86_64-unknown-linux-gnu`,** beside the two wasm targets the Conventions bullet below names, so `cargo xtask lint` can run CI's Linux clippy from the owner's Mac. #129's macOS-only tests left a constant dead on Linux, and host clippy could not see it. Why and how are in [`xtask/src/lint.rs`](../../xtask/src/lint.rs)'s module doc.

> *Amended 2026-12-01 (macOS gate, [#129](https://github.com/SamSilmarilData/MinMax5e/issues/129)):*
>
> - **CI runs once per pull request commit, and macOS runs on `main` only.** `ci.yml` runs on `pull_request`, and on `push` to `main` only, so a pull request's commit no longer runs twice. A newer commit cancels its pull request's older run; each commit on `main` is a concurrency group of its own, so none of main's runs is cancelled. The test matrix is ubuntu on a pull request, ubuntu and macOS on `main`. The 2026-11-28 (#16) amendment's `xhash` steps in "the macOS leg of the test job" therefore run on `main` only, and a macOS failure there blocks nothing: it becomes a ticket.
> - **A pull request's macOS gate is `cargo xtask mac-gate`,** run on the owner's Mac: the workspace tests, `xhash` and its ignored tests, in a clean worktree of the head commit, posting a `mac-gate` commit status. Branch protection on `main` requires that status, from any source, in place of `test (macos-latest)`, and the merge guard refuses a merge without it. Its scope is in [`xtask/src/mac_gate.rs`](../../xtask/src/mac_gate.rs)'s module doc.
> - **The retro-19 amendment's `adr-check` base for a branch push (`origin/main`) is gone,** as a branch push no longer runs CI. A pull request compares with its base, and a push to `main` with the main before it.

> *Amended 2026-11-30 (Tape module, #91):* **`mm-engine`'s Tape lives in one public module, `tape`,** where the 2026-11-27 amendment below named `trace` and `algebra` modules. `mm_engine::tape` holds `trace`, the `Tape` and the `Algebra` trait, and each algebra is a submodule of it (`tape::moments` first), as spec #89's seam 3 names it ([amendment](https://github.com/SamSilmarilData/MinMax5e/issues/91#issuecomment-7263787266)). `reduce` and `script` are unchanged.

> *Amended 2026-11-30 (ADR index, #75):* **`cargo xtask adr-check` also keeps the ADR index, [`docs/adr/README.md`](README.md), in step with the ADRs:** a row per ADR, each under its ADR's title. Sessions read several ADRs in full just to find the ones a ticket touches; the index lets them read one file instead. Its scope and limits are in [`xtask/src/adr.rs`](../../xtask/src/adr.rs)'s module doc.

> *Amended 2026-11-29 (tolerance guard, #68):* **`cargo xtask tolerance`** joins the repo guards, `cargo xtask check` and CI. It enforces `CODING_STANDARDS.md`'s "a bound written inline is a breach" for its commonest shape, an `abs` call compared with a float literal in test code, which review flagged in #14, #15, #20 and #23 after the rule existed. Its scope and the misses it leaves to review are in its module doc, [`xtask/src/tolerance.rs`](../../xtask/src/tolerance.rs).

> *Amended 2026-11-29 (one home for the guard list, #63):* **The README's guard table is the one list of the repo guards,** and says where each runs. Other docs point to it, and a test in `xtask/tests/guard_list.rs` fails when an `xtask` subcommand has no row, or no CI step unless its row is marked local only. **`cargo xtask check`** runs the fast guards in the table's order and stops at the first failure; the pre-commit hook calls it, and the rule for when it runs `wasm` moved from the hook into `xtask/src/wasm.rs`. A later amendment that adds or changes a guard names the guard and links its module doc, rather than restating its scope. The list had been restated in about ten files, and retro-20 and retro-26 spent most of their fix commits keeping the copies in step.

> *Amended 2026-11-29 (exempt Builds, #69):* **The xtask test covers every fixture Build again, `fixtures/test-only/builds/` included.** A Build outside the hash is listed in an `[[exempt]]` table in `xtask/xhash.toml`, with its reason (ADR-0050's amendment of the same date). This replaces #27's narrowing below.

> *Amended 2026-11-29 (TestRules, #27):* **"Every fixture Build is in the cross-target hash" now means every shared one, under `fixtures/builds/`.** Builds only `TestRules` has live in `fixtures/test-only/builds/`. `mm-cli`, which `xtask xhash` runs, has no `TestRules`, so they stay outside the hash, and the xtask test that compares `builds/` with `xtask/xhash.toml` is unchanged (ADR-0050's amendment of the same date).

> *Amended 2026-11-29 (retro after #26):*
>
> - **The wasm32 check is `cargo xtask wasm`,** run by CI's wasm32 job and by the pre-commit hook when a staged change touches a manifest, `Cargo.lock`, `.cargo/` or `rust-toolchain.toml`. It checks every crate but `mm-cli` and `xtask` for `wasm32-unknown-unknown`, then the simd128 canary for both wasm targets; the canary stays now that library crates exist. #26 made proptest a normal dependency of `mm-testkit`, which does not build for wasm32, and nothing short of CI could run the check: its command lived only in the workflow, and copied into zsh it did not split the package list. The crate list now lives in `xtask/src/wasm.rs`.

> *Amended 2026-11-28 (retro after #20):*
>
> - **`cargo xtask comment-width`** joins the repo guards and CI. It fails on any comment line (`//`, `///`, `//!`) in a tracked `.rs` file that is wider than 100 columns, counting characters, which is rustfmt's default `max_width`. Stable rustfmt does not wrap comments, so #20's review had to flag one. A comment with no space to break at, such as a link alone on its line, passes; a line that is not UTF-8 fails, since its width cannot be counted; and the frozen `spikes/` are not checked. Comment width is a property of text, not of Rust syntax, so this guard reads lines rather than parsing with `syn`.

> *Amended 2026-11-28 (after retro-19's push run):*
>
> - **CI's `adr-check` compares a branch with `main`.** It used to compare a push with the commit before it, so a branch that revised an amendment it had not merged yet failed as a silent edit, although `main` was untouched. Now a pull request compares with its base and a branch push with `origin/main`; a push to `main` still compares with the `main` before it.
> - **`main` requires CI to pass before a merge.** Branch protection makes the CI jobs listed in the repository's settings required status checks, so a pull request with a red check cannot merge, and blocks force-pushes to `main`. A new CI job joins that list in the same change. retro-19 merged with one red check.

> *Amended 2026-11-28 (retro after #18):*
>
> - **`cargo xtask glossary`** joins the repo guards and CI. It fails when a content kind's name is a term on one of GLOSSARY.md's _Avoid_ lists: the kind in a Content ID or a Rust `Kind::NAME` (the trait as `Kind` or a `use … as` rename of it in the same file), and the variants of `enum Record` and `enum Encoding` with every name serde gives them (`rename` or `alias`, in either form, also inside `cfg_attr`), the names a pack's RON is written in. A name matches a term when their letters and digits agree, ignoring case and every other character. **`syn` (features `full` and `visit`) and `proc-macro2` join `[workspace.dependencies]`,** used only by `xtask`, which turns on `proc-macro2`'s `span-locations` for line numbers; both were already in the graph through serde. The guard parses Rust with them, so comments, strings and attributes cannot hide a name, and what it cannot read (a file that does not parse, a `Kind::NAME` that is not a string literal, an unreadable serde attribute on a content variant) fails. Research notes are not scanned, since they stay as written; accepted ADRs are, and none names an avoided kind; prose and other identifiers stay with review. The Content ID pattern it reads is the leak scan's, now shared. #18's review spent two rounds on the kind `mastery`, which the glossary avoids, so the mechanical part of that check moves out of review.

> *Amended 2026-11-28 (retro after #16):*
>
> - **`adr-check` also checks amendment order.** Every ADR in the working tree, new or old, lists its amendment blocks newest first; a block dated after the one above it fails as `adr-amendment-order`. Every ADR already did this; now it is enforced.
> - **Every fixture Build is in the cross-target hash.** An ordinary xtask test, which needs no wasmtime and so runs on every CI leg, fails when `crates/mm-testkit/fixtures/builds/` and `xtask/xhash.toml` disagree.

> *Amended 2026-11-28 (#16):* **`xtask xhash` has joined CI,** as steps in the macOS leg of the test job rather than a job of its own: they install wasmtime, run `cargo xtask xhash`, and run its `#[ignore]`d process tests (`cargo test -p xtask --test xhash -- --ignored`). This completes the CI list in the walking-skeleton amendment below, except for the web-build checks (step 8). What is hashed is recorded in ADR-0050's amendment of the same date.

> *Amended 2026-11-27 (environment retro after #13):* **`cargo xtask adr-check`** joins the repo guards and CI. An ADR accepted at the base commit may gain dated amendment blocks and change its `status:` line; any other edit, or deleting it, fails. It enforces CLAUDE.md's rule that decisions change by amendment or a superseding ADR, never by a silent edit.

> *Amended 2026-11-27 (workspace foundation, #13):*
>
> - **`mm-core`'s third-party dependencies are limited** to serde, thiserror and blake3 (spec #12), and `mm-dice` has none. `xtask deps` enforces both for normal and build dependencies; dev-dependencies are free.
> - **`mm-testkit` may not be renamed** in a manifest, so `xtask deps` can find its uses by name. That scan ignores `//` comments. **It flags any use outside `<crate>/tests/`,** including `benches/`, `examples/` and `build.rs`, not only unit-test modules: integration tests are the one place oracles belong.
> - **cargo-deny bans do apply to workspace path crates,** dev-dependencies and `wrappers` included (checked with cargo-deny 0.22, answering research 09 §7 question 4). `deny.toml` therefore bans the rules crates and `mm-host` outside their allowed users, as the backstop to `xtask deps`. This settles the "unverified" notes in the body above and in the walking-skeleton amendment.
> - **`xtask xhash` joins CI with its own ticket (#16).** Until the engine exists there is no evaluation to hash, so CI from commit one runs every other check in the walking-skeleton amendment below.
> - **The `trunk build --release` and `dist/` checks (ADR-0043 amendment) join CI with the web build,** at build-order step 8. Until `mm-gui` and `web/` exist there is nothing to build or check.
> - **`mm-testkit` may depend on** `mm-dice`, `mm-core`, `mm-load`, `mm-engine`, `mm-solver` and both rules crates, the crates its oracles and fixtures exercise. A step that needs more (for example `mm-import` for the synthetic mini-corpus at step 6) adds it here and in `xtask deps` with an amendment.
> - **The wasm32 check skips `xtask` as well as `mm-cli`.** `xtask` is a native developer tool that spawns `git` and `cargo`, and never ships. Until the first library crate exists, CI also checks a canary crate that compiles only when `.cargo/config.toml`'s `+simd128` reaches both wasm targets.
> - **`xtask deps` is tested against seeded temporary workspaces,** with real `cargo metadata` output, rather than saved metadata files. That exercises the same code path, and it avoids tracked metadata JSON, which the leak scan would flag.
> - **`serde_json` joins `[workspace.dependencies]`,** for the leak scan's check of the JSON fixture marker. **`deny.toml` also denies wildcard versions and unknown registries or git sources,** so every dependency comes from crates.io at a pinned version.
> - **The workspace lists its members explicitly** until the first crate lands under `crates/`, because Cargo rejects a `crates/*` glob that matches nothing. `[workspace.lints.cargo]` allows `unused_workspace_dependencies` until every workspace dependency has a user.
> - **2024 encodings live in `data/rules-2024/`,** as in the layout above; the directory starts empty with a README.

> *Amended 2026-11-27 (walking-skeleton lock):*
>
> - **Ports are owned by their lowest consumer.** `Storage` lives in `mm-cache`, `Fetcher` in `mm-import`, and `Clock` in `mm-app-core`. `mm-host` implements all three. Defining them all in `mm-app-core` made a cycle, because `mm-cache` and `mm-import` sit below it.
> - **`Inline` lives in `mm-solver`** (`run_inline`): it has no threads, so ADR-0050 allows it, and solver tests need no higher crate. `Rayon` stays in `mm-app-core` behind the `parallel` feature, and `WorkerPool` stays in `mm-host`.
> - **`Pack<R>` lives in `mm-load`,** so it can be built only by `load_pack`, and `mm-engine` depends on `mm-load`. `mm-core` does not depend on `mm-dice`: the DSL holds dice as data. `Sources` (named texts) lives in `mm-core`, so a rules crate can return its embedded encodings without depending on the loader.
> - **`mm-engine` exposes `pub mod turn`** (`TurnState`, `legal_steps`, `apply`, `Illegal`) beside `compile`/`evaluate`/`validate`, so the oracles and `validate` share the ADR-0012 authority.
> - **`mm-import` emits resolved records** (our own serde types in `mm-core`), and `mm-load` turns records plus RON encodings into a `Pack<R>`.
> - **Crates are added when a build-order step needs them,** not as empty stubs. Day one has `mm-dice`, `mm-core`, `mm-load`, `mm-engine`, `mm-rules-2024`, `mm-testkit`, `mm-cli` and `xtask`.
> - **`mm-testkit` defines a `TestRules` ruleset** with a different economy, so engine genericity (ADR-0008) is tested before `mm-rules-2014` exists.
> - **Oracles are used only from integration tests** (`crates/*/tests/`), never from unit-test modules, which avoids a dev-dependency cycle with two copies of engine types. `xtask deps` enforces this.
> - **`xtask deps` is the authority** for the dependency rules, checked against `cargo metadata`. cargo-deny bans are a backstop, since it is unverified whether they apply to path crates.
> - **Conventions:** toolchain pinned to 1.100.0 with targets `wasm32-unknown-unknown` and `wasm32-wasip1`; edition 2024, `rust-version = "1.100"`, resolver 3; `[workspace.dependencies]` and `[workspace.lints]` as in research 09 §6. ADR-0050's float bans are `clippy.toml` `disallowed-methods`; `+simd128` is set for wasm in `.cargo/config.toml`; `xtask` fails on `relaxed-simd`.
> - **CI from commit one:** fmt; clippy `-D warnings`; tests; the wasm32 check; `xtask deps`; `xtask leak-scan`; `cargo deny`; and `xtask xhash`, the cross-target result hash (native vs `wasm32-wasip1` under wasmtime). `cargo-mutants` and wall-clock benchmarks stay out of per-commit CI.

> *Amended 2026-11-27 (ADR-0047–0052):*
>
> - **New crate `mm-host`:** native and web adapters for `Storage`, `Fetcher` and `Clock`, plus the WorkerPool executor. Only binaries depend on it.
> - **New `xtask/`:** the dependency-graph check, the `dist/` check, the leak scan and the cross-target result hash.
> - **New `spikes/`:** standalone measurement code, not workspace members.
> - **`mm-core`** gains `ResourceDecl` and `Fp`.
> - **`mm-engine`** gains the `trace`, `reduce`, `algebra` and `script` modules.
> - **`mm-solver`** gains `factor`, `join`, `plan` and `job`.
> - **`mm-app-core`** owns the protocol (ADR-0051) and the `Inline` and `Rayon` executors.

> *Amended 2026-11-27 (ADR-0043, ADR-0045):*
>
> - `mm-gui` builds for both native and `wasm32`.
> - New crate **`mm-worker`**: the browser's solver worker binary. It is a thin shell over `mm-app-core`, `mm-solver`, and `mm-import`, with no UI dependencies, built by Trunk with `data-type="worker"`.
> - New folder **`web/`**: `index.html`, the manifest, icons, the service worker, `_headers`, the invite-gate Worker script (JavaScript, ADR-0044), and `wrangler.jsonc`.
> - The rule that every crate except `mm-gui`'s native backend and `mm-cli` builds for wasm32 is unchanged. CI now also runs a full `trunk build --release` and the `dist/` content check (ADR-0028).

```
crates/
  mm-dice        Distribution Kernel (no deps)
  mm-core        IDs, Ruleset trait, Effect DSL enums, HookDecl, Build/Choice/Encounter/Ruling
  mm-load        packs + RON encodings → Pack<R>, coverage report
  mm-import      library: fetch + verify corpus, resolve → compiled packs in the local cache (ADR-0029, ADR-0041)
  mm-engine      compile → CombatKit, TurnState, legal_steps/apply, evaluator, rotation DP
  mm-solver      enumeration, dominance, B&B, level-graph DP, Screen→Exact, top-K/MMR
  mm-cache       on-disk result cache (ADR-0038)
  mm-rules-2024  Rules2024: impl Ruleset + hooks   (depends on mm-core ONLY)
  mm-rules-2014  Rules2014: impl Ruleset + hooks   (depends on mm-core ONLY)
  mm-app-core    Session, cancellation, view models (no UI deps)
  mm-gui         egui shell (ADR-0039)
  mm-cli         solve | fetch | import | validate-packs | golden | bench
  mm-testkit     Monte Carlo + BigRational oracles, proptest strategies, synthetic fixtures
data/rules-2024/**.ron, data/rules-2014/**.ron   hand-authored encodings (our own words only)
```

The engine is generic over `R: Ruleset`, with typed `Id<R, K>` IDs, so a cross-edition reference is a compile error in a hook or a load error in data. Dependency rules:

- the engine, solver, loader, and cache never depend on an `mm-rules-*` crate;
- the two rules crates never depend on each other;
- only the binaries and `mm-testkit` may depend on rules crates.

These rules are enforced three ways: the crate graph itself, `cargo-deny` bans with `wrappers` (whether those apply to workspace path crates is unverified), and a test that checks `cargo metadata`. The GUI and CLI are thin shells over `mm-app-core`, so golden and batch runs use exactly the GUI's code path, and swapping GUI frameworks touches only `mm-gui`. The CLI ships from day one; a ratatui TUI is optional and post-MVP.

Every crate except `mm-gui`'s native backend and `mm-cli` must build for `wasm32-unknown-unknown`, and CI checks it. Filesystem and network access live only behind the `Storage` and `Fetcher` traits in `mm-app-core` (ADR-0042).

Supersedes ADR-0022 and implements ADR-0008's isolation.

## Considered Options

- `dyn Ruleset`. Rejected: loses the typed IDs.
- Edition flags inside one crate. Rejected: this is Foundry dnd5e's `isLegacy` anti-pattern.
- One big crate. Rejected: slow incremental builds, and UI types leak into the engine.
- Separate repositories. Rejected: the shared engine would drift.

Research: [09](../research/09-rust-engine-core.md) §4, [10](../research/10-rust-ui-and-app-shell.md)
