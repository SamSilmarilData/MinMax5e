//! The target rule every front end shares (#146, D13): an AC and HP given win, and the
//! Encounter Baseline at the character's level fills in whichever is not given.

use std::num::NonZeroU32;

use mm_core::{AssumptionSet, EncounterProfile, Level, LevelError};

fn hp(hp: u32) -> NonZeroU32 {
    NonZeroU32::new(hp).expect("not zero")
}

fn against(target_ac: i32, target_hp: u32) -> AssumptionSet {
    AssumptionSet::against(EncounterProfile {
        target_ac,
        target_hp: hp(target_hp),
    })
}

#[test]
fn with_neither_given_the_target_is_the_baseline_at_the_level() {
    // Level 8: Dunn's AC 16, and HP 10 + 17 × 8.
    assert_eq!(
        AssumptionSet::target(8_usize, None, None),
        Ok(against(16, 146))
    );
}

#[test]
fn a_given_ac_or_hp_overrides_the_baselines() {
    assert_eq!(
        AssumptionSet::target(8_usize, Some(20), None),
        Ok(against(20, 146))
    );
    assert_eq!(
        AssumptionSet::target(8_usize, None, Some(hp(99))),
        Ok(against(16, 99))
    );
}

#[test]
fn with_both_given_the_level_is_not_read() {
    for level in [0_usize, 8, 21] {
        assert_eq!(
            AssumptionSet::target(level, Some(17), Some(hp(60))),
            Ok(against(17, 60))
        );
    }
}

#[test]
fn a_level_out_of_range_fails_only_when_the_baseline_is_needed() {
    for (ac, hp) in [(None, None), (Some(17), None), (None, Some(hp(60)))] {
        assert_eq!(
            AssumptionSet::target(21_usize, ac, hp),
            Err(LevelError::OutOfRange(21))
        );
    }
}

#[test]
fn a_level_already_checked_cannot_fail() {
    let Ok(assumptions) = AssumptionSet::target(Level::MAX, None, None);
    // Level 20: Dunn's AC 20, and HP 10 + 17 × 20.
    assert_eq!(assumptions, against(20, 350));
}
