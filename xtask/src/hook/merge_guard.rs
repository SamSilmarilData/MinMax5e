//! `hook merge-guard`: refuse a `gh pr merge` that could land on red (#76).
//!
//! A `PreToolUse` hook on Bash. retro-19 ran `gh pr checks 44 | grep -v pass; gh pr merge 44`
//! and merged on red; a rule in CLAUDE.md is advice, and this hook is the guarantee.
//!
//! For each `gh pr merge` in the command ([`shell::split`] says what of the shell it reads),
//! it denies the call when:
//! - the merge follows the command before it by anything but `&&` (`;`, a newline, `||`, `|`
//!   or `&`), so a failing step does not stop it;
//! - `gh pr checks <pr> --required` reports a required check failing or cancelled, or none
//!   at all, or cannot be read. The refusal links each failing check and says how to rerun a
//!   job a runner fault cancelled, which `gh` can report as `fail` (#97's close-out);
//! - a required check is pending, unless an earlier `gh pr checks <pr> --watch` joined to
//!   the merge by `&&` alone gates it: the watch exits non-zero when a check fails. A
//!   redirection of the watch's output (`> /dev/null`) is not one of its arguments;
//! - the pull request's head commit has no `mac-gate` commit status, or one that is not
//!   `success`, or its statuses cannot be read (#129). [`crate::mac_gate`] posts it. Branch
//!   protection requires it too, but `gh pr checks --watch` may not wait on a required status
//!   that was never posted, and GitHub's own refusal would not say what to run.
//!
//! Every other command passes untouched, with no `gh` call. Claude Code's `if` filter in
//! `.claude/settings.json` already skips most of them before this process starts, and
//! `xtask/hook.sh` runs it.

use std::process::Command;

use anyhow::{Context, Result};
use serde::Deserialize;

use super::shell::{self, Op, Simple};
use crate::mac_gate;

/// The flags of `gh pr merge` that take a value, so the next word is not the pull request.
/// `-R`/`--repo` is read separately, as the checks call needs it.
const MERGE_VALUE_FLAGS: [&str; 9] = [
    "-A",
    "--author-email",
    "-b",
    "--body",
    "-F",
    "--body-file",
    "--match-head-commit",
    "-t",
    "--subject",
];

/// The flags of `gh pr checks` that take a value.
const CHECKS_VALUE_FLAGS: [&str; 7] = [
    "-i",
    "--interval",
    "--json",
    "-q",
    "--jq",
    "-t",
    "--template",
];

/// The reason to deny `command`, or `None` to let it run.
pub fn decide(command: &str) -> Option<String> {
    let commands = shell::split(command);
    for (at, simple) in commands.iter().enumerate() {
        let Some(merge) = gh_pr(simple, "merge", &MERGE_VALUE_FLAGS) else {
            continue;
        };
        if let Some(op) = simple.after.filter(|&op| op != Op::And) {
            return Some(format!(
                "`gh pr merge` runs after {}, so it runs even when the command before it \
                 fails. Chain it after the checks with `&&`: \
                 `gh pr checks <n> --watch --fail-fast > /dev/null && gh pr merge <n> …`.",
                op.describe()
            ));
        }
        let watched = watched(&commands[..at], &merge);
        if let Some(reason) = refuse_checks(&merge, watched).or_else(|| refuse_head(&merge)) {
            return Some(reason);
        }
    }
    None
}

/// The pull request and repository a `gh pr <sub>` command names.
#[derive(Debug, PartialEq, Eq)]
struct Target<'a> {
    pr: Option<&'a str>,
    repo: Option<&'a str>,
    watch: bool,
}

/// The target of `simple` if it is `gh pr <sub>`.
fn gh_pr<'a>(simple: &'a Simple, sub: &str, value_flags: &[&str]) -> Option<Target<'a>> {
    let words = simple.command();
    if words.len() < 3 || words[0] != "gh" || words[1] != "pr" || words[2] != sub {
        return None;
    }
    let mut target = Target {
        pr: None,
        repo: None,
        watch: false,
    };
    let mut args = words[3..].iter();
    while let Some(arg) = args.next() {
        if let Some(redirect) = redirection(arg) {
            if redirect == Redirection::TargetFollows {
                args.next();
            }
            continue;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (arg.as_str(), None),
        };
        if matches!(flag, "-R" | "--repo") {
            target.repo = inline.or_else(|| args.next().map(String::as_str));
        } else if flag == "--watch" {
            target.watch = true;
        } else if value_flags.contains(&flag) {
            if inline.is_none() {
                args.next();
            }
        } else if !flag.starts_with('-') && target.pr.is_none() {
            target.pr = Some(arg);
        }
    }
    Some(target)
}

/// A redirection among a command's words, which the shell takes off the command.
#[derive(Debug, PartialEq, Eq)]
enum Redirection {
    /// Its target is the next word: `> /dev/null`, `&> log`, `>& log`.
    TargetFollows,
    /// Its target is in the same word: `>/dev/null`, `2>&1`.
    TargetAttached,
}

/// `word` as a redirection, if it is one.
fn redirection(word: &str) -> Option<Redirection> {
    let digits = word.trim_start_matches(|c: char| c.is_ascii_digit());
    let operator = digits.strip_prefix('&').unwrap_or(digits);
    if !operator.starts_with(['>', '<']) {
        return None;
    }
    Some(if matches!(operator, ">" | ">>" | ">&" | "<" | "<&") {
        Redirection::TargetFollows
    } else {
        Redirection::TargetAttached
    })
}

/// Whether a `gh pr checks --watch` of the same pull request comes before the merge,
/// joined to it by `&&` all the way.
fn watched(before: &[Simple], merge: &Target<'_>) -> bool {
    let mut joined = true; // the merge itself follows by `&&` or nothing
    for simple in before.iter().rev() {
        if !joined {
            return false;
        }
        if let Some(checks) = gh_pr(simple, "checks", &CHECKS_VALUE_FLAGS)
            && checks.watch
            && checks.pr == merge.pr
            && checks.repo == merge.repo
        {
            return true;
        }
        joined = simple.after == Some(Op::And);
    }
    false
}

/// One required check, as `gh pr checks --json name,bucket` reports it.
#[derive(Debug, Deserialize)]
struct Check {
    name: String,
    bucket: String,
    /// The check's run page, where its steps show whether it failed or never started.
    #[serde(default)]
    link: String,
}

/// The reason to refuse merging `merge`, from its required checks.
fn refuse_checks(merge: &Target<'_>, watched: bool) -> Option<String> {
    let checks = match required_checks(merge) {
        Ok(checks) => checks,
        Err(err) => {
            return Some(format!(
                "could not read the required checks, so the merge is refused: {err:#}"
            ));
        }
    };
    if checks.is_empty() {
        return Some("`gh pr checks --required` reported no required checks".to_owned());
    }
    let named = |buckets: &[&str]| -> Vec<&str> {
        checks
            .iter()
            .filter(|check| buckets.contains(&check.bucket.as_str()))
            .map(|check| check.name.as_str())
            .collect()
    };
    let failed: Vec<String> = checks
        .iter()
        .filter(|check| ["fail", "cancel"].contains(&check.bucket.as_str()))
        .map(|check| format!("{} ({})", check.name, check.link))
        .collect();
    if !failed.is_empty() {
        return Some(format!(
            "required checks failed: {}. Fix them before merging. A job cancelled with no \
             steps is a runner fault, not a failure: rerun it with \
             `gh run rerun <run-id> --failed` (CLAUDE.md, close-out).",
            failed.join(", ")
        ));
    }
    let pending = named(&["pending"]);
    if !pending.is_empty() && !watched {
        return Some(format!(
            "required checks are pending: {}. Gate the merge on them with \
             `gh pr checks <n> --watch --fail-fast > /dev/null && gh pr merge <n> …`.",
            pending.join(", ")
        ));
    }
    None
}

/// The head commit of a pull request and its checks, as `gh pr view --json
/// headRefOid,statusCheckRollup` reports them.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Head {
    head_ref_oid: String,
    status_check_rollup: Vec<Rollup>,
}

/// One entry of a commit's rollup: a check run or a commit status. Only a status has a
/// `context`, and a check run's `name` is not one.
#[derive(Debug, Deserialize)]
struct Rollup {
    #[serde(rename = "__typename")]
    typename: String,
    #[serde(default)]
    context: String,
    #[serde(default)]
    state: String,
}

/// The reason to refuse merging `merge`, from its head commit's `mac-gate` status.
fn refuse_head(merge: &Target<'_>) -> Option<String> {
    let head = match head(merge) {
        Ok(head) => head,
        Err(err) => {
            return Some(format!(
                "could not read the head commit's statuses, so the merge is refused: {err:#}"
            ));
        }
    };
    let status = head
        .status_check_rollup
        .iter()
        .find(|entry| entry.typename == "StatusContext" && entry.context == mac_gate::CONTEXT);
    let run = match merge.pr {
        Some(pr) => format!("Run `cargo xtask mac-gate --pr {pr}` (CLAUDE.md, close-out)."),
        None => format!(
            "Run `cargo xtask mac-gate` on {} (CLAUDE.md, close-out).",
            head.head_ref_oid
        ),
    };
    match status {
        None => Some(format!(
            "head commit {} has no `{}` status. {run}",
            head.head_ref_oid,
            mac_gate::CONTEXT
        )),
        Some(status) if status.state != "SUCCESS" => Some(format!(
            "head commit {}'s `{}` status is {}, not success. {run}",
            head.head_ref_oid,
            mac_gate::CONTEXT,
            status.state.to_lowercase()
        )),
        Some(_) => None,
    }
}

/// The head commit of `merge`'s pull request and its rollup, from `gh pr view`.
fn head(merge: &Target<'_>) -> Result<Head> {
    let mut gh = Command::new("gh");
    gh.args(["pr", "view"]);
    gh.args(merge.pr.iter());
    if let Some(repo) = &merge.repo {
        gh.args(["--repo", repo]);
    }
    gh.args(["--json", "headRefOid,statusCheckRollup"]);
    let output = gh.output().context("running gh pr view")?;
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "gh pr view gave no head commit: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })
}

/// The required checks of `merge`'s pull request, from `gh pr checks`.
fn required_checks(merge: &Target<'_>) -> Result<Vec<Check>> {
    let mut gh = Command::new("gh");
    gh.args(["pr", "checks"]);
    gh.args(merge.pr.iter());
    if let Some(repo) = &merge.repo {
        gh.args(["--repo", repo]);
    }
    gh.args(["--required", "--json", "name,bucket,link"]);
    // `gh pr checks` exits non-zero for failing (1) and pending (8) checks, with its JSON
    // still on stdout, so the output decides.
    let output = gh.output().context("running gh pr checks")?;
    serde_json::from_slice(&output.stdout).with_context(|| {
        format!(
            "gh pr checks gave no check list: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{CHECKS_VALUE_FLAGS, Target, gh_pr, watched};
    use crate::hook::shell::split;

    fn target(pr: Option<&str>) -> Target<'_> {
        Target {
            pr,
            repo: None,
            watch: false,
        }
    }

    #[test]
    fn a_watch_gates_only_through_an_unbroken_and_chain() {
        let merge = target(Some("44"));
        let gated = |line: &str| watched(&split(line), &merge);
        assert!(gated("gh pr checks 44 --watch && cargo test &&"));
        assert!(!gated("gh pr checks 44 --watch; cargo test &&"));
        assert!(!gated("gh pr checks 44 && cargo test &&"));
        assert!(!gated("gh pr checks --watch 45 &&"));
    }

    #[test]
    fn a_redirection_is_not_the_pull_request() {
        let merge = target(Some("44"));
        let gated = |line: &str| watched(&split(line), &merge);
        assert!(gated("gh pr checks 44 --watch --fail-fast > /dev/null &&"));
        assert!(gated("gh pr checks --watch > /dev/null 44 &&"));
        assert!(gated("gh pr checks --watch >/dev/null 44 &&"));
        assert!(gated("gh pr checks --watch >> log 44 &&"));
        assert!(gated("gh pr checks --watch 2> log 44 &&"));
        assert!(gated("gh pr checks 44 --watch > /dev/null 2>&1 &&"));
        assert!(gated("gh pr checks --watch &> /dev/null 44 &&"));
        assert!(gated("gh pr checks --watch &>/dev/null 44 &&"));
        assert!(gated("gh pr checks --watch >& /dev/null 44 &&"));
    }

    #[test]
    fn a_checks_value_flag_is_not_the_pull_request() {
        let simple = split("gh pr checks --interval 5 --watch 44").remove(0);
        let checks = gh_pr(&simple, "checks", &CHECKS_VALUE_FLAGS).unwrap();
        assert_eq!(checks.pr, Some("44"));
        assert!(checks.watch);
    }
}
