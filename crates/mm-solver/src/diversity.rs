//! Diversity (ADR-0018): the shown Builds are the best of each Build Signature, re-ranked
//! by Maximal Marginal Relevance, so that the top K are K real options rather than one
//! Build K ways.
//!
//! # The Build Signature
//!
//! A Build's [`BuildSignature`] is its coarse identity (GLOSSARY.md, **Build Signature**):
//!
//! - **class split**: each class it takes, with its levels in it;
//! - **subclasses**;
//! - **weapon style** ([`WeaponStyle`]): how it wields its weapon, read from the weapon's
//!   properties, so two weapons used the same way (two Two-Handed blades) are one style,
//!   and a property that changes no way of wielding (Heavy) splits none;
//! - **key feats**: its Origin feat and feats that act in combat themselves (a feature
//!   with a rider or a grant), other than fighting styles. A fighting style goes with a
//!   way of wielding, which the weapon style already names: a Build with a style its
//!   weapon cannot use is the same option as one with a style it can. A feat with no
//!   rider or grant changes a kit only by its increase, which is a +1 shuffle, not a
//!   different option.
//!
//! Species, background and ability scores are left out: they change the numbers of a
//! kit, not the kind of Build it is.

use std::collections::BTreeSet;

use mm_core::records::{FeatCategory, WeaponProperty};
use mm_core::{Build, ContentId, Ruleset, kind};
use mm_load::Pack;
use serde::Serialize;

use crate::grid::{Grid, GridPoint};
use crate::pool::Candidate;

/// How a Build wields its weapon, from the weapon's properties: the weapon-style part of its
/// Build Signature. Research 05 §5's other weapon styles (ranged, polearm, dual-wield, shield)
/// join as the properties and Loadouts that tell them apart are modelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum WeaponStyle {
    /// A Two-Handed weapon.
    TwoHanded,
    /// A Light weapon, not Two-Handed.
    Light,
    /// Any other weapon, held in one hand; and a Build whose weapon the pack lacks, which
    /// no compiled Build is.
    OneHanded,
}

impl WeaponStyle {
    /// The style of a weapon with `properties`.
    pub fn of(properties: &[WeaponProperty]) -> WeaponStyle {
        if properties.contains(&WeaponProperty::TwoHanded) {
            WeaponStyle::TwoHanded
        } else if properties.contains(&WeaponProperty::Light) {
            WeaponStyle::Light
        } else {
            WeaponStyle::OneHanded
        }
    }
}

/// The coarse identity of a Build that decides whether two Builds are meaningfully
/// different (the module doc's "The Build Signature").
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct BuildSignature {
    /// Each class taken, with the levels in it, in Content ID order.
    pub classes: Vec<(ContentId, usize)>,
    pub subclasses: Vec<ContentId>,
    pub weapon_style: WeaponStyle,
    /// The key feats, in Content ID order, each once.
    pub feats: Vec<ContentId>,
}

impl BuildSignature {
    /// `build`'s signature, its weapon and feats read from `pack`. A weapon or feat the
    /// pack lacks, which no compiled Build names, adds nothing.
    pub fn of<R: Ruleset>(pack: &Pack<R>, build: &Build) -> BuildSignature {
        let mut classes: Vec<(ContentId, usize)> = Vec::new();
        for class in &build.levels {
            match classes.iter_mut().find(|(id, _)| id == class) {
                Some((_, levels)) => *levels += 1,
                None => classes.push((class.clone(), 1)),
            }
        }
        classes.sort();
        let weapon_style = pack
            .weapon(&build.loadout.main_hand)
            .map_or(WeaponStyle::OneHanded, |weapon| {
                WeaponStyle::of(&pack[weapon].properties)
            });
        let feats: BTreeSet<ContentId> = std::iter::once(&build.origin_feat)
            .chain(&build.feats)
            .filter(|feat| is_key(pack, feat))
            .cloned()
            .collect();
        BuildSignature {
            classes,
            subclasses: build.subclasses.clone(),
            weapon_style,
            feats: feats.into_iter().collect(),
        }
    }
}

/// Whether `feat` is a key feat: not a fighting style, and with a feature that has a
/// rider or a grant.
fn is_key<R: Ruleset>(pack: &Pack<R>, feat: &ContentId) -> bool {
    pack.features_def::<kind::Feat>(feat).is_some_and(|found| {
        let def = &pack[found];
        def.record.category != Some(FeatCategory::FightingStyle)
            && def.encoding.as_ref().is_some_and(|encoding| {
                (encoding.features.iter())
                    .any(|feature| !feature.riders.is_empty() || !feature.grants.is_empty())
            })
    })
}

/// MMR's weight on relevance against similarity to the Builds already shown (research 05
/// §5's value). Unpinned: no Query of the fixture pack yet decides between nearby values.
const LAMBDA: f64 = 0.7;
/// The Quality floor (GLOSSARY.md): the least relevance, as a fraction of the Lens's #1, at
/// which MMR may promote a Build for being different (research 05 §5's value). It bounds
/// what diversity may promote, not what is shown: when fewer signatures clear it than the
/// result shows, the rest fill the list in Lens order, each carrying its relevance, so the
/// result says it is below the floor.
pub const QUALITY_FLOOR: f64 = 0.9;
/// How far behind a shown Build, as a fraction of its E, a collapsed Build of its
/// signature may fall and still be listed as its Sidegrade. It is 1 − [`QUALITY_FLOOR`],
/// so a Sidegrade is a Build that would clear the floor against its own card: one MMR
/// would have been allowed to show, had its signature been new.
const SIDEGRADE: f64 = 1.0 - QUALITY_FLOOR;

/// A shown Build: the Candidate the result shows, and its regret under the Lens.
pub(crate) type Shown<'p> = (&'p Candidate, Option<f64>);

/// A shown Build with its relevance ([`relevance`]) and its Sidegrades, each with its
/// regret under the Lens.
pub(crate) struct Card<'p> {
    pub(crate) shown: Shown<'p>,
    pub(crate) relevance: f64,
    pub(crate) sidegrades: Vec<Shown<'p>>,
}

/// The Builds to show from `ranked`, the pool in Lens order at `point` of `grid`, each
/// with its Sidegrades:
///
/// 1. **Collapse** ([`collapse`]): the first of each Build Signature in Lens order is its
///    winner; the others of the signature within [`SIDEGRADE`] of it are its Sidegrades.
/// 2. **MMR:** the Lens's #1 is shown first. Each next Build is the winner, of those whose
///    relevance is at least [`QUALITY_FLOOR`], with the most `λ·relevance − (1 − λ)·similarity`,
///    its similarity being the largest to a Build already shown ([`similarity`]); a tie
///    goes to the first in Lens order.
/// 3. **Fill:** if fewer than `top` winners clear the floor, the rest follow in Lens
///    order, so a Solve shows `top` Builds whenever the pool holds `top` signatures.
///    Research 05 §5 has the floor reject a Build outright, "so diversity never shows
///    junk"; here it stops diversity from promoting a weak Build over a stronger one,
///    and a Build below it is shown only where the Lens itself ranks it next among the
///    signatures, as the K real options spec #89 asks for (story 26).
///
/// A winner's relevance ([`relevance`]) is how close it comes to the Lens's #1, so the #1
/// has relevance 1, and diversity never changes it.
pub(crate) fn diversify<'p>(
    ranked: &[Shown<'p>],
    grid: &Grid,
    point: GridPoint,
    top: usize,
) -> Vec<Card<'p>> {
    let mut rest = collapse(ranked, grid, point);
    if rest.is_empty() {
        return rest;
    }
    let first = rest[0].shown;
    for card in &mut rest {
        card.relevance = relevance(grid, point, first, card.shown);
    }
    let mut shown = vec![rest.remove(0)];
    while shown.len() < top {
        let best = (rest.iter().enumerate())
            .filter(|(_, card)| card.relevance >= QUALITY_FLOOR)
            .map(|(i, card)| {
                let nearest = (shown.iter())
                    .map(|s| similarity(grid, point, s.shown.0, card.shown.0))
                    .fold(f64::NEG_INFINITY, crate::pool::larger);
                (i, LAMBDA * card.relevance - (1.0 - LAMBDA) * nearest)
            })
            // The first of the highest: a later one replaces it only if strictly higher.
            .fold(None, |best: Option<(usize, f64)>, next| match best {
                Some((_, score)) if next.1 <= score => best,
                _ => Some(next),
            });
        let Some((i, _)) = best else { break };
        shown.push(rest.remove(i));
    }
    let fill = top.saturating_sub(shown.len()).min(rest.len());
    shown.extend(rest.drain(..fill));
    shown
}

/// `ranked`, in Lens order, collapsed by Build Signature: a Card for each signature's
/// first, holding the others of it within [`SIDEGRADE`] of it as its Sidegrades.
fn collapse<'p>(ranked: &[Shown<'p>], grid: &Grid, point: GridPoint) -> Vec<Card<'p>> {
    let mut cards: Vec<Card<'p>> = Vec::new();
    for &member in ranked {
        let signature = &member.0.signature;
        match cards.iter_mut().find(|c| &c.shown.0.signature == signature) {
            Some(card) => {
                if gap(grid, point, card.shown, member) <= SIDEGRADE * e_at(grid, point, card.shown)
                {
                    card.sidegrades.push(member);
                }
            }
            None => cards.push(Card {
                shown: member,
                relevance: 1.0,
                sidegrades: Vec::new(),
            }),
        }
    }
    cards
}

/// How close `candidate` comes to `first`, the Lens's #1: `1 − gap / E₁`, where E₁ is
/// #1's E at `point` and the gap is how far `candidate` falls behind it under the Lens. If
/// E₁ is not above 0, 1 for no gap and 0 otherwise.
fn relevance(grid: &Grid, point: GridPoint, first: Shown<'_>, candidate: Shown<'_>) -> f64 {
    let (e1, gap) = (e_at(grid, point, first), gap(grid, point, first, candidate));
    if e1 > 0.0 {
        1.0 - gap / e1
    } else if gap > 0.0 {
        0.0
    } else {
        1.0
    }
}

/// A shown Build's E at `point`.
fn e_at(grid: &Grid, point: GridPoint, shown: Shown<'_>) -> f64 {
    shown.0.e.at(grid, point)
}

/// How far `b` falls behind `a` under the Lens: by E under the Expected Lens, by regret
/// under the Robust Lens.
fn gap(grid: &Grid, point: GridPoint, a: Shown<'_>, b: Shown<'_>) -> f64 {
    match (a.1, b.1) {
        (Some(regret_a), Some(regret_b)) => regret_b - regret_a,
        _ => e_at(grid, point, a) - e_at(grid, point, b),
    }
}

/// How alike two Builds are, from 0 to 1: the mean of their structural similarity (the
/// share of their Build Signature's four fields they agree on, the key feats by their
/// Jaccard index) and their behavioural similarity ([`shape`] of their AC sensitivity
/// curves: the change in E from each AC to the next across the Lanes at `point`'s horizon,
/// advantage state and resistance), so that a different shape across AC counts as
/// different (ADR-0018). The two are weighted equally because ADR-0018 names both and ranks
/// neither; the weight is unpinned, like [`LAMBDA`].
pub(crate) fn similarity(grid: &Grid, point: GridPoint, a: &Candidate, b: &Candidate) -> f64 {
    let (x, y) = (&a.signature, &b.signature);
    let same = |equal: bool| if equal { 1.0 } else { 0.0 };
    let shared = x.feats.iter().filter(|feat| y.feats.contains(feat)).count();
    let either = x.feats.len() + y.feats.len() - shared;
    #[expect(
        clippy::cast_precision_loss,
        reason = "a Build has a handful of feats, far below 2^52"
    )]
    let feats = if either == 0 {
        1.0
    } else {
        shared as f64 / either as f64
    };
    let structural = (same(x.classes == y.classes)
        + same(x.subclasses == y.subclasses)
        + same(x.weapon_style == y.weapon_style)
        + feats)
        / 4.0;
    let behavioural = shape(
        &sensitivity(a.e.lanes(grid, point)),
        &sensitivity(b.e.lanes(grid, point)),
    );
    f64::midpoint(structural, behavioural)
}

/// The change in E from each Lane to the next.
fn sensitivity(lanes: &[f64]) -> Vec<f64> {
    lanes.windows(2).map(|pair| pair[1] - pair[0]).collect()
}

/// How alike the directions of `a` and `b` are, from 0 to 1: `1 − d / √2`, where `d` is
/// the distance between them scaled to unit length, so curves at right angles or further
/// apart share no shape (0). 1 if both are zero, 0 if only one is.
///
/// Not their cosine: every Build's E falls as AC rises, so the sensitivity curves of the
/// fixture pack's Builds all point within a few degrees of each other, and their cosines
/// sit between 0.990 and 0.9997, a near-constant that would only dilute the structural
/// half. The distance spreads them about eight times wider (0.90 to 0.98), from the same
/// angle. These figures are unpinned: measured by hand on the headline Query's winners at
/// levels 4 and 8, at its grid point, when #103 chose the measure.
fn shape(a: &[f64], b: &[f64]) -> f64 {
    let dot = |u: &[f64], v: &[f64]| u.iter().zip(v).fold(0.0, |sum, (p, q)| sum + p * q);
    let (aa, bb) = (dot(a, a), dot(b, b));
    match (aa > 0.0, bb > 0.0) {
        (true, true) => {
            let cosine = dot(a, b) / (aa.sqrt() * bb.sqrt());
            // |â − b̂|² = 2 − 2·cos, which rounding can take just below 0.
            let squared = 2.0 - 2.0 * cosine;
            let d = if squared > 0.0 { squared.sqrt() } else { 0.0 };
            let alike = 1.0 - d / std::f64::consts::SQRT_2;
            if alike > 0.0 { alike } else { 0.0 }
        }
        (false, false) => 1.0,
        _ => 0.0,
    }
}
