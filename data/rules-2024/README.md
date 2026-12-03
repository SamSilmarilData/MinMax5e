# 2024 encodings

Hand-written RON Encodings of 2024-rules mechanics, one file per content item, in a
folder per kind (`backgrounds/`, `classes/`, `feats/`, `mastery-properties/`,
`species/`, `spells/`, and `subclasses/` with a folder per class), embedded by
`mm-rules-2024` at build time and loaded by `mm-load` (ADR-0002, ADR-0010, ADR-0035). The
General feats sit flat in `feats/`, the Origin, Fighting Style and Epic Boon feats in a
folder per category. The Rulings they read (ADR-0006) sit in `rulings/`, one file each, as
in a pack directory; each cites a published source and has a synthetic twin with a
Rulings-matrix scenario in
`mm-testkit`'s fixtures.

Each encodes a Corpus record, so it loads only beside an import of the real Corpus: a
load reads these files only when it holds a record from a source they encode (`mm-load`'s
module doc). CI never has one, so every mechanic is exercised there through the synthetic fixtures in `mm-testkit`.

A real Encoding carries:

- its record's Content ID (`2024:<kind>/<slug>|xphb`);
- `reviewed`, the hash of the Upstream record it was reviewed against (ADR-0031), which
  the import's manifest lists;
- a citation for each feature, by section and page at the `Corpus` tier (or `Srd`,
  `Errata`), never quoted text (ADR-0007, ADR-0028); an empty Encoding, one whose record
  changes no damage, carries the citation in its own `citation` field;
- `unmodelled`, where it leaves a damage-relevant feature out because the engine can't
  express it yet: each feature named in our own words (with its class level for a class or
  subclass), with the reason, once. That makes it a Partial encoding, which coverage
  counts apart and every result whose Build has the feature names (ADR-0002's
  2026-12-03 amendment).

`crates/mm-rules-2024/tests/encodings.rs` checks those in CI, file by file; `cargo xtask
corpus-check` loads them beside the real import locally.

Rules for this directory: what may be committed or run in CI (ADR-0028), Content IDs
(ADR-0008), citations and source tiers (ADR-0007), and where coverage is checked
(ADR-0002). `cargo xtask leak-scan` checks what is committed; `mm-cli validate-packs`
checks prefixes, citations and coverage.
