//! The Tape: the rotation state graph of one Kit Shape, recorded once and read in
//! algebras (ADR-0047, architecture §2.2–2.4).
//!
//! [`trace`] runs the turn state machine, [`turn::legal_steps`] and [`turn::apply`], from
//! the start of round 1 to the horizon and records every state it reaches as a node: a
//! [`NodeKind::Chance`] where a roll is pending, a [`NodeKind::Decide`] where the turn
//! takes a step, and a [`NodeKind::Leaf`] where the last round's turn has ended. It does
//! not decide legality itself, so the state machine stays the single authority (ADR-0012).
//! An ended turn before the horizon is not a node: the edge that ends it leads to the
//! next turn's start.
//!
//! Each [`Edge`] records the [`Step`] it takes and the damage [`Term`]s it deals, read
//! from the Kit Params by an algebra, so the Tape holds no numbers. Its paths are the
//! walks from [`Tape::root`] along [`Tape::edges`]. Nodes are in post-order, children
//! before parents, so a backward pass is one sweep in index order ([`Tape::backward`]).
//!
//! This Tape is plain: one root, the Nova horizon only, neither canonicalised (ADR-0048)
//! nor reduced, with a value held for every node. The trace and the fold port `trace` and
//! `eval_tape` from the tape spike (`spikes/tape-spike/src/main.rs`).

mod moments;

use std::num::NonZeroU32;

use rustc_hash::FxHashMap;

use crate::kit::KitShape;
use crate::turn::{self, Outcome, Step, TurnState};

pub use moments::Moments;

/// A node of a [`Tape`], by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeIx(u32);

impl NodeIx {
    fn index(self) -> usize {
        usize::try_from(self.0).expect("a node index fits a usize")
    }
}

/// What a node of a [`Tape`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// The last round's turn has ended: no damage is left to come.
    Leaf,
    /// The roll of attack row `row` is pending, with advantage or without. Its edges are
    /// the outcomes, in `Outcome::ALL` order; their odds are the Lane's.
    Chance { row: u8, advantage: bool },
    /// The turn takes a step: its edges are the legal steps, in `legal_steps` order.
    Decide,
}

/// A damage term an edge deals, read from the Kit Params.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// Attack row `row`'s damage on `outcome`.
    Row { row: u8, outcome: Outcome },
    /// Rider `rider`'s damage, spending a slot of level `slot` if it costs one, applied to
    /// a roll that came up `outcome`.
    Rider {
        rider: u8,
        slot: Option<u8>,
        outcome: Outcome,
    },
}

/// One step from a node: the step taken, the node it leads to, and the damage it deals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    step: Step,
    to: NodeIx,
    /// The edge's terms, as a range of `Tape::terms`.
    terms: (u32, u32),
}

impl Edge {
    pub fn step(&self) -> Step {
        self.step
    }

    pub fn to(&self) -> NodeIx {
        self.to
    }
}

#[derive(Debug, Clone, Copy)]
struct Node {
    kind: NodeKind,
    /// The node's edges, as a range of `Tape::edges`.
    edges: (u32, u32),
}

/// The rotation state graph of one Kit Shape over one horizon. Nodes are in post-order:
/// children before parents, the root last.
#[derive(Debug, Clone)]
pub struct Tape {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    terms: Vec<Term>,
}

impl Tape {
    /// The start of round 1, with every resource of the shape.
    ///
    /// # Panics
    /// Never: a traced Tape has at least its root.
    pub fn root(&self) -> NodeIx {
        NodeIx(u32_of(self.nodes.len() - 1))
    }

    /// How many nodes the Tape holds.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the Tape holds no nodes; a traced Tape always holds its root.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// What `node` is.
    ///
    /// # Panics
    /// If `node` is not a node of this Tape.
    pub fn kind(&self, node: NodeIx) -> NodeKind {
        self.nodes[node.index()].kind
    }

    /// The edges out of `node`, in the order of [`NodeKind`]'s variants describe.
    ///
    /// # Panics
    /// If `node` is not a node of this Tape.
    pub fn edges(&self, node: NodeIx) -> &[Edge] {
        let (start, end) = self.nodes[node.index()].edges;
        &self.edges[range(start, end)]
    }

    /// The damage terms `edge` deals, in the order they were recorded.
    ///
    /// # Panics
    /// If `edge` is not an edge of this Tape.
    pub fn terms(&self, edge: &Edge) -> &[Term] {
        let (start, end) = edge.terms;
        &self.terms[range(start, end)]
    }

    /// The root's value in `algebra`: one sweep over the nodes in post-order, each node's
    /// value made from its edges' values.
    ///
    /// # Panics
    /// Never: a traced Tape has at least its root.
    pub fn backward<A: Algebra>(&self, algebra: &A) -> A::Value {
        let mut values: Vec<A::Value> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let (start, end) = node.edges;
            let edges = &self.edges[range(start, end)];
            let along = |edge: &Edge| algebra.edge(self.terms(edge), &values[edge.to.index()]);
            let value = match node.kind {
                NodeKind::Leaf => algebra.leaf(),
                NodeKind::Chance { row, advantage } => {
                    let outcomes: [A::Value; 3] = std::array::from_fn(|i| along(&edges[i]));
                    algebra.chance(row, advantage, outcomes)
                }
                NodeKind::Decide => algebra.decide(edges.iter().map(along).collect()),
            };
            values.push(value);
        }
        values.pop().expect("a traced Tape has its root")
    }
}

/// How a backward pass over a [`Tape`] values its nodes. An algebra knows the Kit Params
/// or whatever else it reads the terms by; the Tape knows only the structure.
pub trait Algebra {
    /// The value of one node: what is still to come from it, at every Lane.
    type Value;

    /// The value of a [`NodeKind::Leaf`]: nothing left to come.
    fn leaf(&self) -> Self::Value;

    /// The value along an edge: the damage of `terms`, dealt before the value `to` of the
    /// node it leads to.
    fn edge(&self, terms: &[Term], to: &Self::Value) -> Self::Value;

    /// The value of a [`NodeKind::Chance`] node from the values along its edges, by outcome
    /// in `Outcome::ALL` order.
    fn chance(&self, row: u8, advantage: bool, outcomes: [Self::Value; 3]) -> Self::Value;

    /// The value of a [`NodeKind::Decide`] node from the values along its edges, in
    /// `legal_steps` order. There is always at least one: ending the turn.
    fn decide(&self, options: Vec<Self::Value>) -> Self::Value;
}

/// Records the rotation state graph of `shape` over a Nova horizon of `rounds` rounds:
/// one encounter, with every resource at the start and nothing refreshed.
///
/// # Panics
/// If the Tape outgrows `u32` indices, or as [`turn::legal_steps`] does.
pub fn trace(shape: &KitShape, rounds: NonZeroU32) -> Tape {
    let mut tracer = Tracer {
        shape,
        rounds: rounds.get(),
        ids: FxHashMap::default(),
        tape: Tape {
            nodes: Vec::new(),
            edges: Vec::new(),
            terms: Vec::new(),
        },
    };
    tracer.node(0, TurnState::start(shape));
    tracer.tape
}

struct Tracer<'a> {
    shape: &'a KitShape,
    rounds: u32,
    /// The node of each state traced, by round (from 0) and state. Only looked up.
    ids: FxHashMap<(u32, TurnState), NodeIx>,
    tape: Tape,
}

impl Tracer<'_> {
    /// The node of `state` in round `round` (from 0), tracing it and what follows it the
    /// first time it is reached.
    fn node(&mut self, round: u32, state: TurnState) -> NodeIx {
        if state.ended() && round + 1 < self.rounds {
            return self.node(round + 1, state.next_turn());
        }
        if let Some(&id) = self.ids.get(&(round, state)) {
            return id;
        }
        let (kind, steps) = if state.ended() {
            (NodeKind::Leaf, Vec::new())
        } else if let Some(row) = state.pending_roll() {
            let advantage = state.has_advantage();
            (
                NodeKind::Chance { row, advantage },
                Outcome::ALL.map(Step::Roll).to_vec(),
            )
        } else {
            (NodeKind::Decide, turn::legal_steps(self.shape, state))
        };
        let children: Vec<(Step, NodeIx)> = steps
            .into_iter()
            .map(|step| {
                let next = turn::apply(self.shape, state, step).expect("legal_steps are legal");
                (step, self.node(round, next))
            })
            .collect();
        // Post-order: the children are recorded, so this node's edges go in one run.
        let first_edge = u32_of(self.tape.edges.len());
        for (step, to) in children {
            let first_term = u32_of(self.tape.terms.len());
            self.tape.terms.extend(terms(state, step));
            let terms = (first_term, u32_of(self.tape.terms.len()));
            self.tape.edges.push(Edge { step, to, terms });
        }
        let edges = (first_edge, u32_of(self.tape.edges.len()));
        let id = NodeIx(u32_of(self.tape.nodes.len()));
        self.tape.nodes.push(Node { kind, edges });
        self.ids.insert((round, state), id);
        id
    }
}

/// The damage terms `step` deals from `state`: a roll's outcome deals its row's damage,
/// and a rider deals its own on the outcome of the roll it is applied to.
fn terms(state: TurnState, step: Step) -> Option<Term> {
    match step {
        Step::Roll(outcome) => Some(Term::Row {
            row: state.pending_roll().expect("a roll is pending"),
            outcome,
        }),
        Step::Rider { rider, slot } => {
            let (_, outcome) = state
                .resolved()
                .expect("a rider applies to a resolved roll");
            Some(Term::Rider {
                rider,
                slot,
                outcome,
            })
        }
        Step::Attack { .. } | Step::EndTurn => None,
    }
}

fn u32_of(n: usize) -> u32 {
    u32::try_from(n).expect("a Tape has under 2^32 nodes, edges and terms")
}

fn range(start: u32, end: u32) -> std::ops::Range<usize> {
    let index = |i: u32| usize::try_from(i).expect("an index fits a usize");
    index(start)..index(end)
}
