//! The staleness report (ADR-0031, #160): `mm-cli import` writes a manifest of every
//! imported key and its hash beside the pack, and reports Stale encodings and the keys
//! added and removed since the previous lock's import; `validate-packs` fails on the Stale
//! encodings a bump leaves.
//!
//! `corpus/v2/` is `corpus/v1/` after a bump, as the fixtures README's `corpus/` entry
//! describes: importing `v1` then `v2` makes two encodings in `corpus/v1-encodings/` stale,
//! and adds one key and removes one. Its scratch directories are `common/scratch.rs`'s.

mod common;
#[path = "common/scratch.rs"]
mod scratch;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::records::Record;
use mm_testkit::fixtures;
use scratch::{Scratch, pack_dir, path_str};
use serde_json::Value;

impl Scratch {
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

fn corpus(version: &str) -> PathBuf {
    fixtures::dir().join("corpus").join(version)
}

fn v1_encodings() -> PathBuf {
    corpus("v1-encodings")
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

/// `v2` is `v1` with exactly the three edits the fixtures README's `corpus/` entry names, so a
/// record added to `v1` reaches `v2` unchanged and no other edit slips in (#160's round 1 found
/// a fourth). Each difference is a JSON leaf: its file, its pointer, and both values.
#[test]
fn v2_differs_from_v1_by_exactly_its_three_edits() {
    let text = |file: &str, pointer: &str, from: &str, to: &str| {
        Difference::new(file, pointer, Value::from(from), Value::from(to))
    };
    let items = "data/items-base.json";
    let plainblade: Value = serde_json::from_str::<Value>(
        &fs::read_to_string(corpus("v1").join(items)).expect("v1's base items"),
    )
    .expect("JSON")["baseitem"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["name"] == "Test Plainblade"))
        .expect("v1 has Test Plainblade")
        .clone();
    let mut longblade = plainblade.clone();
    longblade["name"] = Value::from("Test Longblade");
    let expected = vec![
        text(
            "data/class/class-test-warrior.json",
            "/classFeature/Extra Attack|TST/entries/0",
            "The Attack action makes two attacks.",
            "The Attack action makes two attacks instead of one.",
        ),
        text(
            "data/feats.json",
            "/feat/Test Durable|TST/entries/0",
            "Hard to bring down.",
            "Hard to bring down, and quick to recover.",
        ),
        // The rename: the record under its new key is the old one with its name changed.
        Difference::new(
            items,
            "/baseitem/Test Longblade|TST",
            Value::Null,
            longblade,
        ),
        Difference::new(
            items,
            "/baseitem/Test Plainblade|TST",
            plainblade,
            Value::Null,
        ),
    ];
    assert_eq!(differences(&corpus("v1"), &corpus("v2")), expected);
}

/// One JSON leaf that differs between two corpus folders: its file, its pointer, and its
/// value in each (`null` where it is absent).
#[derive(Debug, PartialEq)]
struct Difference {
    file: String,
    pointer: String,
    v1: Value,
    v2: Value,
}

impl Difference {
    fn new(file: &str, pointer: &str, v1: Value, v2: Value) -> Self {
        let (file, pointer) = (file.to_owned(), pointer.to_owned());
        Self {
            file,
            pointer,
            v1,
            v2,
        }
    }
}

/// The JSON leaves that differ between the corpus folders `a` and `b`, in file and
/// pointer order; a file or key on one side only is a difference with `null` on the other.
fn differences(a: &Path, b: &Path) -> Vec<Difference> {
    let mut files: Vec<PathBuf> = json_files(a, a);
    files.extend(json_files(b, b));
    files.sort();
    files.dedup();
    let mut out = Vec::new();
    for file in files {
        let read = |root: &Path| {
            fs::read_to_string(root.join(&file)).map_or(Value::Null, |text| {
                serde_json::from_str(&text).expect("a corpus file is JSON")
            })
        };
        let name = file.to_string_lossy().replace('\\', "/");
        diff_values(&name, String::new(), &read(a), &read(b), &mut out);
    }
    out
}

/// Each array element's segment: a record's `name|source` (or `name`), so adding a record to
/// both folders moves no pointer, or else its index. A segment two elements share gains `#`
/// and its index, so no element hides behind another.
fn segments(items: &[Value]) -> Vec<(String, &Value)> {
    let named: Vec<Option<String>> = (items.iter())
        .map(|item| {
            let field = |key| item.get(key).and_then(Value::as_str);
            match (field("name"), field("source")) {
                (Some(name), Some(source)) => Some(format!("{name}|{source}")),
                (Some(name), None) => Some(name.to_owned()),
                _ => None,
            }
        })
        .collect();
    (items.iter().enumerate())
        .map(|(i, item)| {
            let segment = match &named[i] {
                Some(name) if named.iter().filter(|n| n.as_ref() == Some(name)).count() == 1 => {
                    name.clone()
                }
                Some(name) => format!("{name}#{i}"),
                None => i.to_string(),
            };
            (segment, item)
        })
        .collect()
}

fn element<'a>(side: &[(String, &'a Value)], key: &str) -> &'a Value {
    (side.iter().find(|(k, _)| k == key)).map_or(&Value::Null, |(_, v)| v)
}

fn json_files(root: &Path, dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in fs::read_dir(dir).expect("a corpus folder") {
        let path = entry.expect("a directory entry").path();
        if path.is_dir() {
            files.extend(json_files(root, &path));
        } else if path.extension().is_some_and(|ext| ext == "json") {
            files.push(path.strip_prefix(root).expect("under the root").to_owned());
        }
    }
    files
}

fn diff_values(file: &str, pointer: String, a: &Value, b: &Value, out: &mut Vec<Difference>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let (va, vb) = (
                    x.get(key).unwrap_or(&Value::Null),
                    y.get(key).unwrap_or(&Value::Null),
                );
                diff_values(file, format!("{pointer}/{key}"), va, vb, out);
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            let (x, y) = (segments(x), segments(y));
            let mut keys: Vec<&String> = x.iter().chain(&y).map(|(key, _)| key).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let (va, vb) = (element(&x, key), element(&y, key));
                diff_values(file, format!("{pointer}/{key}"), va, vb, out);
            }
        }
        _ if a != b => out.push(Difference::new(file, &pointer, a.clone(), b.clone())),
        _ => {}
    }
}
