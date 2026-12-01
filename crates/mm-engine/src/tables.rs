//! What the interpreter and the Tape's algebras both read from Kit Params: each row's
//! outcome odds at every Lane, and each damage term's moments, in `Outcome::ALL` order.
//! One copy, so the two evaluators fold the same numbers.

use mm_dice::{AcLanes, AttackRoll, Moments, OutcomeOdds, Pmf};

use crate::kit::{KitParams, OutcomeDamage, RowParams};
use crate::turn::Outcome;

/// A row's damage by outcome, in `Outcome::ALL` order.
pub(crate) fn dealt(row: &RowParams) -> [&Pmf; 3] {
    [&row.miss, &row.hit, &row.crit]
}

/// A rider's damage by outcome, in `Outcome::ALL` order.
pub(crate) fn by_outcome(damage: &OutcomeDamage) -> [&Pmf; 3] {
    [&damage.miss, &damage.hit, &damage.crit]
}

/// The index of `outcome` in `Outcome::ALL`.
pub(crate) fn outcome_index(outcome: Outcome) -> usize {
    match outcome {
        Outcome::Miss => 0,
        Outcome::Hit => 1,
        Outcome::Crit => 2,
    }
}

/// The index into `RiderParams::by_level` of a rider step spending a slot of level `slot`,
/// or none.
pub(crate) fn level_index(slot: Option<u8>) -> usize {
    slot.map_or(0, |level| usize::from(level) - 1)
}

/// An outcome's odds, in `Outcome::ALL` order.
pub(crate) fn weights(odds: OutcomeOdds) -> [f64; 3] {
    [odds.miss, odds.hit, odds.crit]
}

/// Per row, the odds of each outcome at each Lane, without and with advantage a hit has
/// granted, each combined with the params' advantage state ([`KitParams::roll_mode`]).
pub(crate) fn row_odds(params: &KitParams) -> Vec<[AcLanes<OutcomeOdds>; 2]> {
    params
        .rows
        .iter()
        .map(|row| {
            [false, true].map(|granted| {
                let mode = params.roll_mode(granted);
                AcLanes::from_fn(|ac| {
                    AttackRoll {
                        bonus: row.to_hit,
                        ac,
                        crit_on: row.crit_on,
                        mode,
                    }
                    .odds()
                })
            })
        })
        .collect()
}

/// Per row, the moments of each outcome's damage.
pub(crate) fn row_moments(params: &KitParams) -> Vec<[Moments; 3]> {
    params
        .rows
        .iter()
        .map(|row| dealt(row).map(Pmf::moments))
        .collect()
}

/// Per rider and slot level (as in `RiderParams::by_level`), the moments of its damage by
/// outcome.
pub(crate) fn rider_moments(params: &KitParams) -> Vec<Vec<[Moments; 3]>> {
    params
        .riders
        .iter()
        .map(|rider| {
            rider
                .by_level
                .iter()
                .map(|damage| by_outcome(damage).map(Pmf::moments))
                .collect()
        })
        .collect()
}
