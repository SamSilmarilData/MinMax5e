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
//! # Branch-and-bound over the Encounter grid
//!
//! [`plan`] bounds each lattice entry's kit at every point of the Query's Encounter grid
//! ([`bound`], [`Grid`]) and orders the entries by their bound at the Query's own grid
//! point, highest first, then canonical Build (ADR-0050): the entries likeliest to rank
//! there are screened first. [`run_job`] takes the incumbents as a hint: at every grid
//! point, the N-th best E merged so far, N being the pool's size
//! ([`Options::pool_size`]), or −∞ before there are N. It screens a Job's entries in order
//! and prunes an entry if, at every grid point, its bound is below the incumbent there
//! (strictly): the higher of the hint and the N-th best E the Job has screened itself.
//! Each entry it screens is scored over the whole grid, which fills the Candidate pool
//! ([`Pool`](crate::Pool)) as the search goes.
//!
//! A pruned kit is in the top N at no grid point: at each, its E is at most its bound,
//! below the E of N kits already screened, so N kits rank strictly above it there,
//! whatever the tie order. Either incumbent is the N-th best E of kits screened, never
//! more than the N-th best of the whole lattice, so a stale hint prunes less but never
//! wrongly, and the result does not depend on the hints a Job was given. A bound at one
//! point says nothing of another, so an entry after a pruned one is still tested: it may
//! enter the top N where the pruned one could not.
//!
//! # The budget
//!
//! With [`Options::budget`], [`plan`] puts only the first `budget` entries, in plan order,
//! into Jobs; the rest are unexplored, and the highest of their bounds at the Query's grid
//! point is kept for the Optimality gap ([`Optimality`](crate::Optimality)). Which entries a
//! budget leaves out depends on the plan alone, so a budgeted result is as deterministic
//! as an unbudgeted one.

use std::fmt;
use std::num::NonZeroUsize;

use mm_core::query::Mode;
use mm_core::{Build, ContentId, Level, Query, Ruleset, RulingSet};
use mm_dice::LANE_ACS;
use mm_engine::{CompileError, Engine, Evaluation, ModeResult, TapeCache};
use mm_load::Pack;
use serde::{Deserialize, Serialize};

use crate::bound::bound;
use crate::diversity::BuildSignature;
use crate::factor::reaches;
use crate::grid::{Grid, GridPoint, GridValues};
use crate::lattice::{self, Entry, LatticeSize};
use crate::merge::{Exact, Finalist, Work};
use crate::pool::{Candidate, Lens, Pool, larger};

/// How a Solve runs, beside the Query it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// How many Builds the result shows: the top K.
    pub top: NonZeroUsize,
    /// How many Candidates the pool keeps at each grid point, if more than `top`
    /// ([`Options::pool_size`]).
    pub pool: NonZeroUsize,
    /// How the result ranks the pool at the Query's grid point.
    pub lens: Lens,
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
    /// The top 3 by the Expected Lens from a pool of 20 a grid point (ADR-0053, spec #89),
    /// every Ruling at its default, 64 entries a Job, no budget, and pruning on.
    fn default() -> Options {
        Options {
            top: NonZeroUsize::new(3).expect("3 is not zero"),
            pool: NonZeroUsize::new(20).expect("20 is not zero"),
            lens: Lens::Expected,
            rulings: RulingSet::default(),
            job_size: NonZeroUsize::new(64).expect("64 is not zero"),
            budget: None,
            prune: true,
        }
    }
}

impl Options {
    /// How many Candidates the pool keeps at each grid point: `pool`, or `top` if more,
    /// so the top K are always in it.
    pub fn pool_size(&self) -> usize {
        self.pool.max(self.top).get()
    }
}

/// Why a Solve cannot run.
#[derive(Debug, thiserror::Error)]
pub enum SolveError {
    /// The target AC has no Lane, so no Build has an E there to rank by.
    #[error("the target AC {ac} is outside the Lanes, AC {}–{}", LANE_ACS.start(), LANE_ACS.end())]
    AcOutsideLanes { ac: i32 },
    /// The Robust Lens's range of ACs is empty, or reaches an AC with no Lane.
    #[error(
        "the Robust Lens's ACs {from}–{to} are not a range within the Lanes, AC {}–{}",
        LANE_ACS.start(),
        LANE_ACS.end()
    )]
    AcRangeOutsideLanes { from: i32, to: i32 },
    /// The Query names Content the pack lacks, or names it as a kind it is not: a class
    /// that is not a class of the pack, or a required or forbidden ID the pack lacks.
    #[error("{}", given_as.unknown(id))]
    UnknownContent { id: ContentId, given_as: GivenAs },
    /// The Query both requires and forbids one Content ID, so no Build meets it.
    #[error("the Query both requires and forbids {id}")]
    RequiredAndForbidden { id: ContentId },
    /// The Query's kit lattice is empty: a Solve over no Builds proves nothing optimal.
    #[error("no Build meets the Query: {reason}")]
    NoBuild { reason: NoBuildReason },
    /// A Build of the lattice does not compile: a Ruling option the pack lacks, or an
    /// encoding the pack gets wrong.
    #[error("the Build {} does not compile", ContentIds(build))]
    Compile {
        build: Box<Build>,
        #[source]
        error: CompileError,
    },
}

/// A Build by its class, level and Content IDs, as an error names it.
struct ContentIds<'b>(&'b Build);

impl fmt::Display for ContentIds<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let build = self.0;
        match build.levels.first() {
            Some(class) => write!(f, "{class} {}", build.level())?,
            None => write!(f, "of no class levels")?,
        }
        for id in &build.subclasses {
            write!(f, ", {id}")?;
        }
        write!(
            f,
            "; {}; {} with {}; ",
            build.species, build.background, build.origin_feat
        )?;
        if build.feats.is_empty() {
            write!(f, "no feats")?;
        }
        for (i, feat) in build.feats.iter().enumerate() {
            write!(f, "{}{feat}", if i == 0 { "" } else { ", " })?;
        }
        write!(f, "; {}", build.loadout.main_hand)
    }
}

/// Where a Query names a Content ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GivenAs {
    /// As its class.
    Class,
    /// Among the IDs every Build names.
    Required,
    /// Among the IDs no Build names.
    Forbidden,
}

impl GivenAs {
    /// Why `id`, given as this, is not in the pack.
    fn unknown(self, id: &ContentId) -> String {
        match self {
            GivenAs::Class => format!("the Query's class, {id}, is not a class in the pack"),
            GivenAs::Required => format!("the Query requires {id}, which is not in the pack"),
            GivenAs::Forbidden => format!("the Query forbids {id}, which is not in the pack"),
        }
    }
}

/// Why a Query's kit lattice is empty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoBuildReason {
    /// The pack has no class records, as the embedded 2024 pack has none until
    /// build-order step 6.
    #[error("the pack has no class")]
    NoClass,
    /// No class the Query allows is encoded through its level: each casts with a spell
    /// slot table that stops below it.
    #[error("no class it allows is encoded through level {level}")]
    NoClassAtLevel { level: Level },
    /// Classes reach the level, but its class, required and forbidden IDs leave no legal
    /// Build.
    #[error("its class, required and forbidden Content leave no legal Build")]
    NoLegalBuild,
}

/// One unit of a Solve's work, as data (ADR-0050).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Job {
    /// Score each lattice entry's kit over the Encounter grid, unless its bounds prune it.
    /// The entries are in plan order: bound at the Query's grid point descending, then
    /// canonical Build.
    Screen { entries: Vec<Bounded> },
    /// Evaluate each finalist's kit exactly at the Query's grid point (ADR-0020's exact
    /// tier): the Builds the result shows, in the order it shows them ([`finalists`]).
    ///
    /// [`finalists`]: crate::finalists
    Exact { finalists: Vec<Build> },
}

/// A lattice entry, and its kit's bound on E at every point of the Query's Encounter grid
/// ([`bound`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bounded {
    pub bound: GridValues,
    pub entry: Entry,
}

/// A Solve's Jobs, in the order their results merge, what a budget left out of them, and
/// the size of the kit lattice they were planned from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobPlan {
    pub jobs: Vec<Job>,
    pub unexplored: Unexplored,
    pub lattice: LatticeSize,
}

/// The lattice entries a budget left out of the plan.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Unexplored {
    /// How many there are.
    pub kits: usize,
    /// The highest of their bounds at the Query's grid point, or −∞ if there are none.
    pub bound: f64,
}

/// What a Job found. A Screen Job gives each entry it screened that is in the top N, of
/// those it screened, at some grid point, scored over the Encounter grid, in canonical
/// Build order (no other can be in the pool). An Exact Job gives each finalist's exact
/// figures, in its order. Each gives the work it did.
///
/// `xhash-jobs` prints it whole, so a field added here joins the cross-target hash, and
/// ADR-0050 records the change in a dated amendment.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobOut {
    pub candidates: Vec<Candidate>,
    pub finalists: Vec<Finalist>,
    pub work: Work,
}

/// Plans `query` on `pack`: every entry of its kit lattice ([`lattice::lattice`]), bounded
/// over the Query's Encounter grid and ordered by its bound at the Query's grid point,
/// highest first, then canonical Build (ADR-0050), in Screen Jobs of `options.job_size`
/// entries. With a budget, only the first `budget` entries are planned ("The budget",
/// above).
///
/// `plan` is where a Query is checked, as every executor runs its plan: Content it names
/// must be in the pack as the kind it names it as, it may not require an ID it forbids,
/// and its kit lattice may not be empty, since a Solve over no Builds would report them
/// proven optimal.
///
/// # Errors
/// If the Query's target AC has no Lane, the Robust Lens's ACs are not a range within the
/// Lanes, the Query names Content the pack lacks, requires an ID it forbids or has no
/// legal Build, or a Build of the lattice does not compile.
pub fn plan<R: Ruleset>(
    pack: &Pack<R>,
    query: &Query,
    options: &Options,
) -> Result<JobPlan, SolveError> {
    let ac = query.assumptions.encounter_profile.target_ac;
    if !LANE_ACS.contains(&ac) {
        return Err(SolveError::AcOutsideLanes { ac });
    }
    if let Lens::Robust { acs } = &options.lens {
        let within = |ac| LANE_ACS.contains(ac);
        if acs.is_empty() || !within(acs.start()) || !within(acs.end()) {
            return Err(SolveError::AcRangeOutsideLanes {
                from: *acs.start(),
                to: *acs.end(),
            });
        }
    }
    check_content(pack, query)?;
    let grid = Grid::of(query);
    let point = grid.point_of(query);
    let lattice = lattice::lattice(pack, query, options)?;
    if lattice.entries.is_empty() {
        return Err(SolveError::NoBuild {
            reason: no_build(pack, query),
        });
    }
    let size = lattice.size();
    let mut bounded = lattice
        .entries
        .into_iter()
        .map(|entry| {
            let kit = compile(pack, &entry.canonical, &options.rulings)?;
            Ok(Bounded {
                bound: bound(&kit, &grid),
                entry,
            })
        })
        .collect::<Result<Vec<_>, SolveError>>()?;
    bounded.sort_by(|a, b| {
        b.bound
            .at(&grid, point)
            .total_cmp(&a.bound.at(&grid, point))
            .then_with(|| a.entry.canonical.cmp(&b.entry.canonical))
    });
    let planned = options.budget.map_or(bounded.len(), NonZeroUsize::get);
    let left_out = bounded.split_off(planned.min(bounded.len()));
    let unexplored = Unexplored {
        kits: left_out.len(),
        // The plan is sorted by this bound, highest first, so the first left out has the
        // highest.
        bound: left_out
            .first()
            .map_or(f64::NEG_INFINITY, |first| first.bound.at(&grid, point)),
    };
    let jobs = bounded
        .chunks(options.job_size.get())
        .map(|entries| Job::Screen {
            entries: entries.to_vec(),
        })
        .collect();
    Ok(JobPlan {
        jobs,
        unexplored,
        lattice: size,
    })
}

/// Checks that the Content `query` names is in `pack`, as the kind it is named as, and
/// that it requires no ID it forbids.
fn check_content<R: Ruleset>(pack: &Pack<R>, query: &Query) -> Result<(), SolveError> {
    let unknown = |id: &ContentId, given_as| {
        Err(SolveError::UnknownContent {
            id: id.clone(),
            given_as,
        })
    };
    if let Some(class) = &query.class
        && pack.class(class).is_none()
    {
        return unknown(class, GivenAs::Class);
    }
    for (ids, given_as) in [
        (&query.require, GivenAs::Required),
        (&query.forbid, GivenAs::Forbidden),
    ] {
        if let Some(id) = ids.iter().find(|id| !pack.contains(id)) {
            return unknown(id, given_as);
        }
    }
    if let Some(id) = query.require.iter().find(|id| query.forbid.contains(id)) {
        return Err(SolveError::RequiredAndForbidden { id: id.clone() });
    }
    Ok(())
}

/// Why `query`'s kit lattice on `pack` is empty.
fn no_build<R: Ruleset>(pack: &Pack<R>, query: &Query) -> NoBuildReason {
    if pack.classes().is_empty() {
        return NoBuildReason::NoClass;
    }
    let allowed = pack
        .classes()
        .iter()
        .filter(|class| query.class.as_ref().is_none_or(|id| *id == class.record.id));
    if allowed.clone().all(|class| !reaches(class, query.level)) {
        return NoBuildReason::NoClassAtLevel { level: query.level };
    }
    NoBuildReason::NoLegalBuild
}

/// `build` compiled under `rulings`.
pub(crate) fn compile<R: Ruleset>(
    pack: &Pack<R>,
    build: &Build,
    rulings: &RulingSet,
) -> Result<mm_engine::CombatKit, SolveError> {
    mm_engine::compile(pack, build, rulings).map_err(|error| SolveError::Compile {
        build: Box::new(build.clone()),
        error,
    })
}

/// What one executor slot keeps between Jobs: the pack, the Query, its Encounter grid and
/// the Options, and the Tapes it has traced ("What a context may keep", above).
#[derive(Debug)]
pub struct SolveCtx<'p, R: Ruleset> {
    pack: &'p Pack<R>,
    query: &'p Query,
    grid: Grid,
    point: GridPoint,
    options: &'p Options,
    tapes: TapeCache,
}

impl<'p, R: Ruleset> SolveCtx<'p, R> {
    /// A fresh context for solving `query` on `pack` under `options`.
    ///
    /// # Panics
    /// If the Query's horizon is not on its own grid: never, as [`Grid::of`] covers it.
    pub fn new(pack: &'p Pack<R>, query: &'p Query, options: &'p Options) -> SolveCtx<'p, R> {
        let grid = Grid::of(query);
        let point = grid.point_of(query);
        SolveCtx {
            pack,
            query,
            grid,
            point,
            options,
            tapes: TapeCache::default(),
        }
    }

    /// The Query's Encounter grid.
    pub fn grid(&self) -> &Grid {
        &self.grid
    }

    /// `entry`'s kit compiled from its canonical Build and screened: its E over the
    /// Encounter grid, from the Moments pass on each horizon's Tape root.
    fn score(&mut self, entry: &Entry) -> Result<Candidate, SolveError> {
        let build = &entry.canonical;
        let kit = compile(self.pack, build, &self.options.rulings)?;
        let traced = kit.with_horizons(self.grid.horizons().clone());
        let tapes = &mut self.tapes;
        let e = self
            .grid
            .values(|advantage, resistance| tapes.expected(&traced.at(advantage, resistance)));
        Ok(Candidate {
            build: build.clone(),
            rows: entry.rows.clone(),
            e,
            signature: BuildSignature::of(self.pack, build),
        })
    }

    /// `build`'s kit evaluated exactly on the default engine at the Query's grid point.
    fn exact(&mut self, build: &Build) -> Result<Finalist, SolveError> {
        let kit = compile(self.pack, build, &self.options.rulings)?;
        let (mode, assumptions) = (self.query.mode, &self.query.assumptions);
        let at_query = kit.at(self.query.advantage, self.query.resistance);
        let evaluation =
            self.tapes
                .evaluate(&at_query, assumptions, engine_mode(mode), Engine::default());
        Ok(Finalist {
            build: build.clone(),
            exact: at_target(&evaluation, mode)?,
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
fn at_target(evaluation: &Evaluation, mode: Mode) -> Result<Exact, SolveError> {
    let result: Option<&ModeResult> = match mode {
        Mode::Nova => evaluation.nova.as_ref(),
        Mode::Sustained => evaluation.sustained.as_ref(),
    };
    let ac = evaluation.target_ac;
    let lane = result
        .and_then(|result| result.lanes.iter().find(|lane| lane.ac == ac))
        .ok_or(SolveError::AcOutsideLanes { ac })?;
    Ok(Exact {
        sd: lane.sd,
        band: lane.band,
        rulings: evaluation.rulings.clone(),
    })
}

/// Runs `job` in `ctx` with the incumbents `hint`, the N-th best E merged so far at each
/// grid point (−∞ before there are N). A Screen Job scores each entry over the grid, in
/// order, unless its bound is below the incumbent at every grid point, which prunes it
/// ("Branch-and-bound over the Encounter grid", above); with pruning off, every entry is
/// scored. An Exact Job evaluates each finalist, and reads no hint.
///
/// # Errors
/// If a canonical Build or a finalist does not compile.
pub fn run_job<R: Ruleset>(
    ctx: &mut SolveCtx<'_, R>,
    job: &Job,
    hint: &GridValues,
) -> Result<JobOut, SolveError> {
    let entries = match job {
        Job::Screen { entries } => entries,
        Job::Exact { finalists } => {
            let finalists = finalists
                .iter()
                .map(|build| ctx.exact(build))
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(JobOut {
                candidates: Vec::new(),
                work: Work {
                    exact: finalists.len(),
                    ..Work::default()
                },
                finalists,
            });
        }
    };
    let mut work = Work::default();
    let read_before = ctx.tapes.node_lanes();
    // The Candidates this Job has screened that are in its own top N somewhere.
    let mut own = Pool::new(ctx.grid.clone(), ctx.options.pool_size());
    for bounded in entries {
        if ctx.options.prune {
            let incumbents = own.incumbents();
            let below_everywhere = (bounded.bound.iter().zip(hint.iter()))
                .zip(incumbents.iter())
                .all(|((bound, h), o)| bound < larger(h, o));
            if below_everywhere {
                work.pruned += 1;
                continue;
            }
        }
        let scored = ctx.score(&bounded.entry)?;
        work.screened(
            bounded.bound.at(&ctx.grid, ctx.point),
            scored.e.at(&ctx.grid, ctx.point),
        );
        own.add([scored]);
    }
    work.node_lanes = ctx.tapes.node_lanes() - read_before;
    Ok(JobOut {
        candidates: own.into_candidates(),
        finalists: Vec::new(),
        work,
    })
}
