//! The turn state machine across a turn's end: what [`TurnState::next_turn`] resets and
//! what it carries (spec #12, seam 2: the `mm-engine` facade, driven step by step through
//! `turn::apply`).
//!
//! The evaluations cannot show either rule below: every Policy attacks each turn, and an
//! attack roll sets or clears advantage itself, and `EndTurn` already clears the roll a
//! turn leaves behind (#97's mutation run).

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{Refresh, RulingSet};
use mm_engine::turn::{Illegal, Outcome, Step, TurnState, apply};
use mm_engine::{AttackSource, Horizons, KitShape, RiderShape, RowShape, SlotShape};

const ATTACK: Step = Step::Attack { row: 0 };
const SMITE_1: Step = Step::Rider {
    rider: 0,
    slot: Some(1),
};

/// One Attack-action attack a turn, whose hit grants advantage on the next attack roll
/// and may be smitten with one of two level-1 slots.
fn shape() -> KitShape {
    shape_on(Stage::AttackHit)
}

/// [`shape`], with the smite triggered at `on` instead of on a hit.
fn shape_on(on: Stage) -> KitShape {
    KitShape {
        attacks_per_action: 1,
        rows: vec![RowShape {
            source: AttackSource::AttackAction,
            crit_offers: None,
            riders: vec![0],
            hit_grants_advantage: true,
        }],
        riders: vec![RiderShape {
            on,
            optional: true,
            limit: Some(Limit::OncePerTurn),
            costs: vec![Cost::SpellSlot],
        }],
        slots: SlotShape {
            per_level: vec![2],
            spend_cap_per_turn: 1,
            ordered: true,
            refresh: Refresh::LongRest,
        },
        rulings: RulingSet::default(),
        horizons: Horizons::default(),
    }
}

/// The state after taking `steps` in order from `state`.
fn take(shape: &KitShape, state: TurnState, steps: &[Step]) -> TurnState {
    steps.iter().fold(state, |state, &step| {
        apply(shape, state, step).unwrap_or_else(|illegal| panic!("{step:?}: {illegal}"))
    })
}

#[test]
fn advantage_from_a_hit_lapses_at_the_end_of_the_next_turn_if_no_roll_uses_it() {
    let shape = shape();
    let hit = take(
        &shape,
        TurnState::start(&shape),
        &[ATTACK, Step::Roll(Outcome::Hit), Step::EndTurn],
    );
    let next = hit.next_turn();
    assert!(next.has_advantage(), "the turn after the hit");
    let idle = take(&shape, next, &[Step::EndTurn]);
    assert!(!idle.next_turn().has_advantage(), "two turns after the hit");
}

#[test]
fn the_next_turn_from_a_turn_in_progress_is_the_one_from_that_turn_ended() {
    // `next_turn` resets the turn's own uses whatever state it is given: the pending
    // roll, the roll just resolved, and the riders applied to it.
    let shape = shape();
    let start = TurnState::start(&shape);

    let pending = take(&shape, start, &[ATTACK]);
    assert_eq!(pending.pending_roll(), Some(0));
    let missed = take(&shape, pending, &[Step::Roll(Outcome::Miss), Step::EndTurn]);
    assert_eq!(
        pending.next_turn(),
        missed.next_turn(),
        "from a pending roll"
    );

    let smitten = take(&shape, pending, &[Step::Roll(Outcome::Hit), SMITE_1]);
    assert_eq!(smitten.resolved(), Some((0, Outcome::Hit)));
    let ended = take(&shape, smitten, &[Step::EndTurn]);
    assert_eq!(smitten.next_turn(), ended.next_turn(), "from a smitten hit");
}

#[test]
fn a_rider_triggers_only_on_the_outcomes_of_its_stage() {
    use Outcome::{Crit, Hit, Miss};
    let table: [(Stage, &[Outcome]); 3] = [
        (Stage::AttackHit, &[Hit, Crit]),
        (Stage::AttackCrit, &[Crit]),
        (Stage::AttackMiss, &[Miss]),
    ];
    for (stage, triggers) in table {
        let shape = shape_on(stage);
        let attacked = take(&shape, TurnState::start(&shape), &[ATTACK]);
        for outcome in Outcome::ALL {
            let rolled = take(&shape, attacked, &[Step::Roll(outcome)]);
            let applied = apply(&shape, rolled, SMITE_1).map(|_| ());
            let expected = if triggers.contains(&outcome) {
                Ok(())
            } else {
                Err(Illegal::RiderNotTriggered(0))
            };
            assert_eq!(applied, expected, "{stage:?}, {outcome:?}");
        }
    }
}
