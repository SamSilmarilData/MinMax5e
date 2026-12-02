//! `cargo xtask mac-gate` as a process (#129), against a throwaway repository whose `origin`
//! is a local bare one, with fake `gh`, `cargo` and `wasmtime` first on `PATH`. Each fake
//! appends its arguments to a log.
//!
//! The refusals for an unpushed commit and for one no open pull request has as its head run
//! on every host. A gate that gets past them runs only on aarch64 macOS, the host it accepts;
//! the host and wasmtime refusals are unit tests in `xtask/src/mac_gate.rs`.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use std::ffi::OsString;
use std::process::Command;

use common::{TempTree, XtaskRun, xtask_with};
use serde_json::{Value, json};

/// A repository with one commit, which pins wasmtime as `ci.yml` does, and a bare `origin`.
struct Repo {
    tree: TempTree,
    _origin: TempTree,
}

impl Repo {
    fn new() -> Self {
        let origin = TempTree::new();
        origin.run_git(&["init", "--quiet", "--bare"]);
        let tree = TempTree::git();
        tree.track(
            ".github/workflows/ci.yml",
            "      - uses: taiki-e/install-action@v2\n        with:\n          tool: wasmtime@51.0.0\n",
        )
        .commit("first");
        tree.run_git(&["remote", "add", "origin", origin.path().to_str().unwrap()]);
        Self {
            tree,
            _origin: origin,
        }
    }

    fn push(&self) {
        self.tree
            .run_git(&["push", "--quiet", "origin", "HEAD:refs/heads/129-gate"]);
    }

    fn head(&self) -> String {
        let output = Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(self.tree.path())
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }
}

/// A directory of fake tools. `gh pr list` prints `pulls`; `gh pr checks` prints
/// `checks.json`, which [`Fakes::with_checks`] sets and is otherwise empty; `gh api` succeeds.
/// `wasmtime --version` prints `wasmtime_version`. `cargo` runs `cargo_script`, a shell
/// fragment that sees its arguments as `$*`.
struct Fakes {
    dir: TempTree,
}

impl Fakes {
    fn new(pulls: &Value, wasmtime_version: &str, cargo_script: &str) -> Self {
        let dir = TempTree::new();
        dir.write("pulls.json", pulls.to_string());
        dir.write("checks.json", "[]");
        let log = "here=$(dirname \"$0\")\necho \"$*\" >> \"$here/$(basename \"$0\").log\"\n";
        dir.write(
            "gh",
            format!(
                "#!/bin/sh\n{log}if [ \"$1 $2\" = \"pr list\" ]; then cat \"$here/pulls.json\"; fi\n\
                 if [ \"$1 $2\" = \"pr checks\" ]; then cat \"$here/checks.json\"; exit 1; fi\n"
            ),
        );
        dir.write(
            "wasmtime",
            format!("#!/bin/sh\n{log}echo 'wasmtime {wasmtime_version} (0a1b2c3 2025-11-20)'\n"),
        );
        dir.write("cargo", format!("#!/bin/sh\n{log}{cargo_script}\n"));
        #[cfg(unix)]
        for tool in ["gh", "wasmtime", "cargo"] {
            use std::os::unix::fs::PermissionsExt as _;
            let path = dir.path().join(tool);
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self { dir }
    }

    /// Sets what `gh pr checks` prints, as `--json name,bucket,link` does.
    fn with_checks(self, checks: &Value) -> Self {
        self.dir.write("checks.json", checks.to_string());
        self
    }

    fn run(&self, repo: &Repo) -> XtaskRun {
        self.run_with(repo, &[])
    }

    /// Runs the gate with `args` after `--root`.
    fn run_with(&self, repo: &Repo, args: &[&str]) -> XtaskRun {
        let mut path = OsString::from(self.dir.path());
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap_or_default());
        let root = repo.tree.path().to_str().unwrap();
        let mut all = vec!["mac-gate", "--root", root];
        all.extend_from_slice(args);
        xtask_with(&all, "", &[("PATH", &path)])
    }

    /// Each call of `tool`, as its arguments.
    fn calls(&self, tool: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join(format!("{tool}.log")))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// The open pull requests, as `gh pr list --json number,headRefOid` prints them.
fn pulls(heads: &[&str]) -> Value {
    Value::Array(
        heads
            .iter()
            .zip(40..)
            .map(|(head, number)| json!({ "number": number, "headRefOid": head }))
            .collect(),
    )
}

#[test]
fn an_unpushed_commit_is_refused_and_nothing_runs() {
    let repo = Repo::new();
    let fakes = Fakes::new(&pulls(&[]), "51.0.0", "exit 0");
    let run = fakes.run(&repo);
    run.assert_fails_with(&["is not pushed", &repo.head()]);
    assert!(
        fakes.calls("cargo").is_empty(),
        "{:?}",
        fakes.calls("cargo")
    );
    assert!(
        !fakes.calls("gh").iter().any(|call| call.starts_with("api")),
        "{:?}",
        fakes.calls("gh")
    );
}

#[test]
fn a_commit_no_open_pull_request_has_as_its_head_is_refused() {
    let repo = Repo::new();
    repo.push();
    let other = "0123456789abcdef0123456789abcdef01234567";
    let fakes = Fakes::new(&pulls(&[other]), "51.0.0", "exit 0");
    let run = fakes.run(&repo);
    run.assert_fails_with(&["not the head of an open pull request"]);
    assert!(!run.stderr().contains("is not pushed"), "{}", run.stderr());
    assert!(
        fakes.calls("cargo").is_empty(),
        "{:?}",
        fakes.calls("cargo")
    );
}

#[test]
fn a_commit_whose_ci_already_failed_is_refused_naming_the_check() {
    let repo = Repo::new();
    repo.push();
    let link = "https://github.com/o/r/actions/runs/9/job/1";
    let checks = json!([
        { "name": "repo guards", "bucket": "pass", "link": "" },
        { "name": "fmt and clippy", "bucket": "fail", "link": link }
    ]);
    let fakes = Fakes::new(&pulls(&[&repo.head()]), "51.0.0", "exit 0").with_checks(&checks);
    let run = fakes.run(&repo);
    run.assert_fails_with(&["CI failed", "fmt and clippy", link]);
    assert!(!run.stderr().contains("repo guards"), "{}", run.stderr());
    assert!(
        fakes.calls("cargo").is_empty(),
        "{:?}",
        fakes.calls("cargo")
    );
    assert!(
        fakes
            .calls("gh")
            .iter()
            .any(|call| call.starts_with("pr checks 40 ")),
        "{:?}",
        fakes.calls("gh")
    );
}

/// The three steps `mac-gate` runs, as `cargo`'s arguments. Only the aarch64 macOS tests
/// read them, so other hosts compile them out with those tests.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const STEPS: [&str; 3] = [
    "test --workspace --locked --no-fail-fast",
    "xtask xhash",
    "test --locked --package xtask --test xhash -- --ignored",
];

#[test]
fn a_pull_request_that_is_not_open_is_refused_and_nothing_runs() {
    let repo = Repo::new();
    repo.push();
    let fakes = Fakes::new(&pulls(&[&repo.head()]), "51.0.0", "exit 0");
    let run = fakes.run_with(&repo, &["--pr", "41"]);
    run.assert_fails_with(&["no open pull request #41"]);
    assert!(
        fakes.calls("cargo").is_empty(),
        "{:?}",
        fakes.calls("cargo")
    );
}

/// `--pr` gates that pull request's head, wherever the repository's HEAD is: a spec's
/// integration branch is built in worktrees, not checked out at the root.
#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn a_named_pull_request_is_gated_at_its_head_wherever_head_is() {
    let repo = Repo::new();
    repo.push();
    let tested = repo.head();
    // The root moves on to a commit no pull request has, as its own branch can.
    repo.tree.run_git(&[
        "-c",
        "user.name=t",
        "-c",
        "user.email=t@example.invalid",
        "commit",
        "--quiet",
        "--no-verify",
        "--allow-empty",
        "-m",
        "unpushed",
    ]);
    let fakes = Fakes::new(&pulls(&[&tested]), "51.0.0", "exit 0");
    fakes.run_with(&repo, &["--pr", "40"]).assert_ok();
    assert_eq!(fakes.calls("cargo"), STEPS);
    let posts: Vec<String> = fakes
        .calls("gh")
        .into_iter()
        .filter(|call| call.starts_with("api"))
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].contains(&format!("statuses/{tested} ")),
        "{posts:?}"
    );
}

#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn a_passing_gate_posts_success_to_the_commit_it_tested_from_a_clean_checkout() {
    let repo = Repo::new();
    repo.push();
    let tested = repo.head();
    // Neither an untracked file nor an uncommitted edit reaches the checkout.
    repo.tree.write("untracked.txt", "x");
    repo.tree.write(".github/workflows/ci.yml", "edited");
    // The first step moves the repository's HEAD on, as a commit made meanwhile would.
    let root = repo.tree.path().to_str().unwrap();
    let script = format!(
        "test -e untracked.txt && exit 3\n\
         grep -q wasmtime@ .github/workflows/ci.yml || exit 4\n\
         if [ \"$1\" = test ] && [ \"$2\" = --workspace ]; then \
         git -C '{root}' -c user.name=t -c user.email=t@example.invalid \
         commit --quiet --no-verify --allow-empty -m later; fi\n\
         exit 0"
    );
    let fakes = Fakes::new(&pulls(&[&tested]), "51.0.0", &script);
    fakes.run(&repo).assert_ok();
    assert_eq!(fakes.calls("cargo"), STEPS);
    assert_ne!(repo.head(), tested);
    let posts: Vec<String> = fakes
        .calls("gh")
        .into_iter()
        .filter(|call| call.starts_with("api"))
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].starts_with(&format!(
            "api --method POST repos/{{owner}}/{{repo}}/statuses/{tested} \
             -f state=success -f context=mac-gate"
        )),
        "{posts:?}"
    );
}

#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn a_failing_step_posts_failure_stops_and_exits_non_zero() {
    let repo = Repo::new();
    repo.push();
    let tested = repo.head();
    let script = "if [ \"$1 $2\" = \"xtask xhash\" ]; then exit 1; fi\nexit 0";
    let fakes = Fakes::new(&pulls(&[&tested]), "51.0.0", script);
    fakes.run(&repo).assert_fails_with(&["xtask xhash"]);
    assert_eq!(fakes.calls("cargo"), STEPS[..2]);
    let posts: Vec<String> = fakes
        .calls("gh")
        .into_iter()
        .filter(|call| call.starts_with("api"))
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].contains(&format!(
            "statuses/{tested} -f state=failure -f context=mac-gate"
        )),
        "{posts:?}"
    );
}

#[test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn a_second_run_keeps_the_build_directory_and_cleans_the_rest() {
    let repo = Repo::new();
    repo.push();
    // The first run leaves a build and a stray file in the checkout, and records where it ran.
    // `CARGO_TARGET_DIR` stays unset: `mac_gate`'s module doc, step 3, says why.
    let first = "test -z \"$CARGO_TARGET_DIR\" || exit 5\n\
                 mkdir -p target && touch target/built stray.txt\n\
                 pwd >> \"$(dirname \"$0\")/where.log\"\nexit 0";
    let fakes = Fakes::new(&pulls(&[&repo.head()]), "51.0.0", first);
    fakes.run(&repo).assert_ok();
    repo.tree.track("second.txt", "y").commit("second");
    repo.push();
    let second = "test -e target/built || exit 6\ntest -e stray.txt && exit 7\n\
                  test -e second.txt || exit 8\n\
                  pwd >> \"$(dirname \"$0\")/where.log\"\nexit 0";
    let again = Fakes::new(&pulls(&[&repo.head()]), "51.0.0", second);
    again.run(&repo).assert_ok();
    let read = |fakes: &Fakes| std::fs::read_to_string(fakes.dir.path().join("where.log")).unwrap();
    assert_eq!(read(&fakes).lines().next(), read(&again).lines().next());
}
