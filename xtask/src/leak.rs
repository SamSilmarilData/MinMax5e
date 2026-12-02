//! `leak-scan`: the repository must hold nothing derived from upstream rules data (ADR-0028).
//!
//! Every tracked file is read from the git index, because that is what a commit records.
//! The scan fails on:
//! - `tag-markup`: 5e.tools tag markup (an opening brace, `@`, then a tag name);
//! - `data-file`: a tracked `*.json`, `*.pack` or `*.postcard` file, unless it is a JSON
//!   fixture carrying the synthetic marker;
//! - `fixture`: a file under a `fixtures/` directory that is not RON, JSON or Markdown, a RON
//!   or JSON fixture without the synthetic marker, or a Content ID whose source is not `tst`;
//! - [`RELAXED_SIMD`]: the WASM target feature for relaxed SIMD, whose FMA is not
//!   deterministic across hosts (ADR-0050). This one also covers untracked files that git
//!   does not ignore, so a local cargo config cannot carry it either.
//!
//! This file and its tests assemble the patterns at runtime, so the scan covers them too.
//!
//! A file may be exempted from named checks by the staged `xtask/leak-allow.toml`. Every
//! exemption states its reason, and an exemption for a path no longer tracked fails the scan.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use regex::bytes::Regex;
use serde::Deserialize;

use crate::Outcome;
use crate::content_id;
use crate::git::{RepoFile, hooks_path, main_worktree, tracked_files, untracked_files};
use crate::report::{Check as _, Problem, Report, at_line, lines};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "leak-scan";

/// The check's name, assembled so this file does not match it.
const RELAXED_SIMD: &str = concat!("relaxed", "-", "simd");

/// Where the allowlist lives, relative to the scanned root.
const ALLOWLIST: &str = "xtask/leak-allow.toml";

/// The RON fixture marker: the whole first line.
const RON_MARKER: &[u8] = b"// fixture: synthetic";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
enum Check {
    TagMarkup,
    DataFile,
    Fixture,
    RelaxedSimd,
    /// A problem with the allowlist itself. Not in [`Check::EXEMPTABLE`], so no file
    /// can be exempted from it.
    Allowlist,
}

impl Check {
    /// The checks a file may be exempted from, by name, in the allowlist.
    const EXEMPTABLE: [Check; 4] = [
        Check::TagMarkup,
        Check::DataFile,
        Check::Fixture,
        Check::RelaxedSimd,
    ];
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::TagMarkup => "tag-markup",
            Check::DataFile => "data-file",
            Check::Fixture => "fixture",
            Check::RelaxedSimd => RELAXED_SIMD,
            Check::Allowlist => "allowlist",
        }
    }
}

impl TryFrom<String> for Check {
    type Error = String;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        Check::EXEMPTABLE
            .into_iter()
            .find(|check| check.name() == name)
            .ok_or_else(|| {
                let known: Vec<_> = Check::EXEMPTABLE.iter().map(|c| c.name()).collect();
                format!(
                    "unknown check `{name}`; expected one of {}",
                    known.join(", ")
                )
            })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Allowlist {
    #[serde(default)]
    file: Vec<Exemption>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Exemption {
    path: String,
    allow: Vec<Check>,
    reason: String,
}

/// Tracked path → the checks it is exempt from.
type Exemptions = BTreeMap<String, Vec<Check>>;

struct Patterns {
    tag: Regex,
    relaxed_simd: Regex,
    content_id: Regex,
}

impl Patterns {
    fn new() -> Self {
        Self {
            // ADR-0028: an opening brace and `@`, a lowercase tag name, then a space, pipe or
            // brace.
            tag: Regex::new(&format!(r"\{{{}[a-z]+[ |}}]", '@')).expect("valid regex"),
            relaxed_simd: Regex::new(&format!("(?i){RELAXED_SIMD}")).expect("valid regex"),
            content_id: Regex::new(content_id::PATTERN).expect("valid regex"),
        }
    }
}

/// Where the tracked hooks live; enabling them is one `git config` setting.
const HOOKS_DIR: &str = ".githooks";

pub fn run(root: &Path) -> Result<Outcome> {
    warn_if_hook_disabled(root)?;
    let files = tracked_files(root)?;
    let untracked = untracked_files(root)?;
    let mut report = Report::new(NAME);
    let exemptions = load_allowlist(&files, &mut report)?;
    let patterns = Patterns::new();

    for file in &files {
        let exempt = exemptions.get(file.path.as_str());
        for problem in scan_tracked(file, &patterns) {
            if !exempt.is_some_and(|allowed| allowed.contains(&problem.check)) {
                report.push(problem);
            }
        }
    }
    for file in &untracked {
        for problem in scan_relaxed_simd(file, &patterns) {
            report.push(problem);
        }
    }

    Ok(report.finish(
        &format!(
            // Untracked files get only the SIMD check; say so, so a new fixture
            // that has not been staged yet is not read as checked.
            "{} staged file(s) clean; {} untracked file(s) checked for {RELAXED_SIMD} only; \
             stage them to scan them fully",
            files.len(),
            untracked.len()
        ),
        &format!("Remove the content, or exempt the file in {ALLOWLIST} with a reason (ADR-0028)."),
    ))
}

/// Prints a reminder when this clone's pre-commit hook is off. CI has no hooks to enable.
/// A linked worktree shares the main tree's config, so a setting naming the main tree's
/// hooks directory by its absolute path enables the hook there too.
fn warn_if_hook_disabled(root: &Path) -> Result<()> {
    let main = main_worktree(root)?;
    let enabled = hooks_path(root)?.is_some_and(|setting| {
        names_hooks_dir(root, &setting)
            || main
                .as_deref()
                .is_some_and(|main| names_hooks_dir(main, &setting))
    });
    if std::env::var_os("CI").is_none() && !enabled {
        eprintln!(
            "leak-scan: the pre-commit hook is not enabled in this clone, so commits are not scanned. Enable it with: git config core.hooksPath {HOOKS_DIR}"
        );
    }
    Ok(())
}

/// Whether a `core.hooksPath` setting names the repository's hooks directory, given as
/// git takes it: relative to the working tree, or absolute (`/var` and `/private/var` are
/// one directory on macOS, so an absolute path is compared once both are resolved).
fn names_hooks_dir(root: &Path, setting: &str) -> bool {
    let expected = root.join(HOOKS_DIR);
    let named = root.join(setting);
    named == expected
        || matches!((named.canonicalize(), expected.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Reads the staged allowlist into path → allowed checks. Malformed entries are reported
/// alongside everything else, not raised as errors.
fn load_allowlist(files: &[RepoFile], report: &mut Report<Check>) -> Result<Exemptions> {
    let mut exemptions = BTreeMap::new();
    let Some(allowlist) = files.iter().find(|f| f.path == ALLOWLIST) else {
        return Ok(exemptions);
    };
    let text = std::str::from_utf8(&allowlist.contents)
        .with_context(|| format!("{ALLOWLIST} is not UTF-8"))?;
    let list: Allowlist = toml::from_str(text).with_context(|| format!("parsing {ALLOWLIST}"))?;

    for entry in list.file {
        let mut problem = |message: &str| {
            report.push(Check::Allowlist.problem(
                ALLOWLIST,
                format!("the exemption for {} {message}", entry.path),
            ));
        };
        if entry.reason.trim().is_empty() {
            problem("has no reason");
        }
        if entry.allow.is_empty() {
            problem("allows no checks");
        }
        if !files.iter().any(|f| f.path == entry.path) {
            problem("matches no tracked file; remove it");
        }
        exemptions
            .entry(entry.path)
            .or_insert_with(Vec::new)
            .extend(entry.allow);
    }
    Ok(exemptions)
}

fn scan_tracked(file: &RepoFile, patterns: &Patterns) -> Vec<Problem<Check>> {
    let mut problems = scan_relaxed_simd(file, patterns);
    for (index, line) in lines(&file.contents) {
        if patterns.tag.is_match(line) {
            problems.push(Check::TagMarkup.problem(
                at_line(&file.path, index),
                "5e.tools tag markup; upstream rules text must not be committed",
            ));
        }
    }

    let kind = FileKind::of(&file.path);
    let fixture = file.path.split('/').any(|part| part == "fixtures");
    let marked_json_fixture = fixture && kind == FileKind::Json && json_marked(&file.contents);

    if matches!(kind, FileKind::Json | FileKind::PackedData) && !marked_json_fixture {
        problems.push(Check::DataFile.problem(
            &file.path,
            "tracked JSON, pack or postcard file; rules data and anything derived from it stays in the local cache",
        ));
    }
    if fixture {
        problems.extend(scan_fixture(file, kind, patterns));
    }
    problems
}

fn scan_relaxed_simd(file: &RepoFile, patterns: &Patterns) -> Vec<Problem<Check>> {
    lines(&file.contents)
        .filter(|(_, line)| patterns.relaxed_simd.is_match(line))
        .map(|(index, _)| {
            Check::RelaxedSimd.problem(
                at_line(&file.path, index),
                "this SIMD variant is not deterministic across hosts (ADR-0050)",
            )
        })
        .collect()
}

/// Whether the JSON document is an object with the top-level field `"_fixture": "synthetic"`.
fn json_marked(contents: &[u8]) -> bool {
    serde_json::from_slice::<serde_json::Value>(contents)
        .is_ok_and(|doc| doc.get("_fixture").and_then(|v| v.as_str()) == Some("synthetic"))
}

/// What a file is, by its extension (case-insensitive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Ron,
    Json,
    Markdown,
    /// `*.pack` or `*.postcard`: compiled rules packs and the result cache.
    PackedData,
    Other,
}

impl FileKind {
    fn of(path: &str) -> Self {
        let extension = Path::new(path)
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        match extension.as_deref() {
            Some("ron") => FileKind::Ron,
            Some("json") => FileKind::Json,
            Some("md") => FileKind::Markdown,
            Some("pack" | "postcard") => FileKind::PackedData,
            _ => FileKind::Other,
        }
    }
}

fn scan_fixture(file: &RepoFile, kind: FileKind, patterns: &Patterns) -> Vec<Problem<Check>> {
    let mut problems = Vec::new();
    let mut problem = |at: String, message: String| {
        problems.push(Check::Fixture.problem(at, message));
    };

    match kind {
        FileKind::Ron => {
            let first = lines(&file.contents).next().map_or(&[][..], |(_, l)| l);
            if first.strip_suffix(b"\r").unwrap_or(first) != RON_MARKER {
                problem(
                    file.path.clone(),
                    "fixture lacks the synthetic marker: `// fixture: synthetic` as the first line"
                        .to_owned(),
                );
            }
        }
        FileKind::Json => {
            if !json_marked(&file.contents) {
                problem(
                    file.path.clone(),
                    r#"fixture lacks the synthetic marker: a top-level `"_fixture": "synthetic"` field"#
                        .to_owned(),
                );
            }
        }
        // Documentation about the fixtures; its Content IDs are still checked below.
        FileKind::Markdown => {}
        FileKind::PackedData | FileKind::Other => problem(
            file.path.clone(),
            "fixtures are RON or JSON files carrying the synthetic marker (or Markdown notes)"
                .to_owned(),
        ),
    }

    for (index, line) in lines(&file.contents) {
        for caps in patterns.content_id.captures_iter(line) {
            let id = String::from_utf8_lossy(&caps[0]);
            match caps
                .name("source")
                .map(|m| String::from_utf8_lossy(m.as_bytes()))
            {
                Some(source) if source == "tst" => {}
                Some(source) => problem(
                    at_line(&file.path, index),
                    format!("Content ID {id} has source `{source}`; fixtures use source `tst`"),
                ),
                None => problem(
                    at_line(&file.path, index),
                    format!("Content ID {id} has no `|source`; fixtures use `|tst` (ADR-0008)"),
                ),
            }
        }
    }
    problems
}
