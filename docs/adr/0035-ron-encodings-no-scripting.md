---
status: accepted
---

# Encodings are RON files loaded at runtime into closed Rust enums; no macro DSL and no embedded scripting

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

Hand-authored encodings live in `data/rules-*/**/*.ron` and deserialize with serde into the closed Effect DSL enums of ADR-0010. They are embedded with `include_str!` in release builds and can be overridden with `--pack-dir` during development. That is safe under ADR-0028 because they are our own text. Load errors come back as `miette` diagnostics, and a `cargo test` loads every pack. Research 09 §3.5 encodes Vex, Sneak Attack, and 2024 Divine Smite entirely in RON, with no hooks.

> *Amended 2026-12-03 (which loads read the real Encodings, [#166](https://github.com/SamSilmarilData/MinMax5e/issues/166#issuecomment-7364005653)):* the embedded Encodings encode Corpus records, so `mm_load::load` reads them only beside an imported record from a source they encode (`mm-load`'s module doc holds the rule). The paragraph above no longer holds as written: a `--pack-dir` adds sources to a load and overrides no embedded Encoding (one encoding the same record is defined twice and fails the load), and a `cargo test` loads no real pack. Fixture loads never read them, and CI's `validate-packs` step is gone; CI checks each file under `data/rules-2024/` alone (`crates/mm-rules-2024/tests/encodings.rs`). The full load of the real Encodings against the real Corpus is `cargo xtask corpus-check`'s, run locally.

Keeping encodings as data means rules can be edited and re-run without recompiling, packs imported at runtime use the same types, and the solver can inspect everything.

## Considered Options

- A `macro_rules!` or proc-macro DSL. Rejected: compile times, and no way to load at runtime.
- JSON as the authoring format. Rejected: no comments, and enums are clumsy.
- TOML. Rejected: poor for nested enums.
- rhai or mlua scripted hooks. Rejected: opaque to the solver, slow, and they reopen the purity concern in ADR-0010.

Research: [09](../research/09-rust-engine-core.md) §3
