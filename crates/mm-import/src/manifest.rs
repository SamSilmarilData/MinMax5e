//! The manifest: every key an import wrote, with its Content ID and hash, kept beside the
//! pack so the next lock's import can say what changed (ADR-0031). The staleness report
//! reads it: [`Manifest::stale`] lists the Stale encodings, and [`Manifest::changes`] the
//! keys added and removed since the baseline, the previous lock's manifest.

use std::collections::{BTreeMap, BTreeSet};

use mm_core::records::Record;
use mm_core::{ContentHash, ContentId, UpstreamKey};
use serde::{Deserialize, Serialize};

use crate::LockHash;

/// What one import wrote: its lock, the lock it was compared with, and every record's key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The hash of the lock imported ([`Lock::hash`](crate::Lock::hash)).
    pub lock: LockHash,
    /// The hash of the lock whose manifest this import was compared with, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline: Option<LockHash>,
    /// In key order.
    #[serde(default, rename = "record")]
    pub records: Vec<ManifestEntry>,
}

/// One imported record: its Upstream record's key, its Content ID and its hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestEntry {
    pub key: UpstreamKey,
    pub id: ContentId,
    pub hash: ContentHash,
}

/// The keys in one manifest but not in its baseline, and the reverse, each in key order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changes<'a> {
    pub added: Vec<&'a ManifestEntry>,
    pub removed: Vec<&'a ManifestEntry>,
}

/// Why a manifest file could not be read.
#[derive(Debug, thiserror::Error)]
#[error("the manifest is not valid: {0}")]
pub struct ManifestError(#[from] toml::de::Error);

impl Manifest {
    /// The manifest of `records`, imported from lock `lock` and compared with `baseline`.
    /// A record with no Upstream record has no key, so it is left out.
    pub fn new(lock: &LockHash, baseline: Option<LockHash>, records: &[Record]) -> Manifest {
        let mut records: Vec<ManifestEntry> = (records.iter())
            .filter_map(|record| {
                record.upstream().map(|upstream| ManifestEntry {
                    key: upstream.key.clone(),
                    id: record.id().clone(),
                    hash: upstream.hash,
                })
            })
            .collect();
        records.sort_by(|a, b| a.key.cmp(&b.key));
        Manifest {
            lock: lock.clone(),
            baseline,
            records,
        }
    }

    /// Reads a manifest file's TOML.
    ///
    /// # Errors
    /// If `text` is not a manifest.
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        Ok(toml::from_str(text)?)
    }

    /// The manifest as TOML: the top-level fields, then one `[[record]]` table per record.
    ///
    /// # Panics
    /// Never: a manifest is strings only.
    pub fn to_toml(&self) -> String {
        toml::to_string(self).expect("a manifest is plain strings")
    }

    /// The keys added since `baseline` and those it had that this manifest lacks.
    pub fn changes<'a>(&'a self, baseline: &'a Manifest) -> Changes<'a> {
        let not_in = |of: &'a Manifest, other: &Manifest| -> Vec<&'a ManifestEntry> {
            let keys: BTreeSet<&UpstreamKey> = other.records.iter().map(|o| &o.key).collect();
            (of.records.iter())
                .filter(|entry| !keys.contains(&entry.key))
                .collect()
        };
        Changes {
            added: not_in(self, baseline),
            removed: not_in(baseline, self),
        }
    }

    /// The records whose encodings are stale: each whose Content ID `reviewed` maps to a
    /// hash other than the record's, in key order. `reviewed` holds the hash each encoding
    /// was reviewed against, by the Content ID it encodes.
    pub fn stale(&self, reviewed: &BTreeMap<ContentId, ContentHash>) -> Vec<&ManifestEntry> {
        (self.records.iter())
            .filter(|entry| {
                reviewed
                    .get(&entry.id)
                    .is_some_and(|hash| *hash != entry.hash)
            })
            .collect()
    }
}
