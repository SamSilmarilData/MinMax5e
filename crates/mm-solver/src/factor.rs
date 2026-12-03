//! Factor tables: the values of each Build factor, projected onto their kit contribution
//! and grouped into factor classes (ADR-0049). What each projection keeps, and why that is
//! enough, is argued in the [`lattice`](crate::lattice) module doc.

use std::collections::{BTreeMap, BTreeSet};

use mm_core::effect::{Grant, LevelFeature, Rider};
use mm_core::kind;
use mm_core::records::{DiceTerm, FeatSlot, WeaponProperty};
use mm_core::{ContentId, Level, Query, Ruleset};
use mm_load::{ClassDef, Pack};

/// A factor table: each factor class, by its projection, with its members.
pub(crate) type Table<K, M> = BTreeMap<K, BTreeSet<M>>;

/// The Query's required Content IDs a factor value names, as indices into `require`.
pub(crate) type Required = BTreeSet<usize>;

/// Gives each distinct value an index, in the order first seen: an ordered key for values
/// that can only be compared for equality.
#[derive(Debug)]
pub(crate) struct Interner<T> {
    seen: Vec<T>,
}

impl<T: PartialEq> Interner<T> {
    fn new() -> Interner<T> {
        Interner { seen: Vec::new() }
    }

    /// The index of `value`, the same for every equal value.
    pub(crate) fn index(&mut self, value: T) -> usize {
        if let Some(found) = self.seen.iter().position(|seen| *seen == value) {
            return found;
        }
        self.seen.push(value);
        self.seen.len() - 1
    }

    /// The value interned at `index`.
    ///
    /// # Panics
    /// If no value has that index.
    pub(crate) fn get(&self, index: usize) -> &T {
        &self.seen[index]
    }
}

/// What compile reads from one feature: its riders and grants, without its name, which
/// only labels the kit.
type Gains = (Vec<Rider>, Vec<Grant>);

/// What compile reads from a features encoding: each feature's [`Gains`], in order.
/// `None` if unencoded.
type Effects = Option<Vec<Gains>>;

/// What compile reads from a weapon: its dice, its properties, whether it is a Ranged
/// weapon and, through Weapon Mastery, its mastery property's effects.
#[derive(Debug, PartialEq)]
struct WeaponContribution {
    damage: DiceTerm,
    properties: Vec<WeaponProperty>,
    ranged: bool,
    mastery: Option<usize>,
}

/// What compile reads from a class and its subclass at one level: the features each
/// class level grants, the class's before the subclass's, and the class's slot table row.
#[derive(Debug, PartialEq)]
struct ClassContribution {
    /// Whether the class, the subclass if any, and every spell they grant by the level are
    /// encoded: compile refuses one that is not.
    encoded: bool,
    gained: Vec<Gains>,
    slots: SlotRow,
}

/// A class's slot table row at the level.
#[derive(Debug, Clone, PartialEq)]
enum SlotRow {
    /// The class does not cast with spell slots.
    NoSpellcasting,
    Row(Vec<u8>),
}

/// `class`'s slot table row at character `level`, or `None` if its table has no row there,
/// where compile refuses every Build of it.
fn slot_row(class: &ClassDef, level: Level) -> Option<SlotRow> {
    match class
        .encoding
        .as_ref()
        .and_then(|e| e.spellcasting.as_ref())
    {
        None => Some(SlotRow::NoSpellcasting),
        Some(casting) => casting
            .slots
            .get(level.index())
            .map(|row| SlotRow::Row(row.clone())),
    }
}

/// Whether `class`'s encoding reaches character `level`: whether, if it casts with spell
/// slots, its slot table has a row there. The class factor table leaves out a class that
/// does not, as legality is a filter where its columns first meet (spec #89, "Factors").
pub(crate) fn reaches(class: &ClassDef, level: Level) -> bool {
    slot_row(class, level).is_some()
}

/// The projection of a class with its subclass: its kit contribution, its feat slots up to
/// the level (which feats a Build may take), and the required Content IDs it names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ClassKey {
    contribution: usize,
    pub(crate) slots: usize,
    pub(crate) required: Required,
}

/// The projection of a species or weapon: its kit contribution and the required Content
/// IDs it names.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct ValueKey {
    contribution: usize,
    pub(crate) required: Required,
}

/// The projection of a background with its Origin feat: their kit contributions, the
/// Origin feat itself if a feat slot could take it again, and the required Content IDs
/// they name.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct BackgroundKey {
    pub(crate) background: usize,
    pub(crate) origin_feat: usize,
    pub(crate) taken: Option<ContentId>,
    pub(crate) required: Required,
}

/// One class with its subclass, if the level has one.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct ClassPick {
    pub class: ContentId,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subclasses: Vec<ContentId>,
}

/// Builds the factor tables of one Query, interning the contributions it projects onto.
#[derive(Debug)]
pub(crate) struct Projector<'q> {
    query: &'q Query,
    effects: Interner<Effects>,
    weapons: Interner<WeaponContribution>,
    classes: Interner<ClassContribution>,
    /// The feat slot lists, each one's index its id in a [`ClassKey`].
    slots: Interner<Vec<FeatSlot>>,
}

impl<'q> Projector<'q> {
    pub(crate) fn new(query: &'q Query) -> Projector<'q> {
        Projector {
            query,
            effects: Interner::new(),
            weapons: Interner::new(),
            classes: Interner::new(),
            slots: Interner::new(),
        }
    }

    /// The feat slots a [`ClassKey`] names.
    pub(crate) fn slot_list(&self, index: usize) -> &[FeatSlot] {
        self.slots.get(index)
    }

    /// The indices of the required Content IDs among `ids`.
    pub(crate) fn required<'a>(&self, ids: impl IntoIterator<Item = &'a ContentId>) -> Required {
        let ids: Vec<&ContentId> = ids.into_iter().collect();
        (0..)
            .zip(&self.query.require)
            .filter(|(_, wanted)| ids.contains(wanted))
            .map(|(index, _)| index)
            .collect()
    }

    /// Whether the Query forbids any of `ids`.
    pub(crate) fn forbids<'a>(&self, ids: impl IntoIterator<Item = &'a ContentId>) -> bool {
        ids.into_iter().any(|id| self.query.forbid.contains(id))
    }

    /// The interned effects of the species, background, feat or mastery property `id`.
    pub(crate) fn effects_of<R: Ruleset, K: mm_load::FeaturesKind>(
        &mut self,
        pack: &Pack<R>,
        id: &ContentId,
    ) -> usize {
        let effects = pack.features_def::<K>(id).and_then(|found| {
            pack[found].encoding.as_ref().map(|encoding| {
                encoding
                    .features
                    .iter()
                    .map(|feature| (feature.riders.clone(), feature.grants.clone()))
                    .collect()
            })
        });
        self.effects.index(effects)
    }

    /// The species factor table: every species the Query does not forbid.
    pub(crate) fn species<R: Ruleset>(&mut self, pack: &Pack<R>) -> Table<ValueKey, ContentId> {
        let mut table = Table::new();
        for def in pack.features_defs::<kind::Species>() {
            let id = &def.record.id;
            if self.forbids([id]) {
                continue;
            }
            let key = ValueKey {
                contribution: self.effects_of::<R, kind::Species>(pack, id),
                required: self.required([id]),
            };
            table
                .entry(key)
                .or_insert_with(BTreeSet::new)
                .insert(id.clone());
        }
        table
    }

    /// The Loadout factor table: every weapon the Query does not forbid. A weapon's mastery
    /// property is its one mastery pick.
    pub(crate) fn weapons<R: Ruleset>(&mut self, pack: &Pack<R>) -> Table<ValueKey, ContentId> {
        let mut table = Table::new();
        for weapon in pack.weapons() {
            if self.forbids([&weapon.id]) {
                continue;
            }
            let mastery = weapon
                .mastery_property
                .as_ref()
                .map(|property| self.effects_of::<R, kind::MasteryProperty>(pack, property));
            let contribution = self.weapons.index(WeaponContribution {
                damage: weapon.damage,
                properties: weapon.properties.clone(),
                ranged: weapon.ranged,
                mastery,
            });
            let key = ValueKey {
                contribution,
                required: self.required([&weapon.id]),
            };
            table
                .entry(key)
                .or_insert_with(BTreeSet::new)
                .insert(weapon.id.clone());
        }
        table
    }

    /// The class factor table: each class the Query allows whose encoding reaches its level
    /// ([`reaches`]), with each subclass it has at the level (none before its subclass
    /// level).
    pub(crate) fn classes<R: Ruleset>(&mut self, pack: &Pack<R>) -> Table<ClassKey, ClassPick> {
        let level = u8::from(self.query.level);
        let mut table = Table::new();
        for class in pack.classes() {
            let record = &class.record;
            let wanted = self.query.class.as_ref().is_none_or(|id| *id == record.id);
            if !wanted || self.forbids([&record.id]) {
                continue;
            }
            let Some(slot_row) = slot_row(class, self.query.level) else {
                continue;
            };
            let subclasses: Vec<Option<&mm_load::SubclassDef>> =
                if record.subclass_level.is_some_and(|from| level >= from) {
                    pack.subclasses()
                        .iter()
                        .filter(|sub| sub.record.class == record.id)
                        .map(Some)
                        .collect()
                } else {
                    vec![None]
                };
            let slots: Vec<FeatSlot> = record
                .feat_slots
                .iter()
                .filter(|slot| slot.level <= level)
                .cloned()
                .collect();
            let slots = self.slots.index(slots);
            for subclass in subclasses {
                let choice = ClassPick {
                    class: record.id.clone(),
                    subclasses: subclass
                        .map(|sub| sub.record.id.clone())
                        .into_iter()
                        .collect(),
                };
                if self.forbids(&choice.subclasses) {
                    continue;
                }
                let own = subclass.and_then(|sub| sub.encoding.as_ref());
                let gained = class_gains(
                    pack,
                    class.encoding.as_ref().map(|e| e.features.as_slice()),
                    own.map(|e| e.features.as_slice()),
                    level,
                );
                let contribution = ClassContribution {
                    encoded: class.encoding.is_some()
                        && subclass.is_none_or(|sub| sub.encoding.is_some())
                        && gained.is_some(),
                    gained: gained.unwrap_or_default(),
                    slots: slot_row.clone(),
                };
                let key = ClassKey {
                    contribution: self.classes.index(contribution),
                    slots,
                    required: self.required([&choice.class].into_iter().chain(&choice.subclasses)),
                };
                table
                    .entry(key)
                    .or_insert_with(BTreeSet::new)
                    .insert(choice);
            }
        }
        table
    }
}

/// The riders and grants a class at `level` gains, in the order compile gains them: at
/// each class level, the class's features of that level, then the subclass's, each
/// followed by the features of the spells it grants. `None` if a spell it grants is not
/// an encoded spell of `pack`, which compile refuses.
fn class_gains<R: Ruleset>(
    pack: &Pack<R>,
    class: Option<&[LevelFeature]>,
    subclass: Option<&[LevelFeature]>,
    level: u8,
) -> Option<Vec<Gains>> {
    let mut gained = Vec::new();
    for at in 1..=level {
        for feature in class
            .unwrap_or_default()
            .iter()
            .chain(subclass.unwrap_or_default())
            .filter(|feature| feature.level == at)
        {
            gained.push((feature.riders.clone(), feature.grants.clone()));
            for spell in &feature.spells {
                let found = pack.features_def::<kind::Spell>(spell)?;
                let encoding = pack[found].encoding.as_ref()?;
                gained.extend(
                    (encoding.features.iter())
                        .map(|feature| (feature.riders.clone(), feature.grants.clone())),
                );
            }
        }
    }
    Some(gained)
}
