//! `cargo xtask lint` as a process against throwaway workspaces: clippy for CI's Linux
//! target catches what host clippy on the Mac cannot, and rustdoc's link check catches a
//! doc link that resolves to nothing or reaches a private item.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::process::Command;

use common::{MEMBER_FIELDS, TempTree, package_manifest, xtask};

/// A workspace of one library crate, `lib-a`, whose `src/lib.rs` is `lib`, with a lock file.
fn workspace(lib: &str) -> TempTree {
    let tree = TempTree::new();
    tree.write(
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"lib-a\"]\n",
    );
    tree.write("lib-a/Cargo.toml", package_manifest("lib-a", MEMBER_FIELDS));
    tree.write("lib-a/src/lib.rs", lib);
    let status = Command::new(env!("CARGO"))
        .arg("generate-lockfile")
        .current_dir(tree.path())
        .status()
        .unwrap();
    assert!(status.success(), "cargo generate-lockfile failed");
    tree
}

fn lint(tree: &TempTree) -> common::XtaskRun {
    xtask(&["lint", "--root", tree.path().to_str().unwrap()])
}

#[test]
fn a_constant_only_code_off_linux_reads_fails_as_in_ci() {
    // #129's `STEPS`: read only by code compiled out on Linux, so dead there.
    let tree = workspace(
        "const ONLY_OFF_LINUX: u8 = 1;\n\n\
         #[cfg(not(target_os = \"linux\"))]\n\
         pub fn read() -> u8 {\n    ONLY_OFF_LINUX\n}\n",
    );
    lint(&tree).assert_fails_with(&["ONLY_OFF_LINUX", "never used", "x86_64-unknown-linux-gnu"]);
}

#[test]
fn a_workspace_clean_on_linux_passes() {
    let tree = workspace("pub const SHARED: u8 = 1;\n");
    lint(&tree).assert_ok();
}

#[test]
fn a_doc_link_that_does_not_resolve_fails() {
    // #103's ``[`Exact`]`` in a module that did not import it.
    let tree = workspace("/// Like [`Missing`].\npub const SHARED: u8 = 1;\n");
    lint(&tree).assert_fails_with(&["Missing", "rustdoc"]);
}

#[test]
fn a_public_doc_linking_a_private_item_fails() {
    // #103's `QUALITY_FLOOR`, whose doc linked the private `diversify`.
    let tree =
        workspace("/// See [`hidden`].\npub fn shared() {\n    hidden();\n}\n\nfn hidden() {}\n");
    lint(&tree).assert_fails_with(&["hidden", "private", "rustdoc"]);
}
