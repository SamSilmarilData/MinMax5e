//! The skyline of a join stage: Börzsönyi et al.'s operator in its presorted, window-scan
//! form, kept to the top K (ADR-0049). Why dominance here is Str alone, and why a row
//! needs K dominators before it goes, is argued in the [`lattice`](crate::lattice) module
//! doc.

use std::collections::BTreeMap;

use mm_core::AbilityScores;

/// The highest an increase takes an ability score (the 2024 rules, before Epic Boons).
pub(crate) const SCORE_CAP: i32 = 20;

/// `score` after increases totalling `by`, each stopping at [`SCORE_CAP`].
pub(crate) fn raised_by(score: i32, by: i32) -> i32 {
    if score < SCORE_CAP {
        (score + by).min(SCORE_CAP)
    } else {
        score
    }
}

/// Whether Str `high` keeps the higher modifier than `low` under every increase of up to
/// `headroom` given to both alike.
pub(crate) fn strictly_above(low: i32, high: i32, headroom: i32) -> bool {
    (0..=headroom).all(|by| {
        AbilityScores::modifier(raised_by(low, by)) < AbilityScores::modifier(raised_by(high, by))
    })
}

/// The rows of `rows` that fewer than `k` others dominate. `group` gives what a row must
/// share with a dominator and `strength` its Str (a score or a modifier); dominators count
/// only as a chain in which each stands `above` the one below it.
///
/// The window pass: rows are sorted by group and then by Str, highest first, so each row's
/// possible dominators are the ones before it in its group's window. No two rows of a
/// group share a Str.
pub(crate) fn top_k<T, G: Ord>(
    rows: Vec<T>,
    k: usize,
    group: impl Fn(&T) -> G,
    strength: impl Fn(&T) -> i32,
    above: impl Fn(i32, i32) -> bool,
) -> Vec<T> {
    let mut groups: BTreeMap<G, Vec<T>> = BTreeMap::new();
    for row in rows {
        groups.entry(group(&row)).or_default().push(row);
    }
    let mut kept = Vec::new();
    for (_, mut window) in groups {
        window.sort_by_key(|row| std::cmp::Reverse(strength(row)));
        let mut higher: Vec<i32> = Vec::new();
        for row in window {
            let score = strength(&row);
            if chain(score, &higher, &above) < k {
                kept.push(row);
            }
            higher.push(score);
        }
    }
    kept
}

/// The longest chain of `higher` that climbs from `from`, each link `above` the last.
/// `higher` is sorted highest first, so the lowest qualifying Str is taken at each step.
fn chain(from: i32, higher: &[i32], above: impl Fn(i32, i32) -> bool) -> usize {
    let mut length = 0;
    let mut at = from;
    for &next in higher.iter().rev() {
        if above(at, next) {
            length += 1;
            at = next;
        }
    }
    length
}
