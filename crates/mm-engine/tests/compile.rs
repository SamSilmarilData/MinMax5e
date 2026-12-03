//! What `compile` makes of a Build that the evaluations do not show (spec #12, seam 2:
//! the `mm-engine` facade): the proficiency bonus at levels the fixture Builds skip, and
//! the rows of each fixture kit with their labels, and the limit on stepped riders (#97's
//! mutation run).

use std::num::NonZeroU32;

use mm_core::{AdventuringDayModel, Build, ContentId, RulingId, RulingSet};
use mm_engine::CompileError;
use mm_engine::turn::{MAX_RIDERS, MAX_SLOT_LEVEL};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{fixtures, tolerance};

/// The flourish's rider as `test-flourish.ron` writes it, which `fixtures::pack_edited` swaps
/// for a variant; `pack_edited` panics if that file no longer holds it.
const FLOURISH: &str = "(on: AttackHit, optional: true, effect: FlatDamage(1))";

/// `build` taking the feats `ids` as well as its own.
fn with_feats(mut build: Build, ids: &[&str]) -> Build {
    build
        .feats
        .extend(ids.iter().map(|id| ContentId::parse(id).expect("an ID")));
    build
}

#[test]
fn the_proficiency_bonus_rises_by_one_every_four_levels() {
    // The fixture warrior gains features only at levels 1 and 5, neither of which changes
    // the to-hit, so with Str 16 (+3) its to-hit is 3 + the proficiency bonus at any level.
    let pack = fixtures::pack::<TestRules>();
    let warrior = fixtures::build::<TestRules>("warrior-1");
    let class = warrior.levels[0].clone();
    for (level, proficiency) in [(1, 2), (3, 2), (4, 2), (5, 3), (8, 3), (9, 4), (13, 5)] {
        let build = Build {
            levels: vec![class.clone(); level],
            ..warrior.clone()
        };
        let kit = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
        assert_eq!(kit.params.rows[0].to_hit, 3 + proficiency, "level {level}");
    }
}

#[test]
fn a_crit_offers_a_bonus_action_attack_row_only_with_the_feat_that_grants_it() {
    // Only the heavy-weapon feat offers the crit-gated Bonus Action attack. The other
    // fixture Builds have riders too (Graze, the style, the smite, the sideblade's
    // advantage), but none that offers an attack.
    let offered = ["attack", "Bonus Action attack (Test Heavy Hitter)"];
    let offering = [
        "crusader-5",
        "warrior-5",
        "warrior-5-no-graze",
        "warrior-5-no-style",
    ];
    for build in fixtures::builds() {
        let kit = fixtures::kit(&build);
        let expected: &[&str] = if offering.contains(&build.as_str()) {
            &offered
        } else {
            &offered[..1]
        };
        assert_eq!(kit.labels.rows, expected, "{build}");
        assert_eq!(kit.shape.rows.len(), expected.len(), "{build}");
        let crit_offers = (expected.len() > 1).then_some(1);
        assert_eq!(kit.shape.rows[0].crit_offers, crit_offers, "{build}");
    }
}

#[test]
fn a_kit_may_step_up_to_max_riders_riders_and_no_more() {
    // The warrior steps no rider of its own, and each flourish adds one stepped rider.
    let pack = fixtures::pack::<TestRules>();
    let warrior = fixtures::build::<TestRules>("warrior-1");
    let flourish = ContentId::parse("test:feat/test-flourish|tst").expect("an ID");
    let with = |flourishes: usize| {
        let build = Build {
            feats: vec![flourish.clone(); flourishes],
            ..warrior.clone()
        };
        mm_engine::compile(&pack, &build, &RulingSet::default())
    };
    let at_limit = with(MAX_RIDERS).expect("compiles at the limit");
    assert_eq!(at_limit.shape.riders.len(), MAX_RIDERS);
    assert_eq!(
        with(MAX_RIDERS + 1).map(|_| ()),
        Err(CompileError::TooManyRiders(MAX_RIDERS + 1))
    );
}

#[test]
fn a_build_with_slots_from_two_classes_does_not_compile() {
    // Both the crusader and the striker cast; one class's levels may repeat, but a second
    // casting class is refused until multiclass slots are encoded.
    let pack = fixtures::pack::<TestRules>();
    let crusader = fixtures::build::<TestRules>("crusader-1");
    let striker = fixtures::build::<TestRules>("striker-1");
    let [crusader_class, striker_class] = [&crusader, &striker].map(|b| b.levels[0].clone());
    let build = Build {
        levels: vec![crusader_class.clone(), striker_class.clone()],
        ..crusader
    };
    assert_eq!(
        mm_engine::compile(&pack, &build, &RulingSet::default()).map(|_| ()),
        Err(CompileError::MulticlassSlots(crusader_class, striker_class))
    );
}

#[test]
fn a_slot_table_may_reach_the_highest_slot_level_and_no_further() {
    let pack = fixtures::pack::<TestRules>();
    let warrior = fixtures::build::<TestRules>("warrior-1");
    let archcaster = ContentId::parse("test:class/test-archcaster|tst").expect("an ID");
    let at = |levels: usize| {
        let build = Build {
            levels: vec![archcaster.clone(); levels],
            ..warrior.clone()
        };
        mm_engine::compile(&pack, &build, &RulingSet::default())
    };
    let level_9 = at(1).expect("slots up to level 9 compile");
    assert_eq!(level_9.shape.slots.per_level.len(), MAX_SLOT_LEVEL);
    assert!(
        matches!(at(2), Err(CompileError::SlotTable { class, .. }) if class == archcaster),
        "a tenth slot level"
    );
}

#[test]
fn a_damage_rider_is_a_step_of_its_own_when_optional_limited_or_costly() {
    // The flourish is optional only, the once-strike limited only; warrior-5-no-hew's
    // riders (the style, the heavy-weapon +PB, Graze) are none of these, so they fold into
    // the row's damage.
    let pack = fixtures::pack::<TestRules>();
    let warrior = fixtures::build::<TestRules>("warrior-1");
    for feat in [
        "test:feat/test-flourish|tst",
        "test:feat/test-once-strike|tst",
    ] {
        let build = with_feats(warrior.clone(), &[feat]);
        let kit = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
        assert_eq!(kit.shape.riders.len(), 1, "{feat}: one stepped rider");
    }
    let folded = fixtures::kit_under::<TestRules>("warrior-5-no-hew");
    assert_eq!(folded.shape.riders.len(), 0);
}

#[test]
fn damage_dice_add_to_a_hit_and_to_a_crit_doubled_or_not() {
    // The flourish's rider swapped for 1d8 on every hit, as Radiant Strikes adds: folded
    // into the row, since it is neither optional, limited nor costly. Against warrior-1
    // alone, a hit gains 1d8 (mean 4.5) and a miss nothing; a crit gains 2d8 (mean 9), or
    // 1d8 when the dice are `Undoubled`.
    let warrior = fixtures::build::<TestRules>("warrior-1");
    let plain = fixtures::kit_under::<TestRules>("warrior-1");
    let build = with_feats(warrior, &["test:feat/test-flourish|tst"]);
    for (crit, crit_gain) in [
        ("", 9.0),
        (", crit: Doubled", 9.0),
        (", crit: Undoubled", 4.5),
    ] {
        let rider =
            format!("(on: AttackHit, effect: DamageDice(dice: (count: 1, sides: 8){crit}))");
        let pack = fixtures::pack_edited::<TestRules>(|text| text.replace(FLOURISH, &rider));
        let kit = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
        assert_eq!(kit.shape.riders.len(), 0, "{rider}: folded, not stepped");
        let (row, plain) = (&kit.params.rows[0], &plain.params.rows[0]);
        assert_eq!(row.miss, plain.miss, "{rider}");
        for (got, was, gain) in [
            (&row.hit, &plain.hit, 4.5),
            (&row.crit, &plain.crit, crit_gain),
        ] {
            tolerance::assert_close(got.mean(), was.mean() + gain);
        }
        let ((low, high), (was_low, was_high)) = (row.hit.support(), plain.hit.support());
        assert_eq!(
            (low, high),
            (was_low + 1, was_high + 8),
            "{rider}: 1d8 on a hit"
        );
    }
}

#[test]
fn a_ruling_a_stepped_rider_reads_decides_whether_it_applies_and_is_recorded_against_the_shape() {
    // The once-strike's rider is a step of its own, so the Ruling its predicate reads
    // decides which steps are legal (ADR-0052 amendment); the heavy-weapon feat's +PB is
    // folded, so warrior-5's read of the same Ruling decides a number.
    let pack = fixtures::pack::<TestRules>();
    let build = with_feats(
        fixtures::build::<TestRules>("warrior-1"),
        &["test:feat/test-once-strike|tst"],
    );
    let stepped = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
    let folded = fixtures::kit_under::<TestRules>("warrior-5");
    let hew: &[&str] = &["R-TST-HEW-BONUS"];
    assert_eq!(ids(&stepped.shape.rulings), hew);
    assert_eq!(ids(&stepped.params.rulings), [] as [&str; 0]);
    assert_eq!(ids(&folded.shape.rulings), [] as [&str; 0]);
    assert_eq!(ids(&folded.params.rulings), hew);

    // The once-strike applies under the Ruling's default reading, and not once it is
    // flipped.
    let flipped =
        mm_engine::compile(&pack, &build, &fixtures::ruling_set("hew-with-pb")).expect("compiles");
    assert_eq!(stepped.shape.rows[0].riders, [0], "the default reading");
    assert_eq!(
        flipped.shape.rows[0].riders,
        [] as [u8; 0],
        "the flipped reading"
    );
}

/// The ids of the Rulings in `rulings`.
fn ids(rulings: &RulingSet) -> Vec<&str> {
    rulings.chosen.keys().map(RulingId::as_str).collect()
}

#[test]
fn a_rider_compiles_only_in_the_forms_the_engine_can_run() {
    // Each row stands in for the flourish's rider: whether the engine runs it, from the
    // reasons `CompileError::UnsupportedRider` gives. The flourish itself, optional damage
    // on a hit, compiles in
    // `a_damage_rider_is_a_step_of_its_own_when_optional_limited_or_costly`.
    let build = with_feats(
        fixtures::build::<TestRules>("crusader-1"),
        &["test:feat/test-flourish|tst"],
    );
    let check = |rider: &str, runs: bool| {
        let pack = fixtures::pack_edited::<TestRules>(|text| text.replace(FLOURISH, rider));
        let compiled = mm_engine::compile(&pack, &build, &RulingSet::default());
        if runs {
            assert!(compiled.is_ok(), "{rider}: {compiled:?}");
        } else {
            let refused = match &compiled {
                Err(CompileError::UnsupportedRider { feature, .. }) => Some(feature.as_str()),
                _ => None,
            };
            assert_eq!(refused, Some("Test Flourish"), "{rider}: {compiled:?}");
        }
    };
    for (rider, runs) in [
        ("(on: AttackHit, effect: FlatDamage(1))", true),
        (
            "(on: AttackHit, costs: [BonusAction], effect: FlatDamage(1))",
            false,
        ),
        (
            "(on: AttackHit, costs: [BonusAction], optional: true, effect: FlatDamage(1))",
            true,
        ),
        ("(on: AttackHit, effect: MinimumDieRoll(3))", true),
        (
            "(on: AttackHit, optional: true, effect: MinimumDieRoll(3))",
            false,
        ),
        (
            "(on: AttackHit, limit: Some(OncePerTurn), effect: MinimumDieRoll(3))",
            false,
        ),
        (
            "(on: AttackHit, costs: [BonusAction], effect: MinimumDieRoll(3))",
            false,
        ),
        ("(on: AttackCrit, effect: MinimumDieRoll(3))", false),
        (
            "(on: AttackCrit, optional: true, effect: BonusActionAttack)",
            true,
        ),
        ("(on: AttackCrit, effect: BonusActionAttack)", false),
        (
            "(on: AttackHit, optional: true, effect: BonusActionAttack)",
            false,
        ),
        (
            "(on: AttackCrit, optional: true, limit: Some(OncePerTurn), effect: BonusActionAttack)",
            false,
        ),
        (
            "(on: AttackCrit, optional: true, costs: [BonusAction], effect: BonusActionAttack)",
            false,
        ),
        ("(on: AttackHit, effect: AdvantageOnNextAttack)", true),
        (
            "(on: AttackHit, optional: true, effect: AdvantageOnNextAttack)",
            false,
        ),
        ("(on: AttackMiss, effect: AdvantageOnNextAttack)", false),
        (
            "(on: AttackHit, effect: DamageDice(dice: (count: 1, sides: 8)))",
            true,
        ),
        (
            "(on: AttackHit, optional: true, effect: DamageDice(dice: (count: 1, sides: 8)))",
            true,
        ),
        (
            "(on: AttackHit, costs: [BonusAction], effect: DamageDice(dice: (count: 1, sides: 8)))",
            false,
        ),
    ] {
        check(rider, runs);
    }
    // Slot dice grow with the slot spent, so they need a slot cost, and a cost makes the
    // rider the player's choice.
    let dice = "dice: (count: 1, sides: 6), per_level_above_1: (count: 1, sides: 6)";
    for (costs, optional, runs) in [
        ("", true, false),
        ("SpellSlot", false, false),
        ("SpellSlot", true, true),
    ] {
        let rider = format!(
            "(on: AttackHit, costs: [{costs}], optional: {optional}, effect: SlotDice({dice}))"
        );
        check(&rider, runs);
    }
}

#[test]
fn a_rider_applies_to_the_rows_its_predicate_holds_for() {
    // warrior-5's rows are the Attack action's and the crit-gated Bonus Action attack's,
    // both with the Heavy, Two-Handed greatblade. The once-strike, its one stepped rider,
    // stands in with each predicate; `[Attack action, Bonus Action]` says which rows it
    // applies to.
    const WHEN: &str = r#"when: Some(Ruling("R-TST-HEW-BONUS", "attack-action-only")),"#;
    let rows = [
        ("Fact(AttackAction)", [true, false]),
        ("Not(Fact(AttackAction))", [false, true]),
        ("Fact(WeaponProperty(Heavy))", [true, true]),
        ("Fact(WeaponProperty(Light))", [false, false]),
        (
            "All([Fact(AttackAction), Fact(WeaponProperty(Heavy))])",
            [true, false],
        ),
        (
            "All([Fact(AttackAction), Fact(WeaponProperty(Light))])",
            [false, false],
        ),
        (
            "Any([Fact(AttackAction), Fact(WeaponProperty(Light))])",
            [true, false],
        ),
        (
            "Any([Not(Fact(AttackAction)), Fact(WeaponProperty(Light))])",
            [false, true],
        ),
    ];
    let build = with_feats(
        fixtures::build::<TestRules>("warrior-5"),
        &["test:feat/test-once-strike|tst"],
    );
    for (pred, applies) in rows {
        let when = format!("when: Some({pred}),");
        let pack = fixtures::pack_edited::<TestRules>(|text| text.replace(WHEN, &when));
        let kit = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
        let got = kit.shape.rows.iter().map(|row| row.riders == [0]);
        assert_eq!(got.collect::<Vec<_>>(), applies, "{pred}");
    }
}

#[test]
fn a_folded_damage_rider_adds_to_the_outcomes_of_its_stage() {
    // The flourish made mandatory, so folded into the row: 4 more on its stage's outcomes.
    // A hit rider reaches crits too; the weapon's dice and the ability modifier stay.
    let pack = fixtures::pack::<TestRules>();
    let warrior = fixtures::build::<TestRules>("warrior-1");
    let base = mm_engine::compile(&pack, &warrior, &RulingSet::default()).expect("compiles");
    let base = &base.params.rows[0];
    let build = with_feats(warrior, &["test:feat/test-flourish|tst"]);
    for (stage, [miss, hit, crit]) in [
        ("AttackMiss", [4, 0, 0]),
        ("AttackHit", [0, 4, 4]),
        ("AttackCrit", [0, 0, 4]),
    ] {
        let rider = format!("(on: {stage}, effect: FlatDamage(4))");
        let pack = fixtures::pack_edited::<TestRules>(|text| text.replace(FLOURISH, &rider));
        let kit = mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles");
        assert!(kit.shape.riders.is_empty(), "{stage}: folded, not stepped");
        let row = &kit.params.rows[0];
        assert_eq!(row.miss, base.miss.shift(miss), "{stage}: miss");
        assert_eq!(row.hit, base.hit.shift(hit), "{stage}: hit");
        assert_eq!(row.crit, base.crit.shift(crit), "{stage}: crit");
    }
}

#[test]
fn a_compiled_shape_has_a_root_for_each_nova_horizon_then_the_day() {
    // The default horizons: Nova over rounds 1–2, then the default Adventuring Day Model.
    // A day that is one of the Nova horizons is not listed twice.
    let mut horizons = fixtures::kit("warrior-1").shape.horizons;
    let nova = |rounds| AdventuringDayModel::nova(NonZeroU32::new(rounds).expect("not zero"));
    assert_eq!(
        horizons.days(),
        [nova(1), nova(2), AdventuringDayModel::default()]
    );
    horizons.day = nova(2);
    assert_eq!(horizons.days(), [nova(1), nova(2)]);
}

#[test]
#[should_panic(expected = "the edit changes no file of the fixture pack")]
fn a_pack_edit_whose_target_text_is_gone_panics_rather_than_load_the_pack_unedited() {
    fixtures::pack_edited::<TestRules>(|text| text.replace("a rider no fixture writes", "x"));
}

/// The fixture Build `name`, mirrored under `TestRules`, at level `level` in its class, with
/// `subclass`.
fn at_level_with_subclass(name: &str, level: usize, subclass: &str) -> Build {
    let build = fixtures::build::<TestRules>(name);
    Build {
        levels: vec![build.levels[0].clone(); level],
        subclasses: vec![ContentId::parse(subclass).expect("an ID")],
        ..build
    }
}

#[test]
fn a_subclass_grants_its_features_from_its_level_in_the_class() {
    // The vanguard's once-a-turn rider is gained at warrior level 3 and is a step of its
    // own; the spellblade gains nothing the engine models.
    let pack = fixtures::pack::<TestRules>();
    let compile = |level, subclass| {
        let build = at_level_with_subclass("warrior-5", level, subclass);
        mm_engine::compile(&pack, &build, &RulingSet::default()).expect("compiles")
    };
    let vanguard = "test:subclass/test-warrior/test-vanguard|tst";
    let spellblade = "test:subclass/test-warrior/test-spellblade|tst";
    assert_eq!(compile(3, vanguard).labels.riders, ["Test Prey Strike"]);
    assert_eq!(compile(8, vanguard).labels.riders, ["Test Prey Strike"]);
    assert_eq!(
        compile(2, vanguard).labels.riders,
        [""; 0],
        "before level 3"
    );
    assert_eq!(compile(8, spellblade).labels.riders, [""; 0]);
    assert_ne!(
        compile(8, vanguard).shape.key(),
        compile(8, spellblade).shape.key()
    );
}

#[test]
fn a_subclass_of_a_class_the_build_does_not_take_does_not_compile() {
    let pack = fixtures::pack::<TestRules>();
    let hexsworn = "test:subclass/test-crusader/test-hexsworn|tst";
    let build = at_level_with_subclass("warrior-5", 5, hexsworn);
    assert_eq!(
        mm_engine::compile(&pack, &build, &RulingSet::default()).map(|_| ()),
        Err(CompileError::SubclassWithoutClass {
            subclass: ContentId::parse(hexsworn).expect("an ID"),
            class: ContentId::parse("test:class/test-crusader|tst").expect("an ID"),
        })
    );
}
