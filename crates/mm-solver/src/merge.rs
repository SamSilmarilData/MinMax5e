//! Merging Job results into a Solve's result (ADR-0050).

use std::collections::BTreeMap;

use mm_core::{Build, Query, RulingSet};
use mm_engine::ReliabilityBand;
use serde::Serialize;

use crate::diversity::{BuildSignature, Card, diversify};
use crate::grid::{GridPoint, GridValues};
use crate::job::{Job, JobOut, JobPlan, Options, Unexplored};
use crate::lattice::{FactorClasses, LatticeSize};
use crate::pool::{Lens, Lens::Expected, Pool};

/// A Candidate as the result shows it at the Query's grid point: its canonical Build, its
/// E there (the DPR the Query ranks by), its E across AC 10–25 at the Query's horizon,
/// advantage state and resistance, its regret under the Robust Lens, and its exact figures.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ranked {
    pub build: Build,
    /// The entry's rows: the factor classes whose Builds share the kit, the canonical
    /// Build's first. Their other members are its DPR-neutral alternatives.
    pub rows: Vec<FactorClasses>,
    pub signature: BuildSignature,
    /// How close it comes to the shown #1 under the Lens, as a fraction of #1's E: 1 for
    /// #1. Below [`QUALITY_FLOOR`](crate::QUALITY_FLOOR), it was shown only to fill the
    /// list, not chosen for being different (the `diversity` module's doc).
    pub relevance: f64,
    pub dpr: f64,
    /// E at each Lane, in increasing AC.
    pub by_ac: Vec<f64>,
    /// The largest shortfall from the pool's best E over the Robust Lens's ACs; none
    /// under the Expected Lens.
    pub regret: Option<f64>,
    /// Its exact tier's figures, once the Exact Job of the finalists is merged.
    pub exact: Option<Exact>,
    /// The Builds of its Build Signature collapsed under it within tolerance, in Lens
    /// order (the `diversity` module's doc).
    pub sidegrades: Vec<Sidegrade>,
}

/// A Sidegrade of a shown Build: its canonical Build, its E at the Query's grid point, and
/// its regret under the Robust Lens.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Sidegrade {
    pub build: Build,
    pub dpr: f64,
    pub regret: Option<f64>,
}

/// A finalist's figures from the exact tier (ADR-0020) at the Query's grid point: its SD
/// and Reliability Band there, and the Rulings its kit read with their options (ADR-0006).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Exact {
    pub sd: f64,
    pub band: ReliabilityBand,
    pub rulings: RulingSet,
}

/// A finalist's canonical Build and its exact figures, as an Exact Job gives them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Finalist {
    pub build: Build,
    pub exact: Exact,
}

/// A Solve's result: the K Builds it shows, the Lens's ranking of the Candidate pool at the
/// Query's grid point re-ranked for diversity (the `diversity` module's doc); whether the
/// Expected Lens's top K there, before diversity, are proven; and the pool.
///
/// `mm-cli solve --format ron` prints each of its fields but the pool, and then the
/// [`Counters`]. It destructures the result exhaustively, so a field added here does not
/// compile until `mm-cli` prints or skips it, and once printed it changes the solve
/// snapshots in `crates/mm-cli/tests/snapshots/`.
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
    /// The top K by E at the Query's grid point are proven: no kit was left unexplored, or
    /// each unexplored kit's bound there is below the K-th best E there. The pool is the
    /// top N at every grid point only if no kit was left unexplored; a budget that left
    /// some out proves nothing elsewhere.
    Proven,
    /// A budget left kits unexplored, and the highest of their bounds at the Query's grid
    /// point is above the K-th best E there. The Optimality gap is that bound's excess
    /// over the K-th E, relative to it: no unexplored kit's E is above the K-th E times
    /// `1 + gap`. It is infinite when fewer than K kits were screened, or the K-th E is
    /// not above 0.
    BestFound { gap: f64 },
}

/// What a Solve's Jobs did: how many lattice entries they screened and pruned, how many a
/// budget left out of the plan, how loose the bounds of the screened ones were, how many
/// Tape nodes × Lanes screening them read, and how many finalists the exact tier evaluated.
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
    /// The Tape nodes × Lanes the Screen Jobs' backward passes read
    /// ([`TapeCache::node_lanes`](mm_engine::TapeCache::node_lanes)): each screened kit's
    /// Tape once at each advantage state and resistance. The exact tier's passes are not
    /// counted; `exact` counts its finalists.
    pub node_lanes: u64,
    pub exact: usize,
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
        self.node_lanes += other.node_lanes;
        self.exact += other.exact;
    }
}

/// The S2′ work counters of a Solve (spec #89, #104): the size of its Partition's kit
/// lattice, the work its Jobs did, and how full the Candidate pool is. They decide, on the
/// real corpus at build-order step 6, whether the kit count is small enough and the bounds
/// tight enough to prune (architecture §12's risks); in CI their snapshot gates regressions
/// (ADR-0050).
///
/// They are trajectory figures, as [`Work`] says: deterministic on the `Inline` executor,
/// and kept out of [`SolveResult`].
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Counters {
    pub lattice: LatticeSize,
    pub work: Work,
    /// The Candidates the pool holds: those in the top N at some grid point.
    pub pool: usize,
    /// The most it could hold: grid points × N, when no Candidate is in the top N at two.
    pub capacity: usize,
}

impl Counters {
    /// The prune ratio as ADR-0057 defines it: kits evaluated (screened) over kits in the
    /// Partition (the lattice's), or `None` for an empty lattice. Lower is more pruning.
    /// For display: no scored value reads it.
    pub fn prune_ratio(&self) -> Option<f64> {
        let kits = self.lattice.kits;
        (kits > 0).then(|| to_f64(self.work.screened) / to_f64(kits))
    }
}

/// `count` as an `f64`, exact below 2⁵³.
fn to_f64(count: usize) -> f64 {
    // A count of kits is far below 2⁵³ on every corpus, so the conversion is exact.
    #[expect(clippy::cast_precision_loss, reason = "a kit count is below 2⁵³")]
    let count = count as f64;
    count
}

/// The results merged so far: the Candidate pool they make, how many Jobs' results they
/// hold, the work done, what the plan's budget left out, and the finalists' exact figures;
/// and what the result shows, the Lens's ranking at the Query's grid point re-ranked for
/// diversity, K Builds.
#[derive(Debug, Clone)]
pub struct Merge {
    top: usize,
    lens: Lens,
    point: GridPoint,
    merged: usize,
    pool: Pool,
    work: Work,
    unexplored: Unexplored,
    lattice: LatticeSize,
    /// The finalists' exact figures merged so far, by canonical Build.
    exact: BTreeMap<Build, Exact>,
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
            lattice: plan.lattice,
            exact: BTreeMap::new(),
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

    /// The S2′ counters of the Jobs merged so far.
    pub fn counters(&self) -> Counters {
        Counters {
            lattice: self.lattice,
            work: self.work.clone(),
            pool: self.pool.candidates().len(),
            capacity: self.pool.grid().len() * self.pool.size(),
        }
    }
}

/// Folds `out`, the result of Job `chunk_ix`, into `acc`: one of the plan's Jobs, in plan
/// order, or the Exact Job of the finalists ([`finalists`]), last, at `chunk_ix` equal to
/// the number of the plan's Jobs.
///
/// # Panics
/// Unless Jobs are merged in chunk order, each once: `chunk_ix` must be the number of Jobs
/// merged so far.
pub fn merge(acc: &mut Merge, out: JobOut, chunk_ix: usize) {
    assert_eq!(chunk_ix, acc.merged, "Jobs merge in chunk order");
    acc.merged += 1;
    acc.work.add(&out.work);
    acc.pool.add(out.candidates);
    acc.exact
        .extend((out.finalists.into_iter()).map(|finalist| (finalist.build, finalist.exact)));
}

/// The Exact Job of the Builds the result `acc` holds would show: run after every Screen
/// Job is merged, and merged as the last chunk, it gives them their exact figures.
pub fn finalists(acc: &Merge) -> Job {
    Job::Exact {
        finalists: (acc.shown().into_iter())
            .map(|card| card.shown.0.build.clone())
            .collect(),
    }
}

impl Merge {
    /// The Candidates the result shows, in order, each with its regret under the Lens and
    /// its Sidegrades.
    fn shown(&self) -> Vec<Card<'_>> {
        let ranked = self.pool.rank(self.point, &self.lens);
        diversify(&ranked, self.pool.grid(), self.point, self.top)
    }
}

/// The result `acc` holds: the K Builds to show from the pool of every Job merged so far,
/// the Lens's ranking at the Query's grid point re-ranked for diversity, with the exact
/// figures of the finalists merged; and the Optimality of the top K by E there, before
/// diversity, which is final once every Screen Job is merged. Those are proven if no kit
/// was left unexplored, or every unexplored bound there is below the K-th best E, as
/// pruning has it.
pub fn snapshot(acc: &Merge) -> SolveResult {
    let (grid, point) = (acc.pool.grid(), acc.point);
    let ranked = (acc.shown().into_iter())
        .map(
            |Card {
                 shown,
                 relevance,
                 sidegrades,
             }| {
                let (candidate, regret) = shown;
                let exact = acc.exact.get(&candidate.build).cloned();
                let sidegrades = (sidegrades.into_iter())
                    .map(|(sidegrade, regret)| Sidegrade {
                        build: sidegrade.build.clone(),
                        dpr: sidegrade.e.at(grid, point),
                        regret,
                    })
                    .collect();
                Ranked {
                    relevance,
                    exact,
                    sidegrades,
                    ..candidate.shown(grid, point, regret)
                }
            },
        )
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
