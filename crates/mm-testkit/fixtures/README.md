# Synthetic fixtures

Invented content for tests and the CLI (ADR-0028). Every RON file starts with the
`// fixture: synthetic` marker line and every Content ID uses source `tst`;
`cargo xtask leak-scan` checks both.

A new fixture follows a real 5e.tools feature where one has the mechanic it needs, and
its comment names that feature: the fixture keeps a `tst` name and our own paraphrase,
since upstream text stays in the local cache (ADR-0028), and real features are encoded
under their own Content IDs in `data/rules-2024/` (ADR-0002, ADR-0035). A fixture that
probes an engine limit no real feature reaches says so in its comment instead.

This README names, in backticks, each directory below and each entry of `malformed/`,
`builds/` and `test-only/`; it does not list every encoding file. Every fixture name and
feature id it backticks exists. An `xtask` test (`fixtures_readme`) checks both ways.

- `pack/`: a pack directory (`mm-cli --pack-dir`). Files under `records/` are resolved
  records, the shape `mm-import` produces; files under `rulings/` declare Rulings
  (ADR-0006); every other `.ron` file is an encoding, our mechanics for those records in
  the Effect DSL (ADR-0010, ADR-0035). Each encoded feature cites its source at tier
  `Synthetic` (ADR-0007). Most of the content is research 03 §7.2's: the warrior class, a
  species, background and Origin feat with no combat effect, the style and heavy-weapon
  feats, a Graze-like mastery property, and two 2d6 Heavy weapons, one with that mastery
  property and one without. The rest mirrors the tape spike's smite model (research 13):
  the crusader class, a half-caster with a spell slot table for class levels 1–11, Weapon
  Mastery, Extra Attack, 1d8 more on every hit at level 11 (after the Paladin's Radiant
  Strikes, #170) and the Test Smite spell it grants by Content ID, as the Paladin
  grants Divine Smite (#167): a level-1 spell, under `records/test-spells.ron`, whose
  optional rider spends a Bonus Action and one slot for 2d8 plus 1d8 per slot level
  above 1, its Bonus Action its only limit, as Divine Smite's is; and the 1d6 Light sideblade
  with a Vex-like mastery property (a hit grants advantage on the next attack roll).
  `test-heavy-striker` is the heavy-weapon feat without its crit-gated attack, so a
  variant can drop that attack alone; it has no feat category, so no feat slot takes it.
  The Rulings are
  `R-TST-HEW-BONUS`, whether the heavy-weapon feat's +PB reaches its crit-gated attack,
  which `test-heavy-hitter` reads for that attack alone, and `R-TST-SMITE-CRIT`, whether
  a crit doubles the dice of `test-smite` and Test Radiant Strikes (research 02 §8, E1;
  the twin of the real R-XPHB-SMITE-CRIT, #170), which each reads with one rider per
  option.

  The pack is also the search space the brute-force enumerator covers through level 8
  (#98), so its records carry the fields that bound it: each class's subclass level and
  feat slots, each feat's category, prerequisite and increase, and the background's
  abilities and Origin feat. Each feature follows the real one its comment names. Each
  class has two subclasses from level 3: the warrior's `test-vanguard`, a once-a-turn
  damage rider that changes the Kit Shape, and `test-spellblade`, which changes nothing
  the engine models; the crusader's `test-hexsworn`, +PB damage on every hit, which
  changes only the Kit Params, and `test-ancients`, which changes nothing. `test-kin` is `test-folk`'s DPR-neutral twin and
  `test-starborn`, +PB damage once a turn, the species that is not. `test-duelist` is a
  second fighting style, for a weapon held in one hand. The heavy-hitter is a half-feat
  (+1 Str) that needs Str 13, so a Build that starts below it can take it only after an
  increase; `test-athlete` (+1 Str or Dex) and `test-durable` (+1 Con) are half-feats
  with no combat effect. The plainblade, the greatblade without its mastery property,
  is the weapon the greatblade dominates.
- `malformed/`: one pack directory per mistake, each loaded alongside `pack/` by
  `mm-cli validate-packs`: `unknown-content-id`, an encoding for a class no record
  defines; `wrong-ruleset-prefix`, an encoding under the 2014 prefix;
  `misspelled-dsl-variant`, a misspelled DSL variant; `missing-citation`, a feature with
  no citation; `unencoded`, a record with no encoding; `unknown-mastery-property`, a
  weapon naming an unknown mastery property; `unknown-ruling` and
  `unknown-ruling-option`, an encoding reading a Ruling the pack lacks or an option its
  Ruling lacks; and Rulings that are malformed: `ruling-default-not-an-option`,
  `ruling-with-one-option`, `ruling-option-offered-twice`, `malformed-ruling-option-id`
  (an option id of the wrong form), `ruling-without-citation` and
  `ruling-declared-twice`; and records naming what the pack lacks:
  `subclass-of-unknown-class`, a subclass of a class no record defines,
  `unknown-origin-feat`, a background whose Origin feat no record defines, and
  `unknown-granted-spell`, a class encoding granting a spell no record defines; a spell
  the engine cannot cast yet: `slot-spell-above-level-1`, a level-3 spell whose encoding
  spends a slot, when the engine's slot cost and slot dice count from a level-1 slot;
  and hashes
  that disagree (ADR-0031): `stale-encoding`, an encoding reviewed against a hash its
  record's Upstream record no longer has; `reviewed-without-upstream`, a reviewed hash
  on an encoding whose record has no Upstream record; and `upstream-without-reviewed`,
  the reverse. Their records stand in for Corpus records with source `tst`, which may
  name an Upstream record or not, so every Content ID still uses `tst` and their upstream
  keys use `TST`; the keys and hashes are invented. A record whose Content ID has a
  Corpus source or the project-authored source (mm5e) is tested from a temp directory
  instead (`crates/mm-cli/tests/validate_packs.rs`).
  Partial encodings that break its rules (#175), tested in
  `crates/mm-cli/tests/partial_encodings.rs`: `unmodelled-empty-reason`, a feat after
  Sentinel declaring its Reaction attack unmodelled with no reason; and
  `unmodelled-twice`, a warrior subclass after the Battle Master declaring its superiority
  dice unmodelled twice.
- `partial/`: a pack directory loaded beside `pack/`, holding a Partial encoding (#175):
  `test-keen-edge`, a third warrior subclass after the Champion, whose wider crit ranges
  at levels 3 and 15 are declared unmodelled, as the d20 tables crit on a natural 20 only.
  Its other level-3 feature deals no damage, so a Build with it has the same kit as one
  without. It sits apart from `pack/` so that the fixture search space, the brute-force
  enumerator's, and `corpus/`'s mirror of `pack/` stay as they are.
- `ranged/`: a pack directory loaded beside `pack/`, apart from it for the same reason,
  holding what a fighting style reads of the attack's weapon (#171): three Ranged
  weapons, `test-handbow` (Light, after the Hand Crossbow), `test-greatbow` (Two-Handed,
  after the Longbow) and `test-darts` (Thrown, after the Dart), and `test-thrown-style`,
  a style after Thrown Weapon Fighting, 2 more damage with a Ranged weapon that has the
  Thrown property. `pack/`'s `test-duelist` and `test-great-style` read a Melee weapon,
  as Dueling and Great Weapon Fighting do, so neither reaches these bows.
  `crates/mm-cli/tests/weapon_facts.rs` evaluates them.
- `corpus/`: a synthetic Corpus in 5e.tools' layout, for `mm-cli lock`, `mm-cli fetch`
  and `mm-cli import` (spec #150). `v1/` describes `pack/`'s records: its class files, species,
  background, feats, base items and spell file carry the fields the importer reads, modelled on the
  XPHB records research 08 §4.1 describes, with `tst` names and our own paraphrase, and a
  few it skips (a page, entries, a buckler that is not a weapon, an item property). It also
  has a staff, a spellcasting focus with a weapon category and no weapon flag, as XPHB's
  Staff and Wooden Staff are, which it imports as a weapon beyond `pack/` (#168), and
  three records with `_versions` (#158), which go beyond `pack/`: a species with `_mod`
  lineages after the Elf, one with `_abstract` ancestries after the Dragonborn, and a feat
  per class list after Magic Initiate, with a background, Test Initiate, naming one of
  those feats by its lower-cased key, as XPHB's backgrounds name a Magic Initiate list.
  The import keeps their versions and drops their bases, which no character chooses
  (the owner's ruling on #171).
  Every JSON file has the top-level `"_fixture": "synthetic"` marker, which the importer
  ignores. Its spell file also holds Test Spark, a cantrip the tests' spell list leaves
  out (#167), and its feats file Test Ability Boost, after XPHB's Ability Score
  Improvement, whose increase has two alternatives (+2 to one ability, or +1 to each of
  two; #172); it goes beyond `pack/`, like the `_versions` records. `v1-encodings/` is `pack/`'s encodings and Ruling, each encoding with the
  reviewed hash of its `v1` record, plus the encodings of the records `_versions` gives,
  of Test Initiate and of Test Ability Boost, so `mm-cli solve` on the imported pack's records that `pack/` has, plus
  their encodings here, ranks as on `pack/` (`crates/mm-cli/tests/import.rs`). When a `v1` record changes,
  `mm-cli validate-packs` on the new import names each Stale encoding and its new hash.
  `v2/` is `v1/` after a bump: the warrior's Extra Attack class feature and the Test
  Durable feat reworded, and the plainblade renamed the longblade, so importing `v1/` then
  `v2/` reports two Stale encodings, one key added and one removed
  (`crates/mm-cli/tests/staleness.rs`). Every other record is the same in both, so a
  record added to `v1/` is copied unchanged into `v2/`; `staleness.rs`'s
  `v2_differs_from_v1_by_exactly_its_three_edits` fails on any other difference. Locks are
  generated by the tests, never committed here.
  `v1/` also holds what the import leaves out (ADR-0030; the tests' `rulesets.toml` lists
  TST as 2024 and TSTL as 2014, with a class scope and a spell list): a 2014 Test Warrior (TSTL) and its two
  subclasses, one never reprinted (the Legacy-compatible candidate, #159) and one with
  `reprintedAs` naming its 2024 version, 5e.tools' synthetic copy of the first onto the
  2024 class, a reskinned class and its subclass (`class-test-brawler.json`), a class the
  scope leaves out carrying a key the importer does not recognise (`class-test-warden.json`),
  and a background of an unlisted source (TSTU). Test Drillhand names its feat in lower
  case, as 5e.tools' references do. The cases that fail an import sit in folders of their own beside `v1/`:
  `edition-mismatch/`, a species whose edition field disagrees with its source;
  `copy-in-scope/`, a 2024 species that is a _copy; and `slug-collision/`, two classes
  with one slug (its test lists TSTB as 2024 too).
- `assumptions/`: Assumption Set files (`mm-cli evaluate --assumptions`). `hand-count`
  is the target of the CLI tests' hand count for `warrior-1` (AC 16, 6 HP), with an
  Adventuring Day Model other than the default.
- `queries/`: Query files, each a part of the search space for the brute-force
  enumerator and the solver. `l8-sustained-ac17` is spec #89's headline Query, level 8,
  Sustained, AC 17, any class: the whole fixture space at level 8. `l5-nova-ac15-warrior`
  is the near-duplicate Query: its unpruned top 3 differ only in damage-neutral picks.
  Both start from the standard array placed Str first and Dex first.
- `ruling-sets/`: Ruling Set files (`mm-cli evaluate --rulings`). `hew-with-pb` flips
  `R-TST-HEW-BONUS` to its alternative reading, research 03 §7.2's "Hew counted with
  +PB", and `smite-crit-undoubled` flips `R-TST-SMITE-CRIT`, so a crit rolls the smite's
  dice once.
- `test-only/`: content only the `TestRules` mirror has, written with prefix `test`
  (#27). Everything else above is written with prefix `2024`, and `mm_testkit::fixtures`
  mirrors it under `TestRules` by swapping the prefix, so the two differ only in their
  economy. `pack/` adds the striker, a class with two attacks and two slots at level 1
  and a rider that costs only a slot (no Bonus Action, no limit) for 10 on a hit and 20
  on a crit; the archcaster, a class with slots up to level 9 at class level 1 and one
  level past it at class level 2; the blank weapon, whose attacks deal nothing of their
  own; the flourish feat, one optional rider a Build may take many times, to reach the
  limit of stepped riders; and the once-strike feat, a mandatory rider stepped only for
  its once-a-turn limit. The striker and the archcaster compile at class level 1 only
  (the striker's slot table has one row, and the archcaster's second is past slot level
  9), so a Query under `TestRules` above level 1 names a class or forbids both, as
  `crates/mm-solver/tests/solve.rs` does. `builds/` holds `striker-1`, the hand count
  for the spend cap.
  `xtask xhash` hashes them through mm-testkit's xhash-jobs binary, which loads `TestRules`.
- `builds/`: Build files. `warrior-1` is #15's level-1 warrior, wielding the plainblade,
  and `warrior-1-sideblade` the same warrior with the sideblade, the hand count for its
  Vex-like advantage. `warrior-5` is research 03 §7.2's level-5 warrior, and
  `warrior-5-no-hew`, `warrior-5-no-graze` and `warrior-5-no-style` each drop one
  component for the note's variant table. `crusader-1` has one slot and one attack, a
  hand count for the smite; `crusader-5` adds the heavy-weapon feat, whose crit-gated
  attack competes with the smite for the Bonus Action, and `crusader-5-sideblade` is the
  spike's smite model with its vex flag. `crusader-11` is the golden for Test Radiant
  Strikes' damage dice. Each Build is listed in `xtask/xhash.toml`,
  the job set `cargo xtask xhash` checks for native/WebAssembly bit identity (ADR-0050); a
  test fails until a new Build, here or under `test-only/`, is added there, as a hashed
  Build or an exempt one.
