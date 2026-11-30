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

/// CI's clippy command, after `cargo`, up to its lint flags. A test holds it to `ci.yml`.
const CLIPPY: [&str; 4] = ["clippy", "--workspace", "--all-targets", "--locked"];

/// CI's lint flags, after `--`.
const LINTS: [&str; 2] = ["-D", "warnings"];

/// Runs clippy for [`CI_TARGET`] on the workspace at `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let status = Command::new("cargo")
        .args(CLIPPY)
        .args(["--target", CI_TARGET, "--"])
        .args(LINTS)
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

#[cfg(test)]
mod tests {
    use super::{CLIPPY, LINTS};

    #[test]
    fn the_clippy_command_is_the_one_ci_runs() {
        let ci =
            std::fs::read_to_string(crate::repo_root().join(".github/workflows/ci.yml")).unwrap();
        let run = format!("run: cargo {} -- {}", CLIPPY.join(" "), LINTS.join(" "));
        assert!(
            ci.lines()
                .any(|line| line.trim_start_matches([' ', '-']) == run),
            "ci.yml has no `{run}`: keep `lint`'s clippy command and CI's in step"
        );
    }
}
