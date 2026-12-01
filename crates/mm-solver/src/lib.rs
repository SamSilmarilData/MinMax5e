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
//! A fifth, [`finalists`], gives the Exact Job of the Builds a [`Merge`] would show, once
//! every Screen Job is merged.
//!
//! [`solve`] runs them on the `Inline` executor, one Job after another in plan order and
//! the Exact Job last: the
//! determinism reference the `Rayon` and `WorkerPool` executors will match (steps 7 and 8).
//! The result does not depend on how the plan is chunked into Jobs.
//! [`solve_with_counters`] gives the S2′ [`Counters`] beside it: they depend on the hints each
//! Job was given, so the chunking and the executor can change them (ADR-0050).
//!
//! # What a Solve searches
//!
//! Spec #89's S2 (#100) enumerates each distinct kit of the Query's space once: the kit
//! lattice, a projected join of factor tables with skyline pruning ([`lattice`],
//! ADR-0049). S3 (#101) bounds each entry's kit without a Tape ([`bound`]) and runs
//! branch-and-bound over the entries; an optional budget in kits cuts it short and reports
//! the Optimality gap. S4 (#102) bounds and scores each kit over the Query's Encounter grid
//! ([`Grid`]), so the screened kits fill the Candidate pool ([`Pool`]), the top N at every
//! grid point, which a [`Lens`] ranks at the Query's grid point for the result (the `job`
//! and `pool` modules' docs). S5 (#103) shows the best of each Build Signature, re-ranked
//! by Maximal Marginal Relevance (the `diversity` module's doc), and evaluates only those
//! finalists exactly: their Exact Job ([`finalists`]) runs and merges after the plan's
//! Screen Jobs (ADR-0020's two tiers).

mod bound;
mod diversity;
mod factor;
mod grid;
mod job;
pub mod lattice;
mod merge;
mod origin;
mod pool;
mod skyline;

use mm_core::{Query, Ruleset};
use mm_load::Pack;

pub use bound::bound;
pub use diversity::{BuildSignature, QUALITY_FLOOR, WeaponStyle};
pub use grid::{ADVANTAGES, Grid, GridPoint, GridValues, RESISTANCES};
pub use job::{
    Bounded, Job, JobOut, JobPlan, Options, SolveCtx, SolveError, Unexplored, plan, run_job,
};
pub use merge::{
    Counters, Exact, Finalist, Merge, Optimality, Ranked, Sidegrade, Slack, SolveResult, Work,
    finalists, merge, snapshot,
};
pub use pool::{Candidate, Lens, Pool};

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
    solve_with_counters(pack, query, options).map(|(result, _)| result)
}

/// [`solve`], with the S2′ [`Counters`] of the Solve on the `Inline` executor beside its
/// result.
///
/// # Errors
/// As [`solve`].
pub fn solve_with_counters<R: Ruleset>(
    pack: &Pack<R>,
    query: &Query,
    options: &Options,
) -> Result<(SolveResult, Counters), SolveError> {
    let plan = plan(pack, query, options)?;
    let mut ctx = SolveCtx::new(pack, query, options);
    let mut acc = Merge::new(query, &plan, options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        let out = run_job(&mut ctx, job, &acc.incumbents())?;
        merge(&mut acc, out, chunk_ix);
    }
    let exact = finalists(&acc);
    let out = run_job(&mut ctx, &exact, &acc.incumbents())?;
    merge(&mut acc, out, plan.jobs.len());
    Ok((snapshot(&acc), acc.counters()))
}
