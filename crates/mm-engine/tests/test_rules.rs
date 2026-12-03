//! The engine under a second Ruleset, `TestRules` (spec #12, seam 2: the `mm-engine`
//! facade). Its economy differs from 2024's only in the spend cap: two slots a turn
//! instead of one. The fixtures are mirrored under its prefix, so a hidden 2024
//! assumption in the engine shows up as a difference here (ADR-0008).
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use mm_core::{AssumptionSet, Build, BuildError, ContentId, EncounterProfile, RulingSet};
use mm_engine::turn::{Outcome, Step};
use mm_engine::{CombatKit, CompileError, Engine, Evaluation, KitParams, KitShape, Mode, TurnPlan};
use mm_testkit::evaluation::{lane, on_each_engine};
use mm_testkit::fixtures;
use mm_testkit::keys::Keys;
use mm_testkit::test_rules::TestRules;
use mm_testkit::tolerance::assert_close;

/// The default assumptions against a target of AC `ac`.
fn against(ac: i32) -> AssumptionSet {
    AssumptionSet::against(EncounterProfile {
        target_ac: ac,
        target_hp: NonZeroU32::MIN,
    })
}

fn evaluate(engine: Engine, kit: &CombatKit) -> Evaluation {
    mm_engine::evaluate(kit, &against(16), Mode::Both, engine)
}

/// Every lane's DPR, Nova then Sustained.
fn dprs(evaluation: &Evaluation) -> Vec<f64> {
    [&evaluation.nova, &evaluation.sustained]
        .into_iter()
        .flat_map(|mode| &mode.as_ref().expect("both modes").lanes)
        .map(|lane| lane.dpr)
        .collect()
}

#[test]
fn every_mirrored_fixture_build_evaluates_under_test_rules_with_the_dpr_it_has_under_2024() {
    on_each_engine(|engine| {
        // No fixture Build can spend a second slot in a turn: only the crusader has slots,
        // and its smite costs the Bonus Action and is once per turn. So the cap of 2 has
        // nothing to bind, and every lane matches 2024's bit for bit.
        for build in fixtures::builds() {
            let under_2024 = fixtures::kit(&build);
            let under_test = fixtures::kit_under::<TestRules>(&build);
            assert_eq!(
                dprs(&evaluate(engine, &under_test)),
                dprs(&evaluate(engine, &under_2024)),
                "{build}"
            );
        }
    });
}

#[test]
fn the_mirrored_crusader_takes_its_spend_cap_from_test_rules() {
    let under_2024 = fixtures::kit("crusader-5");
    let under_test = fixtures::kit_under::<TestRules>("crusader-5");
    assert_eq!(under_2024.shape.slots.spend_cap_per_turn, 1);
    assert_eq!(under_test.shape.slots.spend_cap_per_turn, 2);
}

#[test]
fn a_2024_content_id_in_a_test_rules_pack_is_a_load_error() {
    // The shared pack as written, not mirrored: every Content ID has the 2024 prefix.
    let sources = fixtures::pack_sources(&fixtures::dir().join("pack"));
    let error = mm_load::load::<TestRules>(&sources).expect_err("2024 IDs do not load");
    let wrong = "2024:class/test-crusader|tst belongs to Ruleset `2024`, but this pack is `test`";
    assert!(
        error.diagnostics.iter().any(|d| d.message.contains(wrong)),
        "{:?}",
        error
            .diagnostics
            .iter()
            .map(|d| &d.message)
            .collect::<Vec<_>>()
    );
}

/// The striker under `TestRules`, and the same kit under 2024's cap of one slot a turn
/// (the mirrored crusader's under 2024).
fn striker_under_both_caps() -> (CombatKit, CombatKit) {
    let under_test = fixtures::kit_under::<TestRules>("striker-1");
    let mut one_slot = under_test.clone();
    one_slot.shape.slots.spend_cap_per_turn =
        fixtures::kit("crusader-1").shape.slots.spend_cap_per_turn;
    (under_test, one_slot)
}

/// Nova over one round at AC 10 on `engine`: the DPR, and the most slots any path of its
/// Round 1 Turn Plan spends.
fn round_1_at_ac_10(engine: Engine, kit: &CombatKit) -> (f64, usize) {
    let assumptions = AssumptionSet {
        nova_rounds: NonZeroU32::MIN,
        ..against(10)
    };
    let nova = mm_engine::evaluate(kit, &assumptions, Mode::Nova, engine)
        .nova
        .expect("Nova mode");
    (
        lane(&nova.lanes, 10).dpr,
        most_slots(&nova.turn_plan.expect("AC 10 is a lane")),
    )
}

fn most_slots(plan: &TurnPlan) -> usize {
    let here = plan
        .steps
        .iter()
        .filter(|step| matches!(step, Step::Rider { slot: Some(_), .. }))
        .count();
    here + plan
        .then
        .iter()
        .map(|branch| most_slots(&branch.plan))
        .max()
        .unwrap_or(0)
}

#[test]
fn a_slot_only_rider_spends_two_slots_in_one_turn_under_test_rules_and_one_under_2024() {
    on_each_engine(|engine| {
        // The striker (test-only content): two attacks at +2 with a weapon that deals 0, two
        // slots, and a rider costing only a slot that deals 10 on a hit and 20 on a crit. At
        // AC 10 an attack misses 7/20 (1–7), hits 12/20 (8–19) and crits 1/20, so a slot
        // spent on one attack is worth 12/20 · 10 + 1/20 · 20 = 7.
        // Cap 2: both attacks strike whatever connects: 2 · 7 = 14.
        // Cap 1: a first hit strikes (10 beats holding for 7), a crit strikes (20), a miss
        // holds for the second attack: 12/20 · 10 + 1/20 · 20 + 7/20 · 7 = 9.45.
        // mm-engine's tests/smite.rs works a like case on a raw kit, where every attack hits
        // on 2–20 and crits on 19–20, so a held slot is worth 10.5: 21 and 11.45.
        let (under_test, one_slot) = striker_under_both_caps();
        let (dpr, slots) = round_1_at_ac_10(engine, &under_test);
        assert_close(dpr, 14.0);
        assert_eq!(slots, 2, "two slots in one turn");
        let (dpr, slots) = round_1_at_ac_10(engine, &one_slot);
        assert_close(dpr, 9.45);
        assert_eq!(slots, 1, "one slot a turn");
    });
}

#[test]
fn a_plan_spending_two_slots_in_a_turn_is_legal_only_under_test_rules() {
    let (under_test, one_slot) = striker_under_both_caps();
    let strike = Step::Rider {
        rider: 0,
        slot: Some(1),
    };
    let mut plan = TurnPlan {
        steps: Vec::new(),
        then: Vec::new(),
    };
    for step in [Step::Attack { row: 0 }, Step::Roll(Outcome::Hit), strike]
        .into_iter()
        .cycle()
        .take(6)
    {
        plan.steps.push(step);
    }
    assert_eq!(mm_engine::validate(&under_test, &plan), Ok(()));
    assert_eq!(
        mm_engine::validate(&one_slot, &plan),
        Err(mm_engine::turn::Illegal::SpendCapReached)
    );
}

/// `build` compiled on the fixture pack under `TestRules` with `rulings`.
fn compile(build: &Build, rulings: &RulingSet) -> Result<CombatKit, CompileError> {
    mm_engine::compile(&fixtures::pack::<TestRules>(), build, rulings)
}

#[test]
fn equal_inputs_give_equal_fingerprints_and_new_numbers_change_only_the_params() {
    let build = fixtures::build::<TestRules>("warrior-1");
    let first = Keys::of(&compile(&build, &RulingSet::default()).expect("compiles"));
    let again = Keys::of(&compile(&build, &RulingSet::default()).expect("compiles"));
    assert_eq!(first, again);

    // Str 18 changes the to-hit and damage, not the structure of the turn.
    let mut stronger = build;
    stronger.abilities.str = 18;
    let stronger = Keys::of(&compile(&stronger, &RulingSet::default()).expect("compiles"));
    assert_eq!(stronger.shape_key, first.shape_key, "same ShapeKey");
    assert_ne!(stronger.params_fp, first.params_fp, "different ParamsFp");
}

/// The Rulings `kit` read, as `id → option`.
fn read(kit: &CombatKit) -> Vec<(String, String)> {
    kit.rulings_read()
        .chosen
        .iter()
        .map(|(id, option)| (id.as_str().to_owned(), option.as_str().to_owned()))
        .collect()
}

/// Whether `kit` read Ruling `id`, and with which option.
fn read_of(kit: &CombatKit, id: &str) -> Vec<(String, String)> {
    read(kit)
        .into_iter()
        .filter(|(read, _)| read == id)
        .collect()
}

#[test]
fn flipping_a_ruling_changes_the_fingerprints_and_the_rulings_read_of_only_the_kits_that_read_it() {
    // The heavy-weapon feat's crit-gated attack reads R-TST-HEW-BONUS when the weapon is
    // Heavy; the Ruling decides a number, so only the ParamsFp records it (ADR-0052
    // amendment).
    let flip = fixtures::ruling_set("hew-with-pb");
    let readers = [
        "crusader-5",
        "warrior-5",
        "warrior-5-no-graze",
        "warrior-5-no-style",
    ];
    let hew = |option: &str| vec![("R-TST-HEW-BONUS".to_owned(), option.to_owned())];
    for name in fixtures::builds() {
        let build = fixtures::build::<TestRules>(&name);
        let unflipped_kit = compile(&build, &RulingSet::default()).expect("compiles");
        let flipped_kit = compile(&build, &flip).expect("compiles");
        let [unflipped_read, flipped_read] =
            [&unflipped_kit, &flipped_kit].map(|kit| read_of(kit, "R-TST-HEW-BONUS"));
        if readers.contains(&name.as_str()) {
            assert_eq!(unflipped_read, hew("attack-action-only"), "{name}");
            assert_eq!(flipped_read, hew("bonus-action-too"), "{name}");
        } else {
            assert_eq!(unflipped_read, [], "{name}: does not read it");
            assert_eq!(flipped_read, [], "{name}: does not read it");
        }
        let unflipped = Keys::of(&unflipped_kit);
        let flipped = Keys::of(&flipped_kit);
        assert_eq!(
            unflipped.shape_key, flipped.shape_key,
            "{name}: same ShapeKey"
        );
        if readers.contains(&name.as_str()) {
            assert_ne!(
                unflipped.params_fp, flipped.params_fp,
                "{name}: new ParamsFp"
            );
        } else {
            assert_eq!(
                unflipped.params_fp, flipped.params_fp,
                "{name}: same ParamsFp"
            );
        }
    }
}

#[test]
fn flipping_the_smite_crit_ruling_changes_the_shape_of_only_the_crusader_kits() {
    // Every crusader has the smite, a stepped rider written once per option of
    // R-TST-SMITE-CRIT, so the Ruling decides which steps exist: the ShapeKey records it.
    let flip = fixtures::ruling_set("smite-crit-undoubled");
    let smite = |option: &str| vec![("R-TST-SMITE-CRIT".to_owned(), option.to_owned())];
    for name in fixtures::builds() {
        let build = fixtures::build::<TestRules>(&name);
        let unflipped_kit = compile(&build, &RulingSet::default()).expect("compiles");
        let flipped_kit = compile(&build, &flip).expect("compiles");
        let [unflipped_read, flipped_read] =
            [&unflipped_kit, &flipped_kit].map(|kit| read_of(kit, "R-TST-SMITE-CRIT"));
        let [unflipped, flipped] = [&unflipped_kit, &flipped_kit].map(Keys::of);
        if name.starts_with("crusader") {
            assert_eq!(unflipped_read, smite("doubled"), "{name}");
            assert_eq!(flipped_read, smite("undoubled"), "{name}");
            assert_ne!(
                unflipped.shape_key, flipped.shape_key,
                "{name}: new ShapeKey"
            );
        } else {
            assert_eq!((unflipped_read, flipped_read), (vec![], vec![]), "{name}");
            assert_eq!(unflipped, flipped, "{name}: same keys");
        }
    }
}

#[test]
fn each_fingerprint_covers_the_rulings_its_half_read_even_where_the_numbers_are_equal() {
    // warrior-5's params read R-TST-HEW-BONUS. Its shape and numbers are kept, and only
    // the Rulings recorded beside them change, so only the Rulings can tell the keys apart.
    let build = fixtures::build::<TestRules>("warrior-5");
    let kit = compile(&build, &RulingSet::default()).expect("compiles");
    let read = kit.params.rulings.clone();
    assert!(!read.chosen.is_empty(), "the params read a Ruling");
    let keys = Keys::of(&kit);

    let mut unread = kit.clone();
    unread.params.rulings = RulingSet::default();
    assert_ne!(Keys::of(&unread).params_fp, keys.params_fp, "ParamsFp");
    assert_eq!(Keys::of(&unread).shape_key, keys.shape_key, "same ShapeKey");

    let mut shape_reads = kit;
    shape_reads.shape.rulings = read;
    assert_ne!(Keys::of(&shape_reads).shape_key, keys.shape_key, "ShapeKey");
    assert_eq!(
        Keys::of(&shape_reads).params_fp,
        keys.params_fp,
        "same ParamsFp"
    );
}

/// A change made to one part of a kit, to see that its fingerprint covers that part.
type Edit<T> = fn(&mut T);

#[test]
fn the_params_fp_covers_each_damage_term_of_each_row_and_rider() {
    // The crusader's kit has a row and a stepped rider (the smite). Each damage term,
    // changed alone, changes the ParamsFp; the to-hit and the crit range stay.
    let kit = fixtures::kit_under::<TestRules>("crusader-1");
    let fp = kit.params.fp();
    let edits: [(&str, Edit<KitParams>); 6] = [
        ("row miss", |p| p.rows[0].miss = p.rows[0].miss.shift(1)),
        ("row hit", |p| p.rows[0].hit = p.rows[0].hit.shift(1)),
        ("row crit", |p| p.rows[0].crit = p.rows[0].crit.shift(1)),
        ("rider miss", |p| {
            p.riders[0].by_level[0].miss = p.riders[0].by_level[0].miss.shift(1);
        }),
        ("rider hit", |p| {
            p.riders[0].by_level[0].hit = p.riders[0].by_level[0].hit.shift(1);
        }),
        ("rider crit", |p| {
            p.riders[0].by_level[0].crit = p.riders[0].by_level[0].crit.shift(1);
        }),
    ];
    for (term, edit) in edits {
        let mut params = kit.params.clone();
        edit(&mut params);
        assert_ne!(params.fp(), fp, "{term}");
    }
}

#[test]
fn the_shape_key_covers_each_part_of_the_shape() {
    // warrior-5's row 0 offers the Bonus Action row on a crit. Each variant changes one
    // part of the shape, and no two of them share a ShapeKey.
    let kit = fixtures::kit_under::<TestRules>("warrior-5");
    let edits: [(&str, Edit<KitShape>); 3] = [
        ("as compiled", |_| {}),
        ("no crit offer", |s| s.rows[0].crit_offers = None),
        ("a crit offer of row 0", |s| s.rows[0].crit_offers = Some(0)),
    ];
    let mut seen = std::collections::HashMap::new();
    for (variant, edit) in edits {
        let mut shape = kit.shape.clone();
        edit(&mut shape);
        if let Some(other) = seen.insert(shape.key(), variant) {
            panic!("{variant} has the ShapeKey of {other}");
        }
    }
}

#[test]
fn a_build_mixing_rulesets_does_not_compile() {
    let mut build = fixtures::build::<TestRules>("warrior-1");
    build.loadout.main_hand = ContentId::parse("2024:item/test-plainblade|tst").expect("an ID");
    assert_eq!(
        compile(&build, &RulingSet::default()).map(|_| ()),
        Err(CompileError::Build(BuildError::MixedRulesets(vec![
            "2024".to_owned(),
            "test".to_owned()
        ])))
    );
}
