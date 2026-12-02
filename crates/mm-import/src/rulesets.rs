//! `rulesets.toml`: which sources the import reads, and the Ruleset each belongs to
//! (ADR-0030). This is its minimal form, the source allowlist; #157 adds the class scope,
//! the 2014 sources' use and the drops.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The Ruleset whose pack the import writes. A source mapped to `2014` is read but not
/// written (spec #150: no 2014 pack yet).
pub const RULESET_2024: &str = "2024";

const RULESET_2014: &str = "2014";

/// The parsed `rulesets.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rulesets {
    /// Source code (as 5e.tools writes it, e.g. `XPHB`) → Ruleset prefix.
    sources: BTreeMap<String, String>,
}

/// Why `rulesets.toml` could not be read.
#[derive(Debug, thiserror::Error)]
pub enum RulesetsError {
    #[error("rulesets.toml is not valid: {0}")]
    Toml(#[from] toml::de::Error),
    #[error("rulesets.toml maps source {code} to `{ruleset}`; a Ruleset is 2024 or 2014")]
    UnknownRuleset { code: String, ruleset: String },
}

impl Rulesets {
    /// Reads `rulesets.toml`'s text.
    ///
    /// # Errors
    /// If it is not of that form, or names a Ruleset other than 2024 or 2014.
    pub fn parse(text: &str) -> Result<Rulesets, RulesetsError> {
        let rulesets: Rulesets = toml::from_str(text)?;
        for (source, ruleset) in &rulesets.sources {
            if ruleset != RULESET_2024 && ruleset != RULESET_2014 {
                return Err(RulesetsError::UnknownRuleset {
                    code: source.clone(),
                    ruleset: ruleset.clone(),
                });
            }
        }
        Ok(rulesets)
    }

    /// The Ruleset `source` belongs to, if it is allowlisted. Sources compare
    /// case-insensitively, as 5e.tools' references do.
    pub fn ruleset(&self, source: &str) -> Option<&str> {
        self.sources
            .iter()
            .find(|(listed, _)| listed.eq_ignore_ascii_case(source))
            .map(|(_, ruleset)| ruleset.as_str())
    }
}
