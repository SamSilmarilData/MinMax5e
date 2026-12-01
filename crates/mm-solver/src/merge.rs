//! Merging Job results into a Solve's result (ADR-0050).

use mm_core::{Build, Query, RulingSet};
use mm_engine::ReliabilityBand;
use serde::Serialize;

use crate::grid::{GridPoint, GridValues};
use crate::job::{JobOut, JobPlan, Options, Unexplored};
use crate::lattice::FactorClasses;
use crate::pool::{Candidate, Lens, Lens::Expected, Pool};

/// A Candidate as the result shows it, ranked by the Lens at the Query's grid point: its
/// canonical Build, its E (the DPR the Query ranks by), SD and Reliability Band there, its
/// E across AC 10–25 at the Query's horizon, advantage state and resistance, its regret
/// under the Robust Lens, and the Rulings it read with their options (ADR-0006).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ranked {
    pub build: Build,
    /// The entry's rows: the factor classes whose Builds share the kit, the canonical
    /// Build's first. Their other members are its DPR-neutral alternatives.
    pub rows: Vec<FactorClasses>,
    pub dpr: f64,
    pub sd: f64,
    pub band: ReliabilityBand,
    /// E at each Lane, in increasing AC.
    pub by_ac: Vec<f64>,
    /// The largest shortfall from the pool's best E over the Robust Lens's ACs; none
    /// under the Expected Lens.
    pub regret: Option<f64>,
    pub rulings: RulingSet,
}

/// A Solve's result: the top K of the Candidate pool by the Lens at the Query's grid
/// point, best first; whether the Expected Lens's top K there are proven; and the pool.
///
/// `mm-cli solve --format ron` prints it whole but for the pool, so a field added here
/// changes the solve snapshots in `crates/mm-cli/tests/snapshots/`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SolveResult {
    pub ranked: Vec<Ranked>,
    pub optimality: Optimality,
    /// Too large to print: E at every grid point of each of its Candidates.
    #[serde(skip)]
    pub pool: Pool,
}

/// Whether a Solve's top K by E at the Query's grid point are proven (research 05 §6,
/// architecture §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum Optimality {
    /// Every kit of the lattice was screened or pruned by its bounds, so the pool is the
    /// top N at every grid point.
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

/// The results merged so far: the Candidate pool they make, how many Jobs' results they
/// hold, the work done, and what the plan's budget left out; and what the result shows,
/// the top K at the Query's grid point by the Lens.
#[derive(Debug, Clone)]
pub struct Merge {
    top: usize,
    lens: Lens,
    point: GridPoint,
    merged: usize,
    pool: Pool,
    work: Work,
    unexplored: Unexplored,
}

impl Merge {
    /// Nothing merged yet from the Jobs of `plan`, `query`'s plan under `options`.
    ///
    /// # Panics
    /// If the Query's horizon is not on its own grid: never, as `Grid::of` covers it.
    pub fn new(query: &Query, plan: &JobPlan, options: &Options) -> Merge {
        let grid = crate::Grid::of(query);
        Merge {
            top: options.top.get(),
            lens: options.lens.clone(),
            point: grid.point_of(query),
            merged: 0,
            pool: Pool::new(grid, options.pool_size()),
            work: Work {
                unexplored: plan.unexplored.kits,
                ..Work::default()
            },
            unexplored: plan.unexplored,
        }
    }

    /// The incumbents: at every grid point, the N-th best E merged so far, or −∞ before
    /// there are N. They are the hint [`run_job`](crate::run_job) prunes by.
    pub fn incumbents(&self) -> GridValues {
        self.pool.incumbents()
    }

    /// The work the Jobs merged so far did.
    pub fn work(&self) -> &Work {
        &self.work
    }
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
    acc.pool.add(out.candidates);
}

/// The result `acc` holds: the top K by the Lens at the Query's grid point of the pool of
/// every Job merged so far, and the Optimality of the top K by E there, which is final
/// once every Job is merged. Those are proven if no kit was left unexplored, or every
/// unexplored bound there is below the K-th best E, as pruning has it.
pub fn snapshot(acc: &Merge) -> SolveResult {
    let (grid, point) = (acc.pool.grid(), acc.point);
    let ranked = acc
        .pool
        .rank(point, &acc.lens)
        .into_iter()
        .take(acc.top)
        .map(|(candidate, regret)| shown(candidate, regret, acc))
        .collect();
    let incumbent = acc
        .pool
        .rank(point, &Expected)
        .get(acc.top - 1)
        .map_or(f64::NEG_INFINITY, |(kth, _)| kth.e.at(grid, point));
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
        ranked,
        optimality,
        pool: acc.pool.clone(),
    }
}

/// `candidate` as the result shows it, with its `regret` under the Lens.
fn shown(candidate: &Candidate, regret: Option<f64>, acc: &Merge) -> Ranked {
    let (grid, point) = (acc.pool.grid(), acc.point);
    Ranked {
        build: candidate.build.clone(),
        rows: candidate.rows.clone(),
        dpr: candidate.e.at(grid, point),
        sd: candidate.sd,
        band: candidate.band,
        by_ac: candidate.e.lanes(grid, point).to_vec(),
        regret,
        rulings: candidate.rulings.clone(),
    }
}
