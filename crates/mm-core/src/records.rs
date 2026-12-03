//! Resolved records: what a piece of content *is*, in the shape `mm-import` produces from
//! the Corpus (architecture §1). What it *does* is its encoding ([`effect`](crate::effect)).
//!
//! The fixtures write records by hand; nothing here is rules text.

use serde::{Deserialize, Serialize};

use crate::{Ability, ContentId, UpstreamRecord};

/// One record in a records file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Record {
    Class(ClassRecord),
    Subclass(SubclassRecord),
    Species(NamedRecord),
    Background(BackgroundRecord),
    Feat(FeatRecord),
    MasteryProperty(NamedRecord),
    Weapon(WeaponRecord),
    Spell(SpellRecord),
}

impl Record {
    pub fn id(&self) -> &ContentId {
        match self {
            Record::Class(r) => &r.id,
            Record::Subclass(r) => &r.id,
            Record::Species(r) | Record::MasteryProperty(r) => &r.id,
            Record::Background(r) => &r.id,
            Record::Feat(r) => &r.id,
            Record::Weapon(r) => &r.id,
            Record::Spell(r) => &r.id,
        }
    }

    /// The Upstream record it was imported from, if it has one.
    pub fn upstream(&self) -> Option<&UpstreamRecord> {
        match self {
            Record::Class(r) => r.upstream.as_ref(),
            Record::Subclass(r) => r.upstream.as_ref(),
            Record::Species(r) | Record::MasteryProperty(r) => r.upstream.as_ref(),
            Record::Background(r) => r.upstream.as_ref(),
            Record::Feat(r) => r.upstream.as_ref(),
            Record::Weapon(r) => r.upstream.as_ref(),
            Record::Spell(r) => r.upstream.as_ref(),
        }
    }
}

/// A record whose only fields are its identity: all its mechanics are in its encoding. A
/// kind gets its own record type when it needs more fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// The class level at which a subclass is chosen, if the class has subclasses.
    #[serde(default)]
    pub subclass_level: Option<u8>,
    /// The feats the class grants as it levels (its feat progression), in level order.
    #[serde(default)]
    pub feat_slots: Vec<FeatSlot>,
}

/// A feat a class grants at one of its levels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatSlot {
    /// The class level that grants it, from 1.
    pub level: u8,
    /// The categories of feat it may take: a fighting style's slot takes a Fighting Style
    /// feat, an Ability Score Improvement's a General feat or any other the character
    /// qualifies for.
    pub categories: Vec<FeatCategory>,
}

/// A subclass, and the class it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubclassRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// The class it is a subclass of.
    pub class: ContentId,
}

/// A background: the abilities it may increase, and the Origin feat it grants.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// The abilities its increases go to: +2 to one and +1 to another, or +1 to each.
    #[serde(default)]
    pub abilities: Vec<Ability>,
    /// The Origin feat it grants, if any.
    #[serde(default)]
    pub feat: Option<ContentId>,
}

/// A feat: which slots may take it, what it requires, and the ability it increases. What
/// it does in combat is its encoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// Its category. A feat without one fits no [`FeatSlot`]: only a Build file names it.
    #[serde(default)]
    pub category: Option<FeatCategory>,
    #[serde(default)]
    pub prerequisite: Prerequisite,
    /// The increase it grants, if it is a half-feat.
    #[serde(default)]
    pub ability_increase: Option<AbilityIncrease>,
    /// Whether a character may take it more than once.
    #[serde(default)]
    pub repeatable: bool,
}

/// A category of feat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum FeatCategory {
    Origin,
    General,
    FightingStyle,
}

/// What a character must have to take a feat. The default requires nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Prerequisite {
    /// The least character level, if any.
    #[serde(default)]
    pub level: Option<u8>,
    /// A least score in at least one of some abilities, if any.
    #[serde(default)]
    pub ability: Option<AbilityMinimum>,
}

/// A score of at least `score` in at least one of `abilities`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilityMinimum {
    pub abilities: Vec<Ability>,
    pub score: i32,
}

/// The increase a half-feat grants: one of its `alternatives`, chosen when the feat is
/// taken. Most have one; XPHB's Ability Score Improvement has two (+2 to one ability, or
/// +1 to each of two).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AbilityIncrease {
    pub alternatives: Vec<IncreaseAlternative>,
}

/// An increase of `amount` to each of `count` different abilities among `abilities`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IncreaseAlternative {
    pub abilities: Vec<Ability>,
    pub amount: i32,
    /// How many different abilities it raises; one unless written.
    #[serde(default = "one")]
    pub count: u8,
}

/// The default [`IncreaseAlternative::count`].
fn one() -> u8 {
    1
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WeaponRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// The weapon's damage dice; the wielder's ability modifier is added on a hit.
    pub damage: DiceTerm,
    pub properties: Vec<WeaponProperty>,
    /// Whether it is a Ranged weapon rather than a Melee one. An encoding reads it
    /// (`Fact::RangedWeapon`); the engine attacks with either in hand, with Strength.
    #[serde(default)]
    pub ranged: bool,
    /// The mastery property Weapon Mastery unlocks for it, if it has one.
    #[serde(default)]
    pub mastery_property: Option<ContentId>,
}

/// `count` dice of `sides` sides, e.g. 2d6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiceTerm {
    pub count: u32,
    pub sides: u32,
}

/// A weapon property that changes how a weapon is used, or that an encoding reads. The
/// engine attacks with every weapon in hand, with Strength, for now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WeaponProperty {
    Heavy,
    /// Light. The extra attack it allows is not modelled yet.
    Light,
    TwoHanded,
    /// Thrown. Throwing a Melee weapon, a ranged attack, is not modelled yet.
    Thrown,
}

/// A spell: its level. What it does in combat is its encoding; a class or subclass
/// feature grants it by Content ID.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpellRecord {
    pub id: ContentId,
    pub name: String,
    /// The Upstream record it was imported from, if any; `mm-load` says which sources need one.
    #[serde(default)]
    pub upstream: Option<UpstreamRecord>,
    /// Its level: 0 for a cantrip, else the least slot level it is cast with, to 9. An
    /// encoding whose riders spend a slot reads it, as the slot dice count from a level-1
    /// slot (`mm-load`'s module doc).
    pub level: u8,
}
