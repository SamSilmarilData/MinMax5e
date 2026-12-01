//! Merging Job results into a Solve's result (ADR-0050).

use std::cmp::Ordering;

use mm_core::{Build, RulingSet};
use mm_engine::ReliabilityBand;
use serde::Serialize;

use crate::job::{JobOut, JobPlan, Options, Unexplored};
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

/// A Solve's result: the top K lattice entries, best first, and whether they are proven
/// to be the top K.
///
/// `mm-cli solve --format ron` prints it whole, so a field added here changes the solve
/// snapshots in `crates/mm-cli/tests/snapshots/`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SolveResult {
    pub ranked: Vec<Ranked>,
    pub optimality: Optimality,
}

/// Whether a Solve's top K are proven (research 05 §6, architecture §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Optimality {
    /// Every kit of the lattice was screened or pruned by its bound.
    Proven,
    /// A budget left kits unexplored, and the highest of their bounds is above the K-th
    /// shown E. The Optimality gap is that bound's excess over the K-th E, relative to it:
    /// no unexplored kit's E is above the K-th E times `1 + gap`. It is infinite when
    /// fewer than K kits were screened, or the K-th E is not above 0.
    BestFound { gap: f64 },
}

/// What a Solve's Jobs did: how many lattice entries they screened and pruned, how many a
/// budget left out of the plan, and how loose the bounds of the screened ones were.
///
/// Pruning depends on the hints each Job was given, so these figures are a trajectory's,
/// not the result's: they can differ between executors and chunkings (ADR-0050), and on
/// the `Inline` executor they are deterministic.
#[derive(Debug, Clone, PartialEq, Default, Serialize)]
pub struct Work {
    pub screened: usize,
    pub pruned: usize,
    /// Set by the [`Merge`] from the plan; a Job's own work leaves it at 0.
    pub unexplored: usize,
    pub slack: Slack,
}

/// The bound slack of the screened kits: each one's `(bound − E) / bound` at the Query's
/// grid point, 0 for a bound of 0. A valid bound keeps it in `[0, 1)`; 0 is a tight bound.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Slack {
    /// The smallest, or +∞ before any kit is screened.
    pub least: f64,
    /// The largest, or −∞ before any kit is screened.
    pub most: f64,
}

impl Default for Slack {
    fn default() -> Slack {
        Slack {
            least: f64::INFINITY,
            most: f64::NEG_INFINITY,
        }
    }
}

impl Slack {
    /// Widens the range to take in `least` to `most`.
    fn widen(&mut self, least: f64, most: f64) {
        if least < self.least {
            self.least = least;
        }
        if most > self.most {
            self.most = most;
        }
    }
}

impl Work {
    /// Counts a kit screened with bound `bound` and E `e`.
    pub(crate) fn screened(&mut self, bound: f64, e: f64) {
        self.screened += 1;
        let slack = if bound > 0.0 {
            (bound - e) / bound
        } else {
            0.0
        };
        self.slack.widen(slack, slack);
    }

    /// Adds `other`'s counts to these.
    fn add(&mut self, other: &Work) {
        self.screened += other.screened;
        self.pruned += other.pruned;
        self.unexplored += other.unexplored;
        self.slack.widen(other.slack.least, other.slack.most);
    }
}

/// The `top`-th of `best`, Es sorted highest first, or −∞ if it holds fewer: the
/// incumbent branch-and-bound prunes by.
pub(crate) fn kth(mut best: impl Iterator<Item = f64>, top: usize) -> f64 {
    best.nth(top - 1).unwrap_or(f64::NEG_INFINITY)
}

/// The results merged so far: the best K of them, how many Jobs' results they hold, the
/// work done, and what the plan's budget left out.
#[derive(Debug, Clone)]
pub struct Merge {
    top: usize,
    merged: usize,
    best: Vec<Ranked>,
    work: Work,
    unexplored: Unexplored,
}

impl Merge {
    /// Nothing merged yet from `plan`'s Jobs, keeping the top `options.top`.
    pub fn new(plan: &JobPlan, options: &Options) -> Merge {
        Merge {
            top: options.top.get(),
            merged: 0,
            best: Vec::new(),
            work: Work {
                unexplored: plan.unexplored.kits,
                ..Work::default()
            },
            unexplored: plan.unexplored,
        }
    }

    /// The incumbent: the K-th best E merged so far, or −∞ before there are K. It is the
    /// hint [`run_job`](crate::run_job) prunes by.
    pub fn incumbent(&self) -> f64 {
        kth(self.best.iter().map(|ranked| ranked.dpr), self.top)
    }

    /// The work the Jobs merged so far did.
    pub fn work(&self) -> &Work {
        &self.work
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
    acc.work.add(&out.work);
    acc.best.extend(out.ranked);
    acc.best.sort_by(rank);
    acc.best.truncate(acc.top);
}

/// The result `acc` holds: the top K of every Job merged so far, and their Optimality,
/// which is final once every Job is merged. The top K are proven if no kit was left
/// unexplored, or every unexplored bound is below the incumbent, as pruning has it.
pub fn snapshot(acc: &Merge) -> SolveResult {
    let incumbent = acc.incumbent();
    let unexplored = acc.unexplored;
    let optimality = if unexplored.kits == 0 || unexplored.bound < incumbent {
        Optimality::Proven
    } else if incumbent > 0.0 {
        Optimality::BestFound {
            gap: (unexplored.bound - incumbent) / incumbent,
        }
    } else {
        Optimality::BestFound { gap: f64::INFINITY }
    };
    SolveResult {
        ranked: acc.best.clone(),
        optimality,
    }
}
