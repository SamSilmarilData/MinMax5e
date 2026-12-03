//! The brute-force enumerator (`mm_testkit::brute_force`) on the fixture pack: the space it
//! covers, the legality it applies, and the properties spec #89's solver tickets rely on
//! the fixture space having (#98).

use mm_core::{ContentId, Query};
use mm_rules_2024::Rules2024;
use mm_testkit::brute_force;
use mm_testkit::evaluation::exact_text;
use mm_testkit::fixtures;

fn id(text: &str) -> ContentId {
    ContentId::parse(text).expect("a Content ID")
}

/// The headline fixture Query, at `level` and for the warrior only.
fn warriors_at(level: u8) -> Query {
    Query {
        level: mm_core::Level::try_from(level).expect("a level from 1 to 20"),
        class: Some(id("2024:class/test-warrior|tst")),
        ..fixtures::query("l8-sustained-ac17")
    }
}

#[test]
fn a_level_1_warrior_has_one_build_per_choice_the_pack_offers() {
    // 3 species × 2 base arrays × 7 background increases (+2/+1 over Str, Dex and Con in
    // either order, or +1 to each) × 2 fighting styles × 3 weapons. Level 1 has no
    // subclass and no other feat slot, and no two of these give the same Build.
    let builds = brute_force::builds(&fixtures::pack::<Rules2024>(), &warriors_at(1));
    assert_eq!(builds.len(), 3 * 2 * 7 * 2 * 3);
}

const HEAVY_HITTER: &str = "2024:feat/test-heavy-hitter|tst";
const ATHLETE: &str = "2024:feat/test-athlete|tst";

/// The Dex-first base array (Str 12) with the background's +2 to Dex and +1 to Con: Str 12
/// until a feat raises it, below the heavy-hitter's Str 13.
fn dex_first(str: i32) -> mm_core::AbilityScores {
    mm_core::AbilityScores {
        str,
        dex: 17,
        con: 15,
        int: 10,
        wis: 13,
        cha: 8,
    }
}

#[test]
fn a_feat_is_taken_only_where_its_prerequisite_holds_at_its_slot() {
    let pack = fixtures::pack::<Rules2024>();
    let has = |builds: &[mm_core::Build], abilities, feats: &[&str]| {
        let feats: Vec<ContentId> = feats.iter().map(|f| id(f)).collect();
        builds.iter().any(|b| {
            b.abilities == abilities
                && b.feats.contains(&feats[0])
                && feats.iter().all(|f| b.feats.contains(f))
        })
    };
    // At level 4, Str 12 cannot take the heavy-hitter (Str 13), so its +1 never makes 13.
    let level_4 = brute_force::builds(&pack, &warriors_at(4));
    assert!(!has(&level_4, dex_first(13), &[HEAVY_HITTER]));
    assert!(
        has(&level_4, dex_first(13), &[ATHLETE]),
        "the athlete raises Str to 13"
    );
    // At level 8, the athlete's +1 at level 4 meets it for the slot at 8: 12 → 13 → 14.
    let level_8 = brute_force::builds(&pack, &warriors_at(8));
    assert!(has(&level_8, dex_first(14), &[ATHLETE, HEAVY_HITTER]));
    // Every Build with the heavy-hitter met Str 13 before its +1.
    for build in level_4.iter().chain(&level_8) {
        if build.feats.contains(&id(HEAVY_HITTER)) {
            assert!(build.abilities.str >= 14, "{build:?}");
        }
    }
}

#[test]
fn a_build_takes_one_subclass_of_its_class_from_level_3() {
    let pack = fixtures::pack::<Rules2024>();
    for (level, expected) in [(2, 0), (3, 1), (8, 1)] {
        for build in brute_force::builds(&pack, &warriors_at(level)) {
            assert_eq!(build.subclasses.len(), expected, "level {level}");
            for subclass in &build.subclasses {
                assert!(subclass.as_str().starts_with("2024:subclass/test-warrior/"));
            }
        }
    }
    let subclasses: std::collections::BTreeSet<_> = brute_force::builds(
        &pack,
        &Query {
            class: None,
            ..warriors_at(3)
        },
    )
    .into_iter()
    .flat_map(|b| b.subclasses)
    .collect();
    assert_eq!(subclasses.len(), 4, "two subclasses of each of two classes");
}

#[test]
fn a_class_whose_slot_table_stops_below_the_level_has_no_build_there() {
    // The crusader's slot table has 11 rows; the warrior casts no spells.
    let crusader = id("2024:class/test-crusader|tst");
    let at = |level: u8| {
        let query = Query {
            level: mm_core::Level::try_from(level).expect("a level from 1 to 20"),
            ..fixtures::query("l8-sustained-ac17")
        };
        brute_force::builds(&fixtures::pack::<Rules2024>(), &query)
    };
    assert!(at(11).iter().any(|build| build.levels[0] == crusader));
    let level_12 = at(12);
    assert_ne!(level_12, []);
    assert!(level_12.iter().all(|build| build.levels[0] != crusader));
}

#[test]
fn the_required_and_forbidden_content_ids_bound_the_space() {
    let pack = fixtures::pack::<Rules2024>();
    let starborn = id("2024:species/test-starborn|tst");
    let all = brute_force::builds(&pack, &warriors_at(1));
    let with = brute_force::builds(
        &pack,
        &Query {
            require: vec![starborn.clone()],
            ..warriors_at(1)
        },
    );
    let without = brute_force::builds(
        &pack,
        &Query {
            forbid: vec![starborn.clone()],
            ..warriors_at(1)
        },
    );
    assert_eq!(with.len() * 3, all.len(), "one species in three");
    assert_eq!(with.len() + without.len(), all.len());
    assert!(with.iter().all(|b| b.species == starborn));
    assert!(without.iter().all(|b| b.species != starborn));
}

/// Every Build of the near-duplicate Query's warriors, the starborn allowed, evaluated.
fn level_5_warriors() -> (Query, Vec<brute_force::Scored>) {
    let query = Query {
        forbid: Vec::new(),
        ..fixtures::query("l5-nova-ac15-warrior")
    };
    let scored = brute_force::evaluate_all(
        &fixtures::pack::<Rules2024>(),
        &query,
        &mm_core::RulingSet::default(),
    );
    (query, scored)
}

/// The scored Build that is `build` with `change` applied.
fn twin<'s>(
    scored: &'s [brute_force::Scored],
    build: &mm_core::Build,
    change: impl Fn(&mut mm_core::Build),
) -> &'s brute_force::Scored {
    let mut wanted = build.clone();
    change(&mut wanted);
    scored
        .iter()
        .find(|s| s.build == wanted)
        .unwrap_or_else(|| panic!("{wanted:?} is in the space"))
}

#[test]
fn the_folk_and_the_kin_are_dpr_neutral_twins_and_the_starborn_is_not() {
    let (_, scored) = level_5_warriors();
    let [folk, kin, starborn] = [
        "2024:species/test-folk|tst",
        "2024:species/test-kin|tst",
        "2024:species/test-starborn|tst",
    ]
    .map(id);
    let mut starborn_differs = false;
    for one in scored.iter().filter(|s| s.build.species == folk) {
        let as_kin = twin(&scored, &one.build, |b| b.species = kin.clone());
        assert_eq!(
            exact_text(&as_kin.evaluation),
            exact_text(&one.evaluation),
            "{:?}",
            one.build
        );
        let as_starborn = twin(&scored, &one.build, |b| b.species = starborn.clone());
        starborn_differs |=
            exact_text(&as_starborn.evaluation.nova) != exact_text(&one.evaluation.nova);
    }
    assert!(starborn_differs);
}

#[test]
fn the_plainblade_is_dominated_by_the_greatblade() {
    // The same Build with the greatblade instead deals at least as much at every AC.
    let (_, scored) = level_5_warriors();
    let [plainblade, greatblade] = [
        "2024:item/test-plainblade|tst",
        "2024:item/test-greatblade|tst",
    ]
    .map(id);
    let lanes = |s: &brute_force::Scored| s.evaluation.nova.clone().expect("Nova").lanes;
    let mut strictly = false;
    for one in scored
        .iter()
        .filter(|s| s.build.loadout.main_hand == plainblade)
    {
        let better = twin(&scored, &one.build, |b| {
            b.loadout.main_hand = greatblade.clone();
        });
        for (worse, better) in lanes(one).iter().zip(lanes(better)) {
            assert!(better.dpr >= worse.dpr, "AC {} {:?}", worse.ac, one.build);
            strictly |= better.dpr > worse.dpr;
        }
    }
    assert!(strictly);
}

#[test]
fn the_near_duplicate_querys_top_3_differ_only_in_damage_neutral_picks() {
    let query = fixtures::query("l5-nova-ac15-warrior");
    let scored = brute_force::evaluate_all(
        &fixtures::pack::<Rules2024>(),
        &query,
        &mm_core::RulingSet::default(),
    );
    let top = brute_force::ranked(scored, &query);
    let (first, rest) = top.split_first().expect("a Build");
    for other in &rest[..2] {
        assert_eq!(other.dpr(&query).to_bits(), first.dpr(&query).to_bits());
        assert_eq!(exact_text(&other.evaluation), exact_text(&first.evaluation));
        let (a, b) = (&first.build, &other.build);
        assert_eq!(
            (
                &a.levels,
                &a.subclasses,
                &a.feats,
                &a.loadout,
                a.abilities.str
            ),
            (
                &b.levels,
                &b.subclasses,
                &b.feats,
                &b.loadout,
                b.abilities.str
            ),
        );
        assert_ne!(a, b);
    }
}

#[test]
fn every_build_of_every_fixture_query_compiles_and_evaluates() {
    // The level-8 headline Query is the whole fixture space at level 8 (#98): its Build
    // count goes in the ticket's summary, and its run time is printed, never asserted.
    let pack = fixtures::pack::<Rules2024>();
    for name in fixtures::queries() {
        let query = fixtures::query(&name);
        let start = std::time::Instant::now();
        let scored = brute_force::evaluate_all(&pack, &query, &mm_core::RulingSet::default());
        assert!(!scored.is_empty(), "{name}");
        assert!(scored.iter().all(|s| s.dpr(&query) > 0.0), "{name}");
        eprintln!("{name}: {} Builds in {:.1?}", scored.len(), start.elapsed());
    }
}

#[test]
fn a_feat_is_taken_once_and_the_origin_feat_not_again() {
    // No fixture feat is repeatable, and the general slots also take Origin feats, so only
    // the rule against retaking keeps the Origin feat out of them.
    for build in brute_force::builds(&fixtures::pack::<Rules2024>(), &warriors_at(8)) {
        let distinct: std::collections::BTreeSet<_> = build.feats.iter().collect();
        assert_eq!(distinct.len(), build.feats.len(), "{build:?}");
        assert!(!build.feats.contains(&build.origin_feat), "{build:?}");
    }
}

#[test]
fn no_increase_takes_a_score_past_20() {
    // From Str 18, the background's +2 and two half-feats' +1s would make 22.
    let query = Query {
        base_arrays: mm_core::BaseArrays::Given(vec![mm_core::AbilityScores {
            str: 18,
            dex: 13,
            con: 14,
            int: 8,
            wis: 12,
            cha: 10,
        }]),
        ..warriors_at(8)
    };
    let builds = brute_force::builds(&fixtures::pack::<Rules2024>(), &query);
    let highest = builds.iter().map(|b| b.abilities.str).max();
    assert_eq!(highest, Some(brute_force::ABILITY_SCORE_MAX));
}
