//! The closed Effect DSL (ADR-0010) that encodings are written in, loaded from RON into
//! these enums (ADR-0035). Effects attach to fixed resolution stages, never to priority
//! numbers (ADR-0011).
//!
//! Every consumer matches these exhaustively, so adding a variant breaks compilation until
//! each consumer handles it. The variants grow with the fixtures that need them
//! (architecture §11.1); there is no hook escape hatch yet (ADR-0036).

use serde::{Deserialize, Serialize};

use crate::records::{DiceTerm, WeaponProperty};
use crate::{Citation, ContentHash, ContentId, RulingId, RulingOptionId};

/// One encoding file: our mechanics for one record.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Encoding {
    Class(ClassEncoding),
    Subclass(SubclassEncoding),
    Species(FeaturesEncoding),
    Background(FeaturesEncoding),
    /// A feat, Origin feats and fighting styles included.
    Feat(FeaturesEncoding),
    /// A weapon's mastery property, which Weapon Mastery unlocks.
    MasteryProperty(FeaturesEncoding),
    /// A spell, which a class or subclass feature grants ([`LevelFeature::spells`]).
    Spell(FeaturesEncoding),
}

impl Encoding {
    /// The Content ID of the record this encodes.
    pub fn id(&self) -> &ContentId {
        match self {
            Encoding::Class(e) => &e.class,
            Encoding::Subclass(e) => &e.subclass,
            Encoding::Species(e)
            | Encoding::Background(e)
            | Encoding::Feat(e)
            | Encoding::MasteryProperty(e)
            | Encoding::Spell(e) => &e.id,
        }
    }

    /// The hash of its record's Upstream record that it was reviewed against (ADR-0031).
    pub fn reviewed(&self) -> Option<ContentHash> {
        match self {
            Encoding::Class(e) => e.reviewed,
            Encoding::Subclass(e) => e.reviewed,
            Encoding::Species(e)
            | Encoding::Background(e)
            | Encoding::Feat(e)
            | Encoding::MasteryProperty(e)
            | Encoding::Spell(e) => e.reviewed,
        }
    }

    /// Each feature it declares unmodelled, as `(feature, reason)`, in the order declared.
    /// An encoding that declares any is a Partial encoding.
    pub fn unmodelled(&self) -> Vec<(&str, &str)> {
        match self {
            Encoding::Class(e) => pairs(&e.unmodelled),
            Encoding::Subclass(e) => pairs(&e.unmodelled),
            Encoding::Species(e)
            | Encoding::Background(e)
            | Encoding::Feat(e)
            | Encoding::MasteryProperty(e)
            | Encoding::Spell(e) => pairs(&e.unmodelled),
        }
    }
}

/// A feature an encoding declares unmodelled, with or without a level.
trait Declared {
    fn feature(&self) -> &str;
    fn reason(&self) -> &str;
}

impl Declared for Unmodelled {
    fn feature(&self) -> &str {
        &self.feature
    }
    fn reason(&self) -> &str {
        &self.reason
    }
}

impl Declared for LevelUnmodelled {
    fn feature(&self) -> &str {
        &self.feature
    }
    fn reason(&self) -> &str {
        &self.reason
    }
}

/// Each of `unmodelled` as `(feature, reason)`.
fn pairs<U: Declared>(unmodelled: &[U]) -> Vec<(&str, &str)> {
    (unmodelled.iter())
        .map(|u| (u.feature(), u.reason()))
        .collect()
}

/// What a class grants at each level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassEncoding {
    /// The class record this encodes.
    pub class: ContentId,
    /// The hash of its record's Upstream record that it was reviewed against: present
    /// exactly when the record has one (ADR-0031).
    #[serde(default)]
    pub reviewed: Option<ContentHash>,
    pub features: Vec<LevelFeature>,
    /// The class's spell slots, if it casts with them.
    #[serde(default)]
    pub spellcasting: Option<Spellcasting>,
    /// The damage-relevant features it does not model; any makes it a Partial encoding.
    #[serde(default)]
    pub unmodelled: Vec<LevelUnmodelled>,
}

/// What a subclass grants at each level of its class.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubclassEncoding {
    /// The subclass record this encodes.
    pub subclass: ContentId,
    /// The hash of its record's Upstream record that it was reviewed against: present
    /// exactly when the record has one (ADR-0031).
    #[serde(default)]
    pub reviewed: Option<ContentHash>,
    /// Each feature's level is a level in the subclass's class.
    pub features: Vec<LevelFeature>,
    /// The damage-relevant features it does not model, each at a level in the subclass's
    /// class; any makes it a Partial encoding.
    #[serde(default)]
    pub unmodelled: Vec<LevelUnmodelled>,
}

/// A class's spell slot table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spellcasting {
    /// Where the table comes from (ADR-0007).
    pub citation: Citation,
    /// The slots at each class level: entry `class level − 1` lists the slots of each
    /// spell level, from level 1. A Build past the table's last level does not compile.
    pub slots: Vec<Vec<u8>>,
}

/// A feature gained at a class level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelFeature {
    /// The class level that grants it, from 1.
    pub level: u8,
    pub name: String,
    /// Where this feature's mechanics come from (ADR-0007).
    pub citation: Citation,
    pub riders: Vec<Rider>,
    #[serde(default)]
    pub grants: Vec<Grant>,
    /// The spells it grants, by Content ID: each spell's features are gained with it, in
    /// order, after its own. Each must be a spell in the pack, or the pack does not load.
    #[serde(default)]
    pub spells: Vec<ContentId>,
}

/// What a record without levels grants: its features, all at once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeaturesEncoding {
    /// The record this encodes; its kind matches the encoding's variant.
    pub id: ContentId,
    /// The hash of its record's Upstream record that it was reviewed against: present
    /// exactly when the record has one (ADR-0031).
    #[serde(default)]
    pub reviewed: Option<ContentHash>,
    /// Where the record as a whole was read from (ADR-0007). An empty Encoding, one with
    /// no features, carries it as the cited claim that the record changes no damage (spec
    /// #152, story 3); `mm-rules-2024`'s `encodings` test requires it there.
    #[serde(default)]
    pub citation: Option<Citation>,
    pub features: Vec<Feature>,
    /// The damage-relevant features it does not model; any makes it a Partial encoding.
    #[serde(default)]
    pub unmodelled: Vec<Unmodelled>,
}

/// A feature of a record without levels: a species trait, a feat, a mastery property, a
/// spell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feature {
    pub name: String,
    /// Where this feature's mechanics come from (ADR-0007).
    pub citation: Citation,
    pub riders: Vec<Rider>,
    #[serde(default)]
    pub grants: Vec<Grant>,
}

/// A damage-relevant feature of a record without levels that its encoding does not model,
/// as the engine cannot yet express it (GLOSSARY.md, **Partial encoding**).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unmodelled {
    /// The feature, named in our own words; no two of an encoding's are the same.
    pub feature: String,
    /// What the engine lacks to model it; never empty.
    pub reason: String,
}

/// A damage-relevant feature gained at a class level that its encoding does not model, as
/// [`Unmodelled`] is for a record without levels.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LevelUnmodelled {
    /// The class level that grants it, from 1.
    pub level: u8,
    /// The feature, named in our own words; no two of an encoding's are the same.
    pub feature: String,
    /// What the engine lacks to model it; never empty.
    pub reason: String,
}

/// A Partial encoding a Build read, with the features it declares unmodelled that the
/// Build has, in the order declared. A result names each, so its reader knows which of its
/// numbers leave something out; no fingerprint covers it, as it changes no number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PartialRead {
    /// The record the encoding encodes.
    pub id: ContentId,
    pub unmodelled: Vec<String>,
}

/// A standing change to how the character attacks, rather than an effect at a stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Grant {
    /// The Attack action makes this many attacks; the highest grant wins.
    ExtraAttack(u8),
    /// The mastery property of each weapon in the Loadout applies to its attacks.
    WeaponMastery,
}

/// An effect that applies at a stage of resolving an attack, when its predicate holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rider {
    pub on: Stage,
    #[serde(default)]
    pub when: Option<Pred>,
    #[serde(default)]
    pub limit: Option<Limit>,
    /// What applying it spends.
    #[serde(default)]
    pub costs: Vec<Cost>,
    /// Whether applying it is the player's choice: a Policy decision (ADR-0014).
    #[serde(default)]
    pub optional: bool,
    pub effect: Op,
}

/// The fixed resolution stages of an attack (ADR-0011).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Stage {
    /// The attack hits, crit or not: a crit is a hit.
    AttackHit,
    /// The attack crits.
    AttackCrit,
    AttackMiss,
}

/// A test over the facts of an attack, and over the active Rulings.
///
/// `All` and `Any` test their parts in order and stop once the answer is known, so a
/// Ruling placed after a part that settles it is not read (ADR-0052).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pred {
    Fact(Fact),
    /// The active Rulings choose this option of this Ruling (ADR-0006). The pack checks
    /// both exist when it loads.
    Ruling(RulingId, RulingOptionId),
    All(Vec<Pred>),
    Any(Vec<Pred>),
    Not(Box<Pred>),
}

/// A fact about an attack. It declares no metamorphic relation of its own
/// (`mm_testkit::relations` says why).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fact {
    /// The attack's weapon has this property.
    WeaponProperty(WeaponProperty),
    /// The attack's weapon is a Ranged weapon; `Not` it for a Melee one.
    RangedWeapon,
    /// The attack is made as part of the Attack action.
    AttackAction,
}

/// How often a rider may apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Limit {
    OncePerTurn,
}

/// What applying a rider spends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cost {
    /// The turn's Bonus Action.
    BonusAction,
    /// One spell slot of any level the character has, counted against the Ruleset's
    /// spend cap for spell slots (the one-slot rule in 2024).
    SpellSlot,
}

/// What a rider does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Op {
    /// Flat damage added to the attack's damage.
    FlatDamage(i32),
    /// Damage equal to the character's proficiency bonus.
    ProficiencyBonusDamage,
    /// Damage equal to the attack's ability modifier.
    AbilityModifierDamage,
    /// Damage dice added to the attack's damage, doubled on a crit or not as `crit` says.
    /// A minimum die roll leaves them alone, as it changes only the weapon's own dice. Its
    /// rider declares the metamorphic relations any damage rider does (`mm-testkit`'s
    /// `relations` module doc), as a crit pays at least a hit either way.
    DamageDice {
        dice: DiceTerm,
        #[serde(default)]
        crit: CritDice,
    },
    /// Each weapon damage die that rolls lower than this counts as this.
    MinimumDieRoll(u32),
    /// One attack with the same weapon as a Bonus Action, taken immediately after this
    /// stage or not at all.
    BonusActionAttack,
    /// Damage dice that grow with the spell slot spent: `dice` with a level-1 slot, and
    /// `per_level_above_1` more for each level above 1, doubled on a crit or not as `crit`
    /// says. The rider must cost a [`Cost::SpellSlot`].
    SlotDice {
        dice: DiceTerm,
        per_level_above_1: DiceTerm,
        #[serde(default)]
        crit: CritDice,
    },
    /// The next attack roll, this turn or the next, has advantage.
    AdvantageOnNextAttack,
}

/// What a crit does to a rider's damage dice. Whether a feature's dice are the attack's,
/// which a crit doubles, can be a disputed reading (research 02 §8, E1 and E2); an
/// encoding that reads one writes a rider for each option, each under the Ruling that
/// chooses it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CritDice {
    /// A crit doubles them, as it does every damage die of the attack.
    #[default]
    Doubled,
    /// A crit rolls them once, as a hit does.
    Undoubled,
}

impl CritDice {
    /// How many times a crit rolls the dice.
    pub fn times(self) -> u32 {
        match self {
            CritDice::Doubled => 2,
            CritDice::Undoubled => 1,
        }
    }
}
