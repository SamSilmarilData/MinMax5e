//! Sustained mode: one MDP across the Adventuring Day Model, with refresh points at its
//! short rests (spec #12, seam 2: the `mm-engine` facade on a raw Kit Shape and Kit
//! Params).
//!
//! Every row here has a to-hit bonus no AC resists and cannot crit, so at any AC lane an
//! attack misses only on a natural 1: 1/20, or 1/400 with advantage. The expected values
//! are worked by hand beside each test.
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, Refresh, RulingSet};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, LaneResult, Mode,
    OutcomeDamage, RiderParams, RiderShape, RowParams, RowShape, SlotShape,
};
use mm_testkit::evaluation::{lane, on_each_engine};
use mm_testkit::tolerance::assert_close;

/// What the smite adds to a hit.
const SMITE: i32 = 10;

/// A row that misses only on a natural 1 and never crits, dealing `damage` on a hit.
fn row_params(damage: i32) -> RowParams {
    RowParams {
        to_hit: 100,
        crit_on: 21,
        miss: Pmf::point(0),
        hit: Pmf::point(damage),
        crit: Pmf::point(damage),
    }
}

fn row_shape(riders: Vec<u8>, hit_grants_advantage: bool) -> RowShape {
    RowShape {
        source: AttackSource::AttackAction,
        crit_offers: None,
        riders,
        hit_grants_advantage,
    }
}

/// One attack a round that deals nothing, and an optional smite on a hit that spends one
/// of `slots` level-1 slots, which come back at `refresh`.
fn smite_kit(slots: u8, refresh: Refresh) -> CombatKit {
    CombatKit {
        shape: KitShape {
            attacks_per_action: 1,
            rows: vec![row_shape(vec![0], false)],
            riders: vec![RiderShape {
                on: Stage::AttackHit,
                optional: true,
                limit: Some(Limit::OncePerTurn),
                costs: vec![Cost::SpellSlot],
            }],
            slots: SlotShape {
                per_level: vec![slots],
                spend_cap_per_turn: 1,
                ordered: true,
                refresh,
            },
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![row_params(0)],
            riders: vec![RiderParams {
                by_level: vec![OutcomeDamage {
                    miss: Pmf::point(0),
                    hit: Pmf::point(SMITE),
                    crit: Pmf::point(SMITE),
                }],
            }],
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// One attack a round dealing 10, whose hit grants advantage on the next attack roll.
fn vex_kit() -> CombatKit {
    CombatKit {
        shape: KitShape {
            attacks_per_action: 1,
            rows: vec![row_shape(Vec::new(), true)],
            riders: Vec::new(),
            slots: SlotShape::default(),
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![row_params(10)],
            riders: Vec::new(),
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// (1/20)ⁿ: the chance that `n` rounds all miss. Multiplied out, as `powi` is banned.
fn one_in_20_to(n: u32) -> f64 {
    (0..n).fold(1.0, |p, _| p / 20.0)
}

fn n(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).expect("not zero")
}

/// The assumptions against a target of `hp` HP at AC 16, with this Adventuring Day Model
/// and a Nova horizon of `nova_rounds`.
fn assumptions(day: AdventuringDayModel, nova_rounds: u32, hp: u32) -> AssumptionSet {
    AssumptionSet {
        adventuring_day: day,
        nova_rounds: n(nova_rounds),
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: n(hp),
        })
    }
}

/// The Sustained lane at AC 16 under the default Adventuring Day Model: 4 encounters of
/// 3 rounds, a short rest after encounter 2.
fn sustained_default(engine: Engine, kit: &CombatKit) -> LaneResult {
    let assumptions = assumptions(AdventuringDayModel::default(), 2, 1);
    let evaluation = mm_engine::evaluate(kit, &assumptions, Mode::Sustained, engine);
    assert!(evaluation.nova.is_none(), "Sustained mode alone");
    let sustained = evaluation.sustained.expect("Sustained mode");
    assert_eq!(sustained.rounds, 12, "the default day is 12 rounds");
    lane(&sustained.lanes, 16).clone()
}

#[test]
fn a_long_rest_slot_is_not_restored_at_the_short_rest() {
    on_each_engine(|engine| {
        // One slot over the whole day. Every hit is worth the same 10, so the first hit
        // smites; it is lost only if all 12 rounds miss: E = 10 · (1 − 20⁻¹²) over 12 rounds.
        let lane = sustained_default(engine, &smite_kit(1, Refresh::LongRest));
        let total = f64::from(SMITE) * (1.0 - one_in_20_to(12));
        assert_close(lane.dpr, total / 12.0);
    });
}

#[test]
fn a_short_rest_slot_is_restored_at_the_short_rest() {
    on_each_engine(|engine| {
        // The slot comes back after encounter 2, so each half of the day (6 rounds) smites
        // its first hit: E = 2 · 10 · (1 − 20⁻⁶) over 12 rounds.
        let lane = sustained_default(engine, &smite_kit(1, Refresh::ShortRest));
        let total = 2.0 * f64::from(SMITE) * (1.0 - one_in_20_to(6));
        assert_close(lane.dpr, total / 12.0);
    });
}

#[test]
fn advantage_from_a_hit_lapses_at_the_end_of_an_encounter() {
    on_each_engine(|engine| {
        // Two rounds against a 10 HP target. In Nova, one encounter, a round-1 hit (19/20)
        // gives round 2 advantage: it hits 399/400, else 19/20. Over a day of two one-round
        // encounters each round hits 19/20, against a fresh target.
        let day = AdventuringDayModel::new(n(2), n(1), Vec::new()).expect("a valid day");
        let evaluation =
            mm_engine::evaluate(&vex_kit(), &assumptions(day, 2, 10), Mode::Both, engine);

        let nova = evaluation.nova.expect("Nova mode");
        let nova = lane(&nova.lanes, 16);
        let round_2_hits = 19.0 / 20.0 * 399.0 / 400.0 + 1.0 / 20.0 * 19.0 / 20.0;
        assert_close(nova.dpr * 2.0, 9.5 + 10.0 * round_2_hits);

        let sustained = evaluation.sustained.expect("Sustained mode");
        let sustained = lane(&sustained.lanes, 16);
        assert_close(sustained.dpr, 9.5);
        // Kill odds are per encounter, each against a fresh 10 HP target: one hit kills.
        assert_eq!(sustained.kill.len(), 2, "one per encounter");
        for kill in &sustained.kill {
            assert_close(kill.time_to_kill[0], 19.0 / 20.0);
            assert_close(kill.kill_probability[0], 19.0 / 20.0);
        }
        // Nova is one encounter of two rounds. One hit kills, so the target survives only
        // two misses (1/400), and the first kill is in round 2 on a miss then a hit
        // (1/20 · 19/20 = 19/400): the second Time-to-kill entry is the difference of the
        // Kill probabilities, not their sum.
        assert_eq!(nova.kill.len(), 1, "Nova is one encounter");
        let kill = &nova.kill[0];
        assert_eq!(kill.kill_probability.len(), 2);
        assert_close(kill.kill_probability[0], 19.0 / 20.0);
        assert_close(kill.kill_probability[1], 399.0 / 400.0);
        assert_close(kill.time_to_kill[0], 19.0 / 20.0);
        assert_close(kill.time_to_kill[1], 19.0 / 400.0);
    });
}
