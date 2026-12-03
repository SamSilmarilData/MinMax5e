//! Tape-free upper bounds on a kit's E (architecture §5.3, research 05 §2.5), which
//! branch-and-bound prunes by ([`job`](crate::job)).
//!
//! [`bound`] reads a compiled kit's shape and params, and no Tape: at each point of the
//! Query's Encounter grid ([`Grid`]), a figure no Policy over that point's horizon can beat
//! there. At each advantage state and resistance it reads the kit's params at that point
//! ([`CombatKit::at`]): their odds come from the advantage state, and their damage terms
//! are already halved under resistance, so every part below holds of them as it does at
//! no advantage and no resistance. It is the sum of three parts, each a
//! relaxation of the rotation the Tape solves exactly, so each is at least what the
//! optimal Policy gets from that part. Damage terms are never negative, so leaving a rider
//! out never helps a Policy, and a bound that counts every rider it could apply is safe.
//!
//! # Attacks and the riders they always carry
//!
//! The **kit relaxation**: each turn makes at most `attacks_per_action` Attack-action
//! attacks, and at most one Bonus Action attack, taken only after a crit offers it. An
//! attack's expected damage is that of its row's outcomes plus every rider with no cost and
//! no limit its row triggers, each applied to every outcome that triggers it. Each attack
//! is counted at the best row of its source, so action-economy conflicts (a Bonus Action
//! spent on a rider instead) are dropped. The Bonus Action attack is counted at most once
//! a turn, weighted by the chance any Attack-action attack crits with a row that offers it
//! (a union bound, so at most one).
//!
//! The **accuracy relaxation**: each attack is rolled at the better of the grid point's
//! roll mode and that mode with a hit's advantage added
//! ([`KitParams::roll_mode`](mm_engine::KitParams::roll_mode)), if any row's hit grants
//! advantage on the next roll: advantage from none, and none from disadvantage. A kit is
//! compiled from a whole Build, so no ability increase is left to raise its to-hit, which a
//! bound on a partial Build (research 05 §2.5, item 2) would add.
//!
//! # Riders limited to once a turn
//!
//! A rider with a once-per-turn limit or a Bonus Action cost, and no slot cost, applies at
//! most once a turn: at most its largest mean damage over the outcomes that trigger it, and
//! at most once per attack, so at most the attacks per turn times its expected damage on
//! one attack. The bound takes the smaller.
//!
//! # Riders that spend spell slots
//!
//! The **fractional-knapsack resource relaxation**: over the horizon, slot riders apply at
//! most `U` times, the spend cap per turn (or fewer, if the riders and attacks a turn
//! allow fewer) times the rounds; at most the slots of each level there are, counting one
//! refill for each short rest before the day's last encounter if slots refresh on a short
//! rest; and on each outcome, at most as often as that outcome is expected to come up
//! (attacks over the horizon times its best odds). Their damage is at most the least of
//! three bounds, each a relaxation of that linear program with some constraints dropped:
//! each slot use at its level's best damage on any outcome, filling `U` from the highest
//! level down; each use at its outcome's best damage on any level there are slots of,
//! filling `U` from the best outcome down; and every attack carrying every slot rider at
//! its best level. Every item weighs one use, so the greedy fill solves each knapsack
//! exactly.
//!
//! # Float headroom
//!
//! E comes from the Tape's sums, in another order than these, so a bound equal to E in the
//! reals could round below it. Each bound is raised by [`HEADROOM`], relative: far more
//! than the rounding of either sum (a few thousand basic operations, each within 2⁻⁵³
//! relative), and far less than any gap pruning acts on. Unpinned; the validity gate in
//! `crates/mm-solver/tests/bound.rs` checks the result bit for bit against E.

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{AdventuringDayModel, Refresh};
use mm_dice::{AcLanes, AttackRoll, OutcomeOdds, Pmf, RollMode};
use mm_engine::turn::Outcome;
use mm_engine::{AttackSource, CombatKit, OutcomeDamage, RiderShape};

use crate::grid::{Grid, GridValues};

/// How much each bound is raised, relative, so that rounding never puts it below an E it
/// equals in the reals (the module doc's "Float headroom").
const HEADROOM: f64 = 1e-9;

/// An upper bound on `kit`'s E at each point of `grid`: at least the DPR the optimal
/// Policy gets over the point's horizon, at its advantage state, resistance and AC. `kit`
/// is as `compile` gives it, at no advantage and no resistance. The module doc gives the
/// argument.
///
/// # Panics
/// If `kit`'s params are resisted.
pub fn bound(kit: &CombatKit, grid: &Grid) -> GridValues {
    grid.values(|advantage, resistance| {
        let at = kit.at(advantage, resistance);
        grid.days()
            .iter()
            .map(|day| {
                let relaxed = Relaxed::new(&at, day);
                AcLanes::from_fn(|ac| relaxed.dpr(ac) * (1.0 + HEADROOM))
            })
            .collect()
    })
}

/// A kit's shape and params, with the horizon's counts, read once for every Lane.
struct Relaxed<'k> {
    kit: &'k CombatKit,
    /// Rounds over the horizon.
    rounds: f64,
    /// The roll modes an attack can be made in.
    modes: Vec<RollMode>,
    /// Attacks a turn can make: the Attack action's, and one more if a crit can offer one.
    attacks_per_turn: f64,
    /// Slots of each level over the horizon, refills included.
    slots: Vec<f64>,
}

/// How a rider is limited.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RiderLimit {
    /// No cost and no limit: on every attack whose outcome triggers it.
    Free,
    /// Once a turn at most, and no slot.
    OncePerTurn,
    /// Spends a spell slot.
    Slot,
}

fn limit_of(rider: &RiderShape) -> RiderLimit {
    if rider.costs.contains(&Cost::SpellSlot) {
        RiderLimit::Slot
    } else if once_a_turn(rider) {
        RiderLimit::OncePerTurn
    } else {
        RiderLimit::Free
    }
}

/// Whether `rider` applies at most once a turn: a once-per-turn limit, or a Bonus Action
/// cost.
fn once_a_turn(rider: &RiderShape) -> bool {
    rider.limit == Some(Limit::OncePerTurn) || rider.costs.contains(&Cost::BonusAction)
}

/// Whether a roll with outcome `outcome` triggers `rider`.
fn triggers(rider: &RiderShape, outcome: Outcome) -> bool {
    match rider.on {
        Stage::AttackMiss => outcome == Outcome::Miss,
        Stage::AttackHit => outcome != Outcome::Miss,
        Stage::AttackCrit => outcome == Outcome::Crit,
    }
}

/// A damage term's mean, and never less than nothing.
fn mean(damage: &Pmf) -> f64 {
    let mean = damage.mean();
    if mean > 0.0 { mean } else { 0.0 }
}

/// Damage by outcome, by [`Outcome::index`].
fn by_outcome(damage: &OutcomeDamage) -> [&Pmf; 3] {
    [&damage.miss, &damage.hit, &damage.crit]
}

/// The largest of `values`, or 0 if there are none.
fn largest(values: impl IntoIterator<Item = f64>) -> f64 {
    values
        .into_iter()
        .fold(0.0, |most, value| if value > most { value } else { most })
}

/// The smaller of two figures.
fn smaller(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// Fills `uses` from the most valuable item down, each item `(value, available)`: the
/// fractional knapsack where every item weighs one use.
fn knapsack(mut items: Vec<(f64, f64)>, uses: f64) -> f64 {
    items.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut left = uses;
    let mut total = 0.0;
    for (value, available) in items {
        let taken = smaller(left, available);
        if taken <= 0.0 {
            break;
        }
        total += value * taken;
        left -= taken;
    }
    total
}

impl<'k> Relaxed<'k> {
    fn new(kit: &'k CombatKit, day: &AdventuringDayModel) -> Relaxed<'k> {
        let shape = &kit.shape;
        let params = &kit.params;
        let modes = if shape.rows.iter().any(|row| row.hit_grants_advantage) {
            vec![params.roll_mode(false), params.roll_mode(true)]
        } else {
            vec![params.roll_mode(false)]
        };
        let offers_bonus = shape
            .rows
            .iter()
            .any(|row| row.source == AttackSource::BonusActionAfterCrit);
        let refills = match shape.slots.refresh {
            Refresh::ShortRest => day
                .short_rests_after()
                .iter()
                .filter(|after| after.get() < day.encounters().get())
                .count(),
            Refresh::LongRest => 0,
        };
        let fills = f64::from(u32::try_from(refills + 1).unwrap_or(u32::MAX));
        Relaxed {
            kit,
            rounds: f64::from(day.rounds().get()),
            modes,
            attacks_per_turn: f64::from(shape.attacks_per_action)
                + f64::from(u8::from(offers_bonus)),
            slots: shape
                .slots
                .per_level
                .iter()
                .map(|&n| f64::from(n) * fills)
                .collect(),
        }
    }

    /// Each outcome's odds for row `row` at `ac` in each roll mode, by
    /// [`Outcome::index`].
    fn odds(&self, row: usize, ac: i32) -> Vec<[f64; 3]> {
        let params = &self.kit.params.rows[row];
        self.modes
            .iter()
            .map(|&mode| {
                let OutcomeOdds { miss, hit, crit } = AttackRoll {
                    bonus: params.to_hit,
                    ac,
                    crit_on: params.crit_on,
                    mode,
                }
                .odds();
                [miss, hit, crit]
            })
            .collect()
    }

    /// The riders limited as `limit` that some row's rolls can trigger, by index. A rider
    /// no row carries is never applied, such as one whose Ruling option is not active (an
    /// encoding writes a rider per option, #170), so it adds nothing to the bound.
    fn riders_of(&self, limit: RiderLimit) -> Vec<usize> {
        let riders = &self.kit.shape.riders;
        (0..riders.len())
            .filter(|&i| limit_of(&riders[i]) == limit)
            .filter(|&i| self.rows_triggering(i).next().is_some())
            .collect()
    }

    /// The mean damage rider `rider` adds to outcome `outcome` at level index `level` (0
    /// for no slot), or 0 if it has no entry there.
    fn rider_mean(&self, rider: usize, level: usize, outcome: Outcome) -> f64 {
        self.kit.params.riders[rider]
            .by_level
            .get(level)
            .map_or(0.0, |damage| mean(by_outcome(damage)[outcome.index()]))
    }

    /// Whether row `row`'s rolls can trigger rider `rider`.
    fn row_carries(&self, row: usize, rider: usize) -> bool {
        self.kit.shape.rows[row]
            .riders
            .iter()
            .any(|&r| usize::from(r) == rider)
    }

    /// The rows whose rolls can trigger rider `rider`.
    fn rows_triggering(&self, rider: usize) -> impl Iterator<Item = usize> + '_ {
        (0..self.kit.shape.rows.len()).filter(move |&row| self.row_carries(row, rider))
    }

    /// The most rider `rider` deals on one attack at `ac`, spending a slot of level index
    /// `level` (0 for none): its expected damage over the triggering outcomes, at the best
    /// row and roll mode.
    fn rider_per_attack(&self, rider: usize, level: usize, ac: i32) -> f64 {
        let shape = &self.kit.shape.riders[rider];
        largest(self.rows_triggering(rider).flat_map(|row| {
            self.odds(row, ac).into_iter().map(|odds| {
                Outcome::ALL
                    .into_iter()
                    .filter(|&o| triggers(shape, o))
                    .map(|o| odds[o.index()] * self.rider_mean(rider, level, o))
                    .sum::<f64>()
            })
        }))
    }

    /// The most rider `rider` deals on one application at level index `level`: its
    /// largest mean over the outcomes that trigger it.
    fn rider_per_use(&self, rider: usize, level: usize) -> f64 {
        let shape = &self.kit.shape.riders[rider];
        largest(
            Outcome::ALL
                .into_iter()
                .filter(|&o| triggers(shape, o))
                .map(|o| self.rider_mean(rider, level, o)),
        )
    }

    /// The bound on DPR at `ac`.
    fn dpr(&self, ac: i32) -> f64 {
        let per_turn = self.attacks(ac) + self.once_per_turn(ac);
        (per_turn * self.rounds + self.slot_riders(ac)) / self.rounds
    }

    /// The most a turn's attacks deal at `ac`, with the riders that cost nothing and have
    /// no limit.
    fn attacks(&self, ac: i32) -> f64 {
        let shape = &self.kit.shape;
        let params = &self.kit.params;
        let free = self.riders_of(RiderLimit::Free);
        let value = |row: usize| {
            let dealt = [
                &params.rows[row].miss,
                &params.rows[row].hit,
                &params.rows[row].crit,
            ];
            largest(self.odds(row, ac).into_iter().map(|odds| {
                Outcome::ALL
                    .into_iter()
                    .map(|o| {
                        let riders: f64 = free
                            .iter()
                            .filter(|&&i| triggers(&shape.riders[i], o) && self.row_carries(row, i))
                            .map(|&i| self.rider_mean(i, 0, o))
                            .sum();
                        odds[o.index()] * (mean(dealt[o.index()]) + riders)
                    })
                    .sum::<f64>()
            }))
        };
        let of_source = |source: AttackSource| {
            largest(
                (0..shape.rows.len())
                    .filter(|&row| shape.rows[row].source == source)
                    .map(value),
            )
        };
        let crit_offer = largest(
            (0..shape.rows.len())
                .filter(|&row| {
                    shape.rows[row].source == AttackSource::AttackAction
                        && shape.rows[row].crit_offers.is_some()
                })
                .flat_map(|row| {
                    (self.odds(row, ac).into_iter()).map(|odds| odds[Outcome::Crit.index()])
                }),
        );
        let action_attacks = f64::from(shape.attacks_per_action);
        let offered = smaller(1.0, action_attacks * crit_offer);
        action_attacks * of_source(AttackSource::AttackAction)
            + offered * of_source(AttackSource::BonusActionAfterCrit)
    }

    /// The most the riders limited to once a turn, with no slot, add to a turn at `ac`.
    fn once_per_turn(&self, ac: i32) -> f64 {
        self.riders_of(RiderLimit::OncePerTurn)
            .into_iter()
            .map(|i| {
                smaller(
                    self.attacks_per_turn * self.rider_per_attack(i, 0, ac),
                    self.rider_per_use(i, 0),
                )
            })
            .sum()
    }

    /// The most the riders that spend slots add over the horizon at `ac`: the least of the
    /// module doc's three bounds.
    fn slot_riders(&self, ac: i32) -> f64 {
        let riders = self.riders_of(RiderLimit::Slot);
        if riders.is_empty() {
            return 0.0;
        }
        let levels: Vec<usize> = (0..self.slots.len())
            .filter(|&l| self.slots[l] > 0.0)
            .collect();
        let uses = self.slot_uses(&riders);
        let every_attack: f64 = riders
            .iter()
            .map(|&i| largest(levels.iter().map(|&l| self.rider_per_attack(i, l, ac))))
            .sum::<f64>()
            * self.attacks_per_turn
            * self.rounds;
        smaller(
            smaller(
                self.fill_by_level(&riders, &levels, uses),
                self.fill_by_outcome(&riders, &levels, uses, ac),
            ),
            every_attack,
        )
    }

    /// The most slot uses over the horizon: the spend cap a turn, or fewer if the slot
    /// riders a turn allows are fewer, times the rounds.
    fn slot_uses(&self, riders: &[usize]) -> f64 {
        let per_turn: f64 = riders
            .iter()
            .map(|&i| {
                if once_a_turn(&self.kit.shape.riders[i]) {
                    1.0
                } else {
                    self.attacks_per_turn
                }
            })
            .sum();
        let cap = f64::from(self.kit.shape.slots.spend_cap_per_turn);
        smaller(cap, per_turn) * self.rounds
    }

    /// `uses` slot uses, each at its level's best damage on any outcome, from the highest
    /// value down, as many of a level as there are slots of it.
    fn fill_by_level(&self, riders: &[usize], levels: &[usize], uses: f64) -> f64 {
        let items = levels
            .iter()
            .map(|&l| {
                let value = largest(riders.iter().map(|&i| self.rider_per_use(i, l)));
                (value, self.slots[l])
            })
            .collect();
        knapsack(items, uses)
    }

    /// `uses` slot uses, each at its outcome's best damage on any level with slots, from
    /// the highest value down, each outcome as often as the attacks over the horizon
    /// expect it at `ac`.
    fn fill_by_outcome(&self, riders: &[usize], levels: &[usize], uses: f64, ac: i32) -> f64 {
        let attacks = self.attacks_per_turn * self.rounds;
        let items = Outcome::ALL
            .into_iter()
            .map(|o| {
                let value = largest(
                    riders
                        .iter()
                        .filter(|&&i| triggers(&self.kit.shape.riders[i], o))
                        .flat_map(|&i| levels.iter().map(move |&l| self.rider_mean(i, l, o))),
                );
                let odds = largest(
                    riders
                        .iter()
                        .flat_map(|&i| self.rows_triggering(i))
                        .flat_map(|row| {
                            self.odds(row, ac)
                                .into_iter()
                                .map(move |odds| odds[o.index()])
                        }),
                );
                (value, attacks * odds)
            })
            .collect();
        knapsack(items, uses)
    }
}
