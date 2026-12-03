---
status: accepted
---

# A source allowlist decides the ruleset; 5e.tools' synthetic cross-edition copies are dropped

> *Accepted 2026-12-02 (spec [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150), gate I2, [#157](https://github.com/SamSilmarilData/MinMax5e/issues/157)).*

> *Amended 2026-12-03 (the spell list, [#167](https://github.com/SamSilmarilData/MinMax5e/issues/167#issuecomment-7364159845)):* spells are not all imported as the other non-class kinds are: `rulesets.toml`'s `spells` list names the keys of the 2024 spells imported, none when left out, so the spell kind grows with the Encodings that read it (spec [#152](https://github.com/SamSilmarilData/MinMax5e/issues/152), story 6). A listed key that names no 2024 spell fails the import, and the spells left out are counted. The lock pins the spell files for it; the `rulesets` and `select` module docs have the form and the step.

> *Amended 2026-12-02 (as built, [#157](https://github.com/SamSilmarilData/MinMax5e/issues/157#issuecomment-7348937585)):* `rulesets.toml` also holds the class scope, a `classes` list of class keys, each bringing its subclasses; species, backgrounds, feats, weapons and mastery properties of a 2024 source are all imported. `edition` `one` belongs to 2024 and `classic` to 2014. A subclass of a dropped `reskinOf` class is dropped with it, two 2024 classes with one slug fail the import, and a `_copy` left in 2024 scope after the drops fails it, as copies aren't resolved yet. The import reports what it ignored, dropped and left out of scope, and the record keys it doesn't recognise (the drift report), as counts. `mm-import`'s `select` module doc has the order and the reasons.

A committed `rulesets.toml` maps each allowed source code (`XPHB`, `XDMG`, `PHB`, `TCE`, …) to a ruleset, following 5e.tools' own rule that anything published before XPHB belongs to 2014. A source that isn't listed is ignored, so new books never enter silently. Where a record has an `edition` field it must agree with the mapping, or the import fails. The importer drops:

- subclasses whose `_copy.classSource` differs from their `classSource`, which are 5e.tools' generated "2014 subclass on a 2024 class" copies;
- `reskinOf` classes.

A record with `reprintedAs` is never eligible for ADR-0009's legacy-compatible whitelist.

The `edition` field can't be the key on its own: it is missing on every feat, spell, and optional feature. Where it is present, it agreed with the date rule on all 512 records. The synthetic copies are exactly the cross-edition mixing the spec forbids, and 5e.tools itself warns that their feature levels may be wrong.

## Considered Options

- `edition` alone. Rejected: too sparse.
- An automatic date rule without an allowlist. Rejected: new books, including licensed crossover books, would enter silently.
- Keeping the synthetic copies with a warning. Rejected: they are wrong by construction.

Research: [08](../research/08-5etools-ingestion-personal-use.md) §5
