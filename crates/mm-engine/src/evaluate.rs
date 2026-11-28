//! Evaluating a Combat Kit under an Assumption Set, in Nova mode, Sustained mode or both.
//!
//! Each mode is one MDP over a day of encounters (architecture §3.3). Nova is one
//! encounter of `nova_rounds` rounds with full resources. Sustained is the Assumption
//! Set's Adventuring Day Model: its encounters end to end, each against a fresh target,
//! with resources spent across the whole day and restored at its short rests only where
//! they refresh on a short rest.

use std::num::NonZeroU32;

use mm_core::{AdventuringDayModel, AssumptionSet, Fp, RulingSet};
use mm_dice::Pmf;
use serde::Serialize;

use crate::interp;
use crate::kit::CombatKit;
use crate::plan::TurnPlan;

/// The result of evaluating one kit.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evaluation {
    pub shape_key: Fp,
    pub params_fp: Fp,
    /// The AC the Assumption Set targets; every lane is still reported.
    pub target_ac: i32,
    /// The hit points Time-to-kill and Kill probability are measured against.
    pub target_hp: u32,
    /// The Rulings the kit read, each with the option it had (ADR-0006, ADR-0052).
    pub rulings: RulingSet,
    /// Nova DPR, if the mode asked for it.
    pub nova: Option<ModeResult>,
    /// Sustained DPR, if the mode asked for it.
    pub sustained: Option<ModeResult>,
}

/// Which modes to evaluate (GLOSSARY.md, **Nova DPR** and **Sustained DPR**).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Nova,
    Sustained,
    Both,
}

/// One mode's results at every AC lane.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ModeResult {
    /// The horizon: rounds 1 to `rounds`, every encounter's end to end.
    pub rounds: u32,
    /// The encounters the horizon is split into, each of `rounds / encounters` rounds.
    pub encounters: u32,
    /// One per AC from 10 to 25, in increasing AC.
    pub lanes: Vec<LaneResult>,
    /// The Round 1 Turn Plan under the optimal Policy at the target AC: round 1 of this
    /// mode's Policy, so a mode that holds slots for later encounters may play it
    /// differently. None if the target AC is outside the lanes.
    pub turn_plan: Option<TurnPlan>,
}

/// Damage per round at one target AC.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LaneResult {
    pub ac: i32,
    /// Expected damage per round: E[total over the horizon] / rounds.
    pub dpr: f64,
    /// The standard deviation of damage per round over the horizon: SD(total) / rounds.
    pub sd: f64,
    /// The least a round of the horizon can deal: the true minimum, which the Floor is not.
    pub minimum: f64,
    /// The spread of damage per round over the horizon.
    pub band: ReliabilityBand,
    /// Time-to-kill and Kill probability against the target's hit points, one entry per
    /// encounter, each against a fresh target.
    pub kill: Vec<KillOdds>,
}

/// The Reliability Band (GLOSSARY.md) of damage per round. Each figure is that of one
/// round of the horizon, every round equally likely, so the Floor is the mean of the worst
/// 10% of rounds. Over one round it is that round's.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct ReliabilityBand {
    /// The 10th percentile: the smallest total at least a tenth of rounds stay at or below.
    pub p10: f64,
    /// The median.
    pub p50: f64,
    /// The 90th percentile.
    pub p90: f64,
    /// The Floor: the mean of the worst 10% of rounds.
    pub floor: f64,
}

/// How soon one encounter's target falls, from the distribution of cumulative damage from
/// the encounter's start after each of its rounds. Entry `k − 1` is for its round `k`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KillOdds {
    /// The Time-to-kill distribution: the probability that cumulative damage first
    /// reaches the target's hit points in round `k`. What is left of 1 is the chance it
    /// survives the encounter.
    pub time_to_kill: Vec<f64>,
    /// The Kill probability within `k` rounds: the probability that cumulative damage has
    /// reached the target's hit points by the end of round `k`.
    pub kill_probability: Vec<f64>,
}

/// The share of rounds the Floor averages over, and the Band's percentiles.
const FLOOR_SHARE: f64 = 0.1;
const P10: f64 = 0.1;
const P50: f64 = 0.5;
const P90: f64 = 0.9;

/// Evaluates `kit` in `mode` under `assumptions`.
pub fn evaluate(kit: &CombatKit, assumptions: &AssumptionSet, mode: Mode) -> Evaluation {
    let target_hp = assumptions.encounter_profile.target_hp.get();
    let (nova, sustained) = match mode {
        Mode::Nova => (true, false),
        Mode::Sustained => (false, true),
        Mode::Both => (true, true),
    };
    Evaluation {
        shape_key: kit.shape.key(),
        params_fp: kit.params.fp(),
        target_ac: assumptions.encounter_profile.target_ac,
        target_hp,
        rulings: kit.rulings_read(),
        nova: nova.then(|| over_day(kit, &nova_day(assumptions.nova_rounds), assumptions)),
        sustained: sustained.then(|| over_day(kit, &assumptions.adventuring_day, assumptions)),
    }
}

/// The Nova horizon as a day: one encounter of `rounds` rounds, with no rest.
fn nova_day(rounds: NonZeroU32) -> AdventuringDayModel {
    AdventuringDayModel::new(NonZeroU32::MIN, rounds, Vec::new())
        .expect("one encounter has no rests to misplace, and its rounds fit")
}

/// One mode's results: `kit` over every round of `day`, against the target of
/// `assumptions`.
fn over_day(kit: &CombatKit, day: &AdventuringDayModel, assumptions: &AssumptionSet) -> ModeResult {
    let profile = &assumptions.encounter_profile;
    let hp = profile.target_hp.get();
    let rounds = day.rounds().get();
    let per_encounter = usize::try_from(day.rounds_per_encounter().get())
        .expect("an encounter's rounds fit a usize");
    let (lanes, turn_plan) = interp::totals(&kit.shape, &kit.params, day, profile.target_ac);
    let per_round = f64::from(rounds);
    ModeResult {
        rounds,
        encounters: day.encounters().get(),
        lanes: lanes
            .iter()
            .map(|(ac, lane)| {
                let total = lane.moments;
                let one_round = &lane.one_round;
                // E[X²] − E[X]² can round a little below zero when the spread is nil.
                let variance = total.variance();
                let variance = if variance > 0.0 { variance } else { 0.0 };
                LaneResult {
                    ac,
                    dpr: total.mean() / per_round,
                    sd: variance.sqrt() / per_round,
                    minimum: f64::from(one_round.support().0),
                    band: ReliabilityBand {
                        p10: f64::from(one_round.quantile(P10)),
                        p50: f64::from(one_round.quantile(P50)),
                        p90: f64::from(one_round.quantile(P90)),
                        floor: one_round.mean_of_lowest(FLOOR_SHARE),
                    },
                    kill: lane
                        .by_round
                        .chunks(per_encounter)
                        .map(|encounter| kill_odds(encounter, hp))
                        .collect(),
                }
            })
            .collect(),
        turn_plan,
    }
}

/// Time-to-kill and Kill probability against `hp`, from one encounter's cumulative
/// distributions.
fn kill_odds(by_round: &[Pmf], hp: u32) -> KillOdds {
    // A target with more hit points than an i32 holds is never reached.
    let hp = i32::try_from(hp).unwrap_or(i32::MAX);
    let kill_probability: Vec<f64> = by_round.iter().map(|total| total.tail(hp)).collect();
    let time_to_kill = kill_probability
        .iter()
        .scan(0.0, |before, &by_now| {
            let first_now = by_now - *before;
            *before = by_now;
            Some(first_now)
        })
        .collect();
    KillOdds {
        time_to_kill,
        kill_probability,
    }
}
