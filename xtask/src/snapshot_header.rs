//! `snapshot-header`: no insta snapshot records the line of the assertion that wrote it.
//!
//! insta writes `assertion_line: <n>` into the header of a new snapshot (`.snap.new`), and
//! that header is kept when the file is moved over the old snapshot. The line moves whenever
//! code above the assertion does, so the snapshot would change when no number did, against
//! #70's "a changed golden means a number moved". This guard fails on an `assertion_line:`
//! line in the header of a tracked `.snap` file: between its opening `---` and the next.
//! The body is the snapshot itself and is not checked. Found in #92's keys snapshot (#112).
//!
//! insta writes LF line ends. A snapshot whose fences end in CRLF is not read as having a
//! header, so it passes unchecked; none is in this repository.

use std::path::Path;

use anyhow::Result;

use crate::Outcome;
use crate::git::tracked_files;
use crate::report::{Check as _, Report, at_line, lines};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "snapshot-header";

/// The header line insta adds and this guard rejects.
const ASSERTION_LINE: &[u8] = b"assertion_line:";

/// A header's opening and closing line.
const FENCE: &[u8] = b"---";

#[derive(Debug, Clone, Copy)]
enum Check {
    /// An `assertion_line:` in a snapshot's header.
    AssertionLine,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::AssertionLine => "assertion-line",
        }
    }
}

/// Checks every tracked `.snap` file in the repository at `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let mut report = Report::new(NAME);
    let mut checked = 0;
    for file in tracked_files(root)? {
        let snapshot = Path::new(&file.path)
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("snap"));
        if !snapshot {
            continue;
        }
        checked += 1;
        let mut lines = lines(&file.contents);
        if lines.next().is_none_or(|(_, first)| first != FENCE) {
            continue;
        }
        for (index, line) in lines.take_while(|&(_, line)| line != FENCE) {
            if line.starts_with(ASSERTION_LINE) {
                report.push(Check::AssertionLine.problem(
                    at_line(&file.path, index),
                    "the header records the assertion's line, which moves with the code",
                ));
            }
        }
    }
    Ok(report.finish(
        &format!("{checked} snapshot(s) have headers without an assertion line"),
        "Delete the `assertion_line:` line; insta still reads the snapshot. To accept a `.snap.new`, move it over its `.snap` and delete that line.",
    ))
}
