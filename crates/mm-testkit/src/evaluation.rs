//! What the `evaluate` tests share: the engines each runs on, the AC-Lane lookup, and a
//! bit-for-bit form of an `Evaluation`.
//!
//! The interpreter is the Tape's reference (ADR-0056), so the golden, metamorphic-relation
//! and Monte Carlo tests run on both [`ENGINES`]: a test that passes on one and fails on
//! the other has found a fault in the Tape or in its reference.

use mm_engine::{Engine, LaneResult, TapeKind};
use serde::Serialize;

/// The engines every `evaluate` test runs on: the interpreter, and the default, the
/// canonical reduced Tape.
pub const ENGINES: [Engine; 2] = [Engine::Interp, Engine::Tape(TapeKind::DEFAULT)];

/// The lane of `lanes` at AC `ac`.
///
/// # Panics
/// If `ac` has no lane.
#[track_caller]
pub fn lane(lanes: &[LaneResult], ac: i32) -> &LaneResult {
    lanes
        .iter()
        .find(|lane| lane.ac == ac)
        .unwrap_or_else(|| panic!("no lane at AC {ac}"))
}

/// Runs `test` on each of [`ENGINES`], in order. If it panics on one, the engine is
/// named on stderr after the panic's own message, and the panic goes on.
pub fn on_each_engine(test: impl Fn(Engine)) {
    for engine in ENGINES {
        if let Err(panic) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| test(engine)))
        {
            eprintln!("on the engine {engine:?}");
            std::panic::resume_unwind(panic);
        }
    }
}

/// `value` as RON, each float written as the shortest decimal that reads back to its bits,
/// so two values whose texts are equal have equal floats bit for bit (every NaN writes as
/// `NaN`, so NaNs compare as one). `assert_eq!` on the texts compares an `Evaluation`
/// without `==` on its floats, which would equate `0.0` with `-0.0`.
///
/// # Panics
/// If `value` does not serialise to RON.
#[track_caller]
pub fn exact_text(value: &impl Serialize) -> String {
    ron::to_string(value).expect("serialises to RON")
}

#[cfg(test)]
mod tests {
    use super::exact_text;

    #[test]
    fn floats_one_bit_apart_or_of_opposite_zero_give_different_texts() {
        let third = 1.0_f64 / 3.0;
        let next = f64::from_bits(third.to_bits() + 1);
        assert_ne!(exact_text(&third), exact_text(&next));
        assert_ne!(exact_text(&0.0_f64), exact_text(&-0.0_f64));
        assert_eq!(exact_text(&third), exact_text(&(1.0_f64 / 3.0)));
    }
}
