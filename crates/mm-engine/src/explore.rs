//! What the interpreter's backward pass did over a day, as the independent oracles in
//! `mm-testkit` see it (ADR-0056): the Policy it recorded, as a lookup, and every state it
//! explored, with the steps it took from each.
//!
//! The oracles check the interpreter through this and the [`turn`](crate::turn) module
//! alone: the Monte Carlo oracle walks the turn state machine under the recorded Policy,
//! and the replay oracle sends every explored path through [`turn::apply`](crate::turn::apply).

use mm_core::AdventuringDayModel;

use crate::interp::{self, PolicyRecord};
use crate::kit::CombatKit;
use crate::turn::{Step, TurnState};

/// One state the backward pass scored, and the steps it took from it: every legal step at
/// a decision, every outcome at a pending roll, and none once the turn has ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Explored {
    /// The round of the horizon, from 0.
    pub round: u32,
    pub state: TurnState,
    pub steps: Vec<Step>,
}

/// The backward pass of `kit` over every round of `day`: the Policy and the explored states.
#[derive(Debug, Clone)]
pub struct Exploration {
    /// Only looked up, never iterated, so its layout cannot reach a result.
    policy: PolicyRecord,
    explored: Vec<Explored>,
}

/// Runs the interpreter's backward pass of `kit` over every round of `day`, the pass
/// [`evaluate`](crate::evaluate) runs for each mode on [`Engine::Interp`](crate::Engine).
///
/// It runs the interpreter alone, whatever engine `evaluate` defaults to: the interpreter
/// is the oracles' reference (ADR-0056). The Monte Carlo oracle samples days under the
/// Policy it records here, and the Tape is checked against the interpreter, so an
/// exploration on the Tape would check the Tape against itself.
pub fn explore(kit: &CombatKit, day: &AdventuringDayModel) -> Exploration {
    let (policy, explored) = interp::explore(&kit.shape, &kit.params, day);
    Exploration { policy, explored }
}

impl Exploration {
    /// The step the Policy takes at `state` in round `round` of the day (from 0), against
    /// AC `ac`. None if the pass made no decision there (the state was not explored, ends
    /// a turn or waits on a roll), or if `ac` has no lane.
    pub fn policy(&self, round: u32, state: TurnState, ac: i32) -> Option<Step> {
        self.policy.get(&(round, state))?.get(ac).copied()
    }

    /// Every state the pass scored, each once, with the steps it took from it. Their order
    /// is fixed for a kit and day, and nothing else about it is promised.
    pub fn explored(&self) -> &[Explored] {
        &self.explored
    }
}
