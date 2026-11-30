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
//! A file that is not UTF-8, or holds a NUL byte, is not text and is skipped. Matching is
//! case-sensitive. A wrap inside a word, or at other markup (a `>` quote, a `-` list
//! marker), is not folded.

use std::path::Path;

use anyhow::{Result, bail};

use crate::Outcome;
use crate::git::tracked_files;
use crate::report::{Check as _, Report, at_line, lines};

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

/// Searches every tracked text file in the repository at `root` for each of `phrases`.
pub fn run(root: &Path, phrases: &[String]) -> Result<Outcome> {
    let phrases: Vec<String> = phrases.iter().map(|phrase| fold(phrase)).collect();
    if phrases.iter().any(String::is_empty) {
        bail!("{NAME}: a phrase must have a word in it");
    }
    let mut report = Report::new(NAME);
    let mut searched = 0;
    for file in tracked_files(root)? {
        let Some(text) = Text::of(&file.contents) else {
            continue;
        };
        searched += 1;
        for phrase in &phrases {
            for (at, _) in text.joined.match_indices(phrase.as_str()) {
                let index = text.line_at(at);
                report.push(Check::Stale.problem(
                    at_line(&file.path, index),
                    format!("\"{phrase}\": {}", text.lines[index].trim()),
                ));
            }
        }
    }
    Ok(report.finish(
        &format!(
            "{} phrase(s) found in none of {searched} tracked text file(s)",
            phrases.len()
        ),
        "Update or amend each statement of the old wording.",
    ))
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
        std::str::from_utf8(bytes).ok()?;
        let lines: Vec<&str> = lines(bytes)
            .map(|(_, line)| std::str::from_utf8(line).unwrap_or_default())
            .collect();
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
