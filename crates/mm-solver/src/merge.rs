//! Merging Job results into a Solve's result (ADR-0050).

use std::cmp::Ordering;

use mm_core::{Build, RulingSet};
use mm_engine::ReliabilityBand;
use serde::Serialize;

use crate::job::{JobOut, Options};
use crate::lattice::FactorClasses;

/// A lattice entry scored at the Query's grid point: its canonical Build, its E (the DPR
/// the Query ranks by), SD and Reliability Band there, and the Rulings it read with their
/// options (ADR-0006).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ranked {
    pub build: Build,
    /// The entry's rows: the factor classes whose Builds share the kit, the canonical
    /// Build's first. Their other members are its DPR-neutral alternatives.
    pub rows: Vec<FactorClasses>,
    pub dpr: f64,
    pub sd: f64,
    pub band: ReliabilityBand,
    pub rulings: RulingSet,
}

/// A Solve's result: the top K lattice entries, best first.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SolveResult {
    pub ranked: Vec<Ranked>,
}

/// The results merged so far: the best K of them, and how many Jobs' results they hold.
#[derive(Debug, Clone)]
pub struct Merge {
    top: usize,
    merged: usize,
    best: Vec<Ranked>,
}

impl Merge {
    /// Nothing merged yet, keeping the top `options.top`.
    pub fn new(options: &Options) -> Merge {
        Merge {
            top: options.top.get(),
            merged: 0,
            best: Vec::new(),
        }
    }
}

/// The ranking order: higher E first, and equal E in canonical `Build` order. It is a total
/// order on distinct entries, so the top K of any chunking of the plan are the same
/// entries in the same order.
fn rank(a: &Ranked, b: &Ranked) -> Ordering {
    b.dpr.total_cmp(&a.dpr).then_with(|| a.build.cmp(&b.build))
}

/// Folds `out`, the result of the plan's Job `chunk_ix`, into `acc`.
///
/// # Panics
/// Unless Jobs are merged in chunk order, each once: `chunk_ix` must be the number of Jobs
/// merged so far.
pub fn merge(acc: &mut Merge, out: JobOut, chunk_ix: usize) {
    assert_eq!(chunk_ix, acc.merged, "Jobs merge in chunk order");
    acc.merged += 1;
    acc.best.extend(out.ranked);
    acc.best.sort_by(rank);
    acc.best.truncate(acc.top);
}

/// The result `acc` holds: the top K of every Job merged so far.
pub fn snapshot(acc: &Merge) -> SolveResult {
    SolveResult {
        ranked: acc.best.clone(),
    }
}
