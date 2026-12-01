//! `cargo xtask check` as a process against a seeded temporary workspace.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{MEMBER_FIELDS, TempTree, package_manifest, repo_root, xtask};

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
    tree.track(
        "docs/adr/README.md",
        "| ADR | Title | Status | Decision |\n|---|---|---|---|\n| [0001](0001-dice.md) | Dice | accepted | Dice. |\n",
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

/// The `xtask` guards the README's guard table marks as run by `check`, in its order.
fn readme_check_guards() -> Vec<String> {
    let readme = std::fs::read_to_string(repo_root().join("README.md")).unwrap();
    readme
        .lines()
        .filter_map(|line| {
            let mut cells = line.split('|').map(str::trim).skip(1);
            let name = cells
                .next()?
                .strip_prefix("`cargo xtask ")?
                .strip_suffix('`')?;
            cells.next()?.starts_with("check").then(|| name.to_owned())
        })
        .collect()
}

#[test]
fn a_clean_workspace_passes_every_fast_guard_in_the_readme_order() {
    let tree = workspace();
    let run = check(&tree);
    run.assert_ok();
    let out = run.stdout();
    let reported: Vec<&str> = out
        .lines()
        .filter_map(|line| line.split_once(':').map(|(name, _)| name))
        .filter(|name| *name != "check")
        .collect();
    let expected = readme_check_guards();
    assert!(expected.len() >= 6, "{expected:?}");
    assert_eq!(reported, expected, "\n{out}");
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

#[test]
fn an_unstaged_change_to_a_tracked_file_is_named_as_unchecked() {
    // #103's first `check` ran before `git add`, and passed on what HEAD held.
    let tree = workspace();
    let wide = format!("//! {}\n", ["word"; 30].join(" "));
    tree.write("crates/mm-dice/src/lib.rs", wide);
    let run = check(&tree);
    run.assert_ok();
    assert!(
        run.stdout().contains(
            "check: 1 tracked file(s) have unstaged changes, which the guards do not read: \
             crates/mm-dice/src/lib.rs"
        ),
        "{}",
        run.stdout()
    );
}

#[test]
fn with_every_change_staged_no_file_is_named_as_unchecked() {
    let tree = workspace();
    tree.track("crates/mm-dice/src/lib.rs", "//! Dice, rolled.\n");
    let run = check(&tree);
    run.assert_ok();
    assert!(!run.stdout().contains("unstaged"), "{}", run.stdout());
}
