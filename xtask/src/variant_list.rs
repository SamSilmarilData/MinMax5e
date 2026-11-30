//! `variant-list`: a doc line listing an enum's variants lists the one a commit adds (#120).
//!
//! For each `pub enum` in a staged Rust file that has a variant it lacks in HEAD, this guard
//! reads the tracked Markdown files the docs live in (under `docs/`, and `README.md` and
//! `GLOSSARY.md` at the root) as staged. A line that names two or more of the enum's other
//! variants but not the new one fails, reported as `path:line`. #95 added `NodeKind::Boundary`
//! while ADR-0047 still listed "`Chance`, `Decide`, `Save` and `Leaf` nodes", and the stale
//! searches, which covered the code's old wording, never reached it.
//!
//! A line names a variant in a code span: `` `Save` ``, `` `NodeKind::Save` ``, or the span's
//! name before a `(`, `{`, `<` or space, as in `` `Chance { row }` ``. A variant in plain
//! words is not counted, since names like Save and Leaf are common words. An enum is matched
//! to HEAD by name within its file; a new enum, a renamed one or a moved file adds no
//! variant, and two enums of one name in a file are read as the last of them.
//!
//! It reads the staged diff, so it has something to check only before a commit: `check` runs
//! it, and CI does not.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use syn::visit::Visit;

use crate::Outcome;
use crate::git::{RepoFile, head_contents, staged_paths, tracked_files};
use crate::report::{Check as _, Report, at_line, lines};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "variant-list";

/// The root-level Markdown files read besides those under `docs/`.
const ROOT_DOCS: [&str; 2] = ["README.md", "GLOSSARY.md"];

/// The fewest other variants a line names for it to count as a list of them.
const MIN_OTHERS: usize = 2;

#[derive(Debug, Clone, Copy)]
enum Check {
    /// A doc line lists an enum's other variants without the one the commit adds.
    MissingVariant,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::MissingVariant => "missing-variant",
        }
    }
}

/// A variant the staged diff adds to a `pub enum`, with the enum's other variants.
struct Added {
    enum_name: String,
    variant: String,
    others: Vec<String>,
}

/// Checks the docs of the repository at `root` against the variants its staged diff adds.
pub fn run(root: &Path) -> Result<Outcome> {
    let files = tracked_files(root)?;
    let added = staged_variants(root, &files)?;
    let mut report = Report::new(NAME);
    for file in files.iter().filter(|file| is_doc(&file.path)) {
        for (index, line) in lines(&file.contents) {
            let text = String::from_utf8_lossy(line);
            let named = code_span_names(&text);
            for add in &added {
                if named.contains(&add.variant.as_str()) {
                    continue;
                }
                let others: Vec<&str> = add
                    .others
                    .iter()
                    .map(String::as_str)
                    .filter(|other| named.contains(other))
                    .collect();
                if others.len() >= MIN_OTHERS {
                    report.push(Check::MissingVariant.problem(
                        at_line(&file.path, index),
                        format!(
                            "names `{}` of `{}` but not its new `{}`",
                            others.join("`, `"),
                            add.enum_name,
                            add.variant
                        ),
                    ));
                }
            }
        }
    }
    Ok(report.finish(
        &format!(
            "{} new variant(s) of a pub enum, each named wherever the docs list its others",
            added.len()
        ),
        "Add the new variant to each line's list, or reword the line so it lists none.",
    ))
}

/// The variants the staged diff of the repository at `root` adds to its `pub enum`s; `files`
/// are its tracked files as staged.
fn staged_variants(root: &Path, files: &[RepoFile]) -> Result<Vec<Added>> {
    let mut added = Vec::new();
    for path in staged_paths(root)?
        .iter()
        .filter(|path| has_extension(path, "rs"))
    {
        let Some(file) = files.iter().find(|file| &file.path == path) else {
            continue; // deleted
        };
        let Some(head) = head_contents(root, path)? else {
            continue; // new, or no commit yet
        };
        added.extend(added_variants(
            &pub_enums(&head),
            &pub_enums(&file.contents),
        ));
    }
    Ok(added)
}

/// Whether `path` is a Markdown file this guard reads.
fn is_doc(path: &str) -> bool {
    ROOT_DOCS.contains(&path) || (path.starts_with("docs/") && has_extension(path, "md"))
}

/// Whether `path` ends in `.<ext>`, in any case.
fn has_extension(path: &str, ext: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

/// The `pub enum`s that `source` defines, at any depth, by name; none if it does not parse.
fn pub_enums(source: &[u8]) -> BTreeMap<String, Vec<String>> {
    struct Finder(BTreeMap<String, Vec<String>>);
    impl<'ast> Visit<'ast> for Finder {
        fn visit_item_enum(&mut self, item: &'ast syn::ItemEnum) {
            if matches!(item.vis, syn::Visibility::Public(_)) {
                let variants = item.variants.iter().map(|v| v.ident.to_string()).collect();
                self.0.insert(item.ident.to_string(), variants);
            }
            syn::visit::visit_item_enum(self, item);
        }
    }
    let mut finder = Finder(BTreeMap::new());
    if let Ok(file) = syn::parse_file(&String::from_utf8_lossy(source)) {
        finder.visit_file(&file);
    }
    finder.0
}

/// The variants of each enum in `staged` that its namesake in `head` lacks.
fn added_variants(
    head: &BTreeMap<String, Vec<String>>,
    staged: &BTreeMap<String, Vec<String>>,
) -> Vec<Added> {
    let mut added = Vec::new();
    for (name, variants) in staged {
        let Some(before) = head.get(name) else {
            continue;
        };
        for variant in variants.iter().filter(|v| !before.contains(v)) {
            added.push(Added {
                enum_name: name.clone(),
                variant: variant.clone(),
                others: variants.iter().filter(|v| *v != variant).cloned().collect(),
            });
        }
    }
    added
}

/// The name each code span on `line` gives: its text before a `(`, `{`, `<` or space, after
/// the last `::`.
fn code_span_names(line: &str) -> Vec<&str> {
    line.split('`')
        .skip(1)
        .step_by(2)
        .filter_map(|span| {
            let path = span.split(['(', '{', '<', ' ']).next()?;
            let name = path.rsplit("::").next()?.trim();
            (!name.is_empty()).then_some(name)
        })
        .collect()
}
