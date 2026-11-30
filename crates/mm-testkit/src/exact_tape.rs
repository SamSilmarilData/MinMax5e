//! The exact oracle for the Tape's algebras (ADR-0056; architecture §9, "Exact
//! arithmetic"): `Tape × Rational` for `Tape × Moments`, and an exact forward pass for
//! `Tape × Pmf`, both in `BigRational` arithmetic.
//!
//! Each reads the Kit Params' damage terms as the exact rationals their float masses
//! denote ([`ExactPmf::of_float`]), so it checks the float passes' rounding, not the
//! rounding of their inputs. The odds come from [`exact_odds`], which classifies every
//! d20 face, not from `mm-dice`.
//!
//! [`Rational`] chooses at each `Decide` node as the Moments algebra does, by the highest
//! E with ties to the lowest option, but on exact E. [`forward`] follows a recorded
//! [`Policy`] instead, so the Pmf pass is checked against the same Policy it played. It is
//! written apart from `tape::Pmf`: each round's nodes are taken in an order of their own
//! (each once all its parents in the round are), and a node's mass is a sum, so any order
//! gives the same exact result.

use std::collections::{HashMap, HashSet};

use mm_dice::{AcLanes, AttackRoll, RollMode};
use mm_engine::KitParams;
use mm_engine::tape::{Algebra, Edge, NodeIx, NodeKind, Policy, Tape, Term};
use mm_engine::turn::{Boundary, Outcome};
use num_bigint::BigInt;
use num_traits::Zero as _;

use crate::rational::{ExactPmf, Ratio, exact_odds};

/// The exact first two moments of the damage still to come.
#[derive(Debug, Clone, PartialEq)]
pub struct ExactMoments {
    /// E.
    pub mean: Ratio,
    /// E².
    pub second: Ratio,
}

impl ExactMoments {
    fn of(pmf: &ExactPmf) -> ExactMoments {
        ExactMoments {
            mean: pmf.mean(),
            second: pmf.second(),
        }
    }

    /// The moments of the sum of two independent totals.
    fn add_independent(&self, other: &ExactMoments) -> ExactMoments {
        let two = Ratio::from_integer(BigInt::from(2));
        ExactMoments {
            mean: &self.mean + &other.mean,
            second: &self.second + &other.second + two * &self.mean * &other.mean,
        }
    }
}

/// An exact damage term's distribution by outcome, in `Outcome::ALL` order.
type ByOutcome<T> = [T; 3];

/// The terms of a kit's Kit Params, read exactly: what both the backward and forward
/// passes read.
#[derive(Debug)]
struct Terms {
    rows: Vec<ByOutcome<ExactPmf>>,
    /// Per rider, per entry of `RiderParams::by_level`.
    riders: Vec<Vec<ByOutcome<ExactPmf>>>,
    /// Per row, the exact odds by outcome at each Lane, without and with advantage.
    odds: Vec<[AcLanes<ByOutcome<Ratio>>; 2]>,
}

impl Terms {
    fn new(params: &KitParams) -> Terms {
        let exact = |miss, hit, crit| [miss, hit, crit].map(ExactPmf::of_float);
        Terms {
            rows: params
                .rows
                .iter()
                .map(|row| exact(&row.miss, &row.hit, &row.crit))
                .collect(),
            riders: params
                .riders
                .iter()
                .map(|rider| {
                    rider
                        .by_level
                        .iter()
                        .map(|damage| exact(&damage.miss, &damage.hit, &damage.crit))
                        .collect()
                })
                .collect(),
            odds: params
                .rows
                .iter()
                .map(|row| {
                    [RollMode::Normal, RollMode::Advantage].map(|mode| {
                        AcLanes::from_fn(|ac| {
                            exact_odds(AttackRoll {
                                bonus: row.to_hit,
                                ac,
                                crit_on: row.crit_on,
                                mode,
                            })
                        })
                    })
                })
                .collect(),
        }
    }

    fn term(&self, term: Term) -> &ExactPmf {
        match term {
            Term::Row { row, outcome } => &self.rows[usize::from(row)][index_of(outcome)],
            Term::Rider {
                rider,
                slot,
                outcome,
            } => &self.riders[usize::from(rider)][entry_of(slot)][index_of(outcome)],
        }
    }

    fn odds(&self, row: u8, advantage: bool, ac: i32) -> &ByOutcome<Ratio> {
        &self.odds[usize::from(row)][usize::from(advantage)][ac]
    }
}

fn index_of(outcome: Outcome) -> usize {
    Outcome::ALL
        .iter()
        .position(|&o| o == outcome)
        .expect("every outcome is in Outcome::ALL")
}

/// `Tape × Rational`: the Moments algebra's backward pass in exact arithmetic, at every
/// Lane.
///
/// At a `Decide` node it takes the option with the highest exact E, ties going to the
/// lowest index ([`Rational::new`]), or the option a recorded Policy takes
/// ([`Rational::following`]). Options can tie in E exactly and differ in E² (the fixture
/// crusader-5 has such nodes), where float rounding may pick either, so E² is compared
/// under the float pass's own Policy, and E against the exact optimum too.
#[derive(Debug)]
pub struct Rational {
    terms: Terms,
    /// The exact moments of each term, by the same indices as `terms`.
    rows: Vec<ByOutcome<ExactMoments>>,
    riders: Vec<Vec<ByOutcome<ExactMoments>>>,
    /// The Policy followed at each `Decide` node; None to take the exact optimum.
    policy: Option<Policy>,
}

impl Rational {
    /// The algebra reading `params`' terms exactly, taking the exact optimum at each
    /// `Decide` node.
    pub fn new(params: &KitParams) -> Rational {
        let terms = Terms::new(params);
        let moments = |pmfs: &ByOutcome<ExactPmf>| -> ByOutcome<ExactMoments> {
            std::array::from_fn(|i| ExactMoments::of(&pmfs[i]))
        };
        Rational {
            rows: terms.rows.iter().map(moments).collect(),
            riders: terms
                .riders
                .iter()
                .map(|entries| entries.iter().map(moments).collect())
                .collect(),
            terms,
            policy: None,
        }
    }

    /// As [`Rational::new`], but taking at each `Decide` node the option `policy`, recorded
    /// on the Tape the pass runs over, takes.
    pub fn following(params: &KitParams, policy: Policy) -> Rational {
        Rational {
            policy: Some(policy),
            ..Rational::new(params)
        }
    }

    fn term(&self, term: Term) -> &ExactMoments {
        match term {
            Term::Row { row, outcome } => &self.rows[usize::from(row)][index_of(outcome)],
            Term::Rider {
                rider,
                slot,
                outcome,
            } => &self.riders[usize::from(rider)][entry_of(slot)][index_of(outcome)],
        }
    }
}

impl Algebra for Rational {
    type Value = AcLanes<ExactMoments>;

    fn leaf(&self) -> Self::Value {
        AcLanes::from_fn(|_| ExactMoments {
            mean: Ratio::zero(),
            second: Ratio::zero(),
        })
    }

    fn edge(&self, terms: &[Term], to: &Self::Value) -> Self::Value {
        AcLanes::from_fn(|ac| {
            terms.iter().fold(to[ac].clone(), |rest, &term| {
                rest.add_independent(self.term(term))
            })
        })
    }

    fn cross(&self, _boundary: Boundary, next: Self::Value) -> Self::Value {
        next
    }

    fn chance(&self, row: u8, advantage: bool, outcomes: [Self::Value; 3]) -> Self::Value {
        AcLanes::from_fn(|ac| {
            let odds = self.terms.odds(row, advantage, ac);
            let mut mixed = ExactMoments {
                mean: Ratio::zero(),
                second: Ratio::zero(),
            };
            for (p, outcome) in odds.iter().zip(&outcomes) {
                mixed.mean += p * &outcome[ac].mean;
                mixed.second += p * &outcome[ac].second;
            }
            mixed
        })
    }

    fn decide(&mut self, node: NodeIx, options: Vec<Self::Value>) -> Self::Value {
        AcLanes::from_fn(|ac| {
            let choice = match &self.policy {
                Some(policy) => policy
                    .choice(node, ac)
                    .expect("the Policy chose at every Decide node"),
                None => (1..options.len()).fold(0, |best, i| {
                    if options[i][ac].mean > options[best][ac].mean {
                        i
                    } else {
                        best
                    }
                }),
            };
            options[choice][ac].clone()
        })
    }
}

/// The entry of `RiderParams::by_level` a rider step spending a slot of level `slot` reads:
/// 0 for no slot, `level − 1` for a slot.
fn entry_of(slot: Option<u8>) -> usize {
    slot.map_or(0, |level| usize::from(level) - 1)
}

/// What an exact forward pass gives at one Lane, as `tape::Forward` does.
#[derive(Debug, Clone, PartialEq)]
pub struct ExactForward {
    /// For each encounter, and each of its rounds, the distribution of the total from the
    /// encounter's start to the round's end.
    pub by_encounter: Vec<Vec<ExactPmf>>,
    /// The distribution of one round of the horizon, each equally likely.
    pub one_round: ExactPmf,
}

/// The exact forward pass over `tape` from `root` at Lane `ac`, under `policy`, recorded
/// on `tape`: what `tape::Pmf::forward` gives, in exact arithmetic.
///
/// # Panics
/// If `policy` has no choice at a `Decide` node the pass reaches, or `ac` has no Lane.
pub fn forward(
    params: &KitParams,
    tape: &Tape,
    root: NodeIx,
    policy: &Policy,
    ac: i32,
) -> ExactForward {
    let pass = Pass {
        terms: Terms::new(params),
        tape,
        policy,
        ac,
    };
    let mut by_encounter: Vec<Vec<ExactPmf>> = Vec::new();
    let mut each_round = Vec::new();
    let mut starts = vec![(root, ExactPmf::point(0))];
    let mut crossed = Boundary::Encounter;
    while !starts.is_empty() {
        // The round's own damage: from nothing, each start with only its mass.
        let fresh: Vec<(NodeIx, ExactPmf)> = starts
            .iter()
            .map(|(node, so_far)| {
                (
                    *node,
                    ExactPmf::mix(&[(so_far.mass(), &ExactPmf::point(0))]),
                )
            })
            .collect();
        // A new encounter's total starts from nothing too.
        if matches!(crossed, Boundary::Encounter | Boundary::ShortRest) {
            starts.clone_from(&fresh);
            by_encounter.push(Vec::new());
        }
        each_round.push(total(&pass.round(fresh)));
        let ended = pass.round(starts);
        by_encounter
            .last_mut()
            .expect("the first round starts an encounter")
            .push(total(&ended));
        starts = Vec::new();
        crossed = Boundary::End;
        for (node, so_far) in ended {
            if let NodeKind::Boundary(boundary) = tape.kind(node) {
                crossed = boundary;
                starts.push((tape.edges(node)[0].to(), so_far));
            }
        }
    }
    let rounds = BigInt::from(each_round.len());
    let share = Ratio::new(BigInt::from(1), rounds);
    let shares: Vec<(Ratio, &ExactPmf)> = each_round.iter().map(|d| (share.clone(), d)).collect();
    ExactForward {
        by_encounter,
        one_round: ExactPmf::mix(&shares),
    }
}

/// Every share added together.
fn total(shares: &[(NodeIx, ExactPmf)]) -> ExactPmf {
    let one = Ratio::from_integer(BigInt::from(1));
    let all: Vec<(Ratio, &ExactPmf)> = shares.iter().map(|(_, d)| (one.clone(), d)).collect();
    ExactPmf::mix(&all)
}

/// One forward pass's inputs.
struct Pass<'a> {
    terms: Terms,
    tape: &'a Tape,
    policy: &'a Policy,
    ac: i32,
}

impl Pass<'_> {
    /// The edges the pass follows from `node`, each with its weight: every outcome of a
    /// roll with non-zero odds, and the Policy's choice at a decision.
    fn followed(&self, node: NodeIx) -> Vec<(Ratio, &Edge)> {
        let edges = self.tape.edges(node);
        match self.tape.kind(node) {
            NodeKind::Leaf | NodeKind::Boundary(_) => Vec::new(),
            NodeKind::Chance { row, advantage } => self
                .terms
                .odds(row, advantage, self.ac)
                .iter()
                .zip(edges)
                .filter(|(p, _)| !p.is_zero())
                .map(|(p, edge)| (p.clone(), edge))
                .collect(),
            NodeKind::Decide => {
                let choice = self
                    .policy
                    .choice(node, self.ac)
                    .expect("the Policy chose at every Decide node");
                vec![(Ratio::from_integer(BigInt::from(1)), &edges[choice])]
            }
        }
    }

    /// Plays one round from `starts`, each with its share of the damage so far, and
    /// returns its ended turns with theirs. A node is played once every node of the round
    /// that leads to it has been, so it holds its whole share.
    fn round(&self, starts: Vec<(NodeIx, ExactPmf)>) -> Vec<(NodeIx, ExactPmf)> {
        // How many followed edges of the round lead to each node. Only looked up.
        let mut parents: HashMap<NodeIx, usize> = HashMap::new();
        let mut to_visit: Vec<NodeIx> = starts.iter().map(|(node, _)| *node).collect();
        let mut seen: HashSet<NodeIx> = HashSet::new();
        while let Some(node) = to_visit.pop() {
            if !seen.insert(node) {
                continue;
            }
            for (_, edge) in self.followed(node) {
                *parents.entry(edge.to()).or_insert(0) += 1;
                to_visit.push(edge.to());
            }
        }
        // Each node's share so far. Only looked up.
        let mut held: HashMap<NodeIx, ExactPmf> = HashMap::new();
        let mut ready = Vec::new();
        for (node, share) in starts {
            // Two ended turns can cross to the same start: it is ready once.
            if !held.contains_key(&node) && !parents.contains_key(&node) {
                ready.push(node);
            }
            add(&mut held, node, share);
        }
        let mut ended = Vec::new();
        while let Some(node) = ready.pop() {
            let so_far = held.remove(&node).expect("a ready node holds its share");
            let followed = self.followed(node);
            if followed.is_empty() {
                ended.push((node, so_far));
                continue;
            }
            for (weight, edge) in followed {
                let along = self
                    .tape
                    .terms(edge)
                    .iter()
                    .fold(so_far.clone(), |d, &term| d.convolve(self.terms.term(term)));
                add(&mut held, edge.to(), ExactPmf::mix(&[(weight, &along)]));
                let left = parents.get_mut(&edge.to()).expect("counted above");
                *left -= 1;
                if *left == 0 {
                    ready.push(edge.to());
                }
            }
        }
        ended
    }
}

/// Adds `share` to what `node` holds.
fn add(held: &mut HashMap<NodeIx, ExactPmf>, node: NodeIx, share: ExactPmf) {
    let one = Ratio::from_integer(BigInt::from(1));
    let merged = match held.remove(&node) {
        Some(before) => ExactPmf::mix(&[(one.clone(), &before), (one, &share)]),
        None => share,
    };
    held.insert(node, merged);
}
