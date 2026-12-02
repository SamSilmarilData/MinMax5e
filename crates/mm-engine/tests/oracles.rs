//! The engines against the independent oracles (ADR-0056; spec #12, seam 3: only they use
//! `mm_engine::turn`; spec #89, seam 3: `mm_engine::tape`). Every path the interpreter
//! explores replays through `turn::apply` and reaches exactly the states it explored; a
//! seeded Monte Carlo walk of the turn state machine under its Policy agrees with the
//! moments `evaluate` gives on each engine; and the Tape's Moments and Pmf passes agree
//! with exact arithmetic (`mm_testkit::exact_tape`). The replay of every Tape path is in
//! `tape.rs`.

use std::num::NonZeroU32;

use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile, Refresh};
use mm_dice::Pmf;
use mm_engine::tape::{self, PolicyRecord, Tape};
use mm_engine::{CombatKit, Horizons, KitShape, Mode};
use mm_testkit::evaluation::{ENGINES, lane};
use mm_testkit::exact_tape::{self, Rational};
use mm_testkit::monte_carlo::{self, Summary};
use mm_testkit::rational::{ExactPmf, Ratio, within_relative};
use mm_testkit::{fixtures, replay, tolerance};

/// The ACs the Monte Carlo oracle checks at (spec #12, seam 3).
const ACS: [i32; 3] = [13, 17, 21];

/// Days sampled per Build, mode and AC: enough that the SD's 1% bound sits several of its
/// own standard errors out.
const SAMPLES: u32 = 200_000;

const SEED: u64 = 0x5EED_2025;

/// The default assumptions against a target of `ac`.
fn against(ac: i32) -> AssumptionSet {
    AssumptionSet::against(EncounterProfile {
        target_ac: ac,
        target_hp: NonZeroU32::MIN,
    })
}

/// Every fixture Build's kit, by name, and one more: `crusader-5-sideblade` with slots that
/// a short rest restores, since every fixture's wait for a long rest, and the default day
/// has a short rest.
fn kits() -> Vec<(String, CombatKit)> {
    let mut kits: Vec<(String, CombatKit)> = fixtures::builds()
        .into_iter()
        .map(|build| {
            let kit = fixtures::kit(&build);
            (build, kit)
        })
        .collect();
    let mut short_rest = fixtures::kit("crusader-5-sideblade");
    short_rest.shape.slots.refresh = Refresh::ShortRest;
    kits.push((
        "crusader-5-sideblade, slots back on a short rest".to_owned(),
        short_rest,
    ));
    kits
}

/// The days each mode solves under the default assumptions: Nova's one encounter, and the
/// default Adventuring Day Model. Neither depends on the target.
fn days() -> [(&'static str, AdventuringDayModel); 2] {
    let defaults = against(ACS[0]);
    [
        (
            "Nova",
            AdventuringDayModel::new(NonZeroU32::MIN, defaults.nova_rounds, Vec::new())
                .expect("one encounter is a day"),
        ),
        ("Sustained", defaults.adventuring_day),
    ]
}

#[test]
fn every_path_the_interpreter_explores_replays_through_apply_to_exactly_its_states() {
    for (build, kit) in kits() {
        for (mode, day) in days() {
            let exploration = mm_engine::explore(&kit, &day);
            if let Err(error) = replay::replay(&kit, &day, &exploration) {
                panic!("{build}, {mode}: {error}");
            }
        }
    }
}

#[test]
fn the_monte_carlo_mean_and_sd_agree_with_evaluate_on_each_engine() {
    for (build, kit) in kits() {
        let days = days();
        let explorations = days.clone().map(|(_, day)| mm_engine::explore(&kit, &day));
        for ac in ACS {
            // Sampled once under the interpreter's Policy, and compared with each engine.
            let sampled: Vec<Summary> = days
                .iter()
                .zip(&explorations)
                .map(|((_, day), exploration)| {
                    monte_carlo::sample(&kit, day, exploration, ac, SAMPLES, SEED)
                })
                .collect();
            for engine in ENGINES {
                let evaluation = mm_engine::evaluate(&kit, &against(ac), Mode::Both, engine);
                let results = [evaluation.nova, evaluation.sustained];
                for (((mode, _), sampled), result) in days.iter().zip(&sampled).zip(results) {
                    let result = result.expect("Both modes are evaluated");
                    let lane = lane(&result.lanes, ac);
                    // `evaluate` reports per round; the oracle samples the day's total.
                    let rounds = f64::from(result.rounds);
                    tolerance::assert_agrees_with_monte_carlo(
                        &format!("{build}, {mode}, AC {ac}, on {engine:?}"),
                        lane.dpr * rounds,
                        lane.sd * rounds,
                        sampled,
                    );
                }
            }
        }
    }
}

#[test]
fn a_seed_fixes_the_monte_carlo_result() {
    let kit = fixtures::kit("crusader-5-sideblade");
    let [_, (_, day)] = days();
    let exploration = mm_engine::explore(&kit, &day);
    let run = |seed| monte_carlo::sample(&kit, &day, &exploration, 17, 1_000, seed);
    let first: Summary = run(SEED);
    assert_eq!(first, run(SEED), "the same seed gives the same result");
    assert_ne!(first, run(SEED + 1), "another seed samples other days");
}

/// Every Tape of `shape`: plain and canonical, unreduced and reduced.
fn every_tape(shape: &KitShape) -> Vec<(&'static str, Tape)> {
    let [plain, canonical] = [tape::trace(shape), tape::trace_canonical(shape)];
    vec![
        ("plain, reduced", tape::reduce(&plain)),
        ("canonical, reduced", tape::reduce(&canonical)),
        ("plain", plain),
        ("canonical", canonical),
    ]
}

/// Asserts `got` is within `tolerance::RELATIVE` of `exact`. This and [`assert_exact_pmf`]
/// stay here until a second test file needs them (#143).
#[track_caller]
fn assert_exact(what: &str, got: f64, exact: &Ratio) {
    assert!(
        within_relative(got, exact, tolerance::RELATIVE),
        "{what}: got {got}, exact {exact}"
    );
}

#[test]
fn tape_moments_at_every_root_is_exact_arithmetic_within_the_bound() {
    // E against the exact optimum; E and E² against exact arithmetic under the Policy the
    // float pass chose (why: `exact_tape::Rational`).
    for build in fixtures::builds() {
        let kit = fixtures::kit(&build);
        for (name, tape) in every_tape(&kit.shape) {
            let float = tape.backward(&mut tape::Moments::new(&kit.params));
            let mut record = PolicyRecord::new(&kit.params, &tape);
            tape.backward(&mut record);
            let optimal = tape.backward(&mut Rational::new(&kit.params));
            let played = tape.backward(&mut Rational::following(&kit.params, record.into_policy()));
            for day in kit.shape.horizons.days() {
                let root = tape.root(&day).expect("a root per horizon");
                for (ac, moments) in float[root].iter() {
                    let what = format!("{build}, {name}, {day:?}, AC {ac}");
                    assert_exact(
                        &format!("{what}: E"),
                        moments.mean(),
                        &optimal[root][ac].mean,
                    );
                    let played = &played[root][ac];
                    assert_exact(&format!("{what}: E played"), moments.mean(), &played.mean);
                    assert_exact(&format!("{what}: E²"), moments.second(), &played.second);
                }
            }
        }
    }
}

/// Asserts the float distribution `got` has the support of `exact` and each mass within
/// `tolerance::RELATIVE` of it.
#[track_caller]
fn assert_exact_pmf(what: &str, got: &Pmf, exact: &ExactPmf) {
    assert_eq!(got.support(), exact.support(), "{what}: support");
    let (lo, hi) = exact.support();
    for x in lo..=hi {
        assert_exact(&format!("{what}: P({x})"), got.prob(x), &exact.prob(x));
    }
}

/// How many rounds each encounter of a forward pass holds.
fn rounds<T>(by_encounter: &[Vec<T>]) -> Vec<usize> {
    by_encounter.iter().map(Vec::len).collect()
}

/// A day of three encounters of two rounds, a short rest after the first: every boundary
/// kind, in half the default day's rounds. Measured once on the owner's machine, with
/// optimisation, and unpinned: the exact pass over crusader-5's plain Tape takes about
/// 30 s per AC on the default day, and 4 s on this one.
fn short_day() -> Horizons {
    let n = |n| NonZeroU32::new(n).expect("not zero");
    Horizons {
        day: AdventuringDayModel::new(n(3), n(2), vec![n(1)]).expect("a day"),
        ..Horizons::default()
    }
}

#[test]
fn tape_pmf_under_the_recorded_policy_is_exact_arithmetic_within_the_bound() {
    // On the plain unreduced Tape, the one `evaluate` runs the Pmf pass on. Every Nova root
    // at each checked AC; the day, the slow one, at the middle AC alone.
    for build in fixtures::builds() {
        let kit = fixtures::kit(&build).with_horizons(short_day());
        let tape = tape::trace(&kit.shape);
        let mut record = PolicyRecord::new(&kit.params, &tape);
        tape.backward(&mut record);
        let policy = record.into_policy();
        let pmf = tape::Pmf::new(&kit.params);
        for day in kit.shape.horizons.days() {
            let root = tape.root(&day).expect("a root per horizon");
            let acs = if day == kit.shape.horizons.day {
                &ACS[1..2]
            } else {
                &ACS[..]
            };
            for &ac in acs {
                let what = format!("{build}, {day:?}, AC {ac}");
                let float = pmf.forward(&tape, root, &policy, ac);
                let exact = exact_tape::forward(&kit.params, &tape, root, &policy, ac);
                assert_eq!(
                    rounds(&float.by_encounter),
                    rounds(&exact.by_encounter),
                    "{what}: rounds per encounter"
                );
                for (e, (float, exact)) in float
                    .by_encounter
                    .iter()
                    .zip(&exact.by_encounter)
                    .enumerate()
                {
                    for (r, (float, exact)) in float.iter().zip(exact).enumerate() {
                        assert_exact_pmf(
                            &format!("{what}, encounter {e}, round {r}"),
                            float,
                            exact,
                        );
                    }
                }
                assert_exact_pmf(
                    &format!("{what}, one round"),
                    &float.one_round,
                    &exact.one_round,
                );
            }
        }
    }
}
