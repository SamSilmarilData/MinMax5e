//! The interpreter: a hash-map DP over turn states, holding values as 16 AC lanes
//! (architecture §4.1, §8). It stays as the differential reference once the Tape arrives
//! (ADR-0056).
//!
//! The backward pass computes, for each state, the moments of the damage still to come
//! under the mean-optimal Policy (ADR-0017): at a decision it keeps, per lane, the option
//! with the highest mean, ties going to the lowest option index, and records that choice.
//! The moment fold is ported from `fold` in the tape spike (`spikes/tape-spike/src/main.rs`).
//!
//! The forward pass then follows the recorded Policy from the start of round 1, carrying
//! each reachable state's share of the Damage Distribution of the damage dealt so far
//! (research 03 §3.1). It gives the exact distribution of the total after every round of
//! each encounter, counted from the encounter's start, and of each round's own damage.
//!
//! The horizon is an Adventuring Day Model, solved as one MDP across all its rounds
//! (architecture §3.3): Nova is a day of one encounter. Damage comes on two kinds of
//! edge: a roll's outcome deals its row's damage, and a decision to apply a rider deals
//! the rider's, by the outcome of the roll it is applied to and the slot it spends. An
//! ended turn leads to the next turn's start, carrying the slots left and any advantage;
//! at the end of an encounter advantage lapses, and a short rest after it restores what
//! a short rest refreshes. [`Dp::after`] is that one rule, for both passes.

use mm_core::AdventuringDayModel;
use mm_dice::{AcLanes, AttackRoll, LANE_ACS, Moments, OutcomeOdds, Pmf, RollMode};
use rustc_hash::FxHashMap;

use crate::explore::Explored;
use crate::kit::{KitParams, KitShape, OutcomeDamage, RowParams};
use crate::plan::{Branch, TurnPlan};
use crate::turn::{self, Outcome, Step, TurnState};

/// What one evaluation of a kit over a horizon gives at one AC lane: totals, and one round.
pub(crate) struct LaneTotals {
    /// The moments of total damage over the horizon, from the backward pass.
    pub moments: Moments,
    /// For each round of the horizon, the Damage Distribution of the total from the start
    /// of its encounter to its end, from the forward pass under the same Policy.
    pub by_round: Vec<Pmf>,
    /// The Damage Distribution of one round of the horizon, each equally likely: the
    /// mixture of every round's own damage.
    pub one_round: Pmf,
}

/// Evaluates the kit over every round of `day`: the backward pass, then the forward pass.
/// Also gives the Round 1 Turn Plan under the Policy at lane `plan_ac`, if it has a lane.
pub(crate) fn totals(
    shape: &KitShape,
    params: &KitParams,
    day: &AdventuringDayModel,
    plan_ac: i32,
) -> (AcLanes<LaneTotals>, Option<TurnPlan>) {
    let mut dp = Dp::new(shape, params, day);
    let moments = dp.value(0, TurnState::start(shape));
    let lanes = AcLanes::from_fn(|ac| {
        let (by_round, one_round) = dp.forward(ac);
        LaneTotals {
            moments: moments[ac],
            by_round,
            one_round,
        }
    });
    let plan = LANE_ACS
        .contains(&plan_ac)
        .then(|| dp.plan(plan_ac, TurnState::start(shape)));
    (lanes, plan)
}

/// What the backward pass over `day` did: the Policy it recorded, and every state it
/// scored with the steps it took from it, each once, in the order it finished scoring them.
pub(crate) fn explore(
    shape: &KitShape,
    params: &KitParams,
    day: &AdventuringDayModel,
) -> (PolicyRecord, Vec<Explored>) {
    let mut dp = Dp::new(shape, params, day);
    dp.value(0, TurnState::start(shape));
    (dp.policy, dp.explored)
}

/// The Policy the backward pass recorded: at each decision, by round (from 0) and state,
/// the step it chose per lane.
pub(crate) type PolicyRecord = FxHashMap<(u32, TurnState), AcLanes<Step>>;

/// A row's damage by outcome, in `Outcome::ALL` order.
fn dealt(row: &RowParams) -> [&Pmf; 3] {
    [&row.miss, &row.hit, &row.crit]
}

/// A rider's damage by outcome, in `Outcome::ALL` order.
fn by_outcome(damage: &OutcomeDamage) -> [&Pmf; 3] {
    [&damage.miss, &damage.hit, &damage.crit]
}

/// The index of `outcome` in `Outcome::ALL`.
fn outcome_index(outcome: Outcome) -> usize {
    match outcome {
        Outcome::Miss => 0,
        Outcome::Hit => 1,
        Outcome::Crit => 2,
    }
}

/// Where to find the damage a rider step deals.
struct RiderDamage {
    rider: usize,
    /// The index into the rider's `by_level`.
    level: usize,
    /// The index of the resolved roll's outcome in `Outcome::ALL`.
    outcome: usize,
}

/// Where to find the damage `step` deals from `state`, if it applies a rider.
fn rider_damage(state: TurnState, step: Step) -> Option<RiderDamage> {
    match step {
        Step::Rider { rider, slot } => {
            let (_, outcome) = state
                .resolved()
                .expect("a rider applies to a resolved roll");
            Some(RiderDamage {
                rider: usize::from(rider),
                level: slot.map_or(0, |level| usize::from(level) - 1),
                outcome: outcome_index(outcome),
            })
        }
        Step::Attack { .. } | Step::Roll(_) | Step::EndTurn => None,
    }
}

/// An outcome's odds, in `Outcome::ALL` order.
fn weights(odds: OutcomeOdds) -> [f64; 3] {
    [odds.miss, odds.hit, odds.crit]
}

struct Dp<'a> {
    shape: &'a KitShape,
    params: &'a KitParams,
    /// Per row, the moments of each outcome's damage, in `Outcome::ALL` order.
    moments: Vec<[Moments; 3]>,
    /// Per rider and slot level (as in `RiderParams::by_level`), the moments of its
    /// damage by outcome, in `Outcome::ALL` order.
    rider_moments: Vec<Vec<[Moments; 3]>>,
    /// Per row, the odds of each outcome at each lane, without and with advantage.
    odds: Vec<[AcLanes<OutcomeOdds>; 2]>,
    /// The horizon: every round of the day.
    rounds: u32,
    rounds_per_encounter: u32,
    /// The encounters, counted from 1, that a short rest follows.
    short_rests_after: Vec<u32>,
    memo: FxHashMap<(u32, TurnState), AcLanes<Moments>>,
    /// At each decision, per lane, the step the backward pass chose. Only looked up, never
    /// iterated, so its layout cannot reach a result.
    policy: PolicyRecord,
    /// Every state `value` has scored, with the steps it took from it, in the order it
    /// finished scoring them.
    explored: Vec<Explored>,
}

impl<'a> Dp<'a> {
    fn new(shape: &'a KitShape, params: &'a KitParams, day: &AdventuringDayModel) -> Dp<'a> {
        let odds = params
            .rows
            .iter()
            .map(|row| {
                [RollMode::Normal, RollMode::Advantage].map(|mode| {
                    AcLanes::from_fn(|ac| {
                        AttackRoll {
                            bonus: row.to_hit,
                            ac,
                            crit_on: row.crit_on,
                            mode,
                        }
                        .odds()
                    })
                })
            })
            .collect();
        Dp {
            shape,
            params,
            moments: params
                .rows
                .iter()
                .map(|row| dealt(row).map(Pmf::moments))
                .collect(),
            rider_moments: params
                .riders
                .iter()
                .map(|rider| {
                    rider
                        .by_level
                        .iter()
                        .map(|damage| by_outcome(damage).map(Pmf::moments))
                        .collect()
                })
                .collect(),
            odds,
            rounds: day.rounds().get(),
            rounds_per_encounter: day.rounds_per_encounter().get(),
            short_rests_after: day.short_rests_after().iter().map(|e| e.get()).collect(),
            memo: FxHashMap::default(),
            policy: FxHashMap::default(),
            explored: Vec::new(),
        }
    }

    /// The start of the turn after `ended`, a turn that ended in round `round` (from 0):
    /// the next turn of the encounter, or the first of the next, after its short rest if
    /// one follows.
    fn after(&self, round: u32, ended: TurnState) -> TurnState {
        let played = round + 1;
        if !played.is_multiple_of(self.rounds_per_encounter) {
            return ended.next_turn();
        }
        let next = ended.next_encounter();
        if self
            .short_rests_after
            .contains(&(played / self.rounds_per_encounter))
        {
            next.short_rest(self.shape)
        } else {
            next
        }
    }

    /// Whether round `round` (from 0) is the first of an encounter.
    fn starts_encounter(&self, round: u32) -> bool {
        round.is_multiple_of(self.rounds_per_encounter)
    }

    /// The moments of the damage from `state` in round `round` (from 0) to the horizon.
    fn value(&mut self, round: u32, state: TurnState) -> AcLanes<Moments> {
        if let Some(&value) = self.memo.get(&(round, state)) {
            return value;
        }
        let (value, steps) = if state.ended() {
            let rest = if round + 1 < self.rounds {
                self.value(round + 1, self.after(round, state))
            } else {
                AcLanes::from_fn(|_| Moments::point(0))
            };
            (rest, Vec::new())
        } else if let Some(row) = state.pending_roll() {
            self.chance(round, state, usize::from(row))
        } else {
            self.decide(round, state)
        };
        self.memo.insert((round, state), value);
        self.explored.push(Explored {
            round,
            state,
            steps,
        });
        value
    }

    /// A pending roll: each outcome's damage plus what follows, weighted by its odds. Also
    /// gives the steps taken: every outcome.
    fn chance(
        &mut self,
        round: u32,
        state: TurnState,
        row: usize,
    ) -> (AcLanes<Moments>, Vec<Step>) {
        let after = Outcome::ALL.map(|outcome| {
            let next = turn::apply(self.shape, state, Step::Roll(outcome))
                .expect("a pending roll accepts every outcome");
            self.value(round, next)
        });
        let dealt = self.moments[row];
        let odds = &self.odds[row][usize::from(state.has_advantage())];
        let value = AcLanes::from_fn(|ac| {
            let weights = weights(odds[ac]);
            let branches: [(f64, Moments); 3] =
                std::array::from_fn(|i| (weights[i], dealt[i].add_independent(after[i][ac])));
            Moments::mix(&branches)
        });
        (value, Outcome::ALL.map(Step::Roll).to_vec())
    }

    /// A decision: per lane, the legal step with the highest mean, counting the damage the
    /// step itself deals; ties go to the first. The choice is recorded for the forward
    /// pass. Also gives the steps taken: every legal step.
    fn decide(&mut self, round: u32, state: TurnState) -> (AcLanes<Moments>, Vec<Step>) {
        let steps = turn::legal_steps(self.shape, state);
        let options: Vec<AcLanes<Moments>> = steps
            .iter()
            .map(|&step| {
                let next = turn::apply(self.shape, state, step).expect("legal_steps are legal");
                let after = self.value(round, next);
                match self.step_moments(state, step) {
                    Some(dealt) => after.map(|rest| dealt.add_independent(rest)),
                    None => after,
                }
            })
            .collect();
        assert!(!options.is_empty(), "ending the turn is always legal");
        let choice = AcLanes::from_fn(|ac| {
            (1..options.len()).fold(0, |best, i| {
                if options[i][ac].mean() > options[best][ac].mean() {
                    i
                } else {
                    best
                }
            })
        });
        self.policy
            .insert((round, state), choice.map(|option| steps[option]));
        (AcLanes::from_fn(|ac| options[choice[ac]][ac]), steps)
    }

    /// The moments of the damage `step` deals from `state`, if it deals any.
    fn step_moments(&self, state: TurnState, step: Step) -> Option<Moments> {
        let at = rider_damage(state, step)?;
        Some(self.rider_moments[at.rider][at.level][at.outcome])
    }

    /// The Damage Distribution of the damage `step` deals from `state`, if it deals any.
    fn step_damage(&self, state: TurnState, step: Step) -> Option<&Pmf> {
        let at = rider_damage(state, step)?;
        Some(by_outcome(&self.params.riders[at.rider].by_level[at.level])[at.outcome])
    }

    /// The forward pass at lane `ac`: the distribution of the total from the start of the
    /// encounter after each round, and that of one round picked evenly from the horizon.
    /// Each round is played twice, from the damage so far and from nothing, which is cheap
    /// at these sizes.
    fn forward(&self, ac: i32) -> (Vec<Pmf>, Pmf) {
        let mut by_round = Vec::new();
        let mut each_round = Vec::new();
        let mut starts = Frontier::default();
        starts.add(TurnState::start(self.shape), Pmf::point(0));
        for round in 0..self.rounds {
            // The round's own damage: the same start states, each holding only its mass.
            let mut fresh = Frontier::default();
            for (state, so_far) in &starts.entries {
                fresh.add(*state, scaled(so_far.mass(), &Pmf::point(0)));
            }
            // A new encounter is a fresh target: its total starts from nothing too.
            if self.starts_encounter(round) {
                starts = fresh.clone();
            }
            each_round.push(self.play_round(round, ac, fresh).total());
            let ended = self.play_round(round, ac, starts);
            by_round.push(ended.total());
            // As in `value`: every ended turn leads to the start of the next turn.
            starts = Frontier::default();
            for (state, so_far) in ended.entries {
                starts.add(self.after(round, state), so_far);
            }
        }
        let share = 1.0 / f64::from(self.rounds);
        let rounds: Vec<(f64, &Pmf)> = each_round.iter().map(|d| (share, d)).collect();
        (by_round, Pmf::mix(&rounds))
    }

    /// The Turn Plan from `state` in round 1 at lane `ac`, under the Policy: its decisions
    /// up to the next roll, then a plan for each outcome.
    fn plan(&self, ac: i32, state: TurnState) -> TurnPlan {
        let mut state = state;
        let mut steps = Vec::new();
        while !state.ended() {
            if state.pending_roll().is_some() {
                let then = Outcome::ALL
                    .into_iter()
                    .map(|outcome| {
                        let after = turn::apply(self.shape, state, Step::Roll(outcome))
                            .expect("a pending roll accepts every outcome");
                        Branch {
                            outcome,
                            plan: self.plan(ac, after),
                        }
                    })
                    .collect();
                return TurnPlan { steps, then };
            }
            let step = self.policy[&(0, state)][ac];
            steps.push(step);
            state = turn::apply(self.shape, state, step).expect("legal_steps are legal");
        }
        TurnPlan {
            steps,
            then: Vec::new(),
        }
    }

    /// Plays round `round` at lane `ac` under the Policy from `starts`, and returns the
    /// ended turns, each with its share of the damage so far.
    fn play_round(&self, round: u32, ac: i32, starts: Frontier) -> Frontier {
        let mut ended = Frontier::default();
        let mut frontier = starts;
        while !frontier.is_empty() {
            let mut next = Frontier::default();
            for (state, so_far) in frontier.entries {
                if state.ended() {
                    ended.add(state, so_far);
                } else if let Some(row) = state.pending_roll() {
                    let row = usize::from(row);
                    let odds = &self.odds[row][usize::from(state.has_advantage())];
                    let weights = weights(odds[ac]);
                    let dealt = dealt(&self.params.rows[row]);
                    for (i, outcome) in Outcome::ALL.into_iter().enumerate() {
                        if weights[i] == 0.0 {
                            continue;
                        }
                        let after = turn::apply(self.shape, state, Step::Roll(outcome))
                            .expect("a pending roll accepts every outcome");
                        next.add(after, scaled(weights[i], &so_far.convolve(dealt[i])));
                    }
                } else {
                    let step = self.policy[&(round, state)][ac];
                    let after =
                        turn::apply(self.shape, state, step).expect("legal_steps are legal");
                    match self.step_damage(state, step) {
                        Some(dealt) => next.add(after, so_far.convolve(dealt)),
                        None => next.add(after, so_far),
                    }
                }
            }
            frontier = next;
        }
        ended
    }
}

/// `dist` with every mass multiplied by `weight`: a mix of one branch.
fn scaled(weight: f64, dist: &Pmf) -> Pmf {
    Pmf::mix(&[(weight, dist)])
}

/// The reachable states of one step of the forward pass, each with its share of the
/// distribution of damage so far. Entries stay in the order they were first reached, so
/// the sums run in a fixed order on every target (ADR-0050); the index is only looked up.
#[derive(Clone, Default)]
struct Frontier {
    entries: Vec<(TurnState, Pmf)>,
    index: FxHashMap<TurnState, usize>,
}

impl Frontier {
    /// Adds `share` to what `state` already holds: a mix with weight 1 adds partial
    /// distributions.
    fn add(&mut self, state: TurnState, share: Pmf) {
        if let Some(&i) = self.index.get(&state) {
            let held = &mut self.entries[i].1;
            let merged = Pmf::mix(&[(1.0, &*held), (1.0, &share)]);
            *held = merged;
        } else {
            self.index.insert(state, self.entries.len());
            self.entries.push((state, share));
        }
    }

    fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Every entry's share added together.
    fn total(&self) -> Pmf {
        let shares: Vec<(f64, &Pmf)> = self.entries.iter().map(|(_, d)| (1.0, d)).collect();
        Pmf::mix(&shares)
    }
}
