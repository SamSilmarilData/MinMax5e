//! The committed `upstream.lock.toml` and `rulesets.toml` (spec #150), read as `mm-cli
//! import` reads them. CI never fetches the Corpus, so this is what CI can check of them.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

use mm_import::{Lock, RULESET_2024, Rulesets, is_corpus_file};

const LOCK: &str = include_str!("../../../upstream.lock.toml");
const RULESETS: &str = include_str!("../../../rulesets.toml");

#[test]
fn the_committed_lock_pins_a_tagged_commit_and_only_corpus_files() {
    let lock = Lock::parse(LOCK).unwrap();
    assert_eq!(lock.repository, mm_import::REPOSITORY);
    assert_eq!(lock.commit.len(), 40, "{}", lock.commit);
    assert!(lock.tag.starts_with('v'), "{}", lock.tag);
    for file in &lock.files {
        assert!(is_corpus_file(&file.path), "{}", file.path);
    }
    for path in mm_import::CORPUS_FILES {
        assert!(lock.files.iter().any(|f| f.path == path), "{path}");
    }
}

#[test]
fn the_committed_rulesets_map_xphb_to_2024_and_the_2014_core_to_2014() {
    let rulesets = Rulesets::parse(RULESETS).unwrap();
    assert_eq!(rulesets.ruleset("XPHB"), Some(RULESET_2024));
    for source in ["PHB", "DMG", "XGE", "TCE"] {
        assert_eq!(rulesets.ruleset(source), Some("2014"), "{source}");
    }
}
