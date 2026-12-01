//! The Candidate pool over the Encounter grid (spec #89, S4; #102; ADR-0053), against
//! brute force (`mm_testkit::brute_force`) and fresh evaluations, and the Lenses that rank
//! it. The pack is mirrored under `TestRules`, as `solve.rs` says why.

use std::num::NonZeroU32;

use mm_core::AdventuringDayModel;
use mm_core::query::Mode as QueryMode;
use mm_core::{AssumptionSet, Build, Query, RulingSet};
use mm_engine::{Engine, Mode, TapeCache};
use mm_load::Pack;
use mm_solver::{ADVANTAGES, Grid, GridPoint, Lens, Options, RESISTANCES, SolveResult};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};

mod common;
#[path = "common/grid.rs"]
mod grid;
use common::compilable;
use grid::e_over_grid;

/// The fixture Queries, solved with the default options.
fn solved() -> Vec<(String, Query, SolveResult)> {
    let pack = fixtures::pack::<TestRules>();
    fixtures::queries()
        .into_iter()
        .map(|name| {
            let query = compilable(fixtures::query_under::<TestRules>(&name));
            let result = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
            (name, query, result)
        })
        .collect()
}

/// Each distinct kit of `query`'s space, by its least Build, with its E at every grid
/// point, from the engine's backward pass on each horizon's Tape root.
fn brute_force_grid(
    pack: &Pack<TestRules>,
    query: &Query,
    grid: &Grid,
) -> Vec<(Build, Vec<(GridPoint, f64)>)> {
    let mut tapes = TapeCache::default();
    let kits = brute_force::ranked_kits(brute_force::evaluate_all(
        pack,
        query,
        &RulingSet::default(),
    ));
    kits.into_iter()
        .map(|scored| {
            let kit =
                mm_engine::compile(pack, &scored.build, &RulingSet::default()).expect("compiles");
            let values = e_over_grid(&mut tapes, &kit, grid);
            (scored.build, values)
        })
        .collect()
}

#[test]
fn the_pool_ranks_brute_forces_top_20_at_every_grid_point_to_the_bit() {
    let pack = fixtures::pack::<TestRules>();
    for (name, query, result) in solved() {
        let pool = &result.pool;
        let grid = pool.grid();
        assert_eq!(pool.size(), 20, "{name}");
        let kits = brute_force_grid(&pack, &query, grid);
        for (i, point) in grid.points().enumerate() {
            let mut expected: Vec<(&Build, f64)> = kits
                .iter()
                .map(|(build, values)| {
                    assert_eq!(
                        values[i].0, point,
                        "brute force walks the grid in its order"
                    );
                    (build, values[i].1)
                })
                .collect();
            expected.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            let got: Vec<(&Build, f64)> = pool
                .rank(point, &Lens::Expected)
                .into_iter()
                .take(20)
                .map(|r| (&r.candidate.entry.canonical, r.e(point)))
                .collect();
            assert_eq!(got.len(), 20, "{name}, {point:?}");
            for (got, want) in got.iter().zip(&expected) {
                assert_eq!(got.0, want.0, "{name}, {point:?}");
                assert_eq!(got.1.to_bits(), want.1.to_bits(), "{name}, {point:?}");
            }
        }
        // Every Candidate kept is in the top 20 somewhere: the pool holds no more.
        for candidate in pool.candidates() {
            let somewhere = grid.points().any(|point| {
                pool.rank(point, &Lens::Expected)
                    .iter()
                    .take(20)
                    .any(|r| r.candidate.entry.canonical == candidate.entry.canonical)
            });
            assert!(
                somewhere,
                "{name}: {:?} is in no point's top 20",
                candidate.entry.canonical
            );
        }
    }
}

#[test]
fn every_pool_value_is_a_fresh_evaluate_of_its_build_there_bit_for_bit() {
    let pack = fixtures::pack::<TestRules>();
    for (name, query, result) in solved() {
        let pool = &result.pool;
        let grid = pool.grid();
        let novas = grid.horizons().nova.get();
        for candidate in pool.candidates() {
            let compiled =
                mm_engine::compile(&pack, &candidate.entry.canonical, &RulingSet::default())
                    .expect("compiles");
            for advantage in ADVANTAGES {
                for resistance in RESISTANCES {
                    let kit = compiled.at(advantage, resistance);
                    // `Grid::days` lists Nova over 1, 2, … rounds, then the day: a fresh
                    // `evaluate` reaches Nova over n rounds with a Nova horizon of n.
                    for (horizon, rounds) in (0..grid.days().len()).zip(1..) {
                        let assumptions = AssumptionSet {
                            nova_rounds: NonZeroU32::new(rounds.min(novas)).expect("not zero"),
                            ..query.assumptions.clone()
                        };
                        let evaluation =
                            mm_engine::evaluate(&kit, &assumptions, Mode::Both, Engine::default());
                        let fresh = if rounds <= novas {
                            evaluation.nova
                        } else {
                            evaluation.sustained
                        };
                        for lane in fresh.expect("both modes").lanes {
                            let point = (grid.points())
                                .find(|p| {
                                    (p.horizon(), p.advantage(), p.resistance(), p.ac())
                                        == (horizon, advantage, resistance, lane.ac)
                                })
                                .expect("a point of the grid");
                            assert_eq!(
                                candidate.e.at(point).to_bits(),
                                lane.dpr.to_bits(),
                                "{name}, {:?}, {point:?}",
                                candidate.entry.canonical
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_robust_lens_ranks_by_minimax_regret_over_its_acs() {
    let pack = fixtures::pack::<TestRules>();
    let query = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let acs = 14..=20;
    let options = Options {
        lens: Lens::Robust { acs: acs.clone() },
        ..Options::default()
    };
    let robust = mm_solver::solve(&pack, &query, &options).expect("solves");
    let expected = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
    assert_eq!(
        robust.pool, expected.pool,
        "a Lens changes no value in the pool"
    );

    // Directly: each Candidate's largest shortfall from the pool's best E at each AC of the
    // range, at the Query's horizon, advantage state and resistance.
    let pool = &robust.pool;
    let grid = pool.grid();
    let point = grid.query_point();
    let e = |build: &Build, ac: i32| {
        let candidate = pool
            .candidates()
            .iter()
            .find(|c| &c.entry.canonical == build)
            .expect("in the pool");
        candidate.e.at(point.with_ac(ac))
    };
    let best: Vec<f64> = acs
        .clone()
        .map(|ac| {
            pool.candidates()
                .iter()
                .map(|c| e(&c.entry.canonical, ac))
                .fold(f64::NEG_INFINITY, |m, x| if x > m { x } else { m })
        })
        .collect();
    let mut by_regret: Vec<(f64, f64, &Build)> = pool
        .candidates()
        .iter()
        .map(|c| {
            let regret = acs
                .clone()
                .zip(&best)
                .map(|(ac, &best)| best - e(&c.entry.canonical, ac))
                .fold(f64::NEG_INFINITY, |m, x| if x > m { x } else { m });
            (
                regret,
                e(&c.entry.canonical, point.ac()),
                &c.entry.canonical,
            )
        })
        .collect();
    by_regret.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then_with(|| b.1.total_cmp(&a.1))
            .then_with(|| a.2.cmp(b.2))
    });
    let ranked = pool.rank(point, &options.lens);
    assert_eq!(ranked.len(), by_regret.len());
    for (got, (regret, dpr, build)) in ranked.iter().zip(&by_regret) {
        assert_eq!(&got.candidate.entry.canonical, *build);
        assert_eq!(got.regret.map(f64::to_bits), Some(regret.to_bits()));
        assert_eq!(got.e(point).to_bits(), dpr.to_bits());
    }
    // Each shown Build carries its regret.
    for shown in &robust.ranked {
        let got = ranked
            .iter()
            .find(|r| r.candidate.entry.canonical == shown.entry.canonical)
            .expect("in the pool");
        assert_eq!(shown.regret.map(f64::to_bits), got.regret.map(f64::to_bits));
    }
    // Each shown Build's E row is its E across AC 10–25 at the Query's grid point.
    for shown in &robust.ranked {
        let row: Vec<u64> = (10..=25)
            .map(|ac| e(&shown.entry.canonical, ac).to_bits())
            .collect();
        assert_eq!(
            shown.by_ac.iter().map(|e| e.to_bits()).collect::<Vec<_>>(),
            row
        );
    }
    assert!(expected.ranked.iter().all(|shown| shown.regret.is_none()));
}

#[test]
fn the_grid_carries_the_querys_own_point() {
    for name in fixtures::queries() {
        let query = fixtures::query_under::<TestRules>(&name);
        for (mode, advantage, resistance) in [
            (QueryMode::Nova, ADVANTAGES[0], RESISTANCES[1]),
            (QueryMode::Sustained, ADVANTAGES[2], RESISTANCES[0]),
        ] {
            let query = Query {
                mode,
                advantage,
                resistance,
                ..query.clone()
            };
            let grid = Grid::of(&query);
            let point = grid.query_point();
            let day = match mode {
                QueryMode::Nova => AdventuringDayModel::nova(query.assumptions.nova_rounds),
                QueryMode::Sustained => query.assumptions.adventuring_day.clone(),
            };
            assert_eq!(grid.days()[point.horizon()], day, "{name}, {mode:?}");
            assert_eq!(point.advantage(), advantage, "{name}, {mode:?}");
            assert_eq!(point.resistance(), resistance, "{name}, {mode:?}");
            let ac = query.assumptions.encounter_profile.target_ac;
            assert_eq!(point.ac(), ac, "{name}, {mode:?}");
            assert!(grid.points().any(|p| p == point), "{name}, {mode:?}");
            // `with_ac` moves along the point's Lanes and nowhere else.
            let moved = point.with_ac(10);
            assert_eq!(moved.ac(), 10);
            assert_eq!(
                (moved.horizon(), moved.advantage(), moved.resistance()),
                (point.horizon(), point.advantage(), point.resistance())
            );
            assert!(grid.points().any(|p| p == moved), "{name}, {mode:?}");
        }
    }
}
