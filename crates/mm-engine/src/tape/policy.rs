//! The `PolicyRecord` algebra (architecture §2.4): the Moments algebra's backward pass, which
//! also records, at each `Decide` node as it is valued, the option it chose at every Lane.
//! The [`Policy`] it records is what a forward pass follows, and what the Round 1 Turn
//! Plan is read from.
//!
//! The choice is the Moments algebra's own (`moments::argmax`), so the values are its
//! values bit for bit. A backward pass keeps only the roots' values, so the choice is
//! recorded through [`Algebra::decide`], the one place that sees each `Decide` node.

use mm_dice::AcLanes;

use super::moments::{self, Moments};
use super::{Algebra, NodeIx, NodeKind, Tape, Term};
use crate::kit::KitParams;
use crate::plan::{Branch, TurnPlan};
use crate::turn::{Boundary, Outcome};

/// The `PolicyRecord` algebra over one kit's Kit Params, for one Tape.
#[derive(Debug)]
pub struct PolicyRecord {
    moments: Moments,
    policy: Policy,
}

impl PolicyRecord {
    /// The algebra reading `params`' terms and odds, recording a Policy for `tape`'s nodes.
    pub fn new(params: &KitParams, tape: &Tape) -> PolicyRecord {
        PolicyRecord {
            moments: Moments::new(params),
            policy: Policy(vec![None; tape.len()]),
        }
    }

    /// The Policy recorded: after a backward pass over the Tape it was made for, a choice
    /// at every `Decide` node.
    pub fn into_policy(self) -> Policy {
        self.policy
    }
}

impl Algebra for PolicyRecord {
    type Value = AcLanes<mm_dice::Moments>;

    fn leaf(&self) -> Self::Value {
        self.moments.leaf()
    }

    fn edge(&self, terms: &[Term], to: &Self::Value) -> Self::Value {
        self.moments.edge(terms, to)
    }

    fn cross(&self, boundary: Boundary, next: Self::Value) -> Self::Value {
        self.moments.cross(boundary, next)
    }

    fn chance(&self, row: u8, advantage: bool, outcomes: [Self::Value; 3]) -> Self::Value {
        self.moments.chance(row, advantage, outcomes)
    }

    fn decide(&mut self, node: NodeIx, options: Vec<Self::Value>) -> Self::Value {
        let choice = moments::argmax(&options);
        let value = moments::pick(&options, &choice);
        self.policy.0[node.index()] = Some(
            choice.map(|option| u16::try_from(option).expect("a decision has under 2^16 options")),
        );
        value
    }
}

/// A Policy on one Tape: at each `Decide` node, the index of the edge it takes at every
/// Lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Policy(Vec<Option<AcLanes<u16>>>);

impl Policy {
    /// The index into [`Tape::edges`] of the edge the Policy takes at `node` against AC
    /// `ac`. None if `node` is not a `Decide` node of the Tape, or `ac` has no Lane.
    pub fn choice(&self, node: NodeIx, ac: i32) -> Option<usize> {
        let choice = self.0.get(node.index())?.as_ref()?.get(ac)?;
        Some(usize::from(*choice))
    }

    /// The Turn Plan the Policy plays from `node` of `tape` at Lane `ac`, to the end of the
    /// turn: its decisions up to the next roll, then a plan for each outcome.
    ///
    /// Read it on an unreduced Tape: a reduced one keeps a merged node's steps from only
    /// one of the nodes it stands for, and drops a pass-through decision's step
    /// ([`reduce`](super::reduce)).
    ///
    /// # Panics
    /// If the Policy has no choice at a `Decide` node the plan reaches, or `ac` has no
    /// Lane.
    pub fn turn_plan(&self, tape: &Tape, node: NodeIx, ac: i32) -> TurnPlan {
        let mut node = node;
        let mut steps = Vec::new();
        loop {
            let edges = tape.edges(node);
            match tape.kind(node) {
                NodeKind::Leaf | NodeKind::Boundary(_) => {
                    return TurnPlan {
                        steps,
                        then: Vec::new(),
                    };
                }
                NodeKind::Chance { .. } => {
                    let then = Outcome::ALL
                        .into_iter()
                        .zip(edges)
                        .map(|(outcome, edge)| Branch {
                            outcome,
                            plan: self.turn_plan(tape, edge.to, ac),
                        })
                        .collect();
                    return TurnPlan { steps, then };
                }
                NodeKind::Decide => {
                    let choice = self
                        .choice(node, ac)
                        .expect("the Policy chose at every Decide node");
                    let edge = &edges[choice];
                    steps.push(edge.step.expect("a Decide node's edges take steps"));
                    node = edge.to;
                }
            }
        }
    }
}
