//! The Tape, plain and canonical, and the Moments algebra (spec #89, seam 3:
//! `mm_engine::tape`; seam 2: the engine selector of `mm_engine::evaluate`). The
//! interpreter is the Tape's reference (ADR-0056), and `legal_steps`/`apply`, with the
//! day's `Boundary`, are its legality authority (ADR-0012). The plain Tape is the canonical
//! one's reference (ADR-0048).

use std::collections::HashSet;
use std::fmt::Write as _;
use std::num::NonZeroU32;

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, Refresh, RulingSet};
use mm_dice::Pmf;
use mm_engine::tape::{self, NodeIx, NodeKind, Tape};
use mm_engine::turn::{self, Boundary, Outcome, Step, TurnState};
use mm_engine::{
    AttackSource, CombatKit, Engine, Evaluation, Horizons, KitLabels, KitParams, KitShape,
    LaneResult, Mode, OutcomeDamage, RiderParams, RiderShape, RowParams, RowShape, SlotShape,
};
use mm_testkit::fixtures;
use mm_testkit::keys::Keys;
use mm_testkit::strategy;
use mm_testkit::test_rules::TestRules;
use mm_testkit::tolerance::{assert_rounds_to, assert_spike_parity};
use proptest::prelude::*;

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

/// How a Tape was traced: plain, or canonical, each turn starting with its slots clamped.
#[derive(Debug, Clone, Copy)]
enum Traced {
    Plain,
    Canonical,
}

impl Traced {
    const BOTH: [Traced; 2] = [Traced::Plain, Traced::Canonical];

    fn trace(self, shape: &KitShape) -> Tape {
        match self {
            Traced::Plain => tape::trace(shape),
            Traced::Canonical => tape::trace_canonical(shape),
        }
    }

    /// `state`, the start of round `round` (from 0) of `day`, as this Tape records it.
    fn turn_start(
        self,
        shape: &KitShape,
        day: &AdventuringDayModel,
        round: u32,
        state: TurnState,
    ) -> TurnState {
        match self {
            Traced::Plain => state,
            Traced::Canonical => state.clamp_slots(shape, day.rounds().get() - round),
        }
    }
}

/// Walks every path of `tape`, traced as `traced`, from `node`, in step with the turn
/// state machine from `state` in round `round` (from 0) of `day`, and checks that each
/// node offers exactly what `legal_steps` and `apply` allow there, and that a leaf is the
/// day's last turn. `seen` holds what has been walked already, so each node is walked
/// once per way in.
fn walk(
    (shape, tape, traced): (&KitShape, &Tape, Traced),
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
            Some(crossed) if next.ended() => {
                (round + 1, traced.turn_start(shape, day, round + 1, crossed))
            }
            _ => (round, next),
        };
        walk((shape, tape, traced), day, (edge.to(), round, next), seen);
    }
}

#[test]
fn every_node_under_every_root_offers_exactly_the_steps_the_turn_state_machine_allows() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = kit.with_horizons(horizons.clone());
            for traced in Traced::BOTH {
                let tape = traced.trace(&kit.shape);
                for day in horizons.days() {
                    let root = tape.root(&day).expect("a root per horizon");
                    let start =
                        traced.turn_start(&kit.shape, &day, 0, TurnState::start(&kit.shape));
                    walk(
                        (&kit.shape, &tape, traced),
                        &day,
                        (root, 0, start),
                        &mut HashSet::new(),
                    );
                }
                assert!(!tape.is_empty(), "{build}");
            }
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
    let tape = tape::trace(&kit.with_horizons(horizons.clone()).shape);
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
            let kit = kit.with_horizons(horizons.clone());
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

/// The plain Tape engine, neither canonical nor reduced.
const PLAIN: Engine = Engine::Tape {
    canonical: false,
    reduced: false,
};

/// The canonical Tape engine (ADR-0048), not reduced.
const CANONICAL: Engine = Engine::Tape {
    canonical: true,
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
            let interp = on(Engine::Interp);
            assert_eq!(on(PLAIN), interp, "{build}, {name}");
            assert_eq!(on(CANONICAL), interp, "{build}, {name}, canonical");
        }
    }
}

/// Where the canonical Tape of `kit`'s shape values a root differently from the plain
/// one: the first root and Lane whose E or E² differ in any bit, or None if every root of
/// every horizon the shape supports agrees. Equal E and E² give equal SD.
fn canonical_mismatch(kit: &CombatKit) -> Option<String> {
    let algebra = tape::Moments::new(&kit.params);
    let plain = tape::trace(&kit.shape);
    let canonical = tape::trace_canonical(&kit.shape);
    let plain_values = plain.backward(&algebra);
    let canonical_values = canonical.backward(&algebra);
    for day in kit.shape.horizons.days() {
        let root = |tape: &Tape| tape.root(&day).expect("a root per horizon");
        let plain_root = &plain_values[root(&plain)];
        let canonical_root = &canonical_values[root(&canonical)];
        for ((ac, p), (_, c)) in plain_root.iter().zip(canonical_root.iter()) {
            let bits = |m: &mm_dice::Moments| (m.mean().to_bits(), m.second().to_bits());
            if bits(p) != bits(c) {
                return Some(format!("{day:?}, AC {ac}: plain {p:?}, canonical {c:?}"));
            }
        }
    }
    None
}

#[test]
fn the_canonical_tape_values_every_root_of_every_fixture_bit_for_bit_as_the_plain_one() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = kit.with_horizons(horizons);
            assert_eq!(canonical_mismatch(&kit), None, "{build}");
        }
    }
}

#[test]
fn evaluate_on_the_canonical_tape_gives_the_plain_tapes_nova_and_sustained_e_and_sd() {
    for (build, kit) in fixture_kits() {
        for (name, assumptions) in assumption_sets() {
            let on = |engine| mm_engine::evaluate(&kit, &assumptions, Mode::Both, engine);
            assert_eq!(
                both_rows(&on(CANONICAL)),
                both_rows(&on(PLAIN)),
                "{build}, {name}"
            );
        }
    }
}

proptest! {
    #[test]
    fn the_canonical_tape_values_every_root_of_a_generated_kit_as_the_plain_one(
        kit in strategy::kits(),
        horizons in 0..3_usize,
    ) {
        let kit = kit.with_horizons(horizon_sets()[horizons].clone());
        let mismatch = canonical_mismatch(&kit);
        prop_assert_eq!(mismatch, None, "{:?}", kit.shape);
    }
}

/// A kit of one attack that always hits, with an optional smite costing a slot, once a
/// turn, and one slot each of levels 1 and 2: the smite deals `low + worse_by` with a
/// level-1 slot and `low` with a level-2 one. A higher slot is worse, so declaring the
/// slots `ordered` is wrong.
fn kit_with_a_worse_higher_slot(ordered: bool, low: i32, worse_by: i32) -> CombatKit {
    let smite = |damage| OutcomeDamage {
        miss: Pmf::point(0),
        hit: Pmf::point(damage),
        crit: Pmf::point(2 * damage),
    };
    CombatKit {
        shape: KitShape {
            attacks_per_action: 1,
            rows: vec![RowShape {
                source: AttackSource::AttackAction,
                crit_offers: None,
                riders: vec![0],
                hit_grants_advantage: false,
            }],
            riders: vec![RiderShape {
                on: Stage::AttackHit,
                optional: true,
                limit: Some(Limit::OncePerTurn),
                costs: vec![Cost::SpellSlot],
            }],
            slots: SlotShape {
                per_level: vec![1, 1],
                spend_cap_per_turn: 1,
                ordered,
                refresh: Refresh::LongRest,
            },
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: vec![RowParams {
                to_hit: 100,
                crit_on: 20,
                miss: Pmf::point(0),
                hit: Pmf::point(0),
                crit: Pmf::point(0),
            }],
            riders: vec![RiderParams {
                by_level: vec![smite(low + worse_by), smite(low)],
            }],
            rulings: RulingSet::default(),
        },
        labels: KitLabels::default(),
    }
}

proptest! {
    #[test]
    fn a_wrong_ordered_declaration_fails_the_canonical_differential_and_a_true_one_passes(
        low in 0..=10_i32,
        worse_by in 1..=10_i32,
    ) {
        // In a one-round Nova the canonical Tape keeps only the highest slot, the level-2
        // one, and so loses the level-1 smite the plain Tape spends.
        let wrong = canonical_mismatch(&kit_with_a_worse_higher_slot(true, low, worse_by));
        prop_assert!(wrong.is_some());
        let true_one = canonical_mismatch(&kit_with_a_worse_higher_slot(false, low, worse_by));
        prop_assert_eq!(true_one, None);
    }
}

#[test]
fn the_canonical_tape_matches_the_tape_spikes_smite_model() {
    // Research 13 §6: the spike's smite model is crusader-5-sideblade's, over a Nova of
    // two rounds. At AC 16 the spike and the engine both gave E 48.7642696 and SD
    // 17.4635652627649 of the two-round total, to the digits the note shares.
    let kit = fixtures::kit("crusader-5-sideblade");
    let assumptions = AssumptionSet::against(EncounterProfile {
        target_ac: 16,
        target_hp: n(30),
    });
    let nova = mm_engine::evaluate(&kit, &assumptions, Mode::Nova, CANONICAL)
        .nova
        .expect("Nova mode");
    assert_eq!(nova.rounds, 2);
    let lane = nova
        .lanes
        .iter()
        .find(|lane| lane.ac == 16)
        .expect("an AC 16 lane");
    let rounds = f64::from(nova.rounds);
    // The note gives E to seven places, so it is a rounded figure.
    assert_rounds_to("E", lane.dpr * rounds, 48.764_269_6, 1e-7);
    assert_spike_parity("SD", lane.sd * rounds, 17.463_565_262_764_9);
}

#[test]
fn node_counts_plain_and_canonical_per_fixture_build() {
    let mut report = String::new();
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let day = &horizons.day;
            let named = format!(
                "{build}, Nova to {} rounds, day of {}×{} rounds, short rests after {:?}",
                horizons.nova,
                day.encounters(),
                day.rounds_per_encounter(),
                day.short_rests_after(),
            );
            let shape = kit.with_horizons(horizons).shape;
            let plain = tape::trace(&shape).len();
            let canonical = tape::trace_canonical(&shape).len();
            assert!(canonical <= plain, "{named}");
            writeln!(report, "{named}: plain {plain}, canonical {canonical}")
                .expect("writing to a String");
        }
    }
    insta::assert_snapshot!(report);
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
                    kit.with_horizons(horizons.clone()),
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
