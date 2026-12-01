//! `mm_solver::solve` against brute force (`mm_testkit::brute_force`), the solver's
//! reference (spec #89, "Testing Decisions"), on the fixture pack (#99). The kit lattice
//! itself is checked in `lattice.rs`.
//!
//! The pack and Queries are mirrored under `TestRules`, as `mm-engine`'s tests do, since
//! no library crate may depend on a rules crate, even for its tests (ADR-0034). The 2024
//! fixture Queries are solved against brute force in `crates/mm-cli/tests/solve.rs`.

use std::num::NonZeroUsize;

use mm_core::{AdvantageState, Query, Resistance, RulingSet};
use mm_load::Pack;
use mm_solver::{Job, Merge, Optimality, Options, SolveCtx, SolveError, SolveResult, Work};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures, tolerance};

mod common;
use common::compilable;

#[test]
fn the_top_3_are_brute_forces_top_3_kits_to_the_bit() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        let solved = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
        let expected = brute_force::ranked_kits(brute_force::ranked(
            brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
            &query,
        ));
        assert_eq!(solved.ranked.len(), 3, "{name}");
        assert_eq!(solved.optimality, Optimality::Proven, "{name}");
        for (got, want) in solved.ranked.iter().zip(&expected) {
            assert_eq!(got.build, want.build, "{name}");
            assert_eq!(got.dpr.to_bits(), want.dpr(&query).to_bits(), "{name}");
        }
    }
}

#[test]
fn the_result_does_not_depend_on_how_the_plan_is_chunked() {
    let pack = fixtures::pack::<TestRules>();
    let query = fixtures::query_under::<TestRules>("l5-nova-ac15-warrior");
    let with = |job_size: usize, top: usize| Options {
        job_size: NonZeroUsize::new(job_size).expect("not zero"),
        top: NonZeroUsize::new(top).expect("not zero"),
        ..Options::default()
    };
    for top in [1, 3, 10] {
        let one_job = mm_solver::solve(&pack, &query, &with(100_000, top)).expect("solves");
        assert_eq!(one_job.ranked.len(), top);
        for job_size in [1, 7, 64] {
            let chunked = mm_solver::solve(&pack, &query, &with(job_size, top)).expect("solves");
            assert_eq!(chunked, one_job, "job size {job_size}, top {top}");
        }
    }
}

#[test]
fn a_query_off_the_default_grid_point_is_refused() {
    let pack = fixtures::pack::<TestRules>();
    let headline = fixtures::query_under::<TestRules>("l5-nova-ac15-warrior");
    let unsupported = [
        Query {
            advantage: AdvantageState::Advantage,
            ..headline.clone()
        },
        Query {
            advantage: AdvantageState::Disadvantage,
            ..headline.clone()
        },
        Query {
            resistance: Resistance::On,
            ..headline.clone()
        },
    ];
    for query in unsupported {
        let refused = mm_solver::solve(&pack, &query, &Options::default());
        assert!(
            matches!(refused, Err(SolveError::UnsupportedGridPoint { .. })),
            "{refused:?}"
        );
    }
    let mut off_lanes = headline;
    off_lanes.assumptions.encounter_profile.target_ac = 26;
    let refused = mm_solver::solve(&pack, &off_lanes, &Options::default());
    assert!(
        matches!(refused, Err(SolveError::AcOutsideLanes { ac: 26 })),
        "{refused:?}"
    );
}

#[test]
fn an_unknown_ruling_option_is_a_compile_error() {
    let pack = fixtures::pack::<TestRules>();
    let options = Options {
        rulings: ron::Options::default()
            .from_str(r#"{"R-TST-HEW-BONUS": "no-such-option"}"#)
            .expect("a Ruling Set"),
        ..Options::default()
    };
    let refused = mm_solver::solve(
        &pack,
        &fixtures::query_under::<TestRules>("l5-nova-ac15-warrior"),
        &options,
    );
    assert!(
        matches!(refused, Err(SolveError::Compile { .. })),
        "{refused:?}"
    );
}

/// Runs `query`'s plan on the `Inline` executor, each Job given `hint` of the results
/// merged so far, and gives the result, the work done and how many entries the plan holds.
fn run(
    pack: &Pack<TestRules>,
    query: &Query,
    options: &Options,
    hint: impl Fn(&Merge) -> f64,
) -> (SolveResult, Work, usize) {
    let plan = mm_solver::plan(pack, query, options).expect("plans");
    let planned = plan
        .jobs
        .iter()
        .map(|job| match job {
            Job::Screen { entries } => entries.len(),
        })
        .sum();
    let mut ctx = SolveCtx::new(pack, query, options);
    let mut acc = Merge::new(&plan, options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        let out = mm_solver::run_job(&mut ctx, job, hint(&acc)).expect("runs");
        mm_solver::merge(&mut acc, out, chunk_ix);
    }
    (mm_solver::snapshot(&acc), acc.work().clone(), planned)
}

#[test]
fn branch_and_bound_prunes_lattice_entries_and_counts_its_work() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        let options = Options {
            job_size: NonZeroUsize::new(8).expect("not zero"),
            ..Options::default()
        };
        let (result, work, planned) = run(&pack, &query, &options, Merge::incumbent);
        assert_eq!(
            result,
            mm_solver::solve(&pack, &query, &options).expect("solves")
        );
        assert!(work.pruned > 0, "{name}: {work:?}");
        assert_eq!(work.screened + work.pruned, planned, "{name}: {work:?}");
        assert_eq!(work.unexplored, 0, "{name}: {work:?}");
        // Slack is (bound − E) / bound, so a valid bound keeps it in [0, 1).
        assert!(work.slack.least >= 0.0, "{name}: {work:?}");
        assert!(work.slack.most < 1.0, "{name}: {work:?}");
        assert!(work.slack.least <= work.slack.most, "{name}: {work:?}");
    }
}

#[test]
fn a_stale_hint_prunes_less_but_never_changes_the_result() {
    let pack = fixtures::pack::<TestRules>();
    let options = Options {
        job_size: NonZeroUsize::new(4).expect("not zero"),
        ..Options::default()
    };
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        let (fresh, fresh_work, _) = run(&pack, &query, &options, Merge::incumbent);
        let (stale, stale_work, _) = run(&pack, &query, &options, |_| f64::NEG_INFINITY);
        assert_eq!(stale, fresh, "{name}");
        assert!(stale_work.pruned <= fresh_work.pruned, "{name}");
    }
}

#[test]
fn a_forced_budget_reports_its_gap_and_never_proven_optimal() {
    let pack = fixtures::pack::<TestRules>();
    let query = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let unbudgeted = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
    let budget = |kits: usize| Options {
        budget: Some(NonZeroUsize::new(kits).expect("not zero")),
        ..Options::default()
    };
    // Fewer kits than the top K: nothing bounds how far the K-th could be.
    let one = mm_solver::solve(&pack, &query, &budget(1)).expect("solves");
    assert_eq!(one.ranked.len(), 1);
    assert_eq!(one.optimality, Optimality::BestFound { gap: f64::INFINITY });
    let three = mm_solver::solve(&pack, &query, &budget(3)).expect("solves");
    let (_, work, _) = run(&pack, &query, &budget(3), Merge::incumbent);
    assert!(work.screened <= 3, "{work:?}");
    assert!(work.unexplored > 0, "{work:?}");
    let Optimality::BestFound { gap } = three.optimality else {
        panic!(
            "a budget of 3 kits proves nothing here: {:?}",
            three.optimality
        );
    };
    assert!(gap.is_finite() && gap > 0.0, "gap {gap}");
    // The certificate holds: no kit beats the budgeted K-th by more than the gap.
    let kth = three.ranked.last().expect("three ranked").dpr;
    for ranked in &unbudgeted.ranked {
        tolerance::assert_at_least("the gap's ceiling", kth * (1.0 + gap), ranked.dpr);
    }
    // A budget the plan fits in changes nothing.
    let ample = mm_solver::solve(&pack, &query, &budget(100_000)).expect("solves");
    assert_eq!(ample, unbudgeted);
}
