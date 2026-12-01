//! The Candidate pool (GLOSSARY.md, **Candidate pool**; ADR-0053): every Candidate in the
//! top N at some point of the Query's Encounter grid, each with its E at every point, and
//! the Lenses that rank it.
//!
//! # Why it is exact
//!
//! A Candidate's E at a point is its kit's E there
//! ([`TapeCache::expected`](mm_engine::TapeCache::expected)), so a value read from the pool
//! is the one a fresh `evaluate` gives. Which Candidates it holds is exact too: at each
//! point the top N, ranked by E and then canonical Build, of every kit screened, and
//! branch-and-bound prunes a kit only if its bound is below the N-th best E screened at
//! every point (the `job` module's doc). Equal E ranks by canonical Build, a total order,
//! so the top N at each point are the same Candidates whatever order the Jobs found them
//! in. That holds for an unbudgeted Solve: a budget leaves kits neither screened nor
//! pruned, so a budgeted pool is the best found, and the result's
//! [`Optimality`](crate::Optimality) speaks only for the top K by E at the Query's grid
//! point.
//!
//! The pool keeps a Candidate in the top N at any one point: its values at the others are
//! what a slider moving there reads, and the top N at each point are all in the pool, so
//! ranking the pool at any point gives that point's top N.
//!
//! # Lenses
//!
//! A [`Lens`] re-ranks the pool at a point (GLOSSARY.md, **Lens**) and never changes a
//! value in it:
//!
//! - **Expected**: by E there, highest first.
//! - **Robust**: by minimax regret over a range of ACs at the point's horizon, advantage
//!   state and resistance (Kouvelis and Yu's criterion, research 15 §4). A Candidate's
//!   regret at an AC is the best E in the pool there less its own; its regret over the
//!   range is the largest of those, and the Lens ranks the smallest first, then by E at
//!   the point. Without a budget, the best E at each AC is the best of every kit, since
//!   the pool holds each point's top N; the Robust optimum is the pool's, not the whole
//!   lattice's, as ADR-0053 decides: a kit outside the top N at every AC of the range is
//!   left out of it.

use std::cmp::Ordering;
use std::ops::RangeInclusive;

use mm_core::Build;
use serde::Serialize;

use crate::diversity::BuildSignature;
use crate::grid::{Grid, GridPoint, GridValues};
use crate::lattice::FactorClasses;
use crate::merge::Ranked;

/// A lattice entry scored over the Encounter grid by the screen tier (ADR-0020): its
/// canonical Build and rows, and its E at every grid point. Its SD, Reliability Band and
/// Rulings read are the exact tier's, for the shown Builds only ([`Exact`](crate::Exact)).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Candidate {
    pub build: Build,
    /// The entry's rows: the factor classes whose Builds share the kit, the canonical
    /// Build's first. Their other members are its DPR-neutral alternatives.
    pub rows: Vec<FactorClasses>,
    /// E at every point of the Query's Encounter grid.
    pub e: GridValues,
    pub signature: BuildSignature,
}

/// A Candidate as a Lens ranks it at a grid point ([`Pool::rank`]), with its regret under
/// the Robust Lens; none under the Expected Lens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ranking<'p> {
    pub candidate: &'p Candidate,
    pub regret: Option<f64>,
}

/// How the pool is ranked at a grid point (the module doc's "Lenses").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Lens {
    /// By E at the point.
    #[default]
    Expected,
    /// By minimax regret over `acs` at the point's horizon, advantage state and
    /// resistance.
    Robust { acs: RangeInclusive<i32> },
}

/// The Candidate pool: the Candidates in the top `size` at some point of `grid`, in
/// canonical Build order.
#[derive(Debug, Clone, PartialEq)]
pub struct Pool {
    grid: Grid,
    size: usize,
    candidates: Vec<Candidate>,
}

/// The larger of two figures, compared explicitly (`clippy.toml` bans `f64::max`).
pub(crate) fn larger(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// The ranking order at one grid point: higher E first, and equal E in canonical `Build`
/// order.
fn by_e(point: GridPoint, a: &Candidate, b: &Candidate) -> Ordering {
    b.e.at(point)
        .total_cmp(&a.e.at(point))
        .then_with(|| a.build.cmp(&b.build))
}

impl Ranking<'_> {
    /// Its Candidate's E at `point`, a point of the pool's grid.
    pub fn e(&self, point: GridPoint) -> f64 {
        self.candidate.e.at(point)
    }

    /// Its Candidate as the result shows it at `point`, with its regret under the Lens,
    /// and no exact figures or Sidegrades yet: `snapshot` adds those.
    pub(crate) fn shown(&self, point: GridPoint) -> Ranked {
        let candidate = self.candidate;
        Ranked {
            build: candidate.build.clone(),
            rows: candidate.rows.clone(),
            signature: candidate.signature.clone(),
            relevance: 1.0,
            dpr: candidate.e.at(point),
            by_ac: candidate.e.lanes(point).to_vec(),
            regret: self.regret,
            exact: None,
            sidegrades: Vec::new(),
        }
    }
}

impl Pool {
    /// An empty pool keeping the top `size` at each point of `grid`.
    pub fn new(grid: Grid, size: usize) -> Pool {
        Pool {
            grid,
            size,
            candidates: Vec::new(),
        }
    }

    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// How many Candidates it keeps at each grid point.
    pub fn size(&self) -> usize {
        self.size
    }

    /// Its Candidates, in canonical Build order.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// Its Candidates, in canonical Build order, without the pool.
    pub(crate) fn into_candidates(self) -> Vec<Candidate> {
        self.candidates
    }

    /// Adds `more`, Candidates of other entries than its own, and keeps only those in the
    /// top `size` at some grid point.
    pub(crate) fn add(&mut self, more: impl IntoIterator<Item = Candidate>) {
        let mut all = std::mem::take(&mut self.candidates);
        all.extend(more);
        all.sort_by(|a, b| a.build.cmp(&b.build));
        let mut keep = vec![false; all.len()];
        let mut order: Vec<usize> = (0..all.len()).collect();
        for point in self.grid.points() {
            order.sort_by(|&a, &b| by_e(point, &all[a], &all[b]));
            for &i in order.iter().take(self.size) {
                keep[i] = true;
            }
        }
        self.candidates = all
            .into_iter()
            .zip(keep)
            .filter_map(|(candidate, kept)| kept.then_some(candidate))
            .collect();
    }

    /// The incumbent at every grid point: the `size`-th best E there, or −∞ while fewer
    /// Candidates are held.
    pub fn incumbents(&self) -> GridValues {
        let mut column: Vec<f64> = Vec::with_capacity(self.candidates.len());
        GridValues::from_index(self.grid.len(), |i| {
            column.clear();
            column.extend(self.candidates.iter().map(|c| c.e.get(i)));
            column.sort_by(|a, b| b.total_cmp(a));
            column
                .get(self.size - 1)
                .copied()
                .unwrap_or(f64::NEG_INFINITY)
        })
    }

    /// The Candidates ranked by `lens` at `point`, best first, each with its regret under
    /// the Robust Lens. `point` is a point of the pool's grid.
    ///
    /// # Panics
    /// If a Robust range has an AC with no Lane.
    pub fn rank(&self, point: GridPoint, lens: &Lens) -> Vec<Ranking<'_>> {
        let mut ranked: Vec<Ranking<'_>> = match lens {
            Lens::Expected => (self.candidates.iter())
                .map(|candidate| Ranking {
                    candidate,
                    regret: None,
                })
                .collect(),
            Lens::Robust { acs } => {
                let best: Vec<(i32, f64)> = acs
                    .clone()
                    .map(|ac| {
                        let best = self
                            .candidates
                            .iter()
                            .map(|c| c.e.at(point.with_ac(ac)))
                            .fold(f64::NEG_INFINITY, larger);
                        (ac, best)
                    })
                    .collect();
                self.candidates
                    .iter()
                    .map(|candidate| {
                        let regret = best
                            .iter()
                            .map(|&(ac, best)| best - candidate.e.at(point.with_ac(ac)))
                            .fold(f64::NEG_INFINITY, larger);
                        Ranking {
                            candidate,
                            regret: Some(regret),
                        }
                    })
                    .collect()
            }
        };
        ranked.sort_by(|a, b| {
            let regret = match (a.regret, b.regret) {
                (Some(ra), Some(rb)) => ra.total_cmp(&rb),
                _ => Ordering::Equal,
            };
            regret.then_with(|| by_e(point, a.candidate, b.candidate))
        });
        ranked
    }
}
