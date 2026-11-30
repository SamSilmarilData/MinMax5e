//! `cargo xtask proptest-seeds` as a process against seeded temporary git trees, as the
//! `commit-msg` hook runs it.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

/// The seeds a failing proptest saves, as proptest writes them.
const SEEDS: &str = "# Seeds for failure cases proptest has generated in the past.\ncc 0123abcd\n";

const SEED_FILE: &str = "crates/a/tests/tape.proptest-regressions";

/// Runs the guard on `tree`'s staged changes, with `message` as the commit message.
fn proptest_seeds(tree: &TempTree, message: &str) -> common::XtaskRun {
    tree.write(".git/COMMIT_EDITMSG", message);
    let root = tree.path().to_str().unwrap();
    let message_file = tree.path().join(".git/COMMIT_EDITMSG");
    xtask(&[
        "proptest-seeds",
        "--root",
        root,
        "--message-file",
        message_file.to_str().unwrap(),
    ])
}

/// A tree with one commit, so a staged change has something to differ from.
fn committed() -> TempTree {
    let tree = TempTree::git();
    tree.track("a.rs", "fn a() {}\n");
    tree.commit("start");
    tree
}

#[test]
fn a_commit_that_changes_no_seed_file_passes() {
    let tree = committed();
    tree.track("a.rs", "fn b() {}\n");
    proptest_seeds(&tree, "Rename a\n").assert_ok();
}

#[test]
fn a_seed_file_the_message_does_not_name_fails_at_its_path() {
    // #94: a hand-made mutation fails proptests, which save their seeds, and `git add -A`
    // stages them with the real work.
    let tree = committed();
    tree.track(SEED_FILE, SEEDS);
    proptest_seeds(&tree, "Reduce the Tape\n").assert_fails_with(&[SEED_FILE, "[proptest-seeds]"]);
}

#[test]
fn a_seed_file_the_message_names_passes() {
    let tree = committed();
    tree.track(SEED_FILE, SEEDS);
    let message =
        format!("Keep the seed of the shrunk case\n\n{SEED_FILE}: a real failure, fixed.\n");
    proptest_seeds(&tree, &message).assert_ok();
}

#[test]
fn a_seed_file_named_only_in_a_comment_line_of_the_message_fails() {
    // git strips `#` lines from the message, and `commit -v` lists the staged files there.
    let tree = committed();
    tree.track(SEED_FILE, SEEDS);
    let message =
        format!("Reduce the Tape\n\n# Changes to be committed:\n#\tnew file:   {SEED_FILE}\n");
    proptest_seeds(&tree, &message).assert_fails_with(&[SEED_FILE]);
}
