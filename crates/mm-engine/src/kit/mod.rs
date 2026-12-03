//! A Combat Kit: a Build compiled for evaluation, split into Kit Shape and Kit Params,
//! with Kit Labels beside them (ADR-0047).
//!
//! - [`shape`]: the [`KitShape`], what decides which turn states exist and which steps are
//!   legal, and its `ShapeKey`.
//! - [`params`]: the [`KitParams`], the numbers evaluated over a shape, and its `ParamsFp`.
//! - [`compile`](mod@compile): compiling a Build into a kit, reading the Rulings through
//!   a recorder (ADR-0052).

mod compile;
mod params;
mod shape;

use mm_core::effect::PartialRead;
use mm_core::{AdvantageState, FpHasher, Resistance, RulingSet};

pub use compile::{CompileError, compile};
pub use params::{KitParams, OutcomeDamage, RiderParams, RowParams};
pub use shape::{AttackSource, Horizons, KitShape, RiderShape, RowShape, SlotShape};

/// A Build compiled for evaluation: its structure and its numbers, with names to show
/// them by.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatKit {
    pub shape: KitShape,
    pub params: KitParams,
    pub labels: KitLabels,
}

/// What to call the rows and riders of a [`KitShape`] when showing a Turn Plan, and the
/// Partial encodings to name beside its results. Neither fingerprint covers them: they
/// change no result (ADR-0047 amendment).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KitLabels {
    /// One per row of the shape: how its attack is made.
    pub rows: Vec<String>,
    /// One per rider of the shape: the feature that grants it.
    pub riders: Vec<String>,
    /// Each Partial encoding the Build read whose unmodelled features it has, in Content ID
    /// order.
    pub partial: Vec<PartialRead>,
}

impl KitLabels {
    /// The name of row `row`, or its index if it has none.
    pub fn row(&self, row: u8) -> String {
        self.rows
            .get(usize::from(row))
            .cloned()
            .unwrap_or_else(|| format!("row {row}"))
    }

    /// The name of rider `rider`, or its index if it has none.
    pub fn rider(&self, rider: u8) -> String {
        self.riders
            .get(usize::from(rider))
            .cloned()
            .unwrap_or_else(|| format!("rider {rider}"))
    }
}

impl CombatKit {
    /// This kit with its shape supporting `horizons` in place of its own: the same Kit
    /// Params and Kit Labels, and a `ShapeKey` that covers the new horizons.
    #[must_use]
    pub fn with_horizons(&self, horizons: Horizons) -> CombatKit {
        CombatKit {
            shape: KitShape {
                horizons,
                ..self.shape.clone()
            },
            ..self.clone()
        }
    }

    /// This kit at the Encounter grid point of `advantage` and `resistance`: the same Kit
    /// Shape and Kit Labels, and its Kit Params there ([`KitParams::at`]).
    ///
    /// # Panics
    /// If this kit's params are resisted and `resistance` is off.
    #[must_use]
    pub fn at(&self, advantage: AdvantageState, resistance: Resistance) -> CombatKit {
        CombatKit {
            shape: self.shape.clone(),
            params: self.params.at(advantage, resistance),
            labels: self.labels.clone(),
        }
    }

    /// Every Ruling the kit read, shape and params together, each with its option.
    pub fn rulings_read(&self) -> RulingSet {
        let both = self
            .shape
            .rulings
            .chosen
            .iter()
            .chain(&self.params.rulings.chosen);
        RulingSet {
            chosen: both
                .map(|(id, option)| (id.clone(), option.clone()))
                .collect(),
        }
    }
}

/// Hashes the Rulings read, in id order, each with its option.
fn hash_rulings(h: &mut FpHasher, rulings: &RulingSet) {
    h.u64(rulings.chosen.len() as u64);
    for (id, option) in &rulings.chosen {
        h.str(id.as_str()).str(option.as_str());
    }
}
