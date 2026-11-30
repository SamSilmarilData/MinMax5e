//! Test oracles and fixtures for `MinMax5e`, used only from integration tests (ADR-0034,
//! ADR-0056; `cargo xtask deps` enforces it).
//!
//! - [`rational`]: exact `BigRational` arithmetic, the oracle `mm-dice` is checked against
//!   (ADR-0023).
//! - [`monte_carlo`]: the seeded Monte Carlo oracle, sampled days over the public turn state
//!   machine under the interpreter's recorded Policy, with the in-tree
//!   [`SplitMix64`](monte_carlo::SplitMix64) generator; the reference for the moments
//!   `evaluate` gives on each engine (ADR-0056).
//! - [`exact_tape`]: `Tape × Rational`, the Moments algebra in exact arithmetic, and an
//!   exact forward pass under a recorded Policy: the oracles for the Tape's Moments and Pmf
//!   passes (architecture §9).
//! - [`replay`]: the replay oracles, every path the interpreter explores and every path of
//!   an unreduced Tape sent through `turn::apply` (ADR-0012).
//! - [`evaluation`]: the engines every `evaluate` test runs on, the interpreter and the
//!   default Tape, and the AC-Lane lookup those tests share.
//! - [`brute_force`]: every legal single-class Build a Query ranges over, built from the
//!   pack and evaluated: the solver's reference (#98).
//! - [`day`]: the Adventuring Day Model's boundaries, as the Monte Carlo and both replay
//!   oracles cross them.
//! - [`fixtures`]: where the synthetic fixtures live (source `tst`, ADR-0028), and each
//!   fixture Build compiled on the fixture pack under the 2024 Ruleset, or mirrored under
//!   another Ruleset's prefix ([`fixtures::kit_under`]), with any Ruling Set
//!   ([`fixtures::kit_with`], [`fixtures::kit_ruled`]).
//! - [`keys`]: a kit's `ShapeKey` and `ParamsFp`, as the tests compare and snapshot them.
//! - [`test_rules`]: `TestRules`, a second Ruleset (prefix `test`) whose spend cap is 2,
//!   so the engine is tested for hidden 2024 assumptions (ADR-0008).
//! - `strategy`: proptest strategies for Kit Shapes, resource declarations and Kit Params,
//!   put together as raw kits. Behind the `proptest` feature, since proptest does not build
//!   for wasm32 and the crate must (ADR-0042).
//! - [`relations`]: the metamorphic relation catalogue: which relations hold between two
//!   evaluations, and which content kinds declare each (ADR-0056).
//! - [`tolerance`]: the float bounds tests compare within, and their sources.
//!
//! Its one binary, `xhash-jobs`, runs the fixed solve job set `cargo xtask xhash` hashes,
//! natively and under wasmtime; it lives here because this is the crate with `TestRules`
//! that builds for wasm32.
//!
//! `cargo xtask deps` keeps rules crates out of every other library crate, dev-dependencies
//! included, so a library's integration tests reach the 2024 fixtures only through helpers that
//! name the Ruleset for them ([`fixtures::kit`]), and otherwise load the fixtures under `TestRules`
//! ([`fixtures::pack`], [`fixtures::kit_under`], [`fixtures::query_under`]), as `mm-engine`'s and
//! `mm-solver`'s do.
//!
//! # Where its tests live
//!
//! Most of this crate is tested from the crate it checks, since its tests run it against
//! that crate: the relation catalogue and `strategy` in `crates/mm-engine/tests/relations.rs`,
//! the Monte Carlo, interpreter replay and [`exact_tape`] oracles in
//! `crates/mm-engine/tests/oracles.rs`, the Tape replay in `crates/mm-engine/tests/tape.rs`,
//! and [`rational`] in `crates/mm-dice/tests/oracle.rs`. A test that needs only this crate goes in
//! `crates/mm-testkit/tests/`, as `splitmix.rs` does.
//!
//! A test file there that uses `strategy` or proptest needs its own `[[test]]` entry in this
//! crate's `Cargo.toml`, with `required-features = ["proptest"]`. Without it,
//! `cargo test -p mm-testkit` fails to compile, since nothing turns the feature on there. With
//! it, that command skips the file; `cargo test --workspace` runs it (`mm-engine`'s
//! dev-dependency turns the feature on), as does `cargo test -p mm-testkit --features
//! proptest`.

pub mod brute_force;
pub mod day;
pub mod evaluation;
pub mod exact_tape;
pub mod fixtures;
pub mod keys;
pub mod monte_carlo;
pub mod rational;
pub mod relations;
pub mod replay;
#[cfg(feature = "proptest")]
pub mod strategy;
pub mod test_rules;
pub mod tolerance;
