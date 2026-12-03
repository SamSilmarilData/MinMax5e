//! `mm-import`: the pinned Corpus in, a Rules Pack's resolved records out (ADR-0027,
//! ADR-0029, spec #150). It does no I/O: every Corpus file is read through the
//! [`Fetcher`] port, which `mm-cli` implements natively and the web worker will implement
//! at step 8, so the crate builds for `wasm32-unknown-unknown`. The caller writes what
//! [`Import::files`] returns.
//!
//! The public seam:
//! - [`Lock`] and [`LockedFile`]: the pinned release and each file's sha256; [`Lock::build`]
//!   hashes the Corpus files ([`is_corpus_file`]) a [`Fetcher`] reads, from a folder or
//!   the network, and [`Lock::hash`] names the cache directories.
//! - [`Fetcher`]: the port; [`LockedFile::fetch`] reads one file through it and checks it
//!   against the lock.
//! - [`Rulesets`]: `rulesets.toml`, the source allowlist, the class scope and the spell
//!   list (ADR-0030), and the Legacy-compatible list (ADR-0009).
//! - [`import`]: the locked files through a [`Fetcher`] → the 2024 records, each with
//!   its Upstream record's key and hash, and the [`Report`] of what was left out and of
//!   the Legacy-compatible candidates. Each
//!   record's `_versions` is resolved first, into records of their own (the `versions`
//!   module). Which records are kept is the `select` module's doc; what each kind reads,
//!   the `derive` module's; the canonical form hashed, the `canonical` module's.
//! - [`Manifest`]: every imported key with its Content ID and hash, kept beside the pack;
//!   [`Manifest::stale`] and [`Manifest::changes`] give the staleness report (ADR-0031).

mod canonical;
mod derive;
mod fetch;
mod lock;
mod manifest;
mod rulesets;
mod select;
mod versions;

use mm_core::records::Record;

pub use fetch::{FetchError, Fetcher};
pub use lock::{
    CLASS_DIRECTORY, CORPUS_FILES, LOCK_FILE, Lock, LockError, LockHash, LockHashError, LockedFile,
    REPOSITORY, SPELL_DIRECTORY, is_corpus_file,
};
pub use manifest::{Changes, Manifest, ManifestEntry, ManifestError};
pub use rulesets::{RULESET_2024, RULESETS_FILE, Rulesets, RulesetsError};
pub use select::{OutOfScope, Report};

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
    #[error("rulesets.toml's class scope lists `{key}`, which no 2024 class in the Corpus is")]
    Scope { key: String },
    #[error("rulesets.toml's spell list names `{key}`, which no 2024 spell in the Corpus is")]
    SpellList { key: String },
    #[error("rulesets.toml's Legacy-compatible list names `{key}`, {reason}")]
    Legacy { key: String, reason: String },
}

/// The records an import derived, for the 2024 Rules Pack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    /// By kind in [`Record`]'s order, then by Content ID.
    pub records: Vec<Record>,
    /// What was left out of the pack, as counts.
    pub report: Report,
}

/// Every file `lock` pins, read through `corpus` and checked against the lock, derived
/// into the 2024 records `rulesets` selects.
///
/// # Errors
/// If a file is missing, does not match the lock or is not JSON, the selection fails (an
/// `edition` disagreeing with its source, a class slug collision, a class scope naming no
/// class, a spell list naming no spell, a Legacy-compatible key naming no eligible 2014
/// record, a `_copy` in 2024 scope), or a record cannot be derived.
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
        gathered.add(json, rulesets)?;
    }
    let (selected, report) = select::select(gathered, rulesets)?;
    Ok(Import {
        records: selected.derive()?,
        report,
    })
}

impl Import {
    /// The records in runs of one kind, in [`Import::records`]'s order, each with its
    /// kind's Content ID word (`class`, `mastery-property`, …).
    pub fn by_kind(&self) -> Vec<(&str, &[Record])> {
        (self.records.chunk_by(|a, b| a.id().kind() == b.id().kind()))
            .filter_map(|run| Some((run.first()?.id().kind(), run)))
            .collect()
    }

    /// The records as RON files for a pack's `records/` directory: one per kind, named
    /// after the kind's Content ID word (`class.ron`, `mastery-property.ron`, …), each a
    /// list `mm-load` reads.
    ///
    /// # Panics
    /// Never: records serialise to RON.
    pub fn files(&self) -> Vec<(String, String)> {
        self.by_kind()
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
