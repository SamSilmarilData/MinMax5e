//! `wasm`: every library crate builds for the browser (ADR-0034, ADR-0042), and
//! `.cargo/config.toml`'s `+simd128` reaches wasm builds (ADR-0050).
//!
//! Checks every workspace crate but the native-only ones ([`NATIVE_ONLY`]) with
//! `cargo check --locked --target wasm32-unknown-unknown`, then a canary crate, in the
//! target directory, that compiles only if simd128 is enabled, for each wasm target.
//! Cargo's errors print as cargo writes them; the report names what failed.
//!
//! A library crate most often stops building for wasm32 through a new dependency, so
//! `check` runs this guard only when a staged change touches the build configuration, as
//! [`touches_build_configuration`] decides.

use std::ffi::OsString;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result};
use cargo_metadata::MetadataCommand;

use crate::Outcome;
use crate::report::{Check as _, Report};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "wasm";

/// The crates that run only natively: the CLI and this dev tool.
const NATIVE_ONLY: [&str; 2] = ["mm-cli", "xtask"];

/// The browser's target, which every other crate must build for.
const BROWSER_TARGET: &str = "wasm32-unknown-unknown";

/// The targets the simd128 canary compiles for.
const CANARY_TARGETS: [&str; 2] = [BROWSER_TARGET, "wasm32-wasip1"];

/// The checks `wasm` runs.
#[derive(Debug, Clone, Copy)]
enum Check {
    /// The library crates build for the browser.
    Browser,
    /// The canary sees simd128.
    Simd128,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::Browser => "browser",
            Check::Simd128 => "simd128",
        }
    }
}

const CANARY_MANIFEST: &str = "[package]\nname = \"wasm-canary\"\nversion = \"0.0.0\"\n\
    edition = \"2024\"\npublish = false\n\n[workspace]\n";

const CANARY_LIB: &str = "#![no_std]\n#[cfg(not(target_feature = \"simd128\"))]\n\
    compile_error!(\"simd128 is not enabled for wasm32: check .cargo/config.toml\");\n";

/// Whether a change to `path`, relative to the repository root, could stop a crate building
/// for wasm32: a manifest or lock file anywhere, the cargo config, or the pinned toolchain.
pub fn touches_build_configuration(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file == "Cargo.toml"
        || file == "Cargo.lock"
        || path.starts_with(".cargo/")
        || path == "rust-toolchain.toml"
}

/// Runs the guard on the workspace of `manifest_path`.
pub fn run(manifest_path: &Path) -> Result<Outcome> {
    let metadata = MetadataCommand::new()
        .manifest_path(manifest_path)
        .no_deps()
        .exec()
        .context("running cargo metadata")?;
    // Cargo reads its config from the directory it runs in, so run it at the root.
    let root = metadata.workspace_root.as_std_path();
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let mut report = Report::new(NAME);

    let browser: Vec<String> = metadata
        .workspace_packages()
        .iter()
        .map(|package| package.name.to_string())
        .filter(|name| !NATIVE_ONLY.contains(&name.as_str()))
        .collect();
    if !browser.is_empty() {
        let packages = browser.iter().map(|name| format!("--package={name}"));
        let mut args: Vec<OsString> = ["--locked", "--target", BROWSER_TARGET]
            .map(OsString::from)
            .into();
        args.extend(packages.map(OsString::from));
        if !cargo_check(&cargo, root, args)? {
            report.push(Check::Browser.problem(
                browser.join(", "),
                format!("do not all build for {BROWSER_TARGET}; cargo's errors are above"),
            ));
        }
    }

    let canary = metadata.target_directory.as_std_path().join("wasm-canary");
    std::fs::create_dir_all(canary.join("src")).context("creating the canary crate")?;
    std::fs::write(canary.join("Cargo.toml"), CANARY_MANIFEST)?;
    std::fs::write(canary.join("src/lib.rs"), CANARY_LIB)?;
    for target in CANARY_TARGETS {
        let args = [
            OsString::from("--manifest-path"),
            canary.join("Cargo.toml").into_os_string(),
            OsString::from("--target"),
            OsString::from(target),
        ];
        if !cargo_check(&cargo, root, args)? {
            report.push(Check::Simd128.problem(
                ".cargo/config.toml",
                format!("simd128 is not enabled for {target}"),
            ));
        }
    }

    Ok(report.finish(
        &format!(
            "{} crate(s) build for {BROWSER_TARGET}; simd128 reaches {}",
            browser.len(),
            CANARY_TARGETS.join(" and ")
        ),
        "Fix cargo's errors above: every crate but the native CLI and xtask must build for \
         the browser (ADR-0042), and `.cargo/config.toml` must enable simd128 for both wasm \
         targets.",
    ))
}

/// Runs `cargo check` with `args` at `root`, where cargo reads its config; whether it passed.
fn cargo_check(
    cargo: &OsString,
    root: &Path,
    args: impl IntoIterator<Item = OsString>,
) -> Result<bool> {
    let status = Command::new(cargo)
        .current_dir(root)
        .arg("check")
        .args(args)
        .status()
        .context("running cargo check")?;
    Ok(status.success())
}

#[cfg(test)]
mod tests {
    use super::touches_build_configuration;

    #[test]
    fn the_build_configuration_is_manifests_locks_cargo_config_and_the_toolchain() {
        for path in [
            "Cargo.toml",
            "Cargo.lock",
            "crates/mm-dice/Cargo.toml",
            ".cargo/config.toml",
            "rust-toolchain.toml",
        ] {
            assert!(touches_build_configuration(path), "{path}");
        }
        for path in [
            "crates/mm-dice/src/lib.rs",
            "docs/Cargo.toml.md",
            "crates/x/.cargo/config.toml",
            "crates/x/rust-toolchain.toml",
            "MyCargo.toml",
        ] {
            assert!(!touches_build_configuration(path), "{path}");
        }
    }
}
