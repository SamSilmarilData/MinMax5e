//! `cargo xtask check` as a process against a seeded temporary workspace.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{MEMBER_FIELDS, TempTree, package_manifest, xtask};

const GLOSSARY: &str = "# Glossary\n\n**Content ID**:\nAn identity.\n_Avoid_: content key\n";

/// A committed git workspace, on `main`, of one library crate that every fast guard passes.
fn workspace() -> TempTree {
    let tree = TempTree::git();
    tree.track(
        "Cargo.toml",
        "[workspace]\nresolver = \"3\"\nmembers = [\"crates/mm-dice\"]\n",
    );
    tree.track(
        "crates/mm-dice/Cargo.toml",
        package_manifest("mm-dice", MEMBER_FIELDS),
    );
    tree.track("crates/mm-dice/src/lib.rs", "//! Dice.\n");
    tree.track("GLOSSARY.md", GLOSSARY);
    tree.track(
        "docs/adr/0001-dice.md",
        "---\nstatus: accepted\n---\n\n# Dice\n",
    );
    let status = std::process::Command::new(env!("CARGO"))
        .arg("generate-lockfile")
        .current_dir(tree.path())
        .status()
        .unwrap();
    assert!(status.success(), "cargo generate-lockfile failed");
    tree.track(
        "Cargo.lock",
        std::fs::read(tree.path().join("Cargo.lock")).unwrap(),
    );
    tree.commit("seed");
    tree.run_git(&["branch", "--move", "--force", "main"]);
    tree
}

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&["check", "--root", tree.path().to_str().unwrap()])
}

#[test]
fn a_clean_workspace_passes_every_fast_guard() {
    let tree = workspace();
    let run = check(&tree);
    run.assert_ok();
    let out = run.stdout();
    for guard in [
        "leak-scan:",
        "comment-width:",
        "glossary:",
        "adr-check:",
        "deps:",
    ] {
        assert!(out.contains(guard), "no {guard} line\n{out}");
    }
}

#[test]
fn unformatted_code_stops_at_fmt() {
    let tree = workspace();
    tree.track(
        "crates/mm-dice/src/lib.rs",
        "//! Dice.\npub fn  roll( ) {}\n",
    );
    let run = check(&tree);
    run.assert_fails_with(&["check: fmt failed"]);
    assert!(!run.stdout().contains("leak-scan:"), "{}", run.stdout());
}

#[test]
fn a_failing_guard_stops_the_run_and_is_named() {
    let tree = workspace();
    let wide = format!("//! {}\n", ["word"; 30].join(" "));
    tree.track("crates/mm-dice/src/lib.rs", wide);
    let run = check(&tree);
    run.assert_fails_with(&["[width]", "check: comment-width failed"]);
    assert!(!run.stdout().contains("glossary:"), "{}", run.stdout());
}

#[test]
fn wasm_is_skipped_when_no_staged_change_touches_the_build_configuration() {
    let tree = workspace();
    tree.track("crates/mm-dice/src/lib.rs", "//! Dice, rolled.\n");
    let run = check(&tree);
    run.assert_ok();
    assert!(run.stdout().contains("wasm: skipped"), "{}", run.stdout());
}

#[test]
fn a_staged_manifest_change_runs_wasm() {
    let tree = workspace();
    tree.write(
        ".cargo/config.toml",
        "[target.wasm32-unknown-unknown]\nrustflags = [\"-C\", \"target-feature=+simd128\"]\n\n\
         [target.wasm32-wasip1]\nrustflags = [\"-C\", \"target-feature=+simd128\"]\n",
    );
    tree.track(
        "crates/mm-dice/Cargo.toml",
        package_manifest(
            "mm-dice",
            &format!("{MEMBER_FIELDS}description = \"Dice.\"\n"),
        ),
    );
    let run = check(&tree);
    run.assert_ok();
    assert!(
        run.stdout().contains("1 crate(s) build for"),
        "{}",
        run.stdout()
    );
}
