//! The HTTP adapter of `mm-import`'s [`Fetcher`] port: Corpus files of one commit of the
//! 5e.tools repository, from jsDelivr pinned by the full commit SHA first and raw GitHub
//! second (ADR-0041's amendment). Every file is checked against the lock by the caller
//! ([`mm_import::LockedFile::fetch`]), so the mirror need not be trusted.
//!
//! Each request runs the system's `curl`, which macOS and Linux both ship. A Rust HTTP
//! client brings a TLS stack whose C build breaks `cargo xtask lint`'s Linux clippy from
//! the owner's Mac (#161's amendment); `mm-host`'s native client replaces this at step 8.
//!
//! [`Http::corpus_paths`] lists the files a lock pins at that commit, for `mm-cli lock`
//! with no folder: the class and spell directories from GitHub's contents API, and the
//! fixed [`CORPUS_FILES`].
//!
//! Not tested in CI, which never fetches the Corpus (spec #150); `cargo xtask
//! corpus-check` runs it locally.

use std::error::Error;
use std::fmt::Write as _;
use std::process::Command;

use anyhow::{Context as _, Result, anyhow};
use mm_import::{CLASS_DIRECTORY, CORPUS_FILES, Fetcher, SPELL_DIRECTORY};

/// How long one request may take, in seconds, connection to last byte.
const TIMEOUT_SECONDS: &str = "120";

/// One commit of a GitHub repository, read over HTTPS.
#[derive(Debug)]
pub struct Http {
    repository: String,
    commit: String,
}

impl Http {
    /// The files of `repository` (`owner/name`) at the full commit SHA `commit`.
    pub fn new(repository: &str, commit: &str) -> Http {
        Http {
            repository: repository.to_owned(),
            commit: commit.to_owned(),
        }
    }

    /// Where `path` is served, in the order tried: jsDelivr, then raw GitHub.
    fn urls(&self, path: &str) -> [(&'static str, String); 2] {
        let (repository, commit) = (&self.repository, &self.commit);
        [
            (
                "jsDelivr",
                format!("https://cdn.jsdelivr.net/gh/{repository}@{commit}/{path}"),
            ),
            (
                "raw GitHub",
                format!("https://raw.githubusercontent.com/{repository}/{commit}/{path}"),
            ),
        ]
    }

    /// The paths at this commit that a lock may pin: every file in the class and spell
    /// directories, and [`CORPUS_FILES`]. `mm_import::Lock::build` keeps those it reads.
    ///
    /// # Errors
    /// If GitHub's contents API does not answer with a directory's listing.
    pub fn corpus_paths(&self) -> Result<Vec<String>> {
        let mut paths = Vec::new();
        for directory in [CLASS_DIRECTORY, SPELL_DIRECTORY] {
            paths.extend(self.listing(directory)?);
        }
        paths.extend(CORPUS_FILES.map(str::to_owned));
        Ok(paths)
    }

    /// The path of every file in `directory` at this commit, from GitHub's contents API.
    fn listing(&self, directory: &str) -> Result<Vec<String>> {
        let url = format!(
            "https://api.github.com/repos/{}/contents/{directory}?ref={}",
            self.repository, self.commit
        );
        let body = get(&url)
            .map_err(|error| anyhow!(error))
            .with_context(|| format!("listing {directory} at {}", self.commit))?;
        let listing: Vec<serde_json::Value> = serde_json::from_slice(&body)
            .with_context(|| format!("reading GitHub's listing of {directory}"))?;
        Ok(listing
            .iter()
            .filter_map(|entry| entry.get("path")?.as_str().map(str::to_owned))
            .collect())
    }
}

impl Fetcher for Http {
    /// The file from the first host that serves it; an error naming each host's failure if
    /// none does.
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
        let mut failures = String::new();
        for (host, url) in self.urls(path) {
            match get(&url) {
                Ok(bytes) => return Ok(bytes),
                Err(error) => {
                    let sep = if failures.is_empty() { "" } else { "; " };
                    let _ = write!(failures, "{sep}{host}: {error}");
                }
            }
        }
        Err(failures.into())
    }
}

/// The body `url` answers with; an error, with curl's message, on a failed request or an
/// HTTP error status.
fn get(url: &str) -> Result<Vec<u8>, String> {
    let output = Command::new("curl")
        .args(["--fail", "--silent", "--show-error", "--location"])
        .args(["--max-time", TIMEOUT_SECONDS, url])
        .output()
        .map_err(|error| format!("running curl: {error}"))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}
