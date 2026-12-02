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
//!
//! A [`GridPoint`] is made only by its grid, and knows where its Lanes start in the grid's
//! [`GridValues`], so a figure is read by the point alone.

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
/// resistances and the Lanes every grid has; and the Query's own point of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grid {
    horizons: Horizons,
    days: Vec<AdventuringDayModel>,
    query: GridPoint,
}

/// One point of a [`Grid`], made only by its grid ([`Grid::points`],
/// [`Grid::query_point`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridPoint {
    horizon: usize,
    advantage: AdvantageState,
    resistance: Resistance,
    ac: i32,
    /// Where the Lanes of its horizon, advantage state and resistance start in its grid's
    /// [`GridValues`].
    start: usize,
    /// How many points its grid has, which [`GridValues::lanes`] checks in a debug build to
    /// catch a point of another grid.
    grid_len: usize,
}

/// A figure at every point of a [`Grid`], such as a kit's E or its bound. The 16 Lanes of
/// each horizon, advantage state and resistance are side by side, in increasing AC.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GridValues(Vec<f64>);

impl Grid {
    /// `query`'s Encounter grid, with the Query's own point (the module doc).
    ///
    /// # Panics
    /// If the Query's horizon is not among the grid's: never, as [`Horizons::covering`]
    /// grows the horizons to cover it.
    pub fn of(query: &Query) -> Grid {
        let horizons = Horizons::default().covering(&query.assumptions);
        let days = horizons.days();
        let day = match query.mode {
            Mode::Nova => AdventuringDayModel::nova(query.assumptions.nova_rounds),
            Mode::Sustained => query.assumptions.adventuring_day.clone(),
        };
        let horizon = days
            .iter()
            .position(|d| *d == day)
            .expect("`Horizons::covering` covers the Query's horizon");
        let query = point(
            days.len(),
            horizon,
            query.advantage,
            query.resistance,
            query.assumptions.encounter_profile.target_ac,
        );
        Grid {
            horizons,
            days,
            query,
        }
    }

    /// The Query's own grid point (the module doc).
    pub fn query_point(&self) -> GridPoint {
        self.query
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

    /// Every point of the grid, in [`GridValues`]' order.
    pub fn points(&self) -> impl Iterator<Item = GridPoint> + '_ {
        let horizons = self.days.len();
        ADVANTAGES.into_iter().flat_map(move |advantage| {
            RESISTANCES.into_iter().flat_map(move |resistance| {
                (0..horizons).flat_map(move |horizon| {
                    LANE_ACS.map(move |ac| point(horizons, horizon, advantage, resistance, ac))
                })
            })
        })
    }

    /// The figures `per_slice` gives: for each advantage state and resistance, one
    /// `AcLanes` per horizon, in [`Grid::days`] order. The pair is no `Slice` type (#143):
    /// each caller hands it straight to `CombatKit::at`, which reads each half apart.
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
}

impl GridPoint {
    /// Its horizon: an index into its grid's [`Grid::days`].
    pub fn horizon(self) -> usize {
        self.horizon
    }

    pub fn advantage(self) -> AdvantageState {
        self.advantage
    }

    pub fn resistance(self) -> Resistance {
        self.resistance
    }

    /// Its target AC.
    pub fn ac(self) -> i32 {
        self.ac
    }

    /// The point of its grid at `ac`, with its horizon, advantage state and resistance.
    ///
    /// # Panics
    /// If `ac` has no Lane.
    #[must_use]
    pub fn with_ac(self, ac: i32) -> GridPoint {
        assert!(LANE_ACS.contains(&ac), "AC {ac} has a Lane");
        GridPoint { ac, ..self }
    }
}

/// The point at `horizon`, `advantage`, `resistance` and `ac` of a grid of `horizons`
/// horizons, its Lanes placed in [`Grid::points`] order: by advantage state, then
/// resistance, then horizon.
fn point(
    horizons: usize,
    horizon: usize,
    advantage: AdvantageState,
    resistance: Resistance,
    ac: i32,
) -> GridPoint {
    let advantage_ix = index_in(&ADVANTAGES, advantage);
    let resistance_ix = index_in(&RESISTANCES, resistance);
    GridPoint {
        horizon,
        advantage,
        resistance,
        ac,
        start: ((advantage_ix * RESISTANCES.len() + resistance_ix) * horizons + horizon) * LANES,
        grid_len: horizons * ADVANTAGES.len() * RESISTANCES.len() * LANES,
    }
}

/// The index of `value` in `all`, one of the grid's lists: [`ADVANTAGES`] or
/// [`RESISTANCES`], so each list's order lives in it alone.
fn index_in<T: PartialEq + Copy>(all: &[T], value: T) -> usize {
    all.iter()
        .position(|each| *each == value)
        .expect("the grid's list holds every value of its type")
}

impl GridValues {
    /// The figure at `point`, a point of the grid these values are over.
    pub fn at(&self, point: GridPoint) -> f64 {
        self.lanes(point)[lane(point.ac)]
    }

    /// The figures at the 16 Lanes that share `point`'s horizon, advantage state and
    /// resistance, in increasing AC: a row across AC 10–25. `point` is a point of the grid
    /// these values are over, which a debug build checks by the grid's size.
    pub fn lanes(&self, point: GridPoint) -> &[f64] {
        debug_assert_eq!(
            self.0.len(),
            point.grid_len,
            "a point of the grid these values are over"
        );
        &self.0[point.start..point.start + LANES]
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
