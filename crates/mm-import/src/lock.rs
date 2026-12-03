//! The lock: which 5e.tools release the Corpus is, and the sha256 of each file the import
//! reads (ADR-0027). The committed `upstream.lock.toml` is one; tests build theirs from a
//! folder with [`Lock::build`], which `cargo xtask bump` runs too, as `mm-cli lock`.

use std::fmt;
use std::path::Path;

use mm_core::ContentHash;
use serde::{Deserialize, Serialize};

use crate::canonical::{canonical, sha256};
use crate::fetch;
use crate::{FetchError, Fetcher};

/// The committed lock's file name, at the repository root, and the one `mm-cli` reads by
/// default.
pub const LOCK_FILE: &str = "upstream.lock.toml";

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

/// The directory holding the spell files, one `spells-<source>.json` per source; a lock
/// pins those [`is_corpus_file`] accepts.
pub const SPELL_DIRECTORY: &str = "data/spells";

/// The Corpus files outside [`CLASS_DIRECTORY`]: species, backgrounds, feats and base
/// items.
pub const CORPUS_FILES: [&str; 4] = [
    "data/races.json",
    "data/backgrounds.json",
    "data/feats.json",
    "data/items-base.json",
];

/// Whether the import reads the file at `path`, relative to the repository root: the class
/// files, the spell files (#167) and [`CORPUS_FILES`] (spec #150's record kinds).
pub fn is_corpus_file(path: &str) -> bool {
    let in_directory = |directory: &str, prefix: &str| {
        (path.strip_prefix(directory))
            .and_then(|rest| rest.strip_prefix('/'))
            .and_then(|rest| rest.strip_prefix(prefix))
            .is_some_and(|rest| {
                !rest.contains('/') && Path::new(rest).extension().is_some_and(|e| e == "json")
            })
    };
    in_directory(CLASS_DIRECTORY, "class-")
        || in_directory(SPELL_DIRECTORY, "spells-")
        || CORPUS_FILES.contains(&path)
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
                Ok(LockedFile {
                    sha256: sha256(&fetch::read(fetcher, &path)?),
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
    /// first [`LockHash::LEN`] hex digits of the sha256 of its canonical form, so two locks
    /// share a directory only if they pin the same release and the same files.
    ///
    /// Why 16 digits (64 bits), weighed against the alternatives:
    /// - **The full 64-digit digest** makes a collision impossible in practice, but it
    ///   lengthens every cache path by 48 characters, and the deepest ones
    ///   (`corpus/<lockhash>/data/class/class-<name>.json` under a platform cache directory)
    ///   are those a Windows build would bring nearest the 260-character `MAX_PATH`.
    /// - **8 digits** (32 bits), git's short form, would serve too: a cache holds a lock per
    ///   5e.tools release imported, a handful, and by the birthday bound n locks collide
    ///   with odds about n²/2³³, some 1 in 10⁶ for a hundred locks.
    /// - **16 digits** puts those odds at n²/2⁶⁵, about 1 in 10¹⁵ for a hundred locks, for
    ///   8 characters more than the short form. And a collision would cost a fetch, not
    ///   correctness: every cached file is checked against its lock's sha256 before it is
    ///   used, so the second lock's fetch would replace the first's files.
    ///
    /// These figures are unpinned arithmetic: no test checks the path lengths, the collision
    /// odds or how many locks a cache holds.
    ///
    /// # Panics
    /// Never: a lock is strings only.
    pub fn hash(&self) -> LockHash {
        let value = serde_json::to_value(self).expect("a lock is plain strings");
        let mut hash = sha256(canonical(&value).as_bytes()).to_string();
        hash.truncate(LockHash::LEN);
        LockHash(hash)
    }
}

/// A lock's hash ([`Lock::hash`]): [`LockHash::LEN`] lower-case hex digits, which name the
/// lock's directories in the cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct LockHash(String);

/// Why a string is not a [`LockHash`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{0}` is not a lock hash ({len} lower-case hex digits)", len = LockHash::LEN)]
pub struct LockHashError(pub String);

impl LockHash {
    /// The number of hex digits kept of the sha256; [`Lock::hash`] says why.
    pub const LEN: usize = 16;

    /// Parses [`LockHash::LEN`] lower-case hex digits.
    ///
    /// # Errors
    /// If `text` is not of that form.
    pub fn parse(text: &str) -> Result<LockHash, LockHashError> {
        let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
        if text.len() == LockHash::LEN && text.chars().all(hex) {
            Ok(LockHash(text.to_owned()))
        } else {
            Err(LockHashError(text.to_owned()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for LockHash {
    type Error = LockHashError;

    fn try_from(text: String) -> Result<LockHash, LockHashError> {
        LockHash::parse(&text)
    }
}

impl From<LockHash> for String {
    fn from(hash: LockHash) -> String {
        hash.0
    }
}

impl fmt::Display for LockHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl AsRef<Path> for LockHash {
    fn as_ref(&self) -> &Path {
        Path::new(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_reads_class_spell_species_background_feat_and_base_item_files() {
        for path in [
            "data/class/class-fighter.json",
            "data/spells/spells-xphb.json",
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
            "data/spells/fluff-spells-xphb.json",
            "data/spells/sources.json",
            "data/bestiary/bestiary-mm.json",
            "data/class/class-fighter.json.bak",
            "js/utils.js",
        ] {
            assert!(!is_corpus_file(path), "{path}");
        }
    }

    #[test]
    fn a_lock_hash_is_sixteen_lower_case_hex_digits() {
        assert!(LockHash::parse("0123456789abcdef").is_ok());
        for text in [
            "0123456789ABCDEF",
            "0123456789abcde",
            "0123456789abcdef0",
            "../x",
        ] {
            assert!(LockHash::parse(text).is_err(), "{text}");
        }
        let lock = Lock::parse("repository = \"r\"\ntag = \"v1\"\ncommit = \"c\"\n").unwrap();
        assert_eq!(LockHash::parse(lock.hash().as_str()), Ok(lock.hash()));
    }
}
