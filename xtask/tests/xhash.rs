//! `cargo xtask xhash` as a process (ADR-0050).
//!
//! The process tests build `mm-cli` twice and need `wasmtime` on PATH, so they are
//! `#[ignore]`d in the ordinary test run. CI's macOS test job runs them with `--ignored`.
//! The hashed-set test needs neither and runs everywhere.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use common::{repo_root, xtask};

/// The `native` and `wasm32-wasip1` hashes `xhash` printed, from its two summary lines.
fn hashes(stdout: &str) -> (String, String) {
    let hash_on = |label: &str| {
        stdout
            .lines()
            .find_map(|line| line.strip_prefix(label))
            .unwrap_or_else(|| panic!("no {label:?} line in:\n{stdout}"))
            .trim()
            .to_owned()
    };
    (hash_on("native "), hash_on("wasm32-wasip1 "))
}

#[test]
#[ignore = "builds mm-cli for two targets and needs wasmtime; CI's macOS test job runs it"]
fn native_and_wasm_hash_alike_and_xhash_passes() {
    let run = xtask(&["xhash"]);
    run.assert_ok();
    let (native, wasm) = hashes(&run.stdout());
    assert_eq!(native, wasm);
    assert_eq!(native.len(), 64, "a full BLAKE3 hash in hex: {native}");
}

#[test]
#[ignore = "builds mm-cli for two targets and needs wasmtime; CI's macOS test job runs it"]
fn a_mismatch_fails_with_exit_code_1_and_prints_both_hashes() {
    let run = xtask(&["xhash", "--mismatch"]);
    // 1 means the hashes differ; 2 would mean xhash itself could not run.
    assert_eq!(
        run.0.status.code(),
        Some(1),
        "stdout:\n{}\nstderr:\n{}",
        run.stdout(),
        run.stderr()
    );
    let (native, wasm) = hashes(&run.stdout());
    assert_ne!(native, wasm);
    run.assert_fails_with(&["[target-mismatch]", "builds/warrior-1.ron"]);
}

/// `xtask/xhash.toml`'s Build paths, hashed and exempt.
#[derive(serde::Deserialize)]
struct HashedSet {
    build: Vec<HashedBuild>,
    #[serde(default)]
    exempt: Vec<Exempt>,
}

#[derive(serde::Deserialize)]
struct HashedBuild {
    path: String,
}

#[derive(serde::Deserialize)]
struct Exempt {
    path: String,
    reason: String,
}

const FIXTURES: &str = "crates/mm-testkit/fixtures";

/// Every `.ron` file in a `builds/` directory under `dir`, relative to `root`.
fn builds_under(root: &Path, dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(builds_under(root, &path));
        } else if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("ron"))
            && dir.file_name().is_some_and(|name| name == "builds")
        {
            let rel = path.strip_prefix(root).unwrap();
            found.push(rel.to_str().unwrap().replace('\\', "/"));
        }
    }
    found
}

#[test]
fn every_fixture_build_is_in_the_hashed_set() {
    let root = repo_root();
    let on_disk: BTreeSet<String> = builds_under(&root, &root.join(FIXTURES))
        .into_iter()
        .collect();
    let set: HashedSet =
        toml::from_str(&std::fs::read_to_string(root.join("xtask/xhash.toml")).unwrap()).unwrap();
    let unreasoned: Vec<_> = set
        .exempt
        .iter()
        .filter(|exempt| exempt.reason.trim().is_empty())
        .map(|exempt| exempt.path.clone())
        .collect();
    let listed: BTreeSet<String> = set
        .build
        .into_iter()
        .map(|build| build.path)
        .chain(set.exempt.into_iter().map(|exempt| exempt.path))
        .collect();

    let missing: Vec<_> = on_disk.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&on_disk).collect();
    assert!(
        missing.is_empty() && stale.is_empty() && unreasoned.is_empty(),
        "xtask/xhash.toml must list every Build under {FIXTURES}, as a [[build]] or an \
         [[exempt]] with a reason (ADR-0050).\n\
         Add an entry for: {missing:?}\nRemove the entry for: {stale:?}\n\
         Give a reason for: {unreasoned:?}"
    );
}
