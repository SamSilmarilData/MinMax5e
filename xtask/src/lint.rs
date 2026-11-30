//! `lint`: clippy as CI's lint job runs it, from any host (retro-129).
//!
//! CI lints on ubuntu, so `#[cfg]`-gated code differs from the owner's Mac: #129's
//! `STEPS`, read only by aarch64 macOS tests, was dead code on Linux, and host clippy
//! passed while CI's failed. `lint` runs `cargo clippy --workspace --all-targets --locked
//! --target` [`CI_TARGET`] `-- -D warnings`. Clippy only type-checks, so no Linux linker is
//! needed; `rust-toolchain.toml` lists the target, so rustup installs its standard library.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};

use crate::Outcome;

/// What this subcommand reports itself as.
pub const NAME: &str = "lint";

/// The target CI's `fmt and clippy` job builds for: `ubuntu-latest`'s.
const CI_TARGET: &str = "x86_64-unknown-linux-gnu";

/// Runs clippy for [`CI_TARGET`] on the workspace at `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let status = Command::new("cargo")
        .args(["clippy", "--workspace", "--all-targets", "--locked"])
        .args(["--target", CI_TARGET, "--", "-D", "warnings"])
        .current_dir(root)
        .status()
        .context("running cargo clippy")?;
    if status.success() {
        eprintln!("{NAME}: clippy is clean for {CI_TARGET}");
        Ok(Outcome::Clean)
    } else {
        eprintln!("{NAME}: clippy failed for {CI_TARGET}, as CI's lint job would");
        Ok(Outcome::Violations)
    }
}
