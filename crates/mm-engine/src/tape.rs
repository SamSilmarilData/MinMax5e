//! The Tape: the rotation state graph of one Kit Shape, recorded once and read in
//! algebras (ADR-0047, architecture §2.2–2.4).
//!
//! [`trace`] runs the turn state machine, [`turn::legal_steps`] and [`turn::apply`], from
//! the start of round 1 to the end of each horizon of the shape, and records every state
//! it reaches as a node: a [`NodeKind::Chance`] where a roll is pending, a
//! [`NodeKind::Decide`] where the turn takes a step, a [`NodeKind::Boundary`] where a turn
//! before the horizon's last has ended, and a [`NodeKind::Leaf`] where the horizon's last
//! turn has ended. It does not decide legality itself, so the state machine
//! stays the single authority (ADR-0012).
//!
//! Every horizon is a day ([`Horizons::days`](crate::Horizons::days)), and the day's
//! structure is Tape structure: an ended turn before the day's end is a
//! [`NodeKind::Boundary`] node, whose one edge leads to the next turn's start across the
//! [`Boundary`] after its round, the next turn, the next encounter or a short rest, by the
//! one rule the interpreter crosses too. So an algebra sees where each round and encounter
//! ends ([`Algebra::cross`]), as the Pmf algebra's forward pass needs to; and since the
//! ended turn is a node, as it is a state to the interpreter, a forward pass on the plain
//! Tape adds what reaches it in the interpreter's order (#95).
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
//! which every root sharing a node shares. The trace and the fold port `trace` and
//! `eval_tape` from the tape spike (`spikes/tape-spike/src/main.rs`).
//!
//! [`reduce`] reduces either (ADR-0047): it merges nodes alike in structure and bypasses
//! pass-through decisions, keeping every root's value bit for bit. Every Tape gives each
//! node a value slot by liveness, so a backward pass holds only the values still to be
//! read ([`Tape::peak_live_slots`]), and gives the roots' values alone.
//!
//! Three algebras read a Tape: [`Moments`] gives E and E² backward, [`PolicyRecord`] the
//! same and the [`Policy`] it chose at each `Decide` node, and [`Pmf`] goes forward under a
//! Policy to the Damage Distributions of each round and encounter. A Policy also gives a
//! Round 1 Turn Plan ([`Policy::turn_plan`]), read on an unreduced Tape.

mod moments;
mod pmf;
mod policy;

use std::ops::Index;

use mm_core::AdventuringDayModel;
use rustc_hash::FxHashMap;

use crate::kit::KitShape;
use crate::turn::{self, Boundary, Outcome, Step, TurnState};

pub use moments::Moments;
pub use pmf::{Forward, Pmf};
pub use policy::{Policy, PolicyRecord};

/// A node of a [`Tape`], by its index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeIx(u32);

impl NodeIx {
    fn index(self) -> usize {
        usize::try_from(self.0).expect("a node index fits a usize")
    }
}

/// What a node of a [`Tape`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NodeKind {
    /// The horizon's last turn has ended: no damage is left to come.
    Leaf,
    /// A turn before the horizon's last has ended. Its one edge, which takes no step and
    /// deals no damage, crosses this boundary to the next turn's start.
    Boundary(Boundary),
    /// The roll of attack row `row` is pending, with advantage or without. Its edges are
    /// the outcomes, in `Outcome::ALL` order; their odds are the Lane's.
    Chance { row: u8, advantage: bool },
    /// The turn takes a step: its edges are the legal steps, in `legal_steps` order.
    Decide,
}

/// A damage term an edge deals, read from the Kit Params.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// None on the edge out of a [`NodeKind::Boundary`], which crosses it.
    step: Option<Step>,
    to: NodeIx,
    /// The edge's terms, as a range of `Tape::terms`.
    terms: (u32, u32),
}

impl Edge {
    /// The step the edge takes; None if it crosses a [`NodeKind::Boundary`] instead.
    pub fn step(&self) -> Option<Step> {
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
    /// Each node's value slot, by node index: see [`Tape::peak_live_slots`].
    slots: Vec<u32>,
    /// How many value slots a backward pass needs.
    peak_live_slots: usize,
}

impl Tape {
    /// A Tape with no nodes yet, for [`trace`] or [`reduce`] to fill.
    fn empty() -> Tape {
        Tape {
            nodes: Vec::new(),
            edges: Vec::new(),
            terms: Vec::new(),
            roots: Vec::new(),
            slots: Vec::new(),
            peak_live_slots: 0,
        }
    }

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

    /// How many node values a backward pass holds at once, at most: the value slots it
    /// needs. A node's value is held from when it is made until its last parent's is,
    /// and a root's to the end of the pass.
    pub fn peak_live_slots(&self) -> usize {
        self.peak_live_slots
    }

    /// Every root's value in `algebra`: one sweep over the nodes in post-order, each
    /// node's value made from its edges' values, in [`Tape::peak_live_slots`] slots.
    ///
    /// # Panics
    /// Never on a Tape from [`trace`], [`trace_canonical`] or [`reduce`]: each holds a
    /// node's value until its last parent's is made, and a root's to the end.
    pub fn backward<A: Algebra>(&self, algebra: &mut A) -> Values<A::Value> {
        let mut slots: Vec<Option<A::Value>> = Vec::new();
        slots.resize_with(self.peak_live_slots, || None);
        let slot = |node: NodeIx| index(self.slots[node.index()]);
        for (i, node) in self.nodes.iter().enumerate() {
            let at = NodeIx(u32_of(i));
            let (start, end) = node.edges;
            let edges = &self.edges[range(start, end)];
            let along = |algebra: &A, edge: &Edge| {
                let to = slots[slot(edge.to)]
                    .as_ref()
                    .expect("a child's value is held until its last parent's is made");
                algebra.edge(self.terms(edge), to)
            };
            let value = match node.kind {
                NodeKind::Leaf => algebra.leaf(),
                NodeKind::Boundary(boundary) => {
                    let next = along(algebra, &edges[0]);
                    algebra.cross(boundary, next)
                }
                NodeKind::Chance { row, advantage } => {
                    let outcomes: [A::Value; 3] =
                        std::array::from_fn(|i| along(algebra, &edges[i]));
                    algebra.chance(row, advantage, outcomes)
                }
                NodeKind::Decide => {
                    let options = edges.iter().map(|edge| along(algebra, edge)).collect();
                    algebra.decide(at, options)
                }
            };
            slots[slot(at)] = Some(value);
        }
        let mut roots: Vec<(NodeIx, A::Value)> = Vec::with_capacity(self.roots.len());
        for &(_, root) in &self.roots {
            if roots.iter().all(|&(held, _)| held != root) {
                let value = slots[slot(root)]
                    .take()
                    .expect("a root's value is held to the end");
                roots.push((root, value));
            }
        }
        Values(roots)
    }

    /// Gives each node a value slot by liveness (architecture §2): a node's slot is
    /// freed once its last parent is valued, and a root's never is, so a backward pass
    /// holds [`Tape::peak_live_slots`] values at most. Ported from `regalloc` in the tape
    /// spike (`spikes/tape-spike/src/main.rs`).
    fn allocate_slots(&mut self) {
        let n = self.nodes.len();
        // The last node in post-order that reads each node's value: its last parent, n for
        // a root, and itself for a node nothing reads.
        let mut last_use: Vec<usize> = (0..n).collect();
        for (i, node) in self.nodes.iter().enumerate() {
            let (start, end) = node.edges;
            for edge in &self.edges[range(start, end)] {
                let child = &mut last_use[edge.to.index()];
                *child = (*child).max(i);
            }
        }
        for &(_, root) in &self.roots {
            last_use[root.index()] = n;
        }
        let mut dies_at: Vec<Vec<usize>> = vec![Vec::new(); n + 1];
        for (node, &last) in last_use.iter().enumerate() {
            dies_at[last].push(node);
        }
        let mut free: Vec<u32> = Vec::new();
        let mut slots = vec![0; n];
        let mut peak = 0;
        for i in 0..n {
            let slot = free.pop().unwrap_or_else(|| {
                peak += 1;
                peak - 1
            });
            slots[i] = slot;
            // Freed after node i takes its slot, so it never shares one with a child.
            free.extend(dies_at[i].iter().map(|&dead| slots[dead]));
        }
        self.slots = slots;
        self.peak_live_slots = index(peak);
    }
}

/// The value of each root of a [`Tape`] from a backward pass, indexed by node.
#[derive(Debug, Clone)]
pub struct Values<V>(Vec<(NodeIx, V)>);

impl<V> Index<NodeIx> for Values<V> {
    type Output = V;

    /// # Panics
    /// If `node` is not a root of the Tape the values are of.
    fn index(&self, node: NodeIx) -> &V {
        self.0
            .iter()
            .find(|&&(root, _)| root == node)
            .map(|(_, value)| value)
            .expect("values are held for the Tape's roots")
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

    /// The value of a [`NodeKind::Boundary`] node from the value along its one edge: what
    /// is still to come once `boundary` is crossed.
    fn cross(&self, boundary: Boundary, next: Self::Value) -> Self::Value;

    /// The value of a [`NodeKind::Chance`] node from the values along its edges, by outcome
    /// in `Outcome::ALL` order.
    fn chance(&self, row: u8, advantage: bool, outcomes: [Self::Value; 3]) -> Self::Value;

    /// The value of [`NodeKind::Decide`] node `node` from the values along its edges, in
    /// `legal_steps` order. There is always at least one: ending the turn. Each `Decide`
    /// node is valued once per pass, so an algebra may record what it chose there, as
    /// [`PolicyRecord`] does.
    fn decide(&mut self, node: NodeIx, options: Vec<Self::Value>) -> Self::Value;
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
        tape: Tape::empty(),
    };
    let start = TurnState::start(shape);
    for day in shape.horizons.days() {
        let rest = tracer.rest_of(&day);
        let start = tracer.turn_start(rest, start);
        let root = tracer.node(rest, start);
        tracer.tape.roots.push((day, root));
    }
    tracer.tape.allocate_slots();
    tracer.tape
}

/// What makes a node of a reduced Tape: its kind, and each edge's reduced child and terms,
/// in order.
type Signature = (NodeKind, Vec<(NodeIx, Vec<Term>)>);

/// The reduced Tape of `tape` (ADR-0047): a unique-table pass in post-order, the two
/// rules of a reduced BDD. A node whose edges have the same terms and lead to the same
/// reduced children, in the same order, as an earlier node of its kind becomes that node;
/// and a [`NodeKind::Decide`] with one edge and no terms, a pass-through, becomes the node
/// it leads to. Every root's value is unchanged, bit for bit, in any algebra that values a
/// node by its edges alone: a pass-through's one option is its value, and an edge with no
/// terms adds nothing.
///
/// A merged node keeps the steps of the first node it stands for, and a pass-through's step
/// is gone, so the reduced Tape is for valuing roots, not for reading a Policy's steps.
/// Ported from `reduce` in the tape spike (`spikes/tape-spike/src/main.rs`).
pub fn reduce(tape: &Tape) -> Tape {
    let mut out = Tape::empty();
    // The reduced node each node of `tape` became, by its index.
    let mut became: Vec<NodeIx> = Vec::with_capacity(tape.nodes.len());
    // Each reduced node, by its kind and its edges' (reduced child, terms). Only looked up.
    let mut unique: FxHashMap<Signature, NodeIx> = FxHashMap::default();
    for node in &tape.nodes {
        let (start, end) = node.edges;
        let edges = &tape.edges[range(start, end)];
        if let ([edge], NodeKind::Decide) = (edges, node.kind)
            && tape.terms(edge).is_empty()
        {
            became.push(became[edge.to.index()]);
            continue;
        }
        let signature: Vec<(NodeIx, Vec<Term>)> = edges
            .iter()
            .map(|edge| (became[edge.to.index()], tape.terms(edge).to_vec()))
            .collect();
        let key = (node.kind, signature);
        if let Some(&id) = unique.get(&key) {
            became.push(id);
            continue;
        }
        let first_edge = u32_of(out.edges.len());
        for (edge, (to, terms)) in edges.iter().zip(&key.1) {
            let first_term = u32_of(out.terms.len());
            out.terms.extend_from_slice(terms);
            let terms = (first_term, u32_of(out.terms.len()));
            out.edges.push(Edge {
                step: edge.step,
                to: *to,
                terms,
            });
        }
        let id = NodeIx(u32_of(out.nodes.len()));
        out.nodes.push(Node {
            kind: node.kind,
            edges: (first_edge, u32_of(out.edges.len())),
        });
        unique.insert(key, id);
        became.push(id);
    }
    out.roots = tape
        .roots
        .iter()
        .map(|(day, root)| (day.clone(), became[root.index()]))
        .collect();
    out.allocate_slots();
    out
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
        if let Some(&id) = self.ids.get(&(rest, state)) {
            return id;
        }
        let Rest {
            boundary, after, ..
        } = self.rests[rest.index()];
        let (kind, children): (NodeKind, Vec<(Option<Step>, NodeIx)>) = if state.ended() {
            match boundary.cross(self.shape, state) {
                Some(next) => {
                    let next = self.turn_start(after, next);
                    (
                        NodeKind::Boundary(boundary),
                        vec![(None, self.node(after, next))],
                    )
                }
                None => (NodeKind::Leaf, Vec::new()),
            }
        } else {
            let (kind, steps) = if let Some(row) = state.pending_roll() {
                let advantage = state.has_advantage();
                (
                    NodeKind::Chance { row, advantage },
                    Outcome::ALL.map(Step::Roll).to_vec(),
                )
            } else {
                (NodeKind::Decide, turn::legal_steps(self.shape, state))
            };
            let children = steps
                .into_iter()
                .map(|step| {
                    let next = turn::apply(self.shape, state, step).expect("legal_steps are legal");
                    (Some(step), self.node(rest, next))
                })
                .collect();
            (kind, children)
        };
        // Post-order: the children are recorded, so this node's edges go in one run.
        let first_edge = u32_of(self.tape.edges.len());
        for (step, to) in children {
            let first_term = u32_of(self.tape.terms.len());
            self.tape
                .terms
                .extend(step.and_then(|step| terms(state, step)));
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

fn index(i: u32) -> usize {
    usize::try_from(i).expect("an index fits a usize")
}

fn range(start: u32, end: u32) -> std::ops::Range<usize> {
    index(start)..index(end)
}
