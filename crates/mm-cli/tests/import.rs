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
        fs::write(root.join("rulesets.toml"), "[sources]\nTST = \"2024\"\n")
            .expect("rulesets.toml");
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
        first.starts_with("6 file(s) fetched and verified, 0 already verified"),
        "{first}"
    );
    // The folder is not read again: an empty one serves the second fetch.
    let empty = scratch.root.join("empty");
    fs::create_dir_all(&empty).expect("an empty folder");
    let second = stdout_of(&scratch.fetch(&empty));
    assert!(
        second.starts_with("0 file(s) fetched and verified, 6 already verified"),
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
