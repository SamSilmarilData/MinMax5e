//! The Base array K-skyband (spec #151, #154): before the origin join, the Base arrays the
//! Query's variant makes, less those that cannot reach the top K, K being the Candidate
//! pool's size ([`Options::pool_size`](crate::Options::pool_size)), as at the origin stage.
//! It applies to every variant, given arrays included, and only with pruning on.
//!
//! # The abilities the pack reads
//!
//! Compile reads Str alone from a Build's scores, as every attack's ability
//! (`mm_engine::compile`), and legality reads each ability a feat prerequisite names
//! ([`read_abilities`]). No other ability changes a kit or what a Build may take, so arrays
//! are compared on these alone.
//!
//! # Clamped scores
//!
//! An ability only prerequisites read is compared up to the highest prerequisite score
//! that names it, and any score above that as equal to it (#176; #154's heads-up on #152):
//! both pass every prerequisite, and stay above it after any increase, since increases
//! never lower a score. So two arrays that differ only above those scores make the same
//! kits by the same choices, and case 1 below merges them. Str, which compile reads, is
//! compared exactly. Were any increase in the pack to lower a score, nothing is clamped.
//! Real content's prerequisites all ask for 13, which takes point buy's 191,587 arrays to
//! 61,597 (unpinned: a reading of the XPHB pack, #176); the fixture pack's sole
//! prerequisite names Str, so there it clamps nothing.
//!
//! # Why comparing raw scores is safe
//!
//! Every reader is monotone in the scores: a prerequisite is a minimum, and DPR never
//! falls as to-hit or damage rises (research 15's relations). So if array A is at least
//! array B in every ability the pack reads, each Build from B can be repeated from A with
//! the same background, increases and feats, and no score lower: it is legal, and its E is
//! at least as high at every grid point.
//!
//! "At least as high" does not by itself drop B, as two cases show (#154):
//!
//! - **A tie.** A Build from A can make the same kit as B's, and then which of them is the
//!   kit's canonical Build (the least, ADR-0049) depends on B: Str 16 and Str 18 both
//!   reach 20 after +4, so dropping the Str 16 array would show another of the kit's Builds
//!   than brute force's least.
//! - **Shared kits.** Two arrays above B that differ only in an ability a prerequisite
//!   reads (Dex 13 and Dex 14, with no Dex 14 prerequisite) give B's Builds the same
//!   counterpart kit, so K of them need not put K kits above B's.
//!
//! The skyband is built from the two cases that hold exactly:
//!
//! 1. **Arrays equal on the abilities read**, clamped, make the same kits, by the same
//!    choices, at the same E. Their least stands for all of them: adding the same
//!    increases keeps their order, so it gives each of those kits its least Build. The rest
//!    are dropped,
//!    and with them the DPR-neutral alternatives that started from them. (The order holds
//!    unless increases take an ability no reader reads, or one read only above its clamp,
//!    to the cap of 20 in both; the shown Build is then another Build of the same kit.)
//! 2. **The K-skyband** over what is left: an array stays while fewer than K others
//!    dominate it, A dominating B when A is at least B in every ability read and its Str
//!    keeps a higher modifier under every increase the background and feats could give
//!    both ([`skyline::strictly_above`]). Each Build from B then has a counterpart from A
//!    with a higher Str modifier: a different kit, with strictly the higher E at every grid
//!    point (the [`lattice`](crate::lattice) module doc's argument). Dominators count only
//!    as a chain, each a modifier above the one below, so K of them are K distinct kits
//!    ranked above every Build from B, and none of B's Builds reaches the top K anywhere.
//!
//! Point buy's 191,587 arrays fall to one per Str score on the fixture pack, which reads
//! Str alone, as `crates/mm-cli/tests/solve.rs`'s
//! `by_default_a_solve_takes_every_point_buy_array_and_counts_the_skybands_collapse`
//! pins. Real content reads more abilities; #152 reads the collapse there.

use std::collections::BTreeMap;

use mm_core::kind;
use mm_core::records::{FeatRecord, FeatSlot};
use mm_core::{Ability, AbilityScores, Ruleset};
use mm_load::Pack;

use crate::skyline;

/// The abilities compile reads from a Build's scores: Str, every attack's ability.
/// Copied from `mm_engine`'s kit compile, not read from it: when compile reads another
/// ability, it joins this list.
const COMPILE_READS: [Ability; 1] = [Ability::Str];

/// Every ability `pack` reads, sorted and each once: Str, which compile reads, and each a
/// feat prerequisite names; each with the highest score it is read up to ("Clamped
/// scores", above): `i32::MAX` for an ability compile reads, else the highest
/// prerequisite score that names it.
fn read_abilities<R: Ruleset>(pack: &Pack<R>) -> Vec<(Ability, i32)> {
    let feats = pack.features_defs::<kind::Feat>();
    // An increase that lowers a score would break the clamp: then nothing is clamped.
    let lowers = (feats.iter())
        .filter_map(|def| def.record.ability_increase.as_ref())
        .flat_map(|increase| &increase.alternatives)
        .any(|alternative| alternative.amount < 0);
    let named = feats
        .iter()
        .filter_map(|def| def.record.prerequisite.ability.as_ref())
        .flat_map(|needs| {
            needs
                .abilities
                .iter()
                .map(|&ability| (ability, needs.score))
        });
    let mut read: BTreeMap<Ability, i32> = BTreeMap::new();
    for (ability, score) in named {
        let highest = read.entry(ability).or_insert(score);
        *highest = (*highest).max(score);
    }
    for ability in COMPILE_READS {
        read.insert(ability, i32::MAX);
    }
    if lowers {
        for highest in read.values_mut() {
            *highest = i32::MAX;
        }
    }
    read.into_iter().collect()
}

/// The Base arrays of `arrays` (sorted, each once) that the K-skyband keeps on `pack`,
/// for Builds whose feats fill one of `slot_lists`. Sorted.
pub(crate) fn skyband<'s, R: Ruleset>(
    pack: &Pack<R>,
    arrays: Vec<AbilityScores>,
    slot_lists: impl IntoIterator<Item = &'s [FeatSlot]>,
    k: usize,
) -> Vec<AbilityScores> {
    let feats: Vec<&FeatRecord> = pack
        .features_defs::<kind::Feat>()
        .iter()
        .map(|def| &def.record)
        .collect();
    // The most the background and the feats can raise Str: the headroom over which a
    // dominator's Str must keep the higher modifier.
    let feats_most = slot_lists
        .into_iter()
        .map(|slots| crate::origin::str_headroom(slots, &feats))
        .max()
        .unwrap_or(0);
    keep(
        arrays,
        &read_abilities(pack),
        k,
        crate::origin::BACKGROUND_MOST + feats_most,
    )
}

/// `scores` on the abilities `read`, each at most the highest score it is read up to, every
/// other score 0.
fn on_read(scores: AbilityScores, read: &[(Ability, i32)]) -> AbilityScores {
    let mut projected = AbilityScores {
        str: 0,
        dex: 0,
        con: 0,
        int: 0,
        wis: 0,
        cha: 0,
    };
    for &(ability, highest) in read {
        *projected.get_mut(ability) = scores.get(ability).min(highest);
    }
    projected
}

/// Whether `high` is at least `low` in every ability but Str (each projected on the
/// abilities read, so the others are 0 in both).
fn at_least_besides_str(high: &AbilityScores, low: &AbilityScores) -> bool {
    Ability::ALL
        .into_iter()
        .filter(|&a| a != Ability::Str)
        .all(|a| high.get(a) >= low.get(a))
}

/// The Base arrays of `arrays` (sorted, each once) that the K-skyband keeps on the
/// abilities `read`, with `headroom` the most Str can still rise (the module doc says
/// which). Sorted.
fn keep(
    arrays: Vec<AbilityScores>,
    read: &[(Ability, i32)],
    k: usize,
    headroom: i32,
) -> Vec<AbilityScores> {
    // Step 1: one array for each set of scores on the abilities read, the least, which
    // comes first in sorted `arrays`.
    let mut least: BTreeMap<AbilityScores, AbilityScores> = BTreeMap::new();
    for array in arrays {
        least.entry(on_read(array, read)).or_insert(array);
    }
    // Step 2: a chain of dominators has at most as many links as there are distinct Str
    // scores above the array's, so an array with fewer than K above it stays without a
    // search. Point buy's Str runs 8 to 15, so at most 7 distinct scores sit above any
    // array it makes: at the default pool of 20 every one stays here (unpinned).
    let mut strs: Vec<i32> = least.keys().map(|point| point.str).collect();
    strs.sort_unstable();
    strs.dedup();
    let mut kept: Vec<AbilityScores> = least
        .iter()
        .filter(|&(point, _)| {
            let above = strs.iter().filter(|&&s| s > point.str).count();
            above < k || chain(point, least.keys(), headroom) < k
        })
        .map(|(_, &array)| array)
        .collect();
    kept.sort_unstable();
    kept
}

/// The longest chain of `points` that climbs from `from`, each at least `from` in every
/// ability but Str, and each link's Str [`skyline::strictly_above`] the last's.
fn chain<'p>(
    from: &AbilityScores,
    points: impl Iterator<Item = &'p AbilityScores>,
    headroom: i32,
) -> usize {
    let mut strs: Vec<i32> = points
        .filter(|point| at_least_besides_str(point, from))
        .map(|point| point.str)
        .collect();
    strs.sort_unstable();
    strs.dedup();
    let mut length = 0;
    let mut at = from.str;
    for next in strs {
        if skyline::strictly_above(at, next, headroom) {
            length += 1;
            at = next;
        }
    }
    length
}
