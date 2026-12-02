//! `mac-gate`: the macOS gate, run on the owner's Mac (#129).
//!
//! CI runs the tests and the cross-target hash (ADR-0050) on macOS only on `main`. A pull
//! request gets them here instead: on the owner's aarch64 Mac, the native target the hash is
//! about. `mac-gate` tests the head commit of the open pull request `--pr` names, or else
//! the commit at HEAD of the repository at its root:
//!
//! 1. It refuses to run, naming each reason, when the commit is not on `origin` (after a
//!    fetch), when no open pull request has it as its head, when a CI check on it has
//!    already failed or been cancelled (`mac-gate`'s own status aside, so a failed gate can
//!    run again), when the host is not aarch64 macOS, or when `wasmtime --version` is not
//!    the version the commit's `ci.yml` pins as `wasmtime@<version>`. That pin is read as
//!    text: `ci.yml` is YAML, and the one pattern is all that is needed of it.
//! 2. It checks the commit out, detached, into a worktree at `target/mac-gate`, and resets
//!    that worktree to it (`checkout --force`, `clean -ffdx`), sparing only the worktree's own
//!    `target/`. Untracked files, uncommitted edits and the rules cache in `.cache/`
//!    (ADR-0028) stay in the main tree, so none can make the gate pass.
//! 3. In the worktree it runs CI's macOS steps in order, stopping at the first that fails:
//!    [`STEPS`]. They build into the worktree's `target/`, which the reset keeps, and the
//!    worktree's path never changes, so a run rebuilds only what changed since the last.
//!    `CARGO_TARGET_DIR` is unset for them, as in CI: the workspace tests build throwaway
//!    workspaces, which must not share one build directory.
//! 4. It posts a commit status, context [`CONTEXT`], to the commit it tested, which may no
//!    longer be HEAD by then: `success` when every step passed, `failure` otherwise. Branch
//!    protection on `main` requires that status, and the merge guard
//!    ([`crate::hook`]) refuses a merge without it.
//!
//! A commit pushed after the gate ran has no status, so the gate runs again on the new head.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Deserialize;

use crate::{Outcome, git};

/// What this subcommand reports itself as.
pub const NAME: &str = "mac-gate";

/// The commit status `mac-gate` posts and branch protection requires. It differs from every
/// check run's name in `ci.yml`: GitHub lets a status and a check run of the same name
/// satisfy each other.
pub const CONTEXT: &str = "mac-gate";

/// The host the gate accepts, as `std::env::consts` names it.
const HOST: (&str, &str) = ("macos", "aarch64");

/// The steps, as `cargo` arguments: the commands of CI's macOS test job, which runs on `main`
/// only. A test holds each to a `run:` line of `ci.yml`.
const STEPS: [&[&str]; 3] = [
    &["test", "--workspace", "--locked", "--no-fail-fast"],
    &["xtask", "xhash"],
    &[
        "test",
        "--locked",
        "--package",
        "xtask",
        "--test",
        "xhash",
        "--",
        "--ignored",
    ],
];

/// The gate's worktree, relative to the root.
const WORKTREE: &str = "target/mac-gate";

/// The workflow whose wasmtime pin the gate's wasmtime must match.
const CI_WORKFLOW: &str = ".github/workflows/ci.yml";

/// What the gate needs to know before it runs.
#[derive(Debug)]
struct Facts {
    /// The commit is on `origin`.
    pushed: bool,
    /// The open pull request whose head the commit is.
    pull_request: Option<u64>,
    /// That pull request's checks so far; none when there is no pull request.
    checks: Vec<Check>,
    /// The host, as `(os, arch)`.
    host: (&'static str, &'static str),
    /// The version `wasmtime --version` printed, or `None` when it did not run.
    wasmtime: Option<String>,
    /// The version the commit's `ci.yml` pins.
    pinned: String,
}

/// Each reason the gate refuses to run for `commit`, given `facts`.
fn refusals(commit: &str, facts: &Facts) -> Vec<String> {
    let mut reasons = Vec::new();
    if !facts.pushed {
        reasons.push(format!(
            "{commit} is not pushed: push it and open its pull request first"
        ));
    } else if facts.pull_request.is_none() {
        reasons.push(format!(
            "{commit} is not the head of an open pull request: the status would gate nothing"
        ));
    }
    let failed: Vec<String> = facts
        .checks
        .iter()
        .filter(|check| check.name != CONTEXT && check.bucket.failed())
        .map(|check| format!("{} ({})", check.name, check.link))
        .collect();
    if !failed.is_empty() {
        reasons.push(format!(
            "CI failed on {commit}: {}. Fix it and push first: a commit with a red check \
             cannot merge, whatever the gate posts",
            failed.join(", ")
        ));
    }
    if facts.host != HOST {
        reasons.push(format!(
            "the host is {} {}, not {} {}: the gate stands for the owner's Mac",
            facts.host.1, facts.host.0, HOST.1, HOST.0
        ));
    }
    match &facts.wasmtime {
        None => reasons.push(format!(
            "wasmtime did not run: install wasmtime {} and put it on PATH",
            facts.pinned
        )),
        Some(version) if *version != facts.pinned => reasons.push(format!(
            "wasmtime is {version}, but {CI_WORKFLOW} pins {}: install that version",
            facts.pinned
        )),
        Some(_) => {}
    }
    reasons
}

/// Runs the gate on the head of open pull request `pr`, or on HEAD of the repository at
/// `root` when `pr` is `None`.
pub fn run(root: &Path, pr: Option<u64>) -> Result<Outcome> {
    let pulls = open_pull_requests(root)?;
    let commit = match pr {
        Some(number) => match pulls.iter().find(|pull| pull.number == number) {
            Some(pull) => pull.head_ref_oid.clone(),
            None => bail!("{NAME} refuses to run: there is no open pull request #{number}"),
        },
        None => git_stdout(root, &["rev-parse", "--verify", "HEAD^{commit}"])?,
    };
    let pull_request = pulls
        .iter()
        .find(|pull| pull.head_ref_oid == commit)
        .map(|pull| pull.number);
    let facts = Facts {
        pushed: pushed(root, &commit)?,
        pull_request,
        checks: match pull_request {
            Some(number) => checks(root, number)?,
            None => Vec::new(),
        },
        host: (std::env::consts::OS, std::env::consts::ARCH),
        wasmtime: wasmtime_version(),
        pinned: pinned_wasmtime(root, &commit)?,
    };
    let reasons = refusals(&commit, &facts);
    if !reasons.is_empty() {
        bail!("{NAME} refuses to run:\n  - {}", reasons.join("\n  - "));
    }

    let tree = root.join(WORKTREE);
    check_out(root, &tree, &commit)?;
    if let Some(failed) = first_failure(&tree)? {
        if let Err(err) = post(root, &commit, "failure", &format!("{failed} failed")) {
            eprintln!("{NAME}: posting the failure status failed too: {err:#}");
        }
        return Ok(Outcome::Violations);
    }
    post(
        root,
        &commit,
        "success",
        "tests, xhash and its ignored tests passed on aarch64 macOS",
    )?;
    eprintln!("{NAME}: passed; posted `{CONTEXT}` success to {commit}");
    Ok(Outcome::Clean)
}

/// Runs [`STEPS`] in the worktree at `tree` and returns the first that fails, as its command
/// line, or `None` when all pass.
fn first_failure(tree: &Path) -> Result<Option<String>> {
    for step in STEPS {
        let shown = format!("cargo {}", step.join(" "));
        eprintln!("{NAME}: {shown}");
        let status = Command::new("cargo")
            .args(step)
            .current_dir(tree)
            .env_remove("CARGO_TARGET_DIR")
            // The commit's rust-toolchain.toml chooses the toolchain, not the one xtask runs on.
            .env_remove("RUSTUP_TOOLCHAIN")
            .env_remove("CARGO")
            .status()
            .with_context(|| format!("running {shown}"))?;
        if !status.success() {
            eprintln!("{NAME}: {shown} failed with {status}");
            return Ok(Some(shown));
        }
    }
    Ok(None)
}

/// Whether `commit` is on a branch of `origin`, after fetching it.
fn pushed(root: &Path, commit: &str) -> Result<bool> {
    // Pruned, so a branch deleted on `origin` no longer counts.
    git_stdout(root, &["fetch", "--quiet", "--prune", "origin"])?;
    let branches = git_stdout(
        root,
        &[
            "branch",
            "--remotes",
            "--list",
            "origin/*",
            "--contains",
            commit,
        ],
    )?;
    Ok(!branches.is_empty())
}

/// One open pull request, as `gh pr list --json number,headRefOid` reports it.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PullRequest {
    number: u64,
    head_ref_oid: String,
}

/// The open pull requests, through `gh`.
fn open_pull_requests(root: &Path) -> Result<Vec<PullRequest>> {
    let output = Command::new("gh")
        .args(["pr", "list", "--state", "open", "--limit", "200"])
        .args(["--json", "number,headRefOid"])
        .current_dir(root)
        .output()
        .context("running gh pr list")?;
    if !output.status.success() {
        bail!(
            "gh pr list failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    serde_json::from_slice(&output.stdout).context("parsing gh pr list's output")
}

/// One check of a pull request, as `gh pr checks --json name,bucket,link` reports it.
#[derive(Debug, Deserialize)]
struct Check {
    name: String,
    bucket: Bucket,
    /// The check's run page; empty for a commit status with no target URL.
    #[serde(default)]
    link: String,
}

/// How `gh pr checks` groups a check's state. A value `gh` adds later fails to parse, and the
/// gate stops, rather than passing as not failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Bucket {
    Pass,
    Fail,
    Pending,
    Skipping,
    Cancel,
}

impl Bucket {
    /// Whether the check has failed for good: failed, or cancelled.
    fn failed(self) -> bool {
        matches!(self, Self::Fail | Self::Cancel)
    }
}

/// The checks of pull request `number` so far, through `gh`.
fn checks(root: &Path, number: u64) -> Result<Vec<Check>> {
    let output = Command::new("gh")
        .args(["pr", "checks", &number.to_string()])
        .args(["--json", "name,bucket,link"])
        .current_dir(root)
        .output()
        .context("running gh pr checks")?;
    // `gh pr checks` exits non-zero for failing (1) and pending (8) checks, with its JSON still
    // on stdout, so the output decides.
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "gh pr checks gave no check list: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })
}

/// The version `wasmtime --version` prints (`wasmtime 51.0.0 (…)`), or `None` when it does
/// not run.
fn wasmtime_version() -> Option<String> {
    let output = Command::new("wasmtime").arg("--version").output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .nth(1)
        .map(str::to_owned)
}

/// The one wasmtime version `commit`'s `ci.yml` pins.
fn pinned_wasmtime(root: &Path, commit: &str) -> Result<String> {
    let workflow = git_stdout(root, &["show", &format!("{commit}:{CI_WORKFLOW}")])?;
    let pin = Regex::new(r"wasmtime@([0-9][0-9A-Za-z.+-]*)").expect("a valid pattern");
    let mut versions: Vec<&str> = pin
        .captures_iter(&workflow)
        .filter_map(|captures| captures.get(1))
        .map(|version| version.as_str())
        .collect();
    versions.sort_unstable();
    versions.dedup();
    match versions.as_slice() {
        [version] => Ok((*version).to_owned()),
        [] => bail!("{CI_WORKFLOW} at {commit} pins no wasmtime@<version>"),
        many => bail!("{CI_WORKFLOW} at {commit} pins several wasmtime versions: {many:?}"),
    }
}

/// What `git args` prints in `dir`, trimmed.
fn git_stdout(dir: &Path, args: &[&str]) -> Result<String> {
    Ok(git::stdout(dir, args)?.trim().to_owned())
}

/// Puts the worktree at `tree` on `commit`, detached and clean, adding it if it is missing.
fn check_out(root: &Path, tree: &Path, commit: &str) -> Result<()> {
    let tree_arg = path_arg(tree)?;
    if tree.join(".git").exists() {
        git_stdout(
            tree,
            &["checkout", "--quiet", "--force", "--detach", commit],
        )?;
        git_stdout(tree, &["clean", "-ffdxq", "--exclude=/target"])?;
    } else {
        // A worktree whose directory was deleted is still registered until pruned.
        git_stdout(root, &["worktree", "prune"])?;
        git_stdout(
            root,
            &[
                "worktree", "add", "--quiet", "--force", "--detach", &tree_arg, commit,
            ],
        )?;
    }
    Ok(())
}

fn path_arg(path: &Path) -> Result<String> {
    path.to_str()
        .map(str::to_owned)
        .with_context(|| format!("{} is not UTF-8", path.display()))
}

/// Posts the `mac-gate` status in `state` to `commit`, through `gh api`.
fn post(root: &Path, commit: &str, state: &str, description: &str) -> Result<()> {
    let output = Command::new("gh")
        .args(["api", "--method", "POST"])
        .arg(format!("repos/{{owner}}/{{repo}}/statuses/{commit}"))
        .args(["-f", &format!("state={state}")])
        .args(["-f", &format!("context={CONTEXT}")])
        .args(["-f", &format!("description={description}")])
        .current_dir(root)
        .output()
        .context("running gh api")?;
    if !output.status.success() {
        bail!(
            "posting the {CONTEXT} status failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Bucket, CI_WORKFLOW, CONTEXT, Check, Facts, HOST, STEPS, refusals};

    #[test]
    fn each_step_is_a_command_ci_runs() {
        let ci = std::fs::read_to_string(crate::repo_root().join(CI_WORKFLOW)).unwrap();
        for step in STEPS {
            let run = format!("run: cargo {}", step.join(" "));
            assert!(
                ci.lines()
                    .any(|line| line.trim_start_matches([' ', '-']) == run),
                "{CI_WORKFLOW} has no `{run}`: keep mac-gate's steps and CI's in step"
            );
        }
    }

    const COMMIT: &str = "3f2a9c1d8e7b6a5f4e3d2c1b0a9f8e7d6c5b4a39";

    fn ready() -> Facts {
        Facts {
            pushed: true,
            pull_request: Some(129),
            checks: vec![check("repo guards", Bucket::Pass)],
            host: HOST,
            wasmtime: Some("51.0.0".to_owned()),
            pinned: "51.0.0".to_owned(),
        }
    }

    #[test]
    fn a_pushed_pull_request_head_on_the_mac_with_the_pinned_wasmtime_runs() {
        assert_eq!(refusals(COMMIT, &ready()), Vec::<String>::new());
    }

    #[test]
    fn another_host_is_refused_naming_it() {
        for host in [
            ("linux", "x86_64"),
            ("macos", "x86_64"),
            ("linux", "aarch64"),
        ] {
            let reasons = refusals(COMMIT, &Facts { host, ..ready() });
            assert_eq!(reasons.len(), 1, "{reasons:?}");
            assert!(
                reasons[0].contains(&format!("{} {}", host.1, host.0)),
                "{reasons:?}"
            );
        }
    }

    #[test]
    fn a_wasmtime_other_than_the_pin_is_refused_naming_both_versions() {
        let facts = Facts {
            wasmtime: Some("52.0.1".to_owned()),
            ..ready()
        };
        let reasons = refusals(COMMIT, &facts);
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        assert!(reasons[0].contains("52.0.1"), "{reasons:?}");
        assert!(reasons[0].contains("51.0.0"), "{reasons:?}");
    }

    #[test]
    fn a_missing_wasmtime_is_refused() {
        let reasons = refusals(
            COMMIT,
            &Facts {
                wasmtime: None,
                ..ready()
            },
        );
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        assert!(reasons[0].contains("wasmtime did not run"), "{reasons:?}");
    }

    fn check(name: &str, bucket: Bucket) -> Check {
        Check {
            name: name.to_owned(),
            bucket,
            link: format!("https://example.invalid/{name}"),
        }
    }

    #[test]
    fn a_failed_or_cancelled_ci_check_is_refused_naming_each() {
        let facts = Facts {
            checks: vec![
                check("repo guards", Bucket::Pass),
                check("fmt and clippy", Bucket::Fail),
                check("cargo deny", Bucket::Cancel),
                check("test (ubuntu-latest)", Bucket::Pending),
            ],
            ..ready()
        };
        let reasons = refusals(COMMIT, &facts);
        assert_eq!(reasons.len(), 1, "{reasons:?}");
        for named in [
            "fmt and clippy",
            "cargo deny",
            "https://example.invalid/cargo deny",
        ] {
            assert!(reasons[0].contains(named), "{reasons:?}");
        }
        assert!(!reasons[0].contains("repo guards"), "{reasons:?}");
        assert!(!reasons[0].contains("test (ubuntu-latest)"), "{reasons:?}");
    }

    #[test]
    fn an_earlier_mac_gate_failure_does_not_block_a_rerun() {
        let facts = Facts {
            checks: vec![check(CONTEXT, Bucket::Fail)],
            ..ready()
        };
        assert_eq!(refusals(COMMIT, &facts), Vec::<String>::new());
    }

    #[test]
    fn every_reason_is_named_at_once() {
        let facts = Facts {
            pushed: false,
            pull_request: None,
            checks: Vec::new(),
            host: ("linux", "x86_64"),
            wasmtime: None,
            pinned: "51.0.0".to_owned(),
        };
        let reasons = refusals(COMMIT, &facts);
        assert_eq!(reasons.len(), 3, "{reasons:?}");
        assert!(reasons[0].contains("is not pushed"), "{reasons:?}");
    }
}
