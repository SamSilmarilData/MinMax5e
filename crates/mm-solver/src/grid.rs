//! The Encounter grid of a Query (GLOSSARY.md, **Encounter grid**; ADR-0053), and figures
//! over it.
//!
//! A grid point is a horizon, an advantage state, a target resistance and a target AC. The
//! horizons are the roots of the Tape every kit of the Query is traced with: `compile`'s
//! default horizons grown to cover the Query's Assumption Set
//! ([`Horizons::covering`]), so Nova over each round count up to the longer of the default
//! Nova horizon and the Query's, then the Query's Adventuring Day Model unless it is one of
//! those. The ACs are the 16 Lanes. The Query's own grid point is its mode's horizon, its
//! advantage state and resistance, and its target AC.

use mm_core::query::Mode;
use mm_core::{AdvantageState, AdventuringDayModel, Query, Resistance};
use mm_dice::{AcLanes, LANE_ACS, LANES};
use mm_engine::Horizons;
use serde::{Deserialize, Serialize};

/// Every advantage state of the grid, in its order.
pub const ADVANTAGES: [AdvantageState; 3] = [
    AdvantageState::Disadvantage,
    AdvantageState::Normal,
    AdvantageState::Advantage,
];

/// Every target resistance of the grid, in its order.
pub const RESISTANCES: [Resistance; 2] = [Resistance::Off, Resistance::On];

/// A Query's Encounter grid: its horizons, by their days, beside the advantage states, the
/// resistances and the Lanes every grid has.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    horizons: Horizons,
    days: Vec<AdventuringDayModel>,
}

/// One point of a [`Grid`]: `horizon` indexes its [`Grid::days`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPoint {
    pub horizon: usize,
    pub advantage: AdvantageState,
    pub resistance: Resistance,
    pub ac: i32,
}

/// A figure at every point of a [`Grid`], such as a kit's E or its bound. The 16 Lanes of
/// each horizon, advantage state and resistance are side by side, in increasing AC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridValues(Vec<f64>);

impl Grid {
    /// `query`'s Encounter grid (the module doc).
    pub fn of(query: &Query) -> Grid {
        let horizons = Horizons::default().covering(&query.assumptions);
        let days = horizons.days();
        Grid { horizons, days }
    }

    /// The horizons a kit is traced with to cover the grid's.
    pub fn horizons(&self) -> &Horizons {
        &self.horizons
    }

    /// The grid's horizons, each as a day, in [`Horizons::days`] order.
    pub fn days(&self) -> &[AdventuringDayModel] {
        &self.days
    }

    /// How many points the grid has.
    pub fn len(&self) -> usize {
        self.days.len() * ADVANTAGES.len() * RESISTANCES.len() * LANES
    }

    /// Whether the grid has no points: never, as it has a horizon.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `query`'s own grid point (the module doc).
    ///
    /// # Panics
    /// If `query` is not one this grid is [`Grid::of`].
    pub fn point_of(&self, query: &Query) -> GridPoint {
        let day = match query.mode {
            Mode::Nova => AdventuringDayModel::nova(query.assumptions.nova_rounds),
            Mode::Sustained => query.assumptions.adventuring_day.clone(),
        };
        let horizon = self
            .days
            .iter()
            .position(|d| *d == day)
            .expect("the grid covers the Query's horizon");
        GridPoint {
            horizon,
            advantage: query.advantage,
            resistance: query.resistance,
            ac: query.assumptions.encounter_profile.target_ac,
        }
    }

    /// Every point of the grid, in [`GridValues`]' order.
    pub fn points(&self) -> impl Iterator<Item = GridPoint> + '_ {
        ADVANTAGES.into_iter().flat_map(move |advantage| {
            RESISTANCES.into_iter().flat_map(move |resistance| {
                (0..self.days.len()).flat_map(move |horizon| {
                    LANE_ACS.map(move |ac| GridPoint {
                        horizon,
                        advantage,
                        resistance,
                        ac,
                    })
                })
            })
        })
    }

    /// The figures `per_slice` gives: for each advantage state and resistance, one
    /// `AcLanes` per horizon, in [`Grid::days`] order.
    ///
    /// # Panics
    /// If `per_slice` gives other than one `AcLanes` per horizon.
    pub fn values(
        &self,
        mut per_slice: impl FnMut(AdvantageState, Resistance) -> Vec<AcLanes<f64>>,
    ) -> GridValues {
        let mut values = Vec::with_capacity(self.len());
        for advantage in ADVANTAGES {
            for resistance in RESISTANCES {
                let by_horizon = per_slice(advantage, resistance);
                assert_eq!(by_horizon.len(), self.days.len(), "one AcLanes per horizon");
                for lanes in by_horizon {
                    values.extend(lanes.iter().map(|(_, &value)| value));
                }
            }
        }
        GridValues(values)
    }

    /// `value` at every point: with −∞, the hint of a Job given no incumbents.
    pub fn filled(&self, value: f64) -> GridValues {
        GridValues(vec![value; self.len()])
    }

    /// Where the Lanes of `point`'s horizon, advantage state and resistance start in a
    /// [`GridValues`].
    fn slice_start(&self, point: GridPoint) -> usize {
        let advantage = ADVANTAGES
            .iter()
            .position(|&a| a == point.advantage)
            .expect("every advantage state is on the grid");
        let resistance = RESISTANCES
            .iter()
            .position(|&r| r == point.resistance)
            .expect("every resistance is on the grid");
        ((advantage * RESISTANCES.len() + resistance) * self.days.len() + point.horizon) * LANES
    }
}

impl GridValues {
    /// The figure at `point` of `grid`.
    ///
    /// # Panics
    /// If `point` is not on `grid`.
    pub fn at(&self, grid: &Grid, point: GridPoint) -> f64 {
        self.lanes(grid, point)[lane(point.ac)]
    }

    /// The figures at the 16 Lanes that share `point`'s horizon, advantage state and
    /// resistance, in increasing AC: a row across AC 10–25.
    ///
    /// # Panics
    /// If `point` is not on `grid`.
    pub fn lanes(&self, grid: &Grid, point: GridPoint) -> &[f64] {
        assert!(point.horizon < grid.days.len(), "a horizon of the grid");
        let start = grid.slice_start(point);
        &self.0[start..start + LANES]
    }

    /// The figure at index `i` in [`Grid::points`] order.
    pub(crate) fn get(&self, i: usize) -> f64 {
        self.0[i]
    }

    /// Every figure, in [`Grid::points`] order.
    pub fn iter(&self) -> impl Iterator<Item = f64> + '_ {
        self.0.iter().copied()
    }

    /// The figure at each point from `value`, which is given each point's index in
    /// [`Grid::points`] order.
    pub(crate) fn from_index(len: usize, value: impl FnMut(usize) -> f64) -> GridValues {
        GridValues((0..len).map(value).collect())
    }
}

/// The index of `ac`'s Lane.
///
/// # Panics
/// If `ac` has no Lane.
fn lane(ac: i32) -> usize {
    assert!(LANE_ACS.contains(&ac), "AC {ac} has a Lane");
    usize::try_from(ac - LANE_ACS.start()).expect("a Lane index")
}
