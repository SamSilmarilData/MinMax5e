//! `bump`: moves the Corpus pin, rewriting `upstream.lock.toml` for a new 5e.tools release
//! (ADR-0027, spec #150 story 8). Not a guard: the one deliberate step that changes the
//! lock, whose diff is then reviewed like any other.
//!
//! The release is read over the network by default: the commit the tag names comes from
//! `git ls-remote` on [`REPOSITORY`], and `mm-cli lock` lists and hashes the files at that
//! commit over HTTP. With `--from`, a local `5etools-src` checkout, the commit is resolved
//! there with git instead, and the files are hashed from the folder. Either way `mm-cli
//! lock` holds the lock's format (`mm_import::Lock`): xtask depends on no workspace crate
//! (ADR-0034, `xtask/src/deps.rs`), so it runs that command through `cargo run`. `mm-cli
//! lock` writes the lock only once every file is hashed, so a failed bump leaves the old
//! lock in place.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use anyhow::{Context as _, Result, bail};

use crate::Outcome;

/// The subcommand's name.
pub const NAME: &str = "bump";

/// The committed lock, `mm_import::LOCK_FILE`; `corpus_check`'s
/// `the_parsing_reads_mm_clis_own_output` ties the two, by leaving `mm-cli`'s `--lock` to
/// its default.
pub const LOCK_FILE: &str = "upstream.lock.toml";

/// The repository the Corpus comes from: `mm_import::REPOSITORY`, `mm-cli lock`'s default.
/// xtask cannot depend on `mm-import`, so a test ties the two through the committed lock.
pub const REPOSITORY: &str = "5etools-mirror-3/5etools-src";

/// Rewrites `lock` for release `tag`: from the checkout at `from`, hashing the files of the
/// commit checked out there, which must be the one `tag` names; or, with no `from`, from
/// the network.
pub fn run(root: &Path, tag: &str, from: Option<&Path>, lock: &Path) -> Result<Outcome> {
    let commit = match from {
        Some(from) => checkout_commit(tag, from)?,
        None => remote_commit(tag)?,
    };
    let mut command = mm_cli(root);
    command.arg("lock");
    if let Some(from) = from {
        command.arg("--from").arg(from);
    }
    let status = command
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

/// `mm-cli` of the workspace at `root`, through `cargo run`, ready for its arguments.
pub fn mm_cli(root: &Path) -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut command = Command::new(cargo);
    command
        .arg("run")
        .arg("--quiet")
        .arg("--manifest-path")
        .arg(root.join("Cargo.toml"))
        .args(["--package", "mm-cli", "--"]);
    command
}

/// The commit `tag` names on GitHub, peeled if the tag is annotated.
fn remote_commit(tag: &str) -> Result<String> {
    let url = format!("https://github.com/{REPOSITORY}.git");
    let refs = git(
        Path::new("."),
        &[
            "ls-remote",
            &url,
            &format!("refs/tags/{tag}"),
            &format!("refs/tags/{tag}^{{}}"),
        ],
    )
    .with_context(|| format!("{NAME}: asking GitHub for {REPOSITORY}'s tag {tag}"))?;
    let commit = |suffix: &str| {
        refs.lines().find_map(|line| {
            let (sha, name) = line.split_once('\t')?;
            (name == format!("refs/tags/{tag}{suffix}")).then(|| sha.to_owned())
        })
    };
    commit("^{}")
        .or_else(|| commit(""))
        .with_context(|| format!("{NAME}: {REPOSITORY} has no tag {tag}"))
}

/// The commit `tag` names in the checkout at `from`, which must have it checked out.
fn checkout_commit(tag: &str, from: &Path) -> Result<String> {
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
    Ok(commit)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_is_the_committed_locks() {
        // `mm-import`'s test `committed.rs` ties `mm_import::REPOSITORY` to the same lock.
        let lock: toml::Table = toml::from_str(include_str!("../../upstream.lock.toml"))
            .expect("the committed lock is TOML");
        assert_eq!(
            lock.get("repository").and_then(toml::Value::as_str),
            Some(REPOSITORY)
        );
    }
}
