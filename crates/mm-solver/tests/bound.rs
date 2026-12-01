//! The validity gate (spec #89, "Testing Decisions"; #101, #102): `mm_solver::bound` is at
//! least the exact E of the kit it bounds, at every point of the Query's Encounter grid,
//! for every Build brute force (`mm_testkit::brute_force`) finds. Branch-and-bound prunes
//! on it, so a bound below its kit's E would prune a kit that belongs in the pool.
//!
//! E at each point is the engine's, at the point's advantage state and resistance, on
//! the Tape root of its horizon (`TapeCache::expected`). The grid holds both modes' horizons,
//! so each Query is checked in one. The pack is mirrored under `TestRules`,
//! as `solve.rs` says why.

use mm_core::{Query, RulingSet};
use mm_engine::TapeCache;
use mm_load::Pack;
use mm_solver::{ADVANTAGES, Grid, GridPoint, RESISTANCES};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};
use proptest::prelude::*;

mod common;
#[path = "common/subsets.rs"]
mod subsets;
use common::compilable;
use subsets::queries_on_subsets;

/// The fixture Queries, and the headline Query at lower levels.
fn queries() -> Vec<Query> {
    let headline = fixtures::query_under::<TestRules>("l8-sustained-ac17");
    fixtures::queries()
        .iter()
        .map(|n| fixtures::query_under::<TestRules>(n))
        .chain([1, 3, 5].map(|level| Query {
            level,
            ..headline.clone()
        }))
        .map(compilable)
        .collect()
}

/// Each Build of `query` whose kit's bound falls below its E at some grid point, with that
/// point.
fn violations(pack: &Pack<TestRules>, query: &Query) -> Vec<String> {
    let grid = Grid::of(query);
    let mut tapes = TapeCache::default();
    let mut found = Vec::new();
    let kits = brute_force::ranked_kits(brute_force::evaluate_all(
        pack,
        query,
        &RulingSet::default(),
    ));
    for scored in kits {
        let kit = mm_engine::compile(pack, &scored.build, &RulingSet::default()).expect("compiles");
        let bound = mm_solver::bound(&kit, &grid);
        let traced = kit.with_horizons(grid.horizons().clone());
        for advantage in ADVANTAGES {
            for resistance in RESISTANCES {
                let e = tapes.expected(&traced.at(advantage, resistance));
                for (horizon, by_lane) in e.iter().enumerate() {
                    for (ac, &e) in by_lane.iter() {
                        let point = GridPoint {
                            horizon,
                            advantage,
                            resistance,
                            ac,
                        };
                        // Bit for bit: pruning compares the bound itself with an E.
                        let bound = bound.at(&grid, point);
                        if bound < e {
                            found.push(format!(
                                "{point:?}: bound {bound} < E {e} for {:?}",
                                scored.build
                            ));
                        }
                    }
                }
            }
        }
    }
    found
}

#[test]
fn every_bound_is_at_least_the_e_of_its_kit_at_every_grid_point() {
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
