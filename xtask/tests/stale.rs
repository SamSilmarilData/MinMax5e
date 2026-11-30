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
