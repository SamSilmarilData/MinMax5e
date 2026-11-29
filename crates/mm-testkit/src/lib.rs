//! Test oracles and fixtures for `MinMax5e`, used only from integration tests (ADR-0034,
//! ADR-0056; `cargo xtask deps` enforces it).
//!
//! - [`rational`]: exact `BigRational` arithmetic, the oracle `mm-dice` is checked against
//!   (ADR-0023).
//! - [`monte_carlo`]: the seeded Monte Carlo oracle, sampled days over the public turn state
//!   machine under the interpreter's recorded Policy, with the in-tree
//!   [`SplitMix64`](monte_carlo::SplitMix64) generator; the reference for the interpreter's
//!   moments (ADR-0056).
//! - [`replay`]: the replay oracle, every path the interpreter explores sent through
//!   `turn::apply` (ADR-0012).
//! - [`day`]: the Adventuring Day Model's boundaries, as both oracles cross them.
//! - [`fixtures`]: where the synthetic fixtures live (source `tst`, ADR-0028), and each
//!   fixture Build compiled on the fixture pack under the 2024 Ruleset, or mirrored under
//!   another Ruleset's prefix ([`fixtures::kit_under`]).
//! - [`test_rules`]: `TestRules`, a second Ruleset (prefix `test`) whose spend cap is 2,
//!   so the engine is tested for hidden 2024 assumptions (ADR-0008).
//! - `strategy`: proptest strategies for Kit Shapes, resource declarations and Kit Params,
//!   put together as raw kits. Behind the `proptest` feature, since proptest does not build
//!   for wasm32 and the crate must (ADR-0042).
//! - [`relations`]: the metamorphic relation catalogue: which relations hold between two
//!   evaluations, and which content kinds declare each (ADR-0056).
//! - [`tolerance`]: the float bounds tests compare within, and their sources.
//!
//! `cargo xtask deps` keeps rules crates out of `mm-engine`, dev-dependencies included, so
//! its integration tests compile fixture Builds through [`fixtures::kit`] (2024) and
//! [`fixtures::kit_under`] (`TestRules`).

pub mod day;
pub mod fixtures;
pub mod monte_carlo;
pub mod rational;
pub mod relations;
pub mod replay;
#[cfg(feature = "proptest")]
pub mod strategy;
pub mod test_rules;
pub mod tolerance;
