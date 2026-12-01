//! `mm-cli solve` as a process (spec #89, seam 1; #99).

mod common;

use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::{AdvantageState, Build, Query, Resistance, RulingSet};
use mm_rules_2024::Rules2024;
use mm_solver::Options;
use mm_testkit::keys::Keys;
use mm_testkit::{brute_force, fixtures};
use serde::Deserialize;

/// Runs `mm-cli solve <args>… --pack-dir <the fixture pack>`.
fn solve(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("solve")
        .args(args)
        .arg("--pack-dir")
        .arg(fixtures::dir().join("pack"))
        .output()
        .expect("mm-cli runs")
}

/// The path of the fixture Query `name`.
fn query_path(name: &str) -> String {
    let path = fixtures::dir().join("queries").join(format!("{name}.ron"));
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// What the tests read back from `solve --format ron`.
#[derive(Debug, Deserialize)]
struct Solved {
    ranked: Vec<Shown>,
}

#[derive(Debug, Deserialize)]
struct Shown {
    build: Build,
    dpr: f64,
}

fn solved(ron: &str) -> Solved {
    ron::Options::default()
        .from_str(ron)
        .expect("the result parses")
}

#[test]
fn each_fixture_querys_result_is_snapshotted_and_is_brute_forces_top_3_kits() {
    for name in fixtures::queries() {
        let ron = stdout_of(&solve(&[&query_path(&name), "--format", "ron"]));
        insta::assert_snapshot!(name.clone(), ron);

        let query = fixtures::query(&name);
        let pack = fixtures::pack::<Rules2024>();
        let expected = brute_force::ranked_kits(brute_force::ranked(
            brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
            &query,
        ));
        let shown = solved(&ron).ranked;
        assert_eq!(shown.len(), 3, "{name}");
        for (got, want) in shown.iter().zip(&expected) {
            assert_eq!(got.build, want.build, "{name}");
            // RON prints the shortest text that reads back as the same f64.
            assert_eq!(got.dpr.to_bits(), want.dpr(&query).to_bits(), "{name}");
        }
    }
}

#[test]
fn unpruned_each_fixture_querys_lattice_holds_every_brute_force_build_once_under_its_kit() {
    // The fixture Queries as they stand: under `TestRules` they are narrowed
    // (`crates/mm-solver/tests/lattice.rs` says why).
    let pack = fixtures::pack::<Rules2024>();
    let options = Options {
        prune: false,
        ..Options::default()
    };
    for name in fixtures::queries() {
        let query = fixtures::query(&name);
        let lattice = mm_solver::lattice::lattice(&pack, &query, &options).expect("compiles");
        let kit = |build: &Build| {
            Keys::of(&mm_engine::compile(&pack, build, &RulingSet::default()).expect("compiles"))
        };
        let mut covered = Vec::new();
        for entry in &lattice.entries {
            let own = kit(&entry.canonical);
            for build in entry.builds() {
                assert_eq!(kit(&build), own, "{build:?} in {name}");
                covered.push(build);
            }
        }
        covered.sort();
        assert_eq!(covered, brute_force::builds(&pack, &query), "{name}");
    }
}

#[test]
fn with_no_file_the_flags_and_defaults_make_the_headline_query() {
    // The headline Query's target HP is the Encounter Baseline's at CR 8, and its base
    // arrays, day and Nova horizon are the defaults.
    let from_flags = solve(&[
        "--level",
        "8",
        "--mode",
        "sustained",
        "--ac",
        "17",
        "--format",
        "ron",
    ]);
    let from_file = solve(&[&query_path("l8-sustained-ac17"), "--format", "ron"]);
    assert_eq!(stdout_of(&from_flags), stdout_of(&from_file));
}

#[test]
fn flags_override_the_query_file() {
    // The headline file made into the level-5 warrior Query by flags. Its HP stays the
    // file's, which no figure `--format ron` prints depends on.
    let overridden = solve(&[
        &query_path("l8-sustained-ac17"),
        "--level",
        "5",
        "--class",
        "2024:class/test-warrior|tst",
        "--mode",
        "nova",
        "--ac",
        "15",
        "--forbid",
        "2024:species/test-starborn|tst",
        "--top",
        "5",
        "--format",
        "ron",
    ]);
    let file = solve(&[
        &query_path("l5-nova-ac15-warrior"),
        "--top",
        "5",
        "--format",
        "ron",
    ]);
    let overridden = stdout_of(&overridden);
    assert_eq!(overridden, stdout_of(&file));
    assert_eq!(solved(&overridden).ranked.len(), 5);
}

#[test]
fn the_text_output_names_the_scope_the_grid_point_the_alternatives_and_the_rulings_read() {
    let text = stdout_of(&solve(&[&query_path("l5-nova-ac15-warrior")]));
    for line in [
        "Solve: level 5, 2024:class/test-warrior|tst, single-class Builds only, ranked by Nova DPR",
        "Grid point: AC 15, 95 HP, no advantage, no resistance",
        "the top 20 at each of 288 grid points\nTop 3 by the Expected Lens (E):\n",
        "    E by AC    10–25: ",
        "Rulings read: R-TST-HEW-BONUS = attack-action-only",
        // The twin species is a DPR-neutral alternative, and the dominated weapon is #3.
        "    DPR-neutral alternatives:\n      species  2024:species/test-kin|tst\n",
        "    weapon     2024:item/test-plainblade|tst\n    DPR-neutral alternatives:",
        "QueryFp ",
    ] {
        assert!(text.contains(line), "{line:?} missing from:\n{text}");
    }
    assert_eq!(text.matches("\n#").count(), 3, "{text}");
}

#[test]
fn adv_and_resist_rank_at_the_grid_point_asked_for() {
    let pack = fixtures::pack::<Rules2024>();
    let base = fixtures::query("l5-nova-ac15-warrior");
    for (adv, advantage) in [
        ("dis", AdvantageState::Disadvantage),
        ("adv", AdvantageState::Advantage),
    ] {
        for (resist, resistance) in [("off", Resistance::Off), ("on", Resistance::On)] {
            let ron = stdout_of(&solve(&[
                &query_path("l5-nova-ac15-warrior"),
                "--adv",
                adv,
                "--resist",
                resist,
                "--format",
                "ron",
            ]));
            let query = Query {
                advantage,
                resistance,
                ..base.clone()
            };
            let expected = brute_force::ranked_kits(brute_force::ranked(
                brute_force::evaluate_all(&pack, &query, &RulingSet::default()),
                &query,
            ));
            let shown = solved(&ron).ranked;
            assert_eq!(shown.len(), 3, "{adv}, {resist}");
            for (got, want) in shown.iter().zip(&expected) {
                assert_eq!(got.build, want.build, "{adv}, {resist}");
                assert_eq!(
                    got.dpr.to_bits(),
                    want.dpr(&query).to_bits(),
                    "{adv}, {resist}"
                );
            }
        }
    }
}

#[test]
fn the_robust_lens_takes_an_ac_range_and_shows_each_builds_regret() {
    let text = stdout_of(&solve(&[
        &query_path("l5-nova-ac15-warrior"),
        "--lens",
        "robust",
        "--ac-range",
        "14-20",
    ]));
    assert!(
        text.contains("Top 3 by the Robust Lens (minimax regret over AC 14–20):\n"),
        "{text}"
    );
    assert_eq!(text.matches("\n    regret     ").count(), 3, "{text}");
    for (flags, said) in [
        (&["--lens", "robust"][..], "--lens robust needs --ac-range"),
        (
            &["--ac-range", "14-20"],
            "--ac-range is read only by --lens robust",
        ),
        (
            &["--lens", "robust", "--ac-range", "14-26"],
            "not a range within the Lanes",
        ),
        (
            &["--lens", "robust", "--ac-range", "fourteen"],
            "an AC range is written A-B",
        ),
    ] {
        let mut args = vec!["--level", "1"];
        args.extend(flags);
        let error = stderr_of_failure(&solve(&args));
        assert!(error.contains(said), "{flags:?}: {error}");
    }
}

#[test]
fn an_unbudgeted_solve_is_proven_optimal_and_a_budgeted_one_reports_its_gap() {
    for name in fixtures::queries() {
        let text = stdout_of(&solve(&[&query_path(&name)]));
        assert!(
            text.contains("\nOptimality: proven optimal\n"),
            "{name}:\n{text}"
        );
    }
    let budgeted = stdout_of(&solve(&[&query_path("l8-sustained-ac17"), "--budget", "3"]));
    assert!(
        budgeted.contains("\nOptimality: best found, gap ≤ "),
        "{budgeted}"
    );
    assert!(!budgeted.contains("proven optimal"), "{budgeted}");
    let one = stdout_of(&solve(&[&query_path("l8-sustained-ac17"), "--budget", "1"]));
    assert!(
        one.contains("\nOptimality: best found, gap unbounded\n"),
        "{one}"
    );
}
