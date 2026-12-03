//! The origin-and-feats join: background with its Origin feat, base ability array, the
//! background's increases and the class's feats. They are joined in one stage because a
//! feat's prerequisite reads the scores the choices before it leave (the
//! [`lattice`](crate::lattice) module doc says what each step keeps).
//!
//! What a legal choice is lives in one place, the module doc of `mm_testkit::brute_force`,
//! the solver's reference. This is a second implementation of those rules, written apart
//! from it.

use std::collections::{BTreeMap, BTreeSet};

use mm_core::kind;
use mm_core::records::{AbilityIncrease, BackgroundRecord, FeatRecord, FeatSlot};
use mm_core::{Ability, AbilityScores, ContentId, Ruleset};
use mm_load::Pack;
use serde::{Deserialize, Serialize};

use crate::factor::{BackgroundKey, Projector, Required, Table};
use crate::skyline;

/// A background with its Origin feat, the final ability scores and the feats after the
/// Origin feat: the Build's choices besides its species, class and Loadout.
///
/// Its fields are in `Build` order, so the least value gives the least Build.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OriginAndFeats {
    pub background: ContentId,
    pub origin_feat: ContentId,
    /// Final, every increase included.
    pub abilities: AbilityScores,
    /// Sorted, as in a Build.
    pub feats: Vec<ContentId>,
}

/// The projection of an origin-and-feats value.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct OriginKey {
    background: BackgroundKey,
    /// The effects of each feat, in the Build's feat order: the order compile gains them.
    feats: Vec<usize>,
    str_modifier: i32,
    pub(crate) required: Required,
}

/// A background, its Origin feat, and the scores before any feat.
type Start = (BackgroundKey, AbilityScores);

/// The origin-and-feats factor table for a class with `slots` (its feat slots up to the
/// Query's level), from the Base arrays `arrays`, and how many rows the skyline dropped.
/// With `k`, each step keeps only the values fewer than `k` others dominate.
pub(crate) fn origins<R: Ruleset>(
    pack: &Pack<R>,
    projector: &mut Projector<'_>,
    slots: &[FeatSlot],
    arrays: &[AbilityScores],
    k: Option<usize>,
) -> (Table<OriginKey, OriginAndFeats>, usize) {
    let feats: Vec<&FeatRecord> = pack
        .features_defs::<kind::Feat>()
        .iter()
        .map(|def| &def.record)
        .filter(|feat| feat.category.is_some() && !projector.forbids([&feat.id]))
        .collect();
    let mut starts: Vec<(Start, BTreeSet<(ContentId, ContentId)>)> =
        starts(pack, projector, slots, arrays, &feats)
            .into_iter()
            .collect();
    let mut dropped = 0;
    if let Some(k) = k {
        let before = starts.len();
        // Str is compared as a score, parity included: an odd Str keeps its option value
        // for a half-feat to come.
        let headroom = str_headroom(slots, &feats);
        starts = skyline::top_k(
            starts,
            k,
            |((background, scores), _)| {
                let mut rest = *scores;
                rest.str = 0;
                (background.clone(), rest)
            },
            |((_, scores), _)| scores.str,
            |low, high| skyline::strictly_above(low, high, headroom),
        );
        dropped += before - starts.len();
    }
    let table = with_feats(pack, projector, slots, &feats, starts);
    let Some(k) = k else {
        return (table, dropped);
    };
    let before = table.len();
    let kept: Table<OriginKey, OriginAndFeats> = skyline::top_k(
        table.into_iter().collect(),
        k,
        |(key, _)| OriginKey {
            str_modifier: 0,
            ..key.clone()
        },
        |(key, _)| key.str_modifier,
        |low, high| low < high,
    )
    .into_iter()
    .collect();
    dropped += before - kept.len();
    (kept, dropped)
}

/// Each of `starts` with every legal choice of `feats` in `slots`, by the projection of
/// the result.
fn with_feats<R: Ruleset>(
    pack: &Pack<R>,
    projector: &mut Projector<'_>,
    slots: &[FeatSlot],
    feats: &[&FeatRecord],
    starts: Vec<(Start, BTreeSet<(ContentId, ContentId)>)>,
) -> Table<OriginKey, OriginAndFeats> {
    let feat_effects: BTreeMap<&ContentId, usize> = feats
        .iter()
        .map(|feat| {
            let effects = projector.effects_of::<R, kind::Feat>(pack, &feat.id);
            (&feat.id, effects)
        })
        .collect();
    let mut table = Table::new();
    for ((background, scores), members) in starts {
        let mut taken: Vec<&ContentId> = background.taken.iter().collect();
        let mut outcomes = BTreeSet::new();
        fill(
            feats,
            slots,
            &mut taken,
            scores,
            &mut |chosen, abilities| {
                let mut chosen: Vec<ContentId> = chosen.iter().map(|&id| id.clone()).collect();
                chosen.sort();
                outcomes.insert((chosen, abilities));
            },
        );
        for (chosen, abilities) in outcomes {
            let mut required = background.required.clone();
            required.extend(projector.required(&chosen));
            let key = OriginKey {
                background: background.clone(),
                feats: chosen.iter().map(|id| feat_effects[id]).collect(),
                str_modifier: AbilityScores::modifier(abilities.str),
                required,
            };
            let values = table.entry(key).or_insert_with(BTreeSet::new);
            for (background, origin_feat) in &members {
                values.insert(OriginAndFeats {
                    background: background.clone(),
                    origin_feat: origin_feat.clone(),
                    abilities,
                    feats: chosen.clone(),
                });
            }
        }
    }
    table
}

/// Every background with an Origin feat, each of the Base arrays `arrays` and each choice of
/// the background's increases: the scores before any feat, by background projection, with
/// the backgrounds (and their Origin feats) that reach them.
fn starts<R: Ruleset>(
    pack: &Pack<R>,
    projector: &mut Projector<'_>,
    slots: &[FeatSlot],
    arrays: &[AbilityScores],
    feats: &[&FeatRecord],
) -> Table<Start, (ContentId, ContentId)> {
    let mut table = Table::new();
    for background in pack
        .features_defs::<kind::Background>()
        .iter()
        .map(|def| &def.record)
    {
        let Some(origin_feat) = &background.feat else {
            continue;
        };
        if projector.forbids([&background.id, origin_feat]) {
            continue;
        }
        let key = BackgroundKey {
            background: projector.effects_of::<R, kind::Background>(pack, &background.id),
            origin_feat: projector.effects_of::<R, kind::Feat>(pack, origin_feat),
            taken: retakeable(origin_feat, slots, feats).then(|| origin_feat.clone()),
            required: projector.required([&background.id, origin_feat]),
        };
        for &base in arrays {
            for scores in with_background(background, base) {
                table
                    .entry((key.clone(), scores))
                    .or_insert_with(BTreeSet::new)
                    .insert((background.id.clone(), origin_feat.clone()));
            }
        }
    }
    table
}

/// Whether one of `slots` could take the Origin feat `id` again were it not taken: then
/// which Origin feat a Build has decides which feats it may take.
fn retakeable(id: &ContentId, slots: &[FeatSlot], feats: &[&FeatRecord]) -> bool {
    feats.iter().any(|feat| {
        feat.id == *id
            && !feat.repeatable
            && feat.category.is_some_and(|category| {
                slots.iter().any(|slot| slot.categories.contains(&category))
            })
    })
}

/// The most the feats in `slots` can raise Str, prerequisites aside.
pub(crate) fn str_headroom(slots: &[FeatSlot], feats: &[&FeatRecord]) -> i32 {
    slots
        .iter()
        .map(|slot| {
            feats
                .iter()
                .filter(|feat| {
                    feat.category
                        .is_some_and(|category| slot.categories.contains(&category))
                })
                .filter_map(|feat| feat.ability_increase.as_ref())
                .flat_map(|increase| &increase.alternatives)
                .filter(|alternative| alternative.abilities.contains(&Ability::Str))
                .map(|alternative| alternative.amount.max(0))
                .max()
                .unwrap_or(0)
        })
        .sum()
}

/// The most a background raises one ability (+2 to one, +1 to another).
pub(crate) const BACKGROUND_MOST: i32 = 2;

/// `base` raised by each choice of `background`'s increases: +2 and +1 to two different
/// abilities it lists, or +1 to each of three.
fn with_background(background: &BackgroundRecord, base: AbilityScores) -> Vec<AbilityScores> {
    let listed = &background.abilities;
    let mut out: Vec<AbilityScores> = listed
        .iter()
        .flat_map(|&two| {
            listed
                .iter()
                .filter(move |&&one| one != two)
                .map(move |&one| raise(raise(base, two, BACKGROUND_MOST), one, 1))
        })
        .collect();
    if let [a, b, c] = listed[..] {
        out.push(raise(raise(raise(base, a, 1), b, 1), c, 1));
    }
    out
}

/// The highest an increase takes an ability score (the 2024 rules, before Epic Boons).
const SCORE_CAP: i32 = 20;

/// `score` after increases totalling `by`, each stopping at [`SCORE_CAP`].
pub(crate) fn raised_by(score: i32, by: i32) -> i32 {
    if score < SCORE_CAP {
        (score + by).min(SCORE_CAP)
    } else {
        score
    }
}

/// `scores` with `ability` raised by `by`, up to the cap.
fn raise(mut scores: AbilityScores, ability: Ability, by: i32) -> AbilityScores {
    let score = scores.get_mut(ability);
    *score = raised_by(*score, by);
    scores
}

/// `scores` after each way of taking `increase`: any of its alternatives, raising each
/// choice of that alternative's `count` different abilities by its amount. Each result
/// once, in order.
fn increased(increase: &AbilityIncrease, scores: AbilityScores) -> Vec<AbilityScores> {
    let mut out = Vec::new();
    for alternative in &increase.alternatives {
        raise_each(
            &alternative.abilities,
            alternative.count,
            alternative.amount,
            scores,
            &mut out,
        );
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Pushes `scores` with each choice of `count` different abilities of `abilities` raised
/// by `amount`.
fn raise_each(
    abilities: &[Ability],
    count: u8,
    amount: i32,
    scores: AbilityScores,
    out: &mut Vec<AbilityScores>,
) {
    let Some(left) = count.checked_sub(1) else {
        out.push(scores);
        return;
    };
    for (i, &ability) in abilities.iter().enumerate() {
        let raised = raise(scores, ability, amount);
        raise_each(&abilities[i + 1..], left, amount, raised, out);
    }
}

/// Takes a feat in each of `slots` in turn, after the feats `taken`, at `scores`, and
/// calls `done` with the feats this call took and the final scores of each complete
/// choice.
fn fill<'p>(
    feats: &[&'p FeatRecord],
    slots: &[FeatSlot],
    taken: &mut Vec<&'p ContentId>,
    scores: AbilityScores,
    done: &mut dyn FnMut(&[&'p ContentId], AbilityScores),
) {
    let from = taken.len();
    fill_from(feats, slots, taken, from, scores, done);
}

/// [`fill`], with the feats it has taken so far at `taken[from..]`.
fn fill_from<'p>(
    feats: &[&'p FeatRecord],
    slots: &[FeatSlot],
    taken: &mut Vec<&'p ContentId>,
    from: usize,
    scores: AbilityScores,
    done: &mut dyn FnMut(&[&'p ContentId], AbilityScores),
) {
    let Some((slot, later)) = slots.split_first() else {
        done(&taken[from..], scores);
        return;
    };
    for &feat in feats {
        if !takes(slot, feat, taken, scores) {
            continue;
        }
        taken.push(&feat.id);
        match &feat.ability_increase {
            None => fill_from(feats, later, taken, from, scores, done),
            Some(increase) => {
                for raised in increased(increase, scores) {
                    fill_from(feats, later, taken, from, raised, done);
                }
            }
        }
        taken.pop();
    }
}

/// Whether `slot` takes `feat` after the feats `taken`, at `scores`: a category the slot
/// takes, a prerequisite met at the slot's level and these scores, and not taken already
/// unless repeatable.
fn takes(slot: &FeatSlot, feat: &FeatRecord, taken: &[&ContentId], scores: AbilityScores) -> bool {
    let prerequisite = &feat.prerequisite;
    feat.category
        .is_some_and(|category| slot.categories.contains(&category))
        && prerequisite.level.is_none_or(|level| level <= slot.level)
        && prerequisite.ability.as_ref().is_none_or(|needs| {
            needs
                .abilities
                .iter()
                .any(|&ability| scores.get(ability) >= needs.score)
        })
        && (feat.repeatable || !taken.contains(&&feat.id))
}

#[cfg(test)]
mod tests {
    use mm_core::records::IncreaseAlternative;

    use super::*;

    fn scores(str: i32, dex: i32) -> AbilityScores {
        AbilityScores {
            str,
            dex,
            con: 10,
            int: 10,
            wis: 10,
            cha: 10,
        }
    }

    #[test]
    fn an_increase_with_two_alternatives_is_taken_either_way() {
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
        assert_eq!(
            increased(&increase, scores(15, 19)),
            [scores(15, 20), scores(16, 20), scores(17, 19)],
            "Dex stops at 20, so +2 to it gives 20 and +1 to both gives Str 16 Dex 20"
        );
    }
}
