//! The Kit Params: the numbers evaluated over a Kit Shape, and their `ParamsFp`.
//!
//! # The Encounter grid point
//!
//! Kit Params also carry the rest of the Encounter grid point besides the AC, which the
//! Lanes cover: the advantage state and the target's resistance (spec #89, S4). Neither
//! changes which turn states exist or which steps are legal, so one Tape serves every
//! grid point of a shape. [`compile`](crate::compile) gives params at no advantage and
//! no resistance; [`KitParams::at`] moves them to another point.
//!
//! - **Advantage** is the baseline of every attack roll, combined with the advantage a hit
//!   grants on the next roll ([`KitParams::roll_mode`]). Under the 2024 rules, a roll
//!   with both advantage and disadvantage has neither, however many sources of each it
//!   has; so a granted advantage cancels a disadvantage baseline and adds nothing to an
//!   advantage one.
//! - **Resistance** halves damage, rounding down. The rules halve the damage one attack
//!   deals of a type, after every modifier; here each damage term of the params (a row's
//!   damage on an outcome, a rider's damage on an outcome at a slot level) is halved on
//!   its own ([`Pmf::halved`]). Where the rules would add two terms before halving (a
//!   rider of the weapon's damage type), that rounds down once per term instead of once:
//!   it deals a point less when both totals are odd, and never more. So each extra term
//!   costs at most one point, and on average half the chance that both are odd
//!   (`halving_two_terms_apart_loses_at_most_a_point_to_halving_their_sum` in
//!   `crates/mm-dice/tests/pmf.rs`). Each term stays a Damage Distribution the Tape's
//!   algebras read as before, which is what lets the Tape stay one per shape.

use mm_core::{AdvantageState, Fp, FpHasher, Resistance, RulingSet};
use mm_dice::{Pmf, RollMode};

use super::hash_rulings;

/// The numbers evaluated over a Kit Shape: one entry per row of the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct KitParams {
    pub rows: Vec<RowParams>,
    /// One entry per rider of the shape.
    pub riders: Vec<RiderParams>,
    /// The Rulings read while working out the numbers, each with the option it had.
    pub rulings: RulingSet,
    /// The advantage state every attack roll starts from (the module doc's "The
    /// Encounter grid point").
    pub advantage: AdvantageState,
    /// Whether the target resists the damage: if on, every damage term above is already
    /// halved.
    pub resistance: Resistance,
}

/// One attack row's numbers (ADR-0047): the roll, and each outcome's Damage Distribution.
/// The backward pass reads their moments; the forward pass, the distributions themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct RowParams {
    pub to_hit: i32,
    /// The lowest natural roll that crits.
    pub crit_on: i32,
    /// The damage of a miss, such as Graze damage.
    pub miss: Pmf,
    /// The damage of a hit that is not a crit.
    pub hit: Pmf,
    /// The damage of a crit.
    pub crit: Pmf,
}

/// The damage one rider of the shape adds.
#[derive(Debug, Clone, PartialEq)]
pub struct RiderParams {
    /// Entry 0 for a rider that spends no spell slot; otherwise entry `level − 1` for a
    /// slot of that level, one per level the kit's slots have.
    pub by_level: Vec<OutcomeDamage>,
}

/// Damage by the outcome of the roll it is applied to.
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeDamage {
    pub miss: Pmf,
    pub hit: Pmf,
    pub crit: Pmf,
}

impl KitParams {
    /// These params at the Encounter grid point of `advantage` and `resistance`: the same
    /// numbers, each damage term halved if resistance comes on (the module doc's "The
    /// Encounter grid point").
    ///
    /// # Panics
    /// If these params are resisted and `resistance` is off: halving cannot be undone.
    #[must_use]
    pub fn at(&self, advantage: AdvantageState, resistance: Resistance) -> KitParams {
        let halve = match (self.resistance, resistance) {
            (Resistance::Off, Resistance::Off) | (Resistance::On, Resistance::On) => false,
            (Resistance::Off, Resistance::On) => true,
            (Resistance::On, Resistance::Off) => {
                panic!("resisted Kit Params cannot be moved to no resistance")
            }
        };
        let term = |pmf: &Pmf| if halve { pmf.halved() } else { pmf.clone() };
        let outcomes = |damage: &OutcomeDamage| OutcomeDamage {
            miss: term(&damage.miss),
            hit: term(&damage.hit),
            crit: term(&damage.crit),
        };
        KitParams {
            rows: self
                .rows
                .iter()
                .map(|row| RowParams {
                    miss: term(&row.miss),
                    hit: term(&row.hit),
                    crit: term(&row.crit),
                    ..row.clone()
                })
                .collect(),
            riders: self
                .riders
                .iter()
                .map(|rider| RiderParams {
                    by_level: rider.by_level.iter().map(outcomes).collect(),
                })
                .collect(),
            rulings: self.rulings.clone(),
            advantage,
            resistance,
        }
    }

    /// The roll mode of an attack roll at these params' advantage state, given whether a
    /// hit has granted advantage on it: advantage and disadvantage together cancel.
    pub fn roll_mode(&self, granted: bool) -> RollMode {
        match (self.advantage, granted) {
            (AdvantageState::Advantage, _) | (AdvantageState::Normal, true) => RollMode::Advantage,
            (AdvantageState::Normal, false) | (AdvantageState::Disadvantage, true) => {
                RollMode::Normal
            }
            (AdvantageState::Disadvantage, false) => RollMode::Disadvantage,
        }
    }

    /// The `ParamsFp`: a fingerprint of every number in the params, floats by their bits,
    /// and of the Rulings they read. Equal params give equal fingerprints: each damage term
    /// enters as its support and the mass at every total in it.
    pub fn fp(&self) -> Fp {
        let mut h = FpHasher::new("mm-engine/ParamsFp/6");
        hash_rulings(&mut h, &self.rulings);
        h.str(match self.advantage {
            AdvantageState::Disadvantage => "disadvantage",
            AdvantageState::Normal => "normal",
            AdvantageState::Advantage => "advantage",
        })
        .str(match self.resistance {
            Resistance::Off => "no-resistance",
            Resistance::On => "resistance",
        });
        h.u64(self.rows.len() as u64);
        for row in &self.rows {
            h.i64(row.to_hit.into()).i64(row.crit_on.into());
            for damage in [&row.miss, &row.hit, &row.crit] {
                hash_pmf(&mut h, damage);
            }
        }
        h.u64(self.riders.len() as u64);
        for rider in &self.riders {
            h.u64(rider.by_level.len() as u64);
            for damage in &rider.by_level {
                for pmf in [&damage.miss, &damage.hit, &damage.crit] {
                    hash_pmf(&mut h, pmf);
                }
            }
        }
        h.finish()
    }
}

/// Hashes a damage term: its support and the mass at every total in it.
fn hash_pmf(h: &mut FpHasher, damage: &Pmf) {
    let (lo, hi) = damage.support();
    h.i64(lo.into()).i64(hi.into());
    for total in lo..=hi {
        h.u64(damage.prob(total).to_bits());
    }
}
