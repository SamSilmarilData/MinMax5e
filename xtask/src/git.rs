//! Reading tracked files from the git index.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// A file in the repository: its path relative to the root, and its contents.
#[derive(Debug)]
pub struct RepoFile {
    pub path: String,
    pub contents: Vec<u8>,
}

/// Every file in the index of the repository at `root`, with its staged contents.
///
/// Staged contents, not the working copy, because they are what a commit records:
/// the pre-commit hook must see exactly that.
pub fn tracked_files(root: &Path) -> Result<Vec<RepoFile>> {
    // Each entry is "<mode> <object> <stage>\t<path>".
    let mut entries = Vec::new();
    for entry in ls_files(root, &["--stage"])? {
        let (meta, path) = entry
            .split_once('\t')
            .context("unexpected git ls-files output")?;
        let mut fields = meta.split(' ');
        let mode = fields.next().unwrap_or_default();
        let object = fields.next().context("unexpected git ls-files output")?;
        if mode == "160000" {
            continue; // a submodule has no blob
        }
        entries.push((object.to_owned(), path.to_owned()));
    }
    // A conflicted path appears once per stage; scan each blob, report the path once per hit.
    entries.dedup();

    let blobs = read_blobs(root, entries.iter().map(|(object, _)| object.as_str()))?;
    Ok(entries
        .into_iter()
        .zip(blobs)
        .map(|((_, path), contents)| RepoFile { path, contents })
        .collect())
}

fn read_blobs<'a>(root: &Path, objects: impl Iterator<Item = &'a str>) -> Result<Vec<Vec<u8>>> {
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context("running git cat-file")?;

    let mut request = String::new();
    for object in objects {
        request.push_str(object);
        request.push('\n');
    }
    let count = request.lines().count();
    let mut stdin = child.stdin.take().context("git cat-file stdin")?;
    // Written from a thread so a full stdout pipe cannot deadlock us.
    let writer = std::thread::spawn(move || stdin.write_all(request.as_bytes()));

    let mut out = BufReader::new(child.stdout.take().context("git cat-file stdout")?);
    let mut blobs = Vec::with_capacity(count);
    for _ in 0..count {
        // Header: "<object> <type> <size>\n", then the contents, then "\n".
        let mut header = String::new();
        out.read_line(&mut header)?;
        let size: usize = header
            .trim_end()
            .rsplit(' ')
            .next()
            .and_then(|s| s.parse().ok())
            .with_context(|| format!("unexpected git cat-file header {header:?}"))?;
        let mut contents = vec![0; size];
        out.read_exact(&mut contents)?;
        let mut newline = [0; 1];
        out.read_exact(&mut newline)?;
        blobs.push(contents);
    }

    writer
        .join()
        .map_err(|_| anyhow::anyhow!("git cat-file writer panicked"))??;
    if !child.wait()?.success() {
        bail!("git cat-file failed");
    }
    Ok(blobs)
}

/// Every tracked file of the repository at `root`, with its contents in the working tree,
/// staged or not. A tracked file deleted from the working tree is left out.
pub fn working_files(root: &Path) -> Result<Vec<RepoFile>> {
    let mut paths = ls_files(root, &[])?;
    // A conflicted path appears once per stage.
    paths.dedup();
    let mut files = Vec::new();
    for path in paths {
        // A submodule is a directory, and a deleted file is gone: neither reads.
        if let Ok(contents) = std::fs::read(root.join(&path)) {
            files.push(RepoFile { path, contents });
        }
    }
    Ok(files)
}

/// Files in the working tree that git neither tracks nor ignores, with their contents.
pub fn untracked_files(root: &Path) -> Result<Vec<RepoFile>> {
    let mut files = Vec::new();
    for path in ls_files(root, &["--others", "--exclude-standard"])? {
        // A file can vanish between listing and reading; skip it rather than fail.
        if let Ok(contents) = std::fs::read(root.join(&path)) {
            files.push(RepoFile { path, contents });
        }
    }
    Ok(files)
}

/// Runs `git ls-files -z` with `args` in `root` and returns its entries.
fn ls_files(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    let output = Command::new("git")
        .arg("ls-files")
        .args(args)
        .arg("-z")
        .current_dir(root)
        .output()
        .context("running git ls-files")?;
    if !output.status.success() {
        bail!(
            "git ls-files {} failed in {}: {}",
            args.join(" "),
            root.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(nul_separated(&output.stdout))
}

/// What `git args` prints on stdout, run in `dir`; fails when git fails, naming its stderr.
pub fn stdout(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .with_context(|| format!("running git {}", args.join(" ")))?;
    if !output.status.success() {
        bail!(
            "git {} failed in {}: {}",
            args.join(" "),
            dir.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    String::from_utf8(output.stdout).context("git's output is not UTF-8")
}

/// The tracked paths at `root` whose working-tree contents differ from their staged ones.
pub fn unstaged_paths(root: &Path) -> Result<Vec<String>> {
    Ok(nul_separated(
        stdout(root, &["diff", "--name-only", "-z"])?.as_bytes(),
    ))
}

/// The paths a commit at `root` would change: those whose staged contents differ from HEAD.
pub fn staged_paths(root: &Path) -> Result<Vec<String>> {
    let output = Command::new("git")
        .args(["diff", "--cached", "--name-only", "-z"])
        .current_dir(root)
        .output()
        .context("running git diff --cached")?;
    if !output.status.success() {
        bail!(
            "git diff --cached failed in {}: {}",
            root.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(nul_separated(&output.stdout))
}

/// Whether git tracks `path`, relative to the root of the repository at `root`.
pub fn is_tracked(root: &Path, path: &str) -> Result<bool> {
    Ok(!ls_files(root, &["--", path])?.is_empty())
}

/// The contents of `path` in the HEAD commit of the repository at `root`, or `None` when HEAD
/// has no such file or there is no commit yet.
pub fn head_contents(root: &Path, path: &str) -> Result<Option<Vec<u8>>> {
    let output = Command::new("git")
        .args(["cat-file", "blob", &format!("HEAD:{path}")])
        .current_dir(root)
        .output()
        .context("running git cat-file")?;
    Ok(output.status.success().then_some(output.stdout))
}

/// The entries of git's `-z` output.
fn nul_separated(stdout: &[u8]) -> Vec<String> {
    stdout
        .split(|&b| b == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| String::from_utf8_lossy(entry).into_owned())
        .collect()
}

/// The main working tree of the repository at `root`: `root` itself, or, when `root` is a
/// linked worktree, the tree whose `.git` directory it shares. `None` when that directory
/// has no working tree around it.
pub fn main_worktree(root: &Path) -> Result<Option<PathBuf>> {
    let output = Command::new("git")
        .args(["rev-parse", "--path-format=absolute", "--git-common-dir"])
        .current_dir(root)
        .output()
        .context("running git rev-parse")?;
    if !output.status.success() {
        bail!(
            "git rev-parse --git-common-dir failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    let common = PathBuf::from(String::from_utf8_lossy(&output.stdout).trim());
    if common.file_name() == Some(".git".as_ref()) {
        Ok(common.parent().map(Path::to_path_buf))
    } else {
        Ok(None)
    }
}

/// The repository's `core.hooksPath` setting, if any.
pub fn hooks_path(root: &Path) -> Result<Option<String>> {
    let output = Command::new("git")
        .args(["config", "--get", "core.hooksPath"])
        .current_dir(root)
        .output()
        .context("running git config")?;
    // `git config --get` exits 1 when the key is unset.
    let value = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Ok((output.status.success() && !value.is_empty()).then_some(value))
}
