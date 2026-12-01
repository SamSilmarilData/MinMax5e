//! The Pmf algebra (architecture §2.4), an algebra in that table's sense but not an
//! implementation of [`Algebra`](super::Algebra), which is backward: a forward pass from a
//! root under a recorded [`Policy`], carrying each reached node's share of the Damage
//! Distribution of the damage dealt so far (research 03 §3.1). It gives, at one Lane, the
//! distribution of the total from each encounter's start after each of its rounds, and of
//! one round's own damage.
//!
//! Rounds and encounters are Tape structure: a round ends at its turns' ended nodes, a
//! [`NodeKind::Boundary`] or the day's [`NodeKind::Leaf`], and a new encounter starts
//! after a [`Boundary::Encounter`] or [`Boundary::ShortRest`].
//!
//! The pass is the interpreter's forward pass (`interp::Dp::forward`) step for step: the
//! same rounds played twice, the same layers, the same order of entries, the same
//! skipped outcomes. On a plain, unreduced Tape a node is the interpreter's state, the
//! ended turn included (a [`NodeKind::Boundary`] or [`NodeKind::Leaf`], where the
//! interpreter merges the paths that end a turn alike before crossing), so the two add the
//! same distributions in the same order and give the same bits.
//!
//! So `evaluate` runs it on that Tape alone. On a canonical or reduced Tape, merged nodes
//! add the same masses in another order: a one-off probe in #95 found the Floor and Kill
//! probability off by up to 2e-15 relative, and no test pins that figure.
//!
//! `scaled` and `Frontier` copy the interpreter's, keyed by node instead of state, on
//! purpose: the interpreter is the Tape's reference (ADR-0056), so it shares no code with
//! the pass it checks.

use mm_dice::{AcLanes, OutcomeOdds};
use rustc_hash::FxHashMap;

use super::{NodeIx, NodeKind, Policy, Tape, Term};
use crate::kit::KitParams;
use crate::tables::{self, by_outcome, dealt, level_index, outcome_index, weights};
use crate::turn::Boundary;

/// The Pmf algebra over one kit's Kit Params.
#[derive(Debug)]
pub struct Pmf<'a> {
    params: &'a KitParams,
    /// Per row, the odds of each outcome at each Lane, without and with advantage a hit
    /// has granted.
    odds: Vec<[AcLanes<OutcomeOdds>; 2]>,
}

/// What a forward pass gives at one Lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Forward {
    /// For each encounter, and each of its rounds, the Damage Distribution of the total
    /// from the encounter's start to the round's end.
    pub by_encounter: Vec<Vec<mm_dice::Pmf>>,
    /// The Damage Distribution of one round of the horizon, each equally likely: the
    /// mixture of every round's own damage.
    pub one_round: mm_dice::Pmf,
}

impl<'a> Pmf<'a> {
    /// The algebra reading `params`' terms and odds.
    pub fn new(params: &'a KitParams) -> Pmf<'a> {
        Pmf {
            params,
            odds: tables::row_odds(params),
        }
    }

    /// The forward pass over `tape` from `root` at Lane `ac`, under `policy`. Each round
    /// is played twice, from the damage so far and from nothing.
    ///
    /// # Panics
    /// If `policy` has no choice at a `Decide` node the pass reaches, or `ac` has no Lane.
    pub fn forward(&self, tape: &Tape, root: NodeIx, policy: &Policy, ac: i32) -> Forward {
        let mut by_encounter: Vec<Vec<mm_dice::Pmf>> = Vec::new();
        let mut each_round = Vec::new();
        let mut starts = Frontier::default();
        starts.add(root, mm_dice::Pmf::point(0));
        // The boundary the last round crossed; the first round starts an encounter.
        let mut crossed = Boundary::Encounter;
        while !starts.is_empty() {
            // The round's own damage: the same start nodes, each holding only its mass.
            let mut fresh = Frontier::default();
            for (node, so_far) in &starts.entries {
                fresh.add(*node, scaled(so_far.mass(), &mm_dice::Pmf::point(0)));
            }
            // A new encounter is a fresh target: its total starts from nothing too.
            if matches!(crossed, Boundary::Encounter | Boundary::ShortRest) {
                starts = fresh.clone();
                by_encounter.push(Vec::new());
            }
            each_round.push(self.play_round(tape, policy, ac, fresh).total());
            let ended = self.play_round(tape, policy, ac, starts);
            by_encounter
                .last_mut()
                .expect("the first round starts an encounter")
                .push(ended.total());
            // Every ended turn before the day's end crosses its boundary to the next start.
            starts = Frontier::default();
            crossed = Boundary::End;
            for (node, so_far) in ended.entries {
                if let NodeKind::Boundary(boundary) = tape.kind(node) {
                    crossed = boundary;
                    starts.add(tape.edges(node)[0].to, so_far);
                }
            }
        }
        let share = 1.0 / f64::from(u32::try_from(each_round.len()).expect("rounds fit a u32"));
        let rounds: Vec<(f64, &mm_dice::Pmf)> = each_round.iter().map(|d| (share, d)).collect();
        Forward {
            by_encounter,
            one_round: mm_dice::Pmf::mix(&rounds),
        }
    }

    /// Plays one round at Lane `ac` under `policy` from `starts`, and returns its ended
    /// turns, each with its share of the damage so far.
    fn play_round(&self, tape: &Tape, policy: &Policy, ac: i32, starts: Frontier) -> Frontier {
        let mut ended = Frontier::default();
        let mut frontier = starts;
        while !frontier.is_empty() {
            let mut next = Frontier::default();
            for (node, so_far) in frontier.entries {
                let edges = tape.edges(node);
                match tape.kind(node) {
                    NodeKind::Leaf | NodeKind::Boundary(_) => ended.add(node, so_far),
                    NodeKind::Chance { row, advantage } => {
                        let odds = &self.odds[usize::from(row)][usize::from(advantage)];
                        let weights = weights(odds[ac]);
                        for (weight, edge) in weights.into_iter().zip(edges) {
                            if weight == 0.0 {
                                continue;
                            }
                            next.add(
                                edge.to,
                                scaled(
                                    weight,
                                    &self
                                        .along(tape.terms(edge), &so_far)
                                        .unwrap_or_else(|| so_far.clone()),
                                ),
                            );
                        }
                    }
                    NodeKind::Decide => {
                        let choice = policy
                            .choice(node, ac)
                            .expect("the Policy chose at every Decide node");
                        let edge = &edges[choice];
                        let after = self.along(tape.terms(edge), &so_far).unwrap_or(so_far);
                        next.add(edge.to, after);
                    }
                }
            }
            frontier = next;
        }
        ended
    }

    /// `so_far` with the damage of `terms` added, in order; None if there are none, so a
    /// caller that owns `so_far` can pass it on uncopied.
    fn along(&self, terms: &[Term], so_far: &mm_dice::Pmf) -> Option<mm_dice::Pmf> {
        let (&first, rest) = terms.split_first()?;
        Some(
            rest.iter()
                .fold(so_far.convolve(self.term(first)), |so_far, &term| {
                    so_far.convolve(self.term(term))
                }),
        )
    }

    fn term(&self, term: Term) -> &mm_dice::Pmf {
        match term {
            Term::Row { row, outcome } => {
                dealt(&self.params.rows[usize::from(row)])[outcome_index(outcome)]
            }
            Term::Rider {
                rider,
                slot,
                outcome,
            } => by_outcome(&self.params.riders[usize::from(rider)].by_level[level_index(slot)])
                [outcome_index(outcome)],
        }
    }
}

/// `dist` with every mass multiplied by `weight`: a mix of one branch.
fn scaled(weight: f64, dist: &mm_dice::Pmf) -> mm_dice::Pmf {
    mm_dice::Pmf::mix(&[(weight, dist)])
}

/// The reached nodes of one step of the forward pass, each with its share of the
/// distribution of damage so far. Entries stay in the order they were first reached, so
/// the sums run in a fixed order on every target (ADR-0050); the index is only looked up.
#[derive(Clone, Default)]
struct Frontier {
    entries: Vec<(NodeIx, mm_dice::Pmf)>,
    index: FxHashMap<NodeIx, usize>,
}

impl Frontier {
    /// Adds `share` to what `node` already holds: a mix with weight 1 adds partial
    /// distributions.
    fn add(&mut self, node: NodeIx, share: mm_dice::Pmf) {
        if let Some(&i) = self.index.get(&node) {
            let held = &mut self.entries[i].1;
            let merged = mm_dice::Pmf::mix(&[(1.0, &*held), (1.0, &share)]);
            *held = merged;
        } else {
            self.index.insert(node, self.entries.len());
            self.entries.push((node, share));
        }
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every entry's share added together.
    fn total(&self) -> mm_dice::Pmf {
        let shares: Vec<(f64, &mm_dice::Pmf)> =
            self.entries.iter().map(|(_, d)| (1.0, d)).collect();
        mm_dice::Pmf::mix(&shares)
    }
}
