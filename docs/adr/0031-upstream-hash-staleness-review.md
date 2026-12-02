---
status: accepted
---

# Encodings record a hash of their upstream record, and a version bump triggers a staleness review

> *Accepted 2026-12-02 ([#160](https://github.com/SamSilmarilData/MinMax5e/issues/160#issuecomment-7348722481)), with the amendment below.* `mm-cli import` writes the manifest and prints the staleness report, and `cargo xtask bump` moves the pin; `crates/mm-cli/tests/staleness.rs` imports the synthetic corpus's `v1` then `v2` and checks the report, and `validate-packs`' failure on the Stale encodings.

> *Amended 2026-12-02 (what is hashed, the manifest and the baseline, [#160](https://github.com/SamSilmarilData/MinMax5e/issues/160#issuecomment-7348722481)):*
>
> - **What a hash covers.** A class's hash covers the class record and every class feature record of that class, and a subclass's covers its subclass feature records, so an erratum to a feature makes its class's Encoding stale; every other kind's covers the record alone. The canonical form is `mm-import`'s `canonical` module's doc.
> - **The manifest.** Each import writes, beside its pack in the cache, a manifest of every imported key with its Content ID and hash (`mm_import::Manifest`; `mm-cli import`'s module doc has the path).
> - **The report.** "Stale" is read against the Encodings themselves: an Encoding whose reviewed hash is not its record's new hash, among the Ruleset's embedded Encodings and those `import --pack-dir` names. So an Encoding left unreviewed after an earlier bump stays listed. The added and removed keys are read against the baseline, the manifest of the lock imported last; with none, the first import says "no baseline" rather than list every key as added.
> - **Where a Stale encoding fails.** It is a load diagnostic, so it fails `validate-packs`, `solve` and `evaluate` alike, not only the coverage gate: no erratum silently changes a result (owner's ruling, spec [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150)).

Each hand-authored encoding stores the sha256 of its upstream record, in canonical resolved form. When the corpus pin is bumped (ADR-0027), the importer reports:

- in-scope records whose hash changed, as `stale`;
- in-scope keys that were added or removed.

Stale encodings fail the coverage gate until someone reviews them.

5e.tools applies errata in place, with no per-record version, and releases about weekly. Without a hash, a changed record would silently make the solver wrong.

## Considered Options

- Reading the changelog by hand. Rejected: easy to miss, with no guarantee.
- Never bumping the pin. Rejected: errata and new books would be frozen out.

Research: [08](../research/08-5etools-ingestion-personal-use.md)
