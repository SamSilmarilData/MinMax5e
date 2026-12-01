//! `stale`: where old wording is still stated, even across a line wrap.
//!
//! CLAUDE.md asks for a search of each concept's old wording before review. `git grep` reads
//! one line at a time, so a phrase that a comment or paragraph wraps is missed: #92's
//! `--engine` doc broke "Nova E and SD" after "Nova E", and round 3 found it (#112). This
//! command reads each tracked text file as one run of words: every line has its indentation
//! and a leading `//`, `///` or `//!` taken off, and lines are joined with single spaces, so a
//! phrase (its own spacing folded the same way) matches wherever it wraps. Each match is
//! reported at the line it starts on, with that line. Finding a phrase fails, since the
//! search is for wording that should be gone.
//!
//! It reads the working tree, staged or not, since it runs mid-edit, before a commit: read
//! from the index, as the pre-commit guards are, it reported text an edit had already changed
//! until the edit was staged (#94). A file git does not track is not searched.
//!
//! With `--issues` it searches the open issues too, through `gh`: each body, reported as
//! `#<n>:<line>`, and each comment, reported at its URL and line. A heads-up on another
//! ticket can state what a diff made untrue, as #92's on #95 and #96 did after #94. Closed
//! issues are the record and are not searched.
//!
//! A phrase found inside a longer word (`Merge::incumbent` in `Merge::incumbents`) is still
//! reported, since a plural or a longer form of the old wording can be stale too, and the
//! report names the word it sits in, so a new name that merely starts with the old one
//! reads as such (#102). A word here is a run of letters, digits and `_`; only an end of
//! the phrase that is itself a word character can sit inside a longer word.
//!
//! A file that is not UTF-8, or holds a NUL byte, is not text and is skipped. Matching is
//! case-sensitive. A wrap inside a word, or at other markup (a `>` quote, a `-` list
//! marker), is not folded.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context as _, Result, bail};
use serde::Deserialize;

use crate::Outcome;
use crate::git::working_files;
use crate::report::{Check as _, Report, at_line};

/// The command's name, as its subcommand and its report give it.
pub const NAME: &str = "stale";

#[derive(Debug, Clone, Copy)]
enum Check {
    /// A phrase still stated.
    Stale,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::Stale => "stale",
        }
    }
}

/// Where the open issues come from, when they are searched too.
#[derive(Debug, Clone)]
pub enum Issues {
    /// `gh issue list`, run in the repository.
    Gh,
    /// A file holding what `gh issue list --json number,body,comments` prints, for tests.
    Json(PathBuf),
}

/// One open issue, as `gh issue list --json number,body,comments` gives it.
#[derive(Debug, Deserialize)]
struct Issue {
    number: u32,
    body: String,
    comments: Vec<Comment>,
}

/// A comment on an issue: its text, and the URL it is reported at.
#[derive(Debug, Deserialize)]
struct Comment {
    body: String,
    url: String,
}

/// The most open issues `gh issue list` is asked for: more than this repository has.
const ISSUE_LIMIT: &str = "1000";

/// Searches every tracked text file in the repository at `root`, as it stands in the working
/// tree, for each of `phrases`; and the bodies and comments of the open issues, if `issues`
/// says where they come from. An issue body is reported as `#<n>:<line>`, and a comment at
/// its URL.
pub fn run(root: &Path, phrases: &[String], issues: Option<&Issues>) -> Result<Outcome> {
    let phrases: Vec<String> = phrases.iter().map(|phrase| fold(phrase)).collect();
    if phrases.iter().any(String::is_empty) {
        bail!("{NAME}: a phrase must have a word in it");
    }
    let mut report = Report::new(NAME);
    let mut searched = 0;
    for file in working_files(root)? {
        if search(&mut report, &phrases, &file.path, &file.contents) {
            searched += 1;
        }
    }
    let mut issue_count = 0;
    if let Some(issues) = issues {
        for issue in open_issues(root, issues)? {
            issue_count += 1;
            let at = format!("#{}", issue.number);
            search(&mut report, &phrases, &at, issue.body.as_bytes());
            for comment in &issue.comments {
                search(&mut report, &phrases, &comment.url, comment.body.as_bytes());
            }
        }
    }
    let issues_searched = if issues.is_some() {
        format!(" or {issue_count} open issue(s)")
    } else {
        String::new()
    };
    Ok(report.finish(
        &format!(
            "{} phrase(s) found in none of {searched} tracked text file(s){issues_searched}",
            phrases.len()
        ),
        "Update or amend each statement of the old wording.",
    ))
}

/// Reports each of `phrases` in `contents`, found at `at`; whether `contents` is text, and
/// so was searched.
fn search(report: &mut Report<Check>, phrases: &[String], at: &str, contents: &[u8]) -> bool {
    let Some(text) = Text::of(contents) else {
        return false;
    };
    for phrase in phrases {
        for (start, _) in text.joined.match_indices(phrase.as_str()) {
            let index = text.line_at(start);
            let word = within(&text.joined, start, start + phrase.len());
            let suffix = if word == phrase {
                String::new()
            } else {
                format!(" within \"{word}\"")
            };
            report.push(Check::Stale.problem(
                at_line(at, index),
                format!("\"{phrase}\"{suffix}: {}", text.lines[index].trim()),
            ));
        }
    }
    true
}

/// The match `start..end` of `joined`, widened at each end across the word it continues:
/// at an end where the match ends in a word character and the text goes on with more.
fn within(joined: &str, start: usize, end: usize) -> &str {
    let word_char = |c: char| c.is_alphanumeric() || c == '_';
    let (before, after) = (&joined[..start], &joined[end..]);
    let start = if before.chars().next_back().is_some_and(word_char)
        && joined[start..].chars().next().is_some_and(word_char)
    {
        before.trim_end_matches(word_char).len()
    } else {
        start
    };
    let end = if after.chars().next().is_some_and(word_char)
        && joined[..end].chars().next_back().is_some_and(word_char)
    {
        joined.len() - after.trim_start_matches(word_char).len()
    } else {
        end
    };
    &joined[start..end]
}

/// The open issues, from `gh` run at `root` or from a file.
fn open_issues(root: &Path, issues: &Issues) -> Result<Vec<Issue>> {
    let json = match issues {
        Issues::Json(path) => {
            std::fs::read(path).with_context(|| format!("{NAME}: reading {}", path.display()))?
        }
        Issues::Gh => {
            let output = Command::new("gh")
                .args(["issue", "list", "--state", "open", "--limit", ISSUE_LIMIT])
                .args(["--json", "number,body,comments"])
                .current_dir(root)
                .output()
                .with_context(|| format!("{NAME}: running gh issue list"))?;
            if !output.status.success() {
                bail!(
                    "{NAME}: gh issue list failed: {}",
                    String::from_utf8_lossy(&output.stderr).trim()
                );
            }
            output.stdout
        }
    };
    serde_json::from_slice(&json).with_context(|| format!("{NAME}: reading the open issues"))
}

/// `text` with every run of whitespace made one space, and none at either end.
fn fold(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The text a line contributes to the joined run: without its indentation and any leading
/// comment marker.
fn content(line: &str) -> &str {
    let line = line.trim_start();
    for marker in ["//!", "///", "//"] {
        if let Some(rest) = line.strip_prefix(marker) {
            return rest;
        }
    }
    line
}

/// A text file as lines, and as one joined run of words with the line each word came from.
struct Text<'a> {
    lines: Vec<&'a str>,
    /// Every line's content, folded and joined with single spaces.
    joined: String,
    /// Where each line's content starts in `joined`, by line, for lines with content.
    starts: Vec<(usize, usize)>,
}

impl<'a> Text<'a> {
    /// The file's text, or None if it is not UTF-8 or holds a NUL byte.
    fn of(bytes: &'a [u8]) -> Option<Text<'a>> {
        if bytes.contains(&0) {
            return None;
        }
        let lines: Vec<&str> = std::str::from_utf8(bytes).ok()?.split('\n').collect();
        let mut joined = String::new();
        let mut starts = Vec::new();
        for (index, line) in lines.iter().enumerate() {
            let folded = fold(content(line));
            if folded.is_empty() {
                continue;
            }
            if !joined.is_empty() {
                joined.push(' ');
            }
            starts.push((joined.len(), index));
            joined.push_str(&folded);
        }
        Some(Text {
            lines,
            joined,
            starts,
        })
    }

    /// The line the byte `at` of `joined` came from.
    fn line_at(&self, at: usize) -> usize {
        let after = self.starts.partition_point(|&(start, _)| start <= at);
        self.starts[after - 1].1
    }
}
