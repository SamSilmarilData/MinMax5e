//! The Build space a [`Query`] ranges over: every legal single-class Build of its level,
//! listed whole. S1's Screen evaluates each one (#99); S2's factor tables and projected
//! join replace this listing (ADR-0049).
//!
//! What a legal Build is lives in one place, the module doc of `mm_testkit::brute_force`,
//! the solver's reference. This is a second implementation of those rules, written apart
//! from it, and `crates/mm-solver/tests/solve.rs` checks that the two list the same Builds.
//! It builds each Build as a product of factors, the shape S2's join takes:
//!
//! - the class and its subclass;
//! - the species;
//! - the origin and the feats: background, Origin feat, base array, background and feat
//!   increases, and the class's feats, chosen together since a feat's prerequisite reads
//!   the scores the choices before it leave;
//! - the weapon.

use std::collections::BTreeSet;

use mm_core::kind;
use mm_core::records::{BackgroundRecord, ClassRecord, FeatRecord, FeatSlot};
use mm_core::{Ability, AbilityScores, Build, ContentId, Loadout, Query, Ruleset};
use mm_load::Pack;

/// The highest an increase takes an ability score (the 2024 rules, before Epic Boons).
const SCORE_CAP: i32 = 20;

/// Every legal Build of `query`'s space in `pack`, each once, in `Build` order.
pub fn builds<R: Ruleset>(pack: &Pack<R>, query: &Query) -> Vec<Build> {
    let species: Vec<&ContentId> = pack
        .features_defs::<kind::Species>()
        .iter()
        .map(|def| &def.record.id)
        .collect();
    let mut space = BTreeSet::new();
    for class in pack.classes().iter().map(|def| &def.record) {
        if query
            .class
            .as_ref()
            .is_some_and(|wanted| wanted != &class.id)
        {
            continue;
        }
        let origins = origins(pack, query, class);
        for subclasses in subclass_factor(pack, class, query.level) {
            for &species in &species {
                for origin in &origins {
                    for weapon in pack.weapons() {
                        let build = Build {
                            species: species.clone(),
                            background: origin.background.clone(),
                            origin_feat: origin.origin_feat.clone(),
                            abilities: origin.abilities,
                            levels: vec![class.id.clone(); usize::from(query.level)],
                            subclasses: subclasses.clone(),
                            feats: origin.feats.clone(),
                            loadout: Loadout {
                                main_hand: weapon.id.clone(),
                            },
                        };
                        if within(&build, query) {
                            space.insert(build);
                        }
                    }
                }
            }
        }
    }
    space.into_iter().collect()
}

/// The subclass factor of `class` at `level`: no subclass before its subclass level, and
/// one of its subclasses from then on.
fn subclass_factor<R: Ruleset>(
    pack: &Pack<R>,
    class: &ClassRecord,
    level: u8,
) -> Vec<Vec<ContentId>> {
    if class.subclass_level.is_none_or(|from| level < from) {
        return vec![Vec::new()];
    }
    pack.subclasses()
        .iter()
        .map(|def| &def.record)
        .filter(|subclass| subclass.class == class.id)
        .map(|subclass| vec![subclass.id.clone()])
        .collect()
}

/// Whether `build` names every Content ID `query` requires and none it forbids.
fn within(build: &Build, query: &Query) -> bool {
    let named: BTreeSet<&ContentId> = build.content_ids().collect();
    query.require.iter().all(|id| named.contains(id))
        && query.forbid.iter().all(|id| !named.contains(id))
}

/// One value of the origin-and-feats factor.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct OriginAndFeats {
    background: ContentId,
    origin_feat: ContentId,
    /// The feats after the Origin feat, sorted: their order does not change a kit.
    feats: Vec<ContentId>,
    abilities: AbilityScores,
}

/// Every value of the origin-and-feats factor for `class` at `query`'s level, each once.
fn origins<R: Ruleset>(pack: &Pack<R>, query: &Query, class: &ClassRecord) -> Vec<OriginAndFeats> {
    let slots: Vec<&FeatSlot> = class
        .feat_slots
        .iter()
        .filter(|slot| slot.level <= query.level)
        .collect();
    let feats: Vec<&FeatRecord> = pack
        .features_defs::<kind::Feat>()
        .iter()
        .map(|def| &def.record)
        .collect();
    let mut found = BTreeSet::new();
    for background in pack
        .features_defs::<kind::Background>()
        .iter()
        .map(|def| &def.record)
    {
        let Some(origin_feat) = &background.feat else {
            continue;
        };
        for &base in &query.base_arrays {
            for abilities in with_background(background, base) {
                let mut taken = vec![origin_feat];
                fill(
                    &feats,
                    &slots,
                    &mut taken,
                    abilities,
                    &mut |chosen, abilities| {
                        let mut chosen: Vec<ContentId> =
                            chosen.iter().map(|&id| id.clone()).collect();
                        chosen.sort();
                        found.insert(OriginAndFeats {
                            background: background.id.clone(),
                            origin_feat: origin_feat.clone(),
                            feats: chosen,
                            abilities,
                        });
                    },
                );
            }
        }
    }
    found.into_iter().collect()
}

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
                .map(move |&one| raise(raise(base, two, 2), one, 1))
        })
        .collect();
    if let [a, b, c] = listed[..] {
        out.push(raise(raise(raise(base, a, 1), b, 1), c, 1));
    }
    out
}

/// `scores` with `ability` raised by `by`, no higher than [`SCORE_CAP`] (or its score, if
/// that is higher already).
fn raise(mut scores: AbilityScores, ability: Ability, by: i32) -> AbilityScores {
    let score = scores.get_mut(ability);
    if *score < SCORE_CAP {
        *score = (*score + by).min(SCORE_CAP);
    }
    scores
}

/// Takes a feat in each of `slots` in turn, after the feats `taken` (the Origin feat
/// first) at `scores`, and calls `done` with the feats after the Origin feat and the final
/// scores of each complete choice.
fn fill<'p>(
    feats: &[&'p FeatRecord],
    slots: &[&FeatSlot],
    taken: &mut Vec<&'p ContentId>,
    scores: AbilityScores,
    done: &mut dyn FnMut(&[&'p ContentId], AbilityScores),
) {
    let Some((&slot, later)) = slots.split_first() else {
        done(&taken[1..], scores);
        return;
    };
    for &feat in feats {
        if !takes(slot, feat, taken, scores) {
            continue;
        }
        taken.push(&feat.id);
        match &feat.ability_increase {
            None => fill(feats, later, taken, scores, done),
            Some(increase) => {
                for &ability in &increase.abilities {
                    let raised = raise(scores, ability, increase.amount);
                    fill(feats, later, taken, raised, done);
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
