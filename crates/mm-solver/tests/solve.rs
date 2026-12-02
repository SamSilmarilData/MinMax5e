//! `mm_solver::solve` against brute force (`mm_testkit::brute_force`), the solver's
//! reference (spec #89, "Testing Decisions"), on the fixture pack (#99). The kit lattice
//! itself is checked in `lattice.rs`.
//!
//! The pack and Queries are mirrored under `TestRules`, as `mm-engine`'s tests do, since
//! no library crate may depend on a rules crate, even for its tests (ADR-0034). The 2024
//! fixture Queries are solved against brute force in `crates/mm-cli/tests/solve.rs`.

use std::num::NonZeroUsize;

use mm_core::query::Mode;
use mm_core::{BaseArrays, ContentId, Query, RulingSet};
use mm_engine::Engine;
use mm_load::Pack;
use mm_solver::{
    ADVANTAGES, GridValues, Job, Lens, Merge, Optimality, Options, RESISTANCES, SolveCtx,
    SolveError, SolveResult, Work,
};
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures, tolerance};

mod common;
use common::{compilable, id, level};

/// Asserts `query`'s top 3 by E, before diversity, are brute force's top 3 kits, to the
/// bit, and proven; and that the shown #1 is brute force's.
fn assert_top_3_is_brute_forces(pack: &Pack<TestRules>, query: &Query, what: &str) {
    let solved = mm_solver::solve(pack, query, &Options::default()).expect("solves");
    let expected = brute_force::ranked_kits(brute_force::ranked(
        brute_force::evaluate_all(pack, query, &RulingSet::default()),
        query,
    ));
    let (pool, point) = (&solved.pool, solved.pool.grid().query_point());
    let top: Vec<_> = pool
        .rank(point, &Lens::Expected)
        .into_iter()
        .take(3)
        .collect();
    assert_eq!(top.len(), 3, "{what}");
    assert_eq!(solved.optimality, Optimality::Proven, "{what}");
    for (got, want) in top.iter().zip(&expected) {
        assert_eq!(got.candidate.entry.canonical, want.build, "{what}");
        let e = got.e(point);
        assert_eq!(e.to_bits(), want.dpr(query).to_bits(), "{what}");
    }
    assert_eq!(
        solved.ranked[0].entry.canonical, expected[0].build,
        "{what}"
    );
}

#[test]
fn the_top_3_are_brute_forces_top_3_kits_to_the_bit() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        assert_top_3_is_brute_forces(&pack, &query, &name);
    }
}

#[test]
fn on_small_point_buy_budgets_the_base_array_skyband_drops_arrays_but_not_the_top_3() {
    // Point buy's arrays at budgets brute force can cover, given as arrays. On the fixture
    // pack only Str is read, so most arrays tie with another and the skyband drops them.
    let pack = fixtures::pack::<TestRules>();
    for (name, budget) in [("l5-nova-ac15-warrior", 2), ("l8-sustained-ac17", 1)] {
        let arrays = BaseArrays::point_buy(budget);
        let query = Query {
            base_arrays: BaseArrays::Given(arrays.clone()),
            ..compilable(fixtures::query_under::<TestRules>(name))
        };
        let what = format!("{name}, point buy at {budget}");
        let (_, counters) =
            mm_solver::solve_with_counters(&pack, &query, &Options::default()).expect("solves");
        let lattice = &counters.lattice;
        assert_eq!(lattice.arrays_generated, arrays.len(), "{what}");
        assert!(
            lattice.arrays_left < lattice.arrays_generated,
            "{what}: {lattice:?}"
        );
        assert_top_3_is_brute_forces(&pack, &query, &what);
    }
}

#[test]
fn point_buy_gives_the_top_k_its_whole_expansion_given_as_arrays_gives() {
    let pack = fixtures::pack::<TestRules>();
    let headline = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let solve = |base_arrays| {
        let query = Query {
            base_arrays,
            ..headline.clone()
        };
        mm_solver::solve(&pack, &query, &Options::default()).expect("solves")
    };
    let given = solve(BaseArrays::Given(BaseArrays::point_buy(27)));
    assert_eq!(solve(BaseArrays::PointBuy), given);
}

#[test]
fn at_each_advantage_state_and_resistance_the_top_3_are_brute_forces() {
    // The level-5 Query: brute force evaluates its space six times over in a second.
    let pack = fixtures::pack::<TestRules>();
    let headline = compilable(fixtures::query_under::<TestRules>("l5-nova-ac15-warrior"));
    for advantage in ADVANTAGES {
        for resistance in RESISTANCES {
            let query = Query {
                advantage,
                resistance,
                ..headline.clone()
            };
            assert_top_3_is_brute_forces(&pack, &query, &format!("{advantage:?}, {resistance:?}"));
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
        assert!(one_job.ranked.len() <= top);
        for job_size in [1, 7, 64] {
            let chunked = mm_solver::solve(&pack, &query, &with(job_size, top)).expect("solves");
            assert_eq!(chunked, one_job, "job size {job_size}, top {top}");
        }
    }
}

#[test]
fn a_target_ac_or_robust_range_off_the_lanes_is_refused() {
    let pack = fixtures::pack::<TestRules>();
    let headline = fixtures::query_under::<TestRules>("l5-nova-ac15-warrior");
    for (from, to) in [(9, 14), (14, 26), (20, 14)] {
        let options = Options {
            lens: Lens::Robust { acs: from..=to },
            ..Options::default()
        };
        let refused = mm_solver::solve(&pack, &headline, &options);
        assert!(
            matches!(refused, Err(SolveError::AcRangeOutsideLanes { from: f, to: t }) if (f, t) == (from, to)),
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
    hint: impl Fn(&Merge) -> GridValues,
) -> (SolveResult, Work, usize) {
    let plan = mm_solver::plan(pack, query, options).expect("plans");
    let planned = plan
        .jobs
        .iter()
        .map(|job| match job {
            Job::Screen { entries } => entries.len(),
            Job::Exact { .. } => 0,
        })
        .sum();
    let mut ctx = SolveCtx::new(pack, query, options);
    let mut acc = Merge::new(query, &plan, options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        let out = mm_solver::run_job(&mut ctx, job, &hint(&acc)).expect("runs");
        mm_solver::merge(&mut acc, out, chunk_ix);
    }
    let exact = mm_solver::finalists(&acc);
    let out = mm_solver::run_job(&mut ctx, &exact, &hint(&acc)).expect("runs");
    mm_solver::merge(&mut acc, out, plan.jobs.len());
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
        let (result, work, planned) = run(&pack, &query, &options, Merge::incumbents);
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
fn solve_with_counters_gives_the_result_and_counts_the_partitions_lattice_work_and_pool() {
    let pack = fixtures::pack::<TestRules>();
    let budget = Options {
        budget: Some(NonZeroUsize::new(3).expect("not zero")),
        ..Options::default()
    };
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        for options in [Options::default(), budget.clone()] {
            let (result, counters) =
                mm_solver::solve_with_counters(&pack, &query, &options).expect("solves");
            assert_eq!(
                result,
                mm_solver::solve(&pack, &query, &options).expect("solves")
            );
            let (_, work, _) = run(&pack, &query, &options, Merge::incumbents);
            assert_eq!(counters.work, work, "{name}");
            let built = lattice_of(&pack, &query, &options);
            let lattice = &counters.lattice;
            assert_eq!(lattice.kits, built.entries.len(), "{name}");
            assert_eq!(lattice.shapes, built.shapes, "{name}");
            assert_eq!(lattice.dropped, built.dropped, "{name}");
            assert_eq!(
                lattice.kits,
                work.screened + work.pruned + work.unexplored,
                "{name}: {counters:?}"
            );
            assert_eq!(counters.pool, result.pool.candidates().len(), "{name}");
            let grid = mm_solver::Grid::of(&query);
            assert_eq!(counters.capacity, grid.len() * 20, "{name}");
            assert!(counters.pool <= counters.capacity, "{name}");
        }
    }
}

fn lattice_of(
    pack: &Pack<TestRules>,
    query: &Query,
    options: &Options,
) -> mm_solver::lattice::Lattice {
    mm_solver::lattice::lattice(pack, query, options).expect("builds")
}

#[test]
fn unpruned_the_tape_counter_is_every_kits_tape_read_at_each_advantage_state_and_resistance() {
    let pack = fixtures::pack::<TestRules>();
    let options = Options {
        prune: false,
        ..Options::default()
    };
    let lanes = u64::try_from(mm_dice::LANES).expect("16 fits");
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        let grid = mm_solver::Grid::of(&query);
        let (_, counters) =
            mm_solver::solve_with_counters(&pack, &query, &options).expect("solves");
        let mut expected = 0;
        for entry in &lattice_of(&pack, &query, &options).entries {
            let shape = mm_engine::compile(&pack, &entry.canonical, &RulingSet::default())
                .expect("compiles")
                .with_horizons(grid.horizons().clone())
                .shape;
            let nodes = mm_engine::tape::reduce(&mm_engine::tape::trace_canonical(&shape)).len();
            // Each kit is read once at each advantage state and resistance.
            let reads = ADVANTAGES.len() * RESISTANCES.len();
            expected += u64::try_from(nodes * reads).expect("fits") * lanes;
        }
        assert_eq!(counters.work.node_lanes, expected, "{name}");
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
        let (fresh, fresh_work, _) = run(&pack, &query, &options, Merge::incumbents);
        let none = mm_solver::Grid::of(&query).filled(f64::NEG_INFINITY);
        let (stale, stale_work, _) = run(&pack, &query, &options, |_| none.clone());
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
    let (_, work, _) = run(&pack, &query, &budget(3), Merge::incumbents);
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

#[test]
fn only_the_shown_builds_are_evaluated_exactly_each_as_a_fresh_evaluate() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        let (result, work, _) = run(&pack, &query, &Options::default(), Merge::incumbents);
        assert_eq!(work.exact, result.ranked.len(), "{name}: {work:?}");
        assert!(work.screened > work.exact, "{name}: {work:?}");
        let mode = match query.mode {
            Mode::Nova => mm_engine::Mode::Nova,
            Mode::Sustained => mm_engine::Mode::Sustained,
        };
        for shown in &result.ranked {
            let kit = mm_engine::compile(&pack, &shown.entry.canonical, &RulingSet::default())
                .expect("compiles")
                .at(query.advantage, query.resistance);
            let fresh = mm_engine::evaluate(&kit, &query.assumptions, mode, Engine::default());
            let ac = query.assumptions.encounter_profile.target_ac;
            let lane = (fresh.nova.iter().chain(&fresh.sustained))
                .flat_map(|result| &result.lanes)
                .find(|lane| lane.ac == ac)
                .expect("a Lane at the target AC");
            let exact = shown.exact.as_ref().expect("the finalists are merged");
            assert_eq!(exact.sd.to_bits(), lane.sd.to_bits(), "{name}");
            assert_eq!(exact.band, lane.band, "{name}");
            assert_eq!(exact.rulings, fresh.rulings, "{name}");
            assert_eq!(shown.dpr.to_bits(), lane.dpr.to_bits(), "{name}");
        }
    }
}

#[test]
fn each_shown_build_is_the_best_of_its_build_signature_and_no_two_share_one() {
    let pack = fixtures::pack::<TestRules>();
    for name in fixtures::queries() {
        let query = compilable(fixtures::query_under::<TestRules>(&name));
        for lens in [Lens::Expected, Lens::Robust { acs: 14..=20 }] {
            let options = Options {
                lens: lens.clone(),
                ..Options::default()
            };
            let result = mm_solver::solve(&pack, &query, &options).expect("solves");
            let pool = &result.pool;
            let ranked = pool.rank(pool.grid().query_point(), &lens);
            assert_eq!(result.ranked.len(), 3, "{name}, {lens:?}");
            assert_eq!(
                result.ranked[0].entry.canonical, ranked[0].candidate.entry.canonical,
                "{name}, {lens:?}"
            );
            let mut seen = Vec::new();
            for shown in &result.ranked {
                assert!(!seen.contains(&&shown.signature), "{name}, {lens:?}");
                seen.push(&shown.signature);
                let best = ranked
                    .iter()
                    .find(|r| r.candidate.signature == shown.signature)
                    .expect("its signature is in the pool");
                assert_eq!(
                    best.candidate.entry.canonical, shown.entry.canonical,
                    "{name}, {lens:?}"
                );
            }
        }
    }
}

#[test]
fn mmr_shows_another_class_ahead_of_another_subclass_with_more_e() {
    // The headline Query at level 4. In Lens order the Signature winners are the hexsworn
    // (E 14.10), the ancients (13.07), the hexsworn without Heavy Hitter (12.95) and the
    // warrior (12.82), all above the floor of 90% of #1. The warrior shares neither class
    // nor subclass with #1, so MMR (λ 0.7) scores it 0.426 to the ancients' 0.389 and shows
    // it second; the ancients follow it, ahead of the hexsworn without Heavy Hitter, which
    // shares #1's subclass (worked by hand from the four E rows).
    let pack = fixtures::pack::<TestRules>();
    let headline = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let query = Query {
        level: level(4),
        ..headline
    };
    let result = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
    let subclasses: Vec<&ContentId> = result
        .ranked
        .iter()
        .map(|shown| &shown.entry.canonical.subclasses[0])
        .collect();
    let expected = [
        "test:subclass/test-crusader/test-hexsworn|tst",
        "test:subclass/test-warrior/test-vanguard|tst",
        "test:subclass/test-crusader/test-ancients|tst",
    ]
    .map(id);
    assert_eq!(
        subclasses,
        expected.iter().collect::<Vec<_>>(),
        "{:#?}",
        result.ranked
    );
    let dpr: Vec<f64> = result.ranked.iter().map(|shown| shown.dpr).collect();
    assert!(dpr[1] < dpr[2], "the warrior is shown with less E: {dpr:?}");
}

#[test]
fn a_build_shown_below_the_quality_floor_carries_its_relevance() {
    // Worked from the CLI's figures. The near-duplicate Query's #2 and #3 (the spellblade,
    // E 24.04, and the vanguard with Athlete, 22.71) are 87.3% and 82.4% of #1's 27.55:
    // below the floor, so MMR chose neither, and they fill the list in Lens order. The
    // headline Query's #2 and #3 (30.73 and 30.66 of 34.04) are 90.25% and 90.05%: MMR's.
    let pack = fixtures::pack::<TestRules>();
    for (name, below) in [
        ("l5-nova-ac15-warrior", [false, true, true]),
        ("l8-sustained-ac17", [false, false, false]),
    ] {
        let query = compilable(fixtures::query_under::<TestRules>(name));
        let result = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
        let got: Vec<bool> = (result.ranked.iter())
            .map(|shown| shown.relevance < mm_solver::QUALITY_FLOOR)
            .collect();
        assert_eq!(
            got,
            below,
            "{name}: {:?}",
            result
                .ranked
                .iter()
                .map(|s| s.relevance)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            result.ranked[0].relevance.to_bits(),
            1.0_f64.to_bits(),
            "{name}"
        );
    }
}

#[test]
fn a_collapsed_build_within_a_tenth_of_its_card_is_its_sidegrade() {
    // The near-duplicate Query's unpruned #2 and #3 share #1's Build Signature: the
    // greatblade with the duelist, a fighting style it cannot use (E 26.08, 94.7% of #1's
    // 27.55), and the plainblade, a weapon of the same style (24.61, 89.3%). The first is a
    // Sidegrade of #1; the second is further than a tenth behind it.
    let pack = fixtures::pack::<TestRules>();
    let query = compilable(fixtures::query_under::<TestRules>("l5-nova-ac15-warrior"));
    let result = mm_solver::solve(&pack, &query, &Options::default()).expect("solves");
    let pool = &result.pool;
    let unpruned: Vec<_> = pool
        .rank(pool.grid().query_point(), &Lens::Expected)
        .into_iter()
        .take(3)
        .map(|r| r.candidate.entry.canonical.clone())
        .collect();
    let first = &result.ranked[0];
    assert_eq!(first.entry.canonical, unpruned[0]);
    let duelist = id("test:feat/test-duelist|tst");
    assert!(unpruned[1].feats.contains(&duelist));
    assert_eq!(
        unpruned[2].loadout.main_hand,
        id("test:item/test-plainblade|tst")
    );
    assert_eq!(first.sidegrades.len(), 1, "{:#?}", first.sidegrades);
    assert_eq!(first.sidegrades[0].build, unpruned[1]);
    assert!(
        result
            .ranked
            .iter()
            .all(|shown| !unpruned[1..].contains(&shown.entry.canonical))
    );
}
