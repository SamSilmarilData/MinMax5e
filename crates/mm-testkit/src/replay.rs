//! The replay oracle (ADR-0012, ADR-0056): every path the interpreter explores is legal.
//!
//! [`replay`] starts where the interpreter does, at the start of round 1, and follows every
//! step the interpreter took from each state it reached ([`Exploration::explored`]) through
//! [`turn::apply`], the single legality authority, crossing the day's boundaries with its
//! own [`day::after`]. Each step must be legal and each state it reaches must be one the
//! interpreter explored in that round; once every path is followed, each explored state
//! must have been reached, so the interpreter scored no state off a legal path.
//!
//! The interpreter takes its steps from `turn::legal_steps`, so a step `apply` rejects
//! means its record is wrong. Most of what the replay checks is the other half: that the
//! interpreter's day, crossed at each turn, encounter and rest, reaches exactly the states
//! an independent reading of the Adventuring Day Model reaches.

use std::collections::{HashMap, HashSet};
use std::fmt;

use mm_core::AdventuringDayModel;
use mm_engine::turn::{self, Illegal, Step, TurnState};
use mm_engine::{CombatKit, Exploration};

use crate::day;

/// Where a replay found the interpreter at fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    /// The interpreter took `step` from `state` in `round` (from 0), and `apply` rejects it.
    Illegal {
        round: u32,
        state: TurnState,
        step: Step,
        reason: Illegal,
    },
    /// A legal path reaches `state` in `round`, and the interpreter never explored it.
    Unexplored { round: u32, state: TurnState },
    /// The interpreter explored `state` in `round`, and no legal path it took reaches it.
    Unreached { round: u32, state: TurnState },
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ReplayError::Illegal {
                round,
                state,
                step,
                reason,
            } => write!(
                f,
                "round {round}: the interpreter took {step:?} from {state:?}, which is illegal: {reason}"
            ),
            ReplayError::Unexplored { round, state } => write!(
                f,
                "round {round}: a legal path reaches {state:?}, which the interpreter never explored"
            ),
            ReplayError::Unreached { round, state } => write!(
                f,
                "round {round}: the interpreter explored {state:?}, which no legal path reaches"
            ),
        }
    }
}

/// Replays every path `exploration` took for `kit` over `day` through `turn::apply`.
///
/// # Errors
/// A fault it meets: every path is checked before any explored state is reported
/// unreached.
pub fn replay(
    kit: &CombatKit,
    day: &AdventuringDayModel,
    exploration: &Exploration,
) -> Result<(), ReplayError> {
    // Both sets are only looked up, never iterated.
    let taken: HashMap<(u32, TurnState), &[Step]> = exploration
        .explored()
        .iter()
        .map(|node| ((node.round, node.state), node.steps.as_slice()))
        .collect();
    let mut reached = HashSet::new();
    let mut to_visit = vec![(0, TurnState::start(&kit.shape))];
    while let Some((round, state)) = to_visit.pop() {
        if !reached.insert((round, state)) {
            continue;
        }
        let steps = taken
            .get(&(round, state))
            .ok_or(ReplayError::Unexplored { round, state })?;
        if state.ended() {
            // The interpreter takes no step from an ended turn; `apply` rejects any.
            if let Some(&step) = steps.first() {
                let reason = turn::apply(&kit.shape, state, step)
                    .expect_err("an ended turn accepts no step");
                return Err(ReplayError::Illegal {
                    round,
                    state,
                    step,
                    reason,
                });
            }
            to_visit.extend(day::after(&kit.shape, day, round, state));
            continue;
        }
        // Pushed in reverse, so the first step is followed first.
        for &step in steps.iter().rev() {
            let next =
                turn::apply(&kit.shape, state, step).map_err(|reason| ReplayError::Illegal {
                    round,
                    state,
                    step,
                    reason,
                })?;
            to_visit.push((round, next));
        }
    }
    match exploration
        .explored()
        .iter()
        .find(|node| !reached.contains(&(node.round, node.state)))
    {
        Some(node) => Err(ReplayError::Unreached {
            round: node.round,
            state: node.state,
        }),
        None => Ok(()),
    }
}
