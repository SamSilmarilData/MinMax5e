//! Planning a Solve into Jobs, and running one (ADR-0050).
//!
//! # What a context may keep
//!
//! Each executor slot runs its Jobs in one [`SolveCtx`], which keeps the Tapes it has
//! traced and each kit's score, by `ShapeKey` and `ParamsFp`, across Jobs. A kit's score
//! depends on its kit, the Query and the Rulings alone, and the Query and the Rulings are
//! fixed for the context's life, so what it keeps changes the work done, never a result:
//! a slot that ran other Jobs first gives the same `JobOut` for a Job as a fresh one.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use mm_core::query::Mode;
use mm_core::{AdvantageState, Build, Fp, Query, Resistance, Ruleset, RulingSet};
use mm_dice::LANE_ACS;
use mm_engine::{CompileError, Engine, Evaluation, ModeResult, TapeCache};
use mm_load::Pack;
use serde::{Deserialize, Serialize};

use crate::merge::Ranked;
use crate::space;

/// How a Solve runs, beside the Query it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// How many Builds the result shows: the top K.
    pub top: NonZeroUsize,
    /// The Ruling options every Build compiles under; Rulings it does not name take the
    /// pack's default.
    pub rulings: RulingSet,
    /// How many Builds each Screen Job holds. It changes the plan, never the result.
    pub job_size: NonZeroUsize,
}

impl Default for Options {
    /// The top 3, every Ruling at its default, and 64 Builds a Job.
    fn default() -> Options {
        Options {
            top: NonZeroUsize::new(3).expect("3 is not zero"),
            rulings: RulingSet::default(),
            job_size: NonZeroUsize::new(64).expect("64 is not zero"),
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
    /// A Build of the space does not compile: a Ruling option the pack lacks, or an
    /// encoding the pack gets wrong.
    #[error("{build:?} does not compile: {error}")]
    Compile {
        build: Box<Build>,
        #[source]
        error: CompileError,
    },
}

/// One unit of a Solve's work, as data (ADR-0050).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Job {
    /// Evaluate each Build at the Query's grid point.
    Screen { builds: Vec<Build> },
}

/// A Solve's Jobs, in the order their results merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobPlan {
    pub jobs: Vec<Job>,
}

/// What a Job found: each Build it screened, scored at the Query's grid point, in the
/// Job's order.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JobOut {
    pub ranked: Vec<Ranked>,
}

/// Plans `query` on `pack`: every Build of its space ([`space::builds`]), in `Build`
/// order, in Screen Jobs of `options.job_size` Builds. ADR-0050 orders Jobs by bound, then
/// canonical key; S1 has no bounds, so the order is the Builds'.
///
/// # Errors
/// If the Query's grid point is one the engine does not evaluate yet, or its target AC has
/// no Lane.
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
    let jobs = space::builds(pack, query)
        .chunks(options.job_size.get())
        .map(|builds| Job::Screen {
            builds: builds.to_vec(),
        })
        .collect();
    Ok(JobPlan { jobs })
}

/// What one executor slot keeps between Jobs: the pack, the Query and the Rulings, the
/// Tapes it has traced, and each kit it has scored ("What a context may keep", above).
#[derive(Debug)]
pub struct SolveCtx<'p, R: Ruleset> {
    pack: &'p Pack<R>,
    query: &'p Query,
    rulings: &'p RulingSet,
    tapes: TapeCache,
    /// Each kit scored so far, by `ShapeKey` and `ParamsFp`. Only looked up.
    scored: BTreeMap<(Fp, Fp), Score>,
}

/// One kit's figures at the Query's grid point, and the Rulings it read.
#[derive(Debug, Clone)]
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
            rulings: &options.rulings,
            tapes: TapeCache::default(),
            scored: BTreeMap::new(),
        }
    }

    /// `build` compiled and scored in the Query's mode at its target AC, on the default
    /// engine.
    fn score(&mut self, build: &Build) -> Result<Ranked, SolveError> {
        let kit = mm_engine::compile(self.pack, build, self.rulings).map_err(|error| {
            SolveError::Compile {
                build: Box::new(build.clone()),
                error,
            }
        })?;
        let key = (kit.shape.key(), kit.params.fp());
        let score = if let Some(score) = self.scored.get(&key) {
            score.clone()
        } else {
            let (mode, assumptions) = (self.query.mode, &self.query.assumptions);
            let evaluation =
                self.tapes
                    .evaluate(&kit, assumptions, engine_mode(mode), Engine::default());
            let score = at_target(&evaluation, mode)?;
            self.scored.insert(key, score.clone());
            score
        };
        Ok(Ranked {
            build: build.clone(),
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

/// Runs `job` in `ctx`: scores each Build of a Screen Job.
///
/// # Errors
/// If a Build does not compile.
pub fn run_job<R: Ruleset>(ctx: &mut SolveCtx<'_, R>, job: &Job) -> Result<JobOut, SolveError> {
    match job {
        Job::Screen { builds } => Ok(JobOut {
            ranked: builds
                .iter()
                .map(|build| ctx.score(build))
                .collect::<Result<_, _>>()?,
        }),
    }
}
