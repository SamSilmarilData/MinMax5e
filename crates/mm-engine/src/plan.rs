//! Turn Plans (GLOSSARY.md): one turn's steps, branching on each attack roll's outcome
//! (ADR-0013), and [`validate`], which replays one through the turn state machine.

use serde::Serialize;

use crate::kit::CombatKit;
use crate::turn::{self, Illegal, Outcome, Step, TurnState};

/// A Turn Plan: steps taken in order, then, if the last of them leaves an attack roll
/// pending, a plan for each of its outcomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TurnPlan {
    /// The steps, in order. The plans `evaluate` gives hold no [`Step::Roll`] here, only
    /// decisions; a hand-written plan may follow one path through rolls instead.
    pub steps: Vec<Step>,
    /// What follows each outcome of the roll the steps leave pending. Empty when they
    /// leave none.
    pub then: Vec<Branch>,
}

/// One outcome of a roll, and the plan after it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Branch {
    pub outcome: Outcome,
    pub plan: TurnPlan,
}

/// Replays `plan` through the turn state machine from the start of the first turn, every
/// branch of it, and returns the first `Illegal` it meets, branches taken in order.
///
/// A plan may stop before the turn ends, and may leave outcomes out: what it does not
/// say is not checked.
///
/// # Errors
/// The reason the first illegal step is illegal.
pub fn validate(kit: &CombatKit, plan: &TurnPlan) -> Result<(), Illegal> {
    replay(kit, TurnState::start(&kit.shape), plan)
}

fn replay(kit: &CombatKit, state: TurnState, plan: &TurnPlan) -> Result<(), Illegal> {
    let mut state = state;
    for &step in &plan.steps {
        state = turn::apply(&kit.shape, state, step)?;
    }
    for branch in &plan.then {
        let after = turn::apply(&kit.shape, state, Step::Roll(branch.outcome))?;
        replay(kit, after, &branch.plan)?;
    }
    Ok(())
}
