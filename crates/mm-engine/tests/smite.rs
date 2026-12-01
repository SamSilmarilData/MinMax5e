//! Decide points for an optional smite-like Rider that costs a spell slot (spec #12, seam 2:
//! the `mm-engine` facade on a raw Kit Shape and Kit Params).
//!
//! Every kit here hits on anything but a natural 1 and crits on 19–20, so at any AC lane
//! an attack misses 1/20, hits 17/20 and crits 2/20. The weapon deals nothing; the smite
//! deals 10 on a hit and 20 on a crit. The expected values are worked by hand beside each
//! test.
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AssumptionSet, EncounterProfile, Refresh, RulingSet};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, Mode, OutcomeDamage,
    RiderParams, RiderShape, RowParams, RowShape, SlotShape,
};
use mm_testkit::evaluation::{lane, on_each_engine};
use mm_testkit::tolerance::assert_close;

/// What a smite adds on a hit and on a crit (dice doubled).
const SMITE_HIT: i32 = 10;
const SMITE_CRIT: i32 = 20;

/// The smite: optional, after a hit, with the given costs and limit.
fn smite(costs: Vec<Cost>, limit: Option<Limit>) -> RiderShape {
    RiderShape {
        on: Stage::AttackHit,
        optional: true,
        limit,
        costs,
    }
}

/// The 2024-style smite: a Bonus Action and one slot, once per turn.
fn bonus_action_smite() -> RiderShape {
    smite(
        vec![Cost::BonusAction, Cost::SpellSlot],
        Some(Limit::OncePerTurn),
    )
}

/// A row's numbers: it deals `damage` on a hit or crit.
fn row_params(damage: i32) -> RowParams {
    RowParams {
        to_hit: 100,
        crit_on: 19,
        miss: Pmf::point(0),
        hit: Pmf::point(damage),
        crit: Pmf::point(damage),
    }
}

/// The smite's damage with a level-1 slot.
fn smite_params() -> RiderParams {
    RiderParams {
        by_level: vec![
            OutcomeDamage {
                miss: Pmf::point(0),
                hit: Pmf::point(SMITE_HIT),
                crit: Pmf::point(SMITE_CRIT),
            };
            1
        ],
    }
}

/// A kit of `attacks` Attack-action attacks with the smite and `slots` level-1 slots,
/// spending at most `cap` slots a turn.
fn kit(attacks: u8, rider: RiderShape, slots: u8, cap: u8) -> CombatKit {
    CombatKit {
        shape: KitShape {
            attacks_per_action: attacks,
            rows: vec![RowShape {
                source: AttackSource::AttackAction,
                crit_offers: None,
                riders: vec![0],
                hit_grants_advantage: false,
            }],
            riders: vec![rider],
            slots: SlotShape {
                per_level: vec![slots],
                spend_cap_per_turn: cap,
                ordered: true,
                refresh: Refresh::LongRest,
            },
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![row_params(0)],
            riders: vec![smite_params()],
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// Expected total damage over `rounds` rounds at AC 16, on `engine`.
fn total(engine: Engine, kit: &CombatKit, rounds: u32) -> f64 {
    let assumptions = AssumptionSet {
        nova_rounds: NonZeroU32::new(rounds).expect("rounds"),
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: NonZeroU32::MIN,
        })
    };
    let nova = mm_engine::evaluate(kit, &assumptions, Mode::Nova, engine)
        .nova
        .expect("Nova mode");
    lane(&nova.lanes, 16).dpr * f64::from(rounds)
}

// What one slot is worth if held for one later attack: 17/20 · 10 + 2/20 · 20 = 10.5.

#[test]
fn with_one_slot_a_hit_holds_it_for_a_likely_crit_but_a_crit_spends_it() {
    on_each_engine(|engine| {
        // One round of two attacks, one slot. After a first-attack hit, smiting now gives 10
        // and holding gives 10.5, so the hit holds; a crit smites for 20; a miss holds.
        // E = 17/20 · 10.5 + 2/20 · 20 + 1/20 · 10.5 = 11.45. Smiting every hit would give
        // 17/20 · 10 + 2 + 1/20 · 10.5 = 11.025.
        let kit = kit(2, bonus_action_smite(), 1, 1);
        assert_close(total(engine, &kit, 1), 11.45);
    });
}

#[test]
fn whether_a_hit_smites_depends_on_the_slots_left() {
    on_each_engine(|engine| {
        // Two rounds of one attack each. With one slot, a round-1 hit holds it (10 < 10.5)
        // and a crit spends it: 17/20 · 10.5 + 2/20 · 20 + 1/20 · 10.5 = 11.45. With two
        // slots, every hit and crit smites: 2 · 10.5 = 21.
        assert_close(total(engine, &kit(1, bonus_action_smite(), 1, 1), 2), 11.45);
        assert_close(total(engine, &kit(1, bonus_action_smite(), 2, 1), 2), 21.0);
    });
}

#[test]
fn the_spend_cap_allows_one_slot_a_turn_under_the_one_slot_rule() {
    on_each_engine(|engine| {
        // A smite with no Bonus Action cost and no limit, two slots, one round of two attacks.
        // A cap of 1 allows one smite, as with one slot: 11.45. A cap of 2 lets both attacks
        // smite: 2 · 10.5 = 21.
        let unlimited = || smite(vec![Cost::SpellSlot], None);
        assert_close(total(engine, &kit(2, unlimited(), 2, 1), 1), 11.45);
        assert_close(total(engine, &kit(2, unlimited(), 2, 2), 1), 21.0);
    });
}

#[test]
fn a_once_per_turn_limit_allows_one_application_a_turn() {
    on_each_engine(|engine| {
        // As above with a cap of 2, but once per turn: one smite, 11.45.
        let once = smite(vec![Cost::SpellSlot], Some(Limit::OncePerTurn));
        assert_close(total(engine, &kit(2, once, 2, 2), 1), 11.45);
    });
}

#[test]
fn the_smite_and_the_crit_gated_attack_compete_for_the_bonus_action() {
    on_each_engine(|engine| {
        // One attack and one slot, and a crit offers a Bonus Action attack that deals 30 when
        // it connects (19/20): 28.5 beats the smite's 20, so a crit takes the attack and
        // cannot smite as well; a hit smites for 10.
        // E = 17/20 · 10 + 2/20 · 28.5 = 11.35. Both together would give 13.35.
        let mut kit = kit(1, bonus_action_smite(), 1, 1);
        kit.shape.rows[0].crit_offers = Some(1);
        kit.shape.rows.push(RowShape {
            source: AttackSource::BonusActionAfterCrit,
            crit_offers: None,
            riders: vec![0],
            hit_grants_advantage: false,
        });
        kit.params.rows.push(row_params(30));
        assert_close(total(engine, &kit, 1), 11.35);
    });
}

#[test]
fn a_slot_level_with_more_damage_is_spent_where_it_pays_most() {
    on_each_engine(|engine| {
        // One attack a round over two rounds, one level-1 slot (10 / 20) and one level-2 slot
        // (15 / 30). One slot a turn, so each round spends at most one: each round smites with
        // whichever is left. Round 1 spends the level-2 slot on a hit or crit only if that
        // beats keeping it: hit 15 + 10.5 (level 1 next round) against 10 + 15.75 (level 2
        // next round: 17/20 · 15 + 2/20 · 30) gives 25.5 < 25.75, so a hit spends the level-1
        // slot; a crit: 30 + 10.5 = 40.5 against 20 + 15.75 = 35.75, so a crit spends level 2.
        // A miss keeps both, and round 2 spends the level-2 slot: 15.75.
        // E = 17/20 · 25.75 + 2/20 · 40.5 + 1/20 · 15.75 = 21.8875 + 4.05 + 0.7875 = 26.725.
        let mut kit = kit(1, bonus_action_smite(), 1, 1);
        kit.shape.slots.per_level = vec![1, 1];
        kit.params.riders[0].by_level.push(OutcomeDamage {
            miss: Pmf::point(0),
            hit: Pmf::point(15),
            crit: Pmf::point(30),
        });
        assert_close(total(engine, &kit, 2), 26.725);
    });
}
