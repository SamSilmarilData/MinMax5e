//! `mm-cli validate-packs` as a process (spec #12, seam 1).

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};

/// Runs `mm-cli validate-packs --pack-dir <dir>…` from the fixtures directory, so the
/// file names in its output are relative and the snapshots are machine-independent.
fn validate_packs(dirs: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_mm-cli"));
    command
        .current_dir(mm_testkit::fixtures::dir())
        .arg("validate-packs");
    for dir in dirs {
        command.args(["--pack-dir", dir]);
    }
    command.output().expect("mm-cli runs")
}

#[test]
fn the_good_fixtures_validate_with_every_in_scope_id_encoded() {
    let stdout = stdout_of(&validate_packs(&["pack"]));
    for id in [
        "2024:class/test-warrior|tst",
        "2024:species/test-folk|tst",
        "2024:background/test-drillhand|tst",
        "2024:feat/test-heavy-hitter|tst",
        "2024:mastery-property/test-graze|tst",
    ] {
        assert!(stdout.contains(&format!("encoded  {id}")), "{stdout}");
    }
    assert!(!stdout.contains("  missing  "), "{stdout}");
}

#[test]
fn a_record_without_an_encoding_is_reported_missing_and_fails() {
    let stderr = stderr_of_failure(&validate_packs(&["pack", "malformed/unencoded"]));
    assert!(
        stderr.contains("missing  2024:class/test-unencoded|tst"),
        "{stderr}"
    );
    assert!(
        stderr.contains("encoded  2024:class/test-warrior|tst"),
        "{stderr}"
    );
}

/// `validate-packs` on the good pack plus the malformed fixture `case`: its stderr, which
/// must name the file and quote the offending text.
fn diagnostic_for(case: &str, file: &str, offending: &str) -> String {
    let stderr = stderr_of_failure(&validate_packs(&["pack", &format!("malformed/{case}")]));
    assert!(
        stderr.contains(&format!("malformed/{case}/{file}")),
        "names the file: {stderr}"
    );
    assert!(stderr.contains(offending), "quotes the text: {stderr}");
    stderr
}

#[test]
fn an_unknown_content_id_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "unknown-content-id",
        "encodings/test-nobody.ron",
        "\"2024:class/test-nobody|tst\"",
    );
    insta::assert_snapshot!("unknown-content-id", stderr);
}

#[test]
fn a_content_id_with_the_wrong_ruleset_prefix_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "wrong-ruleset-prefix",
        "encodings/test-warrior.ron",
        "\"2014:class/test-warrior|tst\"",
    );
    assert!(stderr.contains("belongs to Ruleset `2014`"), "{stderr}");
    insta::assert_snapshot!("wrong-ruleset-prefix", stderr);
}

#[test]
fn a_misspelled_dsl_variant_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "misspelled-dsl-variant",
        "encodings/test-warrior.ron",
        "AttackHt",
    );
    insta::assert_snapshot!("misspelled-dsl-variant", stderr);
}

#[test]
fn a_feature_without_a_citation_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "missing-citation",
        "encodings/test-warrior.ron",
        "`citation`",
    );
    insta::assert_snapshot!("missing-citation", stderr);
}

#[test]
fn a_weapon_naming_an_unknown_mastery_property_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "unknown-mastery-property",
        "records/test-badblade.ron",
        "\"2024:mastery-property/test-nothing|tst\"",
    );
    insta::assert_snapshot!("unknown-mastery-property", stderr);
}

#[test]
fn a_subclass_of_an_unknown_class_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "subclass-of-unknown-class",
        "records/test-orphan.ron",
        "\"2024:class/test-nobody|tst\"",
    );
    insta::assert_snapshot!("subclass-of-unknown-class", stderr);
}

#[test]
fn a_background_with_an_unknown_origin_feat_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "unknown-origin-feat",
        "records/test-wanderer.ron",
        "\"2024:feat/test-nowhere|tst\"",
    );
    insta::assert_snapshot!("unknown-origin-feat", stderr);
}

#[test]
fn a_class_granting_a_spell_the_pack_lacks_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "unknown-granted-spell",
        "encodings/test-forsaken.ron",
        "\"2024:spell/test-nowhere|tst\"",
    );
    assert!(
        stderr.contains(
            "2024:class/test-forsaken|tst has granted spell 2024:spell/test-nowhere|tst, \
             which is not a spell in the pack"
        ),
        "{stderr}"
    );
    insta::assert_snapshot!("unknown-granted-spell", stderr);
}

#[test]
fn a_spell_above_level_1_spending_a_slot_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "slot-spell-above-level-1",
        "encodings/test-greater-smite.ron",
        "\"2024:spell/test-greater-smite|tst\"",
    );
    assert!(stderr.contains("is a level-3 spell"), "{stderr}");
    insta::assert_snapshot!("slot-spell-above-level-1", stderr);
}

#[test]
fn the_granted_spell_is_an_in_scope_record() {
    let stdout = stdout_of(&validate_packs(&["pack"]));
    assert!(
        stdout.contains("encoded  2024:spell/test-smite|tst"),
        "{stdout}"
    );
}

#[test]
fn an_encoding_reading_an_option_its_ruling_lacks_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "unknown-ruling-option",
        "encodings/test-ruled.ron",
        "\"sometimes\"",
    );
    assert!(
        stderr.contains("Ruling `R-TST-HEW-BONUS` has no option `sometimes`"),
        "{stderr}"
    );
    insta::assert_snapshot!("unknown-ruling-option", stderr);
}

#[test]
fn a_ruling_whose_default_is_not_an_option_is_a_diagnostic() {
    let stderr = diagnostic_for(
        "ruling-default-not-an-option",
        "rulings/R-TST-BAD-DEFAULT.ron",
        "\"third\"",
    );
    insta::assert_snapshot!("ruling-default-not-an-option", stderr);
}

#[test]
fn an_encoding_reviewed_against_another_hash_is_a_stale_encoding() {
    let stderr = diagnostic_for(
        "stale-encoding",
        "encodings/test-errata.ron",
        "\"1111111111111111111111111111111111111111111111111111111111111111\"",
    );
    for named in [
        "Stale encoding",
        "2024:feat/test-errata|tst",
        "2222222222222222222222222222222222222222222222222222222222222222",
    ] {
        assert!(stderr.contains(named), "names {named}: {stderr}");
    }
    insta::assert_snapshot!("stale-encoding", stderr);
}

#[test]
fn each_hash_on_one_side_only_is_a_diagnostic() {
    for (case, file, offending, message) in [
        (
            "reviewed-without-upstream",
            "encodings/test-unhashed.ron",
            "\"1111111111111111111111111111111111111111111111111111111111111111\"",
            "2024:feat/test-unhashed|tst has a `reviewed` hash, but its record has no upstream hash",
        ),
        (
            "upstream-without-reviewed",
            "encodings/test-unreviewed.ron",
            "\"2024:feat/test-unreviewed|tst\"",
            "2024:feat/test-unreviewed|tst has an upstream hash, but its encoding has no `reviewed` hash",
        ),
    ] {
        let stderr = diagnostic_for(case, file, offending);
        assert!(stderr.contains(message), "{case}: {stderr}");
        insta::assert_snapshot!(case, stderr);
    }
}

/// `validate-packs` on the good pack plus a pack directory holding one records file,
/// written under the target's temp directory: a Content ID whose source is not `tst` may
/// not sit under `fixtures/` (`leak-scan`). Its stderr.
fn diagnostic_for_records(case: &str, records: &str) -> String {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("validate-packs/{case}"));
    fs::create_dir_all(dir.join("records")).expect("the temp pack directory is created");
    fs::write(dir.join("records/records.ron"), records).expect("the records are written");
    let dir = dir.to_str().expect("a UTF-8 temp path");
    stderr_of_failure(&validate_packs(&["pack", dir]))
}

#[test]
fn a_record_from_a_corpus_source_needs_an_upstream_record() {
    let stderr = diagnostic_for_records(
        "corpus-without-upstream",
        r#"[Feat((id: "2024:feat/test-imported|corp", name: "Test Imported"))]"#,
    );
    assert!(
        stderr.contains(
            "2024:feat/test-imported|corp is from Corpus source `corp`, so it names its \
             Upstream record (`upstream`"
        ),
        "{stderr}"
    );
}

#[test]
fn a_project_authored_record_has_no_upstream_record() {
    let stderr = diagnostic_for_records(
        "project-with-upstream",
        r#"[Feat((
            id: "2024:feat/test-ours|mm5e",
            name: "Test Ours",
            upstream: Some((
                key: "Test Ours|MM5E",
                hash: "2222222222222222222222222222222222222222222222222222222222222222",
            )),
        ))]"#,
    );
    assert!(
        stderr.contains(
            "2024:feat/test-ours|mm5e is project-authored (source `mm5e`), so it has no \
             Upstream record"
        ),
        "{stderr}"
    );
}

#[test]
fn each_malformed_ruling_is_a_diagnostic() {
    for (case, file, offending, message) in [
        (
            "ruling-with-one-option",
            "rulings/R-TST-ONE-OPTION.ron",
            "\"R-TST-ONE-OPTION\"",
            "a Ruling offers at least two options",
        ),
        (
            "ruling-option-offered-twice",
            "rulings/R-TST-TWICE.ron",
            "\"first\"",
            "option `first` is offered twice",
        ),
        (
            "ruling-without-citation",
            "rulings/R-TST-UNCITED.ron",
            "\"R-TST-UNCITED\"",
            "a Ruling cites at least one source",
        ),
        (
            "malformed-ruling-option-id",
            "rulings/R-TST-BAD-OPTION-ID.ron",
            // A parse error: RON points at the value, so the quotes may fall outside.
            "Second Reading",
            "`Second Reading` is not a Ruling option id",
        ),
        (
            "ruling-declared-twice",
            "rulings/R-TST-HEW-BONUS.ron",
            "\"R-TST-HEW-BONUS\"",
            "Ruling `R-TST-HEW-BONUS` is declared twice",
        ),
        (
            "unknown-ruling",
            "encodings/test-unruled.ron",
            "\"R-TST-NO-SUCH\"",
            "there is no Ruling `R-TST-NO-SUCH` in the pack",
        ),
    ] {
        let stderr = diagnostic_for(case, file, offending);
        assert!(stderr.contains(message), "{case}: {stderr}");
        insta::assert_snapshot!(case, stderr);
    }
}

#[test]
fn a_load_of_synthetic_records_never_reads_the_real_encodings() {
    // The fixture pack holds `tst` records only, so the Encodings under `data/rules-2024/`
    // are not read: none is listed, and none fails for want of its record (#166).
    let stdout = stdout_of(&validate_packs(&["pack"]));
    assert!(!stdout.contains("|xphb"), "{stdout}");
}

#[test]
fn a_load_holding_a_record_from_another_corpus_source_does_not_read_the_real_encodings() {
    // A Corpus source the real Encodings don't encode, as the synthetic corpus's `TSTL`
    // imports: the load reads none of them, so it fails on nothing but its own record.
    let stderr = diagnostic_for_records(
        "other-corpus-record",
        r#"[Feat((id: "2024:feat/test-imported|corp", name: "Test Imported"))]"#,
    );
    assert!(!stderr.contains("|xphb"), "{stderr}");
    assert!(stderr.contains("the pack has 1 problem(s)"), "{stderr}");
}

#[test]
fn a_load_holding_a_record_from_their_source_reads_the_real_encodings() {
    // One record from the source the real Encodings encode beside the fixture pack, as an
    // import writes them: the real Encodings are read, and each whose record is absent
    // still fails the load.
    let stderr = diagnostic_for_records(
        "corpus-record",
        r#"[Feat((
            id: "2024:feat/test-imported|xphb",
            name: "Test Imported",
            upstream: Some((
                key: "Test Imported|XPHB",
                hash: "3333333333333333333333333333333333333333333333333333333333333333",
            )),
        ))]"#,
    );
    assert!(
        stderr.contains("2024:background/acolyte|xphb encodes no loaded background record"),
        "{stderr}"
    );
}
