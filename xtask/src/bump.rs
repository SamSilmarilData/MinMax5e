//! `bump`: moves the Corpus pin, rewriting `upstream.lock.toml` for a new 5e.tools release
//! (ADR-0027, spec #150 story 8). Not a guard: the one deliberate step that changes the
//! lock, whose diff is then reviewed like any other.
//!
//! The release is read from `--from`, a local `5etools-src` checkout: the commit the tag
//! names is resolved there with git, and the files are hashed by `mm-cli lock`, which holds
//! the lock's format (`mm_import::Lock`). xtask depends on no workspace crate (ADR-0034,
//! `xtask/src/deps.rs`), so it runs that command through `cargo run`. `mm-cli lock` writes
//! the lock only once every file is hashed, so a failed bump leaves the old lock in place.
//!
//! Reading the release over the network, with no checkout, is #161's.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, bail};

use crate::Outcome;

/// The subcommand's name.
pub const NAME: &str = "bump";

/// Rewrites `lock` for release `tag` of the checkout at `from`, hashing the files of the
/// commit checked out there, which must be the one `tag` names.
pub fn run(root: &Path, tag: &str, from: &Path, lock: &Path) -> Result<Outcome> {
    let commit = git(
        from,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{tag}^{{commit}}"),
        ],
    )
    .with_context(|| format!("{NAME}: {} has no tag {tag}", from.display()))?;
    let head = git(from, &["rev-parse", "HEAD"]).with_context(|| {
        format!(
            "{NAME}: reading the commit checked out in {}",
            from.display()
        )
    })?;
    if head != commit {
        bail!(
            "{NAME}: {} has {head} checked out, not {tag} ({commit}); check out {tag} there first",
            from.display()
        );
    }

    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .arg("run")
        .arg("--quiet")
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .args(["--package", "mm-cli", "--", "lock", "--from"])
        .arg(from)
        .args(["--tag", tag, "--commit", &commit, "--out"])
        .arg(lock)
        .status()
        .with_context(|| format!("{NAME}: running mm-cli lock"))?;
    if !status.success() {
        bail!("{NAME}: mm-cli lock failed; its error is above");
    }
    println!("{NAME}: {} now pins {tag} ({commit})", lock.display());
    Ok(Outcome::Clean)
}

/// The trimmed output of `git <args>` run in `dir`; an error if git fails.
fn git(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .context("running git")?;
    if !output.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
