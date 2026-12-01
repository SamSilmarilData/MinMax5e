//! A kit's E at every point of an Encounter grid, from the engine, for the tests that hold
//! the solver to it (`bound.rs`, `pool.rs`).

use mm_engine::{CombatKit, TapeCache};
use mm_solver::{ADVANTAGES, Grid, GridPoint, RESISTANCES};

/// `kit`'s E at every point of `grid`, as `compile` gives it: at each advantage state and
/// resistance ([`CombatKit::at`]), from the backward pass on each horizon's Tape root
/// (`TapeCache::expected`), in `Grid::points` order.
pub fn e_over_grid(tapes: &mut TapeCache, kit: &CombatKit, grid: &Grid) -> Vec<(GridPoint, f64)> {
    let traced = kit.with_horizons(grid.horizons().clone());
    let mut values = Vec::with_capacity(grid.len());
    for advantage in ADVANTAGES {
        for resistance in RESISTANCES {
            let e = tapes.expected(&traced.at(advantage, resistance));
            for (horizon, by_lane) in e.iter().enumerate() {
                for (ac, &e) in by_lane.iter() {
                    let point = GridPoint {
                        horizon,
                        advantage,
                        resistance,
                        ac,
                    };
                    values.push((point, e));
                }
            }
        }
    }
    values
}
