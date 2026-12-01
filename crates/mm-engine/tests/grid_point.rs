//! Kit Params at each Encounter grid point (spec #89, S4; #102): the advantage state every
//! attack roll starts from, combined with the advantage a hit grants, and the target's
//! resistance, which halves each damage term (`mm_engine::KitParams`'s module doc). Each
//! expected value is worked by hand below, as an exact fraction; each test runs on both
//! engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use mm_core::{AdvantageState, AssumptionSet, EncounterProfile, Resistance, RulingSet};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, Mode, RowParams,
    RowShape, SlotShape,
};
use mm_testkit::evaluation::{lane, on_each_engine};
use mm_testkit::tolerance::assert_close;
use mm_testkit::{fixtures, monte_carlo, tolerance};

/// The grid points besides AC: each advantage state, without and with resistance.
const POINTS: [(AdvantageState, Resistance); 6] = [
    (AdvantageState::Disadvantage, Resistance::Off),
    (AdvantageState::Normal, Resistance::Off),
    (AdvantageState::Advantage, Resistance::Off),
    (AdvantageState::Disadvantage, Resistance::On),
    (AdvantageState::Normal, Resistance::On),
    (AdvantageState::Advantage, Resistance::On),
];

/// `attacks` Attack-action attacks a turn with one row at +5: d8 + 3 on a hit, 2d8 + 3 on
/// a crit, and a hit that grants advantage on the next roll if `grants`.
fn kit(attacks: u8, grants: bool) -> CombatKit {
    let d8 = Pmf::die(8);
    CombatKit {
        shape: KitShape {
            attacks_per_action: attacks,
            rows: vec![RowShape {
                source: AttackSource::AttackAction,
                crit_offers: None,
                riders: Vec::new(),
                hit_grants_advantage: grants,
            }],
            riders: Vec::new(),
            slots: SlotShape::default(),
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![RowParams {
                to_hit: 5,
                crit_on: 20,
                miss: Pmf::point(0),
                hit: d8.shift(3),
                crit: d8.sum_of(2).shift(3),
            }],
            riders: Vec::new(),
            rulings: RulingSet::default(),
            advantage: AdvantageState::Normal,
            resistance: Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// E over a Nova of one round at AC 15, on `engine`.
fn one_round_e(kit: &CombatKit, engine: Engine) -> f64 {
    let assumptions = AssumptionSet {
        nova_rounds: NonZeroU32::MIN,
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 15,
            target_hp: NonZeroU32::MIN,
        })
    };
    let nova = mm_engine::evaluate(kit, &assumptions, Mode::Nova, engine)
        .nova
        .expect("Nova mode");
    lane(&nova.lanes, 15).dpr
}

// At +5 against AC 15 a d20 hits on 10 to 19 and crits on 20. Rolled once, it misses 9/20,
// hits 10/20 and crits 1/20; with advantage (the higher of two) it misses 81/400 and crits
// 39/400; with disadvantage (the lower of two) it crits 1/400 and hits 11² − 1 = 120/400.
// The hit deals d8 + 3 (mean 15/2), the crit 2d8 + 3 (mean 12). Resisted, each total is
// halved and rounded down: d8 + 3 gives 2, 2, 3, 3, 4, 4, 5, 5 (mean 7/2), and 2d8 + 3
// gives a mean of 23/4.

#[test]
fn one_attack_at_each_grid_point_is_its_odds_times_its_halved_or_whole_damage() {
    // E = P(hit)·E[hit] + P(crit)·E[crit] at each point.
    let expected = [
        57.0 / 25.0,     // dis: 120/400 · 15/2 + 1/400 · 12
        87.0 / 20.0,     // none: 10/20 · 15/2 + 1/20 · 12
        321.0 / 50.0,    // adv: 280/400 · 15/2 + 39/400 · 12
        1703.0 / 1600.0, // dis, resisted: 120/400 · 7/2 + 1/400 · 23/4
        163.0 / 80.0,    // none, resisted: 10/20 · 7/2 + 1/20 · 23/4
        4817.0 / 1600.0, // adv, resisted: 280/400 · 7/2 + 39/400 · 23/4
    ];
    let base = kit(1, false);
    on_each_engine(|engine| {
        for ((advantage, resistance), want) in POINTS.into_iter().zip(expected) {
            assert_close(one_round_e(&base.at(advantage, resistance), engine), want);
        }
    });
}

#[test]
fn advantage_a_hit_grants_cancels_disadvantage_and_adds_nothing_to_advantage() {
    // Two attacks, the first hit granting advantage on the second: E = E₁ + P(first
    // connects)·E₂(granted mode) + P(first misses)·E₂(baseline). The granted mode is
    // advantage from none, none from disadvantage (they cancel), and advantage from
    // advantage, so with advantage it is twice one attack.
    let expected = [
        207_447.0 / 40_000.0,    // dis: 57/25 + 121/400 · 87/20 + 279/400 · 57/25
        19_677.0 / 2_000.0,      // none: 87/20 + 11/20 · 321/50 + 9/20 · 87/20
        321.0 / 25.0,            // adv: 2 · 321/50
        1_550_797.0 / 640_000.0, // dis, resisted
        147_527.0 / 32_000.0,    // none, resisted
        4_817.0 / 800.0,         // adv, resisted: 2 · 4817/1600
    ];
    let base = kit(2, true);
    on_each_engine(|engine| {
        for ((advantage, resistance), want) in POINTS.into_iter().zip(expected) {
            assert_close(one_round_e(&base.at(advantage, resistance), engine), want);
        }
    });
}

#[test]
fn each_grid_point_has_its_own_params_fp_and_shares_the_shape() {
    let kit = fixtures::kit("crusader-5");
    let fps: std::collections::BTreeSet<String> = POINTS
        .iter()
        .map(|&(advantage, resistance)| kit.params.at(advantage, resistance).fp().to_string())
        .collect();
    assert_eq!(fps.len(), POINTS.len());
    assert_eq!(
        kit.params.at(AdvantageState::Normal, Resistance::Off),
        kit.params,
        "compile gives the point of no advantage and no resistance"
    );
}

#[test]
#[should_panic(expected = "cannot be moved to no resistance")]
fn resisted_params_cannot_be_unhalved() {
    let resisted = kit(1, false)
        .params
        .at(AdvantageState::Normal, Resistance::On);
    let _ = resisted.at(AdvantageState::Normal, Resistance::Off);
}

#[test]
fn the_monte_carlo_mean_and_sd_agree_with_evaluate_off_the_default_grid_point() {
    // The fixture Builds with a hit that grants advantage or a rider, at the two points
    // furthest from the default: disadvantage with resistance, and advantage.
    let points = [
        (AdvantageState::Disadvantage, Resistance::On),
        (AdvantageState::Advantage, Resistance::Off),
    ];
    let ac = 17;
    for build in ["crusader-5", "warrior-5"] {
        let compiled = fixtures::kit(build);
        let assumptions = AssumptionSet::against(EncounterProfile {
            target_ac: ac,
            target_hp: NonZeroU32::MIN,
        });
        let day = assumptions.adventuring_day.clone();
        for (advantage, resistance) in points {
            let kit = compiled.at(advantage, resistance);
            let exploration = mm_engine::explore(&kit, &day);
            let sampled = monte_carlo::sample(&kit, &day, &exploration, ac, 200_000, 0x5EED);
            on_each_engine(|engine| {
                let sustained = mm_engine::evaluate(&kit, &assumptions, Mode::Sustained, engine)
                    .sustained
                    .expect("Sustained mode");
                let lane = lane(&sustained.lanes, ac);
                let rounds = f64::from(sustained.rounds);
                tolerance::assert_agrees_with_monte_carlo(
                    &format!("{build}, {advantage:?}, {resistance:?}, on {engine:?}"),
                    lane.dpr * rounds,
                    lane.sd * rounds,
                    &sampled,
                );
            });
        }
    }
}

#[test]
fn expected_is_evaluates_e_at_every_horizon_root_bit_for_bit() {
    for build in fixtures::builds() {
        let compiled = fixtures::kit(&build);
        for (advantage, resistance) in POINTS {
            let kit = compiled.at(advantage, resistance);
            let mut cache = mm_engine::TapeCache::default();
            let expected = cache.expected(&kit);
            let days = kit.shape.horizons.days();
            assert_eq!(expected.len(), days.len(), "{build}: a value per root");
            // `Horizons::days` lists the Nova horizons of 1, 2, … rounds, then the day.
            let novas = kit.shape.horizons.nova.get();
            for ((rounds, day), by_lane) in (1..).zip(&days).zip(&expected) {
                let assumptions = AssumptionSet {
                    nova_rounds: NonZeroU32::new(rounds.min(novas)).expect("not zero"),
                    ..AssumptionSet::against(EncounterProfile {
                        target_ac: 17,
                        target_hp: NonZeroU32::MIN,
                    })
                };
                let evaluation =
                    mm_engine::evaluate(&kit, &assumptions, Mode::Both, Engine::default());
                let result = if rounds <= novas {
                    evaluation.nova
                } else {
                    evaluation.sustained
                };
                for lane in result.expect("both modes").lanes {
                    assert_eq!(
                        by_lane[lane.ac].to_bits(),
                        lane.dpr.to_bits(),
                        "{build}, {advantage:?}, {resistance:?}, {day:?}, AC {}",
                        lane.ac
                    );
                }
            }
        }
    }
}
