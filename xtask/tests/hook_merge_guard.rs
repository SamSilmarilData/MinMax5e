//! `cargo xtask hook merge-guard` as a process: Claude Code's `PreToolUse` JSON for a Bash
//! call on stdin, its decision on stdout, and a fake `gh` on `PATH` that answers
//! `gh pr checks` and `gh pr view` and logs every call.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::ffi::OsString;

use common::{TempTree, XtaskRun, xtask_with};
use serde_json::{Value, json};

/// A `PreToolUse` payload for a Bash call, in the shape Claude Code sends.
fn bash_call(command: &str) -> String {
    json!({
        "session_id": "5f0c1f9e-3b51-4c8e-9a35-0d1c2b7e6a41",
        "transcript_path": "/Users/dev/.claude/projects/-repo/5f0c1f9e.jsonl",
        "cwd": "/Users/dev/repo",
        "permission_mode": "default",
        "hook_event_name": "PreToolUse",
        "tool_name": "Bash",
        "tool_input": { "command": command, "description": "Merge the pull request" },
        "tool_use_id": "toolu_01ABCDEF"
    })
    .to_string()
}

/// The head commit `gh pr view` reports in these tests.
const HEAD: &str = "3f2a9c1d8e7b6a5f4e3d2c1b0a9f8e7d6c5b4a39";

/// `gh pr view --json headRefOid,statusCheckRollup` for a head commit whose rollup holds
/// `rollup`.
fn view(rollup: &Value) -> Value {
    json!({ "headRefOid": HEAD, "statusCheckRollup": rollup })
}

/// A rollup with one commit status, `mac-gate`, in `state`, beside a check run.
fn mac_gate(state: &str) -> Value {
    json!([
        { "__typename": "CheckRun", "name": "repo guards", "conclusion": "SUCCESS" },
        { "__typename": "StatusContext", "context": "mac-gate", "state": state }
    ])
}

/// A directory holding a fake `gh` that prints `checks` for `gh pr checks` and exits with
/// `status`, prints `view` for `gh pr view`, and appends its arguments to `gh.log`.
struct FakeGh {
    dir: TempTree,
}

impl FakeGh {
    fn new(checks: &Value, status: i32) -> Self {
        Self::with_view(checks, status, &view(&mac_gate("SUCCESS")))
    }

    fn with_view(checks: &Value, status: i32, view: &Value) -> Self {
        let dir = TempTree::new();
        dir.write("checks.json", checks.to_string());
        dir.write("view.json", view.to_string());
        dir.write(
            "gh",
            format!(
                "#!/bin/sh\nhere=$(dirname \"$0\")\necho \"$*\" >> \"$here/gh.log\"\n\
                 if [ \"$2\" = view ]; then cat \"$here/view.json\"; exit 0; fi\n\
                 cat \"$here/checks.json\"\nexit {status}\n"
            ),
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let gh = dir.path().join("gh");
            std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { dir }
    }

    fn passing_checks() -> Value {
        json!([
            { "name": "repo guards", "bucket": "pass" },
            { "name": "fmt and clippy", "bucket": "pass" }
        ])
    }

    fn passing() -> Self {
        Self::new(&Self::passing_checks(), 0)
    }

    fn run(&self, command: &str) -> XtaskRun {
        let mut path = OsString::from(self.dir.path());
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        xtask_with(
            &["hook", "merge-guard"],
            &bash_call(command),
            &[("PATH", &path)],
        )
    }

    /// Each `gh` call's arguments, one per line.
    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("gh.log"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// The deny reason the hook gave, or `None` when it let the call through silently.
fn denial(run: &XtaskRun) -> Option<String> {
    run.assert_ok();
    let out = run.stdout();
    if out.trim().is_empty() {
        return None;
    }
    let decision: Value = serde_json::from_str(&out).unwrap();
    let specific = &decision["hookSpecificOutput"];
    assert_eq!(specific["hookEventName"], "PreToolUse", "{out}");
    assert_eq!(specific["permissionDecision"], "deny", "{out}");
    Some(
        specific["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

#[test]
fn other_commands_pass_without_calling_gh() {
    let gh = FakeGh::passing();
    for command in [
        "cargo test --workspace",
        "gh pr view 44; gh pr list",
        "git commit -m \"docs: never chain; gh pr merge 44 after a semicolon\"",
        "echo 'gh pr merge 1'",
    ] {
        assert_eq!(denial(&gh.run(command)), None, "{command}");
    }
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
}

#[test]
fn a_merge_chained_with_a_semicolon_is_denied() {
    // retro-19's command, which merged on red.
    let gh = FakeGh::passing();
    let reason = denial(&gh.run("gh pr checks 44 | grep -v pass; gh pr merge 44")).unwrap();
    assert!(reason.contains("`;`"), "{reason}");
    assert!(reason.contains("&&"), "{reason}");
}

#[test]
fn a_merge_on_a_new_line_is_denied() {
    let gh = FakeGh::passing();
    let reason = denial(&gh.run("gh pr checks 44\ngh pr merge 44 --merge")).unwrap();
    assert!(reason.contains("newline"), "{reason}");
}

#[test]
fn a_merge_quoted_in_a_here_document_passes_without_calling_gh() {
    // #107's PR body quoted CLAUDE.md's close-out and was refused.
    let gh = FakeGh::passing();
    let command = "gh pr create --title t --body-file - <<'EOF'\n\
                   Close-out: `gh pr checks 44 --watch --fail-fast > /dev/null && \
                   gh pr merge 44 --merge --delete-branch`, never `;`.\n\
                   EOF";
    assert_eq!(denial(&gh.run(command)), None);
    assert!(gh.calls().is_empty(), "{:?}", gh.calls());
}

#[test]
fn a_merge_after_a_here_document_is_denied() {
    let gh = FakeGh::passing();
    let reason = denial(&gh.run("cat <<'EOF'\nx\nEOF\ngh pr merge 44")).unwrap();
    assert!(reason.contains("newline"), "{reason}");
}

#[test]
fn a_merge_after_or_is_denied() {
    let gh = FakeGh::passing();
    let reason = denial(&gh.run("gh pr checks 44 || gh pr merge 44")).unwrap();
    assert!(reason.contains("`||`"), "{reason}");
}

#[test]
fn a_merge_whose_required_checks_pass_is_allowed() {
    let gh = FakeGh::passing();
    assert_eq!(
        denial(&gh.run("gh pr merge 44 --merge --delete-branch")),
        None
    );
    assert_eq!(
        gh.calls(),
        [
            "pr checks 44 --required --json name,bucket,link",
            "pr view 44 --json headRefOid,statusCheckRollup"
        ]
    );
}

#[test]
fn a_merge_continued_after_and_on_the_next_line_is_allowed() {
    let gh = FakeGh::passing();
    let command = "gh pr checks 44 --watch --fail-fast &&\n  gh pr merge 44 --merge";
    assert_eq!(denial(&gh.run(command)), None);
}

#[test]
fn a_merge_with_a_failing_required_check_is_denied_naming_it() {
    let gh = FakeGh::new(
        &json!([
            { "name": "repo guards", "bucket": "pass" },
            { "name": "test (ubuntu-latest)", "bucket": "fail" }
        ]),
        1,
    );
    let reason = denial(&gh.run("gh pr merge 44 --merge")).unwrap();
    assert!(reason.contains("test (ubuntu-latest)"), "{reason}");
    assert!(!reason.contains("repo guards"), "{reason}");
}

#[test]
fn a_failing_check_is_linked_and_the_refusal_says_how_to_rerun_a_runner_fault() {
    let link = "https://github.com/o/r/actions/runs/9/job/1";
    let gh = FakeGh::new(
        &json!([{ "name": "test (ubuntu-latest)", "bucket": "fail", "link": link }]),
        1,
    );
    let reason = denial(&gh.run("gh pr merge 44")).unwrap();
    assert!(
        reason.contains(&format!("test (ubuntu-latest) ({link})")),
        "{reason}"
    );
    assert!(
        reason.contains("gh run rerun <run-id> --failed"),
        "{reason}"
    );
}

#[test]
fn a_cancelled_required_check_counts_as_failing() {
    let gh = FakeGh::new(&json!([{ "name": "cargo deny", "bucket": "cancel" }]), 1);
    let reason = denial(&gh.run("gh pr merge 44")).unwrap();
    assert!(reason.contains("cargo deny"), "{reason}");
}

#[test]
fn a_merge_with_a_pending_check_is_denied_unless_a_watch_gates_it() {
    let pending = json!([
        { "name": "repo guards", "bucket": "pass" },
        { "name": "test (ubuntu-latest)", "bucket": "pending" }
    ]);
    let gh = FakeGh::new(&pending, 8);
    let reason = denial(&gh.run("gh pr merge 44 --merge")).unwrap();
    assert!(reason.contains("test (ubuntu-latest)"), "{reason}");
    assert!(reason.contains("pending"), "{reason}");

    // CLAUDE.md's close-out: the watch exits non-zero on red, so `&&` stops the merge.
    let close_out =
        "gh pr checks 44 --watch --fail-fast > /dev/null && gh pr merge 44 --merge --delete-branch";
    assert_eq!(denial(&gh.run(close_out)), None);

    // A watch of another pull request gates nothing.
    let other = "gh pr checks 45 --watch && gh pr merge 44 --merge";
    assert!(denial(&gh.run(other)).is_some());
}

#[test]
fn a_watch_does_not_excuse_a_check_already_failing() {
    let gh = FakeGh::new(&json!([{ "name": "repo guards", "bucket": "fail" }]), 1);
    let command = "gh pr checks 44 --watch && gh pr merge 44";
    let reason = denial(&gh.run(command)).unwrap();
    assert!(reason.contains("repo guards"), "{reason}");
}

#[test]
fn the_merge_flags_and_repository_reach_the_checks_call() {
    let gh = FakeGh::passing();
    let command = "gh pr merge --subject 'Merge #44' -R owner/repo 44 --merge";
    assert_eq!(denial(&gh.run(command)), None);
    assert_eq!(
        gh.calls(),
        [
            "pr checks 44 --repo owner/repo --required --json name,bucket,link",
            "pr view 44 --repo owner/repo --json headRefOid,statusCheckRollup"
        ]
    );
}

#[test]
fn a_merge_of_the_current_branch_checks_the_current_branch() {
    let gh = FakeGh::passing();
    assert_eq!(denial(&gh.run("gh pr merge --squash")), None);
    assert_eq!(
        gh.calls(),
        [
            "pr checks --required --json name,bucket,link",
            "pr view --json headRefOid,statusCheckRollup"
        ]
    );
}

#[test]
fn a_merge_is_denied_when_its_checks_cannot_be_read() {
    let gh = FakeGh::new(&json!("no required checks reported"), 1);
    let reason = denial(&gh.run("gh pr merge 44")).unwrap();
    assert!(reason.contains("could not read"), "{reason}");

    let none = FakeGh::new(&json!([]), 0);
    let reason = denial(&none.run("gh pr merge 44")).unwrap();
    assert!(reason.contains("no required checks"), "{reason}");
}

#[test]
fn a_merge_whose_head_has_no_mac_gate_status_is_denied_naming_the_commit() {
    // Why the guard reads the status itself: `merge_guard`'s module doc, the `mac-gate` bullet.
    let rollup = json!([
        { "__typename": "CheckRun", "name": "repo guards", "conclusion": "SUCCESS" }
    ]);
    let gh = FakeGh::with_view(&FakeGh::passing_checks(), 0, &view(&rollup));
    let close_out =
        "gh pr checks 44 --watch --fail-fast > /dev/null && gh pr merge 44 --merge --delete-branch";
    let reason = denial(&gh.run(close_out)).unwrap();
    assert!(reason.contains("no `mac-gate` status"), "{reason}");
    assert!(reason.contains(HEAD), "{reason}");
    assert!(reason.contains("cargo xtask mac-gate --pr 44"), "{reason}");
}

#[test]
fn a_merge_whose_mac_gate_status_is_not_success_is_denied_naming_its_state() {
    for state in ["FAILURE", "PENDING", "ERROR"] {
        let gh = FakeGh::with_view(&FakeGh::passing_checks(), 0, &view(&mac_gate(state)));
        let reason = denial(&gh.run("gh pr merge 44 --merge")).unwrap();
        assert!(reason.contains("`mac-gate`"), "{reason}");
        assert!(reason.contains(&state.to_lowercase()), "{reason}");
    }
}

#[test]
fn a_check_run_named_mac_gate_is_not_the_status() {
    let rollup = json!([
        { "__typename": "CheckRun", "name": "mac-gate", "conclusion": "SUCCESS" }
    ]);
    let gh = FakeGh::with_view(&FakeGh::passing_checks(), 0, &view(&rollup));
    let reason = denial(&gh.run("gh pr merge 44")).unwrap();
    assert!(reason.contains("no `mac-gate` status"), "{reason}");
}

#[test]
fn a_merge_is_denied_when_its_head_statuses_cannot_be_read() {
    let gh = FakeGh::with_view(&FakeGh::passing_checks(), 0, &json!("not a pull request"));
    let reason = denial(&gh.run("gh pr merge 44")).unwrap();
    assert!(reason.contains("could not read"), "{reason}");
}

#[test]
fn input_that_is_not_hook_json_is_a_non_blocking_error() {
    let run = xtask_with(&["hook", "merge-guard"], "not json", &[]);
    // Exit 2 would block every Bash call; any other failure only shows the error.
    assert_eq!(run.0.status.code(), Some(1), "{}", run.stderr());
}
