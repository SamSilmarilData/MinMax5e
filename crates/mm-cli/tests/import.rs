//! `mm-cli lock`, `fetch` and `import` as processes on the synthetic corpus (spec #150's
//! seam, #156): the imported corpus, on the content the hand-written fixture pack has, solves
//! exactly as that pack. Its scratch directories are `common/scratch.rs`'s.

mod common;
#[path = "common/scratch.rs"]
mod scratch;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use common::{stderr_of_failure, stdout_of};
use mm_core::ContentId;
use mm_core::records::Record;
use mm_testkit::fixtures;
use scratch::{RULESETS, Scratch, pack_dir, path_str};

impl Scratch {
    fn lock(&self) -> PathBuf {
        self.root.join(mm_import::LOCK_FILE)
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

fn v1() -> PathBuf {
    fixtures::dir().join("corpus").join("v1")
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
    let (pack, encodings) = covered_by_fixture_pack(&scratch, &pack, &encodings);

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
    let fixture_ids = fixture_pack_ids();
    let (mut imported, beyond): (Vec<Record>, Vec<Record>) =
        (imported.drain(..)).partition(|r| fixture_ids.contains(r.id().as_str()));
    let beyond: Vec<&str> = beyond.iter().map(|r| r.id().as_str()).collect();
    let mut expected: Vec<&str> = VERSIONS.iter().map(|(id, _)| *id).collect();
    expected.extend([INITIATE, ABILITY_BOOST, STAFF]);
    expected.sort_unstable();
    assert_eq!(
        beyond, expected,
        "only `_versions`' records, the background naming one, the feat with two \
         increases and the staff go beyond the fixture pack"
    );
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
            Record::Spell(r) => r.upstream = None,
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
        stdout.starts_with("Coverage, Ruleset 2024: 28 of 28 in-scope records encoded"),
        "{stdout}"
    );
}

#[test]
fn a_second_fetch_skips_the_files_already_verified() {
    let scratch = Scratch::new("refetch");
    scratch.lock_folder(&v1());
    let first = stdout_of(&scratch.fetch(&v1()));
    assert!(
        first.starts_with("9 file(s) fetched and verified, 0 already verified"),
        "{first}"
    );
    // The folder is not read again: an empty one serves the second fetch.
    let empty = scratch.root.join("empty");
    fs::create_dir_all(&empty).expect("an empty folder");
    let second = stdout_of(&scratch.fetch(&empty));
    assert!(
        second.starts_with("0 file(s) fetched and verified, 9 already verified"),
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
        fs::write(self.root.join(mm_import::RULESETS_FILE), text).expect("rulesets.toml");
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

// `_versions` (#158): XPHB's lineages and per-list feats, as the synthetic corpus's Test
// Sylvan (`_mod` versions, after the Elf), Test Wyrmkin (`_abstract` with
// `_implementations` and `_variables`, after the Dragonborn) and Test Magic Adept (after
// Magic Initiate).

/// The Content IDs and keys of the records `_versions` adds to `v1`.
const VERSIONS: [(&str, &str); 6] = [
    (
        "2024:species/test-sylvan-dusk-lineage|tst",
        "Test Sylvan; Dusk Lineage|TST",
    ),
    (
        "2024:species/test-sylvan-grove-lineage|tst",
        "Test Sylvan; Grove Lineage|TST",
    ),
    (
        "2024:species/test-wyrmkin-ember|tst",
        "Test Wyrmkin; Ember|TST",
    ),
    (
        "2024:species/test-wyrmkin-frost|tst",
        "Test Wyrmkin; Frost|TST",
    ),
    (
        "2024:feat/test-magic-adept-crusader|tst",
        "Test Magic Adept; Crusader|TST",
    ),
    (
        "2024:feat/test-magic-adept-warrior|tst",
        "Test Magic Adept; Warrior|TST",
    ),
];

#[test]
fn each_version_is_imported_as_a_record_with_its_own_content_id_and_key() {
    let scratch = Scratch::new("versions");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let stdout = stdout_of(&scratch.import());
    for (id, key) in VERSIONS {
        assert!(stdout.contains(&format!("  {id}  {key}\n")), "{stdout}");
    }
}

/// The Content IDs the bases of `v1`'s records with `_versions` would have.
const BASES: [&str; 3] = [
    "2024:species/test-sylvan|tst",
    "2024:species/test-wyrmkin|tst",
    "2024:feat/test-magic-adept|tst",
];

// The owner's ruling of 2026-12-03 (#171): a base is no choice of its own, as a character
// chooses one of its versions, so the import leaves it out and counts it.
#[test]
fn the_base_of_a_record_with_versions_is_dropped_and_counted() {
    let scratch = Scratch::new("versions-bases");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let stdout = stdout_of(&scratch.import());
    let ids = imported_ids(&stdout);
    for base in BASES {
        assert!(!ids.contains(&base.to_owned()), "{base} in {ids:?}");
    }
    assert!(
        stdout.contains("\n     3 base of a record with versions\n"),
        "{stdout}"
    );
}

/// Test Wyrmkin as `v1` resolves it, written out by hand: the base without its
/// `_versions`, and each implementation with the `_mod` applied and its variables filled.
const WYRMKIN_FLAT: &str = r#"{
  "_fixture": "synthetic",
  "race": [
    {
      "name": "Test Wyrmkin", "source": "TST", "page": 9, "edition": "one",
      "size": ["M"], "speed": 30,
      "entries": [
        "Descendants of dragons, marked by their scales.",
        {"type": "entries", "name": "Wyrm Ancestry",
         "entries": ["An ancestor's kind sets the damage type of the traits below."]},
        {"type": "entries", "name": "Breath Weapon",
         "entries": ["Exhale a blast of the ancestry's damage type."]},
        {"type": "entries", "name": "Damage Resistance",
         "entries": ["Resistant to the ancestry's damage type."]}
      ]
    },
    {
      "name": "Test Wyrmkin; Ember", "source": "TST", "page": 9, "edition": "one",
      "size": ["M"], "speed": 30, "resist": ["fire"],
      "entries": [
        "Descendants of dragons, marked by their scales.",
        {"type": "entries", "name": "Breath Weapon",
         "entries": ["Exhale a blast of fire damage."]},
        {"type": "entries", "name": "Damage Resistance",
         "entries": ["Resistant to fire damage."]}
      ]
    },
    {
      "name": "Test Wyrmkin; Frost", "source": "TST", "page": 9, "edition": "one",
      "size": ["M"], "speed": 30, "resist": ["cold"],
      "entries": [
        "Descendants of dragons, marked by their scales.",
        {"type": "entries", "name": "Breath Weapon",
         "entries": ["Exhale a blast of cold damage."]},
        {"type": "entries", "name": "Damage Resistance",
         "entries": ["Resistant to cold damage."]}
      ]
    }
  ]
}
"#;

/// Each species `import` wrote under `pack`: its Content ID, and its Upstream record's
/// key and hash.
fn species_upstream(pack: &Path) -> Vec<(String, String)> {
    (records_in(&pack.join("records")).iter())
        .filter(|r| r.id().kind() == "species")
        .map(|r| {
            let upstream = r.upstream().expect("an Upstream record");
            (
                r.id().to_string(),
                format!("{} {}", upstream.key, upstream.hash),
            )
        })
        .collect()
}

#[test]
fn a_version_is_hashed_after_resolution_as_if_written_out_flat() {
    let scratch = Scratch::new("versions-flat");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let versioned = species_upstream(&pack_dir(&stdout_of(&scratch.import())));

    let flat = Scratch::new("versions-flat-written");
    let corpus = flat.root.join("corpus");
    copy_tree(&v1(), &corpus);
    fs::write(corpus.join("data").join("races.json"), WYRMKIN_FLAT).expect("races.json");
    flat.lock_folder(&corpus);
    stdout_of(&flat.fetch(&corpus));
    let written = species_upstream(&pack_dir(&stdout_of(&flat.import())));

    // Written out flat, the base is a record of its own; resolved, it is dropped.
    assert_eq!(written.len(), 3, "{written:?}");
    for record in written
        .iter()
        .filter(|(id, _)| !BASES.contains(&id.as_str()))
    {
        assert!(versioned.contains(record), "{record:?} in {versioned:?}");
    }
    let hashes: std::collections::BTreeSet<&str> = (versioned.iter())
        .filter_map(|(_, upstream)| upstream.rsplit(' ').next())
        .collect();
    assert_eq!(hashes.len(), versioned.len(), "every species hashes apart");
}

#[test]
fn a_solve_requiring_a_version_names_it_in_the_winning_build() {
    let scratch = Scratch::new("versions-solve");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let pack = pack_dir(&stdout_of(&scratch.import()));
    let encodings = fixtures::dir().join("corpus").join("v1-encodings");
    // The headline Query's assumptions for a level-4 warrior, whose feat slot at 4 takes
    // an Origin feat.
    let query = scratch.root.join("query.ron");
    fs::write(
        &query,
        r#"(
    level: 4,
    class: Some("2024:class/test-warrior|tst"),
    require: ["2024:species/test-wyrmkin-ember|tst", "2024:feat/test-magic-adept-crusader|tst"],
    base_arrays: Given([(str: 15, dex: 13, con: 14, int: 8, wis: 12, cha: 10)]),
    mode: Sustained,
    assumptions: (
        encounter_profile: (target_ac: 17, target_hp: 146),
        adventuring_day: (encounters: 4, rounds_per_encounter: 3, short_rests_after: [2]),
        nova_rounds: 2,
    ),
)
"#,
    )
    .expect("a Query file");
    let output = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("solve")
        .arg(&query)
        .args(["--format", "ron", "--pack-dir"])
        .arg(&pack)
        .arg("--pack-dir")
        .arg(&encodings)
        .output()
        .expect("mm-cli runs");
    let stdout = stdout_of(&output);
    // The first Build listed, before its rows of alternatives, is the winning one.
    let winner = stdout.split("rows:").next().unwrap_or_default();
    assert!(
        winner.contains("species: \"2024:species/test-wyrmkin-ember|tst\""),
        "{stdout}"
    );
    assert!(
        winner.contains("\"2024:feat/test-magic-adept-crusader|tst\""),
        "{stdout}"
    );
}

/// `v1`'s feat after XPHB's Ability Score Improvement, whose increase has two
/// alternatives (#172); it goes beyond the fixture pack, so the solver's fixtures keep
/// their search space.
const ABILITY_BOOST: &str = "2024:feat/test-ability-boost|tst";

#[test]
fn a_feat_offering_two_increases_is_imported_with_both() {
    use mm_core::Ability::{Cha, Con, Dex, Int, Str, Wis};
    use mm_core::records::{AbilityIncrease, IncreaseAlternative};

    let scratch = Scratch::new("increase-alternatives");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let pack = pack_dir(&stdout_of(&scratch.import()));
    let increase =
        (records_in(&pack.join("records")).into_iter()).find_map(|record| match record {
            Record::Feat(r) if r.id.as_str() == ABILITY_BOOST => Some(r.ability_increase),
            _ => None,
        });
    let every = vec![Str, Dex, Con, Int, Wis, Cha];
    let expected = AbilityIncrease {
        alternatives: vec![
            IncreaseAlternative {
                abilities: every.clone(),
                amount: 2,
                count: 1,
            },
            IncreaseAlternative {
                abilities: every,
                amount: 1,
                count: 2,
            },
        ],
    };
    assert_eq!(increase, Some(Some(expected)));
}

/// `v1`'s background granting a version (#158's criterion 6), which goes beyond the
/// fixture pack as `VERSIONS`' records do.
const INITIATE: &str = "2024:background/test-initiate|tst";

#[test]
fn a_background_naming_a_version_in_lower_case_grants_that_version() {
    let scratch = Scratch::new("versions-reference");
    scratch.lock_folder(&v1());
    stdout_of(&scratch.fetch(&v1()));
    let pack = pack_dir(&stdout_of(&scratch.import()));
    // `v1`'s Test Initiate names `test magic adept; crusader|tst`, as XPHB's backgrounds
    // name a Magic Initiate list.
    let feat = (records_in(&pack.join("records")).into_iter()).find_map(|record| match record {
        Record::Background(r) if r.id.as_str() == INITIATE => r.feat,
        _ => None,
    });
    assert_eq!(
        feat.as_ref().map(mm_core::ContentId::as_str),
        Some("2024:feat/test-magic-adept-crusader|tst")
    );
}

#[test]
fn a_version_that_cannot_be_resolved_fails_the_import_naming_its_record() {
    let scratch = Scratch::new("versions-unresolved");
    let corpus = scratch.root.join("corpus");
    copy_tree(&v1(), &corpus);
    let races = corpus.join("data").join("races.json");
    let text = fs::read_to_string(&races).expect("races.json");
    // The base's entry the lineages' `replaceArr` replaces is renamed.
    let edited = text.replace(
        "\"name\": \"Sylvan Lineage\"",
        "\"name\": \"Sylvan Heritage\"",
    );
    assert_ne!(edited, text, "the edit applies");
    fs::write(&races, edited).expect("races.json");
    scratch.lock_folder(&corpus);
    stdout_of(&scratch.fetch(&corpus));

    let stderr = stderr_of_failure(&scratch.import());
    assert!(stderr.contains("Test Sylvan; Dusk Lineage|TST"), "{stderr}");
    assert!(stderr.contains("replaceArr"), "{stderr}");
    assert!(
        !stderr.contains("Sylvan Lineage\""),
        "names no Corpus text: {stderr}"
    );
}

/// The Content IDs of the fixture pack's records.
fn fixture_pack_ids() -> std::collections::BTreeSet<String> {
    (records_in(&fixtures::dir().join("pack").join("records")).iter())
        .map(|r| r.id().to_string())
        .collect()
}

/// The content of the imported `pack` and of `encodings` that the fixture pack has too
/// (I1's equivalence, #158), as a pack and an encodings directory in the scratch one:
/// the records with its Content IDs, and the encodings of those records and the Rulings.
fn covered_by_fixture_pack(scratch: &Scratch, pack: &Path, encodings: &Path) -> (PathBuf, PathBuf) {
    let ids = fixture_pack_ids();
    let covered = scratch.root.join("covered");
    let records: Vec<Record> = (records_in(&pack.join("records")).into_iter())
        .filter(|r| ids.contains(r.id().as_str()))
        .collect();
    let records_dir = covered.join("pack").join("records");
    fs::create_dir_all(&records_dir).expect("a records directory");
    let text = ron::ser::to_string_pretty(&records, ron::ser::PrettyConfig::default())
        .expect("records serialise");
    fs::write(records_dir.join("records.ron"), text).expect("a records file");

    let covered_encodings = covered.join("encodings");
    copy_tree(encodings, &covered_encodings);
    for entry in fs::read_dir(&covered_encodings).expect("an encodings directory") {
        let path = entry.expect("an entry").path();
        if path.is_dir() {
            continue;
        }
        // An encoding names its record first: its first quoted Content ID.
        let text = fs::read_to_string(&path).expect("an encoding");
        let id = (text.split_once("\"2024:"))
            .and_then(|(_, rest)| rest.split_once('"'))
            .map(|(id, _)| format!("2024:{id}"));
        if id.is_some_and(|id| !ids.contains(&id)) {
            fs::remove_file(&path).expect("an encoding removed");
        }
    }
    (covered.join("pack"), covered_encodings)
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
            "Ruleset 2014, read and not written: 3 record(s)\n     1 class\n     2 subclass\n"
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
            "Dropped: 6 record(s)\n     1 synthetic copy of a subclass on another class\n     \
             1 reskinned class\n     1 subclass of a reskinned class\n     \
             3 base of a record with versions\n"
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
    // `v1`'s Test Drillhand names its feat in lower case (`test steady|tst`), as 5e.tools'
    // own references are; it resolves to the feat's record.
    assert!(as_listed.contains(&"2024:background/test-drillhand|tst".to_owned()));

    let scratch = Scratch::new("case-scope");
    scratch.rulesets(
        "classes = [\"test warrior|tst\", \"TEST CRUSADER|tst\"]\nspells = [\"test SMITE|Tst\"]\n\n[sources]\ntst = \"2024\"\nTSTL = \"2014\"\n",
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

// The Legacy-compatible list (#159, ADR-0009): `v1`'s 2014 Test Warrior (TSTL) has two
// subclasses, Test Champion, never reprinted, and Test Vanguard, reprinted for 2024 as the
// TST one (`reprintedAs`).

/// The 2014 subclass that is a Legacy-compatible candidate.
const CHAMPION_2014: &str = "Test Champion|Test Warrior|TSTL|TSTL";

/// The 2014 subclass reprinted for 2024.
const VANGUARD_2014: &str = "Test Vanguard|Test Warrior|TSTL|TSTL";

/// `RULESETS` with `legacy_compatible` listing `keys`.
fn rulesets_listing(keys: &[&str]) -> String {
    let list: Vec<String> = keys.iter().map(|key| format!("\"{key}\"")).collect();
    format!("legacy_compatible = [{}]\n{RULESETS}", list.join(", "))
}

#[test]
fn a_listed_2014_subclass_is_imported_under_the_2024_prefix_with_its_own_upstream_record() {
    let scratch = Scratch::new("legacy-listed");
    scratch.rulesets(&rulesets_listing(&[CHAMPION_2014]));
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    let id = "2024:subclass/test-warrior/test-champion|tstl";
    assert!(
        stdout.contains(&format!("  {id}  {CHAMPION_2014}\n")),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "Ruleset 2014, read and not written: 2 record(s)\n     1 class\n     1 subclass\n"
        ),
        "the listed subclass is written: {stdout}"
    );

    let pack = pack_dir(&stdout);
    let records = records_in(&pack.join("records"));
    let Some(Record::Subclass(champion)) = records.iter().find(|r| r.id().as_str() == id) else {
        panic!("{id} in {records:?}");
    };
    // It belongs to the 2024 version of its class, under 2024 rules.
    assert_eq!(champion.class.as_str(), "2024:class/test-warrior|tst");
    let upstream = champion.upstream.as_ref().expect("an Upstream record");
    assert_eq!(upstream.key.as_str(), CHAMPION_2014);
    let own = upstream.hash.to_string();
    let sharing = (records.iter())
        .filter_map(Record::upstream)
        .filter(|u| u.hash.to_string() == own)
        .count();
    assert_eq!(sharing, 1, "its own hash");

    // Encoded against that hash, it is covered like any 2024 record.
    let encodings = scratch.root.join("encodings");
    copy_tree(
        &fixtures::dir().join("corpus").join("v1-encodings"),
        &encodings,
    );
    fs::write(
        encodings.join("test-champion.ron"),
        format!(
            "Subclass((\n    subclass: \"{id}\",\n    reviewed: Some(\"{own}\"),\n    \
             features: [],\n))\n"
        ),
    )
    .expect("an encoding");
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
        stdout.starts_with("Coverage, Ruleset 2024: 29 of 29 in-scope records encoded"),
        "{stdout}"
    );
}

#[test]
fn a_listed_record_reprinted_for_2024_fails_the_import_naming_it() {
    let scratch = Scratch::new("legacy-reprinted");
    scratch.rulesets(&rulesets_listing(&[VANGUARD_2014]));
    let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
    assert!(stderr.contains(VANGUARD_2014), "{stderr}");
    assert!(stderr.contains("reprintedAs"), "{stderr}");
}

#[test]
fn a_listed_key_that_is_no_2014_record_fails_the_import_naming_it() {
    for key in [
        // No such record.
        "Test Missing|Test Warrior|TSTL|TSTL",
        // A 2024 record, and one of an unlisted source.
        "Test Durable|TST",
        "Test Wanderer|TSTU",
        // 5e.tools' synthetic copy of the 2014 subclass onto the 2024 class: dropped.
        "Test Champion|Test Warrior|TST|TSTL",
    ] {
        let scratch = Scratch::new("legacy-missing");
        scratch.rulesets(&rulesets_listing(&[key]));
        let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
        assert!(stderr.contains(key), "{key}: {stderr}");
        assert!(stderr.contains("Legacy-compatible"), "{key}: {stderr}");
    }
}

#[test]
fn the_report_lists_the_2014_subclasses_on_a_class_with_a_2024_version_never_reprinted() {
    let candidates = |rulesets: &str| {
        let scratch = Scratch::new("legacy-candidates");
        scratch.rulesets(rulesets);
        let stdout = stdout_of(&scratch.import_folder(&v1()));
        let (_, after) = (stdout.split_once("Legacy-compatible candidates"))
            .unwrap_or_else(|| panic!("a candidates part in {stdout}"));
        let (part, _) = after.split_once("Pack: ").expect("before the pack");
        format!("Legacy-compatible candidates{part}")
    };
    assert_eq!(
        candidates(RULESETS),
        format!("Legacy-compatible candidates, 2014 subclasses: 1\n  {CHAMPION_2014}\n")
    );
    // Listed, it is no longer a candidate.
    assert_eq!(
        candidates(&rulesets_listing(&[CHAMPION_2014])),
        "Legacy-compatible candidates, 2014 subclasses: 0\n"
    );
    // With the 2024 Test Warrior out of the class scope, its 2014 class has no 2024
    // version in the pack.
    assert_eq!(
        candidates(
            "classes = [\"Test Crusader|TST\"]\n\n[sources]\nTST = \"2024\"\nTSTL = \"2014\"\n"
        ),
        "Legacy-compatible candidates, 2014 subclasses: 0\n"
    );
}

#[test]
fn a_listed_class_or_a_subclass_whose_class_has_no_2024_version_fails_the_import() {
    let scratch = Scratch::new("legacy-class");
    scratch.rulesets(&rulesets_listing(&["Test Warrior|TSTL"]));
    let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
    assert!(stderr.contains("Test Warrior|TSTL"), "{stderr}");
    assert!(stderr.contains("is a class"), "{stderr}");

    let scratch = Scratch::new("legacy-no-2024-class");
    scratch.rulesets(&format!(
        "legacy_compatible = [\"{CHAMPION_2014}\"]\nclasses = [\"Test Crusader|TST\"]\n\n\
         [sources]\nTST = \"2024\"\nTSTL = \"2014\"\n"
    ));
    let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
    assert!(stderr.contains(CHAMPION_2014), "{stderr}");
    assert!(stderr.contains("no 2024 version"), "{stderr}");
}

// The spell kind (#167): `v1`'s spell file holds Test Smite, after Divine Smite, which
// `RULESETS` lists and Test Crusader grants, and Test Spark, which it does not list.

/// `v1`'s staff: a spellcasting focus with a weapon category and no `weapon` flag, as
/// XPHB's Staff and Wooden Staff are (#168).
const STAFF: &str = "2024:item/test-staff|tst";

#[test]
fn a_base_item_with_a_weapon_category_is_imported_as_a_weapon() {
    let scratch = Scratch::new("staff");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    let records = records_in(&pack_dir(&stdout).join("records"));
    let Some(Record::Weapon(staff)) = records.iter().find(|r| r.id().as_str() == STAFF) else {
        panic!("{STAFF} in {records:?}");
    };
    assert_eq!((staff.damage.count, staff.damage.sides), (1, 6));
    assert_eq!(
        staff.mastery_property.as_ref().map(ContentId::as_str),
        Some("2024:mastery-property/test-vex|tst")
    );
    assert!(
        !imported_ids(&stdout)
            .iter()
            .any(|id| id.contains("buckler")),
        "an item with no weapon category is still no weapon: {stdout}"
    );
}

/// The spell `v1` lists, by Content ID and key.
const SMITE: (&str, &str) = ("2024:spell/test-smite|tst", "Test Smite|TST");

#[test]
fn a_listed_spell_is_imported_as_a_spell_record_with_its_own_hash() {
    let scratch = Scratch::new("spell-listed");
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    let (id, key) = SMITE;
    assert!(stdout.contains(&format!("  {id}  {key}\n")), "{stdout}");
    assert!(
        stdout.contains("Not in the spell list: 1 record(s)\n     1 spell\n"),
        "Test Spark is left out: {stdout}"
    );
    assert!(!stdout.contains("test-spark"), "{stdout}");

    let records = records_in(&pack_dir(&stdout).join("records"));
    let Some(Record::Spell(smite)) = records.iter().find(|r| r.id().as_str() == id) else {
        panic!("{id} in {records:?}");
    };
    assert_eq!(smite.level, 1);
    let upstream = smite.upstream.as_ref().expect("an Upstream record");
    assert_eq!(upstream.key.as_str(), key);
    let sharing = (records.iter())
        .filter_map(Record::upstream)
        .filter(|u| u.hash == upstream.hash)
        .count();
    assert_eq!(sharing, 1, "its own hash, covering no other record");
}

#[test]
fn an_unlisted_spell_is_not_imported() {
    let scratch = Scratch::new("spell-unlisted");
    scratch.rulesets(
        "classes = [\"Test Warrior|TST\"]\n\n[sources]\nTST = \"2024\"\nTSTL = \"2014\"\n",
    );
    let stdout = stdout_of(&scratch.import_folder(&v1()));
    assert!(
        !imported_ids(&stdout)
            .iter()
            .any(|id| id.contains(":spell/")),
        "{stdout}"
    );
    assert!(
        stdout.contains("Not in the spell list: 2 record(s)\n     2 spell\n"),
        "{stdout}"
    );
}

#[test]
fn a_spell_list_naming_no_2024_spell_fails_the_import() {
    let scratch = Scratch::new("spell-unknown");
    scratch
        .rulesets("classes = []\nspells = [\"Test Missing|TST\"]\n\n[sources]\nTST = \"2024\"\n");
    let stderr = stderr_of_failure(&scratch.import_folder(&v1()));
    assert!(stderr.contains("Test Missing|TST"), "{stderr}");
    assert!(stderr.contains("spell list"), "{stderr}");
}

/// `validate-packs` on `pack` with `v1-encodings`.
fn validate_with_v1_encodings(pack: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("validate-packs")
        .arg("--pack-dir")
        .arg(pack)
        .arg("--pack-dir")
        .arg(fixtures::dir().join("corpus").join("v1-encodings"))
        .output()
        .expect("mm-cli runs")
}

#[test]
fn the_class_granting_the_imported_spell_loads_and_the_spell_needs_its_own_encoding() {
    let scratch = Scratch::new("spell-granted");
    let pack = pack_dir(&stdout_of(&scratch.import_folder(&v1())));
    let stdout = stdout_of(&validate_with_v1_encodings(&pack));
    assert!(
        stdout.contains(&format!("encoded  {}", SMITE.0)),
        "{stdout}"
    );

    // Without its encoding, the spell is a missing in-scope record.
    let encodings = scratch.root.join("encodings");
    copy_tree(
        &fixtures::dir().join("corpus").join("v1-encodings"),
        &encodings,
    );
    fs::remove_file(encodings.join("test-smite.ron")).expect("the spell's encoding");
    let output = Command::new(env!("CARGO_BIN_EXE_mm-cli"))
        .arg("validate-packs")
        .arg("--pack-dir")
        .arg(&pack)
        .arg("--pack-dir")
        .arg(&encodings)
        .output()
        .expect("mm-cli runs");
    let stderr = stderr_of_failure(&output);
    assert!(
        stderr.contains(&format!("missing  {}", SMITE.0)),
        "{stderr}"
    );
}

#[test]
fn a_change_to_the_spells_record_makes_its_encoding_stale() {
    let scratch = Scratch::new("spell-stale");
    let corpus = scratch.root.join("corpus");
    copy_tree(&v1(), &corpus);
    let spells = corpus.join("data").join("spells").join("spells-tst.json");
    let text = fs::read_to_string(&spells).expect("spells-tst.json");
    // An erratum to Test Smite alone: its page.
    let edited = text.replacen("\"page\": 11", "\"page\": 12", 1);
    assert_ne!(edited, text, "the edit applies");
    fs::write(&spells, edited).expect("spells-tst.json");
    let pack = pack_dir(&stdout_of(&scratch.import_folder(&corpus)));

    let stderr = stderr_of_failure(&validate_with_v1_encodings(&pack));
    assert!(stderr.contains("Stale encoding"), "{stderr}");
    assert!(stderr.contains(SMITE.0), "{stderr}");
    assert_eq!(
        stderr.matches("Stale encoding:").count(),
        1,
        "only the spell's: {stderr}"
    );
}
