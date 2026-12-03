//! Evaluating a Combat Kit under an Assumption Set, in Nova mode, Sustained mode or both.
//!
//! Each mode is one MDP over a day of encounters (architecture §3.3). Nova is one
//! encounter of `nova_rounds` rounds with full resources. Sustained is the Assumption
//! Set's Adventuring Day Model: its encounters end to end, each against a fresh target,
//! with resources spent across the whole day and restored at its short rests only where
//! they refresh on a short rest.

use mm_core::effect::PartialRead;
use mm_core::{AdventuringDayModel, AssumptionSet, Fp, RulingSet};
use mm_dice::{AcLanes, LANE_ACS, LANES, Moments, Pmf};
use rustc_hash::FxHashMap;
use serde::Serialize;

use crate::interp;
use crate::kit::{CombatKit, KitParams, KitShape};
use crate::plan::TurnPlan;
use crate::tape;
use crate::totals::LaneTotals;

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
    /// The Partial encodings the Build read, with the unmodelled features it has, in
    /// Content ID order (the kit's [`KitLabels`](crate::KitLabels)). Left out of the RON
    /// when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub partial: Vec<PartialRead>,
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

/// Which evaluator computes the numbers (spec #89, seam 2).
///
/// The default is the canonical (ADR-0048), reduced (ADR-0047) Tape. The plain or
/// unreduced Tape serves the differentials. The interpreter, the Tape's permanent
/// reference (ADR-0056), is the hidden variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::manual_non_exhaustive,
    reason = "the interpreter is hidden as an engine (spec #89, seam 2), not as a placeholder"
)]
pub enum Engine {
    /// The interpreter: a hash-map DP over turn states.
    #[doc(hidden)]
    Interp,
    /// The Tape, traced once per Kit Shape, canonicalised or not, and reduced
    /// ([`tape::reduce`]) or not. The Moments and `PolicyRecord` algebras give E, SD and
    /// the Policy, the Pmf algebra the Reliability Band, Time-to-kill and Kill probability,
    /// and the Round 1 Turn Plan is read from the Policy on the unreduced Tape.
    Tape(TapeKind),
}

impl Default for Engine {
    fn default() -> Engine {
        Engine::Tape(TapeKind::DEFAULT)
    }
}

/// Which of a Kit Shape's four Tapes: canonicalised (ADR-0048) or plain, and reduced
/// (ADR-0047) or not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TapeKind {
    /// Traced with canonicalisation (ADR-0048), or plain.
    pub canonical: bool,
    /// Reduced ([`tape::reduce`]), or as traced.
    pub reduced: bool,
}

impl TapeKind {
    /// The default [`Engine`]'s Tape: canonical and reduced.
    pub const DEFAULT: TapeKind = TapeKind {
        canonical: true,
        reduced: true,
    };
    /// The plain Tape, neither canonical nor reduced, which the Policy and Pmf passes read.
    pub const PLAIN: TapeKind = TapeKind {
        canonical: false,
        reduced: false,
    };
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

/// Evaluates `kit` in `mode` under `assumptions`, on `engine`, with a fresh
/// [`TapeCache`]: see [`TapeCache::evaluate`].
pub fn evaluate(
    kit: &CombatKit,
    assumptions: &AssumptionSet,
    mode: Mode,
    engine: Engine,
) -> Evaluation {
    TapeCache::default().evaluate(kit, assumptions, mode, engine)
}

/// The Lanes of an [`AcLanes`], as the node counter counts them.
const LANES_U64: u64 = LANES as u64;

/// The Tapes [`TapeCache::evaluate`] has traced, kept in memory per `ShapeKey`
/// (architecture §2.5), so kits of one shape share one trace. The disk cache is build-order
/// step 9 (ADR-0038).
#[derive(Debug, Default)]
pub struct TapeCache {
    /// Each shape's Tapes, by `ShapeKey` and whether they are canonical. Only looked up.
    by_shape: FxHashMap<(Fp, bool), Traced>,
    /// How many Tapes have been traced: a work counter.
    traced: usize,
    /// The nodes of each Tape [`TapeCache::expected`] has read, times the Lanes each node
    /// holds: a work counter.
    node_lanes: u64,
}

/// One shape's Tape, and its reduced Tape once one is asked for.
#[derive(Debug)]
struct Traced {
    tape: tape::Tape,
    reduced: Option<tape::Tape>,
}

impl TapeCache {
    /// How many Tapes the cache has traced: one per `ShapeKey` and canonical or plain,
    /// however many kits of that shape it has evaluated.
    pub fn traced(&self) -> usize {
        self.traced
    }

    /// The Tape nodes × Lanes [`TapeCache::expected`] has read: the length of the Tape of
    /// each backward pass it ran, times [`LANES`], each kit counted whether
    /// its Tape was traced for it or held already. A work counter that does not depend on
    /// what the cache held (ADR-0050); [`TapeCache::evaluate`]'s passes are not counted.
    pub fn node_lanes(&self) -> u64 {
        self.node_lanes
    }

    /// Evaluates `kit` in `mode` under `assumptions`, on `engine`, tracing its shape's
    /// Tape only if this cache holds none.
    ///
    /// The Assumption Set's horizons select roots of the Tape of `kit`'s shape: its Nova
    /// horizon one of the Nova roots, and its Adventuring Day Model the day's. A shape that
    /// does not support them is first grown to cover them
    /// ([`Horizons::covering`](crate::Horizons::covering)), so the reported `ShapeKey` is
    /// that of the shape the Tape is traced for, on either engine.
    ///
    /// # Panics
    /// Never: the shape is grown to cover the horizons first, so its Tape has a root for
    /// each.
    pub fn evaluate(
        &mut self,
        kit: &CombatKit,
        assumptions: &AssumptionSet,
        mode: Mode,
        engine: Engine,
    ) -> Evaluation {
        let target_hp = assumptions.encounter_profile.target_hp.get();
        let target_ac = assumptions.encounter_profile.target_ac;
        let horizons = kit.shape.horizons.covering(assumptions);
        let grown;
        let kit = if horizons == kit.shape.horizons {
            kit
        } else {
            grown = kit.with_horizons(horizons);
            &grown
        };
        let nova_day = AdventuringDayModel::nova(assumptions.nova_rounds);
        let day = &assumptions.adventuring_day;
        let source = match engine {
            Engine::Interp => Source::Interp,
            Engine::Tape(kind) => {
                self.hold(&kit.shape, kind);
                self.hold(&kit.shape, TapeKind::PLAIN);
                let scored = (kind != TapeKind::PLAIN).then(|| self.held(&kit.shape, kind));
                Source::Tape(OnTape::new(
                    kit,
                    scored,
                    self.held(&kit.shape, TapeKind::PLAIN),
                ))
            }
        };
        let totals = |day: &AdventuringDayModel| match &source {
            Source::Interp => interp::totals(&kit.shape, &kit.params, day, target_ac),
            Source::Tape(on_tape) => on_tape.totals(day, target_ac),
        };
        let nova = || over_day(&nova_day, assumptions, totals(&nova_day));
        let sustained = || over_day(day, assumptions, totals(day));
        let (nova, sustained) = match mode {
            Mode::Nova => (Some(nova()), None),
            Mode::Sustained => (None, Some(sustained())),
            Mode::Both => (Some(nova()), Some(sustained())),
        };
        Evaluation {
            shape_key: kit.shape.key(),
            params_fp: kit.params.fp(),
            target_ac,
            target_hp,
            rulings: kit.rulings_read(),
            partial: kit.labels.partial.clone(),
            nova,
            sustained,
        }
    }

    /// `kit`'s E per round at every Lane over each horizon its shape supports, in
    /// [`Horizons::days`](crate::Horizons::days) order, on the default [`Engine`]: the
    /// `dpr` [`TapeCache::evaluate`] reports over that horizon, bit for bit, from the one
    /// backward pass that serves every root, without the Pmf pass.
    ///
    /// # Panics
    /// Never: the Tape of a shape has a root for each of its horizons.
    pub fn expected(&mut self, kit: &CombatKit) -> Vec<AcLanes<f64>> {
        self.hold(&kit.shape, TapeKind::DEFAULT);
        let tape = self.held(&kit.shape, TapeKind::DEFAULT);
        let values = tape.backward(&mut tape::Moments::new(&kit.params));
        let expected = (kit.shape.horizons.days().iter())
            .map(|day| {
                let root = tape.root(day).expect("a root per horizon");
                AcLanes::from_fn(|ac| per_round(values[root][ac], day))
            })
            .collect();
        // usize is at most 64 bits on every target this builds for.
        let nodes = u64::try_from(tape.len()).expect("a Tape's length fits in u64");
        self.node_lanes += nodes * LANES_U64;
        expected
    }

    /// Traces `shape`'s Tape of `kind`, canonical or plain, and reduces it if `kind` is
    /// reduced, unless the cache holds it already.
    fn hold(&mut self, shape: &KitShape, kind: TapeKind) {
        let traced = self
            .by_shape
            .entry((shape.key(), kind.canonical))
            .or_insert_with(|| {
                self.traced += 1;
                let tape = if kind.canonical {
                    tape::trace_canonical(shape)
                } else {
                    tape::trace(shape)
                };
                Traced {
                    tape,
                    reduced: None,
                }
            });
        if kind.reduced && traced.reduced.is_none() {
            traced.reduced = Some(tape::reduce(&traced.tape));
        }
    }

    /// `shape`'s Tape of `kind`, from what [`TapeCache::hold`] holds.
    ///
    /// # Panics
    /// If the cache does not hold it.
    fn held(&self, shape: &KitShape, kind: TapeKind) -> &tape::Tape {
        let traced = &self.by_shape[&(shape.key(), kind.canonical)];
        if kind.reduced {
            traced.reduced.as_ref().expect("held reduced")
        } else {
            &traced.tape
        }
    }
}

/// Where an evaluation's numbers come from.
enum Source<'a> {
    Interp,
    Tape(OnTape<'a>),
}

/// One kit on its shape's Tapes, after the backward passes, which serve every root.
///
/// E and SD come from the Tape the engine names, and the Reliability Band, Time-to-kill,
/// Kill probability and Round 1 Turn Plan from the plain, unreduced Tape under its
/// recorded Policy: the one Tape the Pmf pass gives the interpreter's bits on
/// ([`tape::Pmf`]).
struct OnTape<'a> {
    params: &'a KitParams,
    /// The Tape E and SD come from, and its roots' values.
    scored: &'a tape::Tape,
    values: tape::Values<AcLanes<Moments>>,
    /// The plain, unreduced Tape, and the Policy recorded on it.
    plain: &'a tape::Tape,
    policy: tape::Policy,
}

impl<'a> OnTape<'a> {
    /// `kit` on `plain`, the plain unreduced Tape, and `scored`, the Tape E and SD come
    /// from if it is another.
    fn new(
        kit: &'a CombatKit,
        scored: Option<&'a tape::Tape>,
        plain: &'a tape::Tape,
    ) -> OnTape<'a> {
        let mut record = tape::PolicyRecord::new(&kit.params, plain);
        let recorded = plain.backward(&mut record);
        let values = match scored {
            Some(scored) => scored.backward(&mut tape::Moments::new(&kit.params)),
            None => recorded,
        };
        OnTape {
            params: &kit.params,
            scored: scored.unwrap_or(plain),
            values,
            plain,
            policy: record.into_policy(),
        }
    }

    /// Every Lane's totals over `day`, and the Round 1 Turn Plan at Lane `plan_ac`, if it
    /// has one.
    fn totals(
        &self,
        day: &AdventuringDayModel,
        plan_ac: i32,
    ) -> (AcLanes<LaneTotals>, Option<TurnPlan>) {
        let root = |tape: &tape::Tape| tape.root(day).expect("the shape covers the horizons");
        let moments = &self.values[root(self.scored)];
        let start = root(self.plain);
        let pmf = tape::Pmf::new(self.params);
        let lanes = AcLanes::from_fn(|ac| {
            let forward = pmf.forward(self.plain, start, &self.policy, ac);
            LaneTotals {
                moments: moments[ac],
                by_encounter: forward.by_encounter,
                one_round: forward.one_round,
            }
        });
        let plan = LANE_ACS
            .contains(&plan_ac)
            .then(|| self.policy.turn_plan(self.plain, start, plan_ac));
        (lanes, plan)
    }
}

/// One mode's results over every round of `day`, against the target of `assumptions`,
/// from the engine's totals and Round 1 Turn Plan.
fn over_day(
    day: &AdventuringDayModel,
    assumptions: &AssumptionSet,
    (lanes, turn_plan): (AcLanes<LaneTotals>, Option<TurnPlan>),
) -> ModeResult {
    let hp = assumptions.encounter_profile.target_hp.get();
    let rounds = day.rounds().get();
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
                    dpr: per_round(total, day),
                    sd: variance.sqrt() / f64::from(rounds),
                    minimum: f64::from(one_round.support().0),
                    band: ReliabilityBand {
                        p10: f64::from(one_round.quantile(P10)),
                        p50: f64::from(one_round.quantile(P50)),
                        p90: f64::from(one_round.quantile(P90)),
                        floor: one_round.mean_of_lowest(FLOOR_SHARE),
                    },
                    kill: lane
                        .by_encounter
                        .iter()
                        .map(|encounter| kill_odds(encounter, hp))
                        .collect(),
                }
            })
            .collect(),
        turn_plan,
    }
}

/// Expected damage per round over `day`, from the moments of its total: E[total] / rounds.
/// [`TapeCache::expected`] and [`over_day`] both report it.
fn per_round(total: Moments, day: &AdventuringDayModel) -> f64 {
    total.mean() / f64::from(day.rounds().get())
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
