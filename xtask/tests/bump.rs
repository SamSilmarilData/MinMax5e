//! `cargo xtask bump` as a process: a lockfile rewritten from a tagged folder in
//! `5etools-src`'s layout, here a git repository holding the synthetic `v1` corpus.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::path::Path;
use std::process::Command;

use common::{TempTree, repo_root, walk, xtask};

/// A git repository holding the synthetic `v1` corpus, committed and tagged `tag`.
fn tagged_corpus(tag: &str) -> TempTree {
    let v1 = repo_root().join("crates/mm-testkit/fixtures/corpus/v1");
    let tree = TempTree::git();
    for path in walk(&v1).into_iter().filter(|p| p.is_file()) {
        let relative = path.strip_prefix(&v1).unwrap().to_str().unwrap();
        tree.track(relative, std::fs::read(&path).unwrap());
    }
    tree.commit("v1");
    tree.run_git(&["tag", tag]);
    tree
}

fn head(tree: &Path) -> String {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(tree)
        .output()
        .unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

#[test]
fn bump_rewrites_the_lock_with_the_tag_its_commit_and_each_corpus_file() {
    let corpus = tagged_corpus("v9.9.9");
    let out = TempTree::new();
    out.write("upstream.lock.toml", "tag = \"v0.0.1\"\n");
    let lock = out.path().join("upstream.lock.toml");

    xtask(&[
        "bump",
        "v9.9.9",
        "--from",
        corpus.path().to_str().unwrap(),
        "--lock",
        lock.to_str().unwrap(),
    ])
    .assert_ok();

    let text = std::fs::read_to_string(&lock).unwrap();
    assert!(text.contains("tag = \"v9.9.9\"\n"), "{text}");
    let commit = format!("commit = \"{}\"\n", head(corpus.path()));
    assert!(text.contains(&commit), "{commit} in\n{text}");
    assert_eq!(text.matches("[[file]]").count(), 9, "{text}");
    for path in [
        "data/class/class-test-warrior.json",
        "data/spells/spells-tst.json",
        "data/feats.json",
        "data/items-base.json",
    ] {
        assert!(
            text.contains(&format!("path = \"{path}\"")),
            "{path}: {text}"
        );
    }
}

#[test]
fn bump_to_a_tag_the_folder_lacks_fails_naming_it_and_keeps_the_lock() {
    let corpus = tagged_corpus("v9.9.9");
    let out = TempTree::new();
    out.write("upstream.lock.toml", "tag = \"v0.0.1\"\n");
    let lock = out.path().join("upstream.lock.toml");

    xtask(&[
        "bump",
        "v9.9.10",
        "--from",
        corpus.path().to_str().unwrap(),
        "--lock",
        lock.to_str().unwrap(),
    ])
    .assert_fails_with(&["v9.9.10"]);
    assert_eq!(
        std::fs::read_to_string(&lock).unwrap(),
        "tag = \"v0.0.1\"\n"
    );
}

#[test]
fn bump_refuses_a_checkout_of_another_commit_than_the_tag() {
    let corpus = tagged_corpus("v9.9.9");
    corpus.track("data/feats.json", "{}\n");
    corpus.commit("after the tag");
    let out = TempTree::new();
    let lock = out.path().join("upstream.lock.toml");

    xtask(&[
        "bump",
        "v9.9.9",
        "--from",
        corpus.path().to_str().unwrap(),
        "--lock",
        lock.to_str().unwrap(),
    ])
    .assert_fails_with(&["not v9.9.9", "check out v9.9.9"]);
    assert!(!lock.exists());
}
