//! `cargo xtask stale` as a process against seeded temporary git trees.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

fn stale(tree: &TempTree, phrases: &[&str]) -> common::XtaskRun {
    let root = tree.path().to_str().unwrap();
    let mut args = vec!["stale", "--root", root];
    args.extend_from_slice(phrases);
    xtask(&args)
}

#[test]
fn a_phrase_found_nowhere_passes() {
    let tree = TempTree::git();
    tree.track("a.rs", "/// Nova and Sustained E and SD.\nfn a() {}\n");
    stale(&tree, &["Nova E and SD"]).assert_ok();
}

#[test]
fn a_phrase_on_one_line_is_found_at_that_line() {
    let tree = TempTree::git();
    tree.track("docs/a.md", "intro\n\nThe Tape gives Nova E and SD only.\n");
    stale(&tree, &["Nova E and SD"]).assert_fails_with(&[
        "docs/a.md:3",
        "[stale]",
        "Nova E and SD",
    ]);
}

#[test]
fn a_phrase_wrapped_across_comment_lines_is_found_at_its_first_line() {
    // The `--engine` doc of #92's round 3: the phrase broke after "Nova E".
    for marker in ["//", "///", "//!"] {
        let tree = TempTree::git();
        tree.track(
            "src/main.rs",
            format!(
                "fn a() {{}}\n    {marker} the interpreter, or the plain Tape (Nova E\n    {marker} and SD only; the rest falls back.\n"
            ),
        );
        stale(&tree, &["Nova E and SD"]).assert_fails_with(&["src/main.rs:2", "[stale]"]);
    }
}

#[test]
fn a_phrase_wrapped_in_prose_is_found_and_spacing_does_not_matter() {
    let tree = TempTree::git();
    tree.track(
        "GLOSSARY.md",
        "the Kit Shape holds the\nRulings   it reads\n",
    );
    stale(&tree, &["holds the Rulings it reads"]).assert_fails_with(&["GLOSSARY.md:1"]);
}

#[test]
fn a_phrase_inside_a_longer_word_is_found_and_names_that_word() {
    // #102's search for the old `Merge::incumbent` met the new `Merge::incumbents`: still
    // reported, since a plural can be stale too, but with the word it sits in.
    let tree = TempTree::git();
    tree.track(
        "a.rs",
        "fn a() {
    run(Merge::incumbents);
    Merge::incumbent();
}
",
    );
    let run = stale(&tree, &["Merge::incumbent"]);
    run.assert_fails_with(&[
        "a.rs:2: [stale] \"Merge::incumbent\" within \"Merge::incumbents\": run(Merge::incumbents);",
        "a.rs:3: [stale] \"Merge::incumbent\": Merge::incumbent();",
    ]);
}

#[test]
fn only_an_end_of_the_phrase_that_is_a_word_character_is_widened() {
    // `bound(` ends in `(`, so `bound(kit` is the phrase itself; `cumbent` starts mid-word.
    let tree = TempTree::git();
    tree.track(
        "a.rs",
        "x = bound(kit);
y = incumbent;
",
    );
    stale(&tree, &["bound(", "cumbent"]).assert_fails_with(&[
        "a.rs:1: [stale] \"bound(\": x = bound(kit);",
        "a.rs:2: [stale] \"cumbent\" within \"incumbent\": y = incumbent;",
    ]);
}

#[test]
fn every_phrase_is_searched_for() {
    let tree = TempTree::git();
    tree.track("a.md", "one root\n");
    tree.track("b.md", "only Nova\n");
    stale(&tree, &["one root", "only Nova"]).assert_fails_with(&["a.md:1", "b.md:1"]);
}

#[test]
fn files_that_are_not_text_are_skipped() {
    let tree = TempTree::git();
    tree.track("a.bin", b"one \xff root".as_slice());
    tree.track("b.bin", b"one root\0".as_slice());
    stale(&tree, &["one root"]).assert_ok();
}

#[test]
fn a_tracked_file_is_read_as_it_stands_in_the_working_tree_staged_or_not() {
    // #94: right after an edit, the search reported text the edit had already changed.
    let tree = TempTree::git();
    tree.track("a.rs", "/// Only `reduced: false` is supported.\n");
    tree.write("a.rs", "/// The reduced Tape is supported.\n");
    stale(&tree, &["reduced: false"]).assert_ok();
    stale(&tree, &["reduced Tape"]).assert_fails_with(&["a.rs:1"]);
}

#[test]
fn a_tracked_file_deleted_from_the_working_tree_is_skipped() {
    let tree = TempTree::git();
    tree.track("a.md", "one root\n");
    std::fs::remove_file(tree.path().join("a.md")).unwrap();
    stale(&tree, &["one root"]).assert_ok();
}

#[test]
fn an_untracked_file_is_not_searched() {
    let tree = TempTree::git();
    tree.track("a.md", "nothing\n");
    tree.write("b.md", "one root\n");
    stale(&tree, &["one root"]).assert_ok();
}

/// Open issues as `gh issue list --json number,body,comments` gives them, written into `tree`
/// as `issues.json` and searched with `--issues-json`, in place of asking `gh`.
fn stale_with_issues(tree: &TempTree, issues: &str, phrases: &[&str]) -> common::XtaskRun {
    tree.write("issues.json", issues);
    let root = tree.path().to_str().unwrap();
    let json = tree.path().join("issues.json");
    let mut args = vec![
        "stale",
        "--root",
        root,
        "--issues-json",
        json.to_str().unwrap(),
    ];
    args.extend_from_slice(phrases);
    xtask(&args)
}

/// #92's heads-up on #95, which #94 made untrue, wrapped as a comment wraps it.
const ISSUES: &str = r###"[
  {"number": 95, "body": "## Current criteria\n\n- [ ] Turn Plan from PolicyRecord\n", "comments": [
    {"body": "*Amended:* `Tape::backward` now returns `Values`,\nindexed by `NodeIx`.", "url": "https://github.com/o/r/issues/95#issuecomment-1"}
  ]},
  {"number": 96, "body": "Replay every path\nof the Tape.", "comments": []}
]"###;

#[test]
fn with_issues_a_phrase_in_an_issue_comment_is_found_at_the_comment_and_its_line() {
    let tree = TempTree::git();
    tree.track("a.md", "nothing\n");
    stale_with_issues(&tree, ISSUES, &["returns `Values`, indexed by `NodeIx`"]).assert_fails_with(
        &[
            "https://github.com/o/r/issues/95#issuecomment-1:1",
            "[stale]",
        ],
    );
}

#[test]
fn with_issues_a_phrase_in_an_issue_body_is_found_at_the_issue_and_its_line() {
    let tree = TempTree::git();
    tree.track("a.md", "nothing\n");
    stale_with_issues(&tree, ISSUES, &["every path of the Tape"]).assert_fails_with(&["#96:1"]);
    stale_with_issues(&tree, ISSUES, &["Turn Plan"]).assert_fails_with(&["#95:3"]);
}

#[test]
fn with_issues_the_tracked_files_are_still_searched() {
    let tree = TempTree::git();
    tree.track("a.md", "one root\n");
    stale_with_issues(&tree, ISSUES, &["one root"]).assert_fails_with(&["a.md:1"]);
    stale_with_issues(&tree, ISSUES, &["nowhere at all"]).assert_ok();
}
