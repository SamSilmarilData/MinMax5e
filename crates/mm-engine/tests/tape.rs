//! The Tape and the Moments algebra (spec #89, seam 3: `mm_engine::tape`; seam 2: the
//! engine selector of `mm_engine::evaluate`). The interpreter is the Tape's reference
//! (ADR-0056), and `legal_steps`/`apply`, with the day's `Boundary`, are its legality
//! authority (ADR-0012).

use std::collections::HashSet;
use std::num::NonZeroU32;

use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, RulingSet};
use mm_engine::tape::{self, NodeIx, NodeKind, Tape};
use mm_engine::turn::{self, Boundary, Outcome, Step, TurnState};
use mm_engine::{CombatKit, Engine, Evaluation, Horizons, KitShape, LaneResult, Mode};
use mm_testkit::fixtures;
use mm_testkit::keys::Keys;
use mm_testkit::test_rules::TestRules;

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

/// The horizon sets the tests trace: the defaults, a Nova of three rounds, and the
/// hand-count fixture's day (three encounters of four rounds, a short rest after the first).
fn horizon_sets() -> Vec<Horizons> {
    let hand_count = fixtures::assumptions("hand-count");
    vec![
        Horizons::default(),
        Horizons {
            nova: n(3),
            ..Horizons::default()
        },
        Horizons::default().covering(&hand_count),
    ]
}

/// `kit` with its shape set to support `horizons`.
fn with_horizons(kit: &CombatKit, horizons: &Horizons) -> CombatKit {
    let mut kit = kit.clone();
    kit.shape.horizons = horizons.clone();
    kit
}

/// Walks every path of `tape` from `node`, in step with the turn state machine from
/// `state` in round `round` (from 0) of `day`, and checks that each node offers exactly
/// what `legal_steps` and `apply` allow there, and that a leaf is the day's last turn.
/// `seen` holds what has been walked already, so each node is walked once per way in.
fn walk(
    shape: &KitShape,
    tape: &Tape,
    day: &AdventuringDayModel,
    (node, round, state): (NodeIx, u32, TurnState),
    seen: &mut HashSet<(NodeIx, u32, TurnState)>,
) {
    if !seen.insert((node, round, state)) {
        return;
    }
    let steps: Vec<Step> = tape.edges(node).iter().map(tape::Edge::step).collect();
    match tape.kind(node) {
        NodeKind::Leaf => {
            assert!(state.ended(), "a leaf is an ended turn");
            assert_eq!(
                Boundary::after(day, round),
                Boundary::End,
                "a leaf ends the day's last round"
            );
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
        // An ended turn before the day's end leads to the next one's start, which is the
        // node the edge points to.
        let (round, next) = match Boundary::after(day, round).cross(shape, next) {
            Some(crossed) if next.ended() => (round + 1, crossed),
            _ => (round, next),
        };
        walk(shape, tape, day, (edge.to(), round, next), seen);
    }
}

#[test]
fn every_node_under_every_root_offers_exactly_the_steps_the_turn_state_machine_allows() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = with_horizons(&kit, &horizons);
            let tape = tape::trace(&kit.shape);
            let start = TurnState::start(&kit.shape);
            for day in horizons.days() {
                let root = tape.root(&day).expect("a root per horizon");
                walk(
                    &kit.shape,
                    &tape,
                    &day,
                    (root, 0, start),
                    &mut HashSet::new(),
                );
            }
            assert!(!tape.is_empty(), "{build}");
        }
    }
}

#[test]
fn a_tape_has_one_root_per_horizon_its_shape_supports_and_none_for_another() {
    let kit = fixtures::kit("crusader-5");
    let horizons = Horizons {
        nova: n(3),
        ..Horizons::default()
    };
    let tape = tape::trace(&with_horizons(&kit, &horizons).shape);
    // Nova over rounds 1–1, 1–2 and 1–3, and the default day of four encounters of three
    // rounds.
    let days = horizons.days();
    assert_eq!(
        days,
        vec![
            AdventuringDayModel::nova(n(1)),
            AdventuringDayModel::nova(n(2)),
            AdventuringDayModel::nova(n(3)),
            AdventuringDayModel::default(),
        ]
    );
    for day in &days {
        assert!(tape.root(day).is_some(), "{day:?}");
    }
    assert_eq!(tape.root(&AdventuringDayModel::nova(n(4))), None);
}

/// Assumptions against AC 16 with `day` as the Adventuring Day Model, and a Nova as long
/// as the day. The tests read only Sustained, the interpreter's run over `day`.
fn assumptions_for(day: &AdventuringDayModel) -> AssumptionSet {
    AssumptionSet {
        nova_rounds: day.rounds(),
        adventuring_day: day.clone(),
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: n(30),
        })
    }
}

#[test]
fn the_moments_algebra_at_each_root_gives_the_interpreters_e_over_that_horizon_bit_for_bit() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = with_horizons(&kit, &horizons);
            let tape = tape::trace(&kit.shape);
            let values = tape.backward(&tape::Moments::new(&kit.params));
            for day in horizons.days() {
                let root = &values[tape.root(&day).expect("a root per horizon")];
                let per_round = f64::from(day.rounds().get());
                let from_tape: Vec<(i32, u64)> = root
                    .iter()
                    .map(|(ac, total)| (ac, (total.mean() / per_round).to_bits()))
                    .collect();
                // The day as Sustained, which every day is to the interpreter.
                let interp = mm_engine::evaluate(
                    &kit,
                    &assumptions_for(&day),
                    Mode::Sustained,
                    Engine::Interp,
                );
                let from_interp: Vec<(i32, u64)> = interp
                    .sustained
                    .expect("Sustained mode")
                    .lanes
                    .iter()
                    .map(|lane| (lane.ac, lane.dpr.to_bits()))
                    .collect();
                assert_eq!(from_tape, from_interp, "{build}, {day:?}");
            }
        }
    }
}

/// The Tape engine this ticket supports: plain, neither canonical nor reduced.
const PLAIN: Engine = Engine::Tape {
    canonical: false,
    reduced: false,
};

/// The Assumption Sets `evaluate` is checked under: the defaults against AC 16, a Nova of
/// one round and of three, and the hand-count fixture's.
fn assumption_sets() -> Vec<(&'static str, AssumptionSet)> {
    let defaults = AssumptionSet::against(EncounterProfile {
        target_ac: 16,
        target_hp: n(30),
    });
    vec![
        (
            "one round",
            AssumptionSet {
                nova_rounds: n(1),
                ..defaults.clone()
            },
        ),
        (
            "three rounds",
            AssumptionSet {
                nova_rounds: n(3),
                ..defaults.clone()
            },
        ),
        ("hand-count", fixtures::assumptions("hand-count")),
        ("defaults", defaults),
    ]
}

/// Each lane's E and SD of damage per round, as bits.
fn e_and_sd_bits(lanes: &[LaneResult]) -> Vec<(i32, u64, u64)> {
    lanes
        .iter()
        .map(|lane| (lane.ac, lane.dpr.to_bits(), lane.sd.to_bits()))
        .collect()
}

/// The E and SD rows of both modes.
fn both_rows(evaluation: &Evaluation) -> [Vec<(i32, u64, u64)>; 2] {
    [&evaluation.nova, &evaluation.sustained]
        .map(|mode| e_and_sd_bits(&mode.as_ref().expect("both modes").lanes))
}

#[test]
fn evaluate_on_the_tape_gives_the_interpreters_nova_and_sustained_e_and_sd_bit_for_bit() {
    for (build, kit) in fixture_kits() {
        for (name, assumptions) in assumption_sets() {
            let on = |engine| mm_engine::evaluate(&kit, &assumptions, Mode::Both, engine);
            assert_eq!(
                both_rows(&on(PLAIN)),
                both_rows(&on(Engine::Interp)),
                "{build}, {name}"
            );
        }
    }
}

#[test]
fn what_is_not_yet_on_the_tape_falls_back_to_the_interpreter() {
    // The Reliability Band, Time-to-kill and the Turn Plan come from the interpreter on
    // either engine, so the whole Evaluation is the same.
    for (build, kit) in fixture_kits() {
        for (name, assumptions) in assumption_sets() {
            let on = |engine| mm_engine::evaluate(&kit, &assumptions, Mode::Both, engine);
            assert_eq!(on(PLAIN), on(Engine::Interp), "{build}, {name}");
        }
    }
}

#[test]
fn a_nova_horizon_the_shape_supports_selects_a_root_and_keeps_the_shape_key() {
    // The compiled shape supports Nova over rounds 1–2, so asking for one round reads a
    // root of the same Tape: the ShapeKey is the compiled one.
    let kit = fixtures::kit("crusader-5");
    for (name, assumptions) in assumption_sets() {
        let evaluation = mm_engine::evaluate(&kit, &assumptions, Mode::Nova, PLAIN);
        let supported = assumptions.nova_rounds <= kit.shape.horizons.nova
            && assumptions.adventuring_day == kit.shape.horizons.day;
        assert_eq!(
            evaluation.shape_key == kit.shape.key(),
            supported,
            "{name}: the key changes only when the shape must grow to cover the horizons"
        );
    }
}

/// Every kit the `ShapeKey` differential compares: each fixture Build (the striker under
/// `TestRules`) under every option of R-TST-HEW-BONUS, each with every horizon set.
fn differential_kits() -> Vec<(String, CombatKit)> {
    let options = [
        ("attack-action-only", RulingSet::default()),
        ("bonus-action-too", fixtures::ruling_set("hew-with-pb")),
    ];
    let mut kits = Vec::new();
    for (option, rulings) in &options {
        let mut compiled: Vec<(String, CombatKit)> = fixtures::builds()
            .into_iter()
            .map(|name| {
                let kit = fixtures::kit_with(&name, rulings);
                (name, kit)
            })
            .collect();
        compiled.push((
            "striker-1".to_owned(),
            fixtures::kit_ruled::<TestRules>("striker-1", rulings),
        ));
        for (name, kit) in compiled {
            for (i, horizons) in horizon_sets().iter().enumerate() {
                kits.push((
                    format!("{name}, {option}, horizons {i}"),
                    with_horizons(&kit, horizons),
                ));
            }
        }
    }
    kits
}

#[test]
fn shape_key_differential_kits_whose_traced_tapes_differ_have_different_shape_keys() {
    let traced: Vec<(String, Keys, Tape)> = differential_kits()
        .into_iter()
        .map(|(name, kit)| {
            let tape = tape::trace(&kit.shape);
            (name, Keys::of(&kit), tape)
        })
        .collect();
    let mut differing = 0;
    for (i, (name, keys, tape)) in traced.iter().enumerate() {
        for (other, other_keys, other_tape) in &traced[i + 1..] {
            if tape != other_tape {
                differing += 1;
                assert_ne!(
                    keys.shape_key, other_keys.shape_key,
                    "{name} and {other} trace different Tapes under one ShapeKey"
                );
            }
        }
    }
    assert!(differing > 0, "the kits trace more than one Tape");
}
