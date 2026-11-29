//! The fixtures README indexes the fixture tree (#69).
//!
//! `crates/mm-testkit/fixtures/README.md` names, in backticks, every directory directly
//! under `fixtures/` and every entry under `malformed/`, `builds/` and `test-only/`, as
//! its opening paragraph promises. A `.ron` entry is named by its stem, a directory with
//! or without a trailing `/`. The test matches names, not paths: the `pack/` under
//! `test-only/` and the top-level one are the same name.
//!
//! The other way round, every backticked fixture name or feature id must name something
//! that exists. A fixture name is a lowercase kebab-case token, one word or more
//! (`unencoded`, `warrior-1`, `pack/`); a feature id is a Ruling id (`R-TST-HEW-BONUS`).
//! Each must be a file stem or directory name under `fixtures/`, or a part of a Content
//! ID in a fixture file: its prefix, kind, slug or source (`2024`, `feat`,
//! `test-heavy-hitter`, `tst`). A workspace member's name (`mm-import`, built yet or not,
//! and `xtask`) is not a fixture name. Other backticked text, such as commands, paths
//! and markers, is prose.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{TempTree, repo_root, walk};

/// The directories whose entries the README must name, besides `fixtures/` itself.
const INDEXED: [&str; 3] = ["malformed", "builds", "test-only"];

/// `path`'s name as the README writes it: a file's stem, a directory's name.
fn indexed_name(path: &Path) -> String {
    let name = if path.is_dir() {
        path.file_name()
    } else {
        path.file_stem()
    };
    name.unwrap().to_str().unwrap().to_owned()
}

/// The names of `dir`'s directories and `.ron` files, as the README writes them.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir() || path.extension().is_some_and(|e| e == "ron"))
        .map(|path| indexed_name(&path))
        .collect();
    names.sort();
    names
}

/// Every backticked span in `readme`.
fn backticked(readme: &str) -> BTreeSet<String> {
    let span = regex::Regex::new("`([^`]+)`").unwrap();
    span.captures_iter(readme)
        .map(|c| c[1].to_owned())
        .collect()
}

/// What a backticked token must name, if it is a fixture name or feature id.
fn fixture_reference(token: &str) -> Option<&str> {
    let kebab = regex::Regex::new("^[a-z0-9]+(-[a-z0-9]+)*/?$").unwrap();
    let ruling = regex::Regex::new("^R-[A-Z0-9]+(-[A-Z0-9]+)+$").unwrap();
    let workspace_member = token.starts_with("mm-") || token == "xtask";
    ((kebab.is_match(token) && !workspace_member) || ruling.is_match(token))
        .then(|| token.trim_end_matches('/'))
}

/// Every name a backticked fixture name or feature id may refer to.
fn known_names(fixtures: &Path) -> BTreeSet<String> {
    let content_id =
        regex::Regex::new(r#""([a-z0-9]+):([a-z-]+)/([a-z0-9-]+)\|([a-z0-9]+)""#).unwrap();
    let mut known = BTreeSet::new();
    for path in walk(fixtures) {
        known.insert(indexed_name(&path));
        if path.extension().is_some_and(|e| e == "ron") {
            let text = std::fs::read_to_string(&path).unwrap();
            for parts in content_id.captures_iter(&text) {
                known.extend((1..=4).map(|part| parts[part].to_owned()));
            }
        }
    }
    known
}

/// What the README at `fixtures/README.md` gets wrong about the tree, one line each.
fn index_problems(fixtures: &Path) -> Vec<String> {
    let readme = std::fs::read_to_string(fixtures.join("README.md")).unwrap();
    let spans = backticked(&readme);
    let named: BTreeSet<&str> = spans.iter().map(|s| s.trim_end_matches('/')).collect();
    let mut problems = Vec::new();

    let mut must_name: Vec<(String, String)> = entries(fixtures)
        .into_iter()
        .map(|name| (format!("{name}/"), name))
        .collect();
    for dir in INDEXED {
        if fixtures.join(dir).is_dir() {
            must_name.extend(
                entries(&fixtures.join(dir))
                    .into_iter()
                    .map(|name| (format!("{dir}/{name}"), name)),
            );
        }
    }
    for (path, name) in must_name {
        if !named.contains(name.as_str()) {
            problems.push(format!("unlisted: {path} is not named in backticks"));
        }
    }

    let known = known_names(fixtures);
    for name in spans.iter().filter_map(|token| fixture_reference(token)) {
        if !known.contains(name) {
            problems.push(format!("stale: `{name}` names nothing under fixtures/"));
        }
    }
    problems
}

/// A fixture tree with every indexed kind of entry, and a README naming `readme_names`.
fn tree(readme_names: &str) -> TempTree {
    let tree = TempTree::new();
    tree.write(
        "fixtures/README.md",
        format!("# Fixtures\n\n{readme_names}\n"),
    )
    .write(
        "fixtures/pack/encodings/test-heavy-hitter.ron",
        "Feat((feat: \"2024:feat/test-heavy-hitter|tst\"))",
    )
    .write("fixtures/pack/rulings/R-TST-HEW-BONUS.ron", "()")
    .write("fixtures/builds/warrior-1.ron", "Build()")
    .write("fixtures/malformed/unencoded/records/r.ron", "[]")
    .write("fixtures/test-only/builds/striker-1.ron", "Build()");
    tree
}

const ALL_NAMED: &str = "`pack/`, `builds/`, `malformed/`, `test-only/`, `warrior-1`, \
                         `unencoded`, `striker-1`";

fn problems(tree: &TempTree) -> Vec<String> {
    index_problems(&tree.path().join("fixtures"))
}

#[test]
fn a_readme_naming_every_indexed_entry_passes() {
    assert_eq!(problems(&tree(ALL_NAMED)), Vec::<String>::new());
}

#[test]
fn an_unlisted_top_level_directory_fails() {
    let tree = tree(ALL_NAMED);
    tree.write("fixtures/ruling-sets/hew-with-pb.ron", "()");
    assert_eq!(
        problems(&tree),
        ["unlisted: ruling-sets/ is not named in backticks"]
    );
}

#[test]
fn issue_18s_missing_build_fails() {
    let tree = tree(&ALL_NAMED.replace("`warrior-1`, ", ""));
    assert_eq!(
        problems(&tree),
        ["unlisted: builds/warrior-1 is not named in backticks"]
    );
}

#[test]
fn an_unlisted_malformed_pack_fails() {
    let tree = tree(ALL_NAMED);
    tree.write("fixtures/malformed/missing-citation/encodings/e.ron", "()");
    assert_eq!(
        problems(&tree),
        ["unlisted: malformed/missing-citation is not named in backticks"]
    );
}

#[test]
fn an_unlisted_test_only_entry_fails() {
    let tree = tree(ALL_NAMED);
    tree.write("fixtures/test-only/ruling-sets/r.ron", "()");
    assert_eq!(
        problems(&tree),
        ["unlisted: test-only/ruling-sets is not named in backticks"]
    );
}

#[test]
fn issue_22s_feature_that_does_not_exist_fails() {
    let tree = tree(&format!("{ALL_NAMED}, the `test-smite` feature"));
    assert_eq!(
        problems(&tree),
        ["stale: `test-smite` names nothing under fixtures/"]
    );
}

#[test]
fn a_one_word_name_left_after_its_directory_went_fails() {
    let tree = tree(&format!("{ALL_NAMED}, `unhashed`"));
    assert_eq!(
        problems(&tree),
        ["stale: `unhashed` names nothing under fixtures/"]
    );
}

#[test]
fn a_ruling_id_that_does_not_exist_fails() {
    let tree = tree(&format!("{ALL_NAMED}, `R-TST-HEW-BONUS` and `R-TST-GONE`"));
    assert_eq!(
        problems(&tree),
        ["stale: `R-TST-GONE` names nothing under fixtures/"]
    );
}

#[test]
fn content_id_parts_workspace_members_and_prose_pass() {
    let tree = tree(&format!(
        "{ALL_NAMED}, `test-heavy-hitter`, `feat`, `xtask`, `mm-cli`, `mm-import`, `mm-cli validate-packs`, `tst`, \
         `2024`, `TestRules`, `// fixture: synthetic`"
    ));
    assert_eq!(problems(&tree), Vec::<String>::new());
}

#[test]
fn the_fixtures_readme_indexes_the_fixture_tree() {
    let problems = index_problems(&repo_root().join("crates/mm-testkit/fixtures"));
    assert!(
        problems.is_empty(),
        "crates/mm-testkit/fixtures/README.md is out of step with the tree:\n{}",
        problems.join("\n")
    );
}
