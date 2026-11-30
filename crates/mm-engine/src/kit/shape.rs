//! The Kit Shape: what decides which turn states exist and which steps are legal
//! (architecture §2.1), and its `ShapeKey`.

use mm_core::effect::{Cost, Limit, Stage};
use std::num::NonZeroU32;

use mm_core::{
    AdventuringDayModel, AssumptionSet, DEFAULT_NOVA_ROUNDS, Fp, FpHasher, Refresh, RulingSet,
};

use super::hash_rulings;

/// What decides which turn states exist and which steps are legal (architecture §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitShape {
    /// Attacks one Attack action grants (at least 1).
    pub attacks_per_action: u8,
    /// The ways the character can attack, one row each.
    pub rows: Vec<RowShape>,
    /// The riders applied as steps of their own after a roll resolves, because applying
    /// them is a choice, is limited or has a cost. Rows name the ones their rolls trigger.
    pub riders: Vec<RiderShape>,
    pub slots: SlotShape,
    /// The Rulings read while deciding the shape, each with the option it had.
    pub rulings: RulingSet,
    /// The horizons the shape is traced over, one Tape root each (architecture §2.3).
    pub horizons: Horizons,
}

/// The horizons a Kit Shape supports: every Nova horizon up to `nova` rounds, and one
/// Adventuring Day Model. Each is a day: a Nova is one encounter with no rest
/// ([`AdventuringDayModel::nova`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Horizons {
    /// The longest Nova horizon: Nova over rounds 1 to `n` is supported for each `n` up
    /// to this.
    pub nova: NonZeroU32,
    /// The Adventuring Day Model Sustained mode runs over.
    pub day: AdventuringDayModel,
}

/// The default Nova horizon of rounds 1–2 and the default Adventuring Day Model: what an
/// Assumption Set holds by default, and what `compile` gives a shape.
impl Default for Horizons {
    fn default() -> Horizons {
        Horizons {
            nova: DEFAULT_NOVA_ROUNDS,
            day: AdventuringDayModel::default(),
        }
    }
}

impl Horizons {
    /// These horizons made to support `assumptions`: Nova grown to the longer of the two,
    /// and the day replaced by `assumptions`' day. Unchanged if they already support both.
    #[must_use]
    pub fn covering(&self, assumptions: &AssumptionSet) -> Horizons {
        Horizons {
            nova: self.nova.max(assumptions.nova_rounds),
            day: assumptions.adventuring_day.clone(),
        }
    }

    /// Every horizon as a day, one per Tape root: Nova over rounds 1 to each `n` up to
    /// `nova`, in increasing `n`, then the day unless it is one of those.
    pub fn days(&self) -> Vec<AdventuringDayModel> {
        let mut days: Vec<AdventuringDayModel> = (1..=self.nova.get())
            .filter_map(NonZeroU32::new)
            .map(AdventuringDayModel::nova)
            .collect();
        if !days.contains(&self.day) {
            days.push(self.day.clone());
        }
        days
    }
}

/// One attack row's structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowShape {
    pub source: AttackSource,
    /// The row a crit with this row offers immediately after it, if any.
    pub crit_offers: Option<u8>,
    /// The riders of the [`KitShape`], by index, that this row's rolls can trigger.
    pub riders: Vec<u8>,
    /// Whether a hit with this row grants advantage on the next attack roll, this turn or
    /// the next (a Vex-like mastery property).
    pub hit_grants_advantage: bool,
}

/// A rider applied as a step of its own: when it is triggered, and what limits and costs
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiderShape {
    /// The outcome that triggers it: a hit (crits included), a crit or a miss.
    pub on: Stage,
    /// Whether applying it is the Policy's choice. One that is not must be applied to
    /// every roll it is triggered by, while its limit allows.
    pub optional: bool,
    pub limit: Option<Limit>,
    pub costs: Vec<Cost>,
}

/// The spell slots the kit can spend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotShape {
    /// Slots at each level when the fight starts: entry `level − 1`, up to level
    /// [`MAX_SLOT_LEVEL`](crate::turn::MAX_SLOT_LEVEL).
    pub per_level: Vec<u8>,
    /// The most slots one turn may spend: the Ruleset's spend cap (1 under the 2024
    /// one-slot rule).
    pub spend_cap_per_turn: u8,
    /// Whether a higher slot is never worse for any use, as upcasting makes it: the
    /// Ruleset's `ResourceDecl::ordered`. The canonical Tape keeps the highest slots of an
    /// ordered resource when it clamps them (ADR-0048).
    pub ordered: bool,
    /// The rest that restores spent slots: the Ruleset's refresh point (a long rest for
    /// 2024 spell slots). Sustained mode restores them at the Adventuring Day Model's
    /// short rests only if it is [`Refresh::ShortRest`].
    pub refresh: Refresh,
}

/// No slots. Their refresh point is then moot, so it is a long rest.
impl Default for SlotShape {
    fn default() -> SlotShape {
        SlotShape {
            per_level: Vec::new(),
            spend_cap_per_turn: 0,
            ordered: true,
            refresh: Refresh::LongRest,
        }
    }
}

/// What lets an attack be made (ADR-0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackSource {
    /// An attack made as part of the Attack action.
    AttackAction,
    /// A Bonus Action attack a crit offers, taken immediately after it or not at all.
    BonusActionAfterCrit,
}

impl KitShape {
    /// The `ShapeKey`: a fingerprint of everything in the shape, the Rulings it read
    /// included. Equal shapes give equal keys.
    pub fn key(&self) -> Fp {
        let mut h = FpHasher::new("mm-engine/ShapeKey/7");
        hash_rulings(&mut h, &self.rulings);
        h.u64(u64::from(self.attacks_per_action))
            .u64(self.rows.len() as u64);
        for row in &self.rows {
            h.str(match row.source {
                AttackSource::AttackAction => "attack-action",
                AttackSource::BonusActionAfterCrit => "bonus-action-after-crit",
            });
            // 0 for no offer, else the offered row plus one.
            h.u64(row.crit_offers.map_or(0, |offered| u64::from(offered) + 1));
            h.u64(row.riders.len() as u64);
            for &rider in &row.riders {
                h.u64(rider.into());
            }
            h.u64(row.hit_grants_advantage.into());
        }
        h.u64(self.riders.len() as u64);
        for rider in &self.riders {
            h.str(match rider.on {
                Stage::AttackHit => "hit",
                Stage::AttackCrit => "crit",
                Stage::AttackMiss => "miss",
            })
            .u64(rider.optional.into())
            .str(match rider.limit {
                None => "no-limit",
                Some(Limit::OncePerTurn) => "once-per-turn",
            })
            .u64(rider.costs.len() as u64);
            for cost in &rider.costs {
                h.str(match cost {
                    Cost::BonusAction => "bonus-action",
                    Cost::SpellSlot => "spell-slot",
                });
            }
        }
        h.u64(self.slots.per_level.len() as u64);
        for &slots in &self.slots.per_level {
            h.u64(slots.into());
        }
        h.u64(self.slots.spend_cap_per_turn.into());
        h.u64(self.slots.ordered.into());
        h.str(match self.slots.refresh {
            Refresh::ShortRest => "short-rest",
            Refresh::LongRest => "long-rest",
        });
        let day = &self.horizons.day;
        h.u64(self.horizons.nova.get().into())
            .u64(day.encounters().get().into())
            .u64(day.rounds_per_encounter().get().into())
            .u64(day.short_rests_after().len() as u64);
        for after in day.short_rests_after() {
            h.u64(after.get().into());
        }
        h.finish()
    }
}
