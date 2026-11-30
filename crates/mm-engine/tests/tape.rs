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
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, Mode, OutcomeDamage,
    RiderParams, RiderShape, RowParams, RowShape, SlotShape, TapeCache,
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
/// node offers exactly what `legal_steps` and `apply` allow there, that a leaf is the
/// day's last turn, and that a boundary node is an ended turn crossing its round's
/// boundary. `seen` holds what has been walked already, so each node is walked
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
    let steps: Vec<Option<Step>> = tape.edges(node).iter().map(tape::Edge::step).collect();
    let taken = |steps: Vec<Step>| steps.into_iter().map(Some).collect::<Vec<_>>();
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
        NodeKind::Boundary(boundary) => {
            assert!(state.ended(), "a boundary node is an ended turn");
            assert_eq!(
                boundary,
                Boundary::after(day, round),
                "the round's own boundary"
            );
            assert_ne!(boundary, Boundary::End);
            assert_eq!(steps, [None], "one edge, which takes no step");
            let edge = &tape.edges(node)[0];
            assert_eq!(tape.terms(edge), [], "crossing deals no damage");
            let crossed = boundary.cross(shape, state).expect("not the day's end");
            let next = traced.turn_start(shape, day, round + 1, crossed);
            walk(
                (shape, tape, traced),
                day,
                (edge.to(), round + 1, next),
                seen,
            );
            return;
        }
        NodeKind::Chance { row, advantage } => {
            assert_eq!(state.pending_roll(), Some(row));
            assert_eq!(state.has_advantage(), advantage);
            assert_eq!(steps, taken(Outcome::ALL.map(Step::Roll).to_vec()));
        }
        NodeKind::Decide => {
            assert_eq!(state.pending_roll(), None);
            assert!(!state.ended());
            assert_eq!(steps, taken(turn::legal_steps(shape, state)));
        }
    }
    for edge in tape.edges(node) {
        let step = edge.step().expect("only a boundary's edge takes no step");
        let next = turn::apply(shape, state, step).expect("the Tape records legal steps");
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
            let values = tape.backward(&mut tape::Moments::new(&kit.params));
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

/// The Tape engines, plain and canonical, reduced.
const REDUCED: [(Engine, Engine); 2] = [
    (
        PLAIN,
        Engine::Tape {
            canonical: false,
            reduced: true,
        },
    ),
    (
        CANONICAL,
        Engine::Tape {
            canonical: true,
            reduced: true,
        },
    ),
];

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

/// Every Tape engine: plain and canonical, reduced and not.
const TAPES: [Engine; 4] = [PLAIN, CANONICAL, REDUCED[0].1, REDUCED[1].1];

#[test]
fn evaluate_on_every_tape_gives_the_interpreters_whole_evaluation_bit_for_bit() {
    // E and SD come from the Tape the engine names; the Reliability Band, Time-to-kill,
    // Kill probability and the Turn Plan from the plain Tape's Policy and Pmf passes.
    for (build, kit) in fixture_kits() {
        for (name, assumptions) in assumption_sets() {
            let on = |engine| mm_engine::evaluate(&kit, &assumptions, Mode::Both, engine);
            let interp = on(Engine::Interp);
            for engine in TAPES {
                assert_eq!(on(engine), interp, "{build}, {name}, {engine:?}");
            }
        }
    }
}

#[test]
fn the_default_engine_is_the_canonical_reduced_tape() {
    assert_eq!(Engine::default(), REDUCED[1].1);
}

/// Where Tape `b` of `kit`'s shape values a root differently from Tape `a`: the first root
/// and Lane whose E or E² differ in any bit, or None if every root of every horizon the
/// shape supports agrees. Equal E and E² give equal SD.
fn mismatch(kit: &CombatKit, a: &Tape, b: &Tape) -> Option<String> {
    let mut algebra = tape::Moments::new(&kit.params);
    let a_values = a.backward(&mut algebra);
    let b_values = b.backward(&mut algebra);
    for day in kit.shape.horizons.days() {
        let root = |tape: &Tape| tape.root(&day).expect("a root per horizon");
        let a_root = &a_values[root(a)];
        let b_root = &b_values[root(b)];
        for ((ac, x), (_, y)) in a_root.iter().zip(b_root.iter()) {
            let bits = |m: &mm_dice::Moments| (m.mean().to_bits(), m.second().to_bits());
            if bits(x) != bits(y) {
                return Some(format!("{day:?}, AC {ac}: {x:?}, then {y:?}"));
            }
        }
    }
    None
}

/// Where the canonical Tape of `kit`'s shape values a root differently from the plain
/// one, as [`mismatch`] finds it.
fn canonical_mismatch(kit: &CombatKit) -> Option<String> {
    mismatch(
        kit,
        &tape::trace(&kit.shape),
        &tape::trace_canonical(&kit.shape),
    )
}

/// Where the reduced Tape of `kit`'s shape values a root differently from the unreduced
/// one, plain or canonical as `traced` says, as [`mismatch`] finds it.
fn reduced_mismatch(kit: &CombatKit, traced: Traced) -> Option<String> {
    let unreduced = traced.trace(&kit.shape);
    let reduced = tape::reduce(&unreduced);
    mismatch(kit, &unreduced, &reduced).map(|found| format!("{traced:?}: {found}"))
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

#[test]
fn the_reduced_tape_values_every_root_of_every_fixture_bit_for_bit_as_the_unreduced_one() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = kit.with_horizons(horizons);
            for traced in Traced::BOTH {
                assert_eq!(reduced_mismatch(&kit, traced), None, "{build}");
            }
        }
    }
}

proptest! {
    #[test]
    fn the_reduced_tape_values_every_root_of_a_generated_kit_as_the_unreduced_one(
        kit in strategy::kits(),
        horizons in 0..3_usize,
    ) {
        let kit = kit.with_horizons(horizon_sets()[horizons].clone());
        for traced in Traced::BOTH {
            let mismatch = reduced_mismatch(&kit, traced);
            prop_assert_eq!(mismatch, None, "{:?}", kit.shape);
        }
    }
}

/// The nodes of `tape` reachable from its root for each of `days`, in post-order.
fn nodes(tape: &Tape, days: &[AdventuringDayModel]) -> Vec<NodeIx> {
    fn visit(tape: &Tape, node: NodeIx, seen: &mut HashSet<NodeIx>, order: &mut Vec<NodeIx>) {
        if seen.insert(node) {
            for edge in tape.edges(node) {
                visit(tape, edge.to(), seen, order);
            }
            order.push(node);
        }
    }
    let mut seen = HashSet::new();
    let mut order = Vec::new();
    for day in days {
        let root = tape.root(day).expect("a root per horizon");
        visit(tape, root, &mut seen, &mut order);
    }
    order
}

#[test]
fn a_reduced_tape_has_no_pass_through_decide_and_no_two_nodes_alike() {
    for (build, kit) in fixture_kits() {
        for traced in Traced::BOTH {
            let reduced = tape::reduce(&traced.trace(&kit.shape));
            let mut alike = HashSet::new();
            for node in nodes(&reduced, &kit.shape.horizons.days()) {
                let edges: Vec<(NodeIx, Vec<tape::Term>)> = reduced
                    .edges(node)
                    .iter()
                    .map(|edge| (edge.to(), reduced.terms(edge).to_vec()))
                    .collect();
                let kind = reduced.kind(node);
                let pass_through = kind == NodeKind::Decide
                    && matches!(edges.as_slice(), [(_, terms)] if terms.is_empty());
                assert!(
                    !pass_through,
                    "{build}, {traced:?}: {node:?} passes through"
                );
                assert!(
                    alike.insert((kind, edges)),
                    "{build}, {traced:?}: {node:?} is alike an earlier node"
                );
            }
        }
    }
}

#[test]
fn reduction_merges_nodes_of_the_crusader_on_both_tapes() {
    // crusader-5's turns reach many states with the same rest of the turn to come: two
    // slot counts after the smite of the last turn, say.
    let kit = fixtures::kit("crusader-5");
    for traced in Traced::BOTH {
        let unreduced = traced.trace(&kit.shape);
        let reduced = tape::reduce(&unreduced);
        assert!(reduced.len() < unreduced.len(), "{traced:?}");
    }
}

#[test]
fn a_tape_holds_values_for_fewer_nodes_than_it_has_and_for_every_root_to_the_end() {
    for (build, kit) in fixture_kits() {
        for traced in Traced::BOTH {
            let unreduced = traced.trace(&kit.shape);
            for tape in [tape::reduce(&unreduced), unreduced] {
                let roots: HashSet<NodeIx> = kit
                    .shape
                    .horizons
                    .days()
                    .iter()
                    .map(|day| tape.root(day).expect("a root per horizon"))
                    .collect();
                let peak = tape.peak_live_slots();
                // Every root is held to the end, and the node valued last needs a slot of
                // its own while its children are read.
                assert!(peak > roots.len(), "{build}, {traced:?}");
                assert!(peak < tape.len(), "{build}, {traced:?}");
            }
        }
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

/// The size of a Tape: its nodes, and the value slots a backward pass over it needs.
fn size(tape: &Tape) -> (usize, usize) {
    (tape.len(), tape.peak_live_slots())
}

#[test]
fn node_counts_and_peak_live_slots_per_fixture_build() {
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
            let [plain, canonical] = [tape::trace(&shape), tape::trace_canonical(&shape)];
            let [(plain, plain_live), (plain_reduced, plain_reduced_live)] =
                [size(&plain), size(&tape::reduce(&plain))];
            let [
                (canonical, canonical_live),
                (canonical_reduced, canonical_reduced_live),
            ] = [size(&canonical), size(&tape::reduce(&canonical))];
            assert!(canonical <= plain, "{named}");
            assert!(
                plain_reduced <= plain && canonical_reduced <= canonical,
                "{named}"
            );
            writeln!(
                report,
                "{named}: nodes plain {plain} → reduced {plain_reduced}, canonical {canonical} \
                 → reduced {canonical_reduced}; peak live slots plain {plain_live} → \
                 {plain_reduced_live}, canonical {canonical_live} → {canonical_reduced_live}"
            )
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

/// Each Lane's E and E² at every root of `tape`, as bits, under `algebra`.
fn root_bits<A>(tape: &Tape, days: &[AdventuringDayModel], algebra: &mut A) -> Vec<Vec<(u64, u64)>>
where
    A: tape::Algebra<Value = mm_dice::AcLanes<mm_dice::Moments>>,
{
    let values = tape.backward(algebra);
    days.iter()
        .map(|day| {
            let root = &values[tape.root(day).expect("a root per horizon")];
            root.iter()
                .map(|(_, m)| (m.mean().to_bits(), m.second().to_bits()))
                .collect()
        })
        .collect()
}

/// Every Tape of `shape`: plain and canonical, unreduced and reduced.
fn every_tape(shape: &KitShape) -> Vec<(&'static str, Tape)> {
    let [plain, canonical] = [tape::trace(shape), tape::trace_canonical(shape)];
    vec![
        ("plain reduced", tape::reduce(&plain)),
        ("canonical reduced", tape::reduce(&canonical)),
        ("plain", plain),
        ("canonical", canonical),
    ]
}

#[test]
fn the_policy_record_algebra_values_every_root_as_the_moments_algebra_does() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let days = horizons.days();
            let kit = kit.with_horizons(horizons);
            for (traced, tape) in every_tape(&kit.shape) {
                let mut record = tape::PolicyRecord::new(&kit.params, &tape);
                assert_eq!(
                    root_bits(&tape, &days, &mut record),
                    root_bits(&tape, &days, &mut tape::Moments::new(&kit.params)),
                    "{build}, {traced}"
                );
            }
        }
    }
}

/// Every node of the plain `tape` reachable from `day`'s root, with its round (from 0) and
/// the turn state it records, each once.
fn plain_states(
    shape: &KitShape,
    tape: &Tape,
    day: &AdventuringDayModel,
) -> Vec<(NodeIx, u32, TurnState)> {
    let root = tape.root(day).expect("a root per horizon");
    let mut seen = HashSet::new();
    let mut todo = vec![(root, 0, TurnState::start(shape))];
    let mut found = Vec::new();
    while let Some((node, round, state)) = todo.pop() {
        if !seen.insert(node) {
            continue;
        }
        found.push((node, round, state));
        for edge in tape.edges(node) {
            todo.push(match (tape.kind(node), edge.step()) {
                (NodeKind::Boundary(boundary), None) => {
                    let next = boundary.cross(shape, state).expect("not the day's end");
                    (edge.to(), round + 1, next)
                }
                (_, Some(step)) => {
                    let next = turn::apply(shape, state, step).expect("legal");
                    (edge.to(), round, next)
                }
                (kind, None) => panic!("a {kind:?} edge takes a step"),
            });
        }
    }
    found
}

#[test]
fn on_the_plain_tape_the_recorded_policy_is_the_interpreters_at_every_decision() {
    for (build, kit) in fixture_kits() {
        for horizons in horizon_sets() {
            let kit = kit.with_horizons(horizons.clone());
            let tape = tape::trace(&kit.shape);
            let mut record = tape::PolicyRecord::new(&kit.params, &tape);
            tape.backward(&mut record);
            let policy = record.into_policy();
            for day in horizons.days() {
                let exploration = mm_engine::explore(&kit, &day);
                for (node, round, state) in plain_states(&kit.shape, &tape, &day) {
                    for ac in mm_dice::LANE_ACS {
                        let chosen = policy
                            .choice(node, ac)
                            .map(|i| tape.edges(node)[i].step().expect("a decision's step"));
                        assert_eq!(
                            chosen,
                            exploration.policy(round, state, ac),
                            "{build}, {day:?}, round {round}, {state:?}, AC {ac}"
                        );
                        assert_eq!(
                            chosen.is_some(),
                            tape.kind(node) == NodeKind::Decide,
                            "a choice at each Decide node and nowhere else"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn read_on_the_canonical_tape_unreduced_the_round_1_turn_plan_is_the_interpreters() {
    // Criterion 3 of #95 allows a slot level to differ where two levels tie in E; on these
    // fixtures none does.
    for build in ["warrior-5", "crusader-5"] {
        let kit = fixtures::kit(build);
        for (name, assumptions) in assumption_sets() {
            let kit = kit.with_horizons(kit.shape.horizons.covering(&assumptions));
            let tape = tape::trace_canonical(&kit.shape);
            let mut record = tape::PolicyRecord::new(&kit.params, &tape);
            tape.backward(&mut record);
            let policy = record.into_policy();
            let interp = mm_engine::evaluate(&kit, &assumptions, Mode::Both, Engine::Interp);
            let ac = assumptions.encounter_profile.target_ac;
            let nova_day = AdventuringDayModel::nova(assumptions.nova_rounds);
            for (day, mode) in [
                (&nova_day, &interp.nova),
                (&assumptions.adventuring_day, &interp.sustained),
            ] {
                let root = tape.root(day).expect("a root per horizon");
                let expected = mode.as_ref().expect("both modes").turn_plan.as_ref();
                assert_eq!(
                    Some(&policy.turn_plan(&tape, root, ac)),
                    expected,
                    "{build}, {name}, {day:?}"
                );
            }
        }
    }
}

#[test]
fn a_tape_cache_traces_each_shape_once_however_many_kits_of_it_it_evaluates() {
    let assumptions = AssumptionSet::against(EncounterProfile {
        target_ac: 16,
        target_hp: n(30),
    });
    let mut cache = TapeCache::default();
    let mut shapes = HashSet::new();
    let kits = fixture_kits();
    for (build, kit) in &kits {
        let evaluation = cache.evaluate(kit, &assumptions, Mode::Both, Engine::default());
        assert_eq!(
            evaluation,
            mm_engine::evaluate(kit, &assumptions, Mode::Both, Engine::default()),
            "{build}: a cached Tape gives what a fresh one does"
        );
        shapes.insert(evaluation.shape_key);
    }
    assert!(
        shapes.len() < kits.len(),
        "some fixture Builds share a shape"
    );
    // Two Tapes per shape: the canonical one E and SD come from, and the plain one.
    assert_eq!(cache.traced(), 2 * shapes.len());
}
