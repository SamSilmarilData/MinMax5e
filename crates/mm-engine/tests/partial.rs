//! Which Partial encodings `compile` notes a Build read (#175, through the `mm-engine`
//! facade): the class, feat and granted-spell shapes the seam-1 fixture, a subclass, does
//! not reach.

use mm_core::RulingSet;
use mm_core::effect::PartialRead;
use mm_engine::CombatKit;
use mm_load::Pack;
use mm_testkit::fixtures;
use mm_testkit::test_rules::TestRules;

/// The end of the warrior's class encoding, as `test-warrior.ron` writes it.
const WARRIOR_END: &str = "            grants: [ExtraAttack(2)],\n        ),\n    ],\n";

/// The Origin feat's empty features, as `test-steady.ron` writes them.
const STEADY_FEATURES: &str = "feat/test-steady|tst\",\n    features: [],\n";

/// The smite spell's Content ID and the opening of its features, as `test-smite.ron`
/// writes them (its record names the spell next, so the record is left alone).
const SMITE_ID: &str = "spell/test-smite|tst\",\n";
const SMITE_FEATURES: &str = "    features: [\n";

/// The fixture pack with an unmodelled feature declared on the warrior at level 2, after
/// the Fighter's Action Surge, one on the Origin feat every fixture Build takes, and one on
/// the smite spell the crusader is granted at level 1.
fn declared() -> Pack<TestRules> {
    fixtures::pack_edited::<TestRules>(|text| {
        text.replace(
            WARRIOR_END,
            &format!(
                "{WARRIOR_END}    unmodelled: [\n        (level: 2, feature: \"Test Surge\", \
                 reason: \"the turn has one Action\"),\n    ],\n"
            ),
        )
        .replace(
            STEADY_FEATURES,
            &format!(
                "{STEADY_FEATURES}    unmodelled: [(feature: \"Test Poise\", reason: \"no \
                 Reactions\")],\n"
            ),
        )
        .replace(
            &format!("{SMITE_ID}{SMITE_FEATURES}"),
            &format!(
                "{SMITE_ID}    unmodelled: [(feature: \"Test Smite on a fiend\", reason: \"no \
                 Fact for the target's type\")],\n{SMITE_FEATURES}"
            ),
        )
    })
}

fn compile(pack: &Pack<TestRules>, build: &str, levels: usize) -> CombatKit {
    let mut build = fixtures::build::<TestRules>(build);
    build.levels.truncate(levels);
    mm_engine::compile(pack, &build, &RulingSet::default()).expect("compiles")
}

fn read(id: &str, unmodelled: &[&str]) -> PartialRead {
    PartialRead {
        id: mm_core::ContentId::parse(id).expect("an ID"),
        unmodelled: unmodelled.iter().map(|&f| f.to_owned()).collect(),
    }
}

#[test]
fn a_class_feature_is_read_from_its_level_and_a_feat_whenever_it_is_taken() {
    let pack = declared();
    let steady = read("test:feat/test-steady|tst", &["Test Poise"]);
    let surge = read("test:class/test-warrior|tst", &["Test Surge"]);
    assert_eq!(
        compile(&pack, "warrior-5", 1).labels.partial,
        vec![steady.clone()]
    );
    assert_eq!(
        compile(&pack, "warrior-5", 2).labels.partial,
        vec![surge.clone(), steady.clone()]
    );
    assert_eq!(
        compile(&pack, "warrior-5", 5).labels.partial,
        vec![surge, steady]
    );
}

#[test]
fn a_granted_spell_is_read_from_the_class_level_that_grants_it() {
    let pack = declared();
    assert_eq!(
        compile(&pack, "crusader-1", 1).labels.partial,
        vec![
            read("test:feat/test-steady|tst", &["Test Poise"]),
            read("test:spell/test-smite|tst", &["Test Smite on a fiend"]),
        ]
    );
}

#[test]
fn a_declaration_changes_neither_fingerprint() {
    let (declared, plain) = (declared(), fixtures::pack::<TestRules>());
    for build in fixtures::builds() {
        let levels = fixtures::build::<TestRules>(&build).levels.len();
        let (with, without) = (
            compile(&declared, &build, levels),
            compile(&plain, &build, levels),
        );
        assert!(!with.labels.partial.is_empty(), "{build}");
        assert!(without.labels.partial.is_empty(), "{build}");
        assert_eq!(with.shape, without.shape, "{build}");
        assert_eq!(with.params, without.params, "{build}");
        assert_eq!(with.shape.key(), without.shape.key(), "{build}");
        assert_eq!(with.params.fp(), without.params.fp(), "{build}");
    }
}
