//! `mm-import`: the pinned Corpus in, a Rules Pack's resolved records out (ADR-0027,
//! ADR-0029, spec #150). It does no I/O: every Corpus file is read through the
//! [`Fetcher`] port, which `mm-cli` implements natively and the web worker will implement
//! at step 8, so the crate builds for `wasm32-unknown-unknown`. The caller writes what
//! [`Import::files`] returns.
//!
//! The public seam:
//! - [`Lock`] and [`LockedFile`]: the pinned release and each file's sha256; [`Lock::build`]
//!   hashes a folder's Corpus files ([`is_corpus_file`]), and [`Lock::hash`] names the
//!   cache directories.
//! - [`Fetcher`]: the port; [`LockedFile::fetch`] reads one file through it and checks it
//!   against the lock.
//! - [`Rulesets`]: `rulesets.toml`, the source allowlist (ADR-0030).
//! - [`import`]: the locked files through a [`Fetcher`] → the 2024 records, each with
//!   its Upstream record's key and hash. What each kind reads is the `derive` module's doc;
//!   the canonical form hashed is the `canonical` module's. Each record's `_versions` is
//!   resolved first, into records of their own (the `versions` module).
//! - [`Manifest`]: every imported key with its Content ID and hash, kept beside the pack;
//!   [`Manifest::stale`] and [`Manifest::changes`] give the staleness report (ADR-0031).
//!
//! Not yet: the drops, class scope and drift report (#157), the Legacy-compatible list
//! (#159).

mod canonical;
mod derive;
mod fetch;
mod lock;
mod manifest;
mod rulesets;
mod versions;

use mm_core::records::Record;

pub use fetch::{FetchError, Fetcher};
pub use lock::{Lock, LockError, LockedFile, REPOSITORY, is_corpus_file};
pub use manifest::{Changes, Manifest, ManifestEntry, ManifestError};
pub use rulesets::{RULESET_2024, Rulesets, RulesetsError};

/// Why an import failed. Messages name files and Upstream record keys, never Corpus text.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error(transparent)]
    Fetch(#[from] FetchError),
    #[error("{path} is not a JSON object: {source}")]
    Json {
        path: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("Upstream record {key} {reason}")]
    Record { key: String, reason: String },
}

/// The records an import derived, for the 2024 Rules Pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// By kind in [`Record`]'s order, then by Content ID.
    pub records: Vec<Record>,
}

/// Every file `lock` pins, read through `corpus` and checked against the lock, derived
/// into the 2024 records `rulesets` allows.
///
/// # Errors
/// If a file is missing, does not match the lock or is not JSON, or a record cannot be
/// derived.
pub fn import(
    lock: &Lock,
    corpus: &impl Fetcher,
    rulesets: &Rulesets,
) -> Result<Import, ImportError> {
    let mut gathered = derive::Gathered::default();
    for file in &lock.files {
        let bytes = file.fetch(corpus)?;
        let json = serde_json::from_slice(&bytes).map_err(|source| ImportError::Json {
            path: file.path.clone(),
            source,
        })?;
        gathered.add(json)?;
    }
    Ok(Import {
        records: gathered.derive(rulesets)?,
    })
}

impl Import {
    /// The records as RON files for a pack's `records/` directory: one per kind, named
    /// after the kind's Content ID word (`class.ron`, `mastery-property.ron`, …), each a
    /// list `mm-load` reads.
    ///
    /// # Panics
    /// Never: records serialise to RON.
    pub fn files(&self) -> Vec<(String, String)> {
        let mut files: Vec<(String, Vec<&Record>)> = Vec::new();
        for record in &self.records {
            let kind = record.id().kind();
            match files.last_mut() {
                Some((last, records)) if last == kind => records.push(record),
                _ => files.push((kind.to_owned(), vec![record])),
            }
        }
        files
            .into_iter()
            .map(|(kind, records)| {
                let mut text =
                    ron::ser::to_string_pretty(&records, ron::ser::PrettyConfig::default())
                        .expect("records serialise");
                text.push('\n');
                (format!("{kind}.ron"), text)
            })
            .collect()
    }
}
