//! Repository guards, run as `cargo xtask <command>`.
//!
//! The README's guard table lists the guards, where each runs, and what it checks; each
//! guard's module doc holds its scope. `cargo xtask check` runs the fast ones, as the
//! pre-commit hook in `.githooks` does before every commit.

mod adr;
mod amendments;
mod bump;
mod ceiling;
mod check;
mod comment_width;
mod content_id;
mod corpus_check;
mod deps;
mod git;
mod glossary;
mod hook;
mod leak;
mod lint;
mod mac_gate;
mod oracle_day;
mod proptest_seeds;
mod report;
mod snapshot_header;
mod stale;
mod tolerance;
mod variant_list;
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
    /// Run the fast guards in the README guard table's order, stopping at the first failure.
    Check {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check the crate dependency rules (ADR-0034) against `cargo metadata`.
    Deps {
        /// The workspace manifest to check; defaults to this repository's.
        #[arg(long)]
        manifest_path: Option<PathBuf>,
    },
    /// Check that accepted or amended ADRs changed only by dated amendment since `base`, and
    /// that the ADR index has a row for each ADR under its title.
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
    /// Check that no test code in a tracked Rust file, as staged, compares an `abs` call with a
    /// float literal: bounds live in `mm_testkit::tolerance`.
    Tolerance {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that the oracles in `mm-testkit` cross the day by `mm_testkit::day`, never by
    /// the engine's `Boundary::after` or `Boundary::cross`.
    OracleDay {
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
    /// Check that no tracked insta snapshot's header records an `assertion_line`.
    SnapshotHeader {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Check that no tracked doc line, as staged, lists two or more of a `pub enum`'s
    /// variants but not the one the staged diff adds.
    VariantList {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Find each phrase in the tracked text files, as they stand in the working tree, even
    /// where a line or comment wraps it; fails if any is found. For the old wording of a
    /// concept a diff changed.
    Stale {
        /// The git working tree to search; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Search the bodies and comments of the open issues too, through `gh`.
        #[arg(long)]
        issues: bool,
        /// Read the open issues from this file, as `gh issue list --json number,body,comments`
        /// prints them, in place of `gh`; implies `--issues`. For tests.
        #[arg(long, hide = true)]
        issues_json: Option<PathBuf>,
        /// The phrases to search for, each matched with its spacing folded.
        #[arg(required = true)]
        phrases: Vec<String>,
    },
    /// Check that every amendment on the branch's ticket is linked from a commit message on
    /// the branch, through `gh`.
    Amendments {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
        /// The ticket; defaults to the number the branch name starts with.
        #[arg(long)]
        issue: Option<u32>,
        /// Read the ticket's comments from this file, as `gh issue view --json comments`
        /// prints them, in place of `gh`. For tests.
        #[arg(long, hide = true)]
        issue_json: Option<PathBuf>,
        /// Look at the commits since the merge base of this revision and HEAD.
        #[arg(long, default_value = "main")]
        base: String,
        /// Print each amendment's URL and reason, to link from the first commit, and check
        /// nothing.
        #[arg(long)]
        list: bool,
    },
    /// Check that the staged changes touch no proptest seed file the commit message does not
    /// name: the `commit-msg` hook's guard.
    ProptestSeeds {
        /// The git working tree to check; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
        /// The file holding the commit message, as git passes it to `commit-msg`.
        #[arg(long)]
        message_file: PathBuf,
    },
    /// Check that every crate but the native CLI and xtask builds for
    /// wasm32-unknown-unknown (ADR-0042), and that simd128 reaches both wasm targets.
    Wasm {
        /// The workspace manifest to check; defaults to this repository's.
        #[arg(long)]
        manifest_path: Option<PathBuf>,
    },
    /// Run clippy for CI's Linux lint target from any host, as CI does.
    Lint {
        /// The workspace to lint; defaults to this repository.
        #[arg(long)]
        root: Option<PathBuf>,
    },
    /// Run the macOS gate on a pull request's head, on the owner's Mac, and post its `mac-gate`
    /// commit status (#129): the tests, `xhash` and its ignored tests, in a clean worktree of
    /// the commit.
    ///
    /// Refuses to run unless the commit is pushed and the head of an open pull request, the
    /// host is aarch64 macOS, and wasmtime is the version `ci.yml` pins.
    MacGate {
        /// The repository to gate from, which holds the gate's worktree: its HEAD is tested
        /// unless `--pr` names a pull request. Defaults to this one.
        #[arg(long)]
        root: Option<PathBuf>,
        /// Test this open pull request's head instead of HEAD, wherever HEAD is.
        #[arg(long)]
        pr: Option<u64>,
    },
    /// Run a Claude Code hook: read its JSON on stdin and answer on stdout (local only).
    Hook {
        #[command(subcommand)]
        hook: hook::Hook,
    },
    /// Rewrite the lockfile to pin a 5e.tools release, hashing its files over the network,
    /// or from a local `5etools-src` checkout, with `mm-cli lock` (ADR-0027, local only).
    Bump {
        /// The release tag to pin; a `--from` checkout must have it checked out.
        tag: String,
        /// A `5etools-src` checkout holding the release, read in place of the network.
        #[arg(long)]
        from: Option<PathBuf>,
        /// The lockfile to rewrite; defaults to this repository's `upstream.lock.toml`.
        #[arg(long)]
        lock: Option<PathBuf>,
    },
    /// Fetch the pinned Corpus, import it and validate the pack, then, with coverage
    /// complete, run the S2′ Queries on it, printing counts only (specs #150 and #152,
    /// local only). Fails while any in-scope record has no encoding or one is stale. Each
    /// Query is killed past a memory ceiling or a time limit, and said to be (#176).
    CorpusCheck {
        /// Each Query's memory ceiling, in GiB.
        #[arg(long, default_value_t = ceiling::DEFAULT_CEILING_GIB)]
        ceiling_gib: u64,
    },
    /// Run a command, killing it past a memory ceiling or a time limit (#176): how `mm-cli`
    /// runs on real content by hand. Prints how it ended, its wall time and the largest
    /// footprint read; fails if it was stopped or failed.
    Capped {
        /// The memory ceiling, in GiB.
        #[arg(long, default_value_t = ceiling::DEFAULT_CEILING_GIB)]
        ceiling_gib: u64,
        /// The time limit, in seconds.
        #[arg(long, default_value_t = ceiling::DEFAULT_LIMIT.as_secs())]
        limit_secs: u64,
        /// The command and its arguments, after `--`.
        #[arg(required = true, last = true)]
        command: Vec<String>,
    },
    /// Check that solve Jobs give the same bits natively and under wasmtime (ADR-0050).
    ///
    /// Builds mm-testkit's xhash-jobs for the host and for wasm32-wasip1, runs every entry
    /// of the fixed job set with each, and prints both hashes. Needs wasmtime on PATH. To
    /// add a fixture Build or Query to the set, append a `[[build]]` or `[[query]]` entry
    /// to xtask/xhash.toml; a Build it cannot run goes in an `[[exempt]]` entry there, with
    /// its reason.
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
        Command::Tolerance { root } => tolerance::run(&root.unwrap_or_else(repo_root)),
        Command::OracleDay { root } => oracle_day::run(&root.unwrap_or_else(repo_root)),
        Command::CommentWidth { root } => comment_width::run(&root.unwrap_or_else(repo_root)),
        Command::SnapshotHeader { root } => snapshot_header::run(&root.unwrap_or_else(repo_root)),
        Command::VariantList { root } => variant_list::run(&root.unwrap_or_else(repo_root)),
        Command::Stale {
            root,
            issues,
            issues_json,
            phrases,
        } => {
            let issues = match issues_json {
                Some(path) => Some(stale::Issues::Json(path)),
                None => issues.then_some(stale::Issues::Gh),
            };
            stale::run(&root.unwrap_or_else(repo_root), &phrases, issues.as_ref())
        }
        Command::Amendments {
            root,
            issue,
            issue_json,
            base,
            list,
        } => amendments::run(
            &root.unwrap_or_else(repo_root),
            &base,
            issue,
            issue_json.as_ref(),
            list,
        ),
        Command::ProptestSeeds { root, message_file } => {
            proptest_seeds::run(&root.unwrap_or_else(repo_root), &message_file)
        }
        Command::Wasm { manifest_path } => {
            wasm::run(&manifest_path.unwrap_or_else(|| repo_root().join("Cargo.toml")))
        }
        Command::Lint { root } => lint::run(&root.unwrap_or_else(repo_root)),
        Command::MacGate { root, pr } => mac_gate::run(&root.unwrap_or_else(repo_root), pr),
        Command::Bump { tag, from, lock } => bump::run(
            &repo_root(),
            &tag,
            from.as_deref(),
            &lock.unwrap_or_else(|| repo_root().join(bump::LOCK_FILE)),
        ),
        Command::CorpusCheck { ceiling_gib } => {
            corpus_check::run(&repo_root(), ceiling_gib * ceiling::GIB)
        }
        Command::Capped {
            ceiling_gib,
            limit_secs,
            command,
        } => {
            let limits = ceiling::Limits {
                memory: ceiling_gib * ceiling::GIB,
                time: std::time::Duration::from_secs(limit_secs),
            };
            let (program, args) = command.split_first().expect("clap requires a command");
            ceiling::run(program, args, limits)
        }
        Command::Xhash { mismatch } => xhash::run(&repo_root(), mismatch),
        Command::Check { root } => check::run(&root.unwrap_or_else(repo_root)),
        Command::Hook { hook } => {
            // A hook's own failure must not block the tool call, as exit 2 would.
            return match hook::run(hook, &repo_root()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("error: {err:#}");
                    ExitCode::FAILURE
                }
            };
        }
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

#[cfg(test)]
mod tests {
    use clap::CommandFactory as _;

    use super::{
        Cli, adr, bump, ceiling, comment_width, corpus_check, deps, glossary, leak, lint, mac_gate,
        oracle_day, proptest_seeds, snapshot_header, stale, tolerance, variant_list, wasm,
    };

    #[test]
    fn each_guard_name_is_its_subcommand() {
        let cli = Cli::command();
        for name in [
            adr::NAME,
            bump::NAME,
            ceiling::NAME,
            comment_width::NAME,
            corpus_check::NAME,
            deps::NAME,
            glossary::NAME,
            leak::NAME,
            lint::NAME,
            mac_gate::NAME,
            oracle_day::NAME,
            proptest_seeds::NAME,
            snapshot_header::NAME,
            stale::NAME,
            tolerance::NAME,
            variant_list::NAME,
            wasm::NAME,
        ] {
            assert!(cli.find_subcommand(name).is_some(), "no subcommand {name}");
        }
    }
}
