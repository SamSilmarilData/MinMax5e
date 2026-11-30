//! `oracle-day`: the oracles in `mm-testkit` cross the Adventuring Day Model's boundaries
//! by their own rule, `mm_testkit::day`, never by the engine's `Boundary::after` or
//! `Boundary::cross`. The tracer crosses the day with those, so an oracle that used them
//! would check the Tape's day against itself (#96's round-2 breach).
//!
//! It fails on any tracked Rust file under `crates/mm-testkit/src/` whose tokens hold
//! `Boundary::after` or `Boundary::cross` (as a path, with any prefix), or a method call
//! `.cross(`, anywhere: in items, in macro bodies such as `assert!` and `proptest!`, and in
//! nested groups. The names `Boundary` and its variants stay free, since `day::boundary`
//! returns them for a Tape's boundary nodes to be compared with. A file `syn` cannot parse
//! fails as `parse`.
//!
//! What it does not catch: a crossing reached through a name the guard cannot see, such
//! as a `use` alias of `Boundary` (`use mm_engine::turn::Boundary as B; B::cross(…)`), or a
//! helper outside `mm-testkit` that calls one. Either is a judgement call for review.

use std::path::Path;
use std::str::FromStr as _;

use anyhow::Result;
use proc_macro2::{Delimiter, TokenStream, TokenTree};

use crate::Outcome;
use crate::git::tracked_files;
use crate::report::{Check as _, Report, at_line};

/// The guard's name, as its subcommand and its report give it.
pub const NAME: &str = "oracle-day";

/// Where the oracles live.
const TESTKIT_SOURCE: &str = "crates/mm-testkit/src/";

/// The engine's crossings of the day, as `Boundary::<name>`.
const PATHS: [&str; 2] = ["after", "cross"];

/// Those that are also methods, as `.<name>(`.
const METHODS: [&str; 1] = ["cross"];

#[derive(Debug, Clone, Copy)]
enum Check {
    /// The engine's `Boundary::after` or `Boundary::cross` in an oracle.
    EngineDay,
    /// A Rust file the guard cannot parse, so cannot check.
    Parse,
}

impl crate::report::Check for Check {
    fn name(self) -> &'static str {
        match self {
            Check::EngineDay => "engine-day",
            Check::Parse => "parse",
        }
    }
}

/// Checks every tracked Rust file under `crates/mm-testkit/src/` of the repository at
/// `root`.
pub fn run(root: &Path) -> Result<Outcome> {
    let mut report = Report::new(NAME);
    let mut files = 0;
    for file in tracked_files(root)? {
        if !(file.path.starts_with(TESTKIT_SOURCE)
            && Path::new(&file.path).extension().is_some_and(|e| e == "rs"))
        {
            continue;
        }
        files += 1;
        let text = String::from_utf8_lossy(&file.contents);
        let tokens = syn::parse_file(&text)
            .map_err(|err| (line_of(err.span()), err.to_string()))
            .and_then(|_| {
                TokenStream::from_str(&text).map_err(|err| (line_of(err.span()), err.to_string()))
            });
        match tokens {
            Ok(tokens) => {
                let mut found = Vec::new();
                scan(tokens, &mut found);
                for (line, what) in found {
                    report.push(Check::EngineDay.problem(
                        at_line(&file.path, line),
                        format!("`{what}` crosses the day by the engine's rule"),
                    ));
                }
            }
            Err((line, err)) => report.push(Check::Parse.problem(
                at_line(&file.path, line),
                format!("cannot parse the file: {err}"),
            )),
        }
    }
    Ok(report.finish(
        &format!("{files} testkit source file(s) cross the day by `mm_testkit::day` alone"),
        "Cross with `day::after`, and name a round's boundary with `day::boundary`.",
    ))
}

/// Pushes onto `found` the line index and text of each banned crossing in `tokens`,
/// looking inside every group.
fn scan(tokens: TokenStream, found: &mut Vec<(usize, String)>) {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();
    for (i, tree) in trees.iter().enumerate() {
        match tree {
            TokenTree::Group(group) => scan(group.stream(), found),
            TokenTree::Ident(ident) => {
                let Some(name) = PATHS.iter().find(|name| ident == *name) else {
                    continue;
                };
                let before = |back: usize| i.checked_sub(back).map(|at| &trees[at]);
                let path = matches!(
                    (before(3), before(2), before(1)),
                    (Some(TokenTree::Ident(ty)), Some(TokenTree::Punct(a)), Some(TokenTree::Punct(b)))
                        if ty == "Boundary" && a.as_char() == ':' && b.as_char() == ':'
                );
                let method = METHODS.contains(name)
                    && matches!(before(1), Some(TokenTree::Punct(dot)) if dot.as_char() == '.')
                    && matches!(
                        trees.get(i + 1),
                        Some(TokenTree::Group(args)) if args.delimiter() == Delimiter::Parenthesis
                    );
                if path {
                    found.push((line_of(ident.span()), format!("Boundary::{name}")));
                } else if method {
                    found.push((line_of(ident.span()), format!(".{name}(")));
                }
            }
            TokenTree::Punct(_) | TokenTree::Literal(_) => {}
        }
    }
}

/// The line index of a span's start.
fn line_of(at: proc_macro2::Span) -> usize {
    at.start().line.saturating_sub(1)
}
