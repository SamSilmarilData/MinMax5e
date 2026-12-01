//! proptest strategies for Kit Shapes, resource declarations and Kit Params (spec #12): small
//! raw kits for the relation catalogue ([`crate::relations`]) to run on. "Strategy" here is
//! proptest's word for a generator, not a Policy.
//!
//! Each part of a kit is drawn on its own at its largest size and then cut to fit, rather
//! than drawn from what another part came out as, so each part shrinks on its own: a
//! failing kit shrinks towards one attack, one row, no riders and no slots.
//!
//! A test that needs kits of some size asks for them with [`kits_of`] and a [`Sizes`],
//! rather than discarding the kits that lack them: proptest gives up on a test that
//! discards most of what it generates.
//!
//! A row's numbers keep a better outcome at least as good as a worse one, as a weapon's
//! do: a miss deals a flat amount no greater than a hit's flat part, and a crit rolls a
//! hit's dice twice. A rider's numbers are freer, so the kinds the catalogue excludes from
//! a relation can break it: applied to a miss it deals what it deals on a hit, and a crit
//! may add up to 10 more than doubling its dice does. It never deals less on a crit than
//! on a hit, and a kit has one Attack-action row: premises 2 and 3 of the catalogue
//! ([`crate::relations`]).
//!
//! A kit's slots are declared ordered or not. Where they are ordered, a rider that costs a
//! slot deals at each level what it deals at the level below and more, so the declaration
//! holds (ADR-0048); where they are not, each level's damage is drawn on its own.

use mm_core::effect::{Cost, Limit, Stage};
use mm_core::{Refresh, ResourceDecl, RulingSet};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Horizons, KitLabels, KitParams, KitShape, OutcomeDamage, RiderParams,
    RiderShape, RowParams, RowShape, SlotShape,
};
use std::ops::RangeInclusive;

use proptest::array::uniform;
use proptest::collection::vec;
use proptest::prelude::*;

/// The most rows a generated kit has: the Attack action's, and the crit-gated Bonus
/// Action attack's.
pub const MAX_GENERATED_ROWS: usize = 2;

/// The most riders a generated kit has.
pub const MAX_GENERATED_RIDERS: usize = 2;

/// The highest slot level a generated kit has slots at.
pub const MAX_GENERATED_SLOT_LEVEL: usize = 2;

/// The most slots a generated kit has at one level.
pub const MAX_GENERATED_SLOTS: u8 = 2;

/// How large a generated kit is: how many of each part it has.
#[derive(Debug, Clone)]
pub struct Sizes {
    /// Attack rows: 1 for the Attack action's alone, 2 with the crit-gated Bonus Action
    /// attack's.
    pub rows: RangeInclusive<usize>,
    /// Riders, up to [`MAX_GENERATED_RIDERS`].
    pub riders: RangeInclusive<usize>,
    /// Slot levels the kit has slots at (each with 0 to [`MAX_GENERATED_SLOTS`]).
    pub slot_levels: RangeInclusive<usize>,
}

/// Every size a generated kit can have.
impl Default for Sizes {
    fn default() -> Sizes {
        Sizes {
            rows: 1..=MAX_GENERATED_ROWS,
            riders: 0..=MAX_GENERATED_RIDERS,
            slot_levels: 0..=MAX_GENERATED_SLOT_LEVEL,
        }
    }
}

/// Generated kits of every size: a Kit Shape and Kit Params that fit it, with default
/// labels.
pub fn kits() -> impl Strategy<Value = CombatKit> {
    kits_of(Sizes::default())
}

/// Generated kits of `sizes`.
///
/// # Panics
/// If a range of `sizes` is empty or reaches outside [`Sizes::default`]'s.
pub fn kits_of(sizes: Sizes) -> impl Strategy<Value = CombatKit> {
    let all = Sizes::default();
    let within = |range: &RangeInclusive<usize>, of: &RangeInclusive<usize>| {
        !range.is_empty() && of.contains(range.start()) && of.contains(range.end())
    };
    assert!(
        within(&sizes.rows, &all.rows)
            && within(&sizes.riders, &all.riders)
            && within(&sizes.slot_levels, &all.slot_levels),
        "sizes {sizes:?} reach outside {all:?}"
    );
    (kit_shapes_of(sizes), params_parts()).prop_map(|(shape, parts)| CombatKit {
        params: parts.fit(&shape),
        shape,
        labels: KitLabels::default(),
    })
}

/// Generated Kit Shapes of every size: one or two attacks an Attack action, a crit-gated
/// Bonus Action attack or not, up to [`MAX_GENERATED_RIDERS`] riders that each row triggers
/// or not, and spell slots under a generated [`resource_decls`] declaration.
pub fn kit_shapes() -> impl Strategy<Value = KitShape> {
    kit_shapes_of(Sizes::default())
}

/// Generated Kit Shapes of `sizes`.
fn kit_shapes_of(sizes: Sizes) -> impl Strategy<Value = KitShape> {
    (
        1..=2_u8,
        sizes.rows,
        uniform::<_, MAX_GENERATED_ROWS>(row_parts()),
        vec(rider_shapes(), sizes.riders),
        vec(0..=MAX_GENERATED_SLOTS, sizes.slot_levels),
        resource_decls(),
    )
        .prop_map(
            |(attacks_per_action, rows, row_parts, riders, per_level, decl)| {
                let bonus_row = rows == MAX_GENERATED_ROWS;
                let row = |parts: &RowParts, source, crit_offers| RowShape {
                    source,
                    crit_offers,
                    riders: (0..)
                        .zip(&parts.riders)
                        .take(riders.len())
                        .filter(|(_, triggers)| **triggers)
                        .map(|(index, _)| index)
                        .collect(),
                    hit_grants_advantage: parts.hit_grants_advantage,
                };
                let mut rows = vec![row(
                    &row_parts[0],
                    AttackSource::AttackAction,
                    bonus_row.then_some(1),
                )];
                if bonus_row {
                    rows.push(row(&row_parts[1], AttackSource::BonusActionAfterCrit, None));
                }
                KitShape {
                    attacks_per_action,
                    rows,
                    riders,
                    slots: SlotShape {
                        per_level,
                        spend_cap_per_turn: decl.spend_cap_per_turn,
                        ordered: decl.ordered,
                        refresh: decl.refresh,
                    },
                    rulings: RulingSet::default(),
                    horizons: Horizons::default(),
                }
            },
        )
}

/// Generated Kit Params that fit `shape`.
pub fn kit_params(shape: &KitShape) -> impl Strategy<Value = KitParams> + use<> {
    let shape = shape.clone();
    params_parts().prop_map(move |parts| parts.fit(&shape))
}

/// Generated declarations of the spell-slot resource: a spend cap of 1 or 2, ordered or
/// not, restored on a long rest or a short one.
pub fn resource_decls() -> impl Strategy<Value = ResourceDecl> {
    (
        1..=2_u8,
        any::<bool>(),
        prop_oneof![Just(Refresh::LongRest), Just(Refresh::ShortRest)],
    )
        .prop_map(|(spend_cap_per_turn, ordered, refresh)| ResourceDecl {
            name: ResourceDecl::SPELL_SLOT,
            spend_cap_per_turn,
            ordered,
            refresh,
        })
}

/// Generated riders: triggered by a hit, a crit or a miss; optional or not; once per turn
/// or not. An optional rider may cost a Bonus Action, a spell slot or both. A mandatory one
/// may cost a Bonus Action, which only a raw kit can have (compile makes every costly rider
/// optional), but never a slot: the turn state machine never makes a rider spend one.
pub fn rider_shapes() -> impl Strategy<Value = RiderShape> {
    (
        prop_oneof![
            Just(Stage::AttackHit),
            Just(Stage::AttackCrit),
            Just(Stage::AttackMiss)
        ],
        any::<bool>(),
        proptest::option::of(Just(Limit::OncePerTurn)),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|(on, optional, limit, bonus_action, slot)| {
            let mut costs = Vec::new();
            if bonus_action {
                costs.push(Cost::BonusAction);
            }
            if slot && optional {
                costs.push(Cost::SpellSlot);
            }
            RiderShape {
                on,
                optional,
                limit,
                costs,
            }
        })
}

/// What a row of the shape is drawn from: the riders it triggers, by index, and whether
/// its hit grants advantage.
#[derive(Debug, Clone)]
struct RowParts {
    riders: [bool; MAX_GENERATED_RIDERS],
    hit_grants_advantage: bool,
}

fn row_parts() -> impl Strategy<Value = RowParts> {
    (uniform(any::<bool>()), any::<bool>()).prop_map(|(riders, hit_grants_advantage)| RowParts {
        riders,
        hit_grants_advantage,
    })
}

/// The numbers for the largest shape, cut to fit a smaller one.
#[derive(Debug, Clone)]
struct ParamsParts {
    rows: [RowParams; MAX_GENERATED_ROWS],
    /// Per rider, its damage with each slot level.
    riders: [[OutcomeDamage; MAX_GENERATED_SLOT_LEVEL]; MAX_GENERATED_RIDERS],
}

impl ParamsParts {
    /// The params for `shape`: one row each, and per rider one entry, or one per slot
    /// level if it costs a slot, upcast where the slots are ordered (the module doc says
    /// how).
    fn fit(self, shape: &KitShape) -> KitParams {
        KitParams {
            rows: self.rows.into_iter().take(shape.rows.len()).collect(),
            riders: self
                .riders
                .into_iter()
                .zip(&shape.riders)
                .map(|(by_level, rider)| {
                    let levels = if rider.costs.contains(&Cost::SpellSlot) {
                        shape.slots.per_level.len()
                    } else {
                        1
                    };
                    let mut by_level: Vec<OutcomeDamage> =
                        by_level.into_iter().take(levels).collect();
                    if shape.slots.ordered {
                        for level in 1..by_level.len() {
                            by_level[level] = upcast(&by_level[level - 1], &by_level[level]);
                        }
                    }
                    RiderParams { by_level }
                })
                .collect(),
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        }
    }
}

/// `below`'s damage with `extra`'s added, outcome by outcome.
fn upcast(below: &OutcomeDamage, extra: &OutcomeDamage) -> OutcomeDamage {
    OutcomeDamage {
        miss: below.miss.convolve(&extra.miss),
        hit: below.hit.convolve(&extra.hit),
        crit: below.crit.convolve(&extra.crit),
    }
}

fn params_parts() -> impl Strategy<Value = ParamsParts> {
    (uniform(row_params()), uniform(uniform(rider_damage())))
        .prop_map(|(rows, riders)| ParamsParts { rows, riders })
}

/// A row's numbers: a to-hit of −2 to +12, crits on 20 or 19–20, and its damage.
fn row_params() -> impl Strategy<Value = RowParams> {
    (-2..=12_i32, any::<bool>(), outcome_damage()).prop_map(|(to_hit, wide, damage)| RowParams {
        to_hit,
        crit_on: if wide { 19 } else { 20 },
        miss: damage.miss,
        hit: damage.hit,
        crit: damage.crit,
    })
}

/// Damage by outcome: one or two d4, d6 or d8 plus a flat 0–5 on a hit, the dice doubled
/// on a crit, and a flat amount no greater than the hit's on a miss.
fn outcome_damage() -> impl Strategy<Value = OutcomeDamage> {
    (
        1..=2_u32,
        prop_oneof![Just(4_u32), Just(6), Just(8)],
        0..=2_i32,
        0..=3_i32,
    )
        .prop_map(|(count, sides, miss, above_miss)| {
            let die = Pmf::die(sides);
            let flat = miss + above_miss;
            OutcomeDamage {
                miss: Pmf::point(miss),
                hit: die.sum_of(count).shift(flat),
                crit: die.sum_of(2 * count).shift(flat),
            }
        })
}

/// A rider's damage by outcome: one or two d4, d6 or d8 plus a flat 0–5, the same on a miss
/// as on a hit, and on a crit the dice doubled and 0–10 more.
fn rider_damage() -> impl Strategy<Value = OutcomeDamage> {
    (
        1..=2_u32,
        prop_oneof![Just(4_u32), Just(6), Just(8)],
        0..=5_i32,
        0..=10_i32,
    )
        .prop_map(|(count, sides, flat, crit_extra)| {
            let die = Pmf::die(sides);
            let hit = die.sum_of(count).shift(flat);
            OutcomeDamage {
                miss: hit.clone(),
                crit: die.sum_of(2 * count).shift(flat + crit_extra),
                hit,
            }
        })
}
