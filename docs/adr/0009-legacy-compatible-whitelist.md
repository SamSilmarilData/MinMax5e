---
status: accepted
---

# 2014-era content enters the 2024 ruleset only through an explicit "legacy-compatible" whitelist

> *Accepted 2026-12-02 (spec [#150](https://github.com/SamSilmarilData/MinMax5e/issues/150), gate I4, [#159](https://github.com/SamSilmarilData/MinMax5e/issues/159)).*

> *Amended 2026-12-03 (spells imported, [#167](https://github.com/SamSilmarilData/MinMax5e/issues/167#issuecomment-7364159845)):* spells are now imported, those `rulesets.toml`'s spell list names (ADR-0030), but the candidates the import report proposes are still subclasses only: a 2014 spell is never proposed. One the owner lists in `legacy_compatible` enters the 2024 pack as any listed record does.

> *Amended 2026-12-02 (as built, [#159](https://github.com/SamSilmarilData/MinMax5e/issues/159#issuecomment-7353163534)):* the opt-in flag is an entry, the item's 2014 upstream key, in the `legacy_compatible` list of the committed `rulesets.toml` (ADR-0030), not a field of the item; the list stays empty for real content until the owner approves an entry. A listed record enters the 2024 pack under the `2024:` prefix with its own upstream key and hash; a listed subclass belongs to the 2024 version of its class. A listed key that names no 2014 record, or one with `reprintedAs`, fails the import. The import report proposes candidates: the 2014 subclasses with no `reprintedAs` on a class with a 2024 version in the pack. Only subclasses can be candidates until spells are imported. `mm-import`'s `select` module doc has the steps.

A ruleset is defined by its rules **chassis**: core rules, glossary, and action economy. Not by publication date. 2014-era items that were never reprinted for 2024 (e.g. Spirit Shroud from *Tasha's*, Booming Blade, older subclasses) may carry an opt-in `legacy-compatible-2024` flag. The 2024 ruleset loads 2024 core content plus these whitelisted items, interpreted under 2024 rules (one spell slot per turn, the 2024 Attack action). Any item that was reprinted for 2024 is always replaced by its 2024 version.

This resolves a contradiction in the spec. It demands strict isolation, yet its MVP names Spirit Shroud and Booming Blade, which are 2014-era content. Official 2024 guidance also lets older content that wasn't reprinted run under 2024 rules.

*Amended 2026-11-27:* a 2014 record that has `reprintedAs` set is never eligible for the whitelist. The importer may *propose* candidates, but a human approves every entry. 5e.tools' synthetic "2014 subclass on a 2024 class" copies are never the route in; they are dropped at import (ADR-0030).

## Considered Options

- Strictly 2024 books and SRD only. Rejected: it drops damage riders the spec names.
- Allow every 2014 supplement in 2024 mode. Rejected: it brings in items that were reprinted and changed, which is exactly the "pollution" the spec forbids.
- A per-build user toggle only. Rejected: results become incomparable.

Research: [02](../research/02-rules-mechanics-2024.md)
