//! `rulesets.toml`: which sources the import reads, the Ruleset each belongs to, which
//! classes and spells are in scope (ADR-0030), and which 2014 records are Legacy-compatible
//! (ADR-0009). Its form:
//!
//! ```toml
//! classes = ["Fighter|XPHB"]   # the class scope: class keys, each bringing its subclasses
//! spells = ["Divine Smite|XPHB"] # the spell list: spell keys; none when left out
//! legacy_compatible = []       # 2014 keys imported into the 2024 pack; may be left out
//!
//! [sources]                    # the allowlist: source code → "2024" or "2014"
//! XPHB = "2024"
//! PHB = "2014"
//! ```
//!
//! What the import does with each is the `select` module's doc.

use std::collections::BTreeMap;

use serde::Deserialize;

/// The committed `rulesets.toml`'s file name, at the repository root, and the one `mm-cli`
/// reads by default.
pub const RULESETS_FILE: &str = "rulesets.toml";

/// The Ruleset whose pack the import writes. A source mapped to `2014` is read but not
/// written (spec #150: no 2014 pack yet). It is `mm_rules_2024::Rules2024::PREFIX`, which
/// this crate cannot depend on; a test in `mm-cli` ties the two.
pub const RULESET_2024: &str = "2024";

/// The Ruleset of the sources published before the 2024 core books.
pub(crate) const RULESET_2014: &str = "2014";

/// The parsed `rulesets.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rulesets {
    /// The class scope: the `Name|SOURCE` keys of the classes imported, each a 2024 one.
    classes: Vec<String>,
    /// The spell list: the `Name|SOURCE` keys of the spells imported, each a 2024 one
    /// (#167). Empty when left out, so no spell is imported.
    #[serde(default)]
    spells: Vec<String>,
    /// The Legacy-compatible list: the Upstream record keys of the 2014 records the owner
    /// approved for the 2024 pack, each of a 2014 source. Empty when left out.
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
    #[error(
        "rulesets.toml's spell list names `{key}`, which is not a `Name|SOURCE` key of a 2024 source"
    )]
    SpellNot2024 { key: String },
    #[error(
        "rulesets.toml's Legacy-compatible list names `{key}`, which is not the key of a \
         record of a 2014 source"
    )]
    LegacyNot2014 { key: String },
}

impl Rulesets {
    /// Reads `rulesets.toml`'s text.
    ///
    /// # Errors
    /// If it is not of that form, names a Ruleset other than 2024 or 2014, scopes a class
    /// or lists a spell whose source is not a 2024 one, or lists as Legacy-compatible a key
    /// whose source (its last part) is not a 2014 one.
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
        let of_2024 = |key: &str| {
            let source = key.split_once('|').map(|(_, source)| source);
            source.and_then(|s| rulesets.ruleset(s)) == Some(RULESET_2024)
        };
        if let Some(key) = rulesets.classes.iter().find(|key| !of_2024(key)) {
            return Err(RulesetsError::ClassNot2024 { key: key.clone() });
        }
        if let Some(key) = rulesets.spells.iter().find(|key| !of_2024(key)) {
            return Err(RulesetsError::SpellNot2024 { key: key.clone() });
        }
        for key in &rulesets.legacy_compatible {
            let source = key.rsplit_once('|').map(|(_, source)| source);
            if source.and_then(|s| rulesets.ruleset(s)) != Some(RULESET_2014) {
                return Err(RulesetsError::LegacyNot2014 { key: key.clone() });
            }
        }
        Ok(rulesets)
    }

    /// The Legacy-compatible list's keys, as `rulesets.toml` writes them.
    pub(crate) fn legacy_compatible(&self) -> &[String] {
        &self.legacy_compatible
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

    /// The spell list's keys, as `rulesets.toml` writes them.
    pub(crate) fn spells(&self) -> &[String] {
        &self.spells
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
    fn a_listed_spell_must_be_of_a_2024_source() {
        let sources = "\n[sources]\nTST = \"2024\"\nTSTL = \"2014\"\n";
        for spell in ["Test Smite|TSTL", "Test Smite|TSTU", "Test Smite"] {
            let text = format!("classes = []\nspells = [\"{spell}\"]\n{sources}");
            assert!(
                matches!(
                    Rulesets::parse(&text),
                    Err(RulesetsError::SpellNot2024 { .. })
                ),
                "{spell}"
            );
        }
        let text = format!("classes = []\nspells = [\"test smite|tst\"]\n{sources}");
        assert!(Rulesets::parse(&text).is_ok());
    }

    #[test]
    fn the_class_scope_is_required() {
        assert!(Rulesets::parse("[sources]\nTST = \"2024\"\n").is_err());
    }
}
