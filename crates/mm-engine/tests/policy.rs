//! The forward pass follows the Policy the backward pass recorded (spec #12, seam 2: the
//! `mm-engine` facade on a raw Kit Shape and Kit Params).
//!
//! Each test that calls `evaluate` runs on both engines (`mm_testkit::evaluation`).

use std::num::NonZeroU32;

use mm_core::{AssumptionSet, EncounterProfile, RulingSet};
use mm_dice::Pmf;
use mm_engine::{
    AttackSource, CombatKit, Engine, Horizons, KitLabels, KitParams, KitShape, Mode, RowParams,
    RowShape, SlotShape,
};
use mm_testkit::evaluation::{lane, on_each_engine};
use mm_testkit::tolerance::assert_close;

/// A row that always hits at AC 16 except on a natural 1, dealing `hit` on a hit or crit.
fn row(hit: &Pmf) -> RowParams {
    RowParams {
        to_hit: 100,
        crit_on: 20,
        miss: Pmf::point(0),
        hit: hit.clone(),
        crit: hit.clone(),
    }
}

/// One Attack-action attack, chosen from rows with these damages.
fn kit(rows: &[&Pmf]) -> CombatKit {
    CombatKit {
        shape: KitShape {
            attacks_per_action: 1,
            rows: rows
                .iter()
                .map(|_| RowShape {
                    source: AttackSource::AttackAction,
                    crit_offers: None,
                    riders: Vec::new(),
                    hit_grants_advantage: false,
                })
                .collect(),
            riders: Vec::new(),
            slots: SlotShape::default(),
            rulings: RulingSet::default(),
            horizons: Horizons::default(),
        },
        params: KitParams {
            rows: rows.iter().map(|&hit| row(hit)).collect(),
            riders: Vec::new(),
            rulings: RulingSet::default(),
            advantage: mm_core::AdvantageState::Normal,
            resistance: mm_core::Resistance::Off,
        },
        labels: KitLabels::default(),
    }
}

/// The round-1 p90 at AC 16, on `engine`.
fn p90(engine: Engine, kit: &CombatKit) -> f64 {
    let assumptions = AssumptionSet {
        nova_rounds: NonZeroU32::MIN,
        ..AssumptionSet::against(EncounterProfile {
            target_ac: 16,
            target_hp: NonZeroU32::MIN,
        })
    };
    let nova = mm_engine::evaluate(kit, &assumptions, Mode::Nova, engine)
        .nova
        .expect("Nova mode");
    lane(&nova.lanes, 16).band.p90
}

#[test]
fn a_tie_in_mean_goes_to_the_lowest_option_in_the_forward_pass_too() {
    on_each_engine(|engine| {
        // Both rows deal 10 on average when they connect (19 times in 20): a steady 10, or 5
        // and 15 equally often. The means tie exactly, so the Policy takes the first row, and
        // the round's p90 is that row's: 10 for the steady row, 15 for the swingy one.
        let steady = Pmf::point(10);
        let swingy = Pmf::mix(&[(0.5, &Pmf::point(5)), (0.5, &Pmf::point(15))]);
        assert_close(p90(engine, &kit(&[&steady, &swingy])), 10.0);
        assert_close(p90(engine, &kit(&[&swingy, &steady])), 15.0);
    });
}

#[test]
fn the_forward_pass_takes_the_higher_mean_whatever_its_place() {
    on_each_engine(|engine| {
        // A steady 10 against a steady 12: the 12 is taken from either place.
        let ten = Pmf::point(10);
        let twelve = Pmf::point(12);
        assert_close(p90(engine, &kit(&[&ten, &twelve])), 12.0);
        assert_close(p90(engine, &kit(&[&twelve, &ten])), 12.0);
    });
}
