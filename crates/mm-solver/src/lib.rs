//! The solver: given a [`Query`], find the best Builds (architecture §6, build-order
//! step 5).
//!
//! A Solve is a deterministic job plan (ADR-0050), run by four pure functions and no
//! threads, channels or clocks:
//!
//! - [`plan`]: a pack, a Query and [`Options`] give a [`JobPlan`] of serialisable
//!   [`Job`]s, in a fixed order;
//! - [`run_job`]: a [`SolveCtx`] and a Job give a [`JobOut`];
//! - [`merge`]: folds each [`JobOut`] into a [`Merge`], in chunk order;
//! - [`snapshot`]: the [`SolveResult`] a [`Merge`] holds.
//!
//! [`solve`] runs them on the `Inline` executor, one Job after another in plan order: the
//! determinism reference the `Rayon` and `WorkerPool` executors will match (steps 7 and 8).
//! The result does not depend on how the plan is chunked into Jobs.
//!
//! # What S1 searches
//!
//! Spec #89's S1 (#99) is the tracer bullet: its Solve screens every Build in the Query's
//! space ([`space`]), with no join and no bounds, and keeps the top K at the Query's grid
//! point, ranked by E. Factor tables and the projected join (S2), bounds (S3), the
//! Candidate pool over the Encounter grid (S4) and diversity (S5) come later, behind the
//! same four functions. Until S4 the engine evaluates only with neither advantage nor
//! disadvantage and without resistance, so [`plan`] refuses a Query at any other grid
//! point ([`SolveError::UnsupportedGridPoint`]).

mod job;
mod merge;
pub mod space;

use mm_core::{Query, Ruleset};
use mm_load::Pack;

pub use job::{Job, JobOut, JobPlan, Options, SolveCtx, SolveError, plan, run_job};
pub use merge::{Merge, Ranked, SolveResult, merge, snapshot};

/// Solves `query` on `pack` under `options` on the `Inline` executor: plans it, runs each
/// Job in plan order and merges each result in that order.
///
/// # Errors
/// If [`plan`] refuses the Query, or a Build of its space does not compile.
pub fn solve<R: Ruleset>(
    pack: &Pack<R>,
    query: &Query,
    options: &Options,
) -> Result<SolveResult, SolveError> {
    let plan = plan(pack, query, options)?;
    let mut ctx = SolveCtx::new(pack, query, options);
    let mut acc = Merge::new(options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        merge(&mut acc, run_job(&mut ctx, job)?, chunk_ix);
    }
    Ok(snapshot(&acc))
}
