//! What CI can check of the real Encodings under `data/rules-2024/` without the Corpus
//! (#166). They load only beside an imported pack (`mm-load`'s module doc), which CI never
//! has, so this reads each file alone: it parses as an [`Encoding`], its Content ID is a
//! 2024 one from source `xphb`, it carries the `reviewed` hash ADR-0031 asks for, every
//! citation is at a published tier (ADR-0007: errata, SRD or Corpus, never `Synthetic`),
//! and an empty Encoding carries its own citation (spec #152, story 3). A Ruling under
//! `rulings/` parses as a [`Ruling`] and cites at a published tier too (#172). Whether each
//! hash matches its record, and each Ruling an Encoding reads exists, is the local load's
//! to check (`cargo xtask corpus-check`).

use mm_core::effect::{Encoding, FeaturesEncoding};
use mm_core::{Citation, Ruleset as _, Ruling, SourceRole, SourceTier};
use mm_rules_2024::Rules2024;

/// The Ruleset and source every real Encoding's Content ID carries.
const RULESET: &str = "2024";
const SOURCE: &str = "xphb";

/// Each rule `text`, one Encoding file, breaks.
fn problems(text: &str) -> Vec<String> {
    let encoding: Encoding = match ron::Options::default().from_str(text) {
        Ok(encoding) => encoding,
        Err(error) => return vec![format!("does not parse as an Encoding: {error}")],
    };
    let id = encoding.id();
    let mut problems = Vec::new();
    if id.ruleset() != RULESET {
        problems.push(format!("{id} is not a `{RULESET}` Content ID"));
    }
    if id.source() != SOURCE {
        problems.push(format!("{id} is not from source `{SOURCE}`"));
    }
    if encoding.reviewed().is_none() {
        problems.push(format!("{id} has no `reviewed` hash (ADR-0031)"));
    }
    for citation in citations(&encoding) {
        if citation.tier == SourceTier::Synthetic {
            problems.push(format!(
                "{id} cites `{}` at the Synthetic tier (ADR-0007)",
                citation.reference
            ));
        }
    }
    if let Encoding::Species(e)
    | Encoding::Background(e)
    | Encoding::Feat(e)
    | Encoding::MasteryProperty(e)
    | Encoding::Spell(e) = &encoding
        && let FeaturesEncoding {
            citation: None,
            features,
            ..
        } = e
        && features.is_empty()
    {
        problems.push(format!("{id} is an empty Encoding with no citation"));
    }
    problems
}

/// Each rule `text`, one Ruling file, breaks.
fn ruling_problems(text: &str) -> Vec<String> {
    let ruling: Ruling = match ron::Options::default().from_str(text) {
        Ok(ruling) => ruling,
        Err(error) => return vec![format!("does not parse as a Ruling: {error}")],
    };
    (ruling.citations.iter())
        .filter(|citation| citation.tier == SourceTier::Synthetic)
        .map(|citation| {
            format!(
                "{} cites `{}` at the Synthetic tier (ADR-0007)",
                ruling.id, citation.reference
            )
        })
        .collect()
}

/// Every citation in `encoding`.
fn citations(encoding: &Encoding) -> Vec<&Citation> {
    match encoding {
        Encoding::Class(e) => (e.features.iter().map(|f| &f.citation))
            .chain(e.spellcasting.iter().map(|s| &s.citation))
            .collect(),
        Encoding::Subclass(e) => e.features.iter().map(|f| &f.citation).collect(),
        Encoding::Species(e)
        | Encoding::Background(e)
        | Encoding::Feat(e)
        | Encoding::MasteryProperty(e)
        | Encoding::Spell(e) => (e.citation.iter())
            .chain(e.features.iter().map(|f| &f.citation))
            .collect(),
    }
}

#[test]
fn every_real_encoding_keeps_the_rules_ci_can_check() {
    let files = Rules2024::encodings().files;
    assert!(!files.is_empty(), "data/rules-2024/ holds Encodings");
    for file in &files {
        let found = match file.role {
            SourceRole::Ruling => ruling_problems(&file.text),
            SourceRole::Encoding | SourceRole::Records => problems(&file.text),
        };
        assert_eq!(found, Vec::<String>::new(), "{}", file.name);
    }
}

/// A synthetic background Encoding that keeps every rule, edited by each case below to
/// break one. Kept here, outside `data/rules-2024/`, so it is never embedded.
const GOOD: &str = r#"Background((
    id: "2024:background/test-quiet|xphb",
    reviewed: Some("4444444444444444444444444444444444444444444444444444444444444444"),
    citation: Some((tier: Corpus, reference: "Test section")),
    features: [],
))"#;

#[test]
fn a_file_breaking_one_rule_is_reported_for_it() {
    assert_eq!(problems(GOOD), Vec::<String>::new());
    for (edit, expected) in [
        (
            ("Background((", "Backdrop(("),
            "does not parse as an Encoding",
        ),
        (("2024:", "2014:"), "is not a `2024` Content ID"),
        (("|xphb", "|tst"), "is not from source `xphb`"),
        (
            (
                "reviewed: Some(\"4444444444444444444444444444444444444444444444444444444444444444\"),",
                "",
            ),
            "has no `reviewed` hash",
        ),
        (("tier: Corpus", "tier: Synthetic"), "at the Synthetic tier"),
        (
            (
                "citation: Some((tier: Corpus, reference: \"Test section\")),",
                "",
            ),
            "an empty Encoding with no citation",
        ),
    ] {
        let (from, to) = edit;
        let text = GOOD.replace(from, to);
        assert_ne!(text, GOOD, "{from}");
        let found = problems(&text);
        assert!(
            found.len() == 1 && found[0].contains(expected),
            "{expected}: {found:?}"
        );
    }
}

#[test]
fn a_feature_cited_at_the_synthetic_tier_is_reported() {
    let text = GOOD.replace(
        "features: [],",
        "features: [(name: \"Test Trait\", citation: (tier: Synthetic, reference: \"Test\"), riders: [])],",
    );
    let found = problems(&text);
    assert!(
        found.len() == 1 && found[0].contains("cites `Test` at the Synthetic tier"),
        "{found:?}"
    );
}

#[test]
fn a_ruling_cited_at_the_synthetic_tier_is_reported() {
    let ruling = Rules2024::encodings()
        .files
        .into_iter()
        .find(|file| file.role == SourceRole::Ruling)
        .expect("data/rules-2024/rulings/ holds a Ruling");
    assert_eq!(ruling_problems(&ruling.text), Vec::<String>::new());
    let text = ruling.text.replace("tier: Corpus", "tier: Synthetic");
    assert_ne!(text, ruling.text);
    let found = ruling_problems(&text);
    assert!(
        found.len() == 1 && found[0].contains("at the Synthetic tier"),
        "{found:?}"
    );
    assert!(ruling_problems("(id: \"R-X\")")[0].contains("does not parse as a Ruling"));
}
