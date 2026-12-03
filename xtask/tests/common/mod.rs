//! Helpers for running `xtask` as a process against seeded temporary trees.

#![allow(dead_code, reason = "each test binary uses a different subset")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

/// A temporary directory, deleted on drop.
pub struct TempTree {
    root: PathBuf,
}

impl TempTree {
    pub fn new() -> Self {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("xtask-test-{}-{n}", std::process::id()));
        if root.exists() {
            std::fs::remove_dir_all(&root).unwrap();
        }
        std::fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    /// A git repository; files written with `track` are added to the index.
    pub fn git() -> Self {
        let tree = Self::new();
        tree.run_git(&["init", "--quiet"]);
        tree
    }

    pub fn path(&self) -> &Path {
        &self.root
    }

    pub fn write(&self, rel: &str, contents: impl AsRef<[u8]>) -> &Self {
        let path = self.root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
        self
    }

    /// Writes a file and adds it to the git index.
    pub fn track(&self, rel: &str, contents: impl AsRef<[u8]>) -> &Self {
        self.write(rel, contents);
        self.run_git(&["add", "--force", rel]);
        self
    }

    /// Commits everything staged, with a fixed test identity.
    pub fn commit(&self, message: &str) -> &Self {
        self.run_git(&[
            "-c",
            "user.name=xtask test",
            "-c",
            "user.email=xtask@example.invalid",
            "commit",
            "--quiet",
            "--no-verify",
            "-m",
            message,
        ]);
        self
    }

    pub fn run_git(&self, args: &[&str]) {
        let status = Command::new("git")
            .args(args)
            .current_dir(&self.root)
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?} failed");
    }
}

impl Drop for TempTree {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A `[package]` section for a throwaway crate, followed by `rest` (more fields or sections).
/// It is unpublished and MIT unless `rest` says otherwise.
pub fn package_manifest(name: &str, rest: &str) -> String {
    format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n{rest}")
}

/// The usual workspace-member fields: unpublished and MIT.
pub const MEMBER_FIELDS: &str = "publish = false\nlicense = \"MIT\"\n";

/// Every file and directory under `dir`, recursively.
pub fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(walk(&path));
        }
        found.push(path);
    }
    found
}

/// Guards `CARGO_BIN_EXE_xtask`, `target/debug/xtask`. `xtask/hook.sh` runs `cargo build
/// --package xtask`, which re-links that file whenever the last build had other features (a
/// workspace test build does), and a spawn in that window finds no file: #160's run of
/// `hook_rust_skills` failed so, once in about twelve after a workspace build. A test that
/// runs the wrapper holds [`rebuilding_xtask`]; every spawn of the binary holds [`spawning_xtask`].
static XTASK_BINARY: RwLock<()> = RwLock::new(());

/// Held while spawning the xtask binary.
pub fn spawning_xtask() -> RwLockReadGuard<'static, ()> {
    XTASK_BINARY.read().unwrap_or_else(PoisonError::into_inner)
}

/// Held while something may rebuild the xtask binary.
pub fn rebuilding_xtask() -> RwLockWriteGuard<'static, ()> {
    XTASK_BINARY.write().unwrap_or_else(PoisonError::into_inner)
}

/// The repository root: the parent of the xtask crate's directory.
pub fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Runs the xtask binary with the given arguments.
pub fn xtask(args: &[&str]) -> XtaskRun {
    // CI changes what xtask prints, so tests run as if outside CI.
    let _binary = spawning_xtask();
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .env_remove("CI")
        .output()
        .unwrap();
    XtaskRun(output)
}

/// The exit status and output of one `xtask` process.
pub struct XtaskRun(pub Output);

impl XtaskRun {
    pub fn stdout(&self) -> String {
        String::from_utf8_lossy(&self.0.stdout).into_owned()
    }

    pub fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.0.stderr).into_owned()
    }

    #[track_caller]
    pub fn assert_ok(&self) -> &Self {
        assert!(
            self.0.status.success(),
            "expected success\n--- stdout\n{}\n--- stderr\n{}",
            self.stdout(),
            self.stderr()
        );
        self
    }

    /// Asserts failure and that the combined output contains every needle.
    #[track_caller]
    pub fn assert_fails_with(&self, needles: &[&str]) -> &Self {
        let all = format!("{}{}", self.stdout(), self.stderr());
        assert!(!self.0.status.success(), "expected failure\n{all}");
        for needle in needles {
            assert!(all.contains(needle), "output lacks {needle:?}\n{all}");
        }
        self
    }
}

/// `{@` built at runtime, so this file never contains 5e.tools tag markup itself.
pub fn tag(name_and_rest: &str) -> String {
    format!("{{{}{name_and_rest}", '@')
}

/// Runs the xtask binary with `stdin` on its standard input and `env` added to its
/// environment, as Claude Code runs a hook.
pub fn xtask_with(args: &[&str], stdin: &str, env: &[(&str, &std::ffi::OsStr)]) -> XtaskRun {
    use std::io::Write as _;
    let binary = spawning_xtask();
    let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .env_remove("CI")
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    drop(binary);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    XtaskRun(child.wait_with_output().unwrap())
}
