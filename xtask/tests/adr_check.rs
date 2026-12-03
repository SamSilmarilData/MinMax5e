//! `cargo xtask adr-check` as a process against seeded git repositories.
//!
//! CLAUDE.md: decision changes are recorded "as an amendment or a superseding ADR, never as
//! a silent edit". So against a base commit, an accepted ADR, or a proposed one already
//! amended, may gain dated amendment blocks and change its `status:`, and nothing else. And
//! `docs/adr/README.md` indexes every ADR under its own title.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

const ADR: &str = "docs/adr/0042-example.md";

const ACCEPTED: &str = "---
status: accepted
---

# Use the example

> *Accepted 2026-11-27.*

We use the example, because it is simple.

- one rule;
- another rule.
";

const INDEX: &str = "docs/adr/README.md";

/// The index row for `ADR`.
const ROW: &str = "| [0042](0042-example.md) | Use the example | accepted | We use the example. |";

/// An index whose table has `rows`.
fn index(rows: &[&str]) -> String {
    format!(
        "# Decisions\n\n| ADR | Title | Status | Decision |\n|---|---|---|---|\n{}\n",
        rows.join("\n")
    )
}

/// A repository whose first commit holds `base` at `ADR`, and an index with its row.
fn repo_with(base: &str) -> TempTree {
    let tree = TempTree::git();
    tree.track(ADR, base)
        .track(INDEX, index(&[ROW]))
        .commit("base");
    tree
}

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&[
        "adr-check",
        "--root",
        tree.path().to_str().unwrap(),
        "--base",
        "HEAD",
    ])
}

#[test]
fn an_unchanged_adr_passes() {
    check(&repo_with(ACCEPTED)).assert_ok();
}

#[test]
fn adding_a_dated_amendment_passes() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        ADR,
        ACCEPTED.replace(
            "> *Accepted 2026-11-27.*\n",
            "> *Accepted 2026-11-27.*\n\n> *Amended 2026-12-01 (#20):*\n>\n> - **A change**, with its reason.\n",
        ),
    );
    check(&tree).assert_ok();
}

#[test]
fn editing_the_accepted_text_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        ADR,
        ACCEPTED.replace("because it is simple", "because it is fast"),
    );
    check(&tree).assert_fails_with(&["docs/adr/0042-example.md:9: [adr-silent-edit]", "amendment"]);
}

#[test]
fn adding_text_outside_an_amendment_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(ADR, format!("{ACCEPTED}- a third rule, slipped in.\n"));
    check(&tree).assert_fails_with(&["docs/adr/0042-example.md:13: [adr-silent-edit]"]);
}

#[test]
fn changing_the_status_passes() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        ADR,
        ACCEPTED.replace("status: accepted", "status: superseded by ADR-0043"),
    );
    check(&tree).assert_ok();
}

#[test]
fn editing_an_existing_amendment_fails() {
    let amended = ACCEPTED.replace(
        "> *Accepted 2026-11-27.*\n",
        "> *Accepted 2026-11-27.*\n\n> *Amended 2026-12-01:* the example is kept.\n",
    );
    let tree = repo_with(&amended);
    tree.write(ADR, amended.replace("is kept", "is dropped"));
    check(&tree).assert_fails_with(&["[adr-silent-edit]"]);
}

#[test]
fn a_proposed_adr_never_amended_may_be_edited_freely() {
    let proposed = ACCEPTED.replace("status: accepted", "status: proposed");
    let tree = repo_with(&proposed);
    tree.write(
        ADR,
        proposed.replace("because it is simple", "because it is fast"),
    );
    check(&tree).assert_ok();
}

/// #161 amended ADR-0041, then proposed and already amended, by appending to a Considered
/// Options bullet; review caught it in spec #150's round 1.
#[test]
fn an_amended_proposed_adr_changes_only_by_amendment() {
    let amended = ACCEPTED
        .replace("status: accepted", "status: proposed")
        .replace(
            "> *Accepted 2026-11-27.*\n",
            "> *Accepted 2026-11-27.*\n\n> *Amended 2026-12-01:* the example is kept.\n",
        );
    let tree = repo_with(&amended);
    tree.write(
        ADR,
        amended.replace(
            "- another rule.",
            "- another rule. *(Amended 2026-12-02: a third.)*",
        ),
    );
    check(&tree).assert_fails_with(&["docs/adr/0042-example.md:14: [adr-silent-edit]"]);
}

#[test]
fn a_new_adr_passes() {
    let tree = repo_with(ACCEPTED);
    tree.write("docs/adr/0043-next.md", ACCEPTED).write(
        INDEX,
        index(&[
            ROW,
            "| [0043](0043-next.md) | Use the example | accepted | Again. |",
        ]),
    );
    check(&tree).assert_ok();
}

#[test]
fn deleting_an_accepted_adr_fails() {
    let tree = repo_with(ACCEPTED);
    std::fs::remove_file(tree.path().join(ADR)).unwrap();
    check(&tree).assert_fails_with(&["docs/adr/0042-example.md: [adr-silent-edit]", "deleted"]);
}

/// `ACCEPTED` with amendments dated `dates`, in that order, under the acceptance line.
fn amended_on(dates: &[&str]) -> String {
    let blocks = dates
        .iter()
        .map(|date| format!("\n> *Amended {date}:* a change.\n"))
        .collect::<Vec<_>>()
        .concat();
    ACCEPTED.replace(
        "> *Accepted 2026-11-27.*\n",
        &format!("> *Accepted 2026-11-27.*\n{blocks}"),
    )
}

#[test]
fn amendments_newest_first_pass() {
    let tree = repo_with(ACCEPTED);
    tree.write(ADR, amended_on(&["2026-12-02", "2026-12-01", "2026-12-01"]));
    check(&tree).assert_ok();
}

#[test]
fn an_amendment_below_an_older_one_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(ADR, amended_on(&["2026-12-01", "2026-12-02"]));
    check(&tree).assert_fails_with(&[
        "docs/adr/0042-example.md:11: [adr-amendment-order]",
        "newest first",
    ]);
}

#[test]
fn amendment_order_is_checked_in_a_new_adr_too() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        "docs/adr/0043-next.md",
        amended_on(&["2026-12-01", "2026-12-02"]),
    );
    check(&tree).assert_fails_with(&["docs/adr/0043-next.md:11: [adr-amendment-order]"]);
}

#[test]
fn an_adr_missing_from_the_index_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(INDEX, index(&[]));
    check(&tree).assert_fails_with(&["docs/adr/0042-example.md: [adr-index-missing-row]"]);
}

#[test]
fn an_index_row_naming_no_file_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        INDEX,
        index(&[ROW, "| [0043](0043-gone.md) | Gone | accepted | Removed. |"]),
    );
    check(&tree).assert_fails_with(&["docs/adr/README.md:6: [adr-index-dangling-row]"]);
}

#[test]
fn an_index_title_unlike_the_adrs_heading_fails() {
    let tree = repo_with(ACCEPTED);
    tree.write(
        INDEX,
        index(&[&ROW.replace("Use the example", "Use an example")]),
    );
    check(&tree).assert_fails_with(&["docs/adr/README.md:5: [adr-index-title]", "Use the example"]);
}
