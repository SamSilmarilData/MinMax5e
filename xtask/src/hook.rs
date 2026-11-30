//! `hook`: Claude Code hooks, registered in `.claude/settings.json` (#76).
//!
//! Each hook reads Claude Code's hook JSON on stdin and answers on stdout: nothing to let the
//! call through, or a `hookSpecificOutput` object. They run locally, never in CI.
//!
//! A hook that cannot run (bad input, a missing config) exits 1, which Claude Code shows and
//! otherwise ignores. Exit 2 would block the tool call, so a broken hook would block every
//! Bash call or edit; the merge guard denies through its JSON instead.

mod merge_guard;
mod rust_skills;
mod shell;

use std::io::Read as _;
use std::path::Path;

use anyhow::{Context, Result};
use clap::Subcommand;
use serde::Deserialize;
use serde_json::{Value, json};

/// The hooks, each a subcommand of `cargo xtask hook`.
#[derive(Debug, Subcommand)]
pub enum Hook {
    /// `PreToolUse` on Bash: deny a `gh pr merge` that follows anything but `&&`, whose
    /// required checks are failing, unreported, or pending with no `--watch` gating it, or
    /// whose head commit has no `mac-gate` status at `success`.
    MergeGuard,
    /// `PreToolUse` on Edit, Write and Bash: name the rust-skills whose area the file is in,
    /// once per session, as `xtask/rust-skills.toml` maps them. A Bash command's files are
    /// the tracked `.rs` paths it names beside a write form.
    RustSkills {
        /// The repository whose mapping and files apply; defaults to this one.
        #[arg(long)]
        root: Option<std::path::PathBuf>,
    },
}

/// The part of a `PreToolUse` payload the hooks read.
#[derive(Debug, Deserialize)]
struct PreToolUse {
    session_id: String,
    tool_input: ToolInput,
}

/// The tool input fields the hooks read: Bash's `command`, Edit's and Write's `file_path`,
/// Write's `content` and Edit's strings.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ToolInput {
    command: Option<String>,
    file_path: Option<String>,
    content: Option<String>,
    old_string: Option<String>,
    new_string: Option<String>,
    replace_all: bool,
}

/// Runs `hook` on the payload read from stdin, printing its answer.
pub fn run(hook: Hook, repo_root: &Path) -> Result<()> {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .context("reading the hook input")?;
    let call: PreToolUse = serde_json::from_str(&input).context("parsing the hook input")?;
    let answer = match hook {
        Hook::MergeGuard => call
            .tool_input
            .command
            .as_deref()
            .and_then(merge_guard::decide)
            .map(|reason| {
                json!({ "permissionDecision": "deny", "permissionDecisionReason": reason })
            }),
        Hook::RustSkills { root } => {
            let root = root.as_deref().unwrap_or(repo_root);
            rust_skills::suggest(root, &call.session_id, &call.tool_input)?
                .map(|context| json!({ "additionalContext": context }))
        }
    };
    if let Some(fields) = answer {
        println!("{}", pre_tool_use_output(fields));
    }
    Ok(())
}

/// Claude Code's `PreToolUse` answer: `fields` inside `hookSpecificOutput`, beside the event
/// name.
fn pre_tool_use_output(mut fields: Value) -> Value {
    fields["hookEventName"] = json!("PreToolUse");
    json!({ "hookSpecificOutput": fields })
}
