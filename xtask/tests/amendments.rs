//! `cargo xtask amendments`: each amendment on the branch's ticket is linked from a commit
//! message on the branch.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::TempTree;

const URL: &str = "https://github.com/o/r/issues/7#issuecomment-";

/// A repository with one commit on `main` and the branch `7-slug` checked out from it, with
/// a commit of its own for each message in `messages`.
fn branch(messages: &[&str]) -> TempTree {
    let tree = TempTree::git();
    tree.run_git(&["checkout", "--quiet", "-b", "main"]);
    tree.track("a.txt", "base\n").commit("base");
    tree.run_git(&["checkout", "--quiet", "-b", "7-slug"]);
    for (n, message) in messages.iter().enumerate() {
        tree.track("a.txt", format!("{n}\n")).commit(message);
    }
    tree
}

/// Runs the check on `tree`'s branch, its ticket's comments being `(id, body)` each, written
/// as `issue.json` in place of asking `gh`.
fn amendments(tree: &TempTree, comments: &[(u32, &str)], args: &[&str]) -> common::XtaskRun {
    let comments: Vec<String> = comments
        .iter()
        .map(|(id, body)| format!(r#"{{"body": {body:?}, "url": "{URL}{id}"}}"#))
        .collect();
    tree.write(
        "issue.json",
        format!(r#"{{"comments": [{}]}}"#, comments.join(", ")),
    );
    let json = tree.path().join("issue.json");
    let root = tree.path().to_str().unwrap();
    let mut all = vec![
        "amendments",
        "--root",
        root,
        "--issue-json",
        json.to_str().unwrap(),
    ];
    all.extend_from_slice(args);
    common::xtask(&all)
}

#[test]
fn an_amendment_linked_from_a_branch_commit_passes() {
    let tree = branch(&["work", &format!("fix\n\nAmendment: {URL}1")]);
    amendments(&tree, &[(1, "*Amended 2026-11-30 (why):* what.")], &[]).assert_ok();
}

#[test]
fn an_amendment_no_branch_commit_links_fails_at_its_url() {
    let tree = branch(&["work"]);
    amendments(&tree, &[(1, "*Amended 2026-11-30 (why):* what.")], &[])
        .assert_fails_with(&[&format!("{URL}1: [unlinked]"), "1 problem(s)"]);
}

#[test]
fn a_heads_up_from_another_ticket_is_an_amendment_too() {
    let tree = branch(&["work"]);
    amendments(
        &tree,
        &[(2, "*Amended 2026-11-30 (heads-up from #5):* do this.")],
        &[],
    )
    .assert_fails_with(&[&format!("{URL}2: [unlinked]")]);
}

#[test]
fn an_amendment_with_no_reason_in_brackets_needs_a_link_too() {
    let tree = branch(&["work"]);
    let comments = [(1, "*Amended 2026-11-30:* what.")];
    amendments(&tree, &comments, &[]).assert_fails_with(&[&format!("{URL}1: [unlinked]")]);
    let listed = amendments(&tree, &comments, &["--list"])
        .assert_ok()
        .stdout();
    assert_eq!(listed, format!("{URL}1\n"));
}

#[test]
fn a_comment_that_is_not_an_amendment_needs_no_link() {
    let tree = branch(&["work"]);
    let comments = [
        (1, "**Summary, #7** (PR #8)"),
        (2, "A note that mentions *Amended 2026-11-30* later on."),
    ];
    amendments(&tree, &comments, &[]).assert_ok();
}

#[test]
fn a_link_from_a_commit_on_main_does_not_count() {
    let tree = TempTree::git();
    tree.run_git(&["checkout", "--quiet", "-b", "main"]);
    tree.track("a.txt", "base\n")
        .commit(&format!("base\n\n{URL}1"));
    tree.run_git(&["checkout", "--quiet", "-b", "7-slug"]);
    tree.track("a.txt", "work\n").commit("work");
    amendments(&tree, &[(1, "*Amended 2026-11-30 (why):* what.")], &[])
        .assert_fails_with(&[&format!("{URL}1: [unlinked]")]);
}

#[test]
fn a_branch_named_for_no_ticket_needs_issue() {
    let tree = branch(&["work"]);
    tree.run_git(&["checkout", "--quiet", "-b", "retro-7"]);
    amendments(&tree, &[], &[]).assert_fails_with(&["named for no ticket", "--issue"]);
    amendments(
        &tree,
        &[(1, "*Amended 2026-11-30 (why):* what.")],
        &["--issue", "7"],
    )
    .assert_fails_with(&["#7's amendment"]);
}

#[test]
fn list_prints_each_amendment_url_to_link_before_any_branch_commit() {
    // No commit on the branch yet: the first one can link every URL `--list` prints.
    let tree = TempTree::git();
    tree.run_git(&["checkout", "--quiet", "-b", "main"]);
    tree.track("a.txt", "base\n").commit("base");
    tree.run_git(&["checkout", "--quiet", "-b", "7-slug"]);
    let comments = [
        (1, "*Amended 2026-11-30 (why):* what."),
        (2, "**Summary, #7** (PR #8)"),
        (3, "*Amended 2026-12-01 (heads-up from #5 (S3)):* do this."),
    ];
    let run = amendments(&tree, &comments, &["--list"]);
    run.assert_ok();
    let listed: Vec<String> = run.stdout().lines().map(str::to_owned).collect();
    assert_eq!(
        listed,
        [
            format!("{URL}1 (why)"),
            format!("{URL}3 (heads-up from #5 (S3))"),
        ]
    );
}
