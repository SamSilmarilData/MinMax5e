//! The Query as a file, and its fingerprint, `QueryFp` (#99).

use std::collections::BTreeSet;

use mm_core::query::Mode;
use mm_core::{AbilityScores, AdvantageState, BaseArrays, ContentId, Query, Resistance};

/// The headline fixture Query's text, without the fields that have defaults.
const TEXT: &str = r"(
    level: 8,
    base_arrays: Given([
        (str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10),
        (str: 12, dex: 15, con: 14, int: 10, wis: 13, cha: 8),
    ]),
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
            base_arrays: BaseArrays::Given(given(&base)[..1].to_vec()),
            ..base.clone()
        },
        Query {
            base_arrays: BaseArrays::PointBuy,
            ..base.clone()
        },
        Query {
            base_arrays: BaseArrays::StandardArray,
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
    let mut arrays = given(&base).to_vec();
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
        base_arrays: BaseArrays::Given(arrays),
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

/// The Base arrays of `query`, which are given.
fn given(query: &Query) -> &[AbilityScores] {
    match &query.base_arrays {
        BaseArrays::Given(arrays) => arrays,
        other => panic!("the fixture gives its arrays, not {other:?}"),
    }
}

#[test]
fn each_way_of_making_base_arrays_reads_and_writes_as_ron() {
    let given = given(&query()).to_vec();
    for (text, arrays) in [
        ("PointBuy", BaseArrays::PointBuy),
        ("StandardArray", BaseArrays::StandardArray),
        (
            "Given([(str:15,dex:13,con:14,int:8,wis:12,cha:10),(str:12,dex:15,con:14,int:10,wis:13,cha:8)])",
            BaseArrays::Given(given),
        ),
    ] {
        let read: BaseArrays = ron::from_str(text).expect("parses");
        assert_eq!(read, arrays);
        assert_eq!(ron::to_string(&arrays).expect("writes"), text);
    }
}

/// The point-buy cost of each score from 8 to 15, as the 2024 rules give it, written out
/// apart from `mm_core`'s.
const COST: [(i32, u32); 8] = [
    (8, 0),
    (9, 1),
    (10, 2),
    (11, 3),
    (12, 4),
    (13, 5),
    (14, 7),
    (15, 9),
];

fn cost(scores: &AbilityScores) -> u32 {
    [
        scores.str, scores.dex, scores.con, scores.int, scores.wis, scores.cha,
    ]
    .iter()
    .map(|score| {
        COST.iter()
            .find(|(s, _)| s == score)
            .map(|&(_, cost)| cost)
            .unwrap_or_else(|| panic!("{score} is not a point-buy score"))
    })
    .sum()
}

/// How many arrays have a cost `counted`, by a loop over all 8⁶ choices of six costs.
fn count_by_loop(counted: impl Fn(u32) -> bool) -> usize {
    let costs: Vec<u32> = COST.iter().map(|&(_, cost)| cost).collect();
    let mut count = 0;
    for i in 0..8usize.pow(6) {
        let total: u32 = (0..6).map(|digit| costs[i / 8usize.pow(digit) % 8]).sum();
        if counted(total) {
            count += 1;
        }
    }
    count
}

#[test]
fn point_buy_is_every_array_of_scores_8_to_15_within_the_budget_once() {
    for budget in [0, 1, 5, 14, 27, 54] {
        let arrays = BaseArrays::point_buy(budget);
        let distinct: BTreeSet<&AbilityScores> = arrays.iter().collect();
        assert_eq!(distinct.len(), arrays.len(), "a repeat at {budget}");
        for array in &arrays {
            assert!(cost(array) <= budget, "{array:?} over {budget}");
        }
        assert_eq!(
            arrays.len(),
            count_by_loop(|cost| cost <= budget),
            "at {budget}"
        );
    }
    // Architecture §5.1's 12,282 counts the arrays that spend exactly 27, as research 05
    // §1.4 does beside the 191,587 that spend at most 27; point buy keeps those too.
    assert_eq!(count_by_loop(|cost| cost <= 27), 191_587);
    assert_eq!(count_by_loop(|cost| cost == 27), 12_282);
    assert_eq!(BaseArrays::PointBuy.expand(), BaseArrays::point_buy(27));
}

#[test]
fn the_standard_array_is_its_720_placements() {
    let arrays = BaseArrays::StandardArray.expand();
    let distinct: BTreeSet<&AbilityScores> = arrays.iter().collect();
    assert_eq!(distinct.len(), 720);
    assert_eq!(arrays.len(), 720);
    for array in &arrays {
        let mut scores = [
            array.str, array.dex, array.con, array.int, array.wis, array.cha,
        ];
        scores.sort_unstable();
        assert_eq!(scores, [8, 10, 12, 13, 14, 15], "{array:?}");
    }
}

#[test]
fn given_arrays_expand_to_themselves_once_each() {
    let base = query();
    let mut arrays = given(&base).to_vec();
    let mut expected = arrays.clone();
    expected.sort_unstable();
    arrays.reverse();
    arrays.push(arrays[0]);
    assert_eq!(BaseArrays::Given(arrays).expand(), expected);
}

#[test]
fn a_query_file_that_gives_no_base_arrays_is_refused_as_it_reads() {
    // As a level outside 1 to 20 is (#144): the file does not read.
    let text = TEXT.replace(
        "Given([
        (str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10),
        (str: 12, dex: 15, con: 14, int: 10, wis: 13, cha: 8),
    ])",
        "Given([])",
    );
    assert!(text.contains("Given([])"), "{text}");
    let error = ron::Options::default()
        .from_str::<Query>(&text)
        .expect_err("no arrays given");
    assert!(
        error
            .to_string()
            .contains("a Query that gives its Base arrays gives at least one"),
        "{error}"
    );
}
