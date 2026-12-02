//! Which gathered records enter the 2024 Rules Pack (ADR-0030), the steps between gathering
//! the Corpus and deriving records, in spec #150's pipeline order:
//!
//! 1. **Ruleset assignment.** A record whose source `rulesets.toml` does not list is
//!    ignored. Every other record's keys are checked against those the importer recognises
//!    for its kind (the drift report), and its `edition`, where it has one, must agree with
//!    its source's Ruleset (`one` is 2024, `classic` 2014), or the import fails.
//! 2. **Drops.** A subclass whose `_copy.classSource` differs from its `classSource` (5e.tools'
//!    synthetic copy of a subclass onto another edition's class), a class with `reskinOf`
//!    and the subclasses of such a class are dropped (research 08 §5.1).
//! 3. **Slugs.** Two 2024 classes whose names give one slug fail the import: their
//!    subclasses' Content IDs, `subclass/<class-slug>/<subclass-slug>|<source>`, could
//!    collide. Only the 2024 Ruleset is checked, as it is the only one written.
//! 4. **2014.** Records of 2014 sources are read up to here (Ruleset assignment, `edition`,
//!    drift) and then set aside: no 2014 pack is written yet.
//! 5. **Class scope.** Only the classes `rulesets.toml` lists are kept, each with its
//!    subclasses and their features; every species, background, feat, weapon and mastery
//!    property is kept.
//! 6. **`_copy`.** A record still kept, or a feature its class or subclass covers, that
//!    has a `_copy` fails the import: copies are not resolved yet, and XPHB has none
//!    (research 08 §3.3).
//!
//! Keys and sources compare case-insensitively, as 5e.tools' references do. Each step
//! counts what it leaves out in the [`Report`], which holds counts and keys only. Feature
//! records are not counted: their class or subclass is.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::ImportError;
use crate::derive::{Gathered, key_of, slug};
use crate::rulesets::{RULESET_2014, RULESET_2024, Rulesets};

/// What the selection left out of the pack, as counts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Records of a source `rulesets.toml` does not list, by source code (upper case).
    pub ignored: BTreeMap<String, usize>,
    /// Records of 2014 sources, by 5e.tools kind: read and checked, but not written.
    pub ruleset_2014: BTreeMap<String, usize>,
    pub dropped: Dropped,
    pub out_of_scope: OutOfScope,
    /// Records carrying a key the importer does not recognise, by `<kind>.<key>`.
    pub drift: BTreeMap<String, usize>,
}

/// Records dropped as 5e.tools' cross-edition copies and reskins (ADR-0030).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dropped {
    /// Subclasses whose `_copy.classSource` differs from their `classSource`.
    pub synthetic_copies: usize,
    /// Classes with `reskinOf`.
    pub reskins: usize,
    /// Subclasses of a class with `reskinOf`.
    pub reskin_subclasses: usize,
}

/// Records left out by the class scope.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OutOfScope {
    pub classes: usize,
    pub subclasses: usize,
}

/// The gathered records the 2024 pack is derived from, and what was left out.
///
/// # Errors
/// If a record's `edition` disagrees with its source's Ruleset, two 2024 classes share a
/// slug, the class scope lists a class the Corpus has no 2024 record of, or a kept record
/// has a `_copy`.
pub(crate) fn select(
    mut gathered: Gathered,
    rulesets: &Rulesets,
) -> Result<(Gathered, Report), ImportError> {
    let mut report = Report::default();
    assign_rulesets(&mut gathered, rulesets, &mut report)?;
    drop_copies_and_reskins(&mut gathered, &mut report);
    check_class_slugs(&gathered, rulesets)?;
    set_aside_2014(&mut gathered, rulesets, &mut report);
    class_scope(&mut gathered, rulesets, &mut report)?;
    refuse_copies(&mut gathered)?;
    Ok((gathered, report))
}

/// Whether records of 5e.tools kind `kind` are counted in the report (features are not).
fn counted(kind: &str) -> bool {
    kind != "classFeature" && kind != "subclassFeature"
}

fn source(json: &Value) -> &str {
    str_field(json, "source")
}

fn assign_rulesets(
    gathered: &mut Gathered,
    rulesets: &Rulesets,
    report: &mut Report,
) -> Result<(), ImportError> {
    for (kind, list) in gathered.lists_mut() {
        let mut kept = Vec::with_capacity(list.len());
        for json in list.drain(..) {
            let Some(ruleset) = rulesets.ruleset(source(&json)) else {
                if counted(kind) {
                    *(report.ignored)
                        .entry(source(&json).to_ascii_uppercase())
                        .or_default() += 1;
                }
                continue;
            };
            for key in json.as_object().into_iter().flat_map(|o| o.keys()) {
                if !recognised(kind, key) {
                    *report.drift.entry(format!("{kind}.{key}")).or_default() += 1;
                }
            }
            if let Some(edition) = json.get("edition") {
                let agrees = match edition.as_str() {
                    Some("one") => ruleset == RULESET_2024,
                    Some("classic") => ruleset == RULESET_2014,
                    _ => false,
                };
                if !agrees {
                    return Err(ImportError::Record {
                        key: key_of(&json),
                        reason: format!(
                            "has edition {edition}, but its source {} is in Ruleset {ruleset}",
                            source(&json)
                        ),
                    });
                }
            }
            kept.push(json);
        }
        *list = kept;
    }
    Ok(())
}

fn drop_copies_and_reskins(gathered: &mut Gathered, report: &mut Report) {
    let reskins: Vec<String> = (gathered.class.iter())
        .filter(|c| c.get("reskinOf").is_some())
        .map(key_of)
        .collect();
    gathered.class.retain(|c| c.get("reskinOf").is_none());
    report.dropped.reskins = reskins.len();
    gathered.subclass.retain(|s| {
        let class = class_key(s);
        if reskins.iter().any(|r| r.eq_ignore_ascii_case(&class)) {
            report.dropped.reskin_subclasses += 1;
            return false;
        }
        let copied_from = s.pointer("/_copy/classSource").and_then(Value::as_str);
        if copied_from.is_some_and(|from| !from.eq_ignore_ascii_case(str_field(s, "classSource"))) {
            report.dropped.synthetic_copies += 1;
            return false;
        }
        true
    });
}

fn check_class_slugs(gathered: &Gathered, rulesets: &Rulesets) -> Result<(), ImportError> {
    let mut seen: BTreeMap<String, String> = BTreeMap::new();
    for class in &gathered.class {
        if rulesets.ruleset(source(class)) != Some(RULESET_2024) {
            continue;
        }
        let key = key_of(class);
        let class_slug = slug(str_field(class, "name"));
        if let Some(first) = seen.get(&class_slug) {
            return Err(ImportError::Record {
                key,
                reason: format!(
                    "gives class slug `{class_slug}`, as {first} does: two classes of one \
                     Ruleset need different slugs"
                ),
            });
        }
        seen.insert(class_slug, key);
    }
    Ok(())
}

fn set_aside_2014(gathered: &mut Gathered, rulesets: &Rulesets, report: &mut Report) {
    for (kind, list) in gathered.lists_mut() {
        list.retain(|json| {
            let is_2014 = rulesets.ruleset(source(json)) == Some(RULESET_2014);
            if is_2014 && counted(kind) {
                *report.ruleset_2014.entry(kind.to_owned()).or_default() += 1;
            }
            !is_2014
        });
    }
}

/// Keeps the listed classes, their subclasses and the features of both.
fn class_scope(
    gathered: &mut Gathered,
    rulesets: &Rulesets,
    report: &mut Report,
) -> Result<(), ImportError> {
    for listed in rulesets.classes() {
        if !gathered
            .class
            .iter()
            .any(|c| key_of(c).eq_ignore_ascii_case(listed))
        {
            return Err(ImportError::Scope {
                key: listed.clone(),
            });
        }
    }
    let in_scope = |class: &str| {
        rulesets
            .classes()
            .iter()
            .any(|l| l.eq_ignore_ascii_case(class))
    };
    let before = gathered.class.len();
    gathered.class.retain(|c| in_scope(&key_of(c)));
    report.out_of_scope.classes = before - gathered.class.len();
    let before = gathered.subclass.len();
    gathered.subclass.retain(|s| in_scope(&class_key(s)));
    report.out_of_scope.subclasses = before - gathered.subclass.len();
    gathered.class_feature.retain(|f| in_scope(&class_key(f)));
    gathered
        .subclass_feature
        .retain(|f| in_scope(&class_key(f)));
    Ok(())
}

fn refuse_copies(gathered: &mut Gathered) -> Result<(), ImportError> {
    for (_, list) in gathered.lists_mut() {
        if let Some(copy) = list.iter().find(|json| json.get("_copy").is_some()) {
            return Err(ImportError::Record {
                key: key_of(copy),
                reason: "has a `_copy` in 2024 scope, and `_copy` is not resolved yet".to_owned(),
            });
        }
    }
    Ok(())
}

/// The `Name|SOURCE` key of the class a subclass or feature belongs to.
fn class_key(json: &Value) -> String {
    format!(
        "{}|{}",
        str_field(json, "className"),
        str_field(json, "classSource")
    )
}

fn str_field<'v>(json: &'v Value, field: &str) -> &'v str {
    json.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Whether the importer recognises `key` on a record of 5e.tools kind `kind`: it reads it,
/// or knows it as one it skips. The lists below follow the 5e.tools schema as research 08
/// §3–4 describes it, plus the keys the first import of the real Corpus reported, each of
/// which the schema documents (#161); a key outside them is drift.
fn recognised(kind: &str, key: &str) -> bool {
    let of_kind: &[&str] = match kind {
        "class" => CLASS_KEYS,
        "subclass" => SUBCLASS_KEYS,
        "classFeature" | "subclassFeature" => FEATURE_KEYS,
        "race" => RACE_KEYS,
        "background" => BACKGROUND_KEYS,
        "feat" => FEAT_KEYS,
        "baseitem" => BASEITEM_KEYS,
        _ => &[],
    };
    EVERY_KIND_KEYS.contains(&key) || of_kind.contains(&key)
}

/// Keys a record of any kind may carry.
const EVERY_KIND_KEYS: &[&str] = &[
    "name",
    "source",
    "page",
    "edition",
    "entries",
    "srd",
    "srd52",
    "basicRules",
    "basicRules2024",
    "freeRules2024",
    "otherSources",
    "additionalSources",
    "referenceSources",
    "reprintedAs",
    "isReprinted",
    "hasFluff",
    "hasFluffImages",
    "fluff",
    "_copy",
];

/// A class's own keys.
const CLASS_KEYS: &[&str] = &[
    "hd",
    "proficiency",
    "spellcastingAbility",
    "casterProgression",
    "preparedSpells",
    "preparedSpellsProgression",
    "preparedSpellsChange",
    "cantripProgression",
    "spellsKnownProgression",
    "spellsKnownProgressionFixed",
    "spellsKnownProgressionFixedAllowLowerLevel",
    "spellsKnownProgressionFixedByLevel",
    "optionalfeatureProgression",
    "featProgression",
    "startingProficiencies",
    "startingEquipment",
    "multiclassing",
    "classTableGroups",
    "classFeatures",
    "subclassTitle",
    "primaryAbility",
    "additionalSpells",
    "requirements",
    "reskinOf",
    "isSidekick",
    "classSpells",
    "itemMasteries",
    "itemMasteriesProgression",
];

/// A subclass's own keys.
const SUBCLASS_KEYS: &[&str] = &[
    "shortName",
    "className",
    "classSource",
    "subclassFeatures",
    "additionalSpells",
    "spellcastingAbility",
    "casterProgression",
    "preparedSpells",
    "preparedSpellsProgression",
    "preparedSpellsChange",
    "cantripProgression",
    "spellsKnownProgression",
    "subclassTableGroups",
    "optionalfeatureProgression",
    "featProgression",
    "subclassSpells",
    "subSubclassSpells",
];

/// A class or subclass feature's own keys.
const FEATURE_KEYS: &[&str] = &[
    "className",
    "classSource",
    "subclassShortName",
    "subclassSource",
    "level",
    "header",
    "isClassFeatureVariant",
    "isGainAtNextFeatureLevel",
    "consumes",
    "type",
];

/// A species' own keys.
const RACE_KEYS: &[&str] = &[
    "size",
    "speed",
    "ability",
    "age",
    "darkvision",
    "blindsight",
    "traitTags",
    "languageProficiencies",
    "skillProficiencies",
    "toolProficiencies",
    "weaponProficiencies",
    "armorProficiencies",
    "feats",
    "resist",
    "immune",
    "vulnerable",
    "conditionImmune",
    "additionalSpells",
    "soundClip",
    "heightAndWeight",
    "creatureTypes",
    "creatureTypeTags",
    "lineage",
    "sizeEntry",
];

/// A background's own keys.
const BACKGROUND_KEYS: &[&str] = &[
    "ability",
    "feats",
    "skillProficiencies",
    "toolProficiencies",
    "languageProficiencies",
    "weaponProficiencies",
    "armorProficiencies",
    "skillToolLanguageProficiencies",
    "startingEquipment",
    "fromFeature",
    "additionalSpells",
    "prerequisite",
];

/// A feat's own keys.
const FEAT_KEYS: &[&str] = &[
    "category",
    "prerequisite",
    "ability",
    "repeatable",
    "repeatableHidden",
    "additionalSpells",
    "skillProficiencies",
    "toolProficiencies",
    "languageProficiencies",
    "weaponProficiencies",
    "armorProficiencies",
    "skillToolLanguageProficiencies",
    "expertise",
    "savingThrowProficiencies",
    "resist",
    "immune",
    "conditionImmune",
    "senses",
    "bonusSenses",
    "optionalfeatureProgression",
    "traitTags",
];

/// A base item's own keys.
const BASEITEM_KEYS: &[&str] = &[
    "type",
    "rarity",
    "weight",
    "value",
    "weaponCategory",
    "property",
    "mastery",
    "dmg1",
    "dmg2",
    "dmgType",
    "range",
    "reload",
    "weapon",
    "armor",
    "ac",
    "strength",
    "stealth",
    "age",
    "ammoType",
    "packContents",
    "firearm",
    "axe",
    "sword",
    "bow",
    "crossbow",
    "club",
    "dagger",
    "hammer",
    "mace",
    "spear",
    "staff",
    "net",
    "polearm",
    "lance",
    "arrow",
    "bolt",
    "bulletSling",
    "bulletFirearm",
    "needleBlowgun",
    "cellEnergy",
    "scfType",
    "focus",
    "containerCapacity",
    "atomicPackContents",
    "carryingCapacity",
    "speed",
    "vehSpeed",
    "capCargo",
    "capPassenger",
    "crew",
    "additionalEntries",
    "alias",
    "group",
    "miscTags",
    "rapier",
];
