//! `cargo xtask snapshot-header` as a process against seeded temporary git trees.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&["snapshot-header", "--root", tree.path().to_str().unwrap()])
}

/// An insta snapshot of `body`, with `extra` header lines after `source`.
fn snapshot(extra: &str, body: &str) -> String {
    format!("---\nsource: crates/a/tests/a.rs\n{extra}expression: keys\n---\n{body}\n")
}

#[test]
fn a_header_without_an_assertion_line_passes() {
    let tree = TempTree::git();
    tree.track("tests/snapshots/a__keys.snap", snapshot("", "{}"));
    check(&tree).assert_ok();
}

#[test]
fn an_assertion_line_in_a_header_fails_naming_its_line() {
    let tree = TempTree::git();
    tree.track(
        "tests/snapshots/a__keys.snap",
        snapshot("assertion_line: 260\n", "{}"),
    );
    check(&tree).assert_fails_with(&["tests/snapshots/a__keys.snap:3", "[assertion-line]"]);
}

#[test]
fn the_body_and_other_files_are_not_checked() {
    let tree = TempTree::git();
    tree.track(
        "tests/snapshots/a__text.snap",
        snapshot("", "assertion_line: 1 is output here"),
    );
    tree.track("notes.md", "---\nassertion_line: 3\n---\n");
    check(&tree).assert_ok();
}
