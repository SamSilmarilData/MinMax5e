//! `mm_solver::solve` against brute force (`mm_testkit::brute_force`), the solver's
//! reference (spec #89, "Testing Decisions"), on the fixture pack (#99).
//!
//! The pack and Queries are mirrored under `TestRules`, as `mm-engine`'s tests do, since
//! no library crate may depend on a rules crate, even for its tests (ADR-0034). The 2024
//! fixture Queries are solved against brute force in `crates/mm-cli/tests/solve.rs`.

use std::num::NonZeroUsize;

use mm_core::{AdvantageState, ContentId, Query, Resistance, RulingSet};
use mm_solver::{Job, Options, SolveError};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};

fn id(text: &str) -> ContentId {
    ContentId::parse(text).expect("a Content ID")
}

/// Every Build of `query`'s plan, in plan order.
fn planned(query: &Query, options: &Options) -> Vec<mm_core::Build> {
    let plan = mm_solver::plan(&fixtures::pack::<TestRules>(), query, options).expect("plans");
    plan.jobs
        .into_iter()
        .flat_map(|job| match job {
            Job::Screen { builds } => builds,
        })
        .collect()
}

/// The fixture Queries, and variants that reach other levels and the require and forbid
/// filters.
fn queries() -> Vec<Query> {
    let headline = fixtures::query_under::<TestRules>("l8-sustained-ac17");
    let mut all: Vec<Query> = fixtures::queries()
        .iter()
        .map(|n| fixtures::query_under::<TestRules>(n))
        .collect();
    all.extend([1, 3, 4].map(|level| Query {
        level,
        ..headline.clone()
    }));
    all.push(Query {
        level: 4,
        require: vec![id("test:feat/test-athlete|tst")],
        forbid: vec![id("test:item/test-greatblade|tst")],
        ..headline
    });
    all
}

#[test]
fn the_plan_screens_every_brute_force_build_once() {
    let pack = fixtures::pack::<TestRules>();
    for query in queries() {
        let expected = brute_force::builds(&pack, &query);
        let named = |id: &ContentId| expected.iter().any(|b| b.content_ids().any(|c| c == id));
        assert!(query.require.iter().all(named), "{query:?}");
        if !query.forbid.is_empty() {
            let unforbidden = Query {
                forbid: Vec::new(),
                ..query.clone()
            };
            let all = brute_force::builds(&pack, &unforbidden);
            assert!(all.len() > expected.len(), "the forbid narrows {query:?}");
        }
        assert!(!expected.is_empty(), "{query:?}");
        assert_eq!(planned(&query, &Options::default()), expected, "{query:?}");
    }
}

#[test]
fn the_top_3_are_brute_forces_top_3_to_the_bit() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        // `TestRules`'s own classes, the archcaster and the striker, have slot tables to
        // class level 2 only, so they compile at levels 1 and 2 alone.
        let mut query = fixtures::query_under::<TestRules>(&name);
        for own in [
            "test:class/test-archcaster|tst",
            "test:class/test-striker|tst",
        ] {
            query.forbid.push(id(own));
        }
        let solved = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
        let expected = brute_force::ranked(
            brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
            &query,
        );
        assert_eq!(solved.ranked.len(), 3, "{name}");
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
