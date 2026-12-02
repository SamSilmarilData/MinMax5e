//! The Fetcher port: how `mm-import` reads a Corpus file without doing I/O itself
//! (architecture §7.3). An adapter reads a path relative to the Corpus root: from a local
//! `5etools-src` checkout, the cache, or (later) the network.

use std::error::Error;

use mm_core::ContentHash;

use crate::LockedFile;
use crate::canonical::sha256;

/// Reads Corpus files by their path relative to the Corpus root, e.g. `data/feats.json`.
pub trait Fetcher {
    /// The bytes of the file at `path`.
    ///
    /// # Errors
    /// If the adapter cannot read it.
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>>;
}

/// Why a Corpus file could not be had as the lock pins it.
#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error("{path}: {source}")]
    Unavailable {
        path: String,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("{path} does not match the lock: its sha256 is {actual}, the lock pins {expected}")]
    Mismatch {
        path: String,
        expected: ContentHash,
        actual: ContentHash,
    },
}

impl LockedFile {
    /// Checks `bytes` against the sha256 the lock pins for this file.
    ///
    /// # Errors
    /// [`FetchError::Mismatch`] if they differ.
    pub fn verify(&self, bytes: &[u8]) -> Result<(), FetchError> {
        let actual = sha256(bytes);
        if actual == self.sha256 {
            Ok(())
        } else {
            Err(FetchError::Mismatch {
                path: self.path.clone(),
                expected: self.sha256,
                actual,
            })
        }
    }

    /// This file's bytes from `fetcher`, checked against the lock.
    ///
    /// # Errors
    /// If `fetcher` cannot read it, or it does not match the lock.
    pub fn fetch(&self, fetcher: &impl Fetcher) -> Result<Vec<u8>, FetchError> {
        let bytes = read(fetcher, &self.path)?;
        self.verify(&bytes)?;
        Ok(bytes)
    }
}

/// The bytes of the file at `path` from `fetcher`, unchecked.
///
/// # Errors
/// [`FetchError::Unavailable`], naming `path`, if `fetcher` cannot read it.
pub(crate) fn read(fetcher: &impl Fetcher, path: &str) -> Result<Vec<u8>, FetchError> {
    fetcher
        .fetch(path)
        .map_err(|source| FetchError::Unavailable {
            path: path.to_owned(),
            source,
        })
}
