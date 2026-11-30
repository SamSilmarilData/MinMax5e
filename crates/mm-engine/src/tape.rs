//! The Tape: the rotation state graph of one Kit Shape, recorded once and read in
//! algebras (ADR-0047, architecture §2.2–2.4).
//!
//! [`trace`] runs the turn state machine, [`turn::legal_steps`] and [`turn::apply`], from
//! the start of round 1 to the end of each horizon of the shape, and records every state
//! it reaches as a node: a [`NodeKind::Chance`] where a roll is pending, a
//! [`NodeKind::Decide`] where the turn takes a step, and a [`NodeKind::Leaf`] where the
//! horizon's last turn has ended. It does not decide legality itself, so the state machine
//! stays the single authority (ADR-0012).
//!
//! Every horizon is a day ([`Horizons::days`](crate::Horizons::days)), and the day's
//! structure is Tape structure: an ended turn before the day's end is not a node, and the
//! edge that ends it leads to the next turn's start across the [`Boundary`] after its
//! round, the next turn, the next encounter or a short rest, by the one rule the
//! interpreter crosses too.
//!
//! There is one root per horizon (architecture §2.3), found by [`Tape::root`]. A node is a
//! state together with the rest of the day after it, the boundaries still to come, so the
//! roots share every sub-DAG whose rest of the day is the same: the Nova of two rounds
//! reaches the Nova of one in its second round, and the day's last encounter reaches a
//! Nova as long.
//!
//! Each [`Edge`] records the [`Step`] it takes and the damage [`Term`]s it deals, read
//! from the Kit Params by an algebra, so the Tape holds no numbers. Its paths are the
//! walks from a root along [`Tape::edges`]. Nodes are in post-order, children before
//! parents, so a backward pass is one sweep in index order ([`Tape::backward`]).
//!
//! [`trace`] records the plain Tape; [`trace_canonical`] the canonical one (ADR-0048),
//! which clamps the spell slots at the start of every turn to what the turns left in the
//! day can spend ([`TurnState::clamp_slots`]), so states that differ only in slots that
//! can never be spent become one node. Turns left is the length of the rest of the day,
//! which every root sharing a node shares. Neither is reduced, and a value is held for
//! every node. The trace and the fold port `trace` and `eval_tape` from the tape spike
//! (`spikes/tape-spike/src/main.rs`).

mod moments;

use std::ops::Index;

use mm_core::AdventuringDayModel;
use rustc_hash::FxHashMap;

use crate::kit::KitShape;
use crate::turn::{self, Boundary, Outcome, Step, TurnState};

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
    /// The horizon's last turn has ended: no damage is left to come.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Node {
    kind: NodeKind,
    /// The node's edges, as a range of `Tape::edges`.
    edges: (u32, u32),
}

/// The rotation state graph of one Kit Shape over each of its horizons. Nodes are in
/// post-order: children before parents. Two Tapes are equal when they record the same
/// nodes, edges and terms in the same order, with the same roots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tape {
    nodes: Vec<Node>,
    edges: Vec<Edge>,
    terms: Vec<Term>,
    /// One root per horizon, in [`Horizons::days`](crate::Horizons::days) order.
    roots: Vec<(AdventuringDayModel, NodeIx)>,
}

impl Tape {
    /// The start of round 1 of `horizon`, with every resource of the shape: the root the
    /// horizon selects. None if the shape does not support it.
    pub fn root(&self, horizon: &AdventuringDayModel) -> Option<NodeIx> {
        self.roots
            .iter()
            .find(|(day, _)| day == horizon)
            .map(|&(_, root)| root)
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

    /// Every node's value in `algebra`, a root's among them: one sweep over the nodes in
    /// post-order, each node's value made from its edges' values.
    pub fn backward<A: Algebra>(&self, algebra: &A) -> Values<A::Value> {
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
        Values(values)
    }
}

/// The value of every node of a [`Tape`] from a backward pass, indexed by node.
#[derive(Debug, Clone)]
pub struct Values<V>(Vec<V>);

impl<V> Index<NodeIx> for Values<V> {
    type Output = V;

    /// # Panics
    /// If `node` is not a node of the Tape the values are of.
    fn index(&self, node: NodeIx) -> &V {
        &self.0[node.index()]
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

/// Records the rotation state graph of `shape` over every horizon it supports, one root
/// each, in [`Horizons::days`](crate::Horizons::days) order: the plain Tape.
///
/// # Panics
/// If the Tape outgrows `u32` indices, or as [`turn::legal_steps`] does.
pub fn trace(shape: &KitShape) -> Tape {
    trace_with(shape, false)
}

/// As [`trace`], but canonical: each turn starts with its slots clamped to what the rest
/// of the day can spend ([`TurnState::clamp_slots`], which says when that changes no
/// value).
///
/// # Panics
/// As [`trace`] does.
pub fn trace_canonical(shape: &KitShape) -> Tape {
    trace_with(shape, true)
}

fn trace_with(shape: &KitShape, canonical: bool) -> Tape {
    let mut tracer = Tracer {
        shape,
        canonical,
        rests: Vec::new(),
        rest_ids: FxHashMap::default(),
        ids: FxHashMap::default(),
        tape: Tape {
            nodes: Vec::new(),
            edges: Vec::new(),
            terms: Vec::new(),
            roots: Vec::new(),
        },
    };
    let start = TurnState::start(shape);
    for day in shape.horizons.days() {
        let rest = tracer.rest_of(&day);
        let start = tracer.turn_start(rest, start);
        let root = tracer.node(rest, start);
        tracer.tape.roots.push((day, root));
    }
    tracer.tape
}

/// The rest of a day from some round on, by its id: the [`Boundary`] after that round, the
/// rest of the day after it (meaningless after [`Boundary::End`]), and how many rounds it
/// holds. Two rounds of any horizons with the same boundaries still to come share an id,
/// and so share their nodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct RestOfDay(u32);

impl RestOfDay {
    fn index(self) -> usize {
        usize::try_from(self.0).expect("a rest-of-day id fits a usize")
    }
}

/// A rest of the day, as [`RestOfDay`] names it.
#[derive(Debug, Clone, Copy)]
struct Rest {
    /// What follows its first round.
    boundary: Boundary,
    /// The rest of the day after that boundary.
    after: RestOfDay,
    /// The rounds it holds, its first included: the turns left at its first turn.
    rounds: u32,
}

struct Tracer<'a> {
    shape: &'a KitShape,
    /// Whether each turn starts with its slots clamped (ADR-0048).
    canonical: bool,
    /// Each rest of the day traced, by id.
    rests: Vec<Rest>,
    /// The id of each rest of the day, by its first boundary and the rest after it. Only
    /// looked up.
    rest_ids: FxHashMap<(Boundary, RestOfDay), RestOfDay>,
    /// The node of each state traced, by the rest of the day and state. Only looked up.
    ids: FxHashMap<(RestOfDay, TurnState), NodeIx>,
    tape: Tape,
}

impl Tracer<'_> {
    /// The id of the rest of `day` from its first round: built from its last round back.
    fn rest_of(&mut self, day: &AdventuringDayModel) -> RestOfDay {
        // What follows the last round's End is never read; 0 stands in for it.
        let mut rest = RestOfDay(0);
        for round in (0..day.rounds().get()).rev() {
            let boundary = Boundary::after(day, round);
            let key = (boundary, rest);
            let rests = &mut self.rests;
            rest = *self.rest_ids.entry(key).or_insert_with(|| {
                let rounds = match boundary {
                    Boundary::End => 1,
                    _ => rests[rest.index()].rounds + 1,
                };
                rests.push(Rest {
                    boundary,
                    after: rest,
                    rounds,
                });
                RestOfDay(u32_of(rests.len() - 1))
            });
        }
        rest
    }

    /// `state`, the start of a turn with `rest` of the day still to come, as the Tape
    /// records it: clamped on the canonical Tape, unchanged on the plain one.
    fn turn_start(&self, rest: RestOfDay, state: TurnState) -> TurnState {
        if self.canonical {
            state.clamp_slots(self.shape, self.rests[rest.index()].rounds)
        } else {
            state
        }
    }

    /// The node of `state` with `rest` of the day still to come, tracing it and what
    /// follows it the first time it is reached.
    fn node(&mut self, rest: RestOfDay, state: TurnState) -> NodeIx {
        let Rest {
            boundary, after, ..
        } = self.rests[rest.index()];
        if state.ended()
            && let Some(next) = boundary.cross(self.shape, state)
        {
            let next = self.turn_start(after, next);
            return self.node(after, next);
        }
        if let Some(&id) = self.ids.get(&(rest, state)) {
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
                (step, self.node(rest, next))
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
        self.ids.insert((rest, state), id);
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
