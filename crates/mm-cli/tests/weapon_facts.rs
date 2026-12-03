//! What a fighting style reads of the attack's weapon (#171), through `mm-cli evaluate` as
//! a process (spec #152, seam 1): whether it is a Ranged weapon (`Fact::RangedWeapon`) and
//! whether it has the Thrown property. The fixture is `ranged/`, three Ranged weapons and
//! a style after Thrown Weapon Fighting, loaded beside `pack/`, whose styles after Dueling
//! and Great Weapon Fighting read a Melee weapon.

#[expect(dead_code, reason = "these tests read no failure's stderr")]
mod common;

use std::path::PathBuf;
use std::process::{Command, Output};

use common::stdout_of;
use mm_testkit::fixtures;
use mm_testkit::tolerance::assert_close;
use serde::Deserialize;

const DUELIST: &str = "2024:feat/test-duelist|tst";
const GREAT_STYLE: &str = "2024:feat/test-great-style|tst";
const THROWN_STYLE: &str = "2024:feat/test-thrown-style|tst";

const SIDEBLADE: &str = "2024:item/test-sideblade|tst";
const HANDBOW: &str = "2024:item/test-handbow|tst";
const GREATBOW: &str = "2024:item/test-greatbow|tst";
const DARTS: &str = "2024:item/test-darts|tst";

/// Runs `mm-cli <args>…` from the fixtures directory.
fn mm_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .current_dir(fixtures::dir())
        .args(args)
        .output()
        .expect("mm-cli runs")
}

/// The level-1 warrior of `builds/warrior-1.ron` (Str 16, proficiency +2) with `feats`
/// and wielding `weapon`, written to a scratch file named after them.
fn warrior_1(feats: &[&str], weapon: &str) -> String {
    let text = std::fs::read_to_string(fixtures::dir().join("builds/warrior-1.ron"))
        .expect("the fixture Build");
    let feats: Vec<String> = feats.iter().map(|feat| format!("\"{feat}\"")).collect();
    let edited = text
        .replacen("feats: [],", &format!("feats: [{}],", feats.join(", ")), 1)
        .replacen(
            "main_hand: \"2024:item/test-plainblade|tst\"",
            &format!("main_hand: \"{weapon}\""),
            1,
        );
    assert_eq!(
        edited.matches(weapon).count(),
        1,
        "warrior-1.ron still wields the plainblade and takes no feats"
    );
    let name: String = (feats.iter().map(String::as_str).chain([weapon]))
        .flat_map(|id| id.chars().filter(char::is_ascii_alphanumeric))
        .collect();
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("weapon_facts")
        .join(format!("{name}.ron"));
    std::fs::create_dir_all(path.parent().expect("a parent")).expect("scratch dir");
    std::fs::write(&path, edited).expect("the Build file");
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// `mm-cli evaluate` of `build` on `pack/` and `ranged/` against AC 16, in RON.
fn evaluate(build: &str) -> String {
    stdout_of(&mm_cli(&[
        "evaluate",
        build,
        "--pack-dir",
        "pack",
        "--pack-dir",
        "ranged",
        "--ac",
        "16",
        "--format",
        "ron",
    ]))
}

/// The parts of `--format ron` output these tests read.
#[derive(Debug, Deserialize)]
struct Evaluation {
    nova: Option<Mode>,
}

#[derive(Debug, Deserialize)]
struct Mode {
    lanes: Vec<Lane>,
}

#[derive(Debug, Deserialize)]
struct Lane {
    ac: i32,
    dpr: f64,
}

/// The Nova DPR at AC 16 in the RON output `ron`.
fn dpr_at_ac_16(ron: &str) -> f64 {
    let evaluation: Evaluation = ron::from_str(ron).expect("the RON output is an Evaluation");
    let nova = evaluation.nova.expect("a Nova result");
    (nova.lanes.iter())
        .find(|lane| lane.ac == 16)
        .expect("a lane at AC 16")
        .dpr
}

#[test]
fn the_dueling_style_reaches_a_melee_weapon_held_in_one_hand_and_no_ranged_one() {
    // +5 to hit against AC 16, over the default two Nova rounds: the style adds 2 to a hit
    // or a crit. Round 1's attack lands on 11 or more, 1/2. The sideblade's Vex-like
    // mastery gives round 2's attack advantage after a landed one (1/2), and then it misses
    // only when both dice do, (1/2)², so it lands 3/4; otherwise 1/2. Expected landed
    // attacks: 1/2 + 1/2 · 3/4 + 1/2 · 1/2 = 9/8, so 2 · 9/8 = 9/4 more over two rounds,
    // 9/8 a round.
    let melee = |feats: &[&str]| dpr_at_ac_16(&evaluate(&warrior_1(feats, SIDEBLADE)));
    assert_close(melee(&[DUELIST]) - melee(&[]), 1.125);
    assert_eq!(
        evaluate(&warrior_1(&[DUELIST], HANDBOW)),
        evaluate(&warrior_1(&[], HANDBOW)),
        "the duelist reads a Melee weapon"
    );
}

#[test]
fn the_great_weapon_style_does_not_reach_a_two_handed_ranged_weapon() {
    assert_eq!(
        evaluate(&warrior_1(&[GREAT_STYLE], GREATBOW)),
        evaluate(&warrior_1(&[], GREATBOW)),
        "the great style reads a Melee weapon"
    );
}

#[test]
fn the_thrown_style_reaches_a_ranged_thrown_weapon_and_no_other() {
    // +5 to hit against AC 16: a hit or a crit on 11 or more, half the rolls, each 2 more.
    let darts = |feats: &[&str]| dpr_at_ac_16(&evaluate(&warrior_1(feats, DARTS)));
    assert_close(darts(&[THROWN_STYLE]) - darts(&[]), 1.0);
    for weapon in [HANDBOW, SIDEBLADE] {
        assert_eq!(
            evaluate(&warrior_1(&[THROWN_STYLE], weapon)),
            evaluate(&warrior_1(&[], weapon)),
            "{weapon} is not a Ranged weapon with the Thrown property"
        );
    }
}

/// A quoted fingerprint after its field name: an `Fp` serializes as 32 hex digits.
const FINGERPRINT: &str = r#"(\w+): "[0-9a-f]{32}""#;

// The goldens of the styles on Ranged weapons, fingerprints redacted as `evaluate.rs`'s are.
#[test]
fn each_style_on_a_ranged_weapon_is_snapshotted() {
    for (name, feat, weapon) in [
        ("handbow-duelist", DUELIST, HANDBOW),
        ("greatbow-great-style", GREAT_STYLE, GREATBOW),
        ("darts-thrown-style", THROWN_STYLE, DARTS),
    ] {
        let ron = evaluate(&warrior_1(&[feat], weapon));
        insta::with_settings!({ filters => vec![(FINGERPRINT, r#"$1: "[$1]""#)] }, {
            insta::assert_snapshot!(name, ron);
        });
    }
}
