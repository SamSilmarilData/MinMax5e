//! The engine: compile a Build into a Combat Kit, then evaluate it exactly over AC lanes
//! (architecture §8, build-order step 3).
//!
//! The public seam:
//! - [`compile`]: a [`Pack`](mm_load::Pack), a [`Build`](mm_core::Build) and a
//!   [`RulingSet`](mm_core::RulingSet) give a [`CombatKit`], split into a [`KitShape`]
//!   (with its `ShapeKey`, [`KitShape::key`]) and [`KitParams`] (with its `ParamsFp`,
//!   [`KitParams::fp`]), each covering only the Rulings it read, with [`KitLabels`] to name
//!   its rows and riders by; or a [`CompileError`].
//! - [`evaluate`]: a kit (or a raw shape and params, put together as a `CombatKit` with
//!   default [`KitLabels`] or labels of their own), an
//!   [`AssumptionSet`](mm_core::AssumptionSet) and a [`Mode`] (Nova, Sustained or both)
//!   give an [`Evaluation`]. Each mode's result holds its Round 1 [`TurnPlan`] under the
//!   optimal Policy at the target AC.
//! - [`validate`]: a kit and a hand-written [`TurnPlan`] give `Ok` or the first
//!   [`turn::Illegal`] the plan meets, with its reason.
//! - [`turn`]: the turn state machine, `legal_steps` and `apply`, and [`turn::Illegal`]: the
//!   single legality authority (ADR-0012), public so the oracles share it.
//!
//! The interpreter that does the evaluating is hidden. There is no Tape or
//! canonicalisation yet (step 4).

mod evaluate;
mod interp;
mod kit;
mod plan;
pub mod turn;

pub use evaluate::{Evaluation, KillOdds, LaneResult, Mode, ModeResult, ReliabilityBand, evaluate};
pub use kit::{
    AttackSource, CombatKit, CompileError, KitLabels, KitParams, KitShape, OutcomeDamage,
    RiderParams, RiderShape, RowParams, RowShape, SlotShape, compile,
};
pub use plan::{Branch, TurnPlan, validate};
