//! The metamorphic relations on generated kits (ADR-0056; research 15 §1; spec #12, seam 2:
//! the `mm-engine` facade on a raw Kit Shape and Kit Params). No expected value exists for a
//! generated kit, so each test changes the kit one way and asserts how E must move. A
//! relation runs only on kits whose content kinds declare it ([`relations`]).
//!
//! Below them, worked kits the catalogue excludes, each showing a relation it would break,
//! and a table of what each kind declares. A catalogue that declares less only skips kits,
//! so only the table catches it.
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use Relation::{
    AcPlusOne, EnableOfferedAttack, EnableRider, ExtraRound, ExtraSlot, MoreRiderDamage,
    ShortRestRefresh, SustainedIsOneRound, ToHitPlusOne,
};
use mm_core::RulingSet;
use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, Refresh};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, LaneResult, Mode,
    OutcomeDamage, RiderParams, RiderShape, RowParams, RowShape, SlotShape,
};
use mm_testkit::evaluation::{ENGINES, on_each_engine};
use mm_testkit::fixtures;
use mm_testkit::relations::{self, Relation};
use mm_testkit::strategy::{self, Sizes};
use mm_testkit::test_rules::TestRules;
use mm_testkit::tolerance::{self, assert_at_least, assert_close};
use proptest::prelude::*;
use proptest::test_runner::{TestError, TestRunner};

fn n(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).expect("not zero")
}

/// The assumptions: a Nova of `nova_rounds`, and a day of two encounters of two rounds
/// each with a short rest between them. Relations compare every lane, so the target is
/// moot.
fn assumptions(nova_rounds: u32) -> AssumptionSet {
    AssumptionSet {
        nova_rounds: n(nova_rounds),
        adventuring_day: AdventuringDayModel::new(n(2), n(2), vec![n(1)]).expect("a day"),
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: NonZeroU32::MIN,
        })
    }
}

/// Nova lanes of `kit` over `rounds` rounds, on `engine`.
fn nova(engine: Engine, kit: &CombatKit, rounds: u32) -> Vec<LaneResult> {
    mm_engine::evaluate(kit, &assumptions(rounds), Mode::Nova, engine)
        .nova
        .expect("Nova mode")
        .lanes
}

/// Sustained lanes of `kit` over the day of [`assumptions`], on `engine`.
fn sustained(engine: Engine, kit: &CombatKit) -> Vec<LaneResult> {
    mm_engine::evaluate(kit, &assumptions(1), Mode::Sustained, engine)
        .sustained
        .expect("Sustained mode")
        .lanes
}

/// `kit` with one more to-hit on every row.
fn one_more_to_hit(kit: &CombatKit) -> CombatKit {
    let mut sharper = kit.clone();
    for row in &mut sharper.params.rows {
        row.to_hit += 1;
    }
    sharper
}

/// Asserts that E (per round, over the same rounds) of `more` is at least that of `less` at
/// every lane.
fn assert_never_lower(what: &str, more: &[LaneResult], less: &[LaneResult]) {
    for (more, less) in more.iter().zip(less) {
        assert_at_least(&format!("{what}, AC {}", more.ac), more.dpr, less.dpr);
    }
}

/// Asserts premises 2 and 3 of [`relations`]' module doc on `kit`: every row and rider deals
/// at least as much on a crit as on a hit, in E, and the kit has one Attack-action row.
fn assert_catalogue_premises(what: &str, kit: &CombatKit) {
    for (row, params) in kit.params.rows.iter().enumerate() {
        assert_at_least(
            &format!("{what}, row {row}: E on a crit"),
            params.crit.mean(),
            params.hit.mean(),
        );
    }
    for (rider, params) in kit.params.riders.iter().enumerate() {
        for (entry, damage) in params.by_level.iter().enumerate() {
            assert_at_least(
                &format!("{what}, rider {rider}, entry {entry}: E on a crit"),
                damage.crit.mean(),
                damage.hit.mean(),
            );
        }
    }
    let attack_action_rows = kit
        .shape
        .rows
        .iter()
        .filter(|row| row.source == AttackSource::AttackAction)
        .count();
    assert_eq!(attack_action_rows, 1, "{what}: Attack-action rows");
}

#[test]
fn compiled_fixture_kits_have_the_properties_the_catalogue_rests_on() {
    for build in fixtures::builds() {
        assert_catalogue_premises(&build, &fixtures::kit(&build));
    }
    for build in fixtures::builds_under::<TestRules>() {
        let kit = fixtures::kit_under::<TestRules>(&build);
        assert_catalogue_premises(&format!("{build} under TestRules"), &kit);
    }
}

proptest! {
    #[test]
    fn one_more_to_hit_equals_one_less_ac_bit_for_bit(kit in strategy::kits()) {
        let sharper = one_more_to_hit(&kit);
        for engine in ENGINES {
            let before = nova(engine, &kit, 2);
            let after = nova(engine, &sharper, 2);
            // Lane `i` is AC 10 + i: AC `a` with one more to-hit is AC `a − 1` without it.
            for (lower, higher) in before.iter().zip(&after[1..]) {
                let at = format!("on {engine:?} at AC {}", higher.ac);
                prop_assert_eq!(higher.dpr.to_bits(), lower.dpr.to_bits(), "E {}", at);
                prop_assert_eq!(higher.sd.to_bits(), lower.sd.to_bits(), "SD {}", at);
                prop_assert_eq!(&higher.kill, &lower.kill, "kill odds {}", at);
                prop_assert_eq!(higher.band, lower.band, "band {}", at);
            }
        }
    }

    #[test]
    fn one_more_ac_never_raises_e(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
        on_each_engine(|engine| {
            let lanes = nova(engine, &kit, 2);
            for (lower, higher) in lanes.iter().zip(&lanes[1..]) {
                assert_at_least(&format!("E at AC {}", lower.ac), lower.dpr, higher.dpr);
            }
        });
    }

    #[test]
    fn one_more_to_hit_never_lowers_e(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ToHitPlusOne));
        let sharper = one_more_to_hit(&kit);
        on_each_engine(|engine| {
            assert_never_lower(
                "one more to-hit",
                &nova(engine, &sharper, 2),
                &nova(engine, &kit, 2),
            );
        });
    }

    #[test]
    fn one_more_slot_of_any_level_never_lowers_optimal_e(
        kit in strategy::kits_of(Sizes { slot_levels: 1..=2, ..Sizes::default() }),
        level in any::<prop::sample::Index>(),
    ) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ExtraSlot));
        let mut more = kit.clone();
        let per_level = &mut more.shape.slots.per_level;
        let level = level.index(per_level.len());
        per_level[level] += 1;
        on_each_engine(|engine| {
            assert_never_lower("one more slot", &nova(engine, &more, 2), &nova(engine, &kit, 2));
        });
    }

    #[test]
    fn one_more_round_never_lowers_optimal_e(kit in strategy::kits(), rounds in 1..=2_u32) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ExtraRound));
        // DPR is the total over the horizon per round, so compare totals.
        on_each_engine(|engine| {
            let shorter = nova(engine, &kit, rounds);
            let longer = nova(engine, &kit, rounds + 1);
            for (longer, shorter) in longer.iter().zip(&shorter) {
                assert_at_least(
                    &format!("one more round, AC {}", longer.ac),
                    longer.dpr * f64::from(rounds + 1),
                    shorter.dpr * f64::from(rounds),
                );
            }
        });
    }

    #[test]
    fn more_rider_damage_never_lowers_optimal_e(
        kit in strategy::kits_of(Sizes { riders: 1..=2, ..Sizes::default() }),
        rider in any::<prop::sample::Index>(),
        extra in 1..=3_i32,
    ) {
        let rider = rider.index(kit.shape.riders.len());
        prop_assume!(relations::of_rider(&kit.shape.riders[rider]).contains(&Relation::MoreRiderDamage));
        let mut more = kit.clone();
        for damage in &mut more.params.riders[rider].by_level {
            for pmf in [&mut damage.miss, &mut damage.hit, &mut damage.crit] {
                *pmf = pmf.shift(extra);
            }
        }
        on_each_engine(|engine| {
            assert_never_lower(
                "more rider damage",
                &nova(engine, &more, 2),
                &nova(engine, &kit, 2),
            );
        });
    }

    #[test]
    fn enabling_a_rider_on_a_row_never_lowers_optimal_e(
        kit in strategy::kits_of(Sizes { riders: 1..=2, ..Sizes::default() }),
        rider in any::<prop::sample::Index>(),
        row in any::<prop::sample::Index>(),
    ) {
        // Pick among the riders that declare it, so few kits are discarded.
        let declaring: Vec<usize> = (0..kit.shape.riders.len())
            .filter(|&r| relations::of_rider(&kit.shape.riders[r]).contains(&Relation::EnableRider))
            .collect();
        prop_assume!(!declaring.is_empty());
        let rider = declaring[rider.index(declaring.len())];
        let row = row.index(kit.shape.rows.len());
        let index = u8::try_from(rider).expect("a few riders");
        let mut without = kit.clone();
        without.shape.rows[row].riders.retain(|&r| r != index);
        let mut with = without.clone();
        with.shape.rows[row].riders.push(index);
        on_each_engine(|engine| {
            assert_never_lower(
                "enabling a rider",
                &nova(engine, &with, 2),
                &nova(engine, &without, 2),
            );
        });
    }

    #[test]
    fn enabling_the_crit_gated_attack_never_lowers_optimal_e(
        kit in strategy::kits_of(Sizes { rows: 2..=2, ..Sizes::default() }),
    ) {
        prop_assume!(relations::of_row(&kit.shape.rows[1]).contains(&Relation::EnableOfferedAttack));
        let mut without = kit.clone();
        without.shape.rows[0].crit_offers = None;
        on_each_engine(|engine| {
            assert_never_lower(
                "enabling the offered attack",
                &nova(engine, &kit, 2),
                &nova(engine, &without, 2),
            );
        });
    }

    #[test]
    fn generated_kits_have_the_properties_the_catalogue_rests_on(kit in strategy::kits()) {
        assert_catalogue_premises("a generated kit", &kit);
    }

    #[test]
    fn slots_back_on_a_short_rest_never_lower_sustained_dpr(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ShortRestRefresh));
        let mut short = kit.clone();
        short.shape.slots.refresh = Refresh::ShortRest;
        let mut long = kit;
        long.shape.slots.refresh = Refresh::LongRest;
        on_each_engine(|engine| {
            assert_never_lower(
                "slots back on a short rest",
                &sustained(engine, &short),
                &sustained(engine, &long),
            );
        });
    }

    #[test]
    fn with_nothing_outlasting_a_turn_sustained_dpr_is_one_round_of_nova(kit in strategy::kits()) {
        // Few generated kits have neither slots nor advantage, so take them away.
        let mut kit = kit;
        kit.shape.slots.per_level.clear();
        for (rider, params) in kit.shape.riders.iter().zip(&mut kit.params.riders) {
            if rider.costs.contains(&Cost::SpellSlot) {
                params.by_level.clear();
            }
        }
        for row in &mut kit.shape.rows {
            row.hit_grants_advantage = false;
        }
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::SustainedIsOneRound));
        on_each_engine(|engine| {
            for (day, round) in sustained(engine, &kit).iter().zip(&nova(engine, &kit, 1)) {
                assert_close(day.dpr, round.dpr);
            }
        });
    }
}

// A relation applies only where the content kind declares it: the kinds the catalogue
// excludes can break it without a bug. Three worked cases, with numbers no generated kit is
// likely to reach. The builders below also serve the worked kits and the table further on.

/// A row with to-hit `to_hit` that crits on a 20 and deals `damage` on a hit or crit.
fn row_params(to_hit: i32, damage: i32) -> RowParams {
    RowParams {
        to_hit,
        crit_on: 20,
        miss: Pmf::point(0),
        hit: Pmf::point(damage),
        crit: Pmf::point(damage),
    }
}

/// A row made by `source`, offering row `crit_offers` on a crit, triggering `riders`.
fn row_shape(
    source: AttackSource,
    crit_offers: Option<u8>,
    riders: Vec<u8>,
    hit_grants_advantage: bool,
) -> RowShape {
    RowShape {
        source,
        crit_offers,
        riders,
        hit_grants_advantage,
    }
}

/// The spell slots `per_level` (entry `level − 1`), one spent a turn, back on a long rest.
fn long_rest_slots(per_level: Vec<u8>) -> SlotShape {
    SlotShape {
        per_level,
        spend_cap_per_turn: 1,
        ordered: true,
        refresh: Refresh::LongRest,
    }
}

/// A mandatory rider on a hit, dealing `hit` on a hit and `crit` on a crit.
fn mandatory(
    limit: Option<Limit>,
    costs: Vec<Cost>,
    hit: i32,
    crit: i32,
) -> (RiderShape, RiderParams) {
    (
        RiderShape {
            on: Stage::AttackHit,
            optional: false,
            limit,
            costs,
        },
        RiderParams {
            by_level: vec![OutcomeDamage {
                miss: Pmf::point(0),
                hit: Pmf::point(hit),
                crit: Pmf::point(crit),
            }],
        },
    )
}

fn kit(
    attacks_per_action: u8,
    rows: Vec<(RowShape, RowParams)>,
    rider: (RiderShape, RiderParams),
) -> CombatKit {
    kit_with(attacks_per_action, rows, vec![rider], SlotShape::default())
}

fn kit_with(
    attacks_per_action: u8,
    rows: Vec<(RowShape, RowParams)>,
    riders: Vec<(RiderShape, RiderParams)>,
    slots: SlotShape,
) -> CombatKit {
    let (row_shapes, row_params) = rows.into_iter().unzip();
    let (rider_shapes, rider_params) = riders.into_iter().unzip();
    CombatKit {
        shape: KitShape {
            attacks_per_action,
            rows: row_shapes,
            riders: rider_shapes,
            slots,
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: row_params,
            riders: rider_params,
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

#[test]
fn a_mandatory_once_per_turn_rider_can_make_one_more_ac_raise_e() {
    on_each_engine(|engine| {
        // One round of two attacks with to-hit +0 that deal nothing, and a rider that must take
        // the first hit and deals 0 on a hit, 100 on a crit. A first-attack hit spends it for 0;
        // a miss keeps it for a second-attack crit. At AC 10 an attack misses 9/20, at AC 11
        // 10/20, and crits 1/20: E = 100 · (1/20 + miss · 1/20) = 7.25, then 7.5.
        let kit = kit(
            2,
            vec![(
                row_shape(AttackSource::AttackAction, None, vec![0], false),
                row_params(0, 0),
            )],
            mandatory(Some(Limit::OncePerTurn), Vec::new(), 0, 100),
        );
        assert!(!relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
        let lanes = nova(engine, &kit, 1);
        assert_close(lanes[0].dpr, 7.25);
        assert_close(lanes[1].dpr, 7.5);
    });
}

#[test]
fn a_mandatory_hit_rider_that_costs_a_bonus_action_can_make_one_more_ac_raise_e() {
    on_each_engine(|engine| {
        // The once-per-turn kit above with a Bonus Action in place of the limit: there is one
        // Bonus Action a turn, so the rider still applies at most once. A crit is a hit, so
        // the rider takes the first hit or crit; a first-attack hit spends the Bonus Action
        // for 0, and a miss keeps it for a second-attack crit. The same numbers: 7.25, then
        // 7.5.
        let kit = kit(
            2,
            vec![(
                row_shape(AttackSource::AttackAction, None, vec![0], false),
                row_params(0, 0),
            )],
            mandatory(None, vec![Cost::BonusAction], 0, 100),
        );
        assert!(!relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
        let lanes = nova(engine, &kit, 1);
        assert_close(lanes[0].dpr, 7.25);
        assert_close(lanes[1].dpr, 7.5);
    });
}

#[test]
fn enabling_a_mandatory_rider_that_costs_a_bonus_action_can_lower_e() {
    on_each_engine(|engine| {
        // One attack that misses only on a 1 and deals nothing; a crit offers a Bonus Action
        // attack that deals 100 unless it rolls a 1: 1/20 · 19/20 · 100 = 4.75. A rider that
        // must take every hit and spends the Bonus Action, dealing nothing, takes that attack
        // away: 0.
        let without = |riders| {
            kit(
                1,
                vec![
                    (
                        row_shape(AttackSource::AttackAction, Some(1), riders, false),
                        row_params(100, 0),
                    ),
                    (
                        row_shape(AttackSource::BonusActionAfterCrit, None, Vec::new(), false),
                        row_params(100, 100),
                    ),
                ],
                mandatory(None, vec![Cost::BonusAction], 0, 0),
            )
        };
        let with = without(vec![0]);
        assert!(!relations::of_rider(&with.shape.riders[0]).contains(&Relation::EnableRider));
        assert_close(nova(engine, &without(Vec::new()), 1)[0].dpr, 4.75);
        assert_close(nova(engine, &with, 1)[0].dpr, 0.0);
    });
}

#[test]
fn a_failing_relation_shrinks_to_a_minimal_kit() {
    on_each_engine(|engine| {
        // One more AC, run on every kit whether its kinds declare it or not, fails; proptest
        // shrinks the kit it fails on to one the catalogue excludes, with one row, one rider,
        // one attack and no slots.
        let mut runner = TestRunner::deterministic();
        let result = runner.run(&strategy::kits(), |kit| {
            let lanes = nova(engine, &kit, 2);
            for (lower, higher) in lanes.iter().zip(&lanes[1..]) {
                prop_assert!(
                    tolerance::at_least(lower.dpr, higher.dpr),
                    "E at AC {} rises",
                    higher.ac
                );
            }
            Ok(())
        });
        let Err(TestError::Fail(_, kit)) = result else {
            panic!("one more AC held on every kit: {result:?}");
        };
        assert!(!relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
        assert_eq!(kit.shape.attacks_per_action, 1);
        assert_eq!(kit.shape.rows.len(), 1);
        assert_eq!(kit.shape.riders.len(), 1);
        assert_eq!(kit.shape.slots.per_level, Vec::<u8>::new());
    });
}

// What outlasts a turn makes the rounds of a day unlike one another, which is why the
// catalogue excludes slots and advantage-on-hit from `SustainedIsOneRound`. Two worked
// kits where Sustained DPR and one-round Nova DPR differ. Each row has a to-hit no AC
// resists, so at every lane it misses only on a natural 1 (1/20, or 1/400 with
// advantage), and deals the same on a crit as on a hit.

/// An optional rider on a hit that spends a level-1 spell slot to deal `damage`.
fn slot_rider(damage: i32) -> (RiderShape, RiderParams) {
    (
        RiderShape {
            on: Stage::AttackHit,
            optional: true,
            limit: None,
            costs: vec![Cost::SpellSlot],
        },
        RiderParams {
            by_level: vec![OutcomeDamage {
                miss: Pmf::point(0),
                hit: Pmf::point(damage),
                crit: Pmf::point(damage),
            }],
        },
    )
}

#[test]
fn a_slot_that_outlasts_a_turn_makes_sustained_dpr_differ_from_one_round() {
    on_each_engine(|engine| {
        // One attack a round dealing nothing, and one level-1 slot for the day that a hit may
        // spend for 20. One round of Nova spends it on a hit: E = 20 · 19/20 = 19. The day of
        // [`assumptions`] has 4 rounds and the slot waits for a long rest, so the first hit
        // spends it, lost only if all 4 rounds miss: E = 20 · (1 − 20⁻⁴) / 4 = 4.99996875.
        let kit = kit_with(
            1,
            vec![(
                row_shape(AttackSource::AttackAction, None, vec![0], false),
                row_params(100, 0),
            )],
            vec![slot_rider(20)],
            long_rest_slots(vec![1]),
        );
        assert!(!relations::of_kit(&kit.shape).contains(&Relation::SustainedIsOneRound));
        for (day, round) in sustained(engine, &kit).iter().zip(&nova(engine, &kit, 1)) {
            assert_close(round.dpr, 19.0);
            assert_close(day.dpr, 4.999_968_75);
        }
    });
}

#[test]
fn advantage_that_outlasts_a_turn_makes_sustained_dpr_differ_from_one_round() {
    on_each_engine(|engine| {
        // One attack a round dealing 20, whose hit grants advantage on the next attack roll.
        // One round of Nova has no advantage: E = 20 · 19/20 = 19. Each encounter of the day
        // has 2 rounds, and round 2 has advantage if round 1 hit: it hits
        // 19/20 · 399/400 + 1/20 · 19/20 = 7961/8000, so E = 19.9025. Advantage lapses at the
        // end of an encounter, so each encounter averages (19 + 19.9025) / 2 = 19.45125.
        let row = row_shape(AttackSource::AttackAction, None, Vec::new(), true);
        let kit = kit_with(
            1,
            vec![(row, row_params(100, 20))],
            Vec::new(),
            SlotShape::default(),
        );
        assert!(!relations::of_kit(&kit.shape).contains(&Relation::SustainedIsOneRound));
        for (day, round) in sustained(engine, &kit).iter().zip(&nova(engine, &kit, 1)) {
            assert_close(round.dpr, 19.0);
            assert_close(day.dpr, 19.45125);
        }
    });
}

// The catalogue's declarations, kind by kind (the table the relations above are gated
// on). A catalogue that declares less only skips kits, so no relation test notices; these
// pin each declaration directly. Every expected list is written out from the reasoning
// in `mm_testkit::relations`' module doc, not computed from the catalogue, and compared
// as a set: the catalogue promises no order.

/// Asserts that `declared` holds exactly the relations of `expected`, in any order.
fn assert_declares(what: &str, declared: &[Relation], expected: &[Relation]) {
    for relation in expected {
        assert!(
            declared.contains(relation),
            "{what}: missing {relation:?} in {declared:?}"
        );
    }
    for relation in declared {
        assert!(
            expected.contains(relation),
            "{what}: extra {relation:?} in {declared:?}"
        );
    }
    assert_eq!(
        declared.len(),
        expected.len(),
        "{what}: duplicates in {declared:?}"
    );
}

/// The kit-wide relations, written out.
const ALL_KIT_WIDE: [Relation; 6] = [
    AcPlusOne,
    ToHitPlusOne,
    ExtraSlot,
    ExtraRound,
    ShortRestRefresh,
    SustainedIsOneRound,
];

/// The kit-wide relations but [`SustainedIsOneRound`], for a kind that outlasts a turn.
const OUTLASTS_A_TURN: [Relation; 5] = [
    AcPlusOne,
    ToHitPlusOne,
    ExtraSlot,
    ExtraRound,
    ShortRestRefresh,
];

/// The rider kinds the rider table crosses with each [`Stage`], by what limits and costs
/// them.
fn rider_kinds(on: Stage) -> [(&'static str, RiderShape); 8] {
    let rider = |optional, limit, costs| RiderShape {
        on,
        optional,
        limit,
        costs,
    };
    let once = Some(Limit::OncePerTurn);
    [
        ("optional", rider(true, None, vec![])),
        (
            "optional, limited, costly",
            rider(true, once, vec![Cost::SpellSlot]),
        ),
        ("mandatory, free", rider(false, None, vec![])),
        ("mandatory, limited", rider(false, once, vec![])),
        (
            "mandatory, costs a Bonus Action",
            rider(false, None, vec![Cost::BonusAction]),
        ),
        (
            "mandatory, limited, costs a Bonus Action",
            rider(false, once, vec![Cost::BonusAction]),
        ),
        (
            "mandatory, costs a slot",
            rider(false, None, vec![Cost::SpellSlot]),
        ),
        (
            "mandatory, limited, costs a slot",
            rider(false, once, vec![Cost::SpellSlot]),
        ),
    ]
}

#[test]
fn each_rider_declares_what_its_rules_guarantee() {
    // Module doc, "Riders": every rider declares the relations no roll or AC enters, and
    // more of its own damage. It declares a better roll never worse (`AcPlusOne`, `ToHitPlusOne`)
    // unless a miss triggers it (it pays for missing), or it is mandatory, triggered by a
    // hit, and costly or limited (it must take the first hit). A mandatory crit rider
    // declares it: if limited, it pays the same on any crit; if costly, the crit can pay
    // now for whatever a hit or miss would keep the Bonus Action for, for as much. Enabling it is
    // never worse unless it is mandatory and limited or costly. A rider that costs a slot
    // is never forced, so declares as an optional one does, and an optional rider declares
    // all a rider of its stage can.
    const ALWAYS: [Relation; 5] = [
        ExtraSlot,
        ExtraRound,
        ShortRestRefresh,
        SustainedIsOneRound,
        MoreRiderDamage,
    ];
    let with = |extra: &[Relation]| [&ALWAYS[..], extra].concat();
    let all = with(&[AcPlusOne, ToHitPlusOne, EnableRider]);
    let enable = with(&[EnableRider]);
    let only_always = with(&[]);
    let better_roll = with(&[AcPlusOne, ToHitPlusOne]);
    // In the order of `rider_kinds`.
    let table = [
        (
            Stage::AttackMiss,
            [
                &enable,
                &enable,
                &enable,
                &only_always,
                &only_always,
                &only_always,
                &enable,
                &enable,
            ],
        ),
        (
            Stage::AttackHit,
            [
                &all,
                &all,
                &all,
                &only_always,
                &only_always,
                &only_always,
                &all,
                &all,
            ],
        ),
        (
            Stage::AttackCrit,
            [
                &all,
                &all,
                &all,
                &better_roll,
                &better_roll,
                &better_roll,
                &all,
                &all,
            ],
        ),
    ];
    for (on, expected) in table {
        for ((kind, rider), expected) in rider_kinds(on).iter().zip(expected) {
            let what = format!("{on:?}, {kind}");
            assert_declares(&what, &relations::of_rider(rider), expected);
        }
    }
}

#[test]
fn each_row_declares_what_its_rules_guarantee() {
    // Module doc, "Rows": a row declares every kit-wide relation, except that one whose
    // hit grants advantage does not declare `SustainedIsOneRound`; a crit-gated Bonus
    // Action row also declares that enabling it is never worse.
    let row =
        |source, hit_grants_advantage| row_shape(source, None, Vec::new(), hit_grants_advantage);
    let offered = [&ALL_KIT_WIDE[..], &[EnableOfferedAttack]].concat();
    let offered_with_advantage = [&OUTLASTS_A_TURN[..], &[EnableOfferedAttack]].concat();
    let cases = [
        (
            "Attack action",
            row(AttackSource::AttackAction, false),
            ALL_KIT_WIDE.to_vec(),
        ),
        (
            "advantage on a hit",
            row(AttackSource::AttackAction, true),
            OUTLASTS_A_TURN.to_vec(),
        ),
        (
            "Bonus Action after a crit",
            row(AttackSource::BonusActionAfterCrit, false),
            offered,
        ),
        (
            "Bonus Action after a crit, advantage on a hit",
            row(AttackSource::BonusActionAfterCrit, true),
            offered_with_advantage,
        ),
    ];
    for (what, row, expected) in &cases {
        assert_declares(what, &relations::of_row(row), expected);
    }
}

#[test]
fn spell_slots_declare_what_their_rules_guarantee() {
    // Module doc, "The spell-slot resource": the slots declare every kit-wide relation,
    // but outlast a turn, and so do not declare `SustainedIsOneRound`, if there are any.
    let cases = [
        ("no levels", long_rest_slots(vec![]), ALL_KIT_WIDE.to_vec()),
        (
            "every level empty",
            long_rest_slots(vec![0, 0]),
            ALL_KIT_WIDE.to_vec(),
        ),
        (
            "one slot",
            long_rest_slots(vec![1]),
            OUTLASTS_A_TURN.to_vec(),
        ),
        (
            "an empty level and a slot",
            long_rest_slots(vec![0, 1]),
            OUTLASTS_A_TURN.to_vec(),
        ),
    ];
    for (what, slots, expected) in &cases {
        assert_declares(what, &relations::of_slots(slots), expected);
    }
}

#[test]
fn a_kit_declares_what_every_kind_in_it_declares() {
    // Module doc, last paragraph: a kit-wide relation runs only if every row, every rider
    // some row triggers and the slots declare it. A rider no row triggers is never applied.
    let row = |riders, hit_grants_advantage| {
        row_shape(
            AttackSource::AttackAction,
            None,
            riders,
            hit_grants_advantage,
        )
    };
    let shape = |rows, slots| KitShape {
        attacks_per_action: 1,
        rows,
        // A mandatory once-per-turn rider on a hit: it excludes AC + 1 and to-hit + 1.
        riders: vec![mandatory(Some(Limit::OncePerTurn), Vec::new(), 0, 0).0],
        slots,
        rulings: RulingSet::default(),
        horizons: Horizons::default(),
    };
    let cases = [
        (
            "rider untriggered",
            shape(vec![row(vec![], false)], SlotShape::default()),
            ALL_KIT_WIDE.to_vec(),
        ),
        (
            "rider triggered",
            shape(vec![row(vec![0], false)], SlotShape::default()),
            vec![ExtraSlot, ExtraRound, ShortRestRefresh, SustainedIsOneRound],
        ),
        (
            "one row of two with advantage",
            shape(
                vec![row(vec![], false), row(vec![], true)],
                SlotShape::default(),
            ),
            OUTLASTS_A_TURN.to_vec(),
        ),
        (
            "slots",
            shape(vec![row(vec![], false)], long_rest_slots(vec![1])),
            OUTLASTS_A_TURN.to_vec(),
        ),
    ];
    for (what, shape, expected) in &cases {
        assert_declares(what, &relations::of_kit(shape), expected);
    }
}
