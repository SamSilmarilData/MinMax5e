//! The Kit Params: the numbers evaluated over a Kit Shape, and their `ParamsFp`.

use mm_core::{Fp, FpHasher, RulingSet};
use mm_dice::Pmf;

use super::hash_rulings;

/// The numbers evaluated over a Kit Shape: one entry per row of the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct KitParams {
    pub rows: Vec<RowParams>,
    /// One entry per rider of the shape.
    pub riders: Vec<RiderParams>,
    /// The Rulings read while working out the numbers, each with the option it had.
    pub rulings: RulingSet,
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
    /// The `ParamsFp`: a fingerprint of every number in the params, floats by their bits,
    /// and of the Rulings they read. Equal params give equal fingerprints: each damage term
    /// enters as its support and the mass at every total in it.
    pub fn fp(&self) -> Fp {
        let mut h = FpHasher::new("mm-engine/ParamsFp/5");
        hash_rulings(&mut h, &self.rulings);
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
