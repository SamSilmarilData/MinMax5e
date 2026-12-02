---
status: accepted
---

# Importing is a separate step that writes compiled packs to the local cache; no `build.rs`

> *Accepted 2026-11-27 (walking-skeleton lock, before any code).*

> *Amended 2026-12-02 (RON records until the postcard pack, [#156](https://github.com/SamSilmarilData/MinMax5e/issues/156#issuecomment-7348266879)):* until ADR-0038's postcard pack lands at step 9, the importer writes the resolved records as RON under the cache's `packs/<lockhash>/2024/records/`, one file per kind, the layout `--pack-dir` already reads; the encodings are passed as a second `--pack-dir`, not joined in. Point 6's `<ruleset>.pack` replaces it then. `mm_import::Import::files` writes the files; `mm-cli import`'s module doc has the layout.

> *Amended 2026-11-27 (browser):* in the web build, `mm-import` runs inside the solver worker (ADR-0045) and writes packs to OPFS (ADR-0038). The guarantee is unchanged: the deployed site bundle contains **no corpus bytes**, and every visitor's browser builds its own packs. CI enforces this with the `dist/` content check (ADR-0044).

> *Amended 2026-11-27:* `mm-import` is a **library crate** called by the app (ADR-0041) and by `mm-cli import`, not just a developer binary. That way a friend's install can build its own packs with no developer tooling.

The `mm-import` library:

1. resolves `_copy`, `_mod`, and `_versions` in the raw JSON;
2. assigns each record to a ruleset (ADR-0030);
3. derives the structured fields (ADR-0002);
4. joins in the hand-authored encodings;
5. writes a coverage report;
6. writes `packs/<lockhash>/<ruleset>.pack` (postcard, with a versioned header) to the cache.

The engine loads packs at runtime and refuses stale ones.

This keeps `cargo build` and CI independent of the ignored data, makes it structurally impossible to embed upstream data in a binary (ADR-0028), surfaces data errors at import time, and gives fast startup.

## Considered Options

- `build.rs` code generation or `include_bytes!` of the corpus. Rejected: builds come to depend on ignored data, and the data ends up embedded in binaries.
- Parsing raw JSON on every launch. Rejected: slow, and errors surface late.

Research: [08](../research/08-5etools-ingestion-personal-use.md) §6–7
