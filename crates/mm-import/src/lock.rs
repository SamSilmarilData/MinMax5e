//! The lock: which 5e.tools release the Corpus is, and the sha256 of each file the import
//! reads (ADR-0027). The committed `upstream.lock.toml` is one; tests build theirs from a
//! folder with [`Lock::build`], which `cargo xtask bump` runs too, as `mm-cli lock`.

use std::path::Path;

use mm_core::ContentHash;
use serde::{Deserialize, Serialize};

use crate::canonical::{canonical, sha256};
use crate::{FetchError, Fetcher};

/// The repository the Corpus comes from (research 08 §1.1).
pub const REPOSITORY: &str = "5etools-mirror-3/5etools-src";

/// A pinned Corpus: its release, and every file the import reads with its sha256.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    pub repository: String,
    pub tag: String,
    /// The full commit SHA the tag names.
    pub commit: String,
    /// In path order.
    #[serde(default, rename = "file")]
    pub files: Vec<LockedFile>,
}

/// One pinned file, by its path relative to the repository root.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LockedFile {
    pub path: String,
    pub sha256: ContentHash,
}

/// Why a lock file could not be read.
#[derive(Debug, thiserror::Error)]
#[error("the lock is not valid: {0}")]
pub struct LockError(#[from] toml::de::Error);

/// The directory holding the class files, one `class-<name>.json` per class; a lock pins
/// those [`is_corpus_file`] accepts.
pub const CLASS_DIRECTORY: &str = "data/class";

/// The Corpus files outside [`CLASS_DIRECTORY`]: species, backgrounds, feats and base
/// items.
pub const CORPUS_FILES: [&str; 4] = [
    "data/races.json",
    "data/backgrounds.json",
    "data/feats.json",
    "data/items-base.json",
];

/// Whether the import reads the file at `path`, relative to the repository root: the class
/// files and [`CORPUS_FILES`] (spec #150's record kinds).
pub fn is_corpus_file(path: &str) -> bool {
    let class_file = (path.strip_prefix(CLASS_DIRECTORY))
        .and_then(|rest| rest.strip_prefix("/class-"))
        .is_some_and(|rest| {
            !rest.contains('/') && Path::new(rest).extension().is_some_and(|e| e == "json")
        });
    class_file || CORPUS_FILES.contains(&path)
}

impl Lock {
    /// The lock of the Corpus files among `paths`, read through `fetcher` and hashed.
    /// Paths the import does not read ([`is_corpus_file`]) are left out, so `paths` may be
    /// a whole checkout.
    ///
    /// # Errors
    /// If `fetcher` cannot read one of them.
    pub fn build(
        repository: &str,
        tag: &str,
        commit: &str,
        fetcher: &impl Fetcher,
        paths: impl IntoIterator<Item = String>,
    ) -> Result<Lock, FetchError> {
        let mut paths: Vec<String> = paths.into_iter().filter(|p| is_corpus_file(p)).collect();
        paths.sort();
        let files = paths
            .into_iter()
            .map(|path| {
                let bytes = fetcher
                    .fetch(&path)
                    .map_err(|source| FetchError::Unavailable {
                        path: path.clone(),
                        source,
                    })?;
                Ok(LockedFile {
                    sha256: sha256(&bytes),
                    path,
                })
            })
            .collect::<Result<_, FetchError>>()?;
        Ok(Lock {
            repository: repository.to_owned(),
            tag: tag.to_owned(),
            commit: commit.to_owned(),
            files,
        })
    }

    /// Reads a lock file's TOML.
    ///
    /// # Errors
    /// If `text` is not a lock.
    pub fn parse(text: &str) -> Result<Lock, LockError> {
        Ok(toml::from_str(text)?)
    }

    /// The lock as TOML: the top-level fields, then one `[[file]]` table per file.
    ///
    /// # Panics
    /// Never: a lock is strings only.
    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("a lock is plain strings")
    }

    /// The lock's hash, naming its `corpus/` and `packs/` directories in the cache: the
    /// first 16 hex digits of the sha256 of its canonical form, so two locks share a
    /// directory only if they pin the same release and the same files.
    ///
    /// # Panics
    /// Never: a lock is strings only.
    pub fn hash(&self) -> String {
        let value = serde_json::to_value(self).expect("a lock is plain strings");
        let mut hash = sha256(canonical(&value).as_bytes()).to_string();
        hash.truncate(16);
        hash
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_reads_class_species_background_feat_and_base_item_files() {
        for path in [
            "data/class/class-fighter.json",
            "data/races.json",
            "data/backgrounds.json",
            "data/feats.json",
            "data/items-base.json",
        ] {
            assert!(is_corpus_file(path), "{path}");
        }
        for path in [
            "data/class/index.json",
            "data/class/fluff-class-fighter.json",
            "data/bestiary/bestiary-mm.json",
            "data/class/class-fighter.json.bak",
            "js/utils.js",
        ] {
            assert!(!is_corpus_file(path), "{path}");
        }
    }
}
