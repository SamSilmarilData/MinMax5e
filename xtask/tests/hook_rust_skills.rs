//! `cargo xtask hook rust-skills` as a process: Claude Code's `PreToolUse` JSON for an Edit,
//! Write or Bash call on stdin, against a git tree holding the repo's own
//! `xtask/rust-skills.toml`, with the session state under a temporary `TMPDIR`. Also checks
//! that `.claude/settings.json` registers the hooks, `rust-skills` on Bash too, and denies
//! exactly the mapping's `[[skip]]` rules.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::collections::BTreeSet;

use common::{TempTree, XtaskRun, repo_root, xtask_with};
use serde_json::{Value, json};

const MAPPING: &str = "xtask/rust-skills.toml";
const M05: &str = "rust-skills:m05-type-driven";
const M06: &str = "rust-skills:m06-error-handling";
const M10: &str = "rust-skills:m10-performance";
const ALL: [&str; 3] = [M05, M06, M10];
/// No suggestion.
const NONE: [&str; 0] = [];

/// A seeded repository and a temporary directory for the hook's session state.
struct Repo {
    tree: TempTree,
    tmp: TempTree,
}

impl Repo {
    fn new() -> Self {
        let tree = TempTree::git();
        let mapping = std::fs::read_to_string(repo_root().join(MAPPING)).unwrap();
        tree.write(MAPPING, mapping);
        Self {
            tree,
            tmp: TempTree::new(),
        }
    }

    fn abs(&self, rel: &str) -> String {
        self.tree.path().join(rel).to_str().unwrap().to_owned()
    }

    fn run(&self, session: &str, tool: &str, input: &Value) -> XtaskRun {
        let payload = json!({
            "session_id": session,
            "transcript_path": "/Users/dev/.claude/projects/-repo/session.jsonl",
            "cwd": self.tree.path(),
            "permission_mode": "acceptEdits",
            "hook_event_name": "PreToolUse",
            "tool_name": tool,
            "tool_input": input,
            "tool_use_id": "toolu_01ABCDEF"
        });
        let root = self.tree.path().to_str().unwrap();
        xtask_with(
            &["hook", "rust-skills", "--root", root],
            &payload.to_string(),
            &[("TMPDIR", self.tmp.path().as_os_str())],
        )
    }

    fn edit(&self, session: &str, rel: &str, old: &str, new: &str) -> Vec<&'static str> {
        let input = json!({
            "file_path": self.abs(rel),
            "old_string": old,
            "new_string": new,
            "replace_all": false
        });
        suggested(&self.run(session, "Edit", &input))
    }

    fn write(&self, session: &str, rel: &str, content: &str) -> Vec<&'static str> {
        let input = json!({ "file_path": self.abs(rel), "content": content });
        suggested(&self.run(session, "Write", &input))
    }

    fn bash(&self, session: &str, command: &str) -> Vec<&'static str> {
        let input = json!({ "command": command, "description": "Edit a file" });
        suggested(&self.run(session, "Bash", &input))
    }
}

#[test]
fn a_bash_write_to_a_tracked_rs_file_suggests_its_skills() {
    let repo = Repo::new();
    repo.tree
        .track("crates/mm-engine/src/tape.rs", "pub enum TapeError {}\n");
    let heredoc = "python3 - <<'EOF'\np = 'crates/mm-engine/src/tape.rs'\ns = open(p).read()\n\
                   open(p, 'w').write(s.replace('a', 'b'))\nEOF";
    assert_eq!(repo.bash("py", heredoc), [M05, M06]);
    assert_eq!(repo.bash("py", heredoc), NONE);
    let abs = repo.abs("crates/mm-engine/src/tape.rs");
    for (i, command) in [
        "sed -i '' 's/a/b/' crates/mm-engine/src/tape.rs".to_owned(),
        "perl -pi -e 's/\\ba\\b/b/' crates/mm-engine/src/tape.rs".to_owned(),
        format!("cat > {abs} <<'EOF'\npub struct Tape;\nEOF"),
        "printf 'x' | tee -a crates/mm-engine/src/tape.rs".to_owned(),
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(
            repo.bash(&format!("form-{i}"), command),
            [M05, M06],
            "{command}"
        );
    }
}

#[test]
fn a_bash_read_or_a_write_to_an_untracked_rs_file_suggests_nothing() {
    let repo = Repo::new();
    repo.tree
        .track("crates/mm-engine/src/tape.rs", "pub struct Tape;\n");
    repo.tree
        .write("crates/mm-core/src/scratch.rs", "pub struct Id;\n");
    for command in [
        "cat crates/mm-engine/src/tape.rs",
        "sed -n '1,20p' crates/mm-engine/src/tape.rs 2>/dev/null",
        "grep -n 'fn x() ->' crates/mm-engine/src/tape.rs 2>&1 | head",
        "cargo test -p mm-engine > /dev/null",
        "sed -i '' 's/a/b/' crates/mm-core/src/scratch.rs",
        "sed -i '' 's/a/b/' docs/notes.md",
    ] {
        assert_eq!(repo.bash("read", command), NONE, "{command}");
    }
}

/// The mapped skills the hook's context names, in the order of [`ALL`].
fn suggested(run: &XtaskRun) -> Vec<&'static str> {
    run.assert_ok();
    let out = run.stdout();
    if out.trim().is_empty() {
        return Vec::new();
    }
    let answer: Value = serde_json::from_str(&out).unwrap();
    let specific = &answer["hookSpecificOutput"];
    assert_eq!(specific["hookEventName"], "PreToolUse", "{out}");
    assert!(specific.get("permissionDecision").is_none(), "{out}");
    let context = specific["additionalContext"].as_str().unwrap();
    assert!(context.contains("Skill tool"), "{context}");
    ALL.into_iter()
        .filter(|skill| context.contains(skill))
        .collect()
}

#[test]
fn a_domain_type_file_suggests_m05_once_per_session() {
    let repo = Repo::new();
    repo.tree
        .write("crates/mm-core/src/id.rs", "pub struct Id(u32);\n");
    assert_eq!(
        repo.edit("s1", "crates/mm-core/src/id.rs", "u32", "u64"),
        [M05]
    );
    assert_eq!(
        repo.edit("s1", "crates/mm-core/src/id.rs", "u64", "u32"),
        NONE
    );
    assert_eq!(
        repo.write("s1", "crates/mm-load/src/lib.rs", "//! Load.\n"),
        NONE
    );
    // Another session starts afresh.
    assert_eq!(
        repo.edit("s2", "crates/mm-core/src/id.rs", "u32", "u64"),
        [M05]
    );
}

#[test]
fn each_domain_type_path_suggests_m05() {
    let repo = Repo::new();
    for (session, rel) in [
        "crates/mm-core/src/kind.rs",
        "crates/mm-rules-2024/src/lib.rs",
        "crates/mm-load/src/lib.rs",
        "crates/mm-engine/src/kit.rs",
        "crates/mm-engine/src/turn.rs",
        "crates/mm-engine/src/tape/moments.rs",
    ]
    .into_iter()
    .enumerate()
    {
        let session = format!("path-{session}");
        assert_eq!(repo.write(&session, rel, "//! Doc.\n"), [M05], "{rel}");
    }
}

#[test]
fn other_files_suggest_nothing() {
    let repo = Repo::new();
    for rel in [
        "crates/mm-engine/tests/tape.rs",
        "crates/mm-engine/src_old/kit.rs",
        "crates/mm-dice/src/lib.rs",
        "crates/mm-core/Cargo.toml",
        "README.md",
    ] {
        assert_eq!(repo.write("other", rel, "x\n"), NONE, "{rel}");
    }
    // A file outside the repository.
    let outside = TempTree::new();
    let path = outside.path().join("crates/mm-core/src/lib.rs");
    let input = json!({ "file_path": path, "content": "//! Doc.\n" });
    assert_eq!(suggested(&repo.run("other", "Write", &input)), NONE);
}

#[test]
fn a_file_defining_an_error_enum_suggests_m06() {
    let repo = Repo::new();
    let defines = "pub enum PmfError {\n    Empty,\n}\n";
    repo.tree.write("crates/mm-dice/src/pmf.rs", defines);
    assert_eq!(
        repo.edit(
            "e1",
            "crates/mm-dice/src/pmf.rs",
            "Empty",
            "Empty, Negative"
        ),
        [M06]
    );
    // An enum nested in a module counts; one named otherwise does not.
    let nested = "mod inner {\n    pub enum LoadError {}\n}\n";
    assert_eq!(repo.write("e2", "crates/mm-dice/src/a.rs", nested), [M06]);
    let plain = "pub enum Errors {}\npub struct LaneError;\n";
    assert_eq!(repo.write("e3", "crates/mm-dice/src/b.rs", plain), NONE);
}

#[test]
fn an_edit_that_adds_an_error_enum_suggests_m06() {
    let repo = Repo::new();
    repo.tree
        .write("crates/mm-dice/src/lanes.rs", "pub struct Lanes;\n");
    let new = "pub struct Lanes;\n\npub enum LanesError {}";
    assert_eq!(
        repo.edit(
            "add",
            "crates/mm-dice/src/lanes.rs",
            "pub struct Lanes;",
            new
        ),
        [M06]
    );
}

#[test]
fn a_bench_file_suggests_m10() {
    let repo = Repo::new();
    let bench = "fn main() {}\n";
    assert_eq!(
        repo.write("b1", "crates/mm-dice/benches/pmf.rs", bench),
        [M10]
    );
    assert_eq!(
        repo.write("b1", "crates/mm-engine/benches/trace.rs", bench),
        NONE
    );
}

#[test]
fn a_file_in_two_areas_suggests_both_and_each_only_once() {
    let repo = Repo::new();
    let build = "pub enum BuildError {}\n";
    assert_eq!(
        repo.write("both", "crates/mm-core/src/build.rs", build),
        [M05, M06]
    );
    assert_eq!(
        repo.write("both", "crates/mm-dice/src/x.rs", "pub enum XError {}\n"),
        NONE
    );
}

#[test]
fn the_hook_fails_without_blocking_when_the_mapping_is_missing() {
    let repo = Repo::new();
    std::fs::remove_file(repo.tree.path().join(MAPPING)).unwrap();
    let input = json!({ "file_path": repo.abs("crates/mm-core/src/id.rs"), "content": "" });
    let run = repo.run("missing", "Write", &input);
    assert_eq!(run.0.status.code(), Some(1), "{}", run.stderr());
    assert!(run.stderr().contains(MAPPING), "{}", run.stderr());
}

/// The project settings, parsed.
fn settings() -> Value {
    let text = std::fs::read_to_string(repo_root().join(".claude/settings.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn the_settings_deny_exactly_the_skip_rules() {
    let mapping: toml::Table =
        toml::from_str(&std::fs::read_to_string(repo_root().join(MAPPING)).unwrap()).unwrap();
    let skipped: BTreeSet<&str> = mapping["skip"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|entry| entry["rules"].as_array().unwrap())
        .map(|rule| rule.as_str().unwrap())
        .collect();
    let settings = settings();
    let denied: BTreeSet<&str> = settings["permissions"]["deny"]
        .as_array()
        .unwrap()
        .iter()
        .map(|rule| rule.as_str().unwrap())
        .collect();
    assert_eq!(denied, skipped);
    for suggested in ALL {
        assert!(!denied.contains(format!("Skill({suggested})").as_str()));
    }
}

#[test]
fn the_settings_register_the_hooks() {
    let settings = settings();
    // Each hook of every event, with its group's matcher.
    let all: Vec<(&str, &str)> = settings["hooks"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|groups| groups.as_array().unwrap())
        .flat_map(|group| {
            let matcher = group["matcher"].as_str().unwrap_or_default();
            group["hooks"]
                .as_array()
                .unwrap()
                .iter()
                .map(move |hook| (matcher, hook["command"].as_str().unwrap()))
        })
        .collect();
    let command_for = |matcher: &str| -> Vec<&str> {
        all.iter()
            .filter(|(m, _)| *m == matcher)
            .map(|(_, command)| *command)
            .collect()
    };
    // Every hook goes through the wrapper, so none fails while xtask is mid-edit.
    for (_, command) in &all {
        assert!(
            command.starts_with("\"$CLAUDE_PROJECT_DIR\"/xtask/hook.sh "),
            "{command}"
        );
    }
    let bash = command_for("Bash");
    assert!(
        bash.iter()
            .any(|c| c.ends_with("/xtask/hook.sh merge-guard")),
        "{bash:?}"
    );
    // Bash filters on `.rs` in the wrapper, where a heredoc's body is visible.
    assert!(
        bash.iter()
            .any(|c| c.ends_with("/xtask/hook.sh rust-skills .rs")),
        "{bash:?}"
    );
    let edits = command_for("Edit|Write");
    assert!(
        edits
            .iter()
            .any(|c| c.ends_with("/xtask/hook.sh rust-skills")),
        "{edits:?}"
    );
}

/// Runs `xtask/hook.sh` with `args` on `input`, as Claude Code runs it from this repository,
/// with the session state under `tmp`.
fn wrapper(args: &[&str], input: &Value, tmp: &TempTree) -> XtaskRun {
    use std::io::Write as _;
    let root = repo_root();
    // The wrapper builds xtask first, which may re-link the binary other tests spawn.
    let _binary = common::rebuilding_xtask();
    let mut child = std::process::Command::new(root.join("xtask/hook.sh"))
        .args(args)
        .env("CLAUDE_PROJECT_DIR", &root)
        .env("TMPDIR", tmp.path())
        .env_remove("CI")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let payload = json!({ "session_id": "wrapper", "tool_input": input });
    child
        .stdin
        .take()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    XtaskRun(child.wait_with_output().unwrap())
}

#[test]
fn the_wrapper_skips_input_without_its_filter_and_passes_the_rest_to_xtask() {
    // The wrapper runs from this repository, so it reads the live mapping and file:
    // `tape.rs` lies under m05's `crates/mm-engine/src` path and defines no `…Error`
    // enum, so it suggests m05 alone.
    let tmp = TempTree::new();
    let tape = repo_root().join("crates/mm-engine/src/tape.rs");
    let unrelated = json!({ "command": "git status" });
    let run = wrapper(&["rust-skills", ".rs"], &unrelated, &tmp);
    run.assert_ok();
    assert!(run.stdout().is_empty(), "{}", run.stdout());

    // The path is only in the heredoc's body, as in #95's edits.
    let heredoc = format!("python3 - <<'EOF'\np = '{}'\nEOF", tape.display());
    let command = json!({ "command": heredoc });
    assert_eq!(
        suggested(&wrapper(&["rust-skills", ".rs"], &command, &tmp)),
        [M05]
    );
}
