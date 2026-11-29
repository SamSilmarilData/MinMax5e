//! Repository guards, run as `cargo xtask <command>`.
//!
//! - `deps`: the crate dependency rules of ADR-0034, checked against `cargo metadata`.
//! - `leak-scan`: no upstream rules data in tracked files (ADR-0028).
//! - `adr-check`: accepted ADRs change only by dated amendment.
//! - `glossary`: content kind names use no term GLOSSARY.md avoids.
//! - `comment-width`: Rust comments wrap at 100 columns, as rustfmt does code.
//! - `xhash`: evaluation gives the same bits natively and in WebAssembly (ADR-0050).
//! - `wasm`: every crate but the native CLI and xtask builds for the browser (ADR-0042),
//!   and simd128 reaches wasm builds.
//!
//! `leak-scan`, `glossary` and `comment-width` read tracked files as staged in the git
//! index, which is what a commit records, so an edit counts once it is staged. The
//! pre-commit hook in `.githooks` runs them, with the other fast guards, at that moment,
//! and `wasm` when a staged change touches the build configuration (the hook lists the
//! files).

mod adr;
mod comment_width;
mod content_id;
mod deps;
mod git;
mod glossary;
mod leak;
mod report;
mod wasm;
mod xhash;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "xtask", about = "MinMax5e repository guards")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Check the crate dependency rules (ADR-0034) against `cargo metadata`.
    Deps {
        /// The workspace manifest to check; defaults to this repository's.
        #[arg(long)]
        manifest_path: Option<PathBuf>,
    },
    /// Check that accepted ADRs changed only by dated amendment since `base`.
    AdrCheck {
        /// The repository to check; defaults to this one.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Compare against the merge base of this revision and HEAD.
        #[arg(long, default_value = "main")]
        base: String,
    },
    /// Scan tracked files, as staged, for upstream rules data (ADR-0028).
    LeakScan {
        /// The git working tree to scan; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that no content kind name in a tracked file, as staged, is a term GLOSSARY.md
    /// says to avoid.
    Glossary {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that no comment in a tracked Rust file, as staged, is wider than 100 columns.
    CommentWidth {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that every crate but the native CLI and xtask builds for
    /// wasm32-unknown-unknown (ADR-0042), and that simd128 reaches both wasm targets.
    Wasm {
        /// The workspace manifest to check; defaults to this repository's.
        #[arg(long)]
        manifest_path: Option<PathBuf>,
    },
    /// Check that evaluation gives the same bits natively and under wasmtime (ADR-0050).
    ///
    /// Builds mm-cli for the host and for wasm32-wasip1, evaluates every Build in the
    /// hashed set with each, and prints both hashes. Needs wasmtime on PATH. To add a
    /// fixture Build to the hashed set, append a `[[build]]` entry to xtask/xhash.toml.
    Xhash {
        /// Change the last digit of the first WebAssembly result before hashing, to show
        /// that a difference fails.
        #[arg(long)]
        mismatch: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Deps { manifest_path } => {
            deps::run(&manifest_path.unwrap_or_else(|| repo_root().join("Cargo.toml")))
        }
        Command::LeakScan { root } => leak::run(&root.unwrap_or_else(repo_root)),
        Command::AdrCheck { root, base } => adr::run(&root.unwrap_or_else(repo_root), &base),
        Command::Glossary { root } => glossary::run(&root.unwrap_or_else(repo_root)),
        Command::CommentWidth { root } => comment_width::run(&root.unwrap_or_else(repo_root)),
        Command::Wasm { manifest_path } => {
            wasm::run(&manifest_path.unwrap_or_else(|| repo_root().join("Cargo.toml")))
        }
        Command::Xhash { mismatch } => xhash::run(&repo_root(), mismatch),
    };
    match result {
        Ok(Outcome::Clean) => ExitCode::SUCCESS,
        Ok(Outcome::Violations) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}

/// Whether a guard found violations. Errors running the guard itself are `Err`.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Clean,
    Violations,
}

/// The repository root: the parent of this crate's directory.
fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}
