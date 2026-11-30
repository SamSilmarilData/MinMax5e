//! `cargo xtask oracle-day` as a process against seeded temporary git trees.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&["oracle-day", "--root", tree.path().to_str().unwrap()])
}

/// A tree with one testkit source file, `crates/mm-testkit/src/replay.rs`, holding `body`.
fn testkit_file(body: &str) -> TempTree {
    let tree = TempTree::git();
    tree.track("crates/mm-testkit/src/replay.rs", body);
    tree
}

#[test]
fn issue_96s_crossing_by_the_engines_boundary_fails_naming_its_line() {
    let tree = testkit_file(
        "fn walk() {\n    let crossed = boundary\n        .cross(shape, state)\n        \
         .expect(\"not the end\");\n}\n",
    );
    check(&tree).assert_fails_with(&["crates/mm-testkit/src/replay.rs:3", "[engine-day]"]);
}

#[test]
fn the_engines_boundary_by_path_fails() {
    for call in [
        "Boundary::after(day, round)",
        "turn::Boundary::cross(b, shape, s)",
        "mm_engine::turn::Boundary::after(day, 0)",
    ] {
        let tree = testkit_file(&format!("fn walk() {{\n    let b = {call};\n}}\n"));
        check(&tree).assert_fails_with(&["replay.rs:2", "[engine-day]"]);
    }
}

#[test]
fn a_call_inside_a_macro_body_is_found() {
    let tree = testkit_file("fn walk() {\n    assert!(Boundary::after(day, 0) == b);\n}\n");
    check(&tree).assert_fails_with(&["replay.rs:2", "[engine-day]"]);
}

#[test]
fn the_testkits_own_day_and_the_boundary_names_pass() {
    let tree = testkit_file(
        "fn walk() {\n    let next = day::after(shape, &day, round, state);\n    \
         match day::boundary(&day, round) {\n        Boundary::End => {}\n        \
         _ => {}\n    }\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn code_outside_the_testkits_source_is_not_scanned() {
    let tree = TempTree::git();
    let body = "fn walk() {\n    let b = Boundary::after(day, round);\n    b.cross(s, t);\n}\n";
    tree.track("crates/mm-engine/src/tape.rs", body);
    tree.track("crates/mm-engine/tests/tape.rs", body);
    check(&tree).assert_ok();
}

#[test]
fn a_file_that_does_not_parse_fails_as_parse() {
    let tree = testkit_file("fn walk( {\n");
    check(&tree).assert_fails_with(&["replay.rs", "[parse]"]);
}
