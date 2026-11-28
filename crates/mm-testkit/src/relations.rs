//! The metamorphic relation catalogue (ADR-0056; research 15 §1): the relations between
//! two evaluations that hold with no expected value, and which content kinds declare them.
//!
//! A relation holds in the reals for every kit made only of kinds that declare it. Some
//! content can lower E without a bug (research 15 §1, "Where they stop holding"), so each
//! kind declares only what its own rules guarantee:
//!
//! - **Rows** ([`of_row`]) declare every kit-wide relation, except that a row whose hit
//!   grants advantage carries that advantage past the turn, so it does not declare
//!   [`Relation::SustainedIsOneRound`]. A crit-gated Bonus Action row also declares that
//!   enabling it is never worse: taking it is the Policy's choice.
//! - **Riders** ([`of_rider`]) declare a better roll never worse only if they cannot make a
//!   hit cost more than a miss: not one triggered by a miss (it pays for missing); not a
//!   mandatory one that costs something (it must spend what another step might want); and
//!   not a mandatory limited one triggered by a hit (it must take the first hit, which may
//!   spend a once-per-turn use a later crit would pay more for). A mandatory limited rider
//!   triggered by a crit pays the same on any crit, so it declares them. Enabling a rider on
//!   a row is never worse unless it is mandatory and limited or costly.
//! - **The spell-slot resource** ([`of_slots`]), read from the kit's [`SlotShape`]: the
//!   spend cap and refresh point its `ResourceDecl` gives a kit, with the slots the kit
//!   has. It declares every kit-wide relation, but outlasts a turn if there are any slots.
//!
//! A kit-wide relation runs on a kit only if every row, every rider some row triggers and
//! the slots declare it ([`of_kit`]): a rider no row triggers is never applied. One about a
//! single rider or row runs where that rider or row declares it.

use mm_core::effect::Stage;
use mm_engine::{AttackSource, KitShape, RiderShape, RowShape, SlotShape};

/// A relation between the evaluations of a kit and of the kit changed one way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relation {
    /// One more target AC never raises E.
    AcPlusOne,
    /// One more to-hit on every row never lowers E.
    ToHitPlusOne,
    /// One more spell slot, of any level the kit has, never lowers optimal E.
    ExtraSlot,
    /// One more round never lowers optimal E over the horizon.
    ExtraRound,
    /// Slots that come back on a short rest never give a lower Sustained DPR than the same
    /// slots waiting for a long rest.
    ShortRestRefresh,
    /// With nothing that outlasts a turn, every round of the day is alike, so Sustained
    /// DPR equals the DPR of a one-round Nova.
    SustainedIsOneRound,
    /// More damage from a rider never lowers optimal E. About one rider.
    MoreRiderDamage,
    /// A row triggering one more rider never lowers optimal E. About the rider enabled.
    EnableRider,
    /// A crit offering the Bonus Action attack never lowers optimal E. About the offered
    /// row.
    EnableOfferedAttack,
}

/// The relations about a whole kit, which hold only if every kind in it declares them.
pub const KIT_WIDE: [Relation; 6] = [
    Relation::AcPlusOne,
    Relation::ToHitPlusOne,
    Relation::ExtraSlot,
    Relation::ExtraRound,
    Relation::ShortRestRefresh,
    Relation::SustainedIsOneRound,
];

/// The relations `rider` declares.
pub fn of_rider(rider: &RiderShape) -> Vec<Relation> {
    let mandatory_and_costly = !rider.optional && !rider.costs.is_empty();
    let mandatory_and_limited = !rider.optional && rider.limit.is_some();
    let mut declared = vec![
        Relation::ExtraSlot,
        Relation::ExtraRound,
        Relation::ShortRestRefresh,
        Relation::SustainedIsOneRound,
        Relation::MoreRiderDamage,
    ];
    let better_roll_never_worse = match rider.on {
        Stage::AttackMiss => false,
        Stage::AttackHit => !mandatory_and_costly && !mandatory_and_limited,
        Stage::AttackCrit => !mandatory_and_costly,
    };
    if better_roll_never_worse {
        declared.extend([Relation::AcPlusOne, Relation::ToHitPlusOne]);
    }
    if !mandatory_and_costly && !mandatory_and_limited {
        declared.push(Relation::EnableRider);
    }
    declared
}

/// The relations `row` declares.
pub fn of_row(row: &RowShape) -> Vec<Relation> {
    let mut declared: Vec<Relation> = KIT_WIDE
        .into_iter()
        .filter(|&relation| {
            !(row.hit_grants_advantage && relation == Relation::SustainedIsOneRound)
        })
        .collect();
    if row.source == AttackSource::BonusActionAfterCrit {
        declared.push(Relation::EnableOfferedAttack);
    }
    declared
}

/// The relations the spell slots of `slots` declare.
pub fn of_slots(slots: &SlotShape) -> Vec<Relation> {
    let none_left = slots.per_level.iter().all(|&n| n == 0);
    KIT_WIDE
        .into_iter()
        .filter(|&relation| none_left || relation != Relation::SustainedIsOneRound)
        .collect()
}

/// The kit-wide relations that hold for `shape`: those every row, every rider some row
/// triggers, and the slots declare.
pub fn of_kit(shape: &KitShape) -> Vec<Relation> {
    let declared = shape
        .rows
        .iter()
        .map(of_row)
        .chain(
            (0..)
                .zip(&shape.riders)
                .filter(|(index, _)| shape.rows.iter().any(|row| row.riders.contains(index)))
                .map(|(_, rider)| of_rider(rider)),
        )
        .chain([of_slots(&shape.slots)])
        .collect::<Vec<_>>();
    KIT_WIDE
        .into_iter()
        .filter(|relation| declared.iter().all(|kind| kind.contains(relation)))
        .collect()
}
