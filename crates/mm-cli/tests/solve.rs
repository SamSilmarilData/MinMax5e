//! `mm-cli solve` as a process (spec #89, seam 1; #99).

mod common;

use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::{AdvantageState, Build, Query, Resistance, RulingSet};
use mm_rules_2024::Rules2024;
use mm_solver::{Lens, Options};
use mm_testkit::keys::Keys;
use mm_testkit::{brute_force, fixtures};
use serde::{Deserialize, Serialize};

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

/// A shown Build and its E, which a snapshot may hold without its alternatives.
#[derive(Debug, Serialize, Deserialize)]
struct Shown {
    entry: ShownEntry,
    dpr: f64,
}

#[derive(Debug, Serialize, Deserialize)]
struct ShownEntry {
    canonical: Build,
}

/// `solve --format ron`'s output split into the result as the result goldens hold it, and
/// the S2′ counters, the last field, as their own snapshot holds them (why they are apart:
/// `mm_solver::Work`'s doc).
fn result_and_counters(ron: &str) -> (String, String) {
    let (result, counters) = ron
        .split_once("\n    counters: ")
        .expect("the counters are the last field");
    let counters = counters
        .strip_suffix(",\n)\n")
        .expect("the counters close the output");
    // Nested one level in, each line of the counters after the first is indented by 4.
    let counters: Vec<&str> = (counters.lines())
        .map(|line| line.strip_prefix("    ").unwrap_or(line))
        .collect();
    (format!("{result}\n)\n"), counters.join("\n") + "\n")
}

fn solved(ron: &str) -> Solved {
    ron::Options::default()
        .from_str(ron)
        .expect("the result parses")
}

/// Asserts that `query`'s top 3 by E before diversity are brute force's top 3 kits, to the
/// bit; that `shown`, its result as printed, keeps brute force's #1 first (diversity never
/// changes it); and that each shown Build's E is brute force's for it.
fn assert_brute_forces(query: &Query, shown: &[Shown], what: &str) {
    let pack = fixtures::pack::<Rules2024>();
    let expected = brute_force::ranked_kits(brute_force::ranked(
        brute_force::evaluate_all(&pack, query, &RulingSet::default()),
        query,
    ));
    let result = mm_solver::solve(&pack, query, &Options::default()).expect("solves");
    let (pool, point) = (&result.pool, result.pool.grid().query_point());
    let top = pool.rank(point, &Lens::Expected);
    for (got, want) in top.iter().take(3).zip(&expected) {
        assert_eq!(got.candidate.entry.canonical, want.build, "{what}");
        let e = got.e(point);
        assert_eq!(e.to_bits(), want.dpr(query).to_bits(), "{what}");
    }
    assert_eq!(shown.len(), 3, "{what}");
    assert_eq!(shown[0].entry.canonical, expected[0].build, "{what}");
    for got in shown {
        let want = (expected.iter())
            .find(|kit| kit.build == got.entry.canonical)
            .expect("a kit of the space");
        // RON prints the shortest text that reads back as the same f64.
        assert_eq!(got.dpr.to_bits(), want.dpr(query).to_bits(), "{what}");
    }
}

#[test]
fn each_fixture_querys_result_is_snapshotted_and_keeps_brute_forces_number_1() {
    // The near-duplicate Query's unpruned #2 and #3 share #1's Build Signature (the
    // greatblade with the duelist, a fighting style it cannot use, and the plainblade, a
    // weapon of the same style), so its snapshot shows the best of two other signatures in
    // their place: the spellblade, and the vanguard with Athlete in place of Heavy Hitter;
    // the duelist is #1's Sidegrade. The headline Query's #1 is unchanged.
    for name in fixtures::queries() {
        let ron = stdout_of(&solve(&[&query_path(&name), "--format", "ron"]));
        let (result, _) = result_and_counters(&ron);
        insta::assert_snapshot!(name.clone(), result);
        assert_brute_forces(&fixtures::query(&name), &solved(&ron).ranked, &name);
    }
}

#[test]
fn each_fixture_querys_s2_counters_are_snapshotted_apart_from_its_result() {
    for name in fixtures::queries() {
        let ron = stdout_of(&solve(&[&query_path(&name), "--format", "ron"]));
        let (_, counters) = result_and_counters(&ron);
        insta::assert_snapshot!(format!("{name}-counters"), counters);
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

/// The headline Query as flags, with every other figure the default.
const HEADLINE_FLAGS: [&str; 6] = ["--level", "8", "--mode", "sustained", "--ac", "17"];

#[test]
fn with_no_file_the_flags_and_defaults_make_the_headline_query_under_point_buy() {
    // The headline Query's target HP is the Encounter Baseline's at CR 8, and its day and
    // Nova horizon are the defaults. Its file gives two arrays; the default is point buy.
    let mut flags = HEADLINE_FLAGS.to_vec();
    flags.extend(["--format", "ron"]);
    let from_flags = solve(&flags);
    let from_file = solve(&[
        &query_path("l8-sustained-ac17"),
        "--base-arrays",
        "point-buy",
        "--format",
        "ron",
    ]);
    assert_eq!(stdout_of(&from_flags), stdout_of(&from_file));
}

#[test]
fn by_default_a_solve_takes_every_point_buy_array_and_counts_the_skybands_collapse() {
    // Point buy's 191,587 arrays fall to one for each Str score from 8 to 15: the fixture
    // pack reads Str alone, so arrays that agree on it make the same kits.
    let mut flags = HEADLINE_FLAGS.to_vec();
    flags.extend(["--format", "ron"]);
    let ron = stdout_of(&solve(&flags));
    // The shown Builds and their E, as the standard-array test below snapshots them.
    let shown = ron::ser::to_string_pretty(&solved(&ron).ranked, ron::ser::PrettyConfig::default())
        .expect("serialises");
    insta::assert_snapshot!("l8-sustained-ac17-point-buy", shown);
    let (_, counters) = result_and_counters(&ron);
    assert!(
        counters.contains("arrays_generated: 191587,") && counters.contains("arrays_left: 8,"),
        "{counters}"
    );
    insta::assert_snapshot!("l8-sustained-ac17-point-buy-counters", counters);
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
        "the top 20 at each of 288 grid points\nTop 3 by the Expected Lens (E), one per Build \
         Signature, re-ranked for diversity:\n",
        "    E by AC    10–25: ",
        "Rulings read: R-TST-HEW-BONUS = attack-action-only",
        // The twin species is a DPR-neutral alternative, and the greatblade with the
        // duelist is #1's Sidegrade.
        "    DPR-neutral alternatives:\n      species  2024:species/test-kin|tst\n",
        "    Sidegrades:\n      E 26.078  origin ",
        // The spellblade, #2, fills the list from below the floor.
        "#2  E 24.036  SD 7.146  p10 8.0  p50 21.0  p90 34.0  Floor 8.0\n    relevance  87.3% of \
         #1, below the 90% Quality floor: shown to fill the list\n",
        "2024:feat/test-duelist|tst, 2024:feat/test-heavy-hitter|tst\n",
        // The counters follow the Optimality line; the time is read by no test.
        "\nOptimality: proven optimal\nS2′ counters for the Partition (Inline executor):\n    \
         lattice    ",
        " distinct kits, ",
        " Kit Shapes, ",
        " origin-and-feats rows the skyline dropped\n    arrays     ",
        // The file gives two Base arrays, which agree on no score the pack reads.
        "    arrays     2 Base arrays generated, 2 left after the K-skyband\n    screened   ",
        // ADR-0057's prune ratio: 51 kits evaluated of the Partition's 84.
        "    screened   51 of 84 kits (prune ratio 60.7%), pruned 33, unexplored 0\n",
        "\n    slack      at the Query's grid point, least ",
        "\n    Tape       ",
        " nodes × Lanes read\n    pool       ",
        " Candidates of at most 5760\n    exact      3 finalists\n",
        "\nWall-clock: ",
        "QueryFp ",
    ] {
        assert!(text.contains(line), "{line:?} missing from:\n{text}");
    }
    assert_eq!(text.matches("\n#").count(), 3, "{text}");
}

#[test]
fn adv_and_resist_rank_at_the_grid_point_asked_for() {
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
            let shown = solved(&ron).ranked;
            assert_brute_forces(&query, &shown, &format!("{adv}, {resist}"));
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
        text.contains(
            "Top 3 by the Robust Lens (minimax regret over AC 14–20), one per Build Signature"
        ),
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

/// The error `mm-cli solve <args>…` fails with, run from the fixtures directory so that
/// the paths it names are relative and its snapshot is machine-independent.
fn refusal(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .current_dir(fixtures::dir())
        .arg("solve")
        .args(args)
        .output()
        .expect("mm-cli runs");
    assert_ne!(output.status.code(), Some(101), "it panicked: {output:?}");
    stderr_of_failure(&output)
}

/// The headline Query as flags on the fixture pack, from the fixtures directory, at
/// `level`, with a target HP so that no level needs the Encounter Baseline.
fn headline_at(level: &str) -> Vec<&str> {
    vec![
        "--pack-dir",
        "pack",
        "--level",
        level,
        "--mode",
        "sustained",
        "--ac",
        "17",
        "--hp",
        "100",
    ]
}

#[test]
fn a_level_outside_1_to_20_is_refused_before_any_build_is_compiled() {
    insta::assert_snapshot!("level-0", refusal(&headline_at("0")));
    insta::assert_snapshot!("level-21", refusal(&headline_at("21")));
    let dir = std::env::temp_dir().join(format!("mm-cli-solve-level-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temp dir");
    let text = std::fs::read_to_string(query_path("l8-sustained-ac17")).expect("reads");
    let file = dir.join("level-0.ron");
    assert!(text.contains("level: 8,"), "{text}");
    std::fs::write(&file, text.replace("level: 8,", "level: 0,")).expect("writes");
    let path = file.to_str().expect("a UTF-8 path");
    let error = refusal(&[path, "--pack-dir", "pack"]);
    std::fs::remove_dir_all(&dir).expect("removes the temp dir");
    insta::assert_snapshot!("query-file-level-0", error.replace(path, "<level-0.ron>"));
}

#[test]
fn content_the_pack_lacks_or_has_as_another_kind_is_refused_by_id() {
    for (name, flag, id) in [
        ("unknown-class", "--class", "2024:class/nope|tst"),
        (
            "subclass-as-class",
            "--class",
            "2024:subclass/test-crusader/test-hexsworn|tst",
        ),
        ("unknown-require", "--require", "2024:feat/nope|tst"),
        ("unknown-forbid", "--forbid", "2024:feat/nope|tst"),
    ] {
        let mut args = headline_at("8");
        args.extend([flag, id]);
        let error = refusal(&args);
        assert!(error.contains(id), "{error}");
        insta::assert_snapshot!(name, error);
    }
}

#[test]
fn a_build_that_does_not_compile_is_named_by_its_content_ids_and_its_cause_shown_once() {
    let mut args = headline_at("1");
    args.extend(["--pack-dir", "malformed/unencoded"]);
    args.extend(["--class", "2024:class/test-unencoded|tst"]);
    let error = refusal(&args);
    assert_eq!(error.matches("has no encoding").count(), 1, "{error}");
    assert!(!error.contains("Build {"), "{error}");
    insta::assert_snapshot!("does-not-compile", error);
}

#[test]
fn an_id_both_required_and_forbidden_is_refused_by_id() {
    let mut args = headline_at("8");
    let folk = "2024:species/test-folk|tst";
    args.extend(["--require", folk, "--forbid", folk]);
    insta::assert_snapshot!("required-and-forbidden", refusal(&args));
}

#[test]
fn a_pack_with_no_class_is_refused_and_pointed_at_pack_dir() {
    // The embedded 2024 pack alone: it has no class records until build-order step 6.
    let error = refusal(&["--level", "8", "--mode", "sustained", "--ac", "17"]);
    assert!(error.contains("--pack-dir"), "{error}");
    insta::assert_snapshot!("no-class", error);
}

#[test]
fn a_class_whose_encoding_stops_below_the_level_is_left_out() {
    // The fixture classes are encoded through level 8: the crusader's slot table has 8
    // rows, and the warrior casts no spells, so at level 9 only the warrior is left.
    let text = stdout_of(&solve(&["--level", "9", "--ac", "17", "--hp", "100"]));
    assert!(text.contains("2024:class/test-warrior|tst 9"), "{text}");
    assert!(!text.contains("test-crusader"), "{text}");
    let mut crusader = headline_at("9");
    crusader.extend(["--class", "2024:class/test-crusader|tst"]);
    insta::assert_snapshot!("no-class-at-level", refusal(&crusader));
    let mut forbidden = headline_at("8");
    forbidden.extend(["--forbid", "2024:class/test-crusader|tst"]);
    forbidden.extend(["--forbid", "2024:class/test-warrior|tst"]);
    insta::assert_snapshot!("no-legal-build", refusal(&forbidden));
}

#[test]
fn each_alternative_origin_reads_as_its_difference_from_the_shown_build() {
    let text = stdout_of(&solve(&[&query_path("l8-sustained-ac17")]));
    // #1 is Str 18 Dex 13 Con 16 with test-athlete, test-great-style and
    // test-heavy-hitter (spec #143, C1's example).
    let first = text
        .split("\n#2 ")
        .next()
        .expect("a #1")
        .split("    DPR-neutral alternatives:\n")
        .nth(1)
        .expect("#1 has alternatives")
        .split("    Sidegrades")
        .next()
        .expect("then its Sidegrades");
    assert_eq!(
        first,
        "      origin   test-durable for test-athlete\n\
         \x20     origin   Dex 14 Con 15\n\
         \x20     origin   Dex 14 Con 15; test-durable for test-athlete\n\
         \x20     origin   Dex 15 Con 14\n\
         \x20     origin   Str 19 Con 15\n\
         \x20     origin   Str 19 Dex 14 Con 14\n",
        "{text}"
    );
}

#[test]
fn base_arrays_overrides_the_query_files_with_the_standard_arrays_720_placements() {
    // The near-duplicate Query gives the standard array's Str-first and Dex-first
    // placements; `--base-arrays standard-array` widens it to all 720.
    let ron = stdout_of(&solve(&[
        &query_path("l5-nova-ac15-warrior"),
        "--base-arrays",
        "standard-array",
        "--format",
        "ron",
    ]));
    // The shown Builds and their E: in full, the result lists about 700 DPR-neutral
    // origins, the same scores placed elsewhere among the abilities no Build reads.
    let shown = ron::ser::to_string_pretty(&solved(&ron).ranked, ron::ser::PrettyConfig::default())
        .expect("serialises");
    insta::assert_snapshot!("l5-nova-ac15-warrior-standard-array", shown);
    let (_, counters) = result_and_counters(&ron);
    insta::assert_snapshot!("l5-nova-ac15-warrior-standard-array-counters", counters);
    let given = stdout_of(&solve(&[
        &query_path("l5-nova-ac15-warrior"),
        "--format",
        "ron",
    ]));
    assert_ne!(ron, given);
}
