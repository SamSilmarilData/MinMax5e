//! What the `evaluate` tests share: the engines each runs on, and the AC-Lane lookup.
//!
//! The interpreter is the Tape's reference (ADR-0056), so the golden, metamorphic-relation
//! and Monte Carlo tests run on both [`ENGINES`]: a test that passes on one and fails on
//! the other has found a fault in the Tape or in its reference.

use mm_engine::{Engine, LaneResult};

/// The engines every `evaluate` test runs on: the interpreter, and the default, the
/// canonical reduced Tape.
pub const ENGINES: [Engine; 2] = [
    Engine::Interp,
    Engine::Tape {
        canonical: true,
        reduced: true,
    },
];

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
