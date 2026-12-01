//! `lint`: clippy and rustdoc's link check as CI's lint job runs them, from any host
//! (retro-129, retro-103).
//!
//! CI lints on ubuntu, so `#[cfg]`-gated code differs from the owner's Mac: #129's
//! `STEPS`, read only by aarch64 macOS tests, was dead code on Linux, and host clippy
//! passed while CI's failed. `lint` runs `cargo clippy --workspace --all-targets --locked
//! --target` [`CI_TARGET`] `-- -D warnings`. Clippy only type-checks, so no Linux linker is
//! needed; `rust-toolchain.toml` lists the target, so rustup installs its standard library.
//!
//! Then `cargo doc --workspace --no-deps --locked --target` [`CI_TARGET`], with
//! [`RUSTDOC_LINTS`] in `RUSTDOCFLAGS`: a doc link that resolves to nothing, or from a
//! public doc to a private item, fails. #103 reached review with one of each, and `main`
//! carried two in `mm-solver`'s `lattice.rs`. Both steps run, so one run reports both.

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

/// CI's rustdoc command, after `cargo`. A test holds it to `ci.yml`.
const RUSTDOC: [&str; 5] = ["doc", "--workspace", "--no-deps", "--locked", "--quiet"];

/// The rustdoc lints CI denies, as `RUSTDOCFLAGS`.
const RUSTDOC_LINTS: &str =
    "-D rustdoc::broken_intra_doc_links -D rustdoc::private_intra_doc_links";

/// Runs clippy and then rustdoc's link check for [`CI_TARGET`] on the workspace at `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let clippy = Command::new("cargo")
        .args(CLIPPY)
        .args(["--target", CI_TARGET, "--"])
        .args(LINTS)
        .current_dir(root)
        .status()
        .context("running cargo clippy")?;
    if clippy.success() {
        eprintln!("{NAME}: clippy is clean for {CI_TARGET}");
    } else {
        eprintln!("{NAME}: clippy failed for {CI_TARGET}, as CI's lint job would");
    }
    let rustdoc = Command::new("cargo")
        .args(RUSTDOC)
        .args(["--target", CI_TARGET])
        .env("RUSTDOCFLAGS", RUSTDOC_LINTS)
        .current_dir(root)
        .status()
        .context("running cargo doc")?;
    if rustdoc.success() {
        eprintln!("{NAME}: rustdoc's doc links resolve for {CI_TARGET}");
    } else {
        eprintln!("{NAME}: rustdoc found doc links that do not resolve, as CI's lint job would");
    }
    Ok(if clippy.success() && rustdoc.success() {
        Outcome::Clean
    } else {
        Outcome::Violations
    })
}

#[cfg(test)]
mod tests {
    use super::{CLIPPY, LINTS, RUSTDOC, RUSTDOC_LINTS};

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

    #[test]
    fn the_rustdoc_command_is_the_one_ci_runs() {
        let ci =
            std::fs::read_to_string(crate::repo_root().join(".github/workflows/ci.yml")).unwrap();
        let run = format!("run: cargo {}", RUSTDOC.join(" "));
        let flags = format!("RUSTDOCFLAGS: {RUSTDOC_LINTS}");
        for line in [run, flags] {
            assert!(
                ci.lines().any(|l| l.trim_start_matches([' ', '-']) == line),
                "ci.yml has no `{line}`: keep `lint`'s rustdoc step and CI's in step"
            );
        }
    }
}
