//! `rulesets.toml`: which sources the import reads, the Ruleset each belongs to, and which
//! classes are in scope (ADR-0030). Its form:
//!
//! ```toml
//! classes = ["Fighter|XPHB"]   # the class scope: class keys, each bringing its subclasses
//! legacy_compatible = []       # 2014 keys entered into the 2024 pack (ADR-0009); optional
//!
//! [sources]                    # the allowlist: source code → "2024" or "2014"
//! XPHB = "2024"
//! PHB = "2014"
//! ```
//!
//! What the import does with each is the `select` module's doc.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The Ruleset whose pack the import writes. A source mapped to `2014` is read but not
/// written (spec #150: no 2014 pack yet).
pub const RULESET_2024: &str = "2024";

/// The Ruleset of the sources published before the 2024 core books.
pub(crate) const RULESET_2014: &str = "2014";

/// The parsed `rulesets.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rulesets {
    /// The class scope: the `Name|SOURCE` keys of the classes imported, each a 2024 one.
    classes: Vec<String>,
    /// The Legacy-compatible list (ADR-0009). Read, and refused unless empty, until #159
    /// imports its records.
    #[serde(default)]
    legacy_compatible: Vec<String>,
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
    #[error(
        "rulesets.toml's class scope lists `{key}`, which is not a `Name|SOURCE` key of a 2024 source"
    )]
    ClassNot2024 { key: String },
    #[error("rulesets.toml's legacy_compatible list must be empty until #159 imports it")]
    LegacyCompatible,
}

impl Rulesets {
    /// Reads `rulesets.toml`'s text.
    ///
    /// # Errors
    /// If it is not of that form, names a Ruleset other than 2024 or 2014, scopes a
    /// class whose source is not a 2024 one, or lists a Legacy-compatible key.
    pub fn parse(text: &str) -> Result<Rulesets, RulesetsError> {
        let rulesets: Rulesets = toml::from_str(text)?;
        if !rulesets.legacy_compatible.is_empty() {
            return Err(RulesetsError::LegacyCompatible);
        }
        for (source, ruleset) in &rulesets.sources {
            if ruleset != RULESET_2024 && ruleset != RULESET_2014 {
                return Err(RulesetsError::UnknownRuleset {
                    code: source.clone(),
                    ruleset: ruleset.clone(),
                });
            }
        }
        for key in &rulesets.classes {
            let source = key.split_once('|').map(|(_, source)| source);
            if source.and_then(|s| rulesets.ruleset(s)) != Some(RULESET_2024) {
                return Err(RulesetsError::ClassNot2024 { key: key.clone() });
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

    /// The class scope's keys, as `rulesets.toml` writes them.
    pub(crate) fn classes(&self) -> &[String] {
        &self.classes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scoped_class_must_be_of_a_2024_source() {
        let sources = "\n[sources]\nTST = \"2024\"\nTSTL = \"2014\"\n";
        for class in ["Test Warrior|TSTL", "Test Warrior|TSTU", "Test Warrior"] {
            let text = format!("classes = [\"{class}\"]\n{sources}");
            assert!(
                matches!(
                    Rulesets::parse(&text),
                    Err(RulesetsError::ClassNot2024 { .. })
                ),
                "{class}"
            );
        }
        let text = format!("classes = [\"test warrior|tst\"]\n{sources}");
        assert!(Rulesets::parse(&text).is_ok());
    }

    #[test]
    fn a_legacy_compatible_key_is_refused_until_the_list_is_imported() {
        let text = |list: &str| {
            format!("classes = []\nlegacy_compatible = [{list}]\n[sources]\nTSTL = \"2014\"\n")
        };
        assert!(Rulesets::parse(&text("")).is_ok());
        assert!(matches!(
            Rulesets::parse(&text("\"Test Champion|Test Warrior|TSTL|TSTL\"")),
            Err(RulesetsError::LegacyCompatible)
        ));
    }

    #[test]
    fn the_class_scope_is_required() {
        assert!(Rulesets::parse("[sources]\nTST = \"2024\"\n").is_err());
    }
}
