//! What either evaluator gives `evaluate` for one horizon at one AC lane: the interpreter
//! and the Tape both fill it, and `evaluate` reports from it.

use mm_dice::{Moments, Pmf};

/// What one evaluation of a kit over a horizon gives at one AC lane, on either engine.
pub(crate) struct LaneTotals {
    /// The moments of total damage over the horizon, from the backward pass.
    pub moments: Moments,
    /// For each encounter, and each of its rounds, the Damage Distribution of the total
    /// from the encounter's start to the round's end, from the forward pass under the same
    /// Policy.
    pub by_encounter: Vec<Vec<Pmf>>,
    /// The Damage Distribution of one round of the horizon, each equally likely: the
    /// mixture of every round's own damage.
    pub one_round: Pmf,
}
