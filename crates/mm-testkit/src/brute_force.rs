//! The brute-force enumerator: every legal single-class Build a [`Query`] ranges over,
//! built directly from the pack, and each one compiled and evaluated (#98). It is the
//! solver's reference (spec #89, "Testing Decisions"): it shares no factor, projection,
//! skyline or bound code with `mm-solver`, so a projection that loses an interaction shows
//! up as a difference from it.
//!
//! # What a legal Build is
//!
//! A Build of the Query's level, every level in one class (the Query's, or each class in
//! the pack in turn) whose encoding reaches the level: a class that casts with spell slots
//! has a row of its slot table for each of its levels, as compile needs. And:
//!
//! - a subclass of that class if the level reaches the class's `subclass_level`, and none
//!   otherwise;
//! - any species, and any background with an Origin feat, taking that feat;
//! - abilities from one of the Base arrays the Query's variant makes (point buy, the
//!   standard array, or the arrays it gives: [`mm_core::BaseArrays::expand`]), plus the
//!   background's increases (+2 to one of its abilities and +1 to another, or +1 to each
//!   of three), plus the increase each half-feat taken chooses: one of its alternatives,
//!   raising that many different abilities it lists by its amount (XPHB's Ability Score
//!   Improvement: +2 to one, or +1 to each of two);
//! - one feat in each of the class's feat slots up to the level, of a category the slot
//!   takes, whose prerequisite holds when its slot is reached (character level, and an
//!   ability score as the increases so far leave it), and not one the character already
//!   has unless it is repeatable;
//! - any weapon;
//! - every Content ID the Query requires, and none it forbids.
//!
//! No score rises past [`ABILITY_SCORE_MAX`]. These are the 2024 character-creation rules
//! in our words; the `TestRules` mirror shares them.
//!
//! The Build lists its feats sorted, as feat order does not change a kit. Two choice paths
//! that give the same Build (the same final scores by different increases, or the same
//! feats in a different order) give it once.

use std::collections::{BTreeMap, BTreeSet};

use mm_core::kind;
use mm_core::records::{AbilityIncrease, BackgroundRecord, ClassRecord, FeatRecord, FeatSlot};
use mm_core::{Ability, AbilityScores, Build, ContentId, Fp, Loadout, Query, Ruleset, RulingSet};
use mm_engine::{CombatKit, Engine, Evaluation, Mode, TapeCache};
use mm_load::Pack;

use crate::evaluation::lane;
use crate::keys::Keys;

/// The highest an increase takes an ability score (the 2024 rules, before Epic Boons).
pub const ABILITY_SCORE_MAX: i32 = 20;

/// Every legal Build `query` ranges over in `pack`, sorted and each once (the module docs
/// say what legal is).
pub fn builds<R: Ruleset>(pack: &Pack<R>, query: &Query) -> Vec<Build> {
    let level = query.level.get();
    let mut found = BTreeSet::new();
    let classes = pack.classes().iter().filter(|class| {
        let wanted = (query.class.as_ref()).is_none_or(|wanted| wanted == &class.record.id);
        let slot_rows = (class.encoding.as_ref())
            .and_then(|encoding| encoding.spellcasting.as_ref())
            .map(|casting| casting.slots.len());
        wanted && slot_rows.is_none_or(|rows| rows >= level)
    });
    for class in classes {
        let class = &class.record;
        for picks in picks_for(pack, query, class) {
            for subclass in subclass_choices(pack, class, level) {
                for species in pack.features_defs::<kind::Species>() {
                    for weapon in pack.weapons() {
                        found.insert(Build {
                            species: species.record.id.clone(),
                            background: picks.background.clone(),
                            origin_feat: picks.origin_feat.clone(),
                            abilities: picks.abilities,
                            levels: vec![class.id.clone(); level],
                            subclasses: subclass.clone(),
                            feats: picks.feats.clone(),
                            loadout: Loadout {
                                main_hand: weapon.id.clone(),
                            },
                        });
                    }
                }
            }
        }
    }
    found
        .into_iter()
        .filter(|build| meets(build, query))
        .collect()
}

/// The subclass choices of `class` at character `level`: one per subclass from its
/// `subclass_level`, and none before.
fn subclass_choices<R: Ruleset>(
    pack: &Pack<R>,
    class: &ClassRecord,
    level: usize,
) -> Vec<Vec<ContentId>> {
    match class.subclass_level {
        Some(at) if level >= usize::from(at) => pack
            .subclasses()
            .iter()
            .filter(|sub| sub.record.class == class.id)
            .map(|sub| vec![sub.record.id.clone()])
            .collect(),
        _ => vec![Vec::new()],
    }
}

/// The picks besides species, subclass and weapon: a background, its Origin feat, the feats
/// a class takes, and the scores they all leave.
struct Picks {
    background: ContentId,
    origin_feat: ContentId,
    feats: Vec<ContentId>,
    abilities: AbilityScores,
}

/// Every legal choice of background, base array, increases and feats for `class` at the
/// Query's level.
fn picks_for<R: Ruleset>(pack: &Pack<R>, query: &Query, class: &ClassRecord) -> Vec<Picks> {
    let slots: Vec<&FeatSlot> = class
        .feat_slots
        .iter()
        .filter(|slot| slot.level <= u8::from(query.level))
        .collect();
    let base_arrays = query.base_arrays.expand();
    let mut out = Vec::new();
    for background in pack.features_defs::<kind::Background>() {
        let background = &background.record;
        let Some(origin_feat) = &background.feat else {
            continue;
        };
        for base in &base_arrays {
            for scores in background_increases(background, *base) {
                let mut choices = Vec::new();
                let mut path = Path {
                    taken: vec![origin_feat.clone()],
                    scores,
                };
                take_feats(pack, &slots, &mut path, &mut choices);
                out.extend(choices.into_iter().map(|(feats, abilities)| Picks {
                    background: background.id.clone(),
                    origin_feat: origin_feat.clone(),
                    feats,
                    abilities,
                }));
            }
        }
    }
    out
}

/// Whether `build` names every Content ID `query` requires and none it forbids.
fn meets(build: &Build, query: &Query) -> bool {
    let named: BTreeSet<&ContentId> = build.content_ids().collect();
    query.require.iter().all(|id| named.contains(id))
        && !query.forbid.iter().any(|id| named.contains(id))
}

/// `base` with each choice of `background`'s increases: +2 to one of its abilities and +1
/// to another, or +1 to each of three.
fn background_increases(background: &BackgroundRecord, base: AbilityScores) -> Vec<AbilityScores> {
    let listed = &background.abilities;
    let mut out = Vec::new();
    for &two in listed {
        for &one in listed.iter().filter(|&&a| a != two) {
            out.push(raised(raised(base, two, 2), one, 1));
        }
    }
    if listed.len() == 3 {
        out.push(listed.iter().fold(base, |scores, &a| raised(scores, a, 1)));
    }
    out
}

/// `scores` with `ability` raised by `amount`, up to [`ABILITY_SCORE_MAX`].
fn raised(mut scores: AbilityScores, ability: Ability, amount: i32) -> AbilityScores {
    let score = scores.get_mut(ability);
    *score = (*score + amount).min(ABILITY_SCORE_MAX).max(*score);
    scores
}

/// `base` with each choice `increase` offers: an alternative, and as many different
/// abilities as it raises among those it lists. A score may repeat; the caller's set of
/// Builds keeps each once.
fn feat_increases(increase: &AbilityIncrease, base: AbilityScores) -> Vec<AbilityScores> {
    let mut out = Vec::new();
    for alternative in &increase.alternatives {
        // Each subset of the listed abilities, by bitmask, of the alternative's size.
        let listed = &alternative.abilities;
        for mask in 0u32..(1 << listed.len()) {
            if mask.count_ones() != u32::from(alternative.count) {
                continue;
            }
            let chosen = (listed.iter().enumerate()).filter(|(i, _)| mask & (1 << i) != 0);
            out.push(chosen.fold(base, |scores, (_, &ability)| {
                raised(scores, ability, alternative.amount)
            }));
        }
    }
    out
}

/// The feats taken so far, the Origin feat first, and the scores they leave.
#[derive(Clone)]
struct Path {
    taken: Vec<ContentId>,
    scores: AbilityScores,
}

/// Fills `slots` in order from `path`, pushing each complete choice to `out` as its feats
/// (without the Origin feat, sorted) and final scores.
fn take_feats<R: Ruleset>(
    pack: &Pack<R>,
    slots: &[&FeatSlot],
    path: &mut Path,
    out: &mut Vec<(Vec<ContentId>, AbilityScores)>,
) {
    let Some((slot, rest)) = slots.split_first() else {
        let mut feats = path.taken[1..].to_vec();
        feats.sort();
        out.push((feats, path.scores));
        return;
    };
    for feat in pack.features_defs::<kind::Feat>() {
        let feat = &feat.record;
        if !fits(feat, slot, path) {
            continue;
        }
        let after: Vec<AbilityScores> = match &feat.ability_increase {
            Some(increase) => feat_increases(increase, path.scores),
            None => vec![path.scores],
        };
        for scores in after {
            let mut next = path.clone();
            next.taken.push(feat.id.clone());
            next.scores = scores;
            take_feats(pack, rest, &mut next, out);
        }
    }
}

/// Whether `slot` may take `feat` after `path`: its category, its prerequisite at the
/// slot's level and the scores so far, and whether it is taken already.
fn fits(feat: &FeatRecord, slot: &FeatSlot, path: &Path) -> bool {
    let category = feat
        .category
        .is_some_and(|category| slot.categories.contains(&category));
    let level = feat
        .prerequisite
        .level
        .is_none_or(|least| slot.level >= least);
    let ability = feat.prerequisite.ability.as_ref().is_none_or(|minimum| {
        minimum
            .abilities
            .iter()
            .any(|&a| path.scores.get(a) >= minimum.score)
    });
    let new = feat.repeatable || !path.taken.contains(&feat.id);
    category && level && ability && new
}

/// A Build of the space, its kit's fingerprints, and its evaluation.
#[derive(Debug, Clone)]
pub struct Scored {
    pub build: Build,
    pub keys: Keys,
    pub evaluation: Evaluation,
}

impl Scored {
    /// The DPR `query` ranks by: E in its mode at its target AC.
    ///
    /// # Panics
    /// If the evaluation lacks the mode, or the target AC has no lane.
    pub fn dpr(&self, query: &Query) -> f64 {
        let result = match query.mode {
            mm_core::query::Mode::Nova => &self.evaluation.nova,
            mm_core::query::Mode::Sustained => &self.evaluation.sustained,
        };
        let lanes = &result
            .as_ref()
            .expect("the query's mode is evaluated")
            .lanes;
        lane(lanes, query.assumptions.encounter_profile.target_ac).dpr
    }
}

/// Every Build of [`builds`], compiled under `rulings` and evaluated in the Query's mode
/// at its grid point's advantage state and resistance
/// ([`CombatKit::at`](mm_engine::CombatKit::at)) on the default engine, in [`builds`]'
/// order.
///
/// Many Builds compile to the same kit (a twin species, an increase to an ability no
/// attack uses), and evaluation is deterministic, so each distinct kit is evaluated once.
/// Kits are matched by `ShapeKey` and `ParamsFp`, and a match is checked to be the same
/// shape and params, so a fingerprint that misses a difference fails here instead of
/// reusing another kit's numbers. The labels are not compared: no evaluated number reads
/// them.
///
/// # Panics
/// If a Build does not compile, or two different kits share both fingerprints.
pub fn evaluate_all<R: Ruleset>(pack: &Pack<R>, query: &Query, rulings: &RulingSet) -> Vec<Scored> {
    let mode = engine_mode(query.mode);
    let mut cache = TapeCache::default();
    let mut evaluated: BTreeMap<(Fp, Fp), (CombatKit, Evaluation)> = BTreeMap::new();
    builds(pack, query)
        .into_iter()
        .map(|build| {
            let kit = mm_engine::compile(pack, &build, rulings)
                .unwrap_or_else(|error| panic!("{build:?} compiles: {error}"))
                .at(query.advantage, query.resistance);
            let (seen, evaluation) = evaluated
                .entry((kit.shape.key(), kit.params.fp()))
                .or_insert_with(|| {
                    let evaluation =
                        cache.evaluate(&kit, &query.assumptions, mode, Engine::default());
                    (kit.clone(), evaluation)
                });
            assert!(
                seen.shape == kit.shape && seen.params == kit.params,
                "two kits share a ShapeKey and ParamsFp: {build:?}"
            );
            Scored {
                keys: Keys::of(&kit),
                build,
                evaluation: evaluation.clone(),
            }
        })
        .collect()
}

/// The mode that evaluates the DPR a Query ranks by.
fn engine_mode(mode: mm_core::query::Mode) -> Mode {
    match mode {
        mm_core::query::Mode::Nova => Mode::Nova,
        mm_core::query::Mode::Sustained => Mode::Sustained,
    }
}

/// `scored` ranked by the DPR `query` ranks by, highest first; equal DPRs keep their order.
pub fn ranked(mut scored: Vec<Scored>, query: &Query) -> Vec<Scored> {
    scored.sort_by(|a, b| b.dpr(query).total_cmp(&a.dpr(query)));
    scored
}

/// The first Build of each kit in `ranked` (from [`ranked`]), in its order: each distinct
/// kit with its least Build, ranked by the DPR the Query ranks by, equal DPRs in the order
/// of those Builds. A Solve shows its top K this way, one canonical Build a kit.
pub fn ranked_kits(ranked: Vec<Scored>) -> Vec<Scored> {
    let mut seen = BTreeSet::new();
    ranked
        .into_iter()
        .filter(|scored| {
            seen.insert((scored.keys.shape_key.clone(), scored.keys.params_fp.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use mm_core::records::IncreaseAlternative;

    use super::*;

    #[test]
    fn a_feat_with_two_alternatives_offers_each() {
        // After XPHB's Ability Score Improvement, over Str and Dex: +2 to one, or +1 to both.
        let both = vec![Ability::Str, Ability::Dex];
        let increase = AbilityIncrease {
            alternatives: vec![
                IncreaseAlternative {
                    abilities: both.clone(),
                    amount: 2,
                    count: 1,
                },
                IncreaseAlternative {
                    abilities: both,
                    amount: 1,
                    count: 2,
                },
            ],
        };
        let base = AbilityScores {
            str: 15,
            dex: 19,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        };
        let found: BTreeSet<(i32, i32)> = (feat_increases(&increase, base).iter())
            .map(|scores| (scores.str, scores.dex))
            .collect();
        assert_eq!(found, BTreeSet::from([(15, 20), (16, 20), (17, 19)]));
    }
}
