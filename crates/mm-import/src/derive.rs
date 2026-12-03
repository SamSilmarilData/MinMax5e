//! Corpus JSON → resolved records (architecture §8): each kind `mm_core::records` has, with
//! its Content ID (ADR-0008), its Upstream record's key, and the hash of its canonical
//! form (ADR-0031).
//!
//! What each kind reads, by 5e.tools key (research 08 §4.1):
//!
//! - `class`: `featProgression` (one feat slot per count, its categories mapped) and every
//!   `classFeatures` reference named "Ability Score Improvement" (a General or Origin slot
//!   at its level) give the feat slots; the least level of a reference marked
//!   `gainSubclassFeature` is the subclass level. Its hash covers its `classFeature`
//!   records.
//! - `subclass`: its class, by `className` and `classSource`; it is keyed and slugged by
//!   `shortName`. Its hash covers its `subclassFeature` records.
//! - `race` (a species) and `itemMastery` (a mastery property): name and source only.
//! - `background`: the abilities its `ability` choices name, and the Origin feat in `feats`.
//! - `feat`: `category`, `prerequisite`'s levels and ability scores (other prerequisites,
//!   such as a feature, are not modelled), `ability`'s increase, `repeatable`.
//! - `baseitem` with `weapon: true` or a `weaponCategory` (two XPHB staffs have only the
//!   category): `dmg1`, the Heavy, Light, Two-Handed and Thrown properties (the others are
//!   not modelled yet, `mm_core::records::WeaponProperty`), `type` (a Ranged weapon's is
//!   `R`), `mastery`.
//! - `spell`: `level`. Its casting time, components and damage are what its encoding
//!   states, reviewed against the record's hash (ADR-0002's amendment, ADR-0031).
//!
//! It runs on the records the `select` module kept, the 2024 ones and the Legacy-compatible
//! 2014 ones, and gives each a `2024:` Content ID. A subclass belongs to the kept class
//! its `className` and `classSource` name, or else, a Legacy-compatible one, to the 2024
//! version of its class ([`Gathered::version_2024`]). A background's feat and a weapon's mastery
//! resolve to the kept record whose key they name, compared case-insensitively. Errors
//! name the record's key, never its text.

use std::collections::BTreeSet;

use mm_core::kind::{
    Background, Class, Feat, Item, Kind, MasteryProperty, Species, Spell, Subclass,
};
use mm_core::records::{
    AbilityIncrease, AbilityMinimum, BackgroundRecord, ClassRecord, DiceTerm, FeatCategory,
    FeatRecord, FeatSlot, IncreaseAlternative, NamedRecord, Prerequisite, Record, SpellRecord,
    SubclassRecord, WeaponProperty, WeaponRecord,
};
use mm_core::{Ability, ContentId, UpstreamKey, UpstreamRecord};
use serde_json::{Map, Value};

use crate::ImportError;
use crate::canonical::record_hash;
use crate::rulesets::{RULESET_2024, Rulesets};
use crate::versions;

/// Every record of the kinds the import reads, gathered from all the Corpus files.
#[derive(Debug, Default)]
pub struct Gathered {
    pub(crate) class: Vec<Value>,
    pub(crate) subclass: Vec<Value>,
    pub(crate) class_feature: Vec<Value>,
    pub(crate) subclass_feature: Vec<Value>,
    pub(crate) race: Vec<Value>,
    pub(crate) background: Vec<Value>,
    pub(crate) feat: Vec<Value>,
    pub(crate) baseitem: Vec<Value>,
    pub(crate) item_mastery: Vec<Value>,
    pub(crate) spell: Vec<Value>,
    /// How many bases of records with `_versions` were left out.
    pub(crate) versioned_bases: usize,
}

impl Gathered {
    /// Adds a Corpus file's records, each of a source `rulesets` lists with its `_versions`
    /// resolved (the `versions` module) into its versions alone: its base, a species with
    /// no lineage chosen or Magic Initiate with no spell list, is no choice of its own, as
    /// a character chooses a version (the owner's ruling on #171), so it is left out and
    /// counted. A record of an unlisted source is added as it is,
    /// to be counted as ignored: its versions may build on a `_copy`, which is not
    /// resolved. Keys the import does not read, such as `_meta`, the fixtures' `_fixture`
    /// marker or `itemProperty`, are skipped.
    ///
    /// # Errors
    /// If a listed record's `_versions` cannot be resolved.
    pub fn add(
        &mut self,
        file: Map<String, Value>,
        rulesets: &Rulesets,
    ) -> Result<(), ImportError> {
        let mut bases = 0;
        for (key, value) in file {
            let Value::Array(records) = value else {
                continue;
            };
            if let Some((_, list)) = self.lists_mut().into_iter().find(|(kind, _)| *kind == key) {
                for record in records {
                    let source = record.get("source").and_then(Value::as_str);
                    if source.and_then(|s| rulesets.ruleset(s)).is_some() {
                        let mut resolved = versions::resolve(record)?;
                        if resolved.len() > 1 {
                            resolved.remove(0);
                            bases += 1;
                        }
                        list.extend(resolved);
                    } else {
                        list.push(record);
                    }
                }
            }
        }
        self.versioned_bases += bases;
        Ok(())
    }

    /// Each list, with the 5e.tools key its records are gathered from.
    pub(crate) fn lists_mut(&mut self) -> [(&'static str, &mut Vec<Value>); 10] {
        [
            ("class", &mut self.class),
            ("subclass", &mut self.subclass),
            ("classFeature", &mut self.class_feature),
            ("subclassFeature", &mut self.subclass_feature),
            ("race", &mut self.race),
            ("background", &mut self.background),
            ("feat", &mut self.feat),
            ("baseitem", &mut self.baseitem),
            ("itemMastery", &mut self.item_mastery),
            ("spell", &mut self.spell),
        ]
    }

    /// The kept class named `class_name`, compared case-insensitively: once the `select`
    /// module has applied the class scope, the 2024 version of a 2014 class of that name.
    pub(crate) fn version_2024(&self, class_name: &str) -> Option<&Value> {
        (self.class.iter()).find(|class| field_is(class, "name", class_name))
    }

    /// The records for the 2024 pack, by kind in [`Record`]'s order and by Content ID
    /// within a kind.
    pub fn derive(&self) -> Result<Vec<Record>, ImportError> {
        let cx = Deriver { gathered: self };
        let mut records = Vec::new();
        let mut kind = |derived: Vec<Record>| {
            let mut derived = derived;
            derived.sort_by(|a, b| a.id().as_str().cmp(b.id().as_str()));
            records.extend(derived);
        };
        kind(each(&self.class, |r| r.class(&self.class_feature))?);
        kind(each(&self.subclass, |r| {
            cx.subclass(r, &self.subclass_feature)
        })?);
        kind(each(&self.race, |r| {
            Ok(Record::Species(r.named::<Species>()?))
        })?);
        kind(each(&self.background, |r| cx.background(r))?);
        kind(each(&self.feat, Upstream::feat)?);
        kind(each(&self.item_mastery, |r| {
            Ok(Record::MasteryProperty(r.named::<MasteryProperty>()?))
        })?);
        let weapons = (self.baseitem.iter()).filter(|r| is_weapon(r));
        kind(each(weapons, |r| cx.weapon(r))?);
        kind(each(&self.spell, Upstream::spell)?);
        Ok(records)
    }
}

/// One Upstream record being derived: its JSON and its key.
struct Upstream<'a> {
    json: &'a Value,
    key: String,
}

impl Upstream<'_> {
    fn error(&self, reason: impl Into<String>) -> ImportError {
        ImportError::Record {
            key: self.key.clone(),
            reason: reason.into(),
        }
    }

    fn str(&self, field: &str) -> Result<&str, ImportError> {
        self.json
            .get(field)
            .and_then(Value::as_str)
            .ok_or_else(|| self.error(format!("has no string `{field}`")))
    }

    fn get(&self, field: &str) -> Option<&Value> {
        self.json.get(field)
    }

    /// The Content ID `2024:<kind>/<path>|<source>`, `path` being slugs joined by `/`.
    fn id<K: Kind>(&self, slugs: &[&str], source: &str) -> Result<ContentId, ImportError> {
        let path: Vec<String> = slugs.iter().map(|name| slug(name)).collect();
        let text = format!(
            "{RULESET_2024}:{}/{}|{}",
            K::NAME,
            path.join("/"),
            source.to_ascii_lowercase()
        );
        ContentId::parse(&text)
            .map_err(|_| self.error(format!("gives `{text}`, which is not a Content ID")))
    }

    /// Its Upstream record: its key, and the hash of it and the records it covers.
    fn upstream_record(&self, covered: &[&Value]) -> Result<Option<UpstreamRecord>, ImportError> {
        let key =
            UpstreamKey::parse(&self.key).map_err(|_| self.error("is not keyed `Name|SOURCE`"))?;
        Ok(Some(UpstreamRecord {
            key,
            hash: record_hash(self.json, covered),
        }))
    }

    /// The Content ID of the record among `records` whose key a `Name|SOURCE` reference
    /// names, compared case-insensitively as 5e.tools' references are.
    fn reference<K: Kind>(
        &self,
        records: &[Value],
        reference: &str,
    ) -> Result<ContentId, ImportError> {
        let target = (records.iter())
            .find(|json| key_of(json).eq_ignore_ascii_case(reference))
            .ok_or_else(|| {
                self.error(format!(
                    "refers to `{reference}`, which is no {} the import keeps",
                    K::NAME
                ))
            })?;
        let target = Upstream {
            json: target,
            key: reference.to_owned(),
        };
        self.id::<K>(&[target.str("name")?], target.str("source")?)
    }

    fn named<K: Kind>(&self) -> Result<NamedRecord, ImportError> {
        let name = self.str("name")?;
        Ok(NamedRecord {
            id: self.id::<K>(&[name], self.str("source")?)?,
            name: name.to_owned(),
            upstream: self.upstream_record(&[])?,
        })
    }

    fn class(&self, features: &[Value]) -> Result<Record, ImportError> {
        let (name, source) = (self.str("name")?, self.str("source")?);
        let covered: Vec<&Value> = (features.iter())
            .filter(|f| field_is(f, "className", name) && field_is(f, "classSource", source))
            .collect();
        let references =
            (self.get("classFeatures").and_then(Value::as_array)).map_or(&[][..], Vec::as_slice);
        let mut subclass_level = None;
        let mut feat_slots = feat_progression(self)?;
        for reference in references {
            let (text, gains_subclass) = match reference {
                Value::String(text) => (text.as_str(), false),
                Value::Object(object) => (
                    object
                        .get("classFeature")
                        .and_then(Value::as_str)
                        .ok_or_else(|| {
                            self.error("has a class feature reference without `classFeature`")
                        })?,
                    object.get("gainSubclassFeature").and_then(Value::as_bool) == Some(true),
                ),
                _ => return Err(self.error("has a class feature reference of the wrong type")),
            };
            // `Name|Class|ClassSource|Level[|Source]` (research 08 §3.4).
            let parts: Vec<&str> = text.split('|').collect();
            let level = (parts.get(3).and_then(|l| l.parse::<u8>().ok())).ok_or_else(|| {
                self.error(format!("refers to class feature `{text}` with no level"))
            })?;
            if gains_subclass {
                subclass_level = Some(subclass_level.map_or(level, |l: u8| l.min(level)));
            }
            if parts[0].eq_ignore_ascii_case("Ability Score Improvement") {
                feat_slots.push(FeatSlot {
                    level,
                    categories: vec![FeatCategory::General, FeatCategory::Origin],
                });
            }
        }
        feat_slots.sort_by_key(|slot| slot.level);
        Ok(Record::Class(ClassRecord {
            id: self.id::<Class>(&[name], source)?,
            name: name.to_owned(),
            upstream: self.upstream_record(&covered)?,
            subclass_level,
            feat_slots,
        }))
    }

    fn feat(&self) -> Result<Record, ImportError> {
        let category = match self.get("category").and_then(Value::as_str) {
            Some(code) => category(code),
            None => None,
        };
        let name = self.str("name")?;
        Ok(Record::Feat(FeatRecord {
            id: self.id::<Feat>(&[name], self.str("source")?)?,
            name: name.to_owned(),
            upstream: self.upstream_record(&[])?,
            category,
            prerequisite: prerequisite(self)?,
            ability_increase: ability_increase(self)?,
            repeatable: self.get("repeatable").and_then(Value::as_bool) == Some(true),
        }))
    }

    fn spell(&self) -> Result<Record, ImportError> {
        let name = self.str("name")?;
        let level = (self.get("level").and_then(Value::as_u64))
            .and_then(|level| u8::try_from(level).ok())
            .filter(|level| *level <= 9)
            .ok_or_else(|| self.error("has no `level` from 0 to 9"))?;
        Ok(Record::Spell(SpellRecord {
            id: self.id::<Spell>(&[name], self.str("source")?)?,
            name: name.to_owned(),
            upstream: self.upstream_record(&[])?,
            level,
        }))
    }
}

struct Deriver<'a> {
    /// The records references resolve against.
    gathered: &'a Gathered,
}

/// `derive` on every record of `records`, each as an [`Upstream`] record.
fn each<'v>(
    records: impl IntoIterator<Item = &'v Value>,
    derive: impl Fn(&Upstream<'v>) -> Result<Record, ImportError>,
) -> Result<Vec<Record>, ImportError> {
    (records.into_iter())
        .map(|json| {
            derive(&Upstream {
                json,
                key: key_of(json),
            })
        })
        .collect()
}

impl Deriver<'_> {
    fn subclass(&self, upstream: &Upstream<'_>, features: &[Value]) -> Result<Record, ImportError> {
        let short = upstream.str("shortName")?;
        let source = upstream.str("source")?;
        let class_name = upstream.str("className")?;
        // Required too: with `className`, it gives the class key.
        upstream.str("classSource")?;
        let class_key = class_key(upstream.json);
        let class = (self.gathered.class.iter())
            .find(|class| key_of(class).eq_ignore_ascii_case(&class_key))
            .or_else(|| self.gathered.version_2024(class_name))
            .ok_or_else(|| upstream.error("belongs to no class the import keeps"))?;
        let class = Upstream {
            json: class,
            key: key_of(class),
        };
        let covered: Vec<&Value> = (features.iter())
            .filter(|f| is_feature_of(upstream.json, f))
            .collect();
        Ok(Record::Subclass(SubclassRecord {
            id: upstream.id::<Subclass>(&[class.str("name")?, short], source)?,
            name: upstream.str("name")?.to_owned(),
            upstream: upstream.upstream_record(&covered)?,
            class: upstream.id::<Class>(&[class.str("name")?], class.str("source")?)?,
        }))
    }

    fn background(&self, upstream: &Upstream<'_>) -> Result<Record, ImportError> {
        let mut abilities = Vec::new();
        for choice in array(upstream.get("ability")) {
            let from = (choice.pointer("/choose/weighted/from"))
                .or_else(|| choice.pointer("/choose/from"));
            let names: Vec<&str> = match from {
                Some(from) => array(Some(from)).iter().filter_map(Value::as_str).collect(),
                None => choice
                    .as_object()
                    .map_or_else(Vec::new, |o| o.keys().map(String::as_str).collect()),
            };
            for name in names {
                let ability = ability(name)
                    .ok_or_else(|| upstream.error(format!("names ability `{name}`")))?;
                if !abilities.contains(&ability) {
                    abilities.push(ability);
                }
            }
        }
        let feats: Vec<&str> = (array(upstream.get("feats")).iter())
            .filter_map(Value::as_object)
            .flat_map(|o| o.iter().filter(|(_, v)| v.as_bool() == Some(true)))
            .map(|(k, _)| k.as_str())
            .collect();
        let feat = match feats.as_slice() {
            [] => None,
            [reference] => Some(upstream.reference::<Feat>(&self.gathered.feat, reference)?),
            _ => return Err(upstream.error("grants more than one feat")),
        };
        let name = upstream.str("name")?;
        Ok(Record::Background(BackgroundRecord {
            id: upstream.id::<Background>(&[name], upstream.str("source")?)?,
            name: name.to_owned(),
            upstream: upstream.upstream_record(&[])?,
            abilities,
            feat,
        }))
    }

    fn weapon(&self, upstream: &Upstream<'_>) -> Result<Record, ImportError> {
        let dice = upstream.str("dmg1")?;
        // A flat amount, such as a blowgun's 1, is that many one-sided dice.
        let (count, sides) = dice.split_once('d').unwrap_or((dice, "1"));
        let damage = (count.parse().ok())
            .zip(sides.parse().ok())
            .map(|(count, sides)| DiceTerm { count, sides })
            .ok_or_else(|| {
                upstream.error(format!(
                    "has damage `{dice}`, not `<count>d<sides>` or `<n>`"
                ))
            })?;
        let properties = (array(upstream.get("property")).iter())
            .filter_map(Value::as_str)
            .filter_map(|code| match code.split('|').next() {
                Some("H") => Some(WeaponProperty::Heavy),
                Some("L") => Some(WeaponProperty::Light),
                Some("2H") => Some(WeaponProperty::TwoHanded),
                Some("T") => Some(WeaponProperty::Thrown),
                _ => None,
            })
            .collect();
        let masteries: Vec<&str> = (array(upstream.get("mastery")).iter())
            .filter_map(Value::as_str)
            .collect();
        let mastery_property = match masteries.as_slice() {
            [] => None,
            [reference] => Some(
                upstream.reference::<MasteryProperty>(&self.gathered.item_mastery, reference)?,
            ),
            _ => return Err(upstream.error("has more than one mastery property")),
        };
        let name = upstream.str("name")?;
        Ok(Record::Weapon(WeaponRecord {
            id: upstream.id::<Item>(&[name], upstream.str("source")?)?,
            name: name.to_owned(),
            upstream: upstream.upstream_record(&[])?,
            damage,
            properties,
            ranged: upstream.str("type")?.split('|').next() == Some("R"),
            mastery_property,
        }))
    }
}

/// An Upstream record's key, as 5e.tools writes it: `Name|SOURCE`, and a subclass's
/// `ShortName|ClassName|ClassSource|SOURCE` (research 08 §3.2). Missing parts are left
/// empty, which [`UpstreamKey::parse`] then refuses, naming the record as best it can.
pub(crate) fn key_of(json: &Value) -> String {
    let field = |name: &str| json.get(name).and_then(Value::as_str).unwrap_or_default();
    if json.get("shortName").is_some() && json.get("className").is_some() {
        format!(
            "{}|{}|{}|{}",
            field("shortName"),
            field("className"),
            field("classSource"),
            field("source")
        )
    } else {
        format!("{}|{}", field("name"), field("source"))
    }
}

/// The `Name|SOURCE` key of the class a subclass or feature belongs to, from its
/// `className` and `classSource`.
pub(crate) fn class_key(json: &Value) -> String {
    format!(
        "{}|{}",
        str_field(json, "className"),
        str_field(json, "classSource")
    )
}

/// `json`'s string `field`, or "" if it has none.
pub(crate) fn str_field<'v>(json: &'v Value, field: &str) -> &'v str {
    json.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Whether `feature` is one of `subclass`'s features: its `className`, `classSource`,
/// `subclassShortName` and `subclassSource` are the subclass's `className`, `classSource`,
/// `shortName` and `source`, ignoring case.
pub(crate) fn is_feature_of(subclass: &Value, feature: &Value) -> bool {
    [
        ("className", "className"),
        ("classSource", "classSource"),
        ("subclassShortName", "shortName"),
        ("subclassSource", "source"),
    ]
    .into_iter()
    .all(|(field, of)| str_field(feature, field).eq_ignore_ascii_case(str_field(subclass, of)))
}

/// A name as a Content ID slug: lower case, each run of other characters one `-`
/// (research 08 §5.2).
pub(crate) fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_end_matches('-').to_owned()
}

/// Whether `json`'s `field` is `expected`, ignoring case.
fn field_is(json: &Value, field: &str, expected: &str) -> bool {
    json.get(field)
        .and_then(Value::as_str)
        .is_some_and(|v| v.eq_ignore_ascii_case(expected))
}

/// Whether a base item is a weapon: flagged `weapon`, or carrying a weapon category, as
/// XPHB's two staffs do without the flag (#168).
fn is_weapon(item: &Value) -> bool {
    item.get("weapon").and_then(Value::as_bool) == Some(true)
        || item.get("weaponCategory").is_some()
}

fn array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn ability(code: &str) -> Option<Ability> {
    Some(match code {
        "str" => Ability::Str,
        "dex" => Ability::Dex,
        "con" => Ability::Con,
        "int" => Ability::Int,
        "wis" => Ability::Wis,
        "cha" => Ability::Cha,
        _ => return None,
    })
}

/// A feat category code, e.g. `FS:P` (a Paladin's fighting style), as a category; an Epic
/// Boon (`EB`) and unknown codes have none.
fn category(code: &str) -> Option<FeatCategory> {
    match code.split(':').next() {
        Some("G") => Some(FeatCategory::General),
        Some("O") => Some(FeatCategory::Origin),
        Some("FS") => Some(FeatCategory::FightingStyle),
        _ => None,
    }
}

/// The feat slots `featProgression` grants: `count` slots at each level of its
/// `progression`, taking the categories it lists that have a [`FeatCategory`].
fn feat_progression(upstream: &Upstream<'_>) -> Result<Vec<FeatSlot>, ImportError> {
    let mut slots = Vec::new();
    for entry in array(upstream.get("featProgression")) {
        let categories: BTreeSet<FeatCategory> = (array(entry.get("category")).iter())
            .filter_map(Value::as_str)
            .filter_map(category)
            .collect();
        if categories.is_empty() {
            continue;
        }
        let progression = (entry.get("progression").and_then(Value::as_object))
            .ok_or_else(|| upstream.error("has a feat progression without `progression`"))?;
        for (level, count) in progression {
            let level: u8 = (level.parse().ok())
                .ok_or_else(|| upstream.error(format!("has feat progression level `{level}`")))?;
            for _ in 0..count.as_u64().unwrap_or(0) {
                slots.push(FeatSlot {
                    level,
                    categories: categories.iter().copied().collect(),
                });
            }
        }
    }
    Ok(slots)
}

/// `prerequisite`, an array of alternatives: the level they share, and every ability
/// score they ask for as one "at least `score` in one of these" (Dual Wielder's
/// `[{level: 4, ability: [{str: 13}]}, {level: 4, ability: [{dex: 13}]}]`).
fn prerequisite(upstream: &Upstream<'_>) -> Result<Prerequisite, ImportError> {
    let alternatives = array(upstream.get("prerequisite"));
    let levels: BTreeSet<Option<u64>> = (alternatives.iter())
        .map(|alt| alt.get("level").and_then(Value::as_u64))
        .collect();
    let level = match levels.into_iter().collect::<Vec<_>>().as_slice() {
        [] | [None] => None,
        [Some(level)] => Some(
            u8::try_from(*level)
                .map_err(|_| upstream.error("has a prerequisite level past 255"))?,
        ),
        _ => return Err(upstream.error("has prerequisite alternatives with different levels")),
    };
    let mut abilities = Vec::new();
    let mut scores = BTreeSet::new();
    for alternative in alternatives {
        for choice in array(alternative.get("ability")) {
            for (code, score) in choice.as_object().into_iter().flatten() {
                let ability = ability(code)
                    .ok_or_else(|| upstream.error(format!("has prerequisite ability `{code}`")))?;
                abilities.push(ability);
                scores.insert(score.as_i64());
            }
        }
    }
    let ability = match scores.into_iter().collect::<Vec<_>>().as_slice() {
        [] => None,
        [Some(score)] => Some(AbilityMinimum {
            abilities,
            score: i32::try_from(*score)
                .map_err(|_| upstream.error("has an out-of-range prerequisite score"))?,
        }),
        _ => return Err(upstream.error("has prerequisite ability scores that differ")),
    };
    Ok(Prerequisite { level, ability })
}

/// `ability`: the increase's alternatives, each fixed (`{str: 1}`) or chosen (`{choose:
/// {from: [...], amount, count}}`, amount and count 1 by default), as XPHB's Ability Score
/// Improvement offers +2 to one ability or +1 to each of two.
fn ability_increase(upstream: &Upstream<'_>) -> Result<Option<AbilityIncrease>, ImportError> {
    let alternatives = (array(upstream.get("ability")).iter())
        .map(|alternative| increase_alternative(upstream, alternative))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((!alternatives.is_empty()).then_some(AbilityIncrease { alternatives }))
}

/// One alternative of an `ability` list.
fn increase_alternative(
    upstream: &Upstream<'_>,
    increase: &Value,
) -> Result<IncreaseAlternative, ImportError> {
    let (abilities, amount, count) = if let Some(choose) = increase.get("choose") {
        let abilities = (array(choose.get("from")).iter())
            .filter_map(Value::as_str)
            .map(|code| ability(code).ok_or_else(|| upstream.error(format!("increases `{code}`"))))
            .collect::<Result<Vec<_>, _>>()?;
        let number = |key: &str| choose.get(key).and_then(Value::as_i64).unwrap_or(1);
        (abilities, number("amount"), number("count"))
    } else {
        let fixed: Vec<(Ability, i64)> = (increase.as_object().into_iter().flatten())
            .filter_map(|(code, amount)| Some((ability(code)?, amount.as_i64()?)))
            .collect();
        match fixed.as_slice() {
            [(ability, amount)] => (vec![*ability], *amount, 1),
            _ => return Err(upstream.error("has a fixed increase to other than one ability")),
        }
    };
    let count = u8::try_from(count)
        .ok()
        .filter(|&count| count >= 1 && usize::from(count) <= abilities.len())
        .ok_or_else(|| upstream.error("chooses more abilities to increase than it lists"))?;
    Ok(IncreaseAlternative {
        abilities,
        amount: i32::try_from(amount)
            .map_err(|_| upstream.error("has an out-of-range ability increase"))?,
        count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_lower_case_with_one_dash_per_run_of_other_characters() {
        assert_eq!(slug("Test Warrior"), "test-warrior");
        assert_eq!(slug("Test's  Heavy--Hitter!"), "test-s-heavy-hitter");
        assert_eq!(slug(" Test Kin "), "test-kin");
    }

    #[test]
    fn only_a_listed_source_has_its_versions_resolved() {
        let rulesets = Rulesets::parse("classes = []\n[sources]\nTST = \"2024\"\n").unwrap();
        // A version replacing in a list its base lacks, as one built on an unresolved
        // `_copy` does.
        let record = |source: &str| {
            serde_json::json!({
                "name": "Test Kin", "source": source,
                "_versions": [{
                    "name": "Test Kin; Lineage", "source": source,
                    "_mod": {"entries": {"mode": "replaceArr", "replace": "x", "items": []}}
                }]
            })
        };
        let file = |source: &str| {
            let Value::Object(file) = serde_json::json!({"race": [record(source)]}) else {
                unreachable!()
            };
            file
        };
        let mut gathered = Gathered::default();
        gathered.add(file("TSTX"), &rulesets).unwrap();
        assert_eq!(gathered.race, [record("TSTX")]);
        assert!(gathered.add(file("TST"), &rulesets).is_err());
    }

    #[test]
    fn a_weapon_is_ranged_by_its_type_and_keeps_the_thrown_property() {
        // After the Dart and the Javelin: a Ranged and a Melee weapon, both Thrown.
        let weapon = |name: &str, kind: &str| {
            serde_json::json!({
                "name": name, "source": "TST", "type": kind, "weapon": true,
                "dmg1": "1d4", "property": ["F|TST", "T|TST"],
            })
        };
        let gathered = Gathered {
            baseitem: vec![weapon("Test Darts", "R|TST"), weapon("Test Javelin", "M")],
            ..Gathered::default()
        };
        let weapons: Vec<(String, bool, Vec<WeaponProperty>)> = (gathered.derive().unwrap())
            .into_iter()
            .map(|record| match record {
                Record::Weapon(w) => (w.name, w.ranged, w.properties),
                other => panic!("not a weapon: {other:?}"),
            })
            .collect();
        let thrown = vec![WeaponProperty::Thrown];
        assert_eq!(
            weapons,
            [
                ("Test Darts".to_owned(), true, thrown.clone()),
                ("Test Javelin".to_owned(), false, thrown),
            ]
        );
    }
}
