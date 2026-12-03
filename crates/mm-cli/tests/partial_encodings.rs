//! Partial encodings through `mm-cli validate-packs`, `evaluate` and `solve` as processes
//! (spec #152, seam 1; #175). The fixture is `partial/`, a warrior subclass after the
//! Champion whose wider crit ranges are declared unmodelled, loaded beside `pack/`.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_testkit::fixtures;

const KEEN_EDGE: &str = "2024:subclass/test-warrior/test-keen-edge|tst";

/// The level-3 feature it declares unmodelled, which a level-5 Build has.
const KEEN: &str = "Test Keen Edge: an attack crits on a 19 or 20";

/// The level-15 one, which a level-5 Build does not have.
const KEENER: &str = "Test Keener Edge";

/// Runs `mm-cli <args>…` from the fixtures directory, so the file names in its output are
/// relative and the snapshots are machine-independent.
fn mm_cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .current_dir(fixtures::dir())
        .args(args)
        .output()
        .expect("mm-cli runs")
}

/// A scratch directory of this test binary, `name`, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("partial_encodings")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir
}

/// The level-5 warrior Build of research 03 §7.2, written to `dir`, with `subclasses`
/// added when it is `Some`.
fn warrior_5(dir: &Path, subclass: Option<&str>) -> String {
    let text = std::fs::read_to_string(fixtures::dir().join("builds/warrior-5.ron"))
        .expect("the fixture Build");
    let text = match subclass {
        Some(id) => {
            let edited = text.replacen(
                "    feats:",
                &format!("    subclasses: [\"{id}\"],\n    feats:"),
                1,
            );
            assert_ne!(edited, text, "warrior-5.ron still lists its feats");
            edited
        }
        None => text,
    };
    let path = dir.join("build.ron");
    std::fs::write(&path, text).expect("the Build file");
    path.to_str().expect("a UTF-8 path").to_owned()
}

/// `partial/` copied to `dir` with its `unmodelled` declaration taken out.
fn partial_without_unmodelled(dir: &Path) -> String {
    let from = fixtures::dir().join("partial");
    for sub in ["records", "encodings"] {
        std::fs::create_dir_all(dir.join(sub)).expect("scratch dir");
        let name = "test-keen-edge.ron";
        let text = std::fs::read_to_string(from.join(sub).join(name)).expect("the fixture");
        let text = match text.split_once("    unmodelled: [") {
            Some((before, _)) => format!("{before}))\n"),
            None => text,
        };
        std::fs::write(dir.join(sub).join(name), text).expect("the copy");
    }
    dir.to_str().expect("a UTF-8 path").to_owned()
}

#[test]
fn validate_packs_passes_on_a_partial_encoding_and_lists_it_apart() {
    let stdout = stdout_of(&mm_cli(&[
        "validate-packs",
        "--pack-dir",
        "pack",
        "--pack-dir",
        "partial",
    ]));
    assert!(
        stdout.starts_with(
            "Coverage, Ruleset 2024: 20 of 21 in-scope records encoded, 1 partial, 0 missing\n"
        ),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("  partial  {KEEN_EDGE}\n")),
        "{stdout}"
    );
    assert!(
        !stdout.contains(&format!("encoded  {KEEN_EDGE}")),
        "{stdout}"
    );
    assert!(
        stdout.contains("  encoded  2024:class/test-warrior|tst\n"),
        "{stdout}"
    );
}

#[test]
fn validate_packs_counts_no_partial_on_a_complete_pack() {
    let stdout = stdout_of(&mm_cli(&["validate-packs", "--pack-dir", "pack"]));
    assert!(
        stdout.starts_with(
            "Coverage, Ruleset 2024: 20 of 20 in-scope records encoded, 0 partial, 0 missing\n"
        ),
        "{stdout}"
    );
    assert!(!stdout.contains("partial  "), "{stdout}");
}

#[test]
fn evaluate_names_the_partial_encoding_a_build_reads_with_the_features_it_has() {
    let dir = scratch("evaluate-reads");
    let build = warrior_5(&dir, Some(KEEN_EDGE));
    let args = [
        "evaluate",
        &build,
        "--pack-dir",
        "pack",
        "--pack-dir",
        "partial",
    ];
    let text = stdout_of(&mm_cli(&args));
    assert!(
        text.contains(&format!("Partial encodings read: {KEEN_EDGE} ({KEEN})\n")),
        "{text}"
    );
    assert!(!text.contains(KEENER), "a level-15 feature: {text}");

    let ron = stdout_of(&mm_cli(&[&args[..], &["--format", "ron"]].concat()));
    assert!(ron.contains("partial: ["), "{ron}");
    assert!(ron.contains(&format!("id: \"{KEEN_EDGE}\"")), "{ron}");
    assert!(ron.contains(&format!("\"{KEEN}\"")), "{ron}");
    assert!(!ron.contains(KEENER), "{ron}");
}

#[test]
fn evaluate_names_nothing_for_a_build_without_a_partial_encoding() {
    let dir = scratch("evaluate-complete");
    let build = warrior_5(&dir, None);
    let args = [
        "evaluate",
        &build,
        "--pack-dir",
        "pack",
        "--pack-dir",
        "partial",
    ];
    let text = stdout_of(&mm_cli(&args));
    assert!(!text.contains("Partial encodings"), "{text}");
    let ron = stdout_of(&mm_cli(&[&args[..], &["--format", "ron"]].concat()));
    assert!(!ron.contains("partial"), "{ron}");
}

#[test]
fn an_unmodelled_declaration_changes_no_fingerprint_and_no_number() {
    let dir = scratch("fingerprints");
    let build = warrior_5(&dir, Some(KEEN_EDGE));
    let complete = partial_without_unmodelled(&dir.join("complete"));
    for format in ["text", "ron"] {
        let run = |partial: &str| {
            stdout_of(&mm_cli(&[
                "evaluate",
                &build,
                "--pack-dir",
                "pack",
                "--pack-dir",
                partial,
                "--format",
                format,
            ]))
        };
        let (declared, undeclared) = (run("partial"), run(&complete));
        assert!(declared.contains(KEEN), "{declared}");
        assert!(!undeclared.contains(KEEN), "{undeclared}");
        let named: Vec<&str> = declared
            .lines()
            .filter(|line| !line.starts_with("Partial encodings read: "))
            .collect();
        let named = named.join("\n");
        // In RON, the `partial` field is the only difference: cut it out.
        let named = match named.split_once("    partial: [") {
            Some((before, after)) => {
                let (_, rest) = after.split_once("\n    ],").expect("the field closes");
                format!("{before}{}", rest.strip_prefix('\n').unwrap_or(rest))
            }
            None => named,
        };
        assert_eq!(named, undeclared.trim_end_matches('\n'), "{format}");
    }
}

#[test]
fn solve_names_the_partial_encoding_a_shown_build_reads() {
    let args = [
        "solve",
        "--level",
        "5",
        "--class",
        "2024:class/test-warrior|tst",
        "--require",
        KEEN_EDGE,
        "--top",
        "1",
        "--pack-dir",
        "pack",
        "--pack-dir",
        "partial",
    ];
    let text = stdout_of(&mm_cli(&args));
    assert!(
        text.contains(&format!(
            "    Partial encodings read: {KEEN_EDGE} ({KEEN})\n"
        )),
        "{text}"
    );
    let ron = stdout_of(&mm_cli(&[&args[..], &["--format", "ron"]].concat()));
    assert!(ron.contains(&format!("id: \"{KEEN_EDGE}\"")), "{ron}");
    assert!(ron.contains(&format!("\"{KEEN}\"")), "{ron}");
}

#[test]
fn solve_names_nothing_when_no_shown_build_reads_a_partial_encoding() {
    let args = [
        "solve",
        "--level",
        "5",
        "--class",
        "2024:class/test-warrior|tst",
        "--forbid",
        KEEN_EDGE,
        "--pack-dir",
        "pack",
        "--pack-dir",
        "partial",
    ];
    let text = stdout_of(&mm_cli(&args));
    assert!(!text.contains("Partial encodings"), "{text}");
    let ron = stdout_of(&mm_cli(&[&args[..], &["--format", "ron"]].concat()));
    assert!(!ron.contains("partial"), "{ron}");
}

/// `validate-packs` on the good pack plus the malformed fixture `case`: its stderr, which
/// must name the file and quote the offending text.
fn diagnostic_for(case: &str, file: &str, offending: &str) -> String {
    let dir = format!("malformed/{case}");
    let stderr = stderr_of_failure(&mm_cli(&[
        "validate-packs",
        "--pack-dir",
        "pack",
        "--pack-dir",
        &dir,
    ]));
    assert!(
        stderr.contains(&format!("{dir}/{file}")),
        "names the file: {stderr}"
    );
    assert!(stderr.contains(offending), "quotes the text: {stderr}");
    stderr
}

#[test]
fn an_unmodelled_feature_with_an_empty_reason_fails_loading() {
    let stderr = diagnostic_for(
        "unmodelled-empty-reason",
        "encodings/test-sentry.ron",
        "reason: \"\"",
    );
    insta::assert_snapshot!("unmodelled-empty-reason", stderr);
}

#[test]
fn an_unmodelled_feature_listed_twice_fails_loading() {
    let stderr = diagnostic_for(
        "unmodelled-twice",
        "encodings/test-tactician.ron",
        "\"Test Gambits: superiority dice spent on maneuvers\"",
    );
    insta::assert_snapshot!("unmodelled-twice", stderr);
}
