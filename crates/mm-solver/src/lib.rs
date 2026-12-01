//! The solver: given a [`Query`], find the best Builds (architecture §6, build-order
//! step 5).
//!
//! A Solve is a deterministic job plan (ADR-0050), run by four pure functions and no
//! threads, channels or clocks:
//!
//! - [`plan`]: a pack, a Query and [`Options`] give a [`JobPlan`] of serialisable
//!   [`Job`]s, in a fixed order;
//! - [`run_job`]: a [`SolveCtx`], a Job and the incumbent hint give a [`JobOut`];
//! - [`merge`]: folds each [`JobOut`] into a [`Merge`], in chunk order;
//! - [`snapshot`]: the [`SolveResult`] a [`Merge`] holds.
//!
//! [`solve`] runs them on the `Inline` executor, one Job after another in plan order: the
//! determinism reference the `Rayon` and `WorkerPool` executors will match (steps 7 and 8).
//! The result does not depend on how the plan is chunked into Jobs.
//!
//! # What S3 searches
//!
//! Spec #89's S2 (#100) enumerates each distinct kit of the Query's space once: the kit
//! lattice, a projected join of factor tables with skyline pruning ([`lattice`],
//! ADR-0049). S3 (#101) bounds each entry's kit without a Tape ([`bound`]) and runs
//! branch-and-bound over the entries, which keeps the top K at the Query's grid point,
//! ranked by E, each with its DPR-neutral alternatives; an optional budget in kits cuts it
//! short and reports the Optimality gap (the `job` module's doc). The Candidate pool over
//! the Encounter grid (S4) and diversity (S5) come later, behind the same four
//! functions. Until S4 the engine evaluates only with neither advantage nor
//! disadvantage and without resistance, so [`plan`] refuses a Query at any other grid
//! point ([`SolveError::UnsupportedGridPoint`]).

mod bound;
mod factor;
mod job;
pub mod lattice;
mod merge;
mod origin;
mod skyline;

use mm_core::{Query, Ruleset};
use mm_load::Pack;

pub use bound::bound;
pub use job::{
    Bounded, Job, JobOut, JobPlan, Options, SolveCtx, SolveError, Unexplored, plan, run_job,
};
pub use merge::{Merge, Optimality, Ranked, Slack, SolveResult, Work, merge, snapshot};

/// Solves `query` on `pack` under `options` on the `Inline` executor: plans it, runs each
/// Job in plan order and merges each result in that order.
///
/// # Errors
/// If [`plan`] refuses the Query, or a Build of its lattice does not compile.
pub fn solve<R: Ruleset>(
    pack: &Pack<R>,
    query: &Query,
    options: &Options,
) -> Result<SolveResult, SolveError> {
    let plan = plan(pack, query, options)?;
    let mut ctx = SolveCtx::new(pack, query, options);
    let mut acc = Merge::new(&plan, options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        let out = run_job(&mut ctx, job, acc.incumbent())?;
        merge(&mut acc, out, chunk_ix);
    }
    Ok(snapshot(&acc))
}
