//! A Query: what a Solve is asked (GLOSSARY.md, **Query**).
//!
//! Spec #89's S0 (#98) adds it with what the brute-force enumerator reads; S1 (#99)
//! fingerprints it as `QueryFp`, adds the grid point's advantage state and target
//! resistance, and gives it to `mm-cli solve`.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::{AbilityScores, AssumptionSet, BaseArrays, ContentId, Fp, FpHasher, Level};

/// What a Solve is asked: the constraints on the Builds it ranges over, how the Base arrays
/// they start from are made, the mode it ranks by, the Assumption Set they are evaluated
/// against, and the rest of the Encounter grid point it ranks at: the advantage state and
/// the target's resistance. The grid point's AC is the Assumption Set's target AC.
///
/// As a file, it is RON:
///
/// ```ron
/// (
///     level: 8,
///     class: Some("2024:class/test-warrior|tst"),
///     require: [],
///     forbid: [],
///     base_arrays: Given([(str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10)]),
///     mode: Sustained,
///     assumptions: (
///         encounter_profile: (target_ac: 17, target_hp: 146),
///         adventuring_day: (encounters: 4, rounds_per_encounter: 3, short_rests_after: [2]),
///         nova_rounds: 2,
///     ),
///     advantage: Normal,
///     resistance: Off,
/// )
/// ```
///
/// `class`, `require`, `forbid`, `advantage` and `resistance` may be left out, for any
/// class, none, none, `Normal` and `Off`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    /// The character level of every Build, all in one class: 1 to 20, checked as a file
    /// reads.
    pub level: Level,
    /// The class every Build takes, or any class in the pack.
    #[serde(default)]
    pub class: Option<ContentId>,
    /// Content IDs every Build names.
    #[serde(default)]
    pub require: Vec<ContentId>,
    /// Content IDs no Build names.
    #[serde(default)]
    pub forbid: Vec<ContentId>,
    /// How the Base arrays a Build may start from are made, before its background's and
    /// feats' increases.
    pub base_arrays: BaseArrays,
    /// The DPR the Solve ranks by.
    pub mode: Mode,
    pub assumptions: AssumptionSet,
    /// Whether every attack roll has advantage, disadvantage or neither.
    #[serde(default)]
    pub advantage: AdvantageState,
    /// Whether the target resists the damage dealt.
    #[serde(default)]
    pub resistance: Resistance,
}

impl Query {
    /// The `QueryFp` (architecture §1): a fingerprint of everything in the Query. The
    /// required and forbidden Content IDs and given Base arrays are sets, so their order and
    /// repeats do not change it. Point buy and the standard array hash as their names, not
    /// their arrays: a Query giving the same arrays has another `QueryFp` and the same
    /// result.
    pub fn fp(&self) -> Fp {
        let mut h = FpHasher::new("mm-core/QueryFp/2");
        h.u64(u8::from(self.level).into());
        match &self.class {
            None => h.str("any-class"),
            Some(class) => h.str("class").str(class.as_str()),
        };
        for ids in [&self.require, &self.forbid] {
            let ids: BTreeSet<&ContentId> = ids.iter().collect();
            h.u64(ids.len() as u64);
            for id in ids {
                h.str(id.as_str());
            }
        }
        match &self.base_arrays {
            BaseArrays::PointBuy => {
                h.str("point-buy");
            }
            BaseArrays::StandardArray => {
                h.str("standard-array");
            }
            BaseArrays::Given(arrays) => {
                let arrays: BTreeSet<&AbilityScores> = arrays.iter().collect();
                h.str("given").u64(arrays.len() as u64);
                for array in arrays {
                    for score in [
                        array.str, array.dex, array.con, array.int, array.wis, array.cha,
                    ] {
                        h.i64(score.into());
                    }
                }
            }
        }
        // Each `match` on `Mode`, `AdvantageState` or `Resistance` maps to its own target, and
        // `ParamsFp`'s tags are its own to version, though they read alike (#143).
        h.str(match self.mode {
            Mode::Nova => "nova",
            Mode::Sustained => "sustained",
        });
        let assumptions = &self.assumptions;
        let profile = assumptions.encounter_profile;
        let day = &assumptions.adventuring_day;
        h.i64(profile.target_ac.into())
            .u64(profile.target_hp.get().into())
            .u64(assumptions.nova_rounds.get().into())
            .u64(day.encounters().get().into())
            .u64(day.rounds_per_encounter().get().into())
            .u64(day.short_rests_after().len() as u64);
        for after in day.short_rests_after() {
            h.u64(after.get().into());
        }
        h.str(match self.advantage {
            AdvantageState::Disadvantage => "disadvantage",
            AdvantageState::Normal => "normal",
            AdvantageState::Advantage => "advantage",
        })
        .str(match self.resistance {
            Resistance::Off => "no-resistance",
            Resistance::On => "resistance",
        });
        h.finish()
    }
}

/// The DPR a Solve ranks by (GLOSSARY.md, **Nova DPR** and **Sustained DPR**).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mode {
    Nova,
    Sustained,
}

/// Whether attack rolls at an Encounter grid point have advantage, disadvantage or neither
/// (GLOSSARY.md, **Encounter grid**).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdvantageState {
    Disadvantage,
    #[default]
    Normal,
    Advantage,
}

/// Whether the target at an Encounter grid point resists the damage dealt (GLOSSARY.md,
/// **Encounter grid**).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resistance {
    #[default]
    Off,
    On,
}
