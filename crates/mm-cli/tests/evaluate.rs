//! `mm-cli evaluate` as a process (spec #12, seam 1).

mod common;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_testkit::keys::Keys;
use mm_testkit::tolerance::{assert_close, assert_rounds_to};
use serde::Deserialize;

fn fixture(path: &str) -> PathBuf {
    mm_testkit::fixtures::dir().join(path)
}

fn fixture_text(path: &str) -> String {
    std::fs::read_to_string(fixture(path)).expect("fixture exists")
}

/// Runs `mm-cli evaluate <build> --pack-dir <pack> <extra>…`.
fn evaluate_with(build: &Path, pack: &Path, extra: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("evaluate")
        .arg(build)
        .arg("--pack-dir")
        .arg(pack)
        .args(extra)
        .output()
        .expect("mm-cli runs")
}

/// `first` followed by `rest`, as one argument list.
fn args<'a>(first: &[&'a str], rest: &[&'a str]) -> Vec<&'a str> {
    first.iter().chain(rest).copied().collect()
}

/// Evaluates the fixture Build `build` on the fixture pack against AC 16.
fn evaluate(build: &str, extra: &[&str]) -> Output {
    evaluate_with(
        &fixture(build),
        &fixture("pack"),
        &args(&["--ac", "16"], extra),
    )
}

/// Evaluates the fixture Build `build` on the fixture pack, with no target given.
fn evaluate_untargeted(build: &str, extra: &[&str]) -> Output {
    evaluate_with(&fixture(build), &fixture("pack"), extra)
}

/// Writes `contents` to `name` under the scratch directory `dir`, and returns its path.
fn scratch_file(dir: &str, name: &str, contents: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(dir)
        .join(name);
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
    std::fs::write(&path, contents).expect("scratch file");
    path
}

/// The parts of `--format ron` output these tests read.
#[derive(Debug, Deserialize)]
struct Evaluation {
    shape_key: String,
    params_fp: String,
    target_ac: i32,
    target_hp: u32,
    rulings: BTreeMap<String, String>,
    nova: Option<Mode>,
    sustained: Option<Mode>,
}

impl Evaluation {
    /// The fingerprints: the `ShapeKey` and the `ParamsFp`.
    fn keys(self) -> Keys {
        Keys {
            shape_key: self.shape_key,
            params_fp: self.params_fp,
        }
    }

    /// The Nova result, which these tests expect.
    fn nova(&self) -> &Mode {
        self.nova.as_ref().expect("a Nova result")
    }

    /// The Sustained result, which these tests expect.
    fn sustained(&self) -> &Mode {
        self.sustained.as_ref().expect("a Sustained result")
    }
}

#[derive(Debug, Deserialize)]
struct Mode {
    rounds: u32,
    encounters: u32,
    lanes: Vec<Lane>,
}

impl Mode {
    /// The lane at `ac`: `mm_testkit::evaluation::lane`'s lookup, written again because
    /// this test reads the CLI's RON into its own [`Lane`], not the engine's `LaneResult`.
    ///
    /// # Panics
    /// If `ac` has no lane.
    #[track_caller]
    fn lane(&self, ac: i32) -> &Lane {
        self.lanes
            .iter()
            .find(|lane| lane.ac == ac)
            .unwrap_or_else(|| panic!("no lane at AC {ac}"))
    }
}

#[derive(Debug, Deserialize)]
struct Lane {
    ac: i32,
    dpr: f64,
    sd: f64,
    minimum: f64,
    band: Band,
    /// One per encounter.
    kill: Vec<Kill>,
}

#[derive(Debug, Deserialize)]
struct Kill {
    time_to_kill: Vec<f64>,
    kill_probability: Vec<f64>,
}

#[derive(Debug, Deserialize)]
struct Band {
    p10: f64,
    p50: f64,
    p90: f64,
    floor: f64,
}

fn evaluation(output: &Output) -> Evaluation {
    evaluation_of(&stdout_of(output))
}

/// The `--format ron` output `ron`, read back.
fn evaluation_of(ron: &str) -> Evaluation {
    ron::from_str(ron).expect("the RON output is an Evaluation")
}

// Exact fractions, so `assert_close` (spec #12's 1e-12 relative bound) applies.
// By hand, for the level-1 warrior (one 2d6 + 3 attack at +5) against AC 16:
// it needs an 11, so miss 10/20, hit 9/20, crit 1/20. A hit deals 2d6 + 3 (mean 10,
// E[X²] = 35/6 + 100 = 635/6); a crit doubles the dice, 4d6 + 3 (mean 17,
// E[X²] = 35/3 + 289 = 902/3).
// Mean per round = 9/20 · 10 + 1/20 · 17 = 5.35.
// E[X²] per round = 9/20 · 635/6 + 1/20 · 902/3 = 751.9/12, so Var = 751.9/12 − 5.35².
// Nova is rounds 1–2, independent here, so the SD of the per-round average is
// √(2 · Var) / 2 ≈ 4.12528.
const WARRIOR_1_DPR_AC16: f64 = 5.35;
const WARRIOR_1_VAR_PER_ROUND_AC16: f64 = 751.9 / 12.0 - 5.35 * 5.35;

#[test]
fn evaluate_matches_the_hand_derived_nova_dpr_and_sd_at_ac_16() {
    let evaluation = evaluation(&evaluate("builds/warrior-1.ron", &["--format", "ron"]));
    let lane = evaluation.nova().lane(16);
    assert_close(lane.dpr, WARRIOR_1_DPR_AC16);
    assert_close(lane.sd, (2.0 * WARRIOR_1_VAR_PER_ROUND_AC16).sqrt() / 2.0);
    let acs: Vec<i32> = evaluation.nova().lanes.iter().map(|lane| lane.ac).collect();
    assert_eq!(acs, (10..=25).collect::<Vec<_>>(), "one lane per AC 10–25");
}

/// The DPR and SD printed on the table row for `ac`, and whether that row is highlighted.
fn table_row(text: &str, ac: i32) -> (bool, f64, f64) {
    text.lines()
        .find_map(|line| {
            let highlighted = line.starts_with('>');
            let mut cells = line.trim_start_matches('>').split_whitespace();
            (cells.next()? == ac.to_string()).then(|| {
                let dpr = cells.next().expect("DPR cell").parse().expect("DPR number");
                let sd = cells.next().expect("SD cell").parse().expect("SD number");
                (highlighted, dpr, sd)
            })
        })
        .unwrap_or_else(|| panic!("no row for AC {ac} in:\n{text}"))
}

#[test]
fn evaluate_prints_nova_dpr_and_sd_across_ac_with_the_target_highlighted() {
    let text = stdout_of(&evaluate("builds/warrior-1.ron", &[]));

    let (highlighted, dpr, sd) = table_row(&text, 16);
    assert!(
        highlighted,
        "AC 16 is the target and is highlighted:\n{text}"
    );
    // The table prints three decimals: 5.35 and 4.12528 to the nearest 0.001.
    assert_eq!((dpr, sd), (5.350, 4.125));

    for ac in 10..=25 {
        let (highlighted, _, _) = table_row(&text, ac);
        assert_eq!(highlighted, ac == 16, "only the target AC is highlighted");
    }
}

/// The path of every fixture Build, sorted.
fn fixture_builds() -> Vec<PathBuf> {
    let mut builds: Vec<PathBuf> = std::fs::read_dir(fixture("builds"))
        .expect("the builds directory")
        .map(|entry| entry.expect("a directory entry").path())
        .collect();
    builds.sort();
    builds
}

/// Every evaluate golden in `--format ron`, as `(name, output)`: each fixture Build against
/// the default target, then the assumptions-file and flipped-Ruling cases.
fn ron_goldens() -> Vec<(String, String)> {
    let mut goldens: Vec<(String, String)> = fixture_builds()
        .iter()
        .map(|build| {
            let name = build.file_stem().expect("a file name").to_string_lossy();
            let ron = stdout_of(&evaluate_with(
                build,
                &fixture("pack"),
                &["--format", "ron"],
            ));
            (name.into_owned(), ron)
        })
        .collect();

    let hand_count = hand_count_path();
    let args = with_hand_count(&hand_count, &["--format", "ron"]);
    let ron = stdout_of(&evaluate_untargeted("builds/warrior-1.ron", &args));
    goldens.push(("warrior-1-hand-count".to_owned(), ron));

    let flipped = hew_with_pb();
    let ron = stdout_of(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--rulings", &flipped, "--format", "ron"],
    ));
    goldens.push(("warrior-5-hew-with-pb".to_owned(), ron));
    goldens
}

/// A quoted fingerprint after its field name: an `Fp` serializes as 32 hex digits.
const FINGERPRINT: &str = r#"(\w+): "[0-9a-f]{32}""#;

// The goldens redact the fingerprints and the keys snapshot holds them, so a fingerprint
// bump changes only the keys snapshot and a changed number shows in a golden (#70).
#[test]
fn every_ron_golden_is_snapshotted_with_its_fingerprints_in_the_keys_snapshot() {
    let mut keys = BTreeMap::new();
    for (name, ron) in ron_goldens() {
        // No result is negative, so a −0.0 is a sign error, such as an empty `f64` `sum`.
        assert!(
            !ron.contains("-0.0"),
            "{name} prints a negative zero:\n{ron}"
        );
        insta::with_settings!({ filters => vec![(FINGERPRINT, r#"$1: "[$1]""#)] }, {
            insta::assert_snapshot!(name.as_str(), ron);
        });
        keys.insert(name, evaluation_of(&ron).keys());
    }
    insta::assert_ron_snapshot!("keys", keys);
}

// The hidden `--engine` flag (spec #89, seam 2). RON prints every float in full, so equal
// output is equal bits. The Tape, the default, gives every number and the Turn Plan.
#[test]
fn on_the_tape_every_fixture_build_prints_what_the_interpreter_prints() {
    let hand_count = fixture(HAND_COUNT);
    let hand_count = hand_count.to_str().expect("a UTF-8 path");
    for build in fixture_builds() {
        for mode in ["nova", "sustained", "both"] {
            for assumptions in [&[][..], &["--assumptions", hand_count]] {
                let on = |engine| {
                    let flags = ["--mode", mode, "--engine", engine, "--format", "ron"];
                    let flags: Vec<&str> = flags
                        .into_iter()
                        .chain(assumptions.iter().copied())
                        .collect();
                    stdout_of(&evaluate_with(&build, &fixture("pack"), &flags))
                };
                assert_eq!(
                    on("tape"),
                    on("interp"),
                    "{}, {mode}, {assumptions:?}",
                    build.display()
                );
            }
        }
    }
}

/// The AC 16 lane of `build` evaluated over Nova round 1 alone: a single round's DPR
/// and SD (GLOSSARY.md, **SD**).
fn round_1_at_ac_16(build: &str) -> Lane {
    ac_16_lane(build, &["--nova-rounds", "1"])
}

/// The AC 16 lane of `build` evaluated with the flags `extra`.
fn ac_16_lane(build: &str, extra: &[&str]) -> Lane {
    evaluation(&evaluate(build, &args(extra, &["--format", "ron"])))
        .nova
        .expect("a Nova result")
        .lanes
        .into_iter()
        .find(|lane| lane.ac == 16)
        .expect("an AC 16 lane")
}

// Research 03 §7.2's figures are rounded, so each is checked to within half a unit of its
// last stated digit.

#[test]
fn the_level_5_warrior_prints_research_03_mean_and_sd_for_nova_round_1() {
    let text = stdout_of(&evaluate("builds/warrior-5.ron", &["--nova-rounds", "1"]));
    assert!(
        text.lines()
            .nth(1)
            .is_some_and(|line| line.starts_with("Nova DPR, round 1,")),
        "{text}"
    );
    let (highlighted, dpr, sd) = table_row(&text, 16);
    assert!(highlighted, "{text}");
    // The table prints three decimals. Under R-TST-HEW-BONUS's default, the feat's +PB on
    // Attack-action hits does not reach the crit-gated Bonus Action attack: 22.897, not
    // the 23.07 of the alternative reading (research 03 §7.2, "Hew counted with +PB").
    assert_rounds_to("mean", dpr, 22.897, 0.001);
    assert_rounds_to("SD", sd, 10.26, 0.01);
    // Then the minimum and the Band (p10, p50, p90, Floor), to one decimal.
    let row = text
        .lines()
        .find(|line| line.starts_with('>'))
        .expect("the target row");
    let band: Vec<&str> = row.split_whitespace().skip(4).collect();
    assert_eq!(band, ["8.0", "8.0", "20.0", "34.0", "8.0"], "{text}");
}

#[test]
fn with_hp_the_text_output_prints_kill_odds_by_round() {
    let text = stdout_of(&evaluate("builds/warrior-1.ron", &["--hp", "6"]));
    // The hand count above: 39/80 in round 1, 59/80 by round 2.
    assert!(text.contains("Against 6 HP at AC 16, by round:"), "{text}");
    let rows: Vec<Vec<&str>> = text
        .lines()
        .skip_while(|line| !line.contains("Time-to-kill"))
        .skip(1)
        .take(2)
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows,
        [["1", "48.75%", "48.75%"], ["2", "25.00%", "73.75%"]],
        "{text}"
    );
    assert!(text.contains("survives the horizon: 26.25%"), "{text}");
}

#[test]
fn the_level_5_warrior_reproduces_research_03_reliability_band_for_nova_round_1() {
    assert_research_03_band(&round_1_at_ac_16("builds/warrior-5.ron"));
}

/// Research 03 §7.2's round: minimum 8, p10 8, median 20, p90 34. Both attacks graze (8)
/// with probability 0.40² = 0.16, more than a tenth, so the worst tenth of rounds is all
/// 8s: the Floor is 8 too.
fn assert_research_03_band(lane: &Lane) {
    assert_close(lane.minimum, 8.0);
    let band = &lane.band;
    assert_close(band.p10, 8.0);
    assert_close(band.p50, 20.0);
    assert_close(band.p90, 34.0);
    assert_close(band.floor, 8.0);
}

#[test]
fn over_two_rounds_the_band_is_still_that_of_a_round() {
    // The warrior's rounds are alike and spend nothing, so a round picked from rounds 1–2
    // has research 03 §7.2's round distribution: the Floor is the worst 10% of rounds,
    // not of two-round totals.
    assert_research_03_band(&ac_16_lane("builds/warrior-5.ron", &["--nova-rounds", "2"]));
}

/// The AC 16 lane's Kill odds for `build` over the default Nova horizon (rounds 1–2)
/// against `hp`.
fn kill_at_ac_16(build: &str, hp: &str) -> Kill {
    let [kill] = <[Kill; 1]>::try_from(ac_16_lane(build, &["--hp", hp]).kill)
        .expect("Nova is one encounter");
    kill
}

// By hand, for the level-1 warrior (one 2d6 + 3 attack: miss 1/2, hit 9/20, crit 1/20 at
// AC 16) against a 6 HP target over rounds 1–2. A hit deals at least 5 and fells it
// unless the 2d6 is 2 (1/36); a crit deals at least 7.
// Round 1: 9/20 · 35/36 + 1/20 = 39/80.
// It survives both rounds only on totals below 6: two misses (1/4), or a miss and a hit
// for exactly 5, in either order (2 · 1/2 · 9/20 · 1/36 = 1/80); two hits deal at least
// 10. So by round 2: 1 − 21/80 = 59/80, and the first kill is in round 2 with 20/80.
#[test]
fn time_to_kill_and_kill_probability_match_a_hand_count() {
    let kill = kill_at_ac_16("builds/warrior-1.ron", "6");
    assert_eq!(kill.kill_probability.len(), 2, "one entry per round");
    assert_close(kill.kill_probability[0], 39.0 / 80.0);
    assert_close(kill.kill_probability[1], 59.0 / 80.0);
    assert_close(kill.time_to_kill[0], 39.0 / 80.0);
    assert_close(kill.time_to_kill[1], 20.0 / 80.0);
}

// The Encounter Baseline (ADR-0024): CR equals character level, AC from research 03
// §5.3's "Default AC" column (Dunn's table), HP = 10 + 17·CR worked by hand.

#[test]
fn with_no_target_flags_evaluate_uses_the_encounter_baseline_and_prints_it() {
    let five = evaluation(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--format", "ron"],
    ));
    // CR 5: AC 15, HP 10 + 85 = 95.
    assert_eq!((five.target_ac, five.target_hp), (15, 95));
    let one = evaluation(&evaluate_untargeted(
        "builds/warrior-1.ron",
        &["--format", "ron"],
    ));
    // CR 1: AC 14, HP 10 + 17 = 27.
    assert_eq!((one.target_ac, one.target_hp), (14, 27));

    let text = stdout_of(&evaluate_untargeted("builds/warrior-5.ron", &[]));
    assert!(
        text.contains("Target: AC 15, 95 HP (Encounter Baseline, CR 5)"),
        "{text}"
    );
    assert!(table_row(&text, 15).0, "AC 15 is highlighted:\n{text}");
    assert!(text.contains("Against 95 HP at AC 15, by round:"), "{text}");
}

#[test]
fn a_target_flag_overrides_only_its_own_figure_of_the_baseline() {
    let ac = evaluation(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--ac", "18", "--format", "ron"],
    ));
    assert_eq!((ac.target_ac, ac.target_hp), (18, 95));
    let hp = evaluation(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--hp", "40", "--format", "ron"],
    ));
    assert_eq!((hp.target_ac, hp.target_hp), (15, 40));

    let text = stdout_of(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--ac", "18"],
    ));
    assert!(
        text.contains("Target: AC 18 (--ac), 95 HP (Encounter Baseline, CR 5)"),
        "{text}"
    );
}

/// The fixture Assumption Set: AC 16 and 6 HP, the hand count's target.
const HAND_COUNT: &str = "assumptions/hand-count.ron";

/// The path of the fixture Assumption Set.
fn hand_count_path() -> String {
    fixture(HAND_COUNT)
        .into_os_string()
        .into_string()
        .expect("a UTF-8 path")
}

/// `--assumptions <path>` followed by `extra`.
fn with_hand_count<'a>(path: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    args(&["--assumptions", path], extra)
}

#[test]
fn an_assumptions_file_replaces_the_defaults_and_feeds_the_kill_odds() {
    let path = hand_count_path();
    let path = path.as_str();
    let args = with_hand_count(path, &["--format", "ron"]);
    let evaluation = evaluation(&evaluate_untargeted("builds/warrior-1.ron", &args));
    assert_eq!((evaluation.target_ac, evaluation.target_hp), (16, 6));
    // The hand count beside `time_to_kill_and_kill_probability_match_a_hand_count`.
    let kill = &evaluation.nova().lane(16).kill[0];
    assert_close(kill.kill_probability[0], 39.0 / 80.0);
    assert_close(kill.kill_probability[1], 59.0 / 80.0);

    let text = stdout_of(&evaluate_untargeted(
        "builds/warrior-1.ron",
        &with_hand_count(path, &[]),
    ));
    assert!(
        text.contains(&format!("Target: AC 16, 6 HP ({path})")),
        "{text}"
    );
}

#[test]
fn flags_take_precedence_over_the_assumptions_file() {
    let path = hand_count_path();
    let path = path.as_str();
    let args = with_hand_count(
        path,
        &["--hp", "30", "--nova-rounds", "1", "--format", "ron"],
    );
    let hp = evaluation(&evaluate_untargeted("builds/warrior-1.ron", &args));
    assert_eq!((hp.target_ac, hp.target_hp), (16, 30));
    let lane = &hp.nova().lanes[0];
    assert_eq!(
        lane.kill[0].kill_probability.len(),
        1,
        "--nova-rounds 1 wins"
    );

    let args = with_hand_count(path, &["--ac", "12", "--format", "ron"]);
    let ac = evaluation(&evaluate_untargeted("builds/warrior-1.ron", &args));
    assert_eq!((ac.target_ac, ac.target_hp), (12, 6));
}

#[test]
fn a_malformed_assumptions_file_is_a_clear_error_naming_it() {
    let set = fixture_text(HAND_COUNT);
    for (name, from, to, expected) in [
        (
            "unknown-field.ron",
            "nova_rounds: 2",
            "nova_rounds: 2, rounds: 3",
            "Unexpected field named `rounds`",
        ),
        ("zero-hp.ron", "target_hp: 6", "target_hp: 0", "nonzero"),
        (
            "late-rest.ron",
            "short_rests_after: [1]",
            "short_rests_after: [3]",
            "before the last of the 3",
        ),
    ] {
        let file = scratch_file("malformed-assumptions", name, &set.replace(from, to));
        let file = file.to_str().expect("a UTF-8 path");
        let stderr = stderr_of_failure(&evaluate_untargeted(
            "builds/warrior-1.ron",
            &["--assumptions", file],
        ));
        assert!(
            stderr.contains(&format!("parsing the Assumption Set in {file}")),
            "{stderr}"
        );
        assert!(stderr.contains(expected), "{name}: {stderr}");
    }
}

/// The level-1 warrior Build with `level` warrior levels, written under `dir`.
fn warrior_of_level(dir: &str, level: usize) -> PathBuf {
    let class = "\"2024:class/test-warrior|tst\"";
    let levels = vec![class; level].join(", ");
    let build = fixture_text("builds/warrior-1.ron").replace(
        &format!("levels: [{class}]"),
        &format!("levels: [{levels}]"),
    );
    assert!(build.contains(&levels), "the level list was replaced");
    scratch_file(dir, &format!("warrior-{level}.ron"), &build)
}

#[test]
fn the_encounter_baseline_matches_research_03_default_target_at_every_tabulated_level() {
    // Research 03 §5.3's "Default AC" column; HP = 10 + 17·level, by hand.
    for (level, ac, hp) in [
        (1, 14, 27),
        (3, 15, 61),
        (5, 15, 95),
        (8, 16, 146),
        (11, 17, 197),
        (13, 18, 231),
        (16, 19, 282),
        (17, 19, 299),
        (20, 20, 350),
    ] {
        let build = warrior_of_level("baseline", level);
        let evaluation = evaluation(&evaluate_with(
            &build,
            &fixture("pack"),
            &["--format", "ron"],
        ));
        assert_eq!(
            (evaluation.target_ac, evaluation.target_hp),
            (ac, hp),
            "level {level}"
        );
    }
}

#[test]
fn beyond_level_20_the_target_must_be_given() {
    let build = warrior_of_level("beyond-baseline", 21);
    let stderr = stderr_of_failure(&evaluate_with(&build, &fixture("pack"), &["--ac", "20"]));
    assert!(stderr.contains("give --ac and --hp"), "{stderr}");
    assert!(
        stderr.contains("a character level is 1 to 20, not 21"),
        "{stderr}"
    );

    let given = &["--ac", "20", "--hp", "400", "--format", "ron"];
    let evaluation = evaluation(&evaluate_with(&build, &fixture("pack"), given));
    assert_eq!((evaluation.target_ac, evaluation.target_hp), (20, 400));
}

#[test]
fn the_warrior_variants_reproduce_research_03_variant_table() {
    for (build, mean, sd) in [
        ("builds/warrior-5-no-hew.ron", 22.00, 8.64),
        ("builds/warrior-5-no-graze.ron", 19.54, 12.49),
        ("builds/warrior-5-no-style.ron", 21.53, 9.57),
    ] {
        let lane = round_1_at_ac_16(build);
        assert_rounds_to(&format!("{build} mean"), lane.dpr, mean, 0.01);
        assert_rounds_to(&format!("{build} SD"), lane.sd, sd, 0.01);
    }
}

#[test]
fn a_build_mixing_rulesets_is_rejected() {
    let build = fixture_text("builds/warrior-1.ron").replace(
        "\"2024:item/test-plainblade|tst\"",
        "\"test:item/test-plainblade|tst\"",
    );
    let build = scratch_file("mixed", "build.ron", &build);
    let stderr = stderr_of_failure(&evaluate_with(&build, &fixture("pack"), &[]));
    assert!(stderr.contains("mixes Rulesets (2024, test)"), "{stderr}");
}

#[test]
fn a_pack_id_from_another_ruleset_is_a_load_error() {
    let records = fixture_text("pack/records/test-content.ron").replace(
        "\"2024:item/test-greatblade|tst\"",
        "\"2014:item/test-greatblade|tst\"",
    );
    let records = scratch_file("cross-prefix", "pack/records/test-content.ron", &records);
    let pack = records.parent().and_then(Path::parent).expect("pack dir");
    let encoding = fixture_text("pack/encodings/test-warrior.ron");
    scratch_file("cross-prefix", "pack/encodings/test-warrior.ron", &encoding);

    let stderr = stderr_of_failure(&evaluate_with(&fixture("builds/warrior-1.ron"), pack, &[]));
    assert!(
        stderr.contains("2014:item/test-greatblade|tst belongs to Ruleset `2014`"),
        "{stderr}"
    );
    assert!(
        stderr.contains("test-content.ron"),
        "names the file: {stderr}"
    );
}

#[test]
fn equal_inputs_give_equal_fingerprints_and_new_numbers_change_only_the_params() {
    let keys = |output: &Output| evaluation(output).keys();
    let first = keys(&evaluate("builds/warrior-1.ron", &["--format", "ron"]));
    let again = keys(&evaluate("builds/warrior-1.ron", &["--format", "ron"]));
    assert_eq!(first, again);

    // Str 18 changes the to-hit and damage, not the structure of the turn.
    let stronger = fixture_text("builds/warrior-1.ron").replace("str: 16", "str: 18");
    let stronger = scratch_file("fingerprints", "build.ron", &stronger);
    let stronger = keys(&evaluate_with(
        &stronger,
        &fixture("pack"),
        &["--format", "ron"],
    ));
    assert_eq!(stronger.shape_key, first.shape_key, "same ShapeKey");
    assert_ne!(stronger.params_fp, first.params_fp, "different ParamsFp");
}

#[test]
fn a_rider_the_engine_cannot_run_yet_is_a_compile_error_naming_its_feature() {
    // A minimum die roll changes the weapon's own dice, so it cannot be limited.
    let feat = fixture_text("pack/encodings/test-great-style.ron").replace(
        "effect: MinimumDieRoll(3),",
        "limit: Some(OncePerTurn),\n                    effect: MinimumDieRoll(3),",
    );
    let pack = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("unsupported/pack");
    let _ = std::fs::remove_dir_all(&pack);
    copy_dir(&fixture("pack"), &pack);
    std::fs::write(pack.join("encodings/test-great-style.ron"), feat).expect("write");

    let stderr = stderr_of_failure(&evaluate_with(
        &fixture("builds/warrior-5-no-hew.ron"),
        &pack,
        &[],
    ));
    assert!(
        stderr.contains("Test Great Style has a rider the engine cannot run yet"),
        "{stderr}"
    );
}

/// Copies the directory tree `from` to `to`.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("create dir");
    for entry in std::fs::read_dir(from).expect("read dir") {
        let path = entry.expect("entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            copy_dir(&path, &target);
        } else {
            std::fs::copy(&path, &target).expect("copy");
        }
    }
}

/// The fixture Ruling Set that flips `R-TST-HEW-BONUS` to its alternative reading.
fn hew_with_pb() -> String {
    fixture("ruling-sets/hew-with-pb.ron")
        .into_os_string()
        .into_string()
        .expect("a UTF-8 path")
}

/// The Rulings `build` read, as `id → option`, evaluated with the flags `extra`.
fn rulings_read(build: &str, extra: &[&str]) -> Vec<(String, String)> {
    evaluation(&evaluate(build, &args(extra, &["--format", "ron"])))
        .rulings
        .into_iter()
        .collect()
}

/// One Ruling read, with its option, as `rulings_read` lists it.
fn read(ruling: &str, option: &str) -> Vec<(String, String)> {
    vec![(ruling.to_owned(), option.to_owned())]
}

#[test]
fn evaluate_lists_the_rulings_each_result_read_with_their_options() {
    // The heavy-weapon feat's +PB rider reads R-TST-HEW-BONUS for the crit-gated attack,
    // whose default is that the +PB stays with the Attack action.
    let default = read("R-TST-HEW-BONUS", "attack-action-only");
    assert_eq!(rulings_read("builds/warrior-5.ron", &[]), default);
    let flipped = &hew_with_pb();
    assert_eq!(
        rulings_read("builds/warrior-5.ron", &["--rulings", flipped]),
        read("R-TST-HEW-BONUS", "bonus-action-too")
    );
    // Without the crit-gated attack, or without the feat, nothing reads it.
    for build in ["builds/warrior-5-no-hew.ron", "builds/warrior-1.ron"] {
        assert_eq!(rulings_read(build, &[]), [], "{build}");
        assert_eq!(rulings_read(build, &["--rulings", flipped]), [], "{build}");
    }

    let text = stdout_of(&evaluate("builds/warrior-5.ron", &[]));
    assert!(
        text.contains("Rulings read: R-TST-HEW-BONUS = attack-action-only"),
        "{text}"
    );
    let text = stdout_of(&evaluate("builds/warrior-1.ron", &[]));
    assert!(text.contains("Rulings read: none"), "{text}");
}

#[test]
fn flipping_r_tst_hew_bonus_gives_research_03_alternative_reading() {
    // Research 03 §7.2's variant table, "Hew counted with +PB": 23.07, SD 10.68. By hand,
    // the crit-gated attack (taken with probability 0.0975) gains 0.60 · 3 = 1.8 on
    // average: 22.897 + 0.0975 · 1.8 = 23.0725.
    let flipped = &hew_with_pb();
    let lane = ac_16_lane(
        "builds/warrior-5.ron",
        &["--nova-rounds", "1", "--rulings", flipped],
    );
    assert_rounds_to("mean", lane.dpr, 23.07, 0.01);
    assert_rounds_to("SD", lane.sd, 10.68, 0.01);
    let default = round_1_at_ac_16("builds/warrior-5.ron");
    assert_close(lane.dpr - default.dpr, 0.0975 * 1.8);
}

/// The fingerprints of `build` at AC 16, with the flags `extra`.
fn fingerprints(build: &str, extra: &[&str]) -> Keys {
    evaluation(&evaluate(build, &args(extra, &["--format", "ron"]))).keys()
}

#[test]
fn flipping_a_ruling_changes_the_fingerprints_of_only_the_builds_that_read_it() {
    let flipped = &hew_with_pb();
    let flip = ["--rulings", flipped.as_str()];
    for build in [
        "builds/warrior-5.ron",
        "builds/warrior-5-no-graze.ron",
        "builds/warrior-5-no-style.ron",
    ] {
        let (unflipped, flipped) = (fingerprints(build, &[]), fingerprints(build, &flip));
        // The Ruling decides a number, not which attacks exist (architecture §2.1), so it
        // is recorded by the params alone (ADR-0052 amendment).
        assert_eq!(
            unflipped.shape_key, flipped.shape_key,
            "{build}: same ShapeKey"
        );
        assert_ne!(
            unflipped.params_fp, flipped.params_fp,
            "{build}: new ParamsFp"
        );
    }
    for build in ["builds/warrior-5-no-hew.ron", "builds/warrior-1.ron"] {
        assert_eq!(
            fingerprints(build, &[]),
            fingerprints(build, &flip),
            "{build}"
        );
    }
}

#[test]
fn setting_a_ruling_to_its_default_gives_the_same_fingerprints_as_leaving_it_unset() {
    let set = scratch_file(
        "rulings-default",
        "default.ron",
        &fixture_text("ruling-sets/hew-with-pb.ron")
            .replace("bonus-action-too", "attack-action-only"),
    );
    let set = set.to_str().expect("a UTF-8 path");
    assert_eq!(
        fingerprints("builds/warrior-5.ron", &[]),
        fingerprints("builds/warrior-5.ron", &["--rulings", set])
    );
}

#[test]
fn an_unknown_ruling_or_option_in_the_rulings_file_is_a_clear_error() {
    let set = fixture_text("ruling-sets/hew-with-pb.ron");
    for (name, from, to, expected) in [
        (
            "unknown-ruling.ron",
            "R-TST-HEW-BONUS",
            "R-TST-NO-SUCH",
            "no Ruling `R-TST-NO-SUCH` in the pack",
        ),
        (
            "unknown-option.ron",
            "bonus-action-too",
            "always",
            "Ruling `R-TST-HEW-BONUS` has no option `always`; its options are \
             attack-action-only, bonus-action-too",
        ),
        (
            "malformed-id.ron",
            "R-TST-HEW-BONUS",
            "hew bonus",
            "`hew bonus` is not a Ruling id",
        ),
        (
            "malformed-option.ron",
            "bonus-action-too",
            "Bonus Too",
            "`Bonus Too` is not a Ruling option id",
        ),
    ] {
        let file = scratch_file("bad-rulings", name, &set.replace(from, to));
        let file = file.to_str().expect("a UTF-8 path");
        let stderr = stderr_of_failure(&evaluate("builds/warrior-5.ron", &["--rulings", file]));
        assert!(stderr.contains(file), "{name} names the file: {stderr}");
        assert!(stderr.contains(expected), "{name}: {stderr}");
    }
}

// By hand, for the level-1 crusader (one 2d6 + 3 attack at +5, one level-1 slot, the
// smite adding 2d8, or 4d8 on a crit) against AC 16 over round 1: miss 10/20, hit 9/20,
// crit 1/20. With one round and one attack, nothing is worth keeping the slot for, so a
// hit and a crit both smite.
// A smiting hit deals 2d6 + 3 + 2d8: mean 19, Var 35/6 + 21/2 = 49/3, E[X²] = 1132/3.
// A smiting crit deals 4d6 + 3 + 4d8: mean 35, Var 35/3 + 21 = 98/3, E[X²] = 3773/3.
// Mean = 9/20 · 19 + 1/20 · 35 = 10.3.
// E[X²] = 9/20 · 1132/3 + 1/20 · 3773/3 = 13961/60, so Var = 13961/60 − 10.3².
#[test]
fn the_level_1_crusader_with_one_slot_matches_a_hand_count_for_round_1() {
    let lane = round_1_at_ac_16("builds/crusader-1.ron");
    assert_close(lane.dpr, 10.3);
    assert_close(lane.sd, (13961.0_f64 / 60.0 - 10.3 * 10.3).sqrt());
}

// By hand, for the level-1 warrior with the sideblade (one 1d6 + 3 attack at +5, and the
// Vex-like mastery property) against AC 16. Without advantage: miss 10/20, hit 9/20, crit
// 1/20. With it, both dice must miss: miss (10/20)² = 1/4, crit 1 − (19/20)² = 39/400,
// hit 261/400. A hit deals 1d6 + 3 (mean 6.5), a crit 2d6 + 3 (mean 10).
// One attack without advantage: 9/20 · 6.5 + 1/20 · 10 = 3.425; with it:
// 261/400 · 6.5 + 39/400 · 10 = 5.21625.
// Round 1 has no advantage. Round 2's attack has it when round 1's hit or crit (1/2), so
// rounds 1–2 total 3.425 + 1/2 · 5.21625 + 1/2 · 3.425 = 7.745625: a gain of
// 1/2 · (5.21625 − 3.425) = 0.895625 over two rounds without it.
#[test]
fn the_vex_like_sideblade_gives_the_next_turn_s_attack_advantage_after_a_hit() {
    let round_1 = round_1_at_ac_16("builds/warrior-1-sideblade.ron");
    assert_close(round_1.dpr, 3.425);
    let rounds_1_2 = ac_16_lane("builds/warrior-1-sideblade.ron", &[]);
    assert_close(rounds_1_2.dpr * 2.0, 7.745_625);
}

// The Rulings-matrix scenario of R-TST-SMITE-CRIT (research 02 §8, E1). Flipped, the
// level-1 crusader's smiting crit rolls 2d8 (mean 9) for the smite, not 4d8 (mean 18): the
// hit and the Policy are unchanged, so round 1's DPR falls by 1/20 · 9 = 0.45, to 9.85.
// The smite is a step of its own, so the Ruling decides its shape.
#[test]
fn flipping_r_tst_smite_crit_rolls_the_smite_s_dice_once_on_a_crit() {
    let flipped = fixture("ruling-sets/smite-crit-undoubled.ron");
    let flipped = flipped.to_str().expect("a UTF-8 path");
    let default = round_1_at_ac_16("builds/crusader-1.ron");
    let lane = ac_16_lane(
        "builds/crusader-1.ron",
        &["--nova-rounds", "1", "--rulings", flipped],
    );
    assert_close(default.dpr - lane.dpr, 0.45);
    assert_close(lane.dpr, 9.85);
    assert_eq!(
        rulings_read("builds/crusader-1.ron", &["--rulings", flipped]),
        read("R-TST-SMITE-CRIT", "undoubled")
    );
    assert_eq!(
        rulings_read("builds/crusader-1.ron", &[]),
        read("R-TST-SMITE-CRIT", "doubled")
    );
    let (unflipped, flipped_keys) = (
        fingerprints("builds/crusader-1.ron", &[]),
        fingerprints("builds/crusader-1.ron", &["--rulings", flipped]),
    );
    assert_ne!(unflipped.shape_key, flipped_keys.shape_key);
    // The warrior has no smite, so nothing it has reads the Ruling.
    let warrior = rulings_read("builds/warrior-5.ron", &["--rulings", flipped]);
    assert!(
        warrior.iter().all(|(id, _)| id != "R-TST-SMITE-CRIT"),
        "{warrior:?}"
    );
    assert_eq!(
        fingerprints("builds/warrior-1.ron", &[]),
        fingerprints("builds/warrior-1.ron", &["--rulings", flipped])
    );
}

#[test]
fn a_build_past_its_class_slot_table_is_a_compile_error() {
    // The synthetic crusader's slot table covers class levels 1 to 11.
    let class = "\"2024:class/test-crusader|tst\"";
    let build = fixture_text("builds/crusader-1.ron").replace(
        &format!("levels: [{class}]"),
        &format!("levels: [{}]", [class; 12].join(", ")),
    );
    let build = scratch_file("past-slot-table", "crusader-12.ron", &build);
    let stderr = stderr_of_failure(&evaluate_with(&build, &fixture("pack"), &[]));
    assert!(
        stderr.contains(
            "2024:class/test-crusader|tst's spell slot table has no row for class level 12"
        ),
        "{stderr}"
    );
}

// Sustained mode (#23): the default Adventuring Day Model, 4 encounters of 3 rounds with a
// short rest after encounter 2, solved as one MDP.

#[test]
fn mode_sustained_on_the_crusader_prints_sustained_dpr_over_the_12_round_day() {
    let text = stdout_of(&evaluate("builds/crusader-5.ron", &["--mode", "sustained"]));
    assert!(
        text.contains(
            "Sustained DPR, 4 encounters × 3 rounds (12 rounds), short rest after encounter \
             2, target AC 16 (marked >)"
        ),
        "{text}"
    );
    assert!(!text.contains("Nova DPR"), "Sustained alone:\n{text}");
    assert!(table_row(&text, 16).0, "AC 16 is highlighted:\n{text}");
    assert!(
        text.contains("Encounter 4"),
        "kill odds per encounter:\n{text}"
    );

    let ron = evaluation(&evaluate(
        "builds/crusader-5.ron",
        &["--mode", "sustained", "--format", "ron"],
    ));
    assert!(ron.nova.is_none(), "Sustained alone");
    let sustained = ron.sustained();
    assert_eq!((sustained.rounds, sustained.encounters), (12, 4));
    let kill = &sustained.lane(16).kill;
    assert_eq!(kill.len(), 4, "one per encounter");
    assert!(
        kill.iter()
            .all(|encounter| encounter.time_to_kill.len() == 3)
    );
}

#[test]
fn the_crusader_smites_less_per_round_over_the_day_than_in_nova() {
    // Six slots cover every turn of rounds 1–2, but only half the day's 12 turns.
    let both = evaluation(&evaluate("builds/crusader-5.ron", &["--format", "ron"]));
    for ac in 10..=25 {
        let (nova, sustained) = (both.nova().lane(ac).dpr, both.sustained().lane(ac).dpr);
        assert!(sustained < nova, "AC {ac}: {sustained} against {nova}");
    }
}

#[test]
fn the_warrior_spends_nothing_so_its_sustained_dpr_is_its_nova_round_1_dpr() {
    // Every round of the level-5 warrior is alike and independent of the others.
    let both = evaluation(&evaluate(
        "builds/warrior-5.ron",
        &["--nova-rounds", "1", "--format", "ron"],
    ));
    for ac in 10..=25 {
        assert_close(both.sustained().lane(ac).dpr, both.nova().lane(ac).dpr);
    }
}

#[test]
fn both_modes_are_the_default_and_mode_both_prints_both() {
    for extra in [&[][..], &["--mode", "both"][..]] {
        let text = stdout_of(&evaluate("builds/warrior-1.ron", extra));
        let nova = text.find("Nova DPR, rounds 1–2").expect("Nova first");
        let sustained = text
            .find("Sustained DPR, 4 encounters")
            .expect("then Sustained");
        assert!(nova < sustained, "{text}");
        let ron = evaluation(&evaluate(
            "builds/warrior-1.ron",
            &args(extra, &["--format", "ron"]),
        ));
        assert!(ron.nova.is_some() && ron.sustained.is_some());
    }
    let nova = evaluation(&evaluate(
        "builds/warrior-1.ron",
        &["--mode", "nova", "--format", "ron"],
    ));
    assert!(nova.sustained.is_none(), "Nova alone");

    let help = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .args(["evaluate", "--help"])
        .output()
        .expect("mm-cli runs");
    let help = stdout_of(&help);
    assert!(
        help.contains("[default: both]"),
        "the default is documented:\n{help}"
    );
}

#[test]
fn a_day_of_more_rounds_than_a_u32_counts_is_a_clear_error() {
    let path = scratch_file(
        "too-many-rounds",
        "assumptions.ron",
        "(encounter_profile: (target_ac: 16, target_hp: 6), \
         adventuring_day: (encounters: 65536, rounds_per_encounter: 65536, \
         short_rests_after: []), nova_rounds: 2)",
    );
    let path = path.to_str().expect("a UTF-8 path");
    let error = stderr_of_failure(&evaluate_untargeted(
        "builds/warrior-1.ron",
        &["--assumptions", path],
    ));
    assert!(error.contains("more rounds than a u32 counts"), "{error}");
}

// The Round 1 Turn Plan under the optimal Policy (spec #12, user stories 15 and 16).

/// Each Round 1 Turn Plan section of `text`: its heading, then its indented lines.
fn turn_plans(text: &str) -> Vec<String> {
    let mut plans: Vec<String> = Vec::new();
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        if line.starts_with("Round 1 Turn Plan") {
            let mut plan = vec![line];
            while let Some(next) = lines.next_if(|next| next.starts_with("  ")) {
                plan.push(next);
            }
            plans.push(plan.join("\n"));
        }
    }
    plans
}

#[test]
fn each_mode_prints_its_round_1_turn_plan_named_as_the_optimal_policy() {
    let text = stdout_of(&evaluate("builds/crusader-5.ron", &[]));
    let plans = turn_plans(&text);
    assert_eq!(plans.len(), 2, "one per mode:\n{text}");
    for plan in &plans {
        assert!(
            plan.starts_with("Round 1 Turn Plan under the optimal Policy, at AC 16"),
            "{plan}"
        );
    }
    assert!(!text.contains("Combat Script"), "{text}");
}

#[test]
fn the_crusader_s_plan_decides_the_smite_on_each_hit_and_crit_branch() {
    let text = stdout_of(&evaluate("builds/crusader-5.ron", &["--mode", "nova"]));
    let plan = &turn_plans(&text)[0];
    for outcome in ["hit", "crit"] {
        assert!(
            plan.lines().any(|line| {
                let line = line.trim_start();
                line.starts_with(&format!("{outcome}: ")) && line.contains("Test Smite (level-")
            }),
            "a {outcome} smites somewhere:\n{plan}"
        );
    }
    insta::assert_snapshot!("crusader-5-turn-plan", plan);
}

#[test]
fn the_warrior_s_plan_takes_the_crit_gated_bonus_action_attack() {
    let text = stdout_of(&evaluate("builds/warrior-5.ron", &["--mode", "nova"]));
    let plan = &turn_plans(&text)[0];
    assert!(
        plan.lines().any(|line| line
            .trim_start()
            .starts_with("crit: Bonus Action attack (Test Heavy Hitter)")),
        "{plan}"
    );
    insta::assert_snapshot!("warrior-5-turn-plan", plan);
}

#[test]
fn a_target_ac_outside_the_lanes_prints_no_turn_plan() {
    let text = stdout_of(&evaluate_untargeted(
        "builds/warrior-5.ron",
        &["--ac", "30", "--mode", "nova"],
    ));
    assert!(
        text.contains("Round 1 Turn Plan: none, AC 30 is outside the lanes (AC 10–25)"),
        "{text}"
    );
}
