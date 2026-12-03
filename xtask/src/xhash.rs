//! `xhash`: the cross-target result hash (ADR-0050).
//!
//! Builds `mm-testkit`'s `xhash-jobs` in release for the host and for `wasm32-wasip1`,
//! runs every entry of the fixed solve job set (`xtask/xhash.toml`) with each, and hashes
//! the results. The WebAssembly build runs under wasmtime, which must be on PATH.
//!
//! The set holds two kinds of entry, each run as `xhash-jobs` describes:
//!
//! - a `[[build]]`: a Screen Job of one fixture Build, for Nova and then Sustained DPR,
//!   with `--assumptions`, `--ac`, `--hp` and `--rulings` where the entry gives them, and
//!   otherwise against the Encounter Baseline under every Ruling's default;
//! - a `[[query]]`: every Job of a fixture Query's plan, under the 2024 Ruleset or
//!   `TestRules`.
//!
//! What is hashed is each Job's result, printed as RON. RON writes each float in Rust's
//! shortest round-trip form, so the text carries every bit of every finite result. The
//! entries are hashed in set order, Builds first, each as its path, its flags and its
//! output, each preceded by its length, with BLAKE3.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use cargo_metadata::MetadataCommand;
use serde::Deserialize;

use crate::Outcome;
use crate::report::{Check as _, Report};

/// The hashed set, relative to the repository root.
const HASHED_SET: &str = "xtask/xhash.toml";
const WASM_TARGET: &str = "wasm32-wasip1";
/// The package and binary that run the set's Jobs.
const RUNNER_PACKAGE: &str = "mm-testkit";
const RUNNER: &str = "xhash-jobs";

/// The one check `xhash` runs.
#[derive(Debug, Clone, Copy)]
struct TargetMismatch;

impl crate::report::Check for TargetMismatch {
    fn name(self) -> &'static str {
        "target-mismatch"
    }
}

/// `xtask/xhash.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct HashedSet {
    build: Vec<Entry>,
    #[serde(default)]
    query: Vec<QueryEntry>,
    /// Builds left out of the hash, each with its reason. `xhash` skips them; the xtask
    /// test `every_fixture_build_is_hashed_or_exempt` reads them.
    #[serde(default)]
    #[expect(dead_code, reason = "read by the hashed-set test, not by xhash")]
    exempt: Vec<Exempt>,
}

/// A fixture Build left out of the hashed set.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "read by the hashed-set test, not by xhash")]
struct Exempt {
    /// The Build file, relative to the repository root.
    path: String,
    /// Why the Build is not hashed.
    reason: String,
}

/// One Build in the hashed set.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    /// The Build file, relative to the repository root.
    path: String,
    /// An Assumption Set file, relative to the repository root, passed as `--assumptions`.
    assumptions: Option<String>,
    /// The target AC, passed as `--ac`.
    ac: Option<i32>,
    /// The target's hit points, passed as `--hp`.
    hp: Option<u32>,
    /// A Ruling Set file, relative to the repository root, passed as `--rulings`.
    rulings: Option<String>,
}

/// One fixture Query in the hashed set: every Job of its plan.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct QueryEntry {
    /// The Query file, relative to the repository root.
    path: String,
    /// The Ruleset prefix the Query is planned under, `2024` by default; `test` mirrors its
    /// Content IDs to `TestRules`.
    ruleset: Option<String>,
    /// A Ruling Set file, relative to the repository root, passed as `--rulings`.
    rulings: Option<String>,
}

/// What `xhash-jobs` runs for one entry of the set, and the words it is hashed under.
struct Run {
    subcommand: &'static str,
    path: String,
    args: Vec<OsString>,
    /// The entry's flags as written in the set, the same on both targets.
    flags: String,
}

impl Entry {
    fn run(&self, root: &Path) -> Run {
        let mut args = Vec::new();
        if let Some(assumptions) = &self.assumptions {
            args.push("--assumptions".into());
            args.push(root.join(assumptions).into_os_string());
        }
        if let Some(ac) = self.ac {
            args.extend(["--ac".into(), ac.to_string().into()]);
        }
        if let Some(hp) = self.hp {
            args.extend(["--hp".into(), hp.to_string().into()]);
        }
        if let Some(rulings) = &self.rulings {
            args.push("--rulings".into());
            args.push(root.join(rulings).into_os_string());
        }
        Run {
            subcommand: "build",
            path: self.path.clone(),
            args,
            flags: format!(
                "{:?} {:?} {:?} {:?}",
                self.assumptions, self.ac, self.hp, self.rulings
            ),
        }
    }
}

impl QueryEntry {
    fn run(&self, root: &Path) -> Run {
        let mut args = Vec::new();
        if let Some(ruleset) = &self.ruleset {
            args.extend(["--ruleset".into(), ruleset.into()]);
        }
        if let Some(rulings) = &self.rulings {
            args.push("--rulings".into());
            args.push(root.join(rulings).into_os_string());
        }
        Run {
            subcommand: "query",
            path: self.path.clone(),
            args,
            flags: format!("{:?} {:?}", self.ruleset, self.rulings),
        }
    }
}

/// Runs the cross-target hash for the repository at `root`. With `mismatch`, the last
/// digit of the first WebAssembly result is changed before hashing (the smallest change
/// to the printed text), to show that a difference fails.
pub fn run(root: &Path, mismatch: bool) -> Result<Outcome> {
    // wasmtime mounts the root by path, so give it one without `..`.
    let root = &root
        .canonicalize()
        .with_context(|| format!("resolving {}", root.display()))?;
    let set = read_set(root)?;
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    build_runner(root, &cargo, None)?;
    build_runner(root, &cargo, Some(WASM_TARGET))?;
    let target_dir = target_dir(root)?;
    let native_bin = target_dir
        .join("release")
        .join(format!("{RUNNER}{}", std::env::consts::EXE_SUFFIX));
    let wasm_bin = target_dir
        .join(WASM_TARGET)
        .join("release")
        .join(format!("{RUNNER}.wasm"));

    let runs: Vec<Run> = set
        .build
        .iter()
        .map(|entry| entry.run(root))
        .chain(set.query.iter().map(|entry| entry.run(root)))
        .collect();
    let mut native_hash = blake3::Hasher::new();
    let mut wasm_hash = blake3::Hasher::new();
    let mut report = Report::new("xhash");
    for (index, run) in runs.iter().enumerate() {
        let native = execute(Command::new(&native_bin), root, run)?;
        // The runner finds the fixtures by the path it was built at, so the guest sees the
        // repository at the same path.
        let mut wasmtime = Command::new("wasmtime");
        wasmtime
            .arg("run")
            .arg("--dir")
            .arg(format!("{0}::{0}", root.display()))
            .arg(&wasm_bin);
        let mut wasm = execute(wasmtime, root, run)
            .context("running the wasm32-wasip1 build (is wasmtime installed and on PATH?)")?;
        if mismatch && index == 0 {
            corrupt_last_digit(&mut wasm)?;
        }
        if native != wasm {
            report
                .push(TargetMismatch.problem(&run.path, "native and wasm32-wasip1 results differ"));
        }
        absorb(&mut native_hash, run, &native);
        absorb(&mut wasm_hash, run, &wasm);
    }

    println!("native        {}", native_hash.finalize().to_hex());
    println!("{WASM_TARGET} {}", wasm_hash.finalize().to_hex());
    Ok(report.finish(
        &format!("{} job set entries hash alike on both targets", runs.len()),
        "The hashes differ: a scored value is not bit-identical across targets. Check the \
         ADR-0050 rules for scored code.",
    ))
}

fn read_set(root: &Path) -> Result<HashedSet> {
    let path = root.join(HASHED_SET);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    let set: HashedSet = toml::from_str(&text).with_context(|| format!("parsing {HASHED_SET}"))?;
    if set.build.is_empty() {
        bail!("{HASHED_SET} lists no Builds");
    }
    Ok(set)
}

/// `cargo build --release --locked -p mm-testkit --bin xhash-jobs`, for `target` or the
/// host.
fn build_runner(root: &Path, cargo: &OsString, target: Option<&str>) -> Result<()> {
    let mut command = Command::new(cargo);
    command.current_dir(root).args([
        "build",
        "--release",
        "--locked",
        "--package",
        RUNNER_PACKAGE,
        "--bin",
        RUNNER,
    ]);
    if let Some(target) = target {
        command.args(["--target", target]);
    }
    let status = command
        .status()
        .with_context(|| format!("running {command:?}"))?;
    if !status.success() {
        bail!("{command:?} failed with {status}");
    }
    Ok(())
}

/// The workspace's target directory, from `cargo metadata`.
pub fn target_dir(root: &Path) -> Result<PathBuf> {
    let metadata = MetadataCommand::new()
        .manifest_path(root.join("Cargo.toml"))
        .no_deps()
        .exec()
        .context("running cargo metadata")?;
    Ok(metadata.target_directory.into_std_path_buf())
}

/// Runs `xhash-jobs` for `run` through `command` (the binary, or wasmtime and its
/// arguments). Returns stdout.
fn execute(mut command: Command, root: &Path, run: &Run) -> Result<Vec<u8>> {
    command
        .arg(run.subcommand)
        .arg(root.join(&run.path))
        .args(&run.args);
    let output = command
        .output()
        .with_context(|| format!("running {command:?}"))?;
    if !output.status.success() {
        bail!(
            "{command:?} failed with {}:\n{}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(output.stdout)
}

fn absorb(hasher: &mut blake3::Hasher, run: &Run, output: &[u8]) {
    for part in [
        run.subcommand.as_bytes(),
        run.path.as_bytes(),
        run.flags.as_bytes(),
        output,
    ] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
}

/// Flips the low bit of the last ASCII digit in `output`, which keeps it a digit
/// (`0`↔`1`, …, `8`↔`9`): the smallest change to a printed number.
fn corrupt_last_digit(output: &mut [u8]) -> Result<()> {
    let digit = output
        .iter_mut()
        .rev()
        .find(|byte| byte.is_ascii_digit())
        .context("--mismatch: the WebAssembly result has no digit to change")?;
    *digit ^= 1;
    Ok(())
}
