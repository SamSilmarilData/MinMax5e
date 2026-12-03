//! The origin-and-feats join: background with its Origin feat, base ability array, the
//! background's increases and the class's feats. They are joined in one stage because a
//! feat's prerequisite reads the scores the choices before it leave (the
//! [`lattice`](crate::lattice) module doc says what each step keeps).
//!
//! What a legal choice is lives in one place, the module doc of `mm_testkit::brute_force`,
//! the solver's reference. This is a second implementation of those rules, written apart
//! from it.
//!
//! # Classes, not members (#176)
//!
//! The join gives each factor class its least member alone ([`origins`]); the rest are
//! listed on demand ([`Origins::members`]), for the entries a result shows. On real
//! content a class holds up to billions of members (every Base array, background increase
//! and feat increase that leaves the same projection), so the join never holds them.
//!
//! ## The walk
//!
//! The classes and their least members come from a walk over the feat slots, one slot at
//! a time, whose states merge whatever the slots to come cannot tell apart:
//!
//! - **Feats by kind.** Feats with the same category, prerequisite, increase and
//!   repeatability are interchangeable to legality and the scores, so the walk takes a
//!   kind per slot and tracks the multiset of kinds taken. A non-repeatable kind is taken
//!   at most as often as it has members (less the background's Origin feat, if it is one
//!   of them). Which members fill the multiset, and so the Build's feats, their effects in
//!   feat order and the required IDs they name, is spread out at the end: every choice of
//!   distinct members (any members, for a repeatable kind) is legal in some slot order
//!   exactly when the kinds are. A set of feats is so reached once, whatever the order of
//!   the slots that take it: orders meet in one state after each slot.
//! - **Scores clamped.** Each state holds the scores as the slots to come read them
//!   ([`Clamp`]): Str exactly, as compile and the skyline read it; any other ability at
//!   most the highest prerequisite score that names it, at least one below the lowest
//!   score it could still reach a prerequisite with, and not at all once no slot to come
//!   has a feat whose prerequisite names it. Prerequisites are minimum scores and
//!   increases never lower a score, so a clamped score passes every prerequisite to come
//!   exactly when the real one does, and clamping commutes with every increase.
//! - **The least member kept exactly.** All the real scores a state stands for share its
//!   future: the same feats and increases are legal from each. So the least member of
//!   any class it reaches comes from its least background and Origin feat (the first
//!   fields of an [`OriginAndFeats`]) and, among the real scores that pair reaches, from
//!   one no other stays below under every increase still to come. One set of scores stays
//!   below another when it is at most the other in every ability (increases keep that
//!   order, the cap of 20 included), or when it is lower in the first ability where they
//!   differ and the increases to come cannot take it there to the cap (the cap case is
//!   pinned by `scores_stay_below_others_when_no_increase_to_come_can_reorder_them`, as no
//!   fixture Query reaches it). A state keeps that pair and those scores alone; on the
//!   XPHB pack, one set of scores a state (unpinned).
//!
//! The walk ends with Str and the multiset of kinds per state, the class key's columns
//! apart from the feats themselves; each member choice then gives a key and a candidate
//! least member. Pinned on the fixture pack by `crates/mm-solver/tests/lattice.rs`'s
//! brute-force comparisons, one of them on prerequisites that read Dex and Con
//! (`clamping_the_scores_prerequisites_read_changes_no_kit_canonical_build_or_alternative`).
//!
//! ## On demand
//!
//! [`Origins::members`] runs the first form of the join for one class: each start whose
//! background projects to the class's, with every legal choice of the feats whose effects
//! the class's key names, kept where the projection is the class's. A choice is followed
//! only while its feats' effects fit the key's and its Str can still end with the key's
//! modifier, and [`Origins::members_within`] stops once it has found more than it lists.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::{ControlFlow, Range, RangeInclusive};
use std::sync::{Arc, OnceLock};

use mm_core::kind;
use mm_core::records::{AbilityIncrease, FeatRecord, FeatSlot};
use mm_core::{Ability, AbilityScores, ContentId, Ruleset};
use mm_load::Pack;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::factor::{BackgroundKey, Projector, Required};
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

/// One factor class of the origin-and-feats factor: its least member, and the rest on
/// demand (the module doc's "Classes, not members").
///
/// Its `PartialEq`, `Debug` and `Serialize` each list every member, as
/// [`members`](Self::members) gives them. A joined class on real content can hold too
/// many to list, so none of the three finishes for one there;
/// [#178](https://github.com/SamSilmarilData/MinMax5e/issues/178) caps them.
#[derive(Clone)]
pub struct Origins {
    least: OriginAndFeats,
    rest: Rest,
}

#[derive(Clone)]
enum Rest {
    /// Every member, the least first: a class built by hand, or read back.
    Listed(Vec<OriginAndFeats>),
    /// A class of a join, listed by running it again for the class.
    Joined { join: Arc<Join>, key: OriginKey },
}

impl Origins {
    /// The class of `members`, in their order; the first is taken as the least. `None` if
    /// there are none.
    pub fn listed(members: Vec<OriginAndFeats>) -> Option<Origins> {
        Some(Origins {
            least: members.first()?.clone(),
            rest: Rest::Listed(members),
        })
    }

    /// The class `key` of `join`, whose least member is `least`.
    pub(crate) fn joined(least: OriginAndFeats, join: Arc<Join>, key: OriginKey) -> Origins {
        Origins {
            least,
            rest: Rest::Joined { join, key },
        }
    }

    /// Its least member.
    pub fn least(&self) -> &OriginAndFeats {
        &self.least
    }

    /// Every member: the listed ones in their order, or a join's in sorted order.
    pub fn members(&self) -> Vec<OriginAndFeats> {
        self.members_within(usize::MAX)
            .unwrap_or_else(|| unreachable!("no class has more than usize::MAX members"))
    }

    /// Every member, as [`members`](Self::members) gives them, if there are at most `most`;
    /// `None` as soon as more are found, so a class too large to list costs little.
    pub fn members_within(&self, most: usize) -> Option<Vec<OriginAndFeats>> {
        match &self.rest {
            Rest::Listed(members) => (members.len() <= most).then(|| members.clone()),
            Rest::Joined { join, key } => join
                .members(key, most)
                .map(|members| members.into_iter().collect()),
        }
    }
}

impl PartialEq for Origins {
    fn eq(&self, other: &Origins) -> bool {
        self.least == other.least && self.members() == other.members()
    }
}

impl Eq for Origins {}

impl fmt::Debug for Origins {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.members()).finish()
    }
}

impl Serialize for Origins {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.members().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Origins {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Origins, D::Error> {
        Origins::listed(Vec::deserialize(deserializer)?)
            .ok_or_else(|| serde::de::Error::custom("a factor class has at least one member"))
    }
}

/// A background with its Origin feat, by projection (an index into [`Join::keys`]), and
/// the scores before any feat.
type Start = (usize, AbilityScores);

/// The starts of a join: each with the backgrounds that reach it, as a range of
/// `backgrounds`, which holds indices into [`Join::backgrounds`], ascending.
struct Starts {
    starts: Vec<(Start, Range<usize>)>,
    backgrounds: Vec<usize>,
}

/// A background with an Origin feat, as the join reads it.
#[derive(Debug)]
struct Background {
    id: ContentId,
    origin_feat: ContentId,
    abilities: Vec<Ability>,
    /// Its projection, an index into [`Join::keys`].
    key: usize,
}

/// A feat a slot could take, as the join reads it.
#[derive(Debug)]
struct Feat {
    record: FeatRecord,
    /// Its interned effects.
    effects: usize,
    /// The Query's required IDs it is.
    required: Required,
}

/// The inputs of one origin-and-feats join, owned, so that a class's members can be
/// listed after the lattice is built ([`Origins::members`]).
pub(crate) struct Join {
    /// In order of Content ID, then Origin feat: an index orders as the pair does.
    backgrounds: Vec<Background>,
    /// The backgrounds' projections, each once.
    keys: Vec<BackgroundKey>,
    feats: Vec<Feat>,
    slots: Vec<FeatSlot>,
    arrays: Vec<AbilityScores>,
    k: Option<usize>,
    /// The starts the skyline keeps, made on the first listing.
    starts: OnceLock<Starts>,
}

impl Join {
    fn new<R: Ruleset>(
        pack: &Pack<R>,
        projector: &mut Projector<'_>,
        slots: &[FeatSlot],
        arrays: &[AbilityScores],
        k: Option<usize>,
    ) -> Join {
        let records: Vec<&FeatRecord> = pack
            .features_defs::<kind::Feat>()
            .iter()
            .map(|def| &def.record)
            .filter(|feat| feat.category.is_some() && !projector.forbids([&feat.id]))
            .collect();
        let mut backgrounds = Vec::new();
        let mut keys: Vec<BackgroundKey> = Vec::new();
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
                taken: retakeable(origin_feat, slots, &records).then(|| origin_feat.clone()),
                required: projector.required([&background.id, origin_feat]),
            };
            let key = keys.iter().position(|k| *k == key).unwrap_or_else(|| {
                keys.push(key);
                keys.len() - 1
            });
            backgrounds.push(Background {
                id: background.id.clone(),
                origin_feat: origin_feat.clone(),
                abilities: background.abilities.clone(),
                key,
            });
        }
        backgrounds.sort_by(|a, b| (&a.id, &a.origin_feat).cmp(&(&b.id, &b.origin_feat)));
        let feats = records
            .into_iter()
            .map(|record| Feat {
                effects: projector.effects_of::<R, kind::Feat>(pack, &record.id),
                required: projector.required([&record.id]),
                record: record.clone(),
            })
            .collect();
        Join {
            backgrounds,
            keys,
            feats,
            slots: slots.to_vec(),
            arrays: arrays.to_vec(),
            k,
            starts: OnceLock::new(),
        }
    }

    /// Every background with an Origin feat, each of the Base arrays and each choice of
    /// the background's increases: the scores before any feat, by background projection,
    /// with the backgrounds (and their Origin feats) that reach them; less those the
    /// skyline drops, and how many it dropped.
    fn make_starts(&self) -> (Starts, usize) {
        let mut reached: Vec<(Start, usize)> = Vec::new();
        for (index, background) in self.backgrounds.iter().enumerate() {
            for &base in &self.arrays {
                for scores in with_background(&background.abilities, base) {
                    reached.push(((background.key, scores), index));
                }
            }
        }
        reached.sort_unstable();
        reached.dedup();
        let mut starts: Vec<(Start, Range<usize>)> = Vec::new();
        let mut backgrounds = Vec::with_capacity(reached.len());
        for (start, index) in reached {
            match starts.last_mut() {
                Some((last, range)) if *last == start => range.end += 1,
                _ => starts.push((start, backgrounds.len()..backgrounds.len() + 1)),
            }
            backgrounds.push(index);
        }
        let Some(k) = self.k else {
            return (
                Starts {
                    starts,
                    backgrounds,
                },
                0,
            );
        };
        let before = starts.len();
        // Str is compared as a score, parity included: an odd Str keeps its option value
        // for a half-feat to come.
        let records: Vec<&FeatRecord> = self.feats.iter().map(|feat| &feat.record).collect();
        let headroom = str_headroom(&self.slots, &records);
        let kept = skyline::top_k(
            starts,
            k,
            |((background, scores), _)| {
                let mut rest = *scores;
                rest.str = 0;
                (*background, rest)
            },
            |((_, scores), _)| scores.str,
            |low, high| skyline::strictly_above(low, high, headroom),
        );
        let dropped = before - kept.len();
        (
            Starts {
                starts: kept,
                backgrounds,
            },
            dropped,
        )
    }

    /// The members of class `key`, sorted, if there are at most `most`.
    fn members(&self, key: &OriginKey, most: usize) -> Option<BTreeSet<OriginAndFeats>> {
        let starts = self.starts.get_or_init(|| self.make_starts().0);
        // Only feats whose effects the key names can be among a member's.
        let feats: Vec<&Feat> = (self.feats.iter())
            .filter(|feat| key.feats.contains(&feat.effects))
            .collect();
        let by_id: BTreeMap<&ContentId, &Feat> = self
            .feats
            .iter()
            .map(|feat| (&feat.record.id, feat))
            .collect();
        let records: Vec<&FeatRecord> = self.feats.iter().map(|feat| &feat.record).collect();
        let headroom = (0..=self.slots.len())
            .map(|at| str_headroom(&self.slots[at..], &records))
            .collect();
        // The scores with the class's modifier: ⌊(score − 10) / 2⌋.
        let lowest = 2 * key.str_modifier + 10;
        let mut bounds = Bounds {
            effects: key.feats.clone(),
            strs: lowest..=lowest + 1,
            headroom,
        };
        let mut members = BTreeSet::new();
        let wanted = self.keys.iter().position(|k| *k == key.background);
        for ((index, scores), range) in &starts.starts {
            if Some(*index) != wanted {
                continue;
            }
            let background = &self.keys[*index];
            let mut taken: Vec<&ContentId> = background.taken.iter().collect();
            let flow = fill(
                &feats,
                &self.slots,
                &mut taken,
                *scores,
                &mut bounds,
                &mut |chosen, abilities| {
                    let mut chosen: Vec<&ContentId> = chosen.to_vec();
                    chosen.sort();
                    let effects: Vec<usize> = chosen.iter().map(|id| by_id[id].effects).collect();
                    let mut required = background.required.clone();
                    required.extend(chosen.iter().flat_map(|id| &by_id[id].required));
                    if effects != key.feats
                        || AbilityScores::modifier(abilities.str) != key.str_modifier
                        || required != key.required
                    {
                        return ControlFlow::Continue(());
                    }
                    for &pair in &starts.backgrounds[range.clone()] {
                        let pair = &self.backgrounds[pair];
                        members.insert(OriginAndFeats {
                            background: pair.id.clone(),
                            origin_feat: pair.origin_feat.clone(),
                            abilities,
                            feats: chosen.iter().map(|&id| id.clone()).collect(),
                        });
                        if members.len() > most {
                            return ControlFlow::Break(());
                        }
                    }
                    ControlFlow::Continue(())
                },
            );
            if flow.is_break() {
                return None;
            }
        }
        Some(members)
    }
}

/// The origin-and-feats factor table for a class with `slots` (its feat slots up to the
/// Query's level), from the Base arrays `arrays`: each class's least member, by its key;
/// the join, to list the rest from; and how many rows the skyline dropped. With `k`, each
/// step keeps only the values fewer than `k` others dominate.
pub(crate) fn origins<R: Ruleset>(
    pack: &Pack<R>,
    projector: &mut Projector<'_>,
    slots: &[FeatSlot],
    arrays: &[AbilityScores],
    k: Option<usize>,
) -> (BTreeMap<OriginKey, OriginAndFeats>, Arc<Join>, usize) {
    let join = Join::new(pack, projector, slots, arrays, k);
    let (starts, mut dropped) = join.make_starts();
    let table = walk(&join, &starts);
    drop(starts);
    let join = Arc::new(join);
    let Some(k) = k else {
        return (table, join, dropped);
    };
    let before = table.len();
    let kept: BTreeMap<OriginKey, OriginAndFeats> = skyline::top_k(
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
    (kept, join, dropped)
}

/// Feats a walk takes alike (the module doc's "Feats by kind"): the same category,
/// prerequisite, increase and repeatability.
struct Kind<'j> {
    /// The first member, standing for all of them.
    record: &'j FeatRecord,
    /// Every member, in Content ID order.
    members: Vec<&'j Feat>,
}

/// `feats` by kind.
fn kinds(feats: &[Feat]) -> Vec<Kind<'_>> {
    let mut kinds: Vec<Kind<'_>> = Vec::new();
    for feat in feats {
        let record = &feat.record;
        let alike = |kind: &&mut Kind<'_>| {
            kind.record.category == record.category
                && kind.record.prerequisite == record.prerequisite
                && kind.record.ability_increase == record.ability_increase
                && kind.record.repeatable == record.repeatable
        };
        match kinds.iter_mut().find(alike) {
            Some(kind) => kind.members.push(feat),
            None => kinds.push(Kind {
                record,
                members: vec![feat],
            }),
        }
    }
    for kind in &mut kinds {
        kind.members.sort_by(|a, b| a.record.id.cmp(&b.record.id));
    }
    kinds
}

/// What a walk's state keeps of the real scores it stands for (the module doc's "The
/// least member kept exactly"): the least background and Origin feat that reach it, and
/// the real scores that pair reaches that no other stays [`below`].
struct Least {
    /// An index into [`Join::backgrounds`], which orders as the pair does.
    pair: usize,
    scores: Vec<AbilityScores>,
}

impl Least {
    fn of(pair: usize, scores: AbilityScores) -> Least {
        Least {
            pair,
            scores: vec![scores],
        }
    }

    /// Adds real `scores`, reached by `pair`, where the slots to come can raise each
    /// ability by at most `rise`.
    fn add(&mut self, pair: usize, scores: AbilityScores, rise: &[i32; 6]) {
        if pair < self.pair {
            *self = Least::of(pair, scores);
        } else if pair == self.pair {
            if self.scores.iter().any(|kept| below(kept, &scores, rise)) {
                return;
            }
            self.scores.retain(|kept| !below(&scores, kept, rise));
            self.scores.push(scores);
        }
    }
}

/// Whether `low`, raised by any increases of at most `rise` to each ability, ends at
/// most `high` raised by the same, so that `high` can never give the least member: when
/// `low` is at most `high` in every ability, or `low` is lower in the first ability where
/// they differ and stays below the cap of 20 there under any increase, so that the two
/// keep their order after any increases. Equal scores count as below.
fn below(low: &AbilityScores, high: &AbilityScores, rise: &[i32; 6]) -> bool {
    let all_at_most = Ability::ALL
        .into_iter()
        .all(|ability| low.get(ability) <= high.get(ability));
    all_at_most
        || Ability::ALL
            .into_iter()
            .zip(rise)
            .find(|&(ability, _)| low.get(ability) != high.get(ability))
            .is_some_and(|(ability, &rise)| {
                low.get(ability) < high.get(ability)
                    && low.get(ability).saturating_add(rise) < SCORE_CAP
            })
}

/// A walk's state: the clamped scores, and the kinds taken, sorted.
type State = (AbilityScores, Vec<usize>);

/// The walk of `join` from `starts` (the module doc's "The walk"): each class's least
/// member, by its key.
fn walk(join: &Join, starts: &Starts) -> BTreeMap<OriginKey, OriginAndFeats> {
    let kinds = kinds(&join.feats);
    let clamp = Clamp::new(&join.feats, &join.slots);
    let mut by_background: BTreeMap<usize, Vec<(AbilityScores, usize)>> = BTreeMap::new();
    for ((background, scores), range) in &starts.starts {
        // The least pair: the backgrounds of a start are ascending.
        let pair = starts.backgrounds[range.start];
        by_background
            .entry(*background)
            .or_default()
            .push((*scores, pair));
    }
    let mut table: BTreeMap<OriginKey, OriginAndFeats> = BTreeMap::new();
    for (background, starts) in by_background {
        let background = &join.keys[background];
        let states = walk_from(join, &kinds, &clamp, background, starts);
        file(join, &kinds, background, states, &mut table);
    }
    table
}

/// The states after the last slot of the walk of `join` from `starts`, which project to
/// `background`.
fn walk_from(
    join: &Join,
    kinds: &[Kind<'_>],
    clamp: &Clamp,
    background: &BackgroundKey,
    starts: Vec<(AbilityScores, usize)>,
) -> BTreeMap<State, Least> {
    let taken = background.taken.as_ref();
    let mut states: BTreeMap<State, Least> = BTreeMap::new();
    for (scores, pair) in starts {
        let state = (clamp.at(0, scores), Vec::new());
        add(&mut states, state, pair, scores, &clamp.rise[0]);
    }
    for (step, slot) in join.slots.iter().enumerate() {
        let mut next: BTreeMap<State, Least> = BTreeMap::new();
        for ((clamped, taken_kinds), least) in &states {
            for (index, kind) in kinds.iter().enumerate() {
                if !admits(slot, kind.record, *clamped) {
                    continue;
                }
                if !kind.record.repeatable {
                    let left = kind.members.len()
                        - usize::from(taken.is_some_and(|id| {
                            kind.members.iter().any(|feat| feat.record.id == *id)
                        }));
                    let used = taken_kinds.iter().filter(|&&k| k == index).count();
                    if used >= left {
                        continue;
                    }
                }
                let mut kinds_after = taken_kinds.clone();
                let at = kinds_after.partition_point(|&k| k <= index);
                kinds_after.insert(at, index);
                for &scores in &least.scores {
                    for raised in raised(kind.record.ability_increase.as_ref(), scores) {
                        let state = (clamp.at(step + 1, raised), kinds_after.clone());
                        add(&mut next, state, least.pair, raised, &clamp.rise[step + 1]);
                    }
                }
            }
        }
        states = next;
    }
    states
}

/// Files the least member candidates of `states`, the last of a walk from starts that
/// project to `background`, into `table`, by class key.
fn file(
    join: &Join,
    kinds: &[Kind<'_>],
    background: &BackgroundKey,
    states: BTreeMap<State, Least>,
    table: &mut BTreeMap<OriginKey, OriginAndFeats>,
) {
    let taken = background.taken.as_ref();
    // After the last slot a state holds Str alone: its states by the kinds taken, so
    // that each multiset's member choices are made once.
    let mut by_kinds: BTreeMap<Vec<usize>, Vec<(AbilityScores, Least)>> = BTreeMap::new();
    for ((clamped, taken_kinds), least) in states {
        by_kinds
            .entry(taken_kinds)
            .or_default()
            .push((clamped, least));
    }
    for (taken_kinds, finals) in by_kinds {
        let choices = choose(kinds, &taken_kinds, taken);
        for (clamped, least) in &finals {
            let abilities = *least
                .scores
                .iter()
                .min()
                .unwrap_or_else(|| unreachable!("a state keeps at least one set of scores"));
            for chosen in &choices {
                let mut required = background.required.clone();
                required.extend(chosen.required.iter().copied());
                let key = OriginKey {
                    background: background.clone(),
                    feats: chosen.effects.clone(),
                    str_modifier: AbilityScores::modifier(clamped.str),
                    required,
                };
                let candidate = OriginAndFeats {
                    background: join.backgrounds[least.pair].id.clone(),
                    origin_feat: join.backgrounds[least.pair].origin_feat.clone(),
                    abilities,
                    feats: chosen.feats.clone(),
                };
                match table.entry(key) {
                    std::collections::btree_map::Entry::Vacant(slot) => {
                        slot.insert(candidate);
                    }
                    std::collections::btree_map::Entry::Occupied(mut found) => {
                        if candidate < *found.get() {
                            found.insert(candidate);
                        }
                    }
                }
            }
        }
    }
}

/// Adds real `scores`, reached by `pair`, to `state` of `states`, where the slots to come can
/// raise each ability by at most `rise`.
fn add(
    states: &mut BTreeMap<State, Least>,
    state: State,
    pair: usize,
    scores: AbilityScores,
    rise: &[i32; 6],
) {
    match states.entry(state) {
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(Least::of(pair, scores));
        }
        std::collections::btree_map::Entry::Occupied(mut found) => {
            found.get_mut().add(pair, scores, rise);
        }
    }
}

/// One choice of feats for a multiset of kinds: the feats, sorted, their effects in that
/// order, and the required IDs they name.
struct Chosen {
    feats: Vec<ContentId>,
    effects: Vec<usize>,
    required: Required,
}

/// Every choice of members for the kinds `taken_kinds` (sorted, each as often as it is
/// taken): distinct members of a non-repeatable kind, never `taken`, the background's
/// Origin feat; any members of a repeatable one.
fn choose(kinds: &[Kind<'_>], taken_kinds: &[usize], taken: Option<&ContentId>) -> Vec<Chosen> {
    let mut partial: Vec<Vec<&Feat>> = vec![Vec::new()];
    let mut rest = taken_kinds;
    while let Some(&index) = rest.first() {
        let count = rest.iter().take_while(|&&k| k == index).count();
        rest = &rest[count..];
        let kind = &kinds[index];
        let members: Vec<&Feat> = (kind.members.iter().copied())
            .filter(|feat| kind.record.repeatable || Some(&feat.record.id) != taken)
            .collect();
        let mut picks = Vec::new();
        pick(
            &members,
            count,
            kind.record.repeatable,
            &mut Vec::new(),
            &mut picks,
        );
        partial = partial
            .iter()
            .flat_map(|before| {
                picks.iter().map(move |picked| {
                    let mut both = before.clone();
                    both.extend(picked.iter().copied());
                    both
                })
            })
            .collect();
    }
    partial
        .into_iter()
        .map(|mut feats| {
            feats.sort_by(|a, b| a.record.id.cmp(&b.record.id));
            Chosen {
                feats: feats.iter().map(|feat| feat.record.id.clone()).collect(),
                effects: feats.iter().map(|feat| feat.effects).collect(),
                required: feats
                    .iter()
                    .flat_map(|feat| &feat.required)
                    .copied()
                    .collect(),
            }
        })
        .collect()
}

/// Pushes onto `out` each choice of `count` of `members`, in their order: distinct ones,
/// or with repeats if `repeats`.
fn pick<'j>(
    members: &[&'j Feat],
    count: usize,
    repeats: bool,
    picked: &mut Vec<&'j Feat>,
    out: &mut Vec<Vec<&'j Feat>>,
) {
    if count == 0 {
        out.push(picked.clone());
        return;
    }
    for (i, &feat) in members.iter().enumerate() {
        picked.push(feat);
        let from = if repeats { i } else { i + 1 };
        pick(&members[from..], count - 1, repeats, picked, out);
        picked.pop();
    }
}

/// `scores` after each way of taking `increase`, or `scores` alone without one.
fn raised(increase: Option<&AbilityIncrease>, scores: AbilityScores) -> Vec<AbilityScores> {
    match increase {
        None => vec![scores],
        Some(increase) => increased(increase, scores),
    }
}

/// How a walk's state holds each ability before each slot (the module doc's "Scores
/// clamped").
struct Clamp {
    /// Before slot `i` (and, last, after every slot), each ability's range.
    steps: Vec<[Held; 6]>,
    /// Before slot `i` (and, last, after every slot), the most the slots to come can raise
    /// each ability, Str to Cha; `i32::MAX` each if an increase can lower a score.
    rise: Vec<[i32; 6]>,
}

/// How a walk's state holds one ability.
#[derive(Debug, Clone, Copy)]
enum Held {
    /// Exactly.
    Exact,
    /// Within `low - 1..=high`: a score below `low` is `low - 1`, one above `high` is
    /// `high`.
    Within { low: i32, high: i32 },
    /// Not at all: 0.
    Unread,
}

impl Clamp {
    /// The clamp for a walk over `slots` with `feats`.
    fn new(feats: &[Feat], slots: &[FeatSlot]) -> Clamp {
        let records: Vec<&FeatRecord> = feats.iter().map(|feat| &feat.record).collect();
        // A lowered score would break the argument: then every ability is kept exactly.
        let lowers = an_increase_lowers(records.iter().copied());
        let steps = (0..=slots.len())
            .map(|step| {
                Ability::ALL.map(|ability| {
                    if ability == Ability::Str || lowers {
                        Held::Exact
                    } else {
                        range(&records, &slots[step..], ability)
                    }
                })
            })
            .collect();
        let rise = (0..=slots.len())
            .map(|step| {
                Ability::ALL.map(|ability| {
                    if lowers {
                        i32::MAX
                    } else {
                        rise(&records, &slots[step..], ability)
                    }
                })
            })
            .collect();
        Clamp { steps, rise }
    }

    /// `scores` as the state before slot `step` holds them.
    fn at(&self, step: usize, scores: AbilityScores) -> AbilityScores {
        let mut clamped = scores;
        for (ability, range) in Ability::ALL.into_iter().zip(self.steps[step]) {
            let score = clamped.get_mut(ability);
            match range {
                Held::Exact => {}
                Held::Unread => *score = 0,
                Held::Within { low, high } => *score = (*score).clamp(low - 1, high),
            }
        }
        clamped
    }
}

/// Whether an increase of `feats` can lower a score, which breaks the clamp ("Scores
/// clamped", above): then a walk, and the Base array skyline, clamp nothing.
pub(crate) fn an_increase_lowers<'f>(feats: impl IntoIterator<Item = &'f FeatRecord>) -> bool {
    (feats.into_iter())
        .filter_map(|feat| feat.ability_increase.as_ref())
        .flat_map(|increase| &increase.alternatives)
        .any(|alternative| alternative.amount < 0)
}

/// How the slots `to_come` read `ability`, given `feats`.
fn range(feats: &[&FeatRecord], to_come: &[FeatSlot], ability: Ability) -> Held {
    let names = |feat: &&&FeatRecord| {
        (feat.prerequisite.ability.as_ref()).is_some_and(|needs| needs.abilities.contains(&ability))
    };
    let high = feats
        .iter()
        .filter(names)
        .filter_map(|feat| feat.prerequisite.ability.as_ref())
        .map(|needs| needs.score)
        .max();
    let mut low: Option<i32> = None;
    // The most `ability` can rise before each slot to come.
    let mut rise = 0;
    for slot in to_come {
        for needs in (feats.iter().filter(|feat| fits(slot, feat)))
            .filter(names)
            .filter_map(|feat| feat.prerequisite.ability.as_ref())
        {
            let reach = needs.score - rise;
            low = Some(low.map_or(reach, |low| low.min(reach)));
        }
        rise += slot_rise(feats, slot, ability);
    }
    match (low, high) {
        (Some(low), Some(high)) => Held::Within { low, high },
        _ => Held::Unread,
    }
}

/// The most the slots `to_come` can raise `ability`, given `feats`.
fn rise(feats: &[&FeatRecord], to_come: &[FeatSlot], ability: Ability) -> i32 {
    to_come
        .iter()
        .map(|slot| slot_rise(feats, slot, ability))
        .sum()
}

/// The most a feat of `feats` that `slot` takes can raise `ability`.
fn slot_rise(feats: &[&FeatRecord], slot: &FeatSlot, ability: Ability) -> i32 {
    (feats.iter())
        .filter(|feat| fits(slot, feat))
        .filter_map(|feat| feat.ability_increase.as_ref())
        .flat_map(|increase| &increase.alternatives)
        .filter(|alternative| alternative.abilities.contains(&ability))
        .map(|alternative| alternative.amount)
        .max()
        .unwrap_or(0)
}

/// Whether `slot` takes feats of `feat`'s category and level.
fn fits(slot: &FeatSlot, feat: &FeatRecord) -> bool {
    feat.category
        .is_some_and(|category| slot.categories.contains(&category))
        && feat
            .prerequisite
            .level
            .is_none_or(|level| level <= slot.level)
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

/// `base` raised by each choice of a background's increases over the abilities `listed`:
/// +2 and +1 to two different abilities it lists, or +1 to each of three.
fn with_background(listed: &[Ability], base: AbilityScores) -> Vec<AbilityScores> {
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

/// What a listing's choices must keep to: the effects of the feats still to take (a
/// multiset, as a list), and the final Str scores the class's modifier allows, with the
/// most the slots from each on can raise Str.
struct Bounds {
    effects: Vec<usize>,
    strs: RangeInclusive<i32>,
    /// `headroom[i]`: the most the slots from the `i`th on can raise Str.
    headroom: Vec<i32>,
}

/// Takes a feat in each of `slots` in turn, after the feats `taken`, at `scores`, within
/// `bounds`, and calls `done` with the feats this call took and the final scores of each
/// complete choice. A choice that cannot end within `bounds` is not followed. Stops as
/// soon as `done` breaks, and says whether it did.
fn fill<'p>(
    feats: &[&'p Feat],
    slots: &[FeatSlot],
    taken: &mut Vec<&'p ContentId>,
    scores: AbilityScores,
    bounds: &mut Bounds,
    done: &mut dyn FnMut(&[&'p ContentId], AbilityScores) -> ControlFlow<()>,
) -> ControlFlow<()> {
    let from = taken.len();
    fill_from(feats, slots, 0, taken, from, scores, bounds, done)
}

/// [`fill`], at slot `at`, with the feats it has taken so far at `taken[from..]`.
#[expect(
    clippy::too_many_arguments,
    reason = "the recursion's state, each argument a part of it"
)]
fn fill_from<'p>(
    feats: &[&'p Feat],
    slots: &[FeatSlot],
    at: usize,
    taken: &mut Vec<&'p ContentId>,
    from: usize,
    scores: AbilityScores,
    bounds: &mut Bounds,
    done: &mut dyn FnMut(&[&'p ContentId], AbilityScores) -> ControlFlow<()>,
) -> ControlFlow<()> {
    // Increases never lower Str, nor raise it by more than the slots left can.
    if scores.str > *bounds.strs.end()
        || raised_by(scores.str, bounds.headroom[at]) < *bounds.strs.start()
    {
        return ControlFlow::Continue(());
    }
    let Some(slot) = slots.get(at) else {
        return done(&taken[from..], scores);
    };
    for &feat in feats {
        let record = &feat.record;
        if !admits(slot, record, scores) || (!record.repeatable && taken.contains(&&record.id)) {
            continue;
        }
        let Some(left) = bounds.effects.iter().position(|&e| e == feat.effects) else {
            continue;
        };
        bounds.effects.swap_remove(left);
        taken.push(&record.id);
        for raised in raised(record.ability_increase.as_ref(), scores) {
            fill_from(feats, slots, at + 1, taken, from, raised, bounds, done)?;
        }
        taken.pop();
        bounds.effects.push(feat.effects);
    }
    ControlFlow::Continue(())
}

/// Whether `slot` takes `feat` at `scores`, retaking aside: a category the slot takes, and
/// a prerequisite met at the slot's level and these scores.
fn admits(slot: &FeatSlot, feat: &FeatRecord, scores: AbilityScores) -> bool {
    fits(slot, feat)
        && feat.prerequisite.ability.as_ref().is_none_or(|needs| {
            needs
                .abilities
                .iter()
                .any(|&ability| scores.get(ability) >= needs.score)
        })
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

    #[test]
    fn scores_stay_below_others_when_no_increase_to_come_can_reorder_them() {
        let with = |dex, con| AbilityScores {
            dex,
            con,
            ..scores(15, 10)
        };
        let none = [0; 6];
        let two_to_dex = [0, 2, 0, 0, 0, 0];
        assert!(
            below(&with(12, 10), &with(14, 12), &two_to_dex),
            "lower in every ability"
        );
        assert!(below(&with(12, 10), &with(12, 10), &none), "equal");
        assert!(
            below(&with(12, 14), &with(13, 10), &two_to_dex),
            "lower in Dex, the first that differs, and 14 at most after +2"
        );
        assert!(!below(&with(13, 10), &with(12, 14), &two_to_dex));
        // Dex 18 and 19 both reach 20 after +2, and then Con orders them the other way.
        assert!(below(&with(18, 14), &with(19, 10), &none));
        assert!(!below(&with(18, 14), &with(19, 10), &two_to_dex));
    }
}
