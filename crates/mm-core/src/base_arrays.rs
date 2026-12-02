//! How a Query's Base arrays are made (GLOSSARY.md, **Base array**; spec #151, #153):
//! point buy, the standard array, or arrays given directly.
//!
//! The 2024 character-creation rules, in our words: point buy spends 27 points on six
//! scores from 8 to 15, a score costing 0, 1, 2, 3, 4, 5, 7 or 9 points as it runs from 8 to
//! 15, and need not spend them all; the standard array places 15, 14, 13, 12, 10 and 8, one
//! score to each ability.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{Ability, AbilityScores};

/// How a Query's Base arrays are made. As a file, it is RON: `PointBuy`, `StandardArray`,
/// or `Given([(str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10), …])`. A file that gives
/// no arrays is refused as it reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Unchecked")]
pub enum BaseArrays {
    /// Every array point buy allows with its 27 points.
    PointBuy,
    /// Every placement of the standard array.
    StandardArray,
    /// The arrays given, as a set: their order and repeats do not matter.
    Given(Vec<AbilityScores>),
}

/// Why a file's Base arrays are refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BaseArraysError {
    #[error("a Query that gives its Base arrays gives at least one")]
    NoneGiven,
}

/// [`BaseArrays`] as a file writes it, before it is checked.
#[derive(Deserialize)]
#[serde(rename = "BaseArrays")]
enum Unchecked {
    PointBuy,
    StandardArray,
    Given(Vec<AbilityScores>),
}

impl TryFrom<Unchecked> for BaseArrays {
    type Error = BaseArraysError;

    fn try_from(arrays: Unchecked) -> Result<BaseArrays, BaseArraysError> {
        match arrays {
            Unchecked::PointBuy => Ok(BaseArrays::PointBuy),
            Unchecked::StandardArray => Ok(BaseArrays::StandardArray),
            Unchecked::Given(arrays) if arrays.is_empty() => Err(BaseArraysError::NoneGiven),
            Unchecked::Given(arrays) => Ok(BaseArrays::Given(arrays)),
        }
    }
}

/// The points point buy spends.
const POINT_BUY_BUDGET: u32 = 27;

/// Each score point buy allows, with its cost.
const POINT_BUY_COSTS: [(i32, u32); 8] = [
    (8, 0),
    (9, 1),
    (10, 2),
    (11, 3),
    (12, 4),
    (13, 5),
    (14, 7),
    (15, 9),
];

/// Every score at 8, the lowest point buy allows, before any is placed or bought.
const LOWEST: AbilityScores = AbilityScores {
    str: 8,
    dex: 8,
    con: 8,
    int: 8,
    wis: 8,
    cha: 8,
};

/// The standard array's scores.
const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];

impl BaseArrays {
    /// The Base arrays this makes, sorted and each once.
    pub fn expand(&self) -> Vec<AbilityScores> {
        match self {
            BaseArrays::PointBuy => BaseArrays::point_buy(POINT_BUY_BUDGET),
            BaseArrays::StandardArray => {
                let (mut scores, mut out) = (LOWEST, BTreeSet::new());
                place(&mut scores, 0, &mut STANDARD_ARRAY.to_vec(), &mut out);
                out.into_iter().collect()
            }
            BaseArrays::Given(arrays) => {
                let arrays: BTreeSet<AbilityScores> = arrays.iter().copied().collect();
                arrays.into_iter().collect()
            }
        }
    }

    /// Every array point buy allows with `budget` points, sorted and each once. A Query's
    /// point buy has 27; other budgets are for tests, which need a space brute force can
    /// cover.
    #[doc(hidden)]
    pub fn point_buy(budget: u32) -> Vec<AbilityScores> {
        let (mut scores, mut out) = (LOWEST, Vec::new());
        spend(&mut scores, 0, budget, &mut out);
        out.sort_unstable();
        out
    }
}

/// Each array from `scores` with the abilities from `next` on bought within `left`
/// points, into `out`.
fn spend(scores: &mut AbilityScores, next: usize, left: u32, out: &mut Vec<AbilityScores>) {
    let Some(&ability) = Ability::ALL.get(next) else {
        out.push(*scores);
        return;
    };
    for &(score, cost) in POINT_BUY_COSTS
        .iter()
        .take_while(|&&(_, cost)| cost <= left)
    {
        *scores.get_mut(ability) = score;
        spend(scores, next + 1, left - cost, out);
    }
}

/// Each placement of `left` on the abilities from `next` on, after `scores`, into `out`.
fn place(
    scores: &mut AbilityScores,
    next: usize,
    left: &mut Vec<i32>,
    out: &mut BTreeSet<AbilityScores>,
) {
    let Some(&ability) = Ability::ALL.get(next) else {
        out.insert(*scores);
        return;
    };
    for i in 0..left.len() {
        let score = left.remove(i);
        *scores.get_mut(ability) = score;
        place(scores, next + 1, left, out);
        left.insert(i, score);
    }
}
