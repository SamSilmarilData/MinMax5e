//! Float tolerances for tests, with the source of each bound (spec #12, "Testing
//! Decisions": floats compare bit for bit, or within a stated bound; never an ad-hoc
//! epsilon).

use crate::monte_carlo::Summary;

/// The bound spec #12 sets for float results against exact arithmetic. Hand-computed
/// literals here are exact fractions, so the same bound applies to them.
pub const RELATIVE: f64 = 1e-12;

/// Asserts `got` is within `RELATIVE` of `expected`.
///
/// # Panics
/// If it is not.
#[track_caller]
pub fn assert_close(got: f64, expected: f64) {
    assert!(
        (got - expected).abs() <= RELATIVE * expected.abs(),
        "got {got}, expected {expected}"
    );
}

/// `got` rounds to `expected`, a published figure whose last stated digit is in the place
/// of `unit`: it is within half a unit.
///
/// # Panics
/// If it does not.
#[track_caller]
pub fn assert_rounds_to(what: &str, got: f64, expected: f64, unit: f64) {
    assert!(
        (got - expected).abs() <= unit / 2.0,
        "{what}: got {got}, expected {expected} to the nearest {unit}"
    );
}

/// The bound spec #12 sets on the engine's agreement with the tape spike on the spike's
/// own smite model, relative (research 13 §6).
pub const SPIKE_PARITY: f64 = 1e-9;

/// `what`, `got`, is within `SPIKE_PARITY` of the tape spike's `expected`.
///
/// # Panics
/// If it is not.
#[track_caller]
pub fn assert_spike_parity(what: &str, got: f64, expected: f64) {
    assert!(
        (got - expected).abs() <= SPIKE_PARITY * expected.abs(),
        "{what}: got {got}, the spike gave {expected}"
    );
}

/// The bound spec #12 sets on the Monte Carlo mean: within four of its standard errors.
pub const MONTE_CARLO_Z: f64 = 4.0;

/// The bound spec #12 sets on the Monte Carlo standard deviation, relative to the exact one.
pub const MONTE_CARLO_SD: f64 = 0.01;

/// `sampled` agrees with the exact `mean` and `sd` it estimates: its mean within
/// `MONTE_CARLO_Z` standard errors, and its standard deviation within `MONTE_CARLO_SD`.
///
/// # Panics
/// If it does not, or if the sample has no spread, where a standard error says nothing.
#[track_caller]
pub fn assert_agrees_with_monte_carlo(what: &str, mean: f64, sd: f64, sampled: &Summary) {
    assert!(
        sampled.sd > 0.0,
        "{what}: the sampled days all dealt the same"
    );
    let standard_error = sampled.sd / f64::from(sampled.samples).sqrt();
    let z = (sampled.mean - mean) / standard_error;
    assert!(
        z.abs() <= MONTE_CARLO_Z,
        "{what}: the sampled mean {} is {z:.2} standard errors from {mean}",
        sampled.mean
    );
    let off = (sampled.sd - sd).abs() / sd;
    assert!(
        off <= MONTE_CARLO_SD,
        "{what}: the sampled SD {} is {:.3}% from {sd}",
        sampled.sd,
        off * 100.0
    );
}

/// Whether `got` is at least `floor`, up to rounding: a metamorphic relation's inequality
/// holds in the reals, and each side is a float result within `RELATIVE` of its exact
/// value, so together they may cross by `RELATIVE` of each.
pub fn at_least(got: f64, floor: f64) -> bool {
    got >= floor - RELATIVE * (got.abs() + floor.abs())
}

/// Asserts [`at_least`].
///
/// # Panics
/// If `got` is below `floor` by more than [`at_least`] allows.
#[track_caller]
pub fn assert_at_least(what: &str, got: f64, floor: f64) {
    assert!(at_least(got, floor), "{what}: got {got}, below {floor}");
}
