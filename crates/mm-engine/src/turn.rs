//! The turn state machine: the single authority on what is legal in a turn (ADR-0012).
//!
//! [`apply`] decides legality; [`legal_steps`] lists the candidate steps `apply` accepts, so
//! the two cannot disagree. The interpreter only follows `legal_steps`, and the oracles in
//! `mm-testkit` replay through `apply`.
//!
//! A turn is a sequence of steps. Taking an attack leaves its roll pending, and the next
//! step is the roll's outcome, a chance step with odds from the Kit Params. Once a roll
//! has resolved, the riders of the Kit Shape that it triggers may be applied to it, each
//! as a step of its own, until the next attack or the end of the turn. A crit that offers
//! a Bonus Action attack offers it for that long too.
//!
//! The state also carries what outlasts a turn: the spell slots left, and advantage a
//! hit has granted on the next attack roll. [`TurnState::next_turn`] starts the next turn
//! from it, and [`TurnState::next_encounter`] the first turn of the next encounter, against
//! a fresh target. [`TurnState::short_rest`] restores what a short rest refreshes, and
//! [`TurnState::clamp_slots`] drops the slots too many for the turns left to spend.

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, Refresh};
use serde::Serialize;

use crate::kit::{AttackSource, KitShape};

/// The highest spell slot level.
pub const MAX_SLOT_LEVEL: usize = 9;

/// The most riders a Kit Shape may apply as steps: the width of the state's rider bits.
pub const MAX_RIDERS: usize = 32;

/// Where a turn stands, with what carries over from earlier turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TurnState {
    action_used: bool,
    bonus_action_used: bool,
    /// Attacks still to make from an Attack action already taken.
    attacks_left: u8,
    /// The attack row whose roll is pending.
    pending: Option<u8>,
    /// The roll that has just resolved, by row and outcome: riders it triggers, and the
    /// attack a crit offers, may be taken until the next attack or the end of the turn.
    resolved: Option<(u8, Outcome)>,
    /// The riders applied to the resolved roll, one bit per rider of the Kit Shape.
    applied: u32,
    /// The riders applied this turn, one bit per rider, for once-per-turn limits.
    used: u32,
    /// Spell slots spent this turn, against the spend cap.
    slots_spent: u8,
    /// Spell slots left at each level: entry `level − 1`.
    slots: [u8; MAX_SLOT_LEVEL],
    advantage: Advantage,
    ended: bool,
}

/// Advantage a hit has granted on the next attack roll, and when it lapses: at the end of
/// the turn after the one it was granted in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Advantage {
    None,
    GrantedThisTurn,
    GrantedLastTurn,
}

/// One step of a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Step {
    /// Make an attack with this row of the Kit Shape.
    Attack {
        row: u8,
    },
    /// The pending attack roll comes up with this outcome.
    Roll(Outcome),
    /// Apply this rider of the Kit Shape to the roll that has just resolved, spending a
    /// spell slot of level `slot` if it costs one.
    Rider {
        rider: u8,
        slot: Option<u8>,
    },
    EndTurn,
}

/// The outcome of an attack roll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Outcome {
    Miss,
    Hit,
    Crit,
}

impl Outcome {
    pub const ALL: [Outcome; 3] = [Outcome::Miss, Outcome::Hit, Outcome::Crit];

    /// Where `self` stands in [`Outcome::ALL`]: the index into every `[_; 3]` held by
    /// outcome, in the engine and the solver.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Outcome::Miss => 0,
            Outcome::Hit => 1,
            Outcome::Crit => 2,
        }
    }
}

/// Why a step is illegal in a state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Illegal {
    #[error("the turn has ended")]
    TurnOver,
    #[error("an attack roll is pending; its outcome comes first")]
    RollPending,
    #[error("no attack roll is pending")]
    NoRollPending,
    #[error("the Kit Shape has no attack row {0}")]
    NoSuchRow(u8),
    #[error("the Action is already used and its attacks are spent")]
    AttackActionSpent,
    #[error("the Bonus Action is already used")]
    BonusActionUsed,
    #[error("no crit has just offered this attack")]
    NotOffered,
    #[error("the Kit Shape has no rider {0}")]
    NoSuchRider(u8),
    #[error("the roll that has just resolved does not trigger rider {0}")]
    RiderNotTriggered(u8),
    #[error("rider {0} is already applied to this roll")]
    RiderApplied(u8),
    #[error("rider {0} applies once per turn, and it has applied this turn")]
    OncePerTurn(u8),
    #[error("rider {0} must be applied to the roll that has just resolved")]
    RiderPending(u8),
    #[error("rider {0} spends a spell slot, so a slot level must be given")]
    SlotNeeded(u8),
    #[error("rider {0} spends no spell slot")]
    NoSlotCost(u8),
    #[error("no spell slot of level {0} is left")]
    NoSlotLeft(u8),
    #[error("the spell slots spent this turn have reached the spend cap")]
    SpendCapReached,
}

impl TurnState {
    /// The start of the first turn: nothing used yet, every spell slot of `shape` left.
    ///
    /// # Panics
    /// If `shape` has slots above level [`MAX_SLOT_LEVEL`].
    pub fn start(shape: &KitShape) -> TurnState {
        let per_level = &shape.slots.per_level;
        assert!(
            per_level.len() <= MAX_SLOT_LEVEL,
            "spell slot levels go up to {MAX_SLOT_LEVEL}"
        );
        let mut slots = [0; MAX_SLOT_LEVEL];
        slots[..per_level.len()].copy_from_slice(per_level);
        TurnState {
            action_used: false,
            bonus_action_used: false,
            attacks_left: 0,
            pending: None,
            resolved: None,
            applied: 0,
            used: 0,
            slots_spent: 0,
            slots,
            advantage: Advantage::None,
            ended: false,
        }
    }

    /// The start of the turn after this one: the turn's own uses reset, the slots left and
    /// any unlapsed advantage carry over.
    #[must_use]
    pub fn next_turn(self) -> TurnState {
        TurnState {
            action_used: false,
            bonus_action_used: false,
            attacks_left: 0,
            pending: None,
            resolved: None,
            applied: 0,
            used: 0,
            slots_spent: 0,
            advantage: match self.advantage {
                Advantage::GrantedThisTurn => Advantage::GrantedLastTurn,
                Advantage::GrantedLastTurn | Advantage::None => Advantage::None,
            },
            ended: false,
            ..self
        }
    }

    /// The start of the first turn of the next encounter: as [`next_turn`](Self::next_turn),
    /// but advantage lapses, since it was on attacks against the last target. The slots
    /// left carry over.
    #[must_use]
    pub fn next_encounter(self) -> TurnState {
        TurnState {
            advantage: Advantage::None,
            ..self.next_turn()
        }
    }

    /// This state after a short rest: every spell slot of `shape` is back if they refresh
    /// on a short rest, and the slots left stay as they are if they wait for a long rest.
    ///
    /// # Panics
    /// If `shape` has slots above level [`MAX_SLOT_LEVEL`].
    #[must_use]
    pub fn short_rest(self, shape: &KitShape) -> TurnState {
        match shape.slots.refresh {
            Refresh::ShortRest => TurnState {
                slots: TurnState::start(shape).slots,
                ..self
            },
            Refresh::LongRest => self,
        }
    }

    /// This state with its spell slots clamped to what `turns_left` turns can still spend,
    /// the spend cap per turn each (ADR-0048): of an ordered resource the highest
    /// `cap × turns_left` slots are kept, and of an unordered one at most that many at each
    /// level. Meant for the start of a turn, before any is spent.
    ///
    /// The canonical Tape clamps at the start of every turn, so states that differ only in
    /// slots that can never be spent become one node. That changes no value only if the
    /// declaration holds: no turn spends more than the cap, and of an ordered resource a
    /// higher slot is never worse for any use. It is not proved for real content; the
    /// canonical == plain differential in `crates/mm-engine/tests/tape.rs` checks it.
    ///
    /// Slots that refresh on a short rest are clamped to the day's end, not the next rest,
    /// which would merge more states: a Tape-size ticket's, if step 6 needs it (#143).
    #[must_use]
    pub fn clamp_slots(self, shape: &KitShape, turns_left: u32) -> TurnState {
        let spendable = u32::from(shape.slots.spend_cap_per_turn).saturating_mul(turns_left);
        let spendable = u8::try_from(spendable).unwrap_or(u8::MAX);
        let mut slots = self.slots;
        if shape.slots.ordered {
            let mut keep = spendable;
            for left in slots.iter_mut().rev() {
                *left = (*left).min(keep);
                keep -= *left;
            }
        } else {
            for left in &mut slots {
                *left = (*left).min(spendable);
            }
        }
        TurnState { slots, ..self }
    }

    /// The attack row whose roll is pending, if any: the state is a chance node.
    pub fn pending_roll(self) -> Option<u8> {
        self.pending
    }

    /// Whether the next attack roll has advantage.
    pub fn has_advantage(self) -> bool {
        self.advantage != Advantage::None
    }

    /// The roll that has just resolved, by row and outcome, if riders may still apply to it.
    pub fn resolved(self) -> Option<(u8, Outcome)> {
        self.resolved
    }

    pub fn ended(self) -> bool {
        self.ended
    }
}

/// What follows a round of an Adventuring Day Model: the day's structure, as the Tape
/// records it and the interpreter crosses it. This is the one rule for both (#92).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Boundary {
    /// The next round of the same encounter: the next turn starts.
    Turn,
    /// The end of an encounter with no rest after it: the next encounter's first turn
    /// starts, against a fresh target.
    Encounter,
    /// The end of an encounter with a short rest after it: as [`Boundary::Encounter`],
    /// and the short rest restores what refreshes on one.
    ShortRest,
    /// The end of the day: nothing follows.
    End,
}

impl Boundary {
    /// What follows round `round` (from 0) of `day`. It reads only the day, but stays here
    /// beside [`Boundary::cross`] (#143): `mm-core` can't see [`TurnState`].
    pub fn after(day: &AdventuringDayModel, round: u32) -> Boundary {
        let played = round + 1;
        if played >= day.rounds().get() {
            return Boundary::End;
        }
        let per_encounter = day.rounds_per_encounter().get();
        if !played.is_multiple_of(per_encounter) {
            return Boundary::Turn;
        }
        let encounters_done = played / per_encounter;
        if day
            .short_rests_after()
            .iter()
            .any(|after| after.get() == encounters_done)
        {
            Boundary::ShortRest
        } else {
            Boundary::Encounter
        }
    }

    /// The start of the turn after `ended`, across this boundary; None at the day's end.
    ///
    /// # Panics
    /// If `shape` has slots above level [`MAX_SLOT_LEVEL`].
    pub fn cross(self, shape: &KitShape, ended: TurnState) -> Option<TurnState> {
        match self {
            Boundary::Turn => Some(ended.next_turn()),
            Boundary::Encounter => Some(ended.next_encounter()),
            Boundary::ShortRest => Some(ended.next_encounter().short_rest(shape)),
            Boundary::End => None,
        }
    }
}

/// The steps `apply` accepts from `state`, in a fixed order: attacks by row, then rolls
/// (miss, hit, crit), then riders by index, each with no slot and then each slot level
/// from 1, then ending the turn.
///
/// # Panics
/// If the shape has 256 or more attack rows, more than [`MAX_RIDERS`] riders, or slots
/// above level [`MAX_SLOT_LEVEL`].
pub fn legal_steps(shape: &KitShape, state: TurnState) -> Vec<Step> {
    let rows = u8::try_from(shape.rows.len()).expect("a Kit Shape has under 256 attack rows");
    let riders = u8::try_from(shape.riders.len())
        .ok()
        .filter(|&n| usize::from(n) <= MAX_RIDERS)
        .expect("a Kit Shape has at most MAX_RIDERS riders");
    let levels = u8::try_from(shape.slots.per_level.len())
        .ok()
        .filter(|&n| usize::from(n) <= MAX_SLOT_LEVEL)
        .expect("spell slots go up to MAX_SLOT_LEVEL");
    let rider_steps = (0..riders).flat_map(|rider| {
        std::iter::once(None)
            .chain((1..=levels).map(Some))
            .map(move |slot| Step::Rider { rider, slot })
    });
    (0..rows)
        .map(|row| Step::Attack { row })
        .chain(Outcome::ALL.map(Step::Roll))
        .chain(rider_steps)
        .chain([Step::EndTurn])
        .filter(|&step| apply(shape, state, step).is_ok())
        .collect()
}

/// The state after taking `step` in `state`.
///
/// # Errors
/// With the reason, if `step` is illegal in `state`.
pub fn apply(shape: &KitShape, state: TurnState, step: Step) -> Result<TurnState, Illegal> {
    if state.ended {
        return Err(Illegal::TurnOver);
    }
    let mut next = state;
    match step {
        Step::Attack { row } => {
            if state.pending.is_some() {
                return Err(Illegal::RollPending);
            }
            let shape_row = shape
                .rows
                .get(usize::from(row))
                .ok_or(Illegal::NoSuchRow(row))?;
            leave_roll(shape, state)?;
            match shape_row.source {
                AttackSource::AttackAction => {
                    if state.attacks_left > 0 {
                        next.attacks_left -= 1;
                    } else if !state.action_used {
                        next.action_used = true;
                        next.attacks_left = shape.attacks_per_action.saturating_sub(1);
                    } else {
                        return Err(Illegal::AttackActionSpent);
                    }
                }
                AttackSource::BonusActionAfterCrit => {
                    if state.bonus_action_used {
                        return Err(Illegal::BonusActionUsed);
                    }
                    let offered = match state.resolved {
                        Some((by, Outcome::Crit)) => shape.rows[usize::from(by)].crit_offers,
                        _ => None,
                    };
                    if offered != Some(row) {
                        return Err(Illegal::NotOffered);
                    }
                    next.bonus_action_used = true;
                }
            }
            next.pending = Some(row);
            next.resolved = None;
            next.applied = 0;
        }
        Step::Roll(outcome) => {
            let row = state.pending.ok_or(Illegal::NoRollPending)?;
            next.pending = None;
            next.resolved = Some((row, outcome));
            next.applied = 0;
            // The roll used any advantage there was; a hit with a row that grants it
            // grants it afresh.
            next.advantage =
                if outcome != Outcome::Miss && shape.rows[usize::from(row)].hit_grants_advantage {
                    Advantage::GrantedThisTurn
                } else {
                    Advantage::None
                };
        }
        Step::Rider { rider, slot } => {
            if state.pending.is_some() {
                return Err(Illegal::RollPending);
            }
            next = apply_rider(shape, state, rider, slot)?;
        }
        Step::EndTurn => {
            if state.pending.is_some() {
                return Err(Illegal::RollPending);
            }
            leave_roll(shape, state)?;
            next.resolved = None;
            next.applied = 0;
            next.ended = true;
        }
    }
    Ok(next)
}

/// Checks that moving on from the resolved roll leaves no rider it must take: a mandatory
/// rider it triggers that can still apply.
fn leave_roll(shape: &KitShape, state: TurnState) -> Result<(), Illegal> {
    for (index, rider) in (0..).zip(&shape.riders) {
        if !rider.optional && apply_rider(shape, state, index, None).is_ok() {
            return Err(Illegal::RiderPending(index));
        }
    }
    Ok(())
}

/// The state after applying rider `index` to the resolved roll, spending a slot of level
/// `slot` if the rider costs one.
fn apply_rider(
    shape: &KitShape,
    state: TurnState,
    index: u8,
    slot: Option<u8>,
) -> Result<TurnState, Illegal> {
    let rider = shape
        .riders
        .get(usize::from(index))
        .ok_or(Illegal::NoSuchRider(index))?;
    let bit = 1u32 << index;
    let triggered = state.resolved.is_some_and(|(row, outcome)| {
        let stage_holds = match rider.on {
            Stage::AttackHit => outcome != Outcome::Miss,
            Stage::AttackCrit => outcome == Outcome::Crit,
            Stage::AttackMiss => outcome == Outcome::Miss,
        };
        stage_holds && shape.rows[usize::from(row)].riders.contains(&index)
    });
    if !triggered {
        return Err(Illegal::RiderNotTriggered(index));
    }
    if state.applied & bit != 0 {
        return Err(Illegal::RiderApplied(index));
    }
    if rider.limit == Some(Limit::OncePerTurn) && state.used & bit != 0 {
        return Err(Illegal::OncePerTurn(index));
    }
    let mut next = state;
    next.applied |= bit;
    next.used |= bit;
    if rider.costs.contains(&Cost::BonusAction) {
        if state.bonus_action_used {
            return Err(Illegal::BonusActionUsed);
        }
        next.bonus_action_used = true;
    }
    match (rider.costs.contains(&Cost::SpellSlot), slot) {
        (true, None) => return Err(Illegal::SlotNeeded(index)),
        (false, Some(_)) => return Err(Illegal::NoSlotCost(index)),
        (false, None) => {}
        (true, Some(level)) => {
            let left = usize::from(level)
                .checked_sub(1)
                .and_then(|i| next.slots.get_mut(i))
                .filter(|left| **left > 0)
                .ok_or(Illegal::NoSlotLeft(level))?;
            if state.slots_spent >= shape.slots.spend_cap_per_turn {
                return Err(Illegal::SpendCapReached);
            }
            *left -= 1;
            next.slots_spent += 1;
        }
    }
    Ok(next)
}
