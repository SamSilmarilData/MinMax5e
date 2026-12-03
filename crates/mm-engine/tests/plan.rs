//! The Round 1 Turn Plan under the optimal Policy, and `validate` on hand-written Turn
//! Plans (spec #12, seam 2: the `mm-engine` facade on a raw Kit Shape and Kit Params).
//!
//! The kit is the crusader's in miniature: two Attack-action attacks a turn, a smite that
//! spends the Bonus Action and a slot once per turn, two level-1 slots spent one a turn,
//! and a crit that offers a Bonus Action attack.
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use mm_core::effect::{Cost, Limit, Stage};
use std::num::NonZeroU32;

use mm_core::{AssumptionSet, EncounterProfile, Refresh, RulingSet};
use mm_dice::Pmf;
use mm_engine::turn::{Illegal, Outcome, Step};
use mm_engine::{
    AttackSource, Branch, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, Mode,
    OutcomeDamage, RiderParams, RiderShape, RowParams, RowShape, SlotShape, TurnPlan,
};
use mm_testkit::evaluation::on_each_engine;

const ATTACK: Step = Step::Attack { row: 0 };
const BONUS_ATTACK: Step = Step::Attack { row: 1 };
const SMITE_1: Step = Step::Rider {
    rider: 0,
    slot: Some(1),
};

/// A row that deals `damage` on a hit or crit, and connects on anything but a natural 1.
fn row_params(damage: i32) -> RowParams {
    RowParams {
        to_hit: 100,
        crit_on: 19,
        miss: Pmf::point(0),
        hit: Pmf::point(damage),
        crit: Pmf::point(damage),
    }
}

fn kit() -> CombatKit {
    CombatKit {
        shape: KitShape {
            attacks_per_action: 2,
            rows: vec![
                RowShape {
                    source: AttackSource::AttackAction,
                    crit_offers: Some(1),
                    riders: vec![0],
                    hit_grants_advantage: false,
                },
                RowShape {
                    source: AttackSource::BonusActionAfterCrit,
                    crit_offers: None,
                    riders: vec![0],
                    hit_grants_advantage: false,
                },
            ],
            riders: vec![RiderShape {
                on: Stage::AttackHit,
                optional: true,
                limit: Some(Limit::OncePerTurn),
                costs: vec![Cost::BonusAction, Cost::SpellSlot],
            }],
            slots: SlotShape {
                per_level: vec![2],
                spend_cap_per_turn: 1,
                ordered: true,
                refresh: Refresh::LongRest,
            },
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![row_params(5), row_params(5)],
            riders: vec![RiderParams {
                by_level: vec![OutcomeDamage {
                    miss: Pmf::point(0),
                    hit: Pmf::point(10),
                    crit: Pmf::point(20),
                }],
            }],
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// A plan that takes `steps` in order, one path through the turn.
fn path(steps: &[Step]) -> TurnPlan {
    TurnPlan {
        steps: steps.to_vec(),
        then: Vec::new(),
    }
}

#[test]
fn a_legal_hand_written_plan_validates() {
    // Smite the first hit, attack again, and end the turn whatever the second roll gives.
    let plan = path(&[
        ATTACK,
        Step::Roll(Outcome::Hit),
        SMITE_1,
        ATTACK,
        Step::Roll(Outcome::Miss),
        Step::EndTurn,
    ]);
    assert_eq!(mm_engine::validate(&kit(), &plan), Ok(()));
}

/// The kit with a smite that spends only a slot, with no limit: the spend cap alone stops
/// a second smite in a turn.
fn slot_only_kit() -> CombatKit {
    let mut kit = kit();
    kit.shape.riders[0].costs = vec![Cost::SpellSlot];
    kit.shape.riders[0].limit = None;
    kit
}

#[test]
fn two_slots_in_one_turn_reach_the_spend_cap() {
    let plan = path(&[
        ATTACK,
        Step::Roll(Outcome::Hit),
        SMITE_1,
        ATTACK,
        Step::Roll(Outcome::Hit),
        SMITE_1,
    ]);
    assert_eq!(
        mm_engine::validate(&slot_only_kit(), &plan),
        Err(Illegal::SpendCapReached)
    );
}

#[test]
fn a_smite_after_the_crit_gated_attack_took_the_bonus_action_is_illegal() {
    let plan = path(&[
        ATTACK,
        Step::Roll(Outcome::Crit),
        BONUS_ATTACK,
        Step::Roll(Outcome::Hit),
        SMITE_1,
    ]);
    assert_eq!(
        mm_engine::validate(&kit(), &plan),
        Err(Illegal::BonusActionUsed)
    );
}

#[test]
fn the_bonus_action_attack_without_a_crit_before_it_is_not_offered() {
    let plan = path(&[ATTACK, Step::Roll(Outcome::Hit), BONUS_ATTACK]);
    assert_eq!(mm_engine::validate(&kit(), &plan), Err(Illegal::NotOffered));
}

#[test]
fn an_illegal_step_on_any_branch_is_found() {
    // Legal after a miss or a hit; after a crit, the smite takes the Bonus Action that the
    // offered attack then needs.
    let plan = TurnPlan {
        steps: vec![ATTACK],
        then: vec![
            Branch {
                outcome: Outcome::Miss,
                plan: path(&[Step::EndTurn]),
            },
            Branch {
                outcome: Outcome::Hit,
                plan: path(&[SMITE_1, Step::EndTurn]),
            },
            Branch {
                outcome: Outcome::Crit,
                plan: path(&[SMITE_1, BONUS_ATTACK]),
            },
        ],
    };
    assert_eq!(
        mm_engine::validate(&kit(), &plan),
        Err(Illegal::BonusActionUsed)
    );
}

/// The Round 1 Turn Plan of `kit` in `mode` at AC 16, over one-round encounters, on
/// `engine`.
fn round_1_plan(engine: Engine, kit: &CombatKit, mode: Mode) -> TurnPlan {
    let assumptions = AssumptionSet {
        nova_rounds: NonZeroU32::MIN,
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: NonZeroU32::MIN,
        })
    };
    let evaluation = mm_engine::evaluate(kit, &assumptions, mode, engine);
    let result = match mode {
        Mode::Nova => evaluation.nova,
        Mode::Sustained | Mode::Both => evaluation.sustained,
    };
    result
        .expect("the mode asked for")
        .turn_plan
        .expect("AC 16 has a lane")
}

/// A plan that branches on the roll `steps` leave pending: `miss`, `hit` and `crit`.
fn roll(steps: &[Step], miss: TurnPlan, hit: TurnPlan, crit: TurnPlan) -> TurnPlan {
    TurnPlan {
        steps: steps.to_vec(),
        then: [
            (Outcome::Miss, miss),
            (Outcome::Hit, hit),
            (Outcome::Crit, crit),
        ]
        .into_iter()
        .map(|(outcome, plan)| Branch { outcome, plan })
        .collect(),
    }
}

#[test]
fn the_round_1_plan_holds_the_one_slot_after_a_first_hit_and_spends_it_on_a_crit() {
    on_each_engine(|engine| {
        // One slot, two attacks, no offered attack: smite.rs works the choices by hand. After
        // a first-attack hit, holding the slot (10.5) beats smiting (10); a crit smites (20);
        // the second attack smites whatever connects if the slot is left.
        let mut kit = kit();
        kit.shape.rows[0].crit_offers = None;
        kit.shape.slots.per_level = vec![1];
        let end = || path(&[Step::EndTurn]);
        let smite_and_end = || path(&[SMITE_1, Step::EndTurn]);
        let second = || roll(&[ATTACK], end(), smite_and_end(), smite_and_end());
        let expected = roll(
            &[ATTACK],
            second(),
            second(),
            roll(&[SMITE_1, ATTACK], end(), end(), end()),
        );
        assert_eq!(round_1_plan(engine, &kit, Mode::Nova), expected);
    });
}

#[test]
fn sustained_holds_the_one_slot_on_a_round_1_hit_where_nova_spends_it() {
    on_each_engine(|engine| {
        // One attack a turn and one slot. Over Nova's one round, a hit has nothing to hold the
        // slot for, so it smites. Over the Sustained day of 12 rounds, holding it for a crit
        // in the 11 attacks left is worth more than 10, at least 20 · (1 − (18/20)^11) ≈ 13.7,
        // so a hit holds it and only a crit smites.
        let mut kit = kit();
        kit.shape.attacks_per_action = 1;
        kit.shape.rows[0].crit_offers = None;
        kit.shape.slots.per_level = vec![1];
        let end = || path(&[Step::EndTurn]);
        let smite_and_end = || path(&[SMITE_1, Step::EndTurn]);
        assert_eq!(
            round_1_plan(engine, &kit, Mode::Nova),
            roll(&[ATTACK], end(), smite_and_end(), smite_and_end())
        );
        assert_eq!(
            round_1_plan(engine, &kit, Mode::Sustained),
            roll(&[ATTACK], end(), end(), smite_and_end())
        );
    });
}

#[test]
fn the_plan_evaluate_gives_validates() {
    on_each_engine(|engine| {
        for mode in [Mode::Nova, Mode::Sustained] {
            assert_eq!(
                mm_engine::validate(&kit(), &round_1_plan(engine, &kit(), mode)),
                Ok(())
            );
        }
    });
}

#[test]
fn kit_labels_name_each_row_and_rider_and_fall_back_to_its_index() {
    let labels = KitLabels {
        rows: vec!["two-handed sword".to_owned()],
        riders: vec!["smite".to_owned()],
        ..KitLabels::default()
    };
    assert_eq!(labels.row(0), "two-handed sword");
    assert_eq!(labels.row(1), "row 1");
    assert_eq!(labels.rider(0), "smite");
    assert_eq!(labels.rider(2), "rider 2");
}
