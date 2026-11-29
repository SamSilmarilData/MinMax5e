//! `TestRules`: a second Ruleset, so the edition-agnostic engine is tested against more
//! than 2024's economy before `mm-rules-2014` exists (ADR-0008, ADR-0034 amendment).

use mm_core::{ActionEconomy, Refresh, ResourceDecl, Ruleset, Sources};

/// A Ruleset with prefix `test` whose economy differs from 2024's only in its spend cap:
/// two spell slots a turn instead of one. It embeds no encodings; its content is the
/// fixture pack mirrored under its prefix ([`fixtures::kit_under`](crate::fixtures::kit_under)).
#[derive(Debug, Clone, Copy)]
pub struct TestRules;

impl Ruleset for TestRules {
    const PREFIX: &'static str = "test";

    fn resources() -> Vec<ResourceDecl> {
        vec![ResourceDecl {
            name: ResourceDecl::SPELL_SLOT,
            spend_cap_per_turn: 2,
            ordered: true,
            refresh: Refresh::LongRest,
        }]
    }

    fn actions() -> ActionEconomy {
        ActionEconomy {
            bonus_action: true,
            reaction: true,
        }
    }

    fn encodings() -> Sources {
        Sources { files: Vec::new() }
    }
}
