//! The staleness report (ADR-0031, #160): `mm-cli import` writes a manifest of every
//! imported key and its hash beside the pack, and reports Stale encodings and the keys
//! added and removed since the previous lock's import; `validate-packs` fails on the Stale
//! encodings a bump leaves.
//!
//! `corpus/v2/` is `corpus/v1/` with three changes: the text of the warrior's Extra Attack
//! class feature, the text of the Test Durable feat, and the plainblade renamed to the
//! longblade. So the warrior's and the feat's encodings in `corpus/v1-encodings/` go stale,
//! and one key is added and one removed.
//!
//! Each test's cache and locks sit in its own directory under the system temp directory,
//! outside the repository, as in `import.rs`.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::records::Record;
use mm_testkit::fixtures;

/// The `rulesets.toml` `import.rs`'s tests use (its `RULESETS`): `TST` as 2024, `TSTL` as
/// 2014, and the class scope (ADR-0030).
const RULESETS: &str = r#"classes = ["Test Warrior|TST", "Test Crusader|TST"]

[sources]
TST = "2024"
TSTL = "2014"
"#;

/// A scratch directory outside the repository holding a test's cache, locks and
/// `rulesets.toml`, removed when dropped.
struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new(test: &str) -> Scratch {
        let root =
            std::env::temp_dir().join(format!("mm-cli-staleness-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a scratch directory");
        fs::write(root.join("rulesets.toml"), RULESETS).expect("rulesets.toml");
        Scratch { root }
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mm-cli"))
            .current_dir(&self.root)
            .env("MINMAX5E_CACHE", self.root.join("cache"))
            .args(args)
            .output()
            .expect("mm-cli runs")
    }

    /// Locks and fetches the corpus `version`, then imports it with `pack_dirs`' encodings:
    /// the import's output.
    fn import(&self, version: &str, pack_dirs: &[&Path]) -> Output {
        let folder = corpus(version);
        let lock = self.root.join(format!("{version}.lock.toml"));
        let lock = path_str(&lock);
        stdout_of(&self.run(&[
            "lock",
            "--from",
            path_str(&folder),
            "--tag",
            version,
            "--commit",
            "0000000000000000000000000000000000000000",
            "--out",
            lock,
        ]));
        stdout_of(&self.run(&["fetch", "--lock", lock, "--from", path_str(&folder)]));
        let mut args = vec!["import", "--lock", lock];
        for dir in pack_dirs {
            args.extend(["--pack-dir", path_str(dir)]);
        }
        self.run(&args)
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

fn corpus(version: &str) -> PathBuf {
    fixtures::dir().join("corpus").join(version)
}

fn v1_encodings() -> PathBuf {
    corpus("v1-encodings")
}

/// The pack directory `import` reported writing.
fn pack_dir(import_stdout: &str) -> PathBuf {
    let line = (import_stdout.lines())
        .find_map(|line| line.strip_prefix("Pack: "))
        .expect("import names its pack");
    PathBuf::from(line)
}

/// The staleness report: `import`'s output from its `Stale encodings` line on.
fn report(import_stdout: &str) -> String {
    let at = import_stdout
        .find("Stale encodings")
        .expect("import reports Stale encodings");
    import_stdout[at..].to_owned()
}

#[test]
fn the_first_import_writes_a_manifest_of_every_key_and_hash_and_says_no_baseline() {
    let scratch = Scratch::new("first");
    let stdout = stdout_of(&scratch.import("v1", &[]));
    assert_eq!(
        report(&stdout),
        "Stale encodings: 0\nKeys added or removed: no baseline, no earlier import in the cache\n"
    );

    // The manifest beside the pack holds each imported record's key and hash, as its
    // records file does.
    let pack = pack_dir(&stdout);
    let manifest = fs::read_to_string(
        pack.parent()
            .expect("packs/<lockhash>")
            .join("manifest.toml"),
    )
    .expect("a manifest beside the pack");
    let mut records = 0;
    for entry in fs::read_dir(pack.join("records")).expect("a records directory") {
        let text = fs::read_to_string(entry.expect("an entry").path()).expect("a records file");
        let file: Vec<Record> = ron::Options::default()
            .from_str(&text)
            .expect("a records file parses");
        for record in file {
            let upstream = record.upstream().expect("an Upstream record");
            let entry = format!(
                "key = \"{}\"\nid = \"{}\"\nhash = \"{}\"\n",
                upstream.key,
                record.id(),
                upstream.hash
            );
            assert!(manifest.contains(&entry), "{entry} in\n{manifest}");
            records += 1;
        }
    }
    assert_eq!(records, 32);
    assert_eq!(manifest.matches("[[record]]").count(), records);
}

#[test]
fn importing_v2_after_v1_reports_the_stale_encodings_and_the_keys_added_and_removed() {
    let scratch = Scratch::new("bump");
    let first = stdout_of(&scratch.import("v1", &[&v1_encodings()]));
    assert!(
        report(&first).starts_with("Stale encodings: 0\n"),
        "{first}"
    );
    let second = stdout_of(&scratch.import("v2", &[&v1_encodings()]));
    // Stale encodings in key order; added and removed keys with their Content IDs.
    assert_eq!(
        report(&second),
        format!(
            "Stale encodings: 2\n\
             \x20 2024:feat/test-durable|tst  Test Durable|TST\n\
             \x20 2024:class/test-warrior|tst  Test Warrior|TST\n\
             Keys added or removed since lock {}: 1 added, 1 removed\n\
             \x20 added    2024:item/test-longblade|tst  Test Longblade|TST\n\
             \x20 removed  2024:item/test-plainblade|tst  Test Plainblade|TST\n",
            lock_hash(&first)
        )
    );
}

/// The lock hash `import` reported importing.
fn lock_hash(import_stdout: &str) -> &str {
    (import_stdout.strip_prefix("Imported lock "))
        .and_then(|rest| rest.split(':').next())
        .expect("import names its lock")
}

#[test]
fn importing_the_same_lock_again_reports_against_the_same_baseline() {
    let scratch = Scratch::new("again");
    stdout_of(&scratch.import("v1", &[]));
    let first = report(&stdout_of(&scratch.import("v2", &[])));
    let again = report(&stdout_of(&scratch.import("v2", &[])));
    assert!(first.contains("1 added, 1 removed"), "{first}");
    assert_eq!(again, first);
}

#[test]
fn validate_packs_fails_on_the_v2_pack_with_the_v1_encodings_naming_each_stale_one() {
    let scratch = Scratch::new("validate");
    let pack = pack_dir(&stdout_of(&scratch.import("v2", &[])));
    let output = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("validate-packs")
        .arg("--pack-dir")
        .arg(&pack)
        .arg("--pack-dir")
        .arg(v1_encodings())
        .output()
        .expect("mm-cli runs");
    let stderr = stderr_of_failure(&output);
    let stale: Vec<&str> = (stderr.lines())
        .filter(|line| line.contains("Stale encoding: "))
        .collect();
    assert_eq!(stale.len(), 2, "{stderr}");
    for id in ["2024:class/test-warrior|tst", "2024:feat/test-durable|tst"] {
        assert!(stale.iter().any(|line| line.contains(id)), "{id}: {stderr}");
    }
}
