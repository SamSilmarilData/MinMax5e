//! The metamorphic relation catalogue (ADR-0056; research 15 §1): the relations between
//! two evaluations that hold with no expected value, and which content kinds declare them.
//! This doc is the one home of the argument behind the declarations: the ADR, the
//! strategies and the tests link here rather than restate it.
//!
//! Some content can lower E without a bug (research 15 §1, "Where they stop holding"), so
//! each kind declares only what its own rules guarantee. A relation holds in the reals for
//! every kit made only of kinds that declare it, given three premises:
//!
//! 1. **A better roll only moves chance up.** One more to-hit, one less AC, and the
//!    advantage that more hits grant only move chance up from miss to hit to crit: a miss
//!    never grows likelier and a crit never less likely. Pinned in
//!    `crates/mm-dice/tests/d20.rs` by
//!    `a_better_roll_never_makes_a_miss_likelier_or_a_crit_less_likely`, over to-hit, crit
//!    range and roll mode, and carried to one less AC by
//!    `one_more_to_hit_equals_one_less_ac_bit_for_bit`.
//! 2. **A crit pays at least a hit.** Every row and rider deals at least as much on a crit
//!    as on a hit, in E: a crit doubles the weapon's dice, and a rider's dice are doubled or
//!    rolled once as its `CritDice` says, never fewer.
//! 3. **One Attack-action row.** A kit has exactly one row whose source is the Attack
//!    action.
//!
//! Premises 2 and 3 are pinned in `crates/mm-engine/tests/relations.rs`, on generated kits
//! by `generated_kits_have_the_properties_the_catalogue_rests_on` and on every compiled
//! fixture kit by `compiled_fixture_kits_have_the_properties_the_catalogue_rests_on`.
//!
//! - **Rows** ([`of_row`]) declare every kit-wide relation, except that a row whose hit
//!   grants advantage carries that advantage past the turn, so it does not declare
//!   [`Relation::SustainedIsOneRound`]. A crit-gated Bonus Action row also declares that
//!   enabling it is never worse: taking it is the Policy's choice.
//! - **Riders** ([`of_rider`]) declare a better roll never worse only if they cannot make a
//!   worse outcome worth more than a better one, since by premise 1 that is all a better
//!   roll can do to them. So a rider that a miss triggers declares neither: it pays for
//!   missing. Nor does a mandatory one triggered by a hit that costs something or is
//!   limited: it must take the first hit, which may spend what a later crit would pay more
//!   for. A mandatory crit rider declares both. A limited one pays the same on any crit,
//!   and once used it forces nothing. One that costs the Bonus Action, limited or not,
//!   still leaves a crit worth at least a hit or a miss. The Bonus Action either of those
//!   keeps can go only to a rider on that roll or a later hit or crit (a miss rider
//!   declares neither relation, so is not in the kit), since a crit's offered attack waits
//!   behind the mandatory rider. By premise 3 the crit's own row triggers that rider, so
//!   the crit can pay for it now, and by premise 2 for at least as much. Enabling a rider
//!   on a row is never worse unless it is mandatory and limited or costly.
//!
//!   Unpinned: searches over generated kits, and over hand-shaped kits whose riders deal
//!   less on a crit, with spend caps of 1 and 2 (#58), found no counterexample. No test
//!   keeps them, so the declaration is not claimed without premises 2 and 3.
//!
//!   "Mandatory" means the engine can force it. The turn state machine never makes a rider
//!   spend a spell slot, so a rider that costs one is the Policy's choice, whatever its
//!   `optional` flag says, and declares as an optional one does.
//! - **The spell-slot resource** ([`of_slots`]), read from the kit's [`SlotShape`]: the
//!   spend cap, order and refresh point its `ResourceDecl` gives a kit, with the slots the
//!   kit has. It declares every kit-wide relation, but outlasts a turn if there are any slots.
//!
//! - **Facts** (`mm_core::effect::Fact`) declare nothing of their own. A Fact is fixed
//!   when the Build compiles, so it only decides which rows trigger a rider, and those
//!   rows and riders declare theirs.
//!
//! A kit-wide relation runs on a kit only if every row, every rider some row triggers and
//! the slots declare it ([`of_kit`]): a rider no row triggers is never applied. One about a
//! single rider or row runs where that rider or row declares it.

use mm_core::effect::{Cost, Stage};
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
    // The turn state machine never forces a rider that costs a spell slot.
    let forced = !rider.optional && !rider.costs.contains(&Cost::SpellSlot);
    let mandatory_and_costly = forced && !rider.costs.is_empty();
    let mandatory_and_limited = forced && rider.limit.is_some();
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
        Stage::AttackCrit => true,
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
