//! The Tape and the Moments algebra (spec #89, seam 3: `mm_engine::tape`; seam 2: the
//! engine selector of `mm_engine::evaluate`). The interpreter is the Tape's reference
//! (ADR-0056), and `legal_steps`/`apply` are its legality authority (ADR-0012).

use std::num::NonZeroU32;

use mm_core::{AssumptionSet, EncounterProfile};
use mm_engine::tape::{self, NodeKind, Tape};
use mm_engine::turn::{self, Outcome, Step, TurnState};
use mm_engine::{CombatKit, Engine, Evaluation, KitShape, LaneResult, Mode};
use mm_testkit::fixtures;
use mm_testkit::test_rules::TestRules;

/// The Nova horizons the tests trace: one round, the default two, and three.
const ROUNDS: [u32; 3] = [1, 2, 3];

fn n(n: u32) -> NonZeroU32 {
    NonZeroU32::new(n).expect("not zero")
}

/// Every fixture Build's kit under 2024, and the striker, which only `TestRules` has.
fn fixture_kits() -> Vec<(String, CombatKit)> {
    let mut kits: Vec<(String, CombatKit)> = fixtures::builds()
        .into_iter()
        .map(|build| {
            let kit = fixtures::kit(&build);
            (build, kit)
        })
        .collect();
    kits.push((
        "striker-1".to_owned(),
        fixtures::kit_under::<TestRules>("striker-1"),
    ));
    kits
}

/// Walks every path of `tape` from `node`, in step with the turn state machine from
/// `state` in round `round` (from 0) of `rounds`, and checks that each node offers exactly
/// what `legal_steps` and `apply` allow there.
fn walk(
    shape: &KitShape,
    tape: &Tape,
    node: tape::NodeIx,
    round: u32,
    rounds: u32,
    state: TurnState,
) {
    // An ended turn leads to the next one's start, which is the node the edge points to.
    let (round, state) = if state.ended() && round + 1 < rounds {
        (round + 1, state.next_turn())
    } else {
        (round, state)
    };
    let steps: Vec<Step> = tape.edges(node).iter().map(tape::Edge::step).collect();
    match tape.kind(node) {
        NodeKind::Leaf => {
            assert!(state.ended(), "a leaf is an ended turn");
            assert_eq!(round + 1, rounds, "a leaf ends the last round");
            assert_eq!(steps, []);
        }
        NodeKind::Chance { row, advantage } => {
            assert_eq!(state.pending_roll(), Some(row));
            assert_eq!(state.has_advantage(), advantage);
            assert_eq!(steps, Outcome::ALL.map(Step::Roll).to_vec());
        }
        NodeKind::Decide => {
            assert_eq!(state.pending_roll(), None);
            assert!(!state.ended());
            assert_eq!(steps, turn::legal_steps(shape, state));
        }
    }
    for edge in tape.edges(node) {
        let next = turn::apply(shape, state, edge.step()).expect("the Tape records legal steps");
        walk(shape, tape, edge.to(), round, rounds, next);
    }
}

#[test]
fn every_node_of_a_traced_tape_offers_exactly_the_steps_the_turn_state_machine_allows() {
    for (build, kit) in fixture_kits() {
        for rounds in ROUNDS {
            let tape = tape::trace(&kit.shape, n(rounds));
            let start = TurnState::start(&kit.shape);
            assert!(!tape.is_empty(), "{build}");
            walk(&kit.shape, &tape, tape.root(), 0, rounds, start);
        }
    }
}

/// The Tape engine this ticket supports: plain, neither canonical nor reduced.
const PLAIN: Engine = Engine::Tape {
    canonical: false,
    reduced: false,
};

/// The default assumptions with a Nova of `rounds` rounds against AC 16.
fn assumptions(rounds: u32) -> AssumptionSet {
    AssumptionSet {
        nova_rounds: n(rounds),
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: n(30),
        })
    }
}

fn nova_lanes(evaluation: &Evaluation) -> &[LaneResult] {
    &evaluation.nova.as_ref().expect("Nova mode").lanes
}

/// Each lane's E and SD of damage per round, as bits.
fn e_and_sd_bits(lanes: &[LaneResult]) -> Vec<(i32, u64, u64)> {
    lanes
        .iter()
        .map(|lane| (lane.ac, lane.dpr.to_bits(), lane.sd.to_bits()))
        .collect()
}

#[test]
fn the_moments_algebra_on_the_tape_gives_the_interpreters_nova_dpr_bit_for_bit() {
    for (build, kit) in fixture_kits() {
        for rounds in ROUNDS {
            let root =
                tape::trace(&kit.shape, n(rounds)).backward(&tape::Moments::new(&kit.params));
            let interp =
                mm_engine::evaluate(&kit, &assumptions(rounds), Mode::Nova, Engine::Interp);
            let per_round = f64::from(rounds);
            let from_tape: Vec<(i32, u64)> = root
                .iter()
                .map(|(ac, total)| (ac, (total.mean() / per_round).to_bits()))
                .collect();
            let from_interp: Vec<(i32, u64)> = nova_lanes(&interp)
                .iter()
                .map(|lane| (lane.ac, lane.dpr.to_bits()))
                .collect();
            assert_eq!(from_tape, from_interp, "{build}, {rounds} rounds");
        }
    }
}

#[test]
fn evaluate_on_the_tape_gives_the_interpreters_nova_e_and_sd_rows_bit_for_bit() {
    for (build, kit) in fixture_kits() {
        for rounds in ROUNDS {
            let on = |engine| mm_engine::evaluate(&kit, &assumptions(rounds), Mode::Nova, engine);
            assert_eq!(
                e_and_sd_bits(nova_lanes(&on(PLAIN))),
                e_and_sd_bits(nova_lanes(&on(Engine::Interp))),
                "{build}, {rounds} rounds"
            );
        }
    }
}

#[test]
fn what_is_not_yet_on_the_tape_falls_back_to_the_interpreter() {
    // Sustained, the Reliability Band, Time-to-kill and the Turn Plan come from the
    // interpreter on either engine, so the whole Evaluation is the same.
    for (build, kit) in fixture_kits() {
        let on = |engine| mm_engine::evaluate(&kit, &assumptions(2), Mode::Both, engine);
        assert_eq!(on(PLAIN), on(Engine::Interp), "{build}");
    }
}
