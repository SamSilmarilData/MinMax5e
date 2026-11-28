//! The interpreter against the independent oracles (ADR-0056; spec #12, seam 3: only they
//! use `mm_engine::turn`): every path it explores replays through `turn::apply`, and a
//! seeded Monte Carlo walk of the turn state machine under its Policy agrees with its
//! moments.

use std::num::NonZeroU32;

use mm_core::{AdventuringDayModel, AssumptionSet, EncounterProfile};
use mm_engine::Mode;
use mm_testkit::monte_carlo::{self, Summary};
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

/// The days each mode solves under the default assumptions: Nova's one encounter, and the
/// default Adventuring Day Model.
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
fn every_path_the_interpreter_explores_replays_through_apply() {
    for build in fixtures::builds() {
        let kit = fixtures::kit(&build);
        for (mode, day) in days() {
            let exploration = mm_engine::explore(&kit, &day);
            if let Err(error) = replay::replay(&kit, &day, &exploration) {
                panic!("{build}, {mode}: {error}");
            }
        }
    }
}

#[test]
fn the_monte_carlo_mean_and_sd_agree_with_the_interpreter() {
    for build in fixtures::builds() {
        let kit = fixtures::kit(&build);
        let [(_, nova_day), (_, sustained_day)] = days();
        let explorations = [
            mm_engine::explore(&kit, &nova_day),
            mm_engine::explore(&kit, &sustained_day),
        ];
        for ac in ACS {
            let evaluation = mm_engine::evaluate(&kit, &against(ac), Mode::Both);
            let results = [evaluation.nova, evaluation.sustained];
            for ((mode, day), (exploration, result)) in
                days().iter().zip(explorations.iter().zip(results))
            {
                let result = result.expect("Both modes are evaluated");
                let lane = result
                    .lanes
                    .iter()
                    .find(|lane| lane.ac == ac)
                    .expect("every checked AC has a lane");
                let sampled = monte_carlo::sample(&kit, day, exploration, ac, SAMPLES, SEED);
                // The interpreter reports per round; the oracle samples the day's total.
                let rounds = f64::from(result.rounds);
                tolerance::assert_agrees_with_monte_carlo(
                    &format!("{build}, {mode}, AC {ac}"),
                    lane.dpr * rounds,
                    lane.sd * rounds,
                    &sampled,
                );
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
