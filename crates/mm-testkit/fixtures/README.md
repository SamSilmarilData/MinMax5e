# Synthetic fixtures

Invented content for tests and the CLI (ADR-0028). Every RON file starts with the
`// fixture: synthetic` marker line and every Content ID uses source `tst`;
`cargo xtask leak-scan` checks both.

- `pack/`: a pack directory (`mm-cli --pack-dir`). Files under `records/` are resolved
  records, the shape `mm-import` will produce; files under `rulings/` declare Rulings
  (ADR-0006); every other `.ron` file is an encoding, our mechanics for those records in
  the Effect DSL (ADR-0010, ADR-0035). Each encoded feature cites its source at tier
  `Synthetic` (ADR-0007). Most of the content is research 03 §7.2's: the warrior class, a
  species, background and Origin feat with no combat effect, the style and heavy-weapon
  feats, a Graze-like mastery property, and two 2d6 Heavy weapons, one with that mastery
  property and one without. The rest mirrors the tape spike's smite model (research 13):
  the crusader class, a half-caster with a spell slot table for class levels 1–5, Weapon
  Mastery, Extra Attack and its optional Test Smite feature (a Bonus Action and one slot,
  once per turn, for 2d8 plus 1d8 per slot level above 1); and the 1d6 Light sideblade
  with a Vex-like mastery property (a hit grants advantage on the next attack roll).
  `test-heavy-striker` is the heavy-weapon feat without its crit-gated attack, so a
  variant can drop that attack alone. The one Ruling is
  `R-TST-HEW-BONUS`, whether the heavy-weapon feat's +PB reaches its crit-gated attack,
  which `test-heavy-hitter` reads for that attack alone.
- `malformed/`: one pack directory per mistake, each loaded alongside `pack/` by
  `mm-cli validate-packs`: an unknown Content ID, a wrong Ruleset prefix, a misspelled
  DSL variant, a missing citation, a record with no encoding, a weapon naming an
  unknown mastery property, an encoding reading a Ruling the pack lacks or an option its
  Ruling lacks, and Rulings that are malformed: a default that is not one of the options,
  a single option, an option offered twice, an option id of the wrong form, no citation,
  and a Ruling declared twice.
- `assumptions/`: Assumption Set files (`mm-cli evaluate --assumptions`). `hand-count`
  is the target of the CLI tests' hand count for `warrior-1` (AC 16, 6 HP), with an
  Adventuring Day Model other than the default.
- `ruling-sets/`: Ruling Set files (`mm-cli evaluate --rulings`). `hew-with-pb` flips
  `R-TST-HEW-BONUS` to its alternative reading, research 03 §7.2's "Hew counted with
  +PB".
- `test-only/`: content only the `TestRules` mirror has, written with prefix `test`
  (#27). Everything else above is written with prefix `2024`, and `mm_testkit::fixtures`
  mirrors it under `TestRules` by swapping the prefix, so the two differ only in their
  economy. `pack/` adds the striker, a class with two attacks and two slots at level 1
  and a rider that costs only a slot (no Bonus Action, no limit) for 10 on a hit and 20
  on a crit, and the blank weapon, whose attacks deal nothing of their own; `builds/`
  holds `striker-1`, the hand count for the spend cap. `mm-cli` runs the 2024 Ruleset
  only, so these Builds are not in `xtask/xhash.toml`.
- `builds/`: Build files. `warrior-1` is #15's level-1 warrior, wielding the plainblade,
  and `warrior-1-sideblade` the same warrior with the sideblade, the hand count for its
  Vex-like advantage. `warrior-5` is research 03 §7.2's level-5 warrior, and each
  `warrior-5-no-*` drops one component for the note's variant table. `crusader-1` has one
  slot and one attack, a hand count for the smite; `crusader-5` adds the heavy-weapon
  feat, whose crit-gated attack competes with the smite for the Bonus Action, and
  `crusader-5-sideblade` is the spike's smite model with its vex flag. Each Build is
  listed in `xtask/xhash.toml`, the set `cargo xtask xhash` checks for
  native/WebAssembly bit identity (ADR-0050); a test fails until a new Build is added
  there.
