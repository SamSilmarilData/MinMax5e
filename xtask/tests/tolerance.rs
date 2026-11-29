//! `cargo xtask tolerance` as a process against seeded temporary git trees.

#![allow(
    clippy::unwrap_used,
    reason = "test code: a panic is the failure report"
)]

mod common;

use common::{TempTree, xtask};

fn check(tree: &TempTree) -> common::XtaskRun {
    xtask(&["tolerance", "--root", tree.path().to_str().unwrap()])
}

/// A tree with one test file, `crates/mm-dice/tests/t.rs`, holding `body`.
fn test_file(body: &str) -> TempTree {
    let tree = TempTree::git();
    tree.track("crates/mm-dice/tests/t.rs", body);
    tree
}

#[test]
fn issue_15s_inline_bound_fails_naming_its_line() {
    let tree = test_file(
        "#[test]\nfn mean() {\n    let ok = (got - expected).abs() < 0.0005;\n    check(ok);\n}\n",
    );
    check(&tree).assert_fails_with(&["crates/mm-dice/tests/t.rs:3", "[inline-bound]"]);
}

#[test]
fn the_shape_inside_an_assert_fails() {
    for assert in ["assert", "debug_assert", "prop_assert"] {
        let tree = test_file(&format!(
            "fn mean() {{\n    {assert}!(\n        (got - expected).abs() < 0.0005,\n        \
             \"got {{got}}\"\n    );\n}}\n"
        ));
        check(&tree).assert_fails_with(&["t.rs:3", "[inline-bound]"]);
    }
}

/// A function whose body holds #15's shape.
const BOUND: &str = "fn close(a: f64, b: f64) -> bool {\n    (a - b).abs() < 0.0005\n}\n";

#[test]
fn a_cfg_test_module_in_src_is_scanned() {
    for cfg in ["test", "all(test, feature = \"slow\")"] {
        let tree = TempTree::git();
        tree.track(
            "crates/mm-dice/src/lib.rs",
            format!("//! Dice.\n\n#[cfg({cfg})]\nmod tests {{\n{BOUND}}}\n"),
        );
        check(&tree).assert_fails_with(&["crates/mm-dice/src/lib.rs:6", "[inline-bound]"]);
    }
}

#[test]
fn a_test_function_in_src_is_scanned() {
    let tree = TempTree::git();
    tree.track("crates/mm-dice/src/lib.rs", format!("#[test]\n{BOUND}"));
    check(&tree).assert_fails_with(&["lib.rs:3", "[inline-bound]"]);
}

#[test]
fn a_test_function_in_an_impl_or_trait_is_scanned() {
    for (open, close) in [("impl Pmf {", "}"), ("trait Close {", "}")] {
        let tree = TempTree::git();
        tree.track(
            "crates/mm-dice/src/lib.rs",
            format!("{open}\n#[cfg(test)]\n{BOUND}{close}\n"),
        );
        check(&tree).assert_fails_with(&["lib.rs:4", "[inline-bound]"]);
    }
}

#[test]
fn code_outside_tests_and_the_tolerance_module_are_not_scanned() {
    let tree = TempTree::git();
    tree.track("crates/mm-dice/src/lib.rs", BOUND);
    tree.track(
        "crates/mm-dice/src/odds.rs",
        format!("#[cfg(not(test))]\nmod live {{\n{BOUND}}}\n"),
    );
    tree.track(
        "crates/mm-testkit/src/tolerance.rs",
        format!("{BOUND}\n#[cfg(test)]\nmod tests {{\n{BOUND}}}\n"),
    );
    tree.track("xtask/src/main.rs", BOUND);
    check(&tree).assert_ok();
}

#[test]
fn a_proptest_body_is_scanned() {
    let tree = test_file(
        "proptest! {\n    #[test]\n    fn mean(x in 0..10_i32) {\n        \
         prop_assert!((f64::from(x) - 1.0).abs() < 0.5);\n    }\n}\n",
    );
    check(&tree).assert_fails_with(&["t.rs:4", "[inline-bound]"]);
}

#[test]
fn comparisons_through_the_tolerance_module_pass() {
    let tree = test_file(
        "use mm_testkit::tolerance::{self, MONTE_CARLO_Z};\n\n#[test]\nfn mean() {\n    \
         tolerance::assert_close(got, 0.5);\n    \
         tolerance::assert_rounds_to(\"mean\", got, 4.75, 0.01);\n    \
         assert!(tolerance::at_least(got, 0.5));\n    \
         assert!(z.abs() <= MONTE_CARLO_Z);\n    \
         assert_eq!(got.to_bits(), 0.5_f64.to_bits());\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn the_abs_function_form_fails_too() {
    let tree = test_file("fn mean() {\n    assert!(0.0005 > f64::abs(got - expected));\n}\n");
    check(&tree).assert_fails_with(&["t.rs:2", "[inline-bound]"]);
}

#[test]
fn an_assert_whose_arguments_do_not_parse_fails_as_unreadable() {
    let tree = test_file("fn mean() {\n    assert!(=> 0.5);\n}\n");
    check(&tree).assert_fails_with(&["t.rs:2", "[parse]", "assert!"]);
}

// The limits the module doc states. Each test shows code the guard passes.

#[test]
fn limit_a_bound_built_in_a_helper_outside_test_code_is_not_caught() {
    let tree = TempTree::git();
    tree.track("crates/mm-dice/src/lib.rs", format!("pub {BOUND}"));
    tree.track(
        "crates/mm-dice/tests/t.rs",
        "#[test]\nfn mean() {\n    assert!(mm_dice::close(got, expected));\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn limit_another_macros_tokens_outside_a_block_are_not_parsed() {
    let tree = test_file(
        "#[test]\nfn mean() {\n    let checks = vec![(got - expected).abs() < 0.0005];\n    \
         println!(\"{}\", (got - expected).abs() < 0.0005);\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn limit_a_bound_held_in_a_name_is_not_caught() {
    let tree = test_file(
        "const EPSILON: f64 = 0.0005;\n\n#[test]\nfn mean() {\n    \
         let epsilon = 0.0005;\n    assert!((got - expected).abs() < EPSILON);\n    \
         assert!((got - expected).abs() < epsilon);\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn limit_a_bound_without_abs_is_not_caught() {
    let tree = test_file(
        "#[test]\nfn mean() {\n    let d = got - expected;\n    \
         assert!(d < 0.0005 && d > -0.0005);\n    assert!(d * d < 0.0005);\n}\n",
    );
    check(&tree).assert_ok();
}

#[test]
fn the_repository_passes_and_its_test_files_are_read() {
    let run = xtask(&["tolerance"]);
    run.assert_ok();
    // The crates hold at least this many files under `tests/`, so a path rule that stops the
    // scan finding them fails here.
    let stdout = run.stdout();
    let files: usize = stdout
        .split(" test file(s)")
        .next()
        .and_then(|head| head.rsplit(' ').next())
        .and_then(|n| n.parse().ok())
        .unwrap_or_else(|| panic!("the summary has no file count:\n{stdout}"));
    assert!(files >= 15, "{stdout}");
}

#[test]
fn limit_a_test_only_statement_in_other_code_is_not_scanned() {
    let tree = TempTree::git();
    tree.track(
        "crates/mm-dice/src/lib.rs",
        "pub fn mean() {\n    #[cfg(test)]\n    let _ = (got - expected).abs() < 0.0005;\n}\n",
    );
    check(&tree).assert_ok();
}
