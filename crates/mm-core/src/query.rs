//! A Query: what a Solve is asked (GLOSSARY.md, **Query**).
//!
//! Spec #89's S0 (#98) adds it with what the brute-force enumerator reads; S1 (#99)
//! fingerprints it as `QueryFp` and gives it to `mm-cli solve`.

use serde::{Deserialize, Serialize};

use crate::{AbilityScores, AssumptionSet, ContentId};

/// What a Solve is asked: the constraints on the Builds it ranges over, the base ability
/// arrays they start from, the mode it ranks by, and the Assumption Set they are evaluated
/// against.
///
/// As a file, it is RON:
///
/// ```ron
/// (
///     level: 8,
///     class: Some("2024:class/test-warrior|tst"),
///     require: [],
///     forbid: [],
///     base_arrays: [(str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10)],
///     mode: Sustained,
///     assumptions: (
///         encounter_profile: (target_ac: 17, target_hp: 146),
///         adventuring_day: (encounters: 4, rounds_per_encounter: 3, short_rests_after: [2]),
///         nova_rounds: 2,
///     ),
/// )
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// The character level of every Build, all in one class.
    pub level: u8,
    /// The class every Build takes, or any class in the pack.
    #[serde(default)]
    pub class: Option<ContentId>,
    /// Content IDs every Build names.
    #[serde(default)]
    pub require: Vec<ContentId>,
    /// Content IDs no Build names.
    #[serde(default)]
    pub forbid: Vec<ContentId>,
    /// The base ability arrays a Build may start from, before its background's and feats'
    /// increases: spec.md's custom inputs. Point buy and the standard array come later.
    pub base_arrays: Vec<AbilityScores>,
    /// The DPR the Solve ranks by.
    pub mode: Mode,
    pub assumptions: AssumptionSet,
}

/// The DPR a Solve ranks by (GLOSSARY.md, **Nova DPR** and **Sustained DPR**).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Nova,
    Sustained,
}
