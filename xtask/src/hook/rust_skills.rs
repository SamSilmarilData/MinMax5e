//! `hook rust-skills`: name the rust-skills whose area a file is in, before it is edited (#76).
//!
//! A `PreToolUse` hook on Edit and Write. `xtask/rust-skills.toml` maps each suggested skill to
//! its triggers and says why it passed. The hook adds context naming each skill that matches
//! the file and has not been suggested this session, and asks Claude to load it with the
//! Skill tool. Which skills a session has been shown is kept in a file per session id under
//! the system temp directory, so nothing is suggested twice.
//!
//! A file outside the repository matches nothing. The `error_enum` trigger parses the file
//! with `syn`, before and after the edit; a file that does not parse, such as one mid-edit,
//! defines no enum.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::Deserialize;
use syn::visit::Visit;

use super::ToolInput;

/// Where the mapping lives, relative to the repository root.
const MAPPING: &str = "xtask/rust-skills.toml";

/// The mapping file. `[[skip]]` entries are read by the settings test, not here.
#[derive(Debug, Deserialize)]
struct Mapping {
    suggest: Vec<Suggest>,
}

/// A skill and the triggers that suggest it; a file matching any one suggests it.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Suggest {
    skill: String,
    why: String,
    #[serde(default)]
    paths: Vec<PathBuf>,
    #[serde(default)]
    dirs: Vec<String>,
    #[serde(default)]
    error_enum: bool,
}

/// The context to add for an edit described by `input` in the repository at `root`, or
/// `None` when no unsuggested skill applies.
pub fn suggest(root: &Path, session: &str, input: &ToolInput) -> Result<Option<String>> {
    let mapping_path = root.join(MAPPING);
    let text = std::fs::read_to_string(&mapping_path)
        .with_context(|| format!("reading {MAPPING} at {}", mapping_path.display()))?;
    let mapping: Mapping = toml::from_str(&text).with_context(|| format!("parsing {MAPPING}"))?;

    let Some(file) = input.file_path.as_deref().map(Path::new) else {
        return Ok(None);
    };
    let Some(rel) = relative(root, file) else {
        return Ok(None);
    };
    let edit = Edit {
        file,
        rel: &rel,
        input,
    };
    let state = state_file(session);
    let shown = std::fs::read_to_string(&state).unwrap_or_default();
    let due: Vec<&Suggest> = mapping
        .suggest
        .iter()
        .filter(|s| !shown.lines().any(|line| line == s.skill))
        .filter(|s| edit.matches(s))
        .collect();
    if due.is_empty() {
        return Ok(None);
    }
    record(&state, &due)?;
    let list: Vec<String> = due
        .iter()
        .map(|s| format!("- `{}`: {}", s.skill, s.why))
        .collect();
    Ok(Some(format!(
        "`{}` is in the area of these rust-skills. Load each with the Skill tool before \
         writing more there; each is named once per session ({MAPPING}):\n{}",
        rel.display(),
        list.join("\n")
    )))
}

/// One Edit or Write: the absolute path, the path relative to the root, and the tool input.
struct Edit<'a> {
    file: &'a Path,
    rel: &'a Path,
    input: &'a ToolInput,
}

impl Edit<'_> {
    fn matches(&self, suggest: &Suggest) -> bool {
        suggest.paths.iter().any(|path| self.rel.starts_with(path))
            || self.rel.parent().is_some_and(|dir| {
                dir.iter()
                    .any(|c| suggest.dirs.iter().any(|d| c == d.as_str()))
            })
            || (suggest.error_enum && self.defines_error_enum())
    }

    /// Whether the file defines an `…Error` enum before or after the edit.
    fn defines_error_enum(&self) -> bool {
        if self.rel.extension().is_none_or(|ext| ext != "rs") {
            return false;
        }
        let before = std::fs::read_to_string(self.file).ok();
        if before.as_deref().is_some_and(has_error_enum) {
            return true;
        }
        match (&self.input.content, &self.input.new_string, &before) {
            (Some(content), _, _) => has_error_enum(content),
            (None, Some(new), Some(text)) => {
                let old = self.input.old_string.as_deref().unwrap_or_default();
                has_error_enum(&if self.input.replace_all {
                    text.replace(old, new)
                } else {
                    text.replacen(old, new, 1)
                })
            }
            _ => false,
        }
    }
}

/// Whether `source` parses as Rust and defines an enum named `…Error`, at any depth.
fn has_error_enum(source: &str) -> bool {
    struct Finder(bool);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
            self.0 |= item.ident.to_string().ends_with("Error");
            syn::visit::visit_item_enum(self, item);
        }
    }
    let Ok(file) = syn::parse_file(source) else {
        return false;
    };
    let mut finder = Finder(false);
    finder.visit_file(&file);
    finder.0
}

/// `file` relative to `root`, comparing real paths, or `None` when it lies outside.
fn relative(root: &Path, file: &Path) -> Option<PathBuf> {
    let root = root.canonicalize().ok()?;
    // The file, or for a new file its nearest existing ancestor, resolves through symlinks.
    let mut existing = file;
    let mut rest = Vec::new();
    while !existing.exists() {
        rest.push(existing.file_name()?);
        existing = existing.parent()?;
    }
    let mut real = existing.canonicalize().ok()?;
    real.extend(rest.iter().rev());
    real.strip_prefix(&root).ok().map(Path::to_path_buf)
}

/// The file listing the skills already suggested in `session`.
fn state_file(session: &str) -> PathBuf {
    let name: String = session
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    std::env::temp_dir()
        .join("xtask-rust-skills")
        .join(format!("{name}.txt"))
}

/// Adds `due` to the session's list of suggested skills.
fn record(state: &Path, due: &[&Suggest]) -> Result<()> {
    if let Some(dir) = state.parent() {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(state)
        .with_context(|| format!("opening {}", state.display()))?;
    for s in due {
        writeln!(file, "{}", s.skill).with_context(|| format!("writing {}", state.display()))?;
    }
    Ok(())
}
