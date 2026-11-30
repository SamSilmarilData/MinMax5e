//! `proptest-seeds`: a commit changes a proptest seed file only when its message names it.
//!
//! A failing proptest saves its seed to a `.proptest-regressions` file beside its test, and
//! the next run replays it. That is wanted for a real failure, whose seed is then committed on
//! purpose. A mutation made by hand to see a test fail saves seeds too, and `git add -A`
//! stages them with the real work: #94 checked its tests' teeth that way, and only luck kept
//! them out of its commits. Once committed, the seeds of a mutant the code never had replay on
//! every run.
//!
//! So this guard fails when a commit changes a `*.proptest-regressions` file whose
//! repo-relative path is not in the commit message. Lines starting with `#` are left out, as
//! git strips them: `git commit -v` lists the staged files there. It runs from the
//! `commit-msg` hook in `.githooks`, the first point the message exists, and not from `check`,
//! which the pre-commit hook runs before there is one.

use std::path::Path;

use anyhow::{Context as _, Result};

use crate::Outcome;
use crate::git::staged_paths;
use crate::report::{Check as _, Report};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "proptest-seeds";

/// The end of a proptest seed file's name.
const SEED_FILE: &str = ".proptest-regressions";

#[derive(Debug, Clone, Copy)]
enum Check {
    /// A seed file the commit changes and its message does not name.
    Unnamed,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::Unnamed => NAME,
        }
    }
}

/// Checks the staged changes of the repository at `root` against the commit message in
/// `message_file`.
pub fn run(root: &Path, message_file: &Path) -> Result<Outcome> {
    let message = std::fs::read_to_string(message_file)
        .with_context(|| format!("{NAME}: reading {}", message_file.display()))?;
    let message: Vec<&str> = message
        .lines()
        .filter(|line| !line.starts_with('#'))
        .collect();
    let mut report = Report::new(NAME);
    let mut seeds = 0;
    for path in staged_paths(root)? {
        if !path.ends_with(SEED_FILE) {
            continue;
        }
        seeds += 1;
        if !message.iter().any(|line| line.contains(path.as_str())) {
            report.push(Check::Unnamed.problem(
                path,
                "the commit changes this seed file and its message does not name it",
            ));
        }
    }
    Ok(report.finish(
        &format!("{seeds} changed seed file(s), each named in the commit message"),
        "Unstage seeds a hand-made mutation left (`git restore --staged <path>`), then restore the file or delete a new one; or name its path in the message to keep a real failure's seed.",
    ))
}
