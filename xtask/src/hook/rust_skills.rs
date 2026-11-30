//! `hook rust-skills`: name the rust-skills whose area a file is in, on its first edit (#76).
//!
//! A `PreToolUse` hook on Edit, Write and Bash. `xtask/rust-skills.toml` maps each suggested
//! skill to its triggers and says why it passed. The hook adds context naming each skill that
//! matches the file and has not been suggested this session, and asks Claude to load it with
//! the Skill tool. Which skills a session has been shown is kept in a file per session id under
//! the system temp directory, so nothing is suggested twice.
//!
//! A Bash command counts as an edit of each tracked `.rs` file its text names, when the text
//! also has a write form: `python3`, `sed -i`, `perl -pi` or `perl -i`, the word `tee`, or a
//! `>` that is not `->`, `=>`, `>=`, `>&` or a redirect to `/dev/null`. #94's edits went
//! through Bash, and the hook, then on Edit and Write only, never fired; most of #95's did too
//! (#120). `xtask/hook.sh` runs it, and on Bash passes only a call whose JSON names `.rs`.
//! The text is not parsed as shell, so a command that names a file and writes elsewhere, or
//! only prints the name through `python3`, counts too; the cost is one early suggestion. A
//! relative path is read from the repository root.
//!
//! A file outside the repository matches nothing. The `error_enum` trigger parses the file
//! with `syn`, before and after the edit; a file that does not parse, such as one mid-edit,
//! defines no enum. A Bash command's new text is not known, so only the file before it is
//! parsed.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use regex::Regex;
use serde::Deserialize;
use syn::visit::Visit;

use super::ToolInput;
use crate::git;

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

    // A Bash write has no new text to read, so only the file as it stands is parsed.
    let no_text = ToolInput::default();
    let edits: Vec<Edit<'_>> = match (&input.file_path, &input.command) {
        (Some(file), _) => relative(root, Path::new(file))
            .map(|rel| Edit {
                file: PathBuf::from(file),
                rel,
                input,
            })
            .into_iter()
            .collect(),
        (None, Some(command)) => bash_writes(root, command)?
            .into_iter()
            .map(|(file, rel)| Edit {
                file,
                rel,
                input: &no_text,
            })
            .collect(),
        (None, None) => Vec::new(),
    };
    if edits.is_empty() {
        return Ok(None);
    }
    let state = state_file(session);
    let shown = std::fs::read_to_string(&state).unwrap_or_default();
    let due: Vec<&Suggest> = mapping
        .suggest
        .iter()
        .filter(|s| !shown.lines().any(|line| line == s.skill))
        .filter(|s| edits.iter().any(|edit| edit.matches(s)))
        .collect();
    if due.is_empty() {
        return Ok(None);
    }
    record(&state, &due)?;
    let list: Vec<String> = due
        .iter()
        .map(|s| format!("- `{}`: {}", s.skill, s.why))
        .collect();
    let files: Vec<String> = edits
        .iter()
        .map(|edit| format!("`{}`", edit.rel.display()))
        .collect();
    Ok(Some(format!(
        "{} is in the area of these rust-skills. Load each with the Skill tool before \
         writing more there; each is named once per session ({MAPPING}):\n{}",
        files.join(", "),
        list.join("\n")
    )))
}

/// The tracked `.rs` files a Bash `command` names, as absolute and root-relative paths, when
/// it also has a write form ([`WRITE_FORMS`], `tee`, or a `>` to a file); none otherwise. A
/// relative path is read from the root.
fn bash_writes(root: &Path, command: &str) -> Result<Vec<(PathBuf, PathBuf)>> {
    if !writes(command)? {
        return Ok(Vec::new());
    }
    let rs_path = Regex::new(r"[\w./~-]+\.rs\b").context("the .rs path pattern")?;
    let mut found: Vec<(PathBuf, PathBuf)> = Vec::new();
    for named in rs_path.find_iter(command).map(|m| Path::new(m.as_str())) {
        let file = if named.is_absolute() {
            named.to_path_buf()
        } else {
            root.join(named)
        };
        let Some(rel) = relative(root, &file) else {
            continue;
        };
        let tracked = rel
            .to_str()
            .map_or(Ok(false), |rel| git::is_tracked(root, rel))?;
        if tracked && !found.iter().any(|(_, seen)| *seen == rel) {
            found.push((file, rel));
        }
    }
    Ok(found)
}

/// The command forms that write a file in place, besides `tee` and a `>` redirect.
const WRITE_FORMS: [&str; 4] = ["python3", "sed -i", "perl -pi", "perl -i"];

/// Whether `command` has a form that can write a file: one of [`WRITE_FORMS`], the word
/// `tee`, or a `>` that is not `->`, `=>`, `>=`, a `>&` to a descriptor, or a redirect to
/// `/dev/null`.
fn writes(command: &str) -> Result<bool> {
    let tee = Regex::new(r"\btee\b").context("the tee pattern")?;
    let not_a_write =
        Regex::new(r"\d*>>?\s*/dev/null|\d*>&\d*|[-=]>|>=").context("the redirect pattern")?;
    Ok(WRITE_FORMS.iter().any(|form| command.contains(form))
        || tee.is_match(command)
        || not_a_write.replace_all(command, "").contains('>'))
}

/// One edit, by Edit, Write or Bash: the absolute path, the path relative to the root, and
/// the tool input whose new text is parsed with the file's.
struct Edit<'a> {
    file: PathBuf,
    rel: PathBuf,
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
        let before = std::fs::read_to_string(&self.file).ok();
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
