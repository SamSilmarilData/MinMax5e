//! The README's guard table is the one home for the guard list: every `xtask` subcommand
//! has a row, and every row not marked local-only has a step in CI.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{repo_root, xtask};

/// What the table's "Runs in" column says of a guard CI does not run.
const LOCAL_ONLY: &str = "local only";

/// The subcommands in `xtask`'s clap definition, read from its help.
fn subcommands() -> Vec<String> {
    let help = xtask(&["--help"]).assert_ok().stdout();
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| !line.trim().is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_owned)
        .collect()
}

/// The README table's row for `cargo xtask <name>`, if it has one.
fn readme_row(readme: &str, name: &str) -> Option<String> {
    let cell = format!("| `cargo xtask {name}` |");
    readme
        .lines()
        .find(|line| line.starts_with(&cell))
        .map(str::to_owned)
}

/// Whether `ci` runs `cargo xtask <name>`, as a whole word, on a line that is neither a YAML
/// comment nor a step's `name:`.
fn in_ci(ci: &str, name: &str) -> bool {
    let step = format!("cargo xtask {name}");
    ci.lines()
        .map(str::trim_start)
        .filter(|line| {
            !line.starts_with('#') && !line.trim_start_matches("- ").starts_with("name:")
        })
        .any(|line| {
            line.match_indices(&step).any(|(at, _)| {
                line[at + step.len()..]
                    .chars()
                    .next()
                    .is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'))
            })
        })
}

#[test]
fn the_help_lists_the_subcommands() {
    let names = subcommands();
    for expected in ["deps", "comment-width", "check"] {
        assert!(names.iter().any(|n| n == expected), "{names:?}");
    }
}

#[test]
fn every_subcommand_has_a_readme_row_and_a_ci_step_unless_local_only() {
    let readme = std::fs::read_to_string(repo_root().join("README.md")).unwrap();
    let ci = std::fs::read_to_string(repo_root().join(".github/workflows/ci.yml")).unwrap();
    let mut missing = Vec::new();
    for name in subcommands() {
        let Some(row) = readme_row(&readme, &name) else {
            missing.push(format!("{name}: no row in the README's guard table"));
            continue;
        };
        if !row.contains(LOCAL_ONLY) && !in_ci(&ci, &name) {
            missing.push(format!(
                "{name}: not in .github/workflows/ci.yml, and its README row is not marked \
                 {LOCAL_ONLY}"
            ));
        }
    }
    assert!(missing.is_empty(), "{}", missing.join("\n"));
}

#[test]
fn a_ci_step_matches_only_the_whole_subcommand() {
    assert!(in_ci("run: cargo xtask adr-check --base x", "adr-check"));
    assert!(!in_ci("run: cargo xtask adr-check", "adr"));
    assert!(!in_ci("# cargo xtask deps runs below", "deps"));
    assert!(!in_ci("- name: cargo xtask deps", "deps"));
}
