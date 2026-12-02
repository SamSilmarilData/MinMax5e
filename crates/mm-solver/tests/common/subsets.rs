//! Queries on random parts of the fixture pack, for the proptests that run the solver
//! against brute force (`lattice.rs`, `bound.rs`).

use mm_core::kind;
use mm_core::query::Mode;
use mm_core::{AbilityScores, BaseArrays, ContentId, Query};
use mm_load::Pack;
use mm_testkit::fixtures;
use mm_testkit::test_rules::TestRules;
use proptest::prelude::*;

use crate::common::compilable;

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
pub fn queries_on_subsets() -> impl Strategy<Value = (Query, usize)> {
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
            query.level = crate::common::level(level);
            query.forbid = forbid;
            query.require = require;
            query.base_arrays = BaseArrays::Given(base_arrays);
            query.mode = mode;
            query.assumptions.encounter_profile.target_ac = ac;
            (compilable(query), top)
        })
}
