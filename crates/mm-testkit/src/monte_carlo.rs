//! The Monte Carlo oracle (ADR-0056): sampled days of combat, the differential reference
//! for the moments `evaluate` gives on each engine, the interpreter and the Tape.
//!
//! It walks the public [`turn`](mm_engine::turn) state machine under the Policy the
//! interpreter recorded ([`Exploration::policy`]), and shares none of the interpreter's
//! code: it rolls d20s and damage itself, crosses the day's boundaries with its own
//! [`day::after`](crate::day::after), and sums each day's damage in integers. The
//! generator is the in-tree [`SplitMix64`], so a seed fixes the result.

use mm_core::{AdvantageState, AdventuringDayModel};
use mm_dice::{Pmf, RollMode};
use mm_engine::turn::{self, Outcome, Step, TurnState};
use mm_engine::{CombatKit, Exploration, OutcomeDamage, RowParams};

use crate::day;

/// Vigna's `SplitMix64` (`splitmix64.c`, public domain): a 64-bit state stepped by a
/// constant, then mixed.
#[derive(Debug, Clone)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number from `0..n`, by the high half of a 64 × 32-bit product. Its bias, under
    /// `n` in 2⁶⁴, is far below what any sample here can see.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the high half of a 64 × 32-bit product is under n, so it fits a u32"
    )]
    pub fn below(&mut self, n: u32) -> u32 {
        ((u128::from(self.next_u64()) * u128::from(n)) >> 64) as u32
    }

    /// A number in `[0, 1)` with 53 random bits.
    #[expect(
        clippy::cast_precision_loss,
        reason = "53 bits fit an f64's significand, so the cast is exact"
    )]
    pub fn unit(&mut self) -> f64 {
        // The top 53 bits over 2⁵³: exact, as dividing by a power of two is.
        (self.next_u64() >> 11) as f64 / 9_007_199_254_740_992.0
    }
}

/// What the sampled days of one kit at one AC give: the mean and standard deviation of a
/// day's total damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Summary {
    /// The days sampled.
    pub samples: u32,
    pub mean: f64,
    /// The sample standard deviation, with Bessel's correction.
    pub sd: f64,
}

/// Samples `samples` days of `kit` over `day` against AC `ac`, from `seed`, playing each
/// decision as `exploration`'s Policy does at that AC.
///
/// # Panics
/// If `samples` is under 2, if the Policy has no step at a state the walk reaches, if a
/// step it takes is illegal, or if the sums outgrow what an f64 holds exactly.
pub fn sample(
    kit: &CombatKit,
    day: &AdventuringDayModel,
    exploration: &Exploration,
    ac: i32,
    samples: u32,
    seed: u64,
) -> Summary {
    assert!(samples >= 2, "a standard deviation needs two samples");
    let walk = Walk {
        kit,
        day,
        exploration,
        ac,
        rows: kit.params.rows.iter().map(RowDraws::new).collect(),
        riders: kit
            .params
            .riders
            .iter()
            .map(|rider| rider.by_level.iter().map(RowDraws::from_rider).collect())
            .collect(),
    };
    let mut rng = SplitMix64::new(seed);
    let (mut sum, mut sum_sq) = (0_i128, 0_i128);
    for _ in 0..samples {
        let total = i128::from(walk.day_total(&mut rng));
        sum += total;
        sum_sq += total * total;
    }
    let n = i128::from(samples);
    // n·Σx² − (Σx)², exact in integers: n(n − 1) times the sample variance.
    let spread = n * sum_sq - sum * sum;
    let mean = as_exact_f64(sum) / as_exact_f64(n);
    let variance = as_exact_f64(spread) / as_exact_f64(n * (n - 1));
    Summary {
        samples,
        mean,
        sd: variance.sqrt(),
    }
}

/// `x` as an f64, which holds it exactly.
///
/// # Panics
/// If `x` is 2⁵³ or more in size, past what an f64 holds exactly.
#[expect(
    clippy::cast_precision_loss,
    reason = "the assert keeps x within an f64's 53-bit significand, so the cast is exact"
)]
fn as_exact_f64(x: i128) -> f64 {
    assert!(x.abs() < 1 << 53, "{x} is past what an f64 holds exactly");
    x as f64
}

/// One kit's days at one AC.
struct Walk<'a> {
    kit: &'a CombatKit,
    day: &'a AdventuringDayModel,
    exploration: &'a Exploration,
    ac: i32,
    /// Per row, its damage by outcome.
    rows: Vec<RowDraws>,
    /// Per rider and slot level (as in `RiderParams::by_level`), its damage by outcome.
    riders: Vec<Vec<RowDraws>>,
}

impl Walk<'_> {
    /// One day's total damage.
    fn day_total(&self, rng: &mut SplitMix64) -> i64 {
        let shape = &self.kit.shape;
        let mut total = 0;
        let mut at = Some((0, TurnState::start(shape)));
        while let Some((round, start)) = at {
            let mut state = start;
            while !state.ended() {
                let step = if let Some(row) = state.pending_roll() {
                    let row = usize::from(row);
                    let mode = combined(self.kit.params.advantage, state.has_advantage());
                    let outcome = roll(&self.kit.params.rows[row], self.ac, mode, rng);
                    total += i64::from(self.rows[row].draw(outcome, rng));
                    Step::Roll(outcome)
                } else {
                    let step = self
                        .exploration
                        .policy(round, state, self.ac)
                        .unwrap_or_else(|| {
                            panic!("round {round}: the Policy has no step at {state:?}")
                        });
                    if let Step::Rider { rider, slot } = step {
                        let (_, outcome) = state.resolved().expect("a rider follows a roll");
                        let level = slot.map_or(0, |level| usize::from(level) - 1);
                        total +=
                            i64::from(self.riders[usize::from(rider)][level].draw(outcome, rng));
                    }
                    step
                };
                state = turn::apply(shape, state, step).unwrap_or_else(|reason| {
                    panic!("round {round}: {step:?} from {state:?} is illegal: {reason}")
                });
            }
            at = day::after(shape, self.day, round, state);
        }
        total
    }
}

/// How many d20s an attack rolls, and which it keeps: the grid point's advantage state with
/// the advantage a hit has granted, if any. One of each cancels, however many sources of
/// either there are.
fn combined(baseline: AdvantageState, granted: bool) -> RollMode {
    let advantage = granted || baseline == AdvantageState::Advantage;
    let disadvantage = baseline == AdvantageState::Disadvantage;
    match (advantage, disadvantage) {
        (true, false) => RollMode::Advantage,
        (false, true) => RollMode::Disadvantage,
        (true, true) | (false, false) => RollMode::Normal,
    }
}

/// Rolls the d20 for an attack with `row` against `ac` in `mode`, keeping the higher of two
/// with advantage and the lower with disadvantage: a natural 1 misses, a natural 20 or one
/// at or above the crit threshold crits, and otherwise the roll hits if it and the bonus
/// reach the AC.
fn roll(row: &RowParams, ac: i32, mode: RollMode, rng: &mut SplitMix64) -> Outcome {
    let mut d20 = || i32::try_from(rng.below(20)).expect("a face fits an i32") + 1;
    let first = d20();
    let natural = match mode {
        RollMode::Normal => first,
        RollMode::Advantage => first.max(d20()),
        RollMode::Disadvantage => first.min(d20()),
    };
    if natural == 1 {
        Outcome::Miss
    } else if natural == 20 || natural >= row.crit_on {
        Outcome::Crit
    } else if natural + row.to_hit >= ac {
        Outcome::Hit
    } else {
        Outcome::Miss
    }
}

/// Damage by outcome, in `Outcome::ALL` order, ready to draw from.
struct RowDraws([Draw; 3]);

impl RowDraws {
    fn new(row: &RowParams) -> RowDraws {
        RowDraws([&row.miss, &row.hit, &row.crit].map(Draw::new))
    }

    fn from_rider(damage: &OutcomeDamage) -> RowDraws {
        RowDraws([&damage.miss, &damage.hit, &damage.crit].map(Draw::new))
    }

    fn draw(&self, outcome: Outcome, rng: &mut SplitMix64) -> i32 {
        let i = match outcome {
            Outcome::Miss => 0,
            Outcome::Hit => 1,
            Outcome::Crit => 2,
        };
        self.0[i].draw(rng)
    }
}

/// A Damage Distribution as its values with their cumulative probabilities, drawn from by
/// inverting the cumulative distribution.
struct Draw {
    values: Vec<i32>,
    cumulative: Vec<f64>,
}

impl Draw {
    fn new(dist: &Pmf) -> Draw {
        let (low, high) = dist.support();
        let mut values = Vec::new();
        let mut cumulative = Vec::new();
        let mut so_far = 0.0;
        for value in low..=high {
            let p = dist.prob(value);
            if p > 0.0 {
                so_far += p;
                values.push(value);
                cumulative.push(so_far);
            }
        }
        assert!(!values.is_empty(), "a Damage Distribution has a value");
        Draw { values, cumulative }
    }

    fn draw(&self, rng: &mut SplitMix64) -> i32 {
        let u = rng.unit();
        let i = self.cumulative.partition_point(|&c| c <= u);
        // The masses may sum a rounding short of 1; a draw past them takes the last value.
        self.values[i.min(self.values.len() - 1)]
    }
}
