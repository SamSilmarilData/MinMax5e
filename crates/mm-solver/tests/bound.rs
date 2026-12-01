//! The validity gate (spec #89, "Testing Decisions"; #101): `mm_solver::bound` is at least
//! the exact E of the kit it bounds, at every Lane, for every Build brute force
//! (`mm_testkit::brute_force`) finds. Branch-and-bound prunes on it, so a bound below its
//! kit's E would prune a kit that belongs in the top K.
//!
//! Until the Candidate pool covers the Encounter grid (#102), a Solve's grid points are
//! the 16 Lanes of its Query's mode, at no advantage and no resistance; the fixture
//! Queries are checked in both modes. The pack is mirrored under `TestRules`, as `solve.rs`
//! says why.

use mm_core::query::Mode;
use mm_core::{Query, RulingSet};
use mm_load::Pack;
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};
use proptest::prelude::*;

mod common;
#[path = "common/subsets.rs"]
mod subsets;
use common::compilable;
use subsets::queries_on_subsets;

/// The fixture Queries in both modes, and the headline Query at lower levels.
fn queries() -> Vec<Query> {
    let headline = fixtures::query_under::<TestRules>("l8-sustained-ac17");
    let mut all: Vec<Query> = fixtures::queries()
        .iter()
        .map(|n| fixtures::query_under::<TestRules>(n))
        .chain([1, 3, 5].map(|level| Query {
            level,
            ..headline.clone()
        }))
        .collect();
    let flipped: Vec<Query> = all
        .iter()
        .map(|query| Query {
            mode: match query.mode {
                Mode::Nova => Mode::Sustained,
                Mode::Sustained => Mode::Nova,
            },
            ..query.clone()
        })
        .collect();
    all.extend(flipped);
    all.into_iter().map(compilable).collect()
}

/// Each Build of `query` whose kit's bound falls below its E at some Lane, with that Lane.
fn violations(pack: &Pack<TestRules>, query: &Query) -> Vec<String> {
    let mut found = Vec::new();
    for scored in brute_force::evaluate_all(pack, query, &RulingSet::default()) {
        let kit = mm_engine::compile(pack, &scored.build, &RulingSet::default()).expect("compiles");
        let bound = mm_solver::bound(&kit, query);
        let evaluation = &scored.evaluation;
        let result = match query.mode {
            Mode::Nova => &evaluation.nova,
            Mode::Sustained => &evaluation.sustained,
        };
        for lane in &result.as_ref().expect("the Query's mode").lanes {
            // Bit for bit: pruning compares the bound itself with an E.
            if bound[lane.ac] < lane.dpr {
                found.push(format!(
                    "AC {}: bound {} < E {} for {:?}",
                    lane.ac, bound[lane.ac], lane.dpr, scored.build
                ));
            }
        }
    }
    found
}

#[test]
fn every_bound_is_at_least_the_e_of_its_kit_at_every_lane() {
    let pack = fixtures::pack::<TestRules>();
    for query in queries() {
        let found = violations(&pack, &query);
        assert!(found.is_empty(), "{query:?}:\n{}", found.join("\n"));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn on_random_subsets_every_bound_is_at_least_its_kits_e((query, _top) in queries_on_subsets()) {
        let pack = fixtures::pack::<TestRules>();
        let found = violations(&pack, &query);
        prop_assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
