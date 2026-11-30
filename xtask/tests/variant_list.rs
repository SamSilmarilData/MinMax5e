//! `cargo xtask variant-list` as a process against seeded temporary git trees.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

const TAPE: &str = "crates/mm-engine/src/tape.rs";
const ADR: &str = "docs/adr/0047-kit-shapes-and-traced-tapes.md";

/// `NodeKind` with `variants`, as `tape.rs` might define it.
fn node_kind(variants: &str) -> String {
    format!("//! Tape.\n\npub enum NodeKind {{\n{variants}\n}}\n")
}

const BEFORE: &str = "    Leaf,\n    Chance { row: u8 },\n    Decide,\n    Save,";
const AFTER: &str = "    Leaf,\n    Boundary(u8),\n    Chance { row: u8 },\n    Decide,\n    Save,";

/// ADR-0047's line 17 as it read before #95 amended it.
const OLD_LIST: &str = "- a post-order DAG of `Chance`, `Decide`, `Save` and `Leaf` nodes;";

/// A tree with `NodeKind` before `Boundary` and an ADR naming its variants, committed.
fn seeded(adr_line: &str) -> TempTree {
    let tree = TempTree::git();
    tree.track(TAPE, node_kind(BEFORE));
    tree.track(ADR, format!("# Kit shapes\n\nA Tape is\n\n{adr_line}\n"));
    tree.commit("seed");
    tree
}

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&["variant-list", "--root", tree.path().to_str().unwrap()])
}

#[test]
fn a_staged_variant_fails_on_a_doc_line_listing_the_others_without_it() {
    let tree = seeded(OLD_LIST);
    tree.track(TAPE, node_kind(AFTER));
    check(&tree).assert_fails_with(&[&format!("{ADR}:5"), "`NodeKind`", "`Boundary`"]);
}

#[test]
fn the_line_passes_once_it_names_the_new_variant_too() {
    let tree = seeded(OLD_LIST);
    tree.track(TAPE, node_kind(AFTER));
    tree.track(
        ADR,
        "# Kit shapes\n\nA Tape is\n\n- a DAG of `Chance`, `Decide`, `Save`, `Boundary` and `Leaf` nodes;\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn a_line_naming_one_other_variant_or_the_names_unquoted_passes() {
    let tree = seeded("A `Chance` node rolls. Chance, Decide and Save are words here.");
    tree.track(TAPE, node_kind(AFTER));
    check(&tree).assert_ok();
}

#[test]
fn nothing_staged_or_an_unchanged_enum_passes() {
    let tree = seeded(OLD_LIST);
    check(&tree).assert_ok();
    tree.track(TAPE, format!("{}\npub struct Tape;\n", node_kind(BEFORE)));
    check(&tree).assert_ok();
}

#[test]
fn a_new_variant_of_a_private_enum_or_in_an_untracked_doc_passes() {
    let tree = TempTree::git();
    let private = |v: &str| format!("enum NodeKind {{\n{v}\n}}\n");
    tree.track(TAPE, private(BEFORE));
    tree.track(ADR, format!("{OLD_LIST}\n"));
    tree.commit("seed");
    tree.track(TAPE, private(AFTER));
    check(&tree).assert_ok();

    let tree = seeded("Tape notes.");
    tree.write("docs/notes.md", format!("{OLD_LIST}\n"));
    tree.track("crates/mm-engine/notes.md", format!("{OLD_LIST}\n"));
    tree.track(TAPE, node_kind(AFTER));
    check(&tree).assert_ok();
}

#[test]
fn the_readme_and_glossary_and_qualified_names_are_read() {
    let tree = seeded("Tape notes.");
    tree.track(
        "README.md",
        "Nodes: `NodeKind::Chance`, `NodeKind::Save`.\n",
    );
    tree.track("GLOSSARY.md", "**Node**: a `Decide` or `Leaf`.\n");
    tree.track(TAPE, node_kind(AFTER));
    check(&tree).assert_fails_with(&["README.md:1", "GLOSSARY.md:1"]);
}

#[test]
fn a_tree_without_a_commit_passes() {
    let tree = TempTree::git();
    tree.track(TAPE, node_kind(AFTER));
    tree.track(ADR, format!("{OLD_LIST}\n"));
    check(&tree).assert_ok();
}
