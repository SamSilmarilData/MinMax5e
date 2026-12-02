//! `mm-cli lock`, `fetch` and `import` as processes on the synthetic corpus (spec #150's
//! seam, #156): the imported corpus solves exactly as the hand-written fixture pack.
//!
//! Each test's cache is `MINMAX5E_CACHE` in its own directory under the system temp
//! directory, outside the repository, and its lock is generated there: a `.toml` under
//! `fixtures/` would fail `leak-scan`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::records::Record;
use mm_testkit::fixtures;

/// The `rulesets.toml` the tests import `v1` with: `TST` is the 2024 source, `TSTL` a
/// 2014 one, and `v1`'s `TSTU` is unlisted; the class scope leaves out `Test Warden`.
const RULESETS: &str = r#"classes = ["Test Warrior|TST", "Test Crusader|TST"]

[sources]
TST = "2024"
TSTL = "2014"
"#;

/// A scratch directory outside the repository holding a test's cache, lock and
/// `rulesets.toml`, removed when dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(test: &str) -> Scratch {
        let root =
            std::env::temp_dir().join(format!("mm-cli-import-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a scratch directory");
        fs::write(root.join("rulesets.toml"), RULESETS).expect("rulesets.toml");
        Scratch { root }
    }

    fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    fn lock(&self) -> PathBuf {
        self.root.join("upstream.lock.toml")
    }

    /// Runs `mm-cli <args>…` from the scratch directory with the cache in `cache`.
    fn run_with_cache(&self, cache: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mm-cli"))
            .current_dir(&self.root)
            .env("MINMAX5E_CACHE", cache)
            .args(args)
            .output()
            .expect("mm-cli runs")
    }

    fn run(&self, args: &[&str]) -> Output {
        self.run_with_cache(&self.cache(), args)
    }

    /// `mm-cli lock` on `folder`, written to the scratch lock.
    fn lock_folder(&self, folder: &Path) {
        stdout_of(&self.run(&[
            "lock",
            "--from",
            path_str(folder),
            "--tag",
            "v0.0.0",
            "--commit",
            "0000000000000000000000000000000000000000",
            "--out",
            path_str(&self.lock()),
        ]));
    }

    fn fetch(&self, folder: &Path) -> Output {
        self.run(&[
            "fetch",
            "--lock",
            path_str(&self.lock()),
            "--from",
            path_str(folder),
        ])
    }

    fn import(&self) -> Output {
        self.run(&["import", "--lock", path_str(&self.lock())])
    }

    /// `text` with the scratch directory written as `[scratch]`, so snapshots are
    /// machine-independent.
    fn redact(&self, text: &str) -> String {
        text.replace(path_str(&self.root), "[scratch]")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

fn v1() -> PathBuf {
    fixtures::dir().join("corpus").join("v1")
}

/// The pack directory `import` reported writing.
fn pack_dir(import_stdout: &str) -> PathBuf {
    let line = (import_stdout.lines())
        .find_map(|line| line.strip_prefix("Pack: "))
        .expect("import names its pack");
    PathBuf::from(line)
}

/// `mm-cli solve <the headline Query> --format ron` over `pack_dirs`.
fn solve_headline(pack_dirs: &[&Path]) -> String {
    let query = fixtures::dir()
        .join("queries")
        .join("l8-sustained-ac17.ron");
    let mut command = Command::new(env!("CARGO_BIN_EXE_mm-cli"));
    command.arg("solve").arg(&query).args(["--format", "ron"]);
    for dir in pack_dirs {
        command.arg("--pack-dir").arg(dir);
    }
    stdout_of(&command.output().expect("mm-cli runs"))
}

#[test]
fn the_imported_corpus_solves_exactly_as_the_fixture_pack() {
    let scratch = Scratch::new("equivalence");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let pack = pack_dir(&stdout_of(&scratch.import()));
    let encodings = fixtures::dir().join("corpus").join("v1-encodings");

    // The fixture pack's run is the one `solve.rs` snapshots (`solve__l8-sustained-ac17`
    // and its counters): the whole output, results and counters, must match it.
    let imported = solve_headline(&[&pack, &encodings]);
    let hand_written = solve_headline(&[&fixtures::dir().join("pack")]);
    assert_eq!(imported, hand_written);
}

/// The records in every `.ron` file of `dir`, sorted by Content ID.
fn records_in(dir: &Path) -> Vec<Record> {
    let mut records = Vec::new();
    for entry in fs::read_dir(dir).expect("a records directory") {
        let text = fs::read_to_string(entry.expect("an entry").path()).expect("a records file");
        let file: Vec<Record> = ron::Options::default()
            .from_str(&text)
            .expect("a records file parses");
        records.extend(file);
    }
    records.sort_by(|a, b| a.id().as_str().cmp(b.id().as_str()));
    records
}

#[test]
fn the_imported_records_are_the_fixture_packs_each_with_its_upstream_record() {
    // The equivalence test's Query cannot see every field (a feat slot's Origin category,
    // a subclass level below 8): the records themselves are compared too.
    let scratch = Scratch::new("records");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let mut imported = records_in(&pack_dir(&stdout_of(&scratch.import())).join("records"));
    let keys: Vec<String> = (imported.iter())
        .map(|r| r.upstream().expect("an Upstream record").key.to_string())
        .collect();
    for key in ["Test Crusader|TST", "Test Vanguard|Test Warrior|TST|TST"] {
        assert!(keys.contains(&key.to_owned()), "{keys:?}");
    }
    for record in &mut imported {
        match record {
            Record::Class(r) => r.upstream = None,
            Record::Subclass(r) => r.upstream = None,
            Record::Species(r) | Record::MasteryProperty(r) => r.upstream = None,
            Record::Background(r) => r.upstream = None,
            Record::Feat(r) => r.upstream = None,
            Record::Weapon(r) => r.upstream = None,
        }
    }
    assert_eq!(
        imported,
        records_in(&fixtures::dir().join("pack").join("records"))
    );
}

#[test]
fn import_prints_keys_content_ids_and_counts_only() {
    let scratch = Scratch::new("report");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let stdout = stdout_of(&scratch.import());
    insta::assert_snapshot!("import-v1", scratch.redact(&stdout));
}

#[test]
fn the_imported_records_validate_with_the_corpus_encodings() {
    let scratch = Scratch::new("validate");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let pack = pack_dir(&stdout_of(&scratch.import()));
    let encodings = fixtures::dir().join("corpus").join("v1-encodings");
    let output = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("validate-packs")
        .arg("--pack-dir")
        .arg(&pack)
        .arg("--pack-dir")
        .arg(&encodings)
        .output()
        .expect("mm-cli runs");
    let stdout = stdout_of(&output);
    assert!(
        stdout.starts_with("Coverage, Ruleset 2024: 19 of 19 in-scope records encoded"),
        "{stdout}"
    );
}

#[test]
fn a_second_fetch_skips_the_files_already_verified() {
    let scratch = Scratch::new("refetch");
    scratch.lock_folder(&v1());
    let first = stdout_of(&scratch.fetch(&v1()));
    assert!(
        first.starts_with("8 file(s) fetched and verified, 0 already verified"),
        "{first}"
    );
    // The folder is not read again: an empty one serves the second fetch.
    let empty = scratch.root.join("empty");
    fs::create_dir_all(&empty).expect("an empty folder");
    let second = stdout_of(&scratch.fetch(&empty));
    assert!(
        second.starts_with("0 file(s) fetched and verified, 8 already verified"),
        "{second}"
    );
}

#[test]
fn a_tampered_file_fails_the_fetch_naming_it() {
    let scratch = Scratch::new("tampered");
    scratch.lock_folder(&v1());
    let tampered = scratch.root.join("tampered");
    copy_tree(&v1(), &tampered);
    let feats = tampered.join("data").join("feats.json");
    let text = fs::read_to_string(&feats).expect("feats.json");
    fs::write(&feats, text.replace("\"level\": 4", "\"level\": 1")).expect("tampering");

    let stderr = stderr_of_failure(&scratch.fetch(&tampered));
    assert!(stderr.contains("data/feats.json"), "{stderr}");
    assert!(stderr.contains("does not match the lock"), "{stderr}");
    assert!(!stderr.contains("data/races.json"), "{stderr}");
}

#[test]
fn a_cache_inside_a_git_working_tree_is_refused() {
    let scratch = Scratch::new("in-tree");
    scratch.lock_folder(&v1());
    let tree = scratch.root.join("tree");
    fs::create_dir_all(&tree).expect("a working tree");
    let init = Command::new("git")
        .arg("init")
        .arg("--quiet")
        .arg(&tree)
        .status()
        .expect("git runs");
    assert!(init.success());

    let output = scratch.run_with_cache(
        &tree.join("cache"),
        &[
            "fetch",
            "--lock",
            path_str(&scratch.lock()),
            "--from",
            path_str(&v1()),
        ],
    );
    let stderr = stderr_of_failure(&output);
    assert!(stderr.contains("MINMAX5E_CACHE"), "{stderr}");
    assert!(stderr.contains("inside a git working tree"), "{stderr}");
    assert!(!tree.join("cache").exists(), "nothing was written");
}

#[test]
fn import_before_fetch_fails_saying_so() {
    let scratch = Scratch::new("unfetched");
    scratch.lock_folder(&v1());
    let stderr = stderr_of_failure(&scratch.import());
    assert!(stderr.contains("mm-cli fetch"), "{stderr}");
}

/// Copies every file under `from` to the same place under `to`.
fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("a directory");
    for entry in fs::read_dir(from).expect("a readable directory") {
        let path = entry.expect("an entry").path();
        let target = to.join(path.file_name().expect("a name"));
        if path.is_dir() {
            copy_tree(&path, &target);
        } else {
            fs::copy(&path, &target).expect("a copy");
        }
    }
}

// #157: Ruleset assignment, drops and the class scope (ADR-0030).

impl Scratch {
    /// Replaces the scratch `rulesets.toml` with `text`.
    fn rulesets(&self, text: &str) {
        fs::write(self.root.join("rulesets.toml"), text).expect("rulesets.toml");
    }

    /// `lock`, `fetch` and `import` on `folder`: the import's output.
    fn import_folder(&self, folder: &Path) -> Output {
        self.lock_folder(folder);
        stdout_of(&self.fetch(folder));
        self.import()
    }
}

/// The synthetic corpus's folder `case`, beside `v1`.
fn corpus_case(case: &str) -> PathBuf {
    fixtures::dir().join("corpus").join(case)
}

/// The Content IDs of the records in the pack `stdout` names.
fn imported_ids(stdout: &str) -> Vec<String> {
    (records_in(&pack_dir(stdout).join("records")).iter())
        .map(|r| r.id().to_string())
        .collect()
}

#[test]
fn only_the_listed_classes_are_imported_each_with_its_subclasses() {
    let scratch = Scratch::new("class-scope");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    let ids = imported_ids(&stdout);
    for id in [
        "2024:class/test-warrior|tst",
        "2024:subclass/test-warrior/test-vanguard|tst",
        // Every species, background, feat, weapon and mastery property is imported.
        "2024:species/test-kin|tst",
        "2024:background/test-drillhand|tst",
        "2024:feat/test-durable|tst",
        "2024:item/test-plainblade|tst",
        "2024:mastery-property/test-vex|tst",
    ] {
        assert!(ids.contains(&id.to_owned()), "{id} in {ids:?}");
    }
    assert!(!ids.iter().any(|id| id.contains("test-warden")), "{ids:?}");
    assert!(
        stdout.contains("Out of the class scope: 2 record(s)\n     1 class\n     1 subclass\n"),
        "{stdout}"
    );
}

#[test]
fn a_class_scope_naming_no_2024_class_fails_the_import() {
    let scratch = Scratch::new("scope-unknown");
    scratch.rulesets("classes = [\"Test Missing|TST\"]\n\n[sources]\nTST = \"2024\"\n");
    let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
    assert!(stderr.contains("Test Missing|TST"), "{stderr}");
}

#[test]
fn records_from_an_unlisted_source_are_ignored_and_counted() {
    let scratch = Scratch::new("unlisted");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert!(
        stdout.contains("Ignored, source not in rulesets.toml: 1 record(s)\n     1 TSTU\n"),
        "{stdout}"
    );
    let ids = imported_ids(&stdout);
    assert!(
        !ids.iter().any(|id| id.contains("test-wanderer")),
        "{ids:?}"
    );
}

#[test]
fn sources_listed_as_2014_are_read_but_no_2014_pack_is_written() {
    let scratch = Scratch::new("ruleset-2014");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert!(
        stdout.contains(
            "Ruleset 2014, read and not written: 2 record(s)\n     1 class\n     1 subclass\n"
        ),
        "{stdout}"
    );
    let pack = pack_dir(&stdout);
    assert!(!pack.with_file_name("2014").exists());
    let ids = imported_ids(&stdout);
    assert!(
        !ids.iter().any(|id| id.contains("test-champion")),
        "{ids:?}"
    );
}

#[test]
fn synthetic_copies_and_reskins_are_dropped_and_counted() {
    let scratch = Scratch::new("drops");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert!(
        stdout.contains(
            "Dropped: 3 record(s)\n     1 synthetic copy of a subclass on another class\n     \
             1 reskinned class\n     1 subclass of a reskinned class\n"
        ),
        "{stdout}"
    );
    let ids = imported_ids(&stdout);
    for name in ["test-brawler", "test-bruiser", "test-champion"] {
        assert!(!ids.iter().any(|id| id.contains(name)), "{name} in {ids:?}");
    }
}

#[test]
fn a_copy_in_2024_scope_fails_the_import_as_not_resolved_yet() {
    let scratch = Scratch::new("copy");
    scratch.rulesets("classes = []\n\n[sources]\nTST = \"2024\"\n");
    let stderr = stderr_of_failure(&scratch.import_folder(&corpus_case("copy-in-scope")));
    assert!(stderr.contains("Test Hillfolk|TST"), "{stderr}");
    assert!(stderr.contains("`_copy` is not resolved yet"), "{stderr}");
}

#[test]
fn an_edition_disagreeing_with_its_sources_ruleset_fails_the_import_naming_it() {
    let scratch = Scratch::new("edition");
    let stderr = stderr_of_failure(&scratch.import_folder(&corpus_case("edition-mismatch")));
    assert!(stderr.contains("Test Elder|TST"), "{stderr}");
    assert!(stderr.contains("classic"), "{stderr}");
    assert!(!stderr.contains("Test Folk"), "{stderr}");
}

#[test]
fn two_classes_with_one_slug_in_a_ruleset_fail_the_import() {
    let scratch = Scratch::new("slug");
    scratch.rulesets(
        "classes = [\"Test Warrior|TST\"]\n\n[sources]\nTST = \"2024\"\nTSTB = \"2024\"\n",
    );
    let stderr = stderr_of_failure(&scratch.import_folder(&corpus_case("slug-collision")));
    assert!(stderr.contains("Test Warrior|TST"), "{stderr}");
    assert!(stderr.contains("Test Warrior|TSTB"), "{stderr}");
    assert!(stderr.contains("test-warrior"), "{stderr}");
}

#[test]
fn upstream_keys_compare_case_insensitively() {
    let scratch = Scratch::new("case");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    let as_listed = imported_ids(&stdout);
    // `v1`'s background names its feat in lower case (`test steady|tst`), as 5e.tools'
    // own references are; it resolves to the feat's record.
    assert!(as_listed.contains(&"2024:background/test-drillhand|tst".to_owned()));

    let scratch = Scratch::new("case-scope");
    scratch.rulesets(
        "classes = [\"test warrior|tst\", \"TEST CRUSADER|tst\"]\n\n[sources]\ntst = \"2024\"\nTSTL = \"2014\"\n",
    );
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert_eq!(imported_ids(&stdout), as_listed);
}

#[test]
fn a_reference_to_no_record_fails_the_import_naming_both() {
    let scratch = Scratch::new("dangling");
    let corpus = scratch.root.join("dangling");
    copy_tree(&v1(), &corpus);
    let backgrounds = corpus.join("data").join("backgrounds.json");
    let text = fs::read_to_string(&backgrounds).expect("backgrounds.json");
    fs::write(
        &backgrounds,
        text.replace("test steady|tst", "test unsteady|tst"),
    )
    .expect("editing");
    let stderr = stderr_of_failure(&scratch.import_folder(&corpus));
    assert!(stderr.contains("Test Drillhand|TST"), "{stderr}");
    assert!(stderr.contains("test unsteady|tst"), "{stderr}");
}

#[test]
fn the_drift_report_counts_keys_the_importer_does_not_recognise() {
    let scratch = Scratch::new("drift");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert!(
        stdout.contains("Drift, keys not recognised: 1 record(s)\n     1 class.tstDrift\n"),
        "{stdout}"
    );
}
