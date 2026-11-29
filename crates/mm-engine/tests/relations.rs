//! The metamorphic relations on generated kits (ADR-0056; research 15 §1; spec #12, seam 2:
//! the `mm-engine` facade on a raw Kit Shape and Kit Params). No expected value exists for a
//! generated kit, so each test changes the kit one way and asserts how E must move. A
//! relation runs only on kits whose content kinds declare it ([`relations`]).

use std::num::NonZeroU32;

use mm_core::RulingSet;
use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, Refresh};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, KitLabels, KitParams, KitShape, LaneResult, Mode, OutcomeDamage,
    RiderParams, RiderShape, RowParams, RowShape, SlotShape,
};
use mm_testkit::relations::{self, Relation};
use mm_testkit::strategy::{self, Sizes};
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

/// Nova lanes of `kit` over `rounds` rounds.
fn nova(kit: &CombatKit, rounds: u32) -> Vec<LaneResult> {
    mm_engine::evaluate(kit, &assumptions(rounds), Mode::Nova)
        .nova
        .expect("Nova mode")
        .lanes
}

/// Sustained lanes of `kit` over the day of [`assumptions`].
fn sustained(kit: &CombatKit) -> Vec<LaneResult> {
    mm_engine::evaluate(kit, &assumptions(1), Mode::Sustained)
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

proptest! {
    #[test]
    fn one_more_to_hit_equals_one_less_ac_bit_for_bit(kit in strategy::kits()) {
        let sharper = one_more_to_hit(&kit);
        let before = nova(&kit, 2);
        let after = nova(&sharper, 2);
        // Lane `i` is AC 10 + i: AC `a` with one more to-hit is AC `a − 1` without it.
        for (lower, higher) in before.iter().zip(&after[1..]) {
            prop_assert_eq!(higher.dpr.to_bits(), lower.dpr.to_bits(), "E at AC {}", higher.ac);
            prop_assert_eq!(higher.sd.to_bits(), lower.sd.to_bits(), "SD at AC {}", higher.ac);
            prop_assert_eq!(&higher.kill, &lower.kill, "kill odds at AC {}", higher.ac);
            prop_assert_eq!(higher.band, lower.band, "band at AC {}", higher.ac);
        }
    }

    #[test]
    fn one_more_ac_never_raises_e(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
        let lanes = nova(&kit, 2);
        for (lower, higher) in lanes.iter().zip(&lanes[1..]) {
            assert_at_least(&format!("E at AC {}", lower.ac), lower.dpr, higher.dpr);
        }
    }

    #[test]
    fn one_more_to_hit_never_lowers_e(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ToHitPlusOne));
        let sharper = one_more_to_hit(&kit);
        assert_never_lower("one more to-hit", &nova(&sharper, 2), &nova(&kit, 2));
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
        assert_never_lower("one more slot", &nova(&more, 2), &nova(&kit, 2));
    }

    #[test]
    fn one_more_round_never_lowers_optimal_e(kit in strategy::kits(), rounds in 1..=2_u32) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ExtraRound));
        // DPR is the total over the horizon per round, so compare totals.
        let shorter = nova(&kit, rounds);
        let longer = nova(&kit, rounds + 1);
        for (longer, shorter) in longer.iter().zip(&shorter) {
            assert_at_least(
                &format!("one more round, AC {}", longer.ac),
                longer.dpr * f64::from(rounds + 1),
                shorter.dpr * f64::from(rounds),
            );
        }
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
        assert_never_lower("more rider damage", &nova(&more, 2), &nova(&kit, 2));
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
        assert_never_lower("enabling a rider", &nova(&with, 2), &nova(&without, 2));
    }

    #[test]
    fn enabling_the_crit_gated_attack_never_lowers_optimal_e(
        kit in strategy::kits_of(Sizes { rows: 2..=2, ..Sizes::default() }),
    ) {
        prop_assume!(relations::of_row(&kit.shape.rows[1]).contains(&Relation::EnableOfferedAttack));
        let mut without = kit.clone();
        without.shape.rows[0].crit_offers = None;
        assert_never_lower("enabling the offered attack", &nova(&kit, 2), &nova(&without, 2));
    }

    #[test]
    fn slots_back_on_a_short_rest_never_lower_sustained_dpr(kit in strategy::kits()) {
        prop_assume!(relations::of_kit(&kit.shape).contains(&Relation::ShortRestRefresh));
        let mut short = kit.clone();
        short.shape.slots.refresh = Refresh::ShortRest;
        let mut long = kit;
        long.shape.slots.refresh = Refresh::LongRest;
        assert_never_lower("slots back on a short rest", &sustained(&short), &sustained(&long));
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
        for (day, round) in sustained(&kit).iter().zip(&nova(&kit, 1)) {
            assert_close(day.dpr, round.dpr);
        }
    }
}

// A relation applies only where the content kind declares it: the kinds the catalogue
// excludes can break it without a bug. Two worked cases, with numbers no generated kit is
// likely to reach.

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

fn row_shape(source: AttackSource, crit_offers: Option<u8>, riders: Vec<u8>) -> RowShape {
    RowShape {
        source,
        crit_offers,
        riders,
        hit_grants_advantage: false,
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
    let (row_shapes, row_params) = rows.into_iter().unzip();
    CombatKit {
        shape: KitShape {
            attacks_per_action,
            rows: row_shapes,
            riders: vec![rider.0],
            slots: SlotShape::default(),
            rulings: RulingSet::default(),
        },
        params: KitParams {
            rows: row_params,
            riders: vec![rider.1],
            rulings: RulingSet::default(),
        },
        labels: KitLabels::default(),
    }
}

#[test]
fn a_mandatory_once_per_turn_rider_can_make_one_more_ac_raise_e() {
    // One round of two attacks with to-hit +0 that deal nothing, and a rider that must take
    // the first hit and deals 0 on a hit, 100 on a crit. A first-attack hit spends it for 0;
    // a miss keeps it for a second-attack crit. At AC 10 an attack misses 9/20, at AC 11
    // 10/20, and crits 1/20: E = 100 · (1/20 + miss · 1/20) = 7.25, then 7.5.
    let kit = kit(
        2,
        vec![(
            row_shape(AttackSource::AttackAction, None, vec![0]),
            row_params(0, 0),
        )],
        mandatory(Some(Limit::OncePerTurn), Vec::new(), 0, 100),
    );
    assert!(!relations::of_kit(&kit.shape).contains(&Relation::AcPlusOne));
    let lanes = nova(&kit, 1);
    assert_close(lanes[0].dpr, 7.25);
    assert_close(lanes[1].dpr, 7.5);
}

#[test]
fn enabling_a_mandatory_rider_that_costs_a_bonus_action_can_lower_e() {
    // One attack that misses only on a 1 and deals nothing; a crit offers a Bonus Action
    // attack that deals 100 unless it rolls a 1: 1/20 · 19/20 · 100 = 4.75. A rider that
    // must take every hit and spends the Bonus Action, dealing nothing, takes that attack
    // away: 0.
    let without = |riders| {
        kit(
            1,
            vec![
                (
                    row_shape(AttackSource::AttackAction, Some(1), riders),
                    row_params(100, 0),
                ),
                (
                    row_shape(AttackSource::BonusActionAfterCrit, None, Vec::new()),
                    row_params(100, 100),
                ),
            ],
            mandatory(None, vec![Cost::BonusAction], 0, 0),
        )
    };
    let with = without(vec![0]);
    assert!(!relations::of_rider(&with.shape.riders[0]).contains(&Relation::EnableRider));
    assert_close(nova(&without(Vec::new()), 1)[0].dpr, 4.75);
    assert_close(nova(&with, 1)[0].dpr, 0.0);
}

#[test]
fn a_failing_relation_shrinks_to_a_minimal_kit() {
    // One more AC, run on every kit whether its kinds declare it or not, fails; proptest
    // shrinks the kit it fails on to one the catalogue excludes, with one row, one rider,
    // one attack and no slots.
    let mut runner = TestRunner::deterministic();
    let result = runner.run(&strategy::kits(), |kit| {
        let lanes = nova(&kit, 2);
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
}
