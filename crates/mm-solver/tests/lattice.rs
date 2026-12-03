//! The kit lattice (`mm_solver::lattice`) against brute force (`mm_testkit::brute_force`),
//! the solver's reference (spec #89, "Testing Decisions"; #100): unpruned, it holds every
//! Build of the space once, each under its own kit; pruned, it keeps the top K.
//!
//! The pack is mirrored under `TestRules`, as `solve.rs` says why, and each Query is
//! narrowed by `common::compilable`. The fixture Queries as they stand are checked under
//! the 2024 Ruleset in `crates/mm-cli/tests/solve.rs`.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use mm_core::{Ability, AbilityScores, Build, ContentId, Query, RulingSet};
use mm_load::Pack;
use mm_solver::lattice::{
    Alternatives, Entry, Lattice, OriginAndFeats, OriginChange, Origins, lattice,
};
use mm_solver::{Lens, Options, SolveError};
use mm_testkit::keys::Keys;
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};
use proptest::prelude::*;

mod common;
#[path = "common/subsets.rs"]
mod subsets;
use common::{compilable, id, level};
use subsets::queries_on_subsets;

/// The fixture Queries, and variants that reach other levels and the require and forbid
/// filters.
fn queries() -> Vec<Query> {
    let headline = fixtures::query_under::<TestRules>("l8-sustained-ac17");
    let mut all: Vec<Query> = fixtures::queries()
        .iter()
        .map(|n| fixtures::query_under::<TestRules>(n))
        .collect();
    all.extend([1, 3, 4].map(|n| Query {
        level: level(n),
        ..headline.clone()
    }));
    all.push(Query {
        level: level(4),
        require: vec![id("test:feat/test-athlete|tst")],
        forbid: vec![id("test:item/test-greatblade|tst")],
        ..headline
    });
    all.into_iter().map(compilable).collect()
}

/// The options of a Solve that shows the top `top` from a pool of `top` a grid point, so
/// the skyline keeps the top `top` too.
fn options(prune: bool, top: usize) -> Options {
    let top = NonZeroUsize::new(top).expect("not zero");
    Options {
        prune,
        top,
        pool: top,
        ..Options::default()
    }
}

fn built(pack: &Pack<TestRules>, query: &Query, options: &Options) -> Lattice {
    lattice(pack, query, options).expect("the lattice compiles")
}

fn keys(pack: &Pack<TestRules>, build: &Build) -> Keys {
    Keys::of(&mm_engine::compile(pack, build, &RulingSet::default()).expect("compiles"))
}

#[test]
fn unpruned_the_lattice_holds_every_brute_force_build_once_under_its_own_kit() {
    let pack = fixtures::pack::<TestRules>();
    for query in queries() {
        let expected = brute_force::builds(&pack, &query);
        assert!(!expected.is_empty(), "{query:?}");
        // The variants reach the filters: brute force names what they require, and
        // their forbids narrow its space.
        let named = |id: &ContentId| expected.iter().any(|b| b.content_ids().any(|c| c == id));
        assert!(query.require.iter().all(named), "{query:?}");
        let unforbidden = Query {
            forbid: compilable(Query {
                forbid: Vec::new(),
                ..query.clone()
            })
            .forbid,
            ..query.clone()
        };
        if unforbidden.forbid.len() < query.forbid.len() {
            let all = brute_force::builds(&pack, &unforbidden);
            assert!(all.len() > expected.len(), "the forbid narrows {query:?}");
        }
        let whole = built(&pack, &query, &options(false, 3));
        let mut covered: Vec<Build> = Vec::new();
        let mut kits = BTreeSet::new();
        for entry in &whole.entries {
            let kit = keys(&pack, &entry.canonical);
            assert!(kits.insert((kit.shape_key.clone(), kit.params_fp.clone())));
            let builds: Vec<Build> = entry.builds().collect();
            assert_eq!(builds.iter().min(), Some(&entry.canonical), "{query:?}");
            for build in builds {
                assert_eq!(keys(&pack, &build), kit, "{build:?} in {query:?}");
                covered.push(build);
            }
        }
        covered.sort();
        assert_eq!(covered, expected, "{query:?}");
    }
}

#[test]
fn the_twin_species_share_a_factor_class_and_the_dominated_weapon_has_its_own() {
    let pack = fixtures::pack::<TestRules>();
    let query = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let whole = built(&pack, &query, &options(false, 3));
    let folk = id("test:species/test-folk|tst");
    let kin = id("test:species/test-kin|tst");
    let plain = id("test:item/test-plainblade|tst");
    for row in whole.entries.iter().flat_map(|entry| &entry.rows) {
        assert_eq!(row.species.contains(&folk), row.species.contains(&kin));
        assert!(!row.weapons.contains(&plain) || row.weapons == [plain.clone()]);
    }
}

#[test]
fn pruning_drops_entries_but_not_the_top_k() {
    let pack = fixtures::pack::<TestRules>();
    for query in queries() {
        for top in [1, 3, 10, 40] {
            let whole = mm_solver::solve(&pack, &query, &options(false, top)).expect("solves");
            let pruned = mm_solver::solve(&pack, &query, &options(true, top)).expect("solves");
            assert_eq!(pruned, whole, "top {top}, {query:?}");
        }
    }
    let headline = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let whole = built(&pack, &headline, &options(false, 3)).entries.len();
    let pruned = built(&pack, &headline, &options(true, 3)).entries.len();
    assert!(pruned < whole, "{pruned} of {whole}");
}

#[test]
fn the_lattice_counts_its_kit_shapes_and_the_rows_its_skyline_drops() {
    let pack = fixtures::pack::<TestRules>();
    for query in queries() {
        for prune in [false, true] {
            let built = built(&pack, &query, &options(prune, 3));
            let shapes: BTreeSet<_> = (built.entries.iter())
                .map(|entry| keys(&pack, &entry.canonical).shape_key)
                .collect();
            assert_eq!(built.shapes, shapes.len(), "prune {prune}, {query:?}");
            assert!(built.shapes <= built.entries.len(), "{query:?}");
            if !prune {
                assert_eq!(built.dropped, 0, "{query:?}");
            }
        }
    }
    let headline = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    assert!(built(&pack, &headline, &options(true, 3)).dropped > 0);
}

#[test]
fn at_a_pool_of_3_the_headline_querys_counters_show_the_skyline_dropping_rows() {
    // At the default pool of 20 the skyline drops no row on the fixture pack, so the CLI's
    // counter snapshots read `dropped: 0`; this one pins what it drops at a pool of 3, so
    // a skyline that stopped pruning changes a snapshot.
    let pack = fixtures::pack::<TestRules>();
    let headline = compilable(fixtures::query_under::<TestRules>("l8-sustained-ac17"));
    let (_, counters) =
        mm_solver::solve_with_counters(&pack, &headline, &options(true, 3)).expect("solves");
    assert!(counters.lattice.dropped > 0, "{counters:?}");
    insta::assert_ron_snapshot!("l8-sustained-ac17-pool-3-counters", counters);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn on_random_subsets_the_joins_top_k_is_brute_forces((query, top) in queries_on_subsets()) {
        let pack = fixtures::pack::<TestRules>();
        let expected = brute_force::ranked_kits(brute_force::ranked(
            brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
            &query,
        ));
        // The strategy forbids any part of the pack and requires up to one ID, so it makes
        // Queries with no legal Build, and ones that require what they forbid: the solver
        // refuses each, and only those.
        let contradictory = query.require.iter().find(|id| query.forbid.contains(id));
        let solved = match mm_solver::solve(&pack, &query, &options(true, top)) {
            Err(SolveError::RequiredAndForbidden { id }) => {
                prop_assert_eq!(Some(&id), contradictory);
                return Ok(());
            }
            Err(SolveError::NoBuild { .. }) => {
                prop_assert_eq!(contradictory, None);
                prop_assert!(expected.is_empty());
                return Ok(());
            }
            Err(error) => panic!("{error}"),
            Ok(solved) => solved,
        };
        prop_assert_eq!(contradictory, None);
        prop_assert!(!expected.is_empty());
        // The top K by E before diversity, which brute force ranks.
        let (pool, point) = (&solved.pool, solved.pool.grid().query_point());
        let ranked = pool.rank(point, &Lens::Expected);
        let got: Vec<_> = ranked.iter().take(top).collect();
        prop_assert_eq!(got.len(), expected.len().min(top));
        for (got, want) in got.iter().zip(&expected) {
            prop_assert_eq!(&got.candidate.entry.canonical, &want.build);
            prop_assert_eq!(got.e(point).to_bits(), want.dpr(&query).to_bits());
        }
    }
}

#[test]
fn an_entrys_alternatives_are_each_factors_other_values_and_origins_read_as_changes() {
    // Hand-built: the canonical Build's row holds a twin species and two other origins;
    // a second row repeats one of them under another weapon. The IDs need not be in the
    // pack: `alternatives` reads the rows alone.
    let canonical = fixtures::build::<TestRules>("crusader-5");
    let mut entry = Entry::of(&canonical);
    let own = OriginAndFeats::of(&canonical);
    let swapped = OriginAndFeats {
        abilities: AbilityScores {
            dex: 12,
            con: 13,
            ..own.abilities
        },
        feats: vec![id("test:feat/test-athlete|tst")],
        ..own.clone()
    };
    let other_background = OriginAndFeats {
        background: id("test:background/test-sailor|tst"),
        origin_feat: id("test:feat/test-alert|tst"),
        ..own.clone()
    };
    let row = &mut entry.rows[0];
    row.species.push(id("test:species/test-kin|tst"));
    row.origins = Origins::listed(vec![own.clone(), swapped.clone(), other_background])
        .expect("three members");
    let mut second = entry.rows[0].clone();
    second.origins = Origins::listed(vec![swapped]).expect("one member");
    second.weapons = vec![id("test:item/test-sideblade|tst")];
    entry.rows.push(second);

    let alternatives = entry.alternatives();
    assert_eq!(alternatives.class_picks, []);
    assert_eq!(alternatives.species, [id("test:species/test-kin|tst")]);
    assert_eq!(alternatives.weapons, [id("test:item/test-sideblade|tst")]);
    assert_eq!(
        alternatives.origins,
        [
            OriginChange {
                background: None,
                scores: vec![(Ability::Dex, 12), (Ability::Con, 13)],
                taken: vec![id("test:feat/test-athlete|tst")],
                replaced: vec![id("test:feat/test-heavy-hitter|tst")],
            },
            OriginChange {
                background: Some(id("test:background/test-sailor|tst")),
                scores: vec![],
                taken: vec![id("test:feat/test-alert|tst")],
                replaced: vec![id("test:feat/test-steady|tst")],
            },
        ]
    );
    // A one-Build entry has none.
    assert_eq!(
        Entry::of(&canonical).alternatives(),
        Alternatives::default()
    );
}

/// The fixture pack with prerequisites that read Dex and Con as well as Str, at two
/// scores, so that the origin-and-feats join clamps them (the `origin` module doc's
/// "Scores clamped", and the `base_arrays` module doc's "Clamped scores"): the durable
/// feat needs Dex or Con 16, and the athlete Con 15, which only some backgrounds and
/// increases reach from the fixture Queries' arrays.
fn prerequisites_on_dex_and_con() -> Pack<TestRules> {
    const DURABLE: &str =
        "ability_increase: Some((alternatives: [(abilities: [Con], amount: 1)])),";
    const ATHLETE: &str =
        "ability_increase: Some((alternatives: [(abilities: [Str, Dex], amount: 1)])),";
    const PLAIN: &str = "prerequisite: (level: Some(4)),\n        ";
    fixtures::pack_edited::<TestRules>(|text| {
        text.replace(
            &format!("{PLAIN}{DURABLE}"),
            &format!(
                "prerequisite: (level: Some(4), ability: Some((abilities: [Dex, Con], score: 16))),\n        {DURABLE}"
            ),
        )
        .replace(
            &format!("{PLAIN}{ATHLETE}"),
            &format!(
                "prerequisite: (level: Some(4), ability: Some((abilities: [Con], score: 15))),\n        {ATHLETE}"
            ),
        )
    })
}

#[test]
fn clamping_the_scores_prerequisites_read_changes_no_kit_canonical_build_or_alternative() {
    // Brute force reads every score as it is, so a clamp that merged what it should not
    // shows here as a Build missing or under another kit, or a canonical Build that is not
    // its entry's least. An entry's alternatives are its rows' members, so its Builds less
    // the canonical one; pruned and unpruned Solves, alternatives included, must agree.
    let pack = prerequisites_on_dex_and_con();
    let plain = fixtures::pack::<TestRules>();
    let mut bitten = false;
    for query in queries() {
        let expected = brute_force::builds(&pack, &query);
        bitten |= expected != brute_force::builds(&plain, &query);
        let whole = built(&pack, &query, &options(false, 3));
        let mut covered: Vec<Build> = Vec::new();
        let mut kits = BTreeSet::new();
        for entry in &whole.entries {
            let kit = keys(&pack, &entry.canonical);
            assert!(kits.insert((kit.shape_key.clone(), kit.params_fp.clone())));
            let builds: Vec<Build> = entry.builds().collect();
            assert_eq!(builds.iter().min(), Some(&entry.canonical), "{query:?}");
            for build in builds {
                assert_eq!(keys(&pack, &build), kit, "{build:?} in {query:?}");
                covered.push(build);
            }
        }
        covered.sort();
        assert_eq!(covered, expected, "{query:?}");
        for top in [1, 3, 10] {
            let whole = mm_solver::solve(&pack, &query, &options(false, top)).expect("solves");
            let pruned = mm_solver::solve(&pack, &query, &options(true, top)).expect("solves");
            assert_eq!(pruned, whole, "top {top}, {query:?}");
        }
    }
    assert!(bitten, "the prerequisites rule some Build out");
}
