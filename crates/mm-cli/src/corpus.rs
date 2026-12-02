//! `mm-cli lock`, `fetch` and `import`: the Corpus from a folder into the cache, and from
//! the cache into a Rules Pack's records (spec #150). The pipeline is `mm-import`'s; this
//! module holds the native side: the cache directory, the folder adapter of its
//! [`Fetcher`] port, and the files it writes.
//!
//! The cache is `directories`' cache directory for `minmax5e`, or `MINMAX5E_CACHE` in its
//! place, which is refused when it lies inside a git working tree (ADR-0028's amendment).
//! It holds `corpus/<lockhash>/`, the locked files at their repository paths, and
//! `packs/<lockhash>/2024/records/`, the records `import` writes, which `--pack-dir`
//! reads.
//!
//! Output names files, keys, Content IDs and counts, never Corpus text (spec #150, story
//! 33).

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use mm_import::{Fetcher, Lock, REPOSITORY, RULESET_2024, Report, Rulesets};

/// The environment variable that moves the cache.
const CACHE_VAR: &str = "MINMAX5E_CACHE";

#[derive(Debug, clap::Args)]
pub struct LockArgs {
    /// The root of a `5etools-src` checkout (or a corpus in its layout) to hash.
    #[arg(long)]
    from: PathBuf,
    /// The release tag the folder holds.
    #[arg(long)]
    tag: String,
    /// The full commit SHA the tag names.
    #[arg(long)]
    commit: String,
    /// The repository the release comes from.
    #[arg(long, default_value = REPOSITORY)]
    repository: String,
    /// Where to write the lock.
    #[arg(long)]
    out: PathBuf,
}

#[derive(Debug, clap::Args)]
pub struct FetchArgs {
    /// The lock naming the files and their sha256.
    #[arg(long, default_value = "upstream.lock.toml")]
    lock: PathBuf,
    /// A local `5etools-src` checkout (or a corpus in its layout) to copy the files from.
    #[arg(long)]
    from: PathBuf,
}

#[derive(Debug, clap::Args)]
pub struct ImportArgs {
    /// The lock whose fetched Corpus to import.
    #[arg(long, default_value = "upstream.lock.toml")]
    lock: PathBuf,
    /// The source allowlist (ADR-0030).
    #[arg(long, default_value = "rulesets.toml")]
    rulesets: PathBuf,
}

/// The folder adapter: Corpus files read from a directory in the repository's layout.
struct Folder<'a>(&'a Path);

impl Fetcher for Folder<'_> {
    fn fetch(&self, path: &str) -> Result<Vec<u8>, Box<dyn Error + Send + Sync>> {
        Ok(fs::read(self.0.join(path))?)
    }
}

/// Writes the lock of `from`'s Corpus files.
pub fn lock(args: &LockArgs) -> Result<String> {
    let mut paths = Vec::new();
    collect_files(&args.from, &args.from, &mut paths)
        .with_context(|| format!("reading {}", args.from.display()))?;
    let lock = Lock::build(
        &args.repository,
        &args.tag,
        &args.commit,
        &Folder(&args.from),
        paths,
    )?;
    fs::write(&args.out, lock.to_toml())
        .with_context(|| format!("writing {}", args.out.display()))?;
    Ok(format!(
        "{} file(s) locked, lock {}\n",
        lock.files.len(),
        lock.hash()
    ))
}

/// Copies the locked files from the folder into the cache's `corpus/<lockhash>/`, each
/// checked against the lock. A file already there and matching is not read again, so an
/// interrupted fetch resumes.
pub fn fetch(args: &FetchArgs) -> Result<String> {
    let lock = read_lock(&args.lock)?;
    let corpus = cache_dir()?.join("corpus").join(lock.hash());
    let (source, cached) = (Folder(&args.from), Folder(&corpus));
    let (mut fetched, mut verified) = (0, 0);
    for file in &lock.files {
        if cached
            .fetch(&file.path)
            .is_ok_and(|bytes| file.verify(&bytes).is_ok())
        {
            verified += 1;
            continue;
        }
        let bytes = file.fetch(&source)?;
        let target = corpus.join(&file.path);
        let partial = target.with_extension("part");
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::write(&partial, bytes).with_context(|| format!("writing {}", partial.display()))?;
        fs::rename(&partial, &target).with_context(|| format!("writing {}", target.display()))?;
        fetched += 1;
    }
    Ok(format!(
        "{fetched} file(s) fetched and verified, {verified} already verified\nCorpus: {}\n",
        corpus.display()
    ))
}

/// Imports the cache's `corpus/<lockhash>/` into `packs/<lockhash>/2024/records/`,
/// replacing what an earlier import wrote there.
pub fn import(args: &ImportArgs) -> Result<String> {
    let lock = read_lock(&args.lock)?;
    let rulesets_text = fs::read_to_string(&args.rulesets)
        .with_context(|| format!("reading {}", args.rulesets.display()))?;
    let rulesets = Rulesets::parse(&rulesets_text)?;
    let cache = cache_dir()?;
    let corpus = cache.join("corpus").join(lock.hash());
    if !corpus.is_dir() {
        bail!(
            "the Corpus for lock {} is not in the cache; run `mm-cli fetch` first",
            lock.hash()
        );
    }
    let import = mm_import::import(&lock, &Folder(&corpus), &rulesets)?;

    let pack = cache.join("packs").join(lock.hash()).join(RULESET_2024);
    let records = pack.join("records");
    if records.exists() {
        fs::remove_dir_all(&records).with_context(|| format!("clearing {}", records.display()))?;
    }
    fs::create_dir_all(&records).with_context(|| format!("creating {}", records.display()))?;
    for (name, text) in import.files() {
        let path = records.join(name);
        fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        "Imported lock {}: {} record(s) for Ruleset {RULESET_2024}",
        lock.hash(),
        import.records.len()
    );
    let mut kinds: Vec<(&str, usize)> = Vec::new();
    for record in &import.records {
        match kinds.last_mut() {
            Some((kind, count)) if *kind == record.id().kind() => *count += 1,
            _ => kinds.push((record.id().kind(), 1)),
        }
    }
    for (kind, count) in kinds {
        let _ = writeln!(out, "  {count:>4} {kind}");
    }
    write_report(&mut out, &import.report);
    let _ = writeln!(out, "Pack: {}", pack.display());
    for record in &import.records {
        let key = record.upstream().map_or("", |u| u.key.as_str());
        let _ = writeln!(out, "  {}  {key}", record.id());
    }
    Ok(out)
}

/// What the import left out of the pack (`mm_import::Report`): a heading with a total
/// for each part, then a count per line. The drift part counts records per unrecognised
/// key.
fn write_report(out: &mut String, report: &Report) {
    fn part<'a>(
        out: &mut String,
        heading: &str,
        lines: impl IntoIterator<Item = (usize, &'a str)>,
    ) {
        let lines: Vec<(usize, &str)> = lines.into_iter().collect();
        let total: usize = lines.iter().map(|(count, _)| count).sum();
        let _ = writeln!(out, "{heading}: {total} record(s)");
        for (count, what) in lines {
            let _ = writeln!(out, "  {count:>4} {what}");
        }
    }
    fn by_name(counts: &BTreeMap<String, usize>) -> impl Iterator<Item = (usize, &str)> {
        counts.iter().map(|(name, count)| (*count, name.as_str()))
    }
    part(
        out,
        "Ruleset 2014, read and not written",
        by_name(&report.ruleset_2014),
    );
    part(
        out,
        "Ignored, source not in rulesets.toml",
        by_name(&report.ignored),
    );
    let dropped = &report.dropped;
    part(
        out,
        "Dropped",
        [
            (
                dropped.synthetic_copies,
                "synthetic copy of a subclass on another class",
            ),
            (dropped.reskins, "reskinned class"),
            (dropped.reskin_subclasses, "subclass of a reskinned class"),
        ],
    );
    let scope = &report.out_of_scope;
    part(
        out,
        "Out of the class scope",
        [(scope.classes, "class"), (scope.subclasses, "subclass")],
    );
    part(out, "Drift, keys not recognised", by_name(&report.drift));
}

fn read_lock(path: &Path) -> Result<Lock> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Lock::parse(&text).with_context(|| format!("reading {}", path.display()))
}

/// The cache directory: `MINMAX5E_CACHE` if set, refused inside a git working tree, else
/// the platform's cache directory for `minmax5e`.
fn cache_dir() -> Result<PathBuf> {
    match std::env::var_os(CACHE_VAR).filter(|v| !v.is_empty()) {
        Some(value) => {
            let path = std::path::absolute(PathBuf::from(value))
                .with_context(|| format!("resolving {CACHE_VAR}"))?;
            if let Some(tree) = working_tree_holding(&path) {
                bail!(
                    "{CACHE_VAR} is {}, inside a git working tree ({}); the Corpus must stay \
                     outside every working tree, where no commit can pick it up (ADR-0028)",
                    path.display(),
                    tree.display()
                );
            }
            Ok(path)
        }
        None => directories::ProjectDirs::from_path(PathBuf::from("minmax5e"))
            .map(|dirs| dirs.cache_dir().to_path_buf())
            .context("this platform has no cache directory; set MINMAX5E_CACHE"),
    }
}

/// The git working tree `path` lies in, if any: the nearest directory at or above it
/// holding `.git`, a directory or (in a linked worktree) a file. Symbolic links in the
/// part of `path` that exists are resolved first.
fn working_tree_holding(path: &Path) -> Option<PathBuf> {
    let existing = path.ancestors().find(|a| a.exists())?;
    let resolved = existing.canonicalize().ok()?;
    resolved
        .ancestors()
        .find(|a| a.join(".git").exists())
        .map(Path::to_path_buf)
}

/// Every file under `dir`, as a `/`-separated path relative to `root`, skipping `.git`.
fn collect_files(root: &Path, dir: &Path, paths: &mut Vec<String>) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            collect_files(root, &path, paths)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            let parts: Vec<String> = (relative.components())
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            paths.push(parts.join("/"));
        }
    }
    Ok(())
}
