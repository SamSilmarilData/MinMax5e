//! `cargo xtask wasm` as a process against seeded temporary workspaces.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::process::Command;

use common::{MEMBER_FIELDS, TempTree, package_manifest, xtask};

/// What makes a crate fail to build for wasm32 only.
const NOT_FOR_WASM: &str =
    "#[cfg(target_arch = \"wasm32\")]\ncompile_error!(\"not for the browser\");\n";

/// The repository's simd128 flags, so the canary compiles.
const CARGO_CONFIG: &str = "[target.wasm32-unknown-unknown]\nrustflags = [\"-C\", \"target-feature=+simd128\"]\n\n[target.wasm32-wasip1]\nrustflags = [\"-C\", \"target-feature=+simd128\"]\n";

/// A workspace of library crates named `crates`, each with `src/lib.rs` from `lib`, a lock
/// file, and the repository's cargo config unless `simd128` is false.
fn workspace(crates: &[(&str, &str)], simd128: bool) -> TempTree {
    let tree = TempTree::new();
    let members: Vec<String> = crates
        .iter()
        .map(|(name, _)| format!("\"{name}\""))
        .collect();
    tree.write(
        "Cargo.toml",
        format!(
            "[workspace]\nresolver = \"3\"\nmembers = [{}]\n",
            members.join(", ")
        ),
    );
    for (name, lib) in crates {
        tree.write(
            &format!("{name}/Cargo.toml"),
            package_manifest(name, MEMBER_FIELDS),
        );
        tree.write(&format!("{name}/src/lib.rs"), lib);
    }
    if simd128 {
        tree.write(".cargo/config.toml", CARGO_CONFIG);
    }
    let status = Command::new(env!("CARGO"))
        .arg("generate-lockfile")
        .current_dir(tree.path())
        .status()
        .unwrap();
    assert!(status.success(), "cargo generate-lockfile failed");
    tree
}

fn check(tree: &TempTree) -> common::XtaskRun {
    let manifest = tree.path().join("Cargo.toml");
    xtask(&["wasm", "--manifest-path", manifest.to_str().unwrap()])
}

#[test]
fn library_crates_that_build_for_wasm32_pass() {
    let tree = workspace(&[("lib-a", ""), ("lib-b", "pub fn b() {}\n")], true);
    let run = check(&tree);
    run.assert_ok();
    assert!(run.stdout().contains("2 crate(s)"), "{}", run.stdout());
}

#[test]
fn a_library_crate_that_does_not_build_for_wasm32_fails() {
    let tree = workspace(&[("lib-a", ""), ("lib-b", NOT_FOR_WASM)], true);
    let run = check(&tree);
    run.assert_fails_with(&["[browser]", "not for the browser"]);
}

#[test]
fn the_native_cli_and_xtask_are_not_built_for_wasm32() {
    let tree = workspace(
        &[
            ("lib-a", ""),
            ("mm-cli", NOT_FOR_WASM),
            ("xtask", NOT_FOR_WASM),
        ],
        true,
    );
    let run = check(&tree);
    run.assert_ok();
    assert!(run.stdout().contains("1 crate(s)"), "{}", run.stdout());
}

#[test]
fn without_simd128_in_the_cargo_config_the_canary_fails() {
    let tree = workspace(&[("lib-a", "")], false);
    check(&tree).assert_fails_with(&["[simd128]", "wasm32-unknown-unknown"]);
}
