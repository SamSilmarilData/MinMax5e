//! The kit lattice (`mm_solver::lattice`) against brute force (`mm_testkit::brute_force`),
//! the solver's reference (spec #89, "Testing Decisions"; #100): unpruned, it holds every
//! Build of the space once, each under its own kit; pruned, it keeps the top K.
//!
//! The pack is mirrored under `TestRules`, as `solve.rs` says why. Its own classes, the
//! archcaster and the striker, compile at class level 1 only (the fixtures README says
//! why), so a Query above level 1 forbids them.

use std::collections::BTreeSet;
use std::num::NonZeroUsize;

use mm_core::kind;
use mm_core::query::Mode;
use mm_core::{AbilityScores, Build, ContentId, Query, RulingSet};
use mm_load::Pack;
use mm_solver::Options;
use mm_solver::lattice::{Lattice, lattice};
use mm_testkit::keys::Keys;
use mm_testkit::test_rules::TestRules;
use mm_testkit::{brute_force, fixtures};
use proptest::prelude::*;

const OWN_CLASSES: [&str; 2] = [
    "test:class/test-archcaster|tst",
    "test:class/test-striker|tst",
];

fn id(text: &str) -> ContentId {
    ContentId::parse(text).expect("a Content ID")
}

/// `query` without `TestRules`'s own classes above level 1.
fn compilable(mut query: Query) -> Query {
    if query.level > 1 {
        query.forbid.extend(OWN_CLASSES.map(id));
    }
    query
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
    all.into_iter().map(compilable).collect()
}

fn options(prune: bool, top: usize) -> Options {
    Options {
        prune,
        top: NonZeroUsize::new(top).expect("not zero"),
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

/// Content a generated Query may forbid or require: every species, feat, weapon, class
/// and subclass of the pack.
fn content(pack: &Pack<TestRules>) -> Vec<ContentId> {
    let mut all: Vec<ContentId> = Vec::new();
    all.extend(
        pack.features_defs::<kind::Species>()
            .iter()
            .map(|d| d.record.id.clone()),
    );
    all.extend(
        pack.features_defs::<kind::Feat>()
            .iter()
            .map(|d| d.record.id.clone()),
    );
    all.extend(pack.weapons().iter().map(|w| w.id.clone()));
    all.extend(pack.classes().iter().map(|d| d.record.id.clone()));
    all.extend(pack.subclasses().iter().map(|d| d.record.id.clone()));
    all
}

/// A Query on a random part of the fixture pack: what it forbids is left out of the pack,
/// at a random level, grid point and set of base arrays.
fn queries_on_subsets() -> impl Strategy<Value = (Query, usize)> {
    let pack = fixtures::pack::<TestRules>();
    let content = content(&pack);
    // Arrays that differ in Str alone fill the skyline's windows: the dominance it prunes
    // by is between scores that agree everywhere else.
    let arrays: Vec<AbilityScores> = (8..=18)
        .flat_map(|str| {
            [
                AbilityScores {
                    str,
                    dex: 13,
                    con: 14,
                    int: 8,
                    wis: 12,
                    cha: 10,
                },
                AbilityScores {
                    str,
                    dex: 15,
                    con: 14,
                    int: 10,
                    wis: 13,
                    cha: 8,
                },
            ]
        })
        .collect();
    let n = content.len();
    (
        1..=8u8,
        proptest::sample::subsequence(content.clone(), 0..=n),
        proptest::sample::subsequence(content, 0..=1),
        proptest::sample::subsequence(arrays, 1..=8),
        prop_oneof![Just(Mode::Nova), Just(Mode::Sustained)],
        10..=25i32,
        1..=40usize,
    )
        .prop_map(|(level, forbid, require, base_arrays, mode, ac, top)| {
            let mut query = fixtures::query_under::<TestRules>("l8-sustained-ac17");
            query.level = level;
            query.forbid = forbid;
            query.require = require;
            query.base_arrays = base_arrays;
            query.mode = mode;
            query.assumptions.encounter_profile.target_ac = ac;
            (compilable(query), top)
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn on_random_subsets_the_joins_top_k_is_brute_forces((query, top) in queries_on_subsets()) {
        let pack = fixtures::pack::<TestRules>();
        let solved = mm_solver::solve(&pack, &query, &options(true, top)).expect("solves");
        let expected = brute_force::ranked_kits(brute_force::ranked(
            brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
            &query,
        ));
        prop_assert_eq!(solved.ranked.len(), expected.len().min(top));
        for (got, want) in solved.ranked.iter().zip(&expected) {
            prop_assert_eq!(&got.build, &want.build);
            prop_assert_eq!(got.dpr.to_bits(), want.dpr(&query).to_bits());
        }
    }
}
