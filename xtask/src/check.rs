//! `check`: the fast guards in one run, as the pre-commit hook needs them.
//!
//! Runs `cargo fmt --all --check`, then the guards in [`FAST_GUARDS`] in order, then `wasm`
//! when a staged change touches the build configuration
//! ([`wasm::touches_build_configuration`]). It stops at the first guard that fails or cannot
//! run, and names it. Clippy, the tests and `xhash` are too slow for a commit: they stay in
//! CI and `mac-gate`.
//!
//! The guards read what a commit would record, the index, as the pre-commit hook needs.
//! Run by hand before `git add`, they check HEAD's contents and pass: #103's first run
//! reported no new variant of a pub enum it had added. So `check` first names each tracked
//! file with unstaged changes, as a warning that leaves a partial commit free to go on.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::{
    Outcome, adr, comment_width, deps, git, glossary, leak, oracle_day, snapshot_header, tolerance,
    variant_list, wasm,
};

/// What this subcommand reports itself as.
const NAME: &str = "check";

/// The formatting step's name in a failure report.
const FMT: &str = "fmt";

/// A guard `check` runs on the repository at a root.
type Guard = fn(&Path) -> Result<Outcome>;

/// The guards that always run after formatting, in order: cheapest and likeliest to fail
/// first.
const FAST_GUARDS: [(&str, Guard); 9] = [
    (leak::NAME, leak::run),
    (comment_width::NAME, comment_width::run),
    (snapshot_header::NAME, snapshot_header::run),
    (variant_list::NAME, variant_list::run),
    (glossary::NAME, glossary::run),
    (tolerance::NAME, tolerance::run),
    (oracle_day::NAME, oracle_day::run),
    (adr::NAME, |root| adr::run(root, "main")),
    (deps::NAME, |root| deps::run(&root.join("Cargo.toml"))),
];

/// Runs the fast guards on the repository at `root`, stopping at the first failure.
pub fn run(root: &Path) -> Result<Outcome> {
    let unstaged = git::unstaged_paths(root)?;
    if !unstaged.is_empty() {
        println!(
            "{NAME}: {} tracked file(s) have unstaged changes, which the guards do not read: {}",
            unstaged.len(),
            unstaged.join(", ")
        );
    }
    if !fmt(root)? {
        return Ok(failed(FMT));
    }
    for (name, guard) in FAST_GUARDS {
        if step(name, guard(root))? == Outcome::Violations {
            return Ok(failed(name));
        }
    }
    let staged = git::staged_paths(root)?;
    if staged
        .iter()
        .any(|path| wasm::touches_build_configuration(path))
    {
        if step(wasm::NAME, wasm::run(&root.join("Cargo.toml")))? == Outcome::Violations {
            return Ok(failed(wasm::NAME));
        }
    } else {
        println!(
            "{}: skipped, no staged change to the build configuration",
            wasm::NAME
        );
    }
    println!("{NAME}: every fast guard passed");
    Ok(Outcome::Clean)
}

/// A guard's result, with an error naming the guard that could not run.
fn step(name: &str, result: Result<Outcome>) -> Result<Outcome> {
    result.with_context(|| format!("{NAME}: {name} could not run"))
}

/// Reports that the guard `name` failed, and returns the outcome.
fn failed(name: &str) -> Outcome {
    println!("{NAME}: {name} failed; the guards after it did not run");
    Outcome::Violations
}

/// Runs `cargo fmt --all --check` at `root`; whether the code is formatted.
fn fmt(root: &Path) -> Result<bool> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .current_dir(root)
        .args(["fmt", "--all", "--check"])
        .status()
        .with_context(|| format!("{NAME}: running cargo fmt"))?;
    Ok(status.success())
}
