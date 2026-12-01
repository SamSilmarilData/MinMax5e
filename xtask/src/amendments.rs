//! `amendments`: every amendment on a ticket is linked from a commit message on its branch.
//!
//! `CODING_STANDARDS.md`'s "Deviations travel with their record" links a ticket's amendment
//! from a commit message on the ticket's branch, the PR body and the Current criteria block.
//! The commit is the link most often missed: #97's amendment went up after its first commit,
//! and round 1 found it. This command reads the ticket's comments through `gh`, takes each
//! one that opens with a dated amendment (`*Amended YYYY-MM-DD`, a heads-up from another
//! ticket included), and fails on each whose URL no commit message between the merge base
//! with `base` and `HEAD` contains.
//!
//! The ticket is the number the branch name starts with (`<issue>-<slug>`), or `--issue`. A
//! branch named for no ticket (`retro-<n>`, `main`) is an error: pass `--issue` or skip the
//! check. The PR body and the Current criteria block are not checked: both are edited by
//! hand beside the amendment, and the commit is written before it.
//!
//! With `--list`, it checks nothing: it prints each amendment's URL and its reason in
//! brackets, if it gives one, one a line, so the branch's first commit can link them all.
//! #101's first commit linked its own amendment and missed the heads-ups other tickets had
//! posted on it.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};
use regex::Regex;
use serde::Deserialize;

use crate::report::{Check as _, Report};
use crate::{Outcome, git};

/// The command's name, as its subcommand and its report give it.
pub const NAME: &str = "amendments";

#[derive(Debug, Clone, Copy)]
enum Check {
    /// An amendment no commit message on the branch links.
    Unlinked,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::Unlinked => "unlinked",
        }
    }
}

/// The ticket's comments, as `gh issue view --json comments` gives them.
#[derive(Debug, Deserialize)]
struct Issue {
    comments: Vec<Comment>,
}

/// A comment on the ticket: its text, and its URL.
#[derive(Debug, Deserialize)]
struct Comment {
    body: String,
    url: String,
}

/// Checks that each amendment on ticket `issue` (or the one the branch at `root` names) is
/// linked from a commit message between the merge base with `base` and `HEAD`, or with
/// `list`, prints each amendment's URL and reason instead. The comments come from
/// `issue_json` if given (for tests), else from `gh`.
pub fn run(
    root: &Path,
    base: &str,
    issue: Option<u32>,
    issue_json: Option<&PathBuf>,
    list: bool,
) -> Result<Outcome> {
    let issue = match issue {
        Some(issue) => issue,
        None => branch_issue(root)?,
    };
    let comments = comments(root, issue, issue_json)?;
    let amendments = amendments(&comments);
    if list {
        for (comment, reason) in &amendments {
            match reason {
                Some(reason) => println!("{} {reason}", comment.url),
                None => println!("{}", comment.url),
            }
        }
        return Ok(Outcome::Clean);
    }
    let merge_base = git::stdout(root, &["merge-base", base, "HEAD"])?;
    let messages = git::stdout(
        root,
        &[
            "log",
            "--format=%B",
            &format!("{}..HEAD", merge_base.trim()),
        ],
    )?;
    let mut report = Report::new(NAME);
    for (comment, _) in &amendments {
        if !messages.contains(&comment.url) {
            report.push(Check::Unlinked.problem(
                &comment.url,
                format!("#{issue}'s amendment is linked from no commit message since {base}"),
            ));
        }
    }
    Ok(report.finish(
        &format!(
            "{} amendment(s) on #{issue}, each linked from a commit message",
            amendments.len()
        ),
        "Link each from the message of a commit on the branch: the fix commit, if it came \
         after review (CODING_STANDARDS.md, \"Deviations travel with their record\").",
    ))
}

/// The comments of `comments` that open with a dated amendment (`*Amended YYYY-MM-DD`),
/// each with its reason in brackets if it gives one: everything up to the `):*` that closes
/// the marker, so a reason may hold brackets of its own.
fn amendments(comments: &[Comment]) -> Vec<(&Comment, Option<String>)> {
    let amended =
        Regex::new(r"^\*Amended \d{4}-\d{2}-\d{2}(?: (\(.*?\)):\*)?").expect("valid regex");
    comments
        .iter()
        .filter_map(|comment| {
            let found = amended.captures(comment.body.trim_start())?;
            Some((
                comment,
                found.get(1).map(|reason| reason.as_str().to_owned()),
            ))
        })
        .collect()
}

/// The ticket the current branch at `root` is named for: the number before its first `-`.
fn branch_issue(root: &Path) -> Result<u32> {
    let branch = git::stdout(root, &["rev-parse", "--abbrev-ref", "HEAD"])?;
    let branch = branch.trim();
    branch
        .split_once('-')
        .and_then(|(number, _)| number.parse().ok())
        .with_context(|| {
            format!("{NAME}: branch `{branch}` is named for no ticket; pass --issue <n>")
        })
}

/// The comments on ticket `issue`, from `gh` run at `root` or from a file.
fn comments(root: &Path, issue: u32, issue_json: Option<&PathBuf>) -> Result<Vec<Comment>> {
    let json = if let Some(path) = issue_json {
        std::fs::read(path).with_context(|| format!("{NAME}: reading {}", path.display()))?
    } else {
        let output = Command::new("gh")
            .args(["issue", "view", &issue.to_string(), "--json", "comments"])
            .current_dir(root)
            .output()
            .with_context(|| format!("{NAME}: running gh issue view"))?;
        if !output.status.success() {
            bail!(
                "{NAME}: gh issue view {issue} failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }
        output.stdout
    };
    let issue: Issue =
        serde_json::from_slice(&json).with_context(|| format!("{NAME}: reading #{issue}"))?;
    Ok(issue.comments)
}
