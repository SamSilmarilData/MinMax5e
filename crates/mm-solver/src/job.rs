//! Planning a Solve into Jobs, and running one (ADR-0050).
//!
//! # What a context may keep
//!
//! Each executor slot runs its Jobs in one [`SolveCtx`], which keeps the Tapes it has
//! traced, by `ShapeKey`, across Jobs. A Tape depends on its Kit Shape alone, so what the
//! context keeps changes the work done, never a result: a slot that ran other Jobs first
//! gives the same `JobOut` for a Job as a fresh one, given the same hint. Each lattice entry
//! is a distinct kit, so no kit's score is kept: the lattice merges equal kits when they
//! are built (ADR-0049).
//!
//! # Branch-and-bound
//!
//! [`plan`] bounds each lattice entry's kit at the Query's grid point ([`bound`]) and orders
//! the entries by bound, highest first, then canonical Build (ADR-0050). [`run_job`] takes
//! the incumbent as a hint: the K-th best E merged so far, or −∞ before there are K. It
//! screens a Job's entries in order, and once an entry's bound is below the incumbent
//! (strictly), it prunes that entry and every later one, whose bounds are no higher. The
//! incumbent it compares with is the higher of the hint and the K-th best E the Job has
//! screened itself.
//!
//! A pruned kit is not in the top K: its E is at most its bound, below the E of K kits
//! already screened, so K kits rank strictly above it, whatever the tie order. Either
//! incumbent is the K-th best E of kits screened, never more than the K-th best of the
//! whole lattice, so a stale hint prunes less but never wrongly, and the result does not
//! depend on the hints a Job was given.
//!
//! # The budget
//!
//! With [`Options::budget`], [`plan`] puts only the first `budget` entries, by bound, into
//! Jobs; the rest are unexplored, and the highest of their bounds is kept for the
//! Optimality gap ([`Optimality`](crate::Optimality)). Which entries a budget leaves out
//! depends on the plan alone, so a budgeted result is as deterministic as an unbudgeted
//! one.

use std::num::NonZeroUsize;

use mm_core::query::Mode;
use mm_core::{AdvantageState, Build, Query, Resistance, Ruleset, RulingSet};
use mm_dice::LANE_ACS;
use mm_engine::{CompileError, Engine, Evaluation, ModeResult, TapeCache};
use mm_load::Pack;
use serde::{Deserialize, Serialize};

use crate::bound::bound;
use crate::lattice::{self, Entry};
use crate::merge::{Ranked, Work, kth};

/// How a Solve runs, beside the Query it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// How many Builds the result shows: the top K.
    pub top: NonZeroUsize,
    /// The Ruling options every Build compiles under; Rulings it does not name take the
    /// pack's default.
    pub rulings: RulingSet,
    /// How many lattice entries each Screen Job holds. It changes the plan, never the
    /// result.
    pub job_size: NonZeroUsize,
    /// The most kits the Solve screens, if any: the entries with the highest bounds. A
    /// Solve cut short by it reports its Optimality gap.
    pub budget: Option<NonZeroUsize>,
    /// Whether the skyline prunes the join ([`lattice`](crate::lattice)) and
    /// branch-and-bound prunes its entries. Off, the plan screens the whole kit lattice;
    /// the result is the same.
    #[doc(hidden)]
    pub prune: bool,
}

impl Default for Options {
    /// The top 3, every Ruling at its default, 64 entries a Job, no budget, and pruning on.
    fn default() -> Options {
        Options {
            top: NonZeroUsize::new(3).expect("3 is not zero"),
            rulings: RulingSet::default(),
            job_size: NonZeroUsize::new(64).expect("64 is not zero"),
            budget: None,
            prune: true,
        }
    }
}

/// Why a Solve cannot run.
#[derive(Debug, thiserror::Error)]
pub enum SolveError {
    /// The engine evaluates only with neither advantage nor disadvantage and without
    /// resistance until the Candidate pool covers the Encounter grid (spec #89, S4).
    #[error(
        "a Solve runs only with no advantage and no resistance until the Candidate pool \
         covers the Encounter grid; this Query asks for {advantage:?} and resistance \
         {resistance:?}"
    )]
    UnsupportedGridPoint {
        advantage: AdvantageState,
        resistance: Resistance,
    },
    /// The target AC has no Lane, so no Build has an E there to rank by.
    #[error("the target AC {ac} is outside the Lanes, AC {}–{}", LANE_ACS.start(), LANE_ACS.end())]
    AcOutsideLanes { ac: i32 },
    /// A Build of the lattice does not compile: a Ruling option the pack lacks, or an
    /// encoding the pack gets wrong.
    #[error("{build:?} does not compile: {error}")]
    Compile {
        build: Box<Build>,
        #[source]
        error: CompileError,
    },
}

/// One unit of a Solve's work, as data (ADR-0050).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Job {
    /// Evaluate each lattice entry's kit at the Query's grid point, unless its bound
    /// prunes it. The entries are in plan order: bound descending, then canonical Build.
    Screen { entries: Vec<Bounded> },
}

/// A lattice entry, and its kit's bound on E at the Query's grid point ([`bound`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bounded {
    pub bound: f64,
    pub entry: Entry,
}

/// A Solve's Jobs, in the order their results merge, and what a budget left out of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobPlan {
    pub jobs: Vec<Job>,
    pub unexplored: Unexplored,
}

/// The lattice entries a budget left out of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Unexplored {
    /// How many there are.
    pub kits: usize,
    /// The highest of their bounds, or −∞ if there are none.
    pub bound: f64,
}

/// What a Job found: each entry it screened, scored at the Query's grid point, in the
/// Job's order, and the work it did.
///
/// `xhash-jobs` prints it whole, so a field added here joins the cross-target hash, and
/// ADR-0050 records the change in a dated amendment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobOut {
    pub ranked: Vec<Ranked>,
    pub work: Work,
}

/// Plans `query` on `pack`: every entry of its kit lattice ([`lattice::lattice`]), bounded
/// at the Query's grid point and ordered by bound, highest first, then canonical Build
/// (ADR-0050), in Screen Jobs of `options.job_size` entries. With a budget, only the first
/// `budget` entries are planned ("The budget", above).
///
/// # Errors
/// If the Query's grid point is one the engine does not evaluate yet, its target AC has
/// no Lane, or a Build of the lattice does not compile.
pub fn plan<R: Ruleset>(
    pack: &Pack<R>,
    query: &Query,
    options: &Options,
) -> Result<JobPlan, SolveError> {
    if (query.advantage, query.resistance) != (AdvantageState::Normal, Resistance::Off) {
        return Err(SolveError::UnsupportedGridPoint {
            advantage: query.advantage,
            resistance: query.resistance,
        });
    }
    let ac = query.assumptions.encounter_profile.target_ac;
    if !LANE_ACS.contains(&ac) {
        return Err(SolveError::AcOutsideLanes { ac });
    }
    let mut bounded = lattice::lattice(pack, query, options)?
        .entries
        .into_iter()
        .map(|entry| {
            let kit = compile(pack, &entry.canonical, &options.rulings)?;
            Ok(Bounded {
                bound: bound(&kit, query)[ac],
                entry,
            })
        })
        .collect::<Result<Vec<_>, SolveError>>()?;
    bounded.sort_by(|a, b| {
        b.bound
            .total_cmp(&a.bound)
            .then_with(|| a.entry.canonical.cmp(&b.entry.canonical))
    });
    let planned = options.budget.map_or(bounded.len(), NonZeroUsize::get);
    let left_out = bounded.split_off(planned.min(bounded.len()));
    let unexplored = Unexplored {
        kits: left_out.len(),
        bound: left_out
            .first()
            .map_or(f64::NEG_INFINITY, |first| first.bound),
    };
    let jobs = bounded
        .chunks(options.job_size.get())
        .map(|entries| Job::Screen {
            entries: entries.to_vec(),
        })
        .collect();
    Ok(JobPlan { jobs, unexplored })
}

/// `build` compiled under `rulings`.
fn compile<R: Ruleset>(
    pack: &Pack<R>,
    build: &Build,
    rulings: &RulingSet,
) -> Result<mm_engine::CombatKit, SolveError> {
    mm_engine::compile(pack, build, rulings).map_err(|error| SolveError::Compile {
        build: Box::new(build.clone()),
        error,
    })
}

/// What one executor slot keeps between Jobs: the pack, the Query and the Options, and the
/// Tapes it has traced ("What a context may keep", above).
#[derive(Debug)]
pub struct SolveCtx<'p, R: Ruleset> {
    pack: &'p Pack<R>,
    query: &'p Query,
    options: &'p Options,
    tapes: TapeCache,
}

/// One kit's figures at the Query's grid point, and the Rulings it read.
#[derive(Debug)]
struct Score {
    dpr: f64,
    sd: f64,
    band: mm_engine::ReliabilityBand,
    rulings: RulingSet,
}

impl<'p, R: Ruleset> SolveCtx<'p, R> {
    /// A fresh context for solving `query` on `pack` under `options`.
    pub fn new(pack: &'p Pack<R>, query: &'p Query, options: &'p Options) -> SolveCtx<'p, R> {
        SolveCtx {
            pack,
            query,
            options,
            tapes: TapeCache::default(),
        }
    }

    /// `entry`'s kit compiled from its canonical Build and scored in the Query's mode at
    /// its target AC, on the default engine.
    fn score(&mut self, entry: &Entry) -> Result<Ranked, SolveError> {
        let build = &entry.canonical;
        let kit = compile(self.pack, build, &self.options.rulings)?;
        let (mode, assumptions) = (self.query.mode, &self.query.assumptions);
        let evaluation =
            self.tapes
                .evaluate(&kit, assumptions, engine_mode(mode), Engine::default());
        let score = at_target(&evaluation, mode)?;
        Ok(Ranked {
            build: build.clone(),
            rows: entry.rows.clone(),
            dpr: score.dpr,
            sd: score.sd,
            band: score.band,
            rulings: score.rulings,
        })
    }
}

/// The engine's mode for the DPR `mode` ranks by.
fn engine_mode(mode: Mode) -> mm_engine::Mode {
    match mode {
        Mode::Nova => mm_engine::Mode::Nova,
        Mode::Sustained => mm_engine::Mode::Sustained,
    }
}

/// `evaluation`'s figures in `mode` at its target AC.
fn at_target(evaluation: &Evaluation, mode: Mode) -> Result<Score, SolveError> {
    let result: Option<&ModeResult> = match mode {
        Mode::Nova => evaluation.nova.as_ref(),
        Mode::Sustained => evaluation.sustained.as_ref(),
    };
    let ac = evaluation.target_ac;
    let lane = result
        .and_then(|result| result.lanes.iter().find(|lane| lane.ac == ac))
        .ok_or(SolveError::AcOutsideLanes { ac })?;
    Ok(Score {
        dpr: lane.dpr,
        sd: lane.sd,
        band: lane.band,
        rulings: evaluation.rulings.clone(),
    })
}

/// Runs `job` in `ctx` with the incumbent `hint`, the K-th best E merged so far (−∞
/// before there are K): scores each entry of a Screen Job in order, until one's bound is
/// below the incumbent, and prunes it and the rest ("Branch-and-bound", above). With
/// pruning off, every entry is scored.
///
/// # Errors
/// If a canonical Build does not compile.
pub fn run_job<R: Ruleset>(
    ctx: &mut SolveCtx<'_, R>,
    job: &Job,
    hint: f64,
) -> Result<JobOut, SolveError> {
    let Job::Screen { entries } = job;
    let top = ctx.options.top.get();
    let mut ranked = Vec::new();
    let mut work = Work::default();
    // The E of the best K this Job has screened, highest first.
    let mut best: Vec<f64> = Vec::new();
    for (i, bounded) in entries.iter().enumerate() {
        let own = kth(best.iter().copied(), top);
        let incumbent = if own > hint { own } else { hint };
        if ctx.options.prune && bounded.bound < incumbent {
            work.pruned = entries.len() - i;
            break;
        }
        let scored = ctx.score(&bounded.entry)?;
        work.screened(bounded.bound, scored.dpr);
        let at = best.partition_point(|&e| e >= scored.dpr);
        best.insert(at, scored.dpr);
        best.truncate(top);
        ranked.push(scored);
    }
    Ok(JobOut { ranked, work })
}
