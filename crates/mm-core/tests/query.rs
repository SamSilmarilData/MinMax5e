//! The Query as a file, and its fingerprint, `QueryFp` (#99).

use mm_core::query::Mode;
use mm_core::{AdvantageState, ContentId, Query, Resistance};

/// The headline fixture Query's text, without the fields that have defaults.
const TEXT: &str = r"(
    level: 8,
    base_arrays: [
        (str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10),
        (str: 12, dex: 15, con: 14, int: 10, wis: 13, cha: 8),
    ],
    mode: Sustained,
    assumptions: (
        encounter_profile: (target_ac: 17, target_hp: 146),
        adventuring_day: (encounters: 4, rounds_per_encounter: 3, short_rests_after: [2]),
        nova_rounds: 2,
    ),
)";

fn query() -> Query {
    ron::Options::default()
        .from_str(TEXT)
        .expect("the Query parses")
}

fn id(text: &str) -> ContentId {
    ContentId::parse(text).expect("a Content ID")
}

#[test]
fn a_query_file_may_leave_out_the_grid_point_and_the_constraints() {
    let query = query();
    assert_eq!(query.class, None);
    assert!(query.require.is_empty() && query.forbid.is_empty());
    assert_eq!(query.advantage, AdvantageState::Normal);
    assert_eq!(query.resistance, Resistance::Off);
}

#[test]
fn every_field_changes_the_query_fp() {
    let base = query();
    let mut day = base.assumptions.clone();
    day.adventuring_day = mm_core::AdventuringDayModel::nova(std::num::NonZeroU32::MIN);
    let mut ac = base.assumptions.clone();
    ac.encounter_profile.target_ac += 1;
    let mut hp = base.assumptions.clone();
    hp.encounter_profile.target_hp = hp.encounter_profile.target_hp.saturating_add(1);
    let mut nova = base.assumptions.clone();
    nova.nova_rounds = nova.nova_rounds.saturating_add(1);
    let variants = [
        Query {
            level: mm_core::Level::try_from(7u8).expect("in range"),
            ..base.clone()
        },
        Query {
            class: Some(id("2024:class/test-warrior|tst")),
            ..base.clone()
        },
        Query {
            require: vec![id("2024:feat/test-athlete|tst")],
            ..base.clone()
        },
        Query {
            forbid: vec![id("2024:feat/test-athlete|tst")],
            ..base.clone()
        },
        Query {
            base_arrays: base.base_arrays[..1].to_vec(),
            ..base.clone()
        },
        Query {
            mode: Mode::Nova,
            ..base.clone()
        },
        Query {
            assumptions: day,
            ..base.clone()
        },
        Query {
            assumptions: ac,
            ..base.clone()
        },
        Query {
            assumptions: hp,
            ..base.clone()
        },
        Query {
            assumptions: nova,
            ..base.clone()
        },
        Query {
            advantage: AdvantageState::Advantage,
            ..base.clone()
        },
        Query {
            advantage: AdvantageState::Disadvantage,
            ..base.clone()
        },
        Query {
            resistance: Resistance::On,
            ..base.clone()
        },
    ];
    let mut fps = vec![base.fp()];
    for variant in &variants {
        let fp = variant.fp();
        assert!(!fps.contains(&fp), "{variant:?} shares a QueryFp");
        fps.push(fp);
    }
}

#[test]
fn the_order_and_repeats_of_a_set_do_not_change_the_query_fp() {
    let base = query();
    let (athlete, folk) = (
        id("2024:feat/test-athlete|tst"),
        id("2024:species/test-folk|tst"),
    );
    let mut arrays = base.base_arrays.clone();
    arrays.reverse();
    arrays.push(arrays[0]);
    let one = Query {
        require: vec![athlete.clone(), folk.clone()],
        forbid: vec![folk.clone(), athlete.clone()],
        ..base.clone()
    };
    let other = Query {
        require: vec![folk.clone(), athlete.clone(), folk.clone()],
        forbid: vec![athlete, folk],
        base_arrays: arrays,
        ..base
    };
    assert_eq!(one.fp(), other.fp());
}

#[test]
fn a_required_id_and_a_forbidden_one_do_not_share_a_query_fp() {
    let base = query();
    let athlete = id("2024:feat/test-athlete|tst");
    let required = Query {
        require: vec![athlete.clone()],
        ..base.clone()
    };
    let forbidden = Query {
        forbid: vec![athlete],
        ..base
    };
    assert_ne!(required.fp(), forbidden.fp());
}
