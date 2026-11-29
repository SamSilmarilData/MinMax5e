//! `TestRules`: a second Ruleset, so the edition-agnostic engine is tested against more
//! than 2024's economy before `mm-rules-2014` exists (ADR-0008, ADR-0034 amendment).

use mm_core::{ActionEconomy, ResourceDecl, Ruleset, Sources};
use mm_rules_2024::Rules2024;

/// A Ruleset with prefix `test` whose economy is 2024's but for its spend cap: two spell
/// slots a turn instead of one. It embeds no encodings; its content is the fixture pack
/// mirrored under its prefix ([`fixtures::kit_under`](crate::fixtures::kit_under)).
#[derive(Debug, Clone, Copy)]
pub struct TestRules;

impl Ruleset for TestRules {
    const PREFIX: &'static str = "test";

    /// 2024's resources, with the spell slot's spend cap raised to 2.
    fn resources() -> Vec<ResourceDecl> {
        Rules2024::resources()
            .into_iter()
            .map(|decl| {
                if decl.name == ResourceDecl::SPELL_SLOT {
                    ResourceDecl {
                        spend_cap_per_turn: 2,
                        ..decl
                    }
                } else {
                    decl
                }
            })
            .collect()
    }

    fn actions() -> ActionEconomy {
        Rules2024::actions()
    }

    fn encodings() -> Sources {
        Sources { files: Vec::new() }
    }
}
