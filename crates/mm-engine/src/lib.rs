//! The engine: compile a Build into a Combat Kit, then evaluate it exactly over AC lanes
//! (architecture §8, build-order step 3).
//!
//! The public seam:
//! - [`compile`]: a [`Pack`](mm_load::Pack), a [`Build`](mm_core::Build) and a
//!   [`RulingSet`](mm_core::RulingSet) give a [`CombatKit`], split into a [`KitShape`]
//!   (with its `ShapeKey`, [`KitShape::key`]) and [`KitParams`] (with its `ParamsFp`,
//!   [`KitParams::fp`]), each covering only the Rulings it read, with [`KitLabels`] to name
//!   its rows and riders by; or a [`CompileError`]. The shape supports the default
//!   [`Horizons`], which the `ShapeKey` covers.
//! - [`evaluate`]: a kit (or a raw shape and params, put together as a `CombatKit` with
//!   default [`KitLabels`] or labels of their own), an
//!   [`AssumptionSet`](mm_core::AssumptionSet), a [`Mode`] (Nova, Sustained or both) and
//!   an [`Engine`] (the interpreter, or the Tape) give an [`Evaluation`]. Each mode's
//!   result holds its Round 1 [`TurnPlan`] under the optimal Policy at the target AC.
//! - [`validate`]: a kit and a hand-written [`TurnPlan`] give `Ok` or the first
//!   [`turn::Illegal`] the plan meets, with its reason.
//! - [`explore`]: a kit and an [`AdventuringDayModel`](mm_core::AdventuringDayModel) give
//!   an [`Exploration`]: the interpreter's backward pass over that day as the oracles see
//!   it, the Policy it recorded as a lookup from round, [`turn::TurnState`] and AC to a
//!   [`turn::Step`], and every state it [`Explored`] with the steps it took from it.
//! - [`tape`]: `trace` records a [`KitShape`]'s rotation state graph as a [`tape::Tape`],
//!   one root per horizon of its [`Horizons`], `reduce` reduces it, and the
//!   [`tape::Algebra`] trait reads it, as the [`tape::Moments`] algebra does.
//! - [`turn`]: the turn state machine, `legal_steps` and `apply`, and [`turn::Illegal`]: the
//!   single legality authority (ADR-0012), public so the oracles share it; and
//!   [`turn::Boundary`], what follows each round of a day, which the Tape and the
//!   interpreter both cross.
//!
//! The interpreter is hidden, and is the default [`Engine`]. The Tape has a root
//! per horizon, plain or canonicalised (ADR-0048), reduced (ADR-0047) or not, and it gives
//! only E and SD, Nova and Sustained (build-order step 4, spec #89).

mod evaluate;
mod explore;
mod interp;
mod kit;
mod plan;
mod tables;
pub mod tape;
pub mod turn;

pub use evaluate::{
    Engine, Evaluation, KillOdds, LaneResult, Mode, ModeResult, ReliabilityBand, evaluate,
};
pub use explore::{Exploration, Explored, explore};
pub use kit::{
    AttackSource, CombatKit, CompileError, Horizons, KitLabels, KitParams, KitShape, OutcomeDamage,
    RiderParams, RiderShape, RowParams, RowShape, SlotShape, compile,
};
pub use plan::{Branch, TurnPlan, validate};
