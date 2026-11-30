//! The replay oracles (ADR-0012, ADR-0056): every path the interpreter explores is legal
//! ([`replay`]), and so is every path of a Tape ([`replay_tape`]).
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
use mm_engine::tape::{self, Edge, NodeIx, NodeKind, Tape};
use mm_engine::turn::{self, Boundary, Illegal, Outcome, Step, TurnState};
use mm_engine::{CombatKit, Exploration, KitShape};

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

/// How a Tape was traced: plain, or canonical, each turn starting with its slots clamped
/// ([`TurnState::clamp_slots`], ADR-0048).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Traced {
    Plain,
    Canonical,
}

impl Traced {
    pub const BOTH: [Traced; 2] = [Traced::Plain, Traced::Canonical];

    /// The Tape of `shape`, traced this way.
    pub fn trace(self, shape: &KitShape) -> Tape {
        match self {
            Traced::Plain => tape::trace(shape),
            Traced::Canonical => tape::trace_canonical(shape),
        }
    }

    /// `state`, the start of round `round` (from 0) of `day`, as this Tape records it.
    pub fn turn_start(
        self,
        shape: &KitShape,
        day: &AdventuringDayModel,
        round: u32,
        state: TurnState,
    ) -> TurnState {
        match self {
            Traced::Plain => state,
            Traced::Canonical => state.clamp_slots(shape, day.rounds().get() - round),
        }
    }
}

/// What a node offers: its kind and the step each of its edges takes.
pub type Offer = (NodeKind, Vec<Option<Step>>);

/// Where a Tape replay found the Tape at fault, on the path from `day`'s root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TapeFault {
    /// An edge from `node`, `state` in `round` (from 0), takes `step`, and `apply` rejects
    /// it.
    Illegal {
        day: AdventuringDayModel,
        round: u32,
        node: NodeIx,
        state: TurnState,
        step: Step,
        reason: Illegal,
    },
    /// `node`, `state` in `round`, offers `recorded`; the turn state machine and the day
    /// allow `allowed` there.
    Unlike {
        day: AdventuringDayModel,
        round: u32,
        node: NodeIx,
        state: TurnState,
        recorded: Offer,
        allowed: Offer,
    },
    /// The Tape has no root for `day`, a horizon its shape supports.
    NoRoot { day: AdventuringDayModel },
    /// The edge out of boundary node `node` deals damage, which crossing never does.
    CrossingDeals {
        day: AdventuringDayModel,
        round: u32,
        node: NodeIx,
    },
}

impl fmt::Display for TapeFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TapeFault::Illegal {
                day,
                round,
                node,
                state,
                step,
                reason,
            } => write!(
                f,
                "{day:?}, round {round}: {node:?} takes {step:?} from {state:?}, which is illegal: {reason}"
            ),
            TapeFault::Unlike {
                day,
                round,
                node,
                state,
                recorded,
                allowed,
            } => write!(
                f,
                "{day:?}, round {round}: {node:?} at {state:?} offers {recorded:?}, where {allowed:?} is allowed"
            ),
            TapeFault::NoRoot { day } => write!(f, "{day:?}: the Tape has no root"),
            TapeFault::CrossingDeals { day, round, node } => write!(
                f,
                "{day:?}, round {round}: crossing out of {node:?} deals damage"
            ),
        }
    }
}

/// Replays every path of `tape`, the Tape of `shape` traced as `traced`, from the root of
/// every horizon the shape supports, through `turn::apply` (architecture §9, "Legality").
///
/// It walks in step with the turn state machine from the start of round 1, crossing each
/// ended turn before the day's end with its own [`day::after`], as [`replay`] does, not
/// the tracer's `Boundary::cross` (and clamping it on the canonical Tape). It checks at
/// each node that it offers exactly what the state allows: a roll's outcomes where one is
/// pending, `legal_steps` where the turn decides, one crossing of the round's own
/// boundary ([`day::boundary`]) where the turn has ended before the day's end,
/// and nothing at the day's end. Each step is then sent through `apply`. A node is walked
/// once per round and state it is reached in, since a Sustained Tape's paths are too many
/// to list.
///
/// Run it on an unreduced Tape: [`tape::reduce`] drops a pass-through decision's step and
/// keeps only one merged node's steps, so a reduced Tape's paths do not replay, by design.
///
/// # Errors
/// The first fault it meets, boxed: a fault holds two offers and a day.
///
/// # Panics
/// Never: a node's edges are followed only once they match what its state allows, so a
/// boundary node is never the day's end and only its edge takes no step.
pub fn replay_tape(shape: &KitShape, tape: &Tape, traced: Traced) -> Result<(), Box<TapeFault>> {
    for day in shape.horizons.days() {
        let Some(root) = tape.root(&day) else {
            return Err(Box::new(TapeFault::NoRoot { day }));
        };
        let start = traced.turn_start(shape, &day, 0, TurnState::start(shape));
        let mut seen = HashSet::new();
        let mut to_visit = vec![(root, 0, start)];
        while let Some((node, round, state)) = to_visit.pop() {
            if !seen.insert((node, round, state)) {
                continue;
            }
            let edges = tape.edges(node);
            let recorded: Offer = (tape.kind(node), edges.iter().map(Edge::step).collect());
            let allowed = allowed(shape, &day, round, state);
            if recorded != allowed {
                return Err(Box::new(TapeFault::Unlike {
                    day,
                    round,
                    node,
                    state,
                    recorded,
                    allowed,
                }));
            }
            if let NodeKind::Boundary(_) = allowed.0 {
                if !tape.terms(&edges[0]).is_empty() {
                    return Err(Box::new(TapeFault::CrossingDeals { day, round, node }));
                }
                let (next_round, crossed) = day::after(shape, &day, round, state)
                    .expect("a boundary node is not the day's end");
                let next = traced.turn_start(shape, &day, next_round, crossed);
                to_visit.push((edges[0].to(), next_round, next));
                continue;
            }
            for (edge, step) in edges.iter().zip(allowed.1).rev() {
                let step = step.expect("only a boundary's edge takes no step");
                match turn::apply(shape, state, step) {
                    Ok(next) => to_visit.push((edge.to(), round, next)),
                    Err(reason) => {
                        return Err(Box::new(TapeFault::Illegal {
                            day,
                            round,
                            node,
                            state,
                            step,
                            reason,
                        }));
                    }
                }
            }
        }
    }
    Ok(())
}

/// What a node at `state` in `round` (from 0) of `day` may offer.
fn allowed(shape: &KitShape, day: &AdventuringDayModel, round: u32, state: TurnState) -> Offer {
    if state.ended() {
        match day::boundary(day, round) {
            Boundary::End => (NodeKind::Leaf, Vec::new()),
            boundary => (NodeKind::Boundary(boundary), vec![None]),
        }
    } else if let Some(row) = state.pending_roll() {
        let advantage = state.has_advantage();
        (
            NodeKind::Chance { row, advantage },
            Outcome::ALL.map(|o| Some(Step::Roll(o))).to_vec(),
        )
    } else {
        (
            NodeKind::Decide,
            turn::legal_steps(shape, state)
                .into_iter()
                .map(Some)
                .collect(),
        )
    }
}
