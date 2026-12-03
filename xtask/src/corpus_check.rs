//! `corpus-check`: the real Corpus through the pipeline, on the owner's machine (spec
//! #150, story 34). It runs `mm-cli fetch` (over the network) and `mm-cli import` on the
//! committed `upstream.lock.toml` and `rulesets.toml`, then `mm-cli validate-packs` on the
//! pack the import wrote, and prints counts only, so its output can be pasted in a pull
//! request (ADR-0028): the files fetched, the records per kind, what the import ignored,
//! dropped or left out of scope, the drift, the Stale encodings and keys added or removed,
//! the number of Legacy-compatible candidates, and the coverage as encoded, partial and
//! missing.
//! The Content IDs and keys `mm-cli` lists are left out ([`import_counts`]).
//!
//! It fails (exit 1) while any in-scope record has no encoding, as `validate-packs` does,
//! and errors (exit 2) if a step fails. Not a guard CI runs: CI never fetches the Corpus,
//! and this posts no commit status. xtask depends on no workspace crate, so each step is
//! `mm-cli` through `cargo run` ([`crate::bump::mm_cli`]).

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context as _, Result, bail};

use crate::Outcome;
use crate::bump::{LOCK_FILE, mm_cli};

/// The committed source allowlist, `mm_import::RULESETS_FILE`;
/// `the_parsing_reads_mm_clis_own_output` ties the two, by leaving `mm-cli`'s `--rulesets`
/// to its default.
pub const RULESETS_FILE: &str = "rulesets.toml";

/// The subcommand's name.
pub const NAME: &str = "corpus-check";

/// The line of `mm-cli import`'s output that names the pack, after which it lists records.
const PACK: &str = "Pack: ";

/// The heading of `mm-cli import`'s Legacy-compatible candidates, which it lists by key.
const CANDIDATES: &str = "Legacy-compatible candidates";

pub fn run(root: &Path) -> Result<Outcome> {
    let lock = root.join(LOCK_FILE);
    let rulesets = root.join(RULESETS_FILE);

    let fetched = step("fetch", mm_cli(root).arg("fetch").arg("--lock").arg(&lock))?;
    if let Some(line) = fetched.lines().next() {
        println!("{line}");
    }

    let imported = step(
        "import",
        (mm_cli(root).arg("import").arg("--lock").arg(&lock))
            .arg("--rulesets")
            .arg(&rulesets),
    )?;
    print!("{}", import_counts(&imported));
    let pack =
        pack_of(&imported).with_context(|| format!("{NAME}: mm-cli import named no pack"))?;

    let output = mm_cli(root)
        .args(["validate-packs", "--pack-dir"])
        .arg(&pack)
        .output()
        .with_context(|| format!("{NAME}: running mm-cli validate-packs"))?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let Some(Covered {
        ruleset,
        encoded,
        partial,
        total,
    }) = coverage(&text)
    else {
        bail!(
            "{NAME}: the pack does not load; `mm-cli validate-packs --pack-dir {}` says why",
            pack.display()
        );
    };
    let missing = total - encoded - partial;
    println!(
        "Coverage, Ruleset {ruleset}: {encoded} encoded, {partial} partial, {missing} missing"
    );
    Ok(if missing == 0 && output.status.success() {
        Outcome::Clean
    } else {
        Outcome::Violations
    })
}

/// The stdout of `command`, `mm-cli <name> …`; an error, after mm-cli's own on stderr, if
/// it fails.
fn step(name: &str, command: &mut Command) -> Result<String> {
    let Output { status, stdout, .. } = command
        .stderr(Stdio::inherit())
        .output()
        .with_context(|| format!("{NAME}: running mm-cli {name}"))?;
    if !status.success() {
        bail!("{NAME}: mm-cli {name} failed; its error is above");
    }
    Ok(String::from_utf8_lossy(&stdout).into_owned())
}

/// The pack directory `mm-cli import`'s output names.
fn pack_of(output: &str) -> Option<PathBuf> {
    (output.lines())
        .find_map(|line| line.strip_prefix(PACK))
        .map(PathBuf::from)
}

/// `mm-cli import`'s output with the pack's path and every listed key and record left
/// out: the counts before the `Pack:` line, less the Legacy-compatible candidates' keys,
/// then the unindented summary lines after it.
pub fn import_counts(output: &str) -> String {
    let mut counts = String::new();
    let (mut after_pack, mut in_candidates) = (false, false);
    for line in output.lines() {
        let indented = line.starts_with(' ');
        if !indented {
            in_candidates = line.starts_with(CANDIDATES);
        }
        if line.starts_with(PACK) {
            after_pack = true;
        } else if !indented || !(after_pack || in_candidates) {
            counts.push_str(line);
            counts.push('\n');
        }
    }
    counts
}

/// What `validate-packs`' coverage line counts: `Coverage, Ruleset <r>: <e> of <t>
/// in-scope records encoded, <p> partial, <m> missing`.
#[derive(Debug, PartialEq, Eq)]
pub struct Covered<'a> {
    pub ruleset: &'a str,
    /// Records with a complete encoding.
    pub encoded: usize,
    /// Records with a Partial encoding.
    pub partial: usize,
    /// Records in scope.
    pub total: usize,
}

/// The counts of `validate-packs`' coverage line, wherever it is in `output`.
pub fn coverage(output: &str) -> Option<Covered<'_>> {
    output.lines().find_map(|line| {
        let rest = line.strip_prefix("Coverage, Ruleset ")?;
        let (ruleset, rest) = rest.split_once(": ")?;
        let (encoded, rest) = rest.split_once(" of ")?;
        let (total, rest) = rest.split_once(' ')?;
        let (_, rest) = rest.split_once(", ")?;
        let (partial, _) = rest.split_once(" partial")?;
        Some(Covered {
            ruleset,
            encoded: encoded.parse().ok()?,
            partial: partial.parse().ok()?,
            total: total.parse().ok()?,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_import_counts_leave_out_the_pack_path_and_every_listed_key_and_record() {
        let output = "Imported lock 0123456789abcdef: 3 record(s) for Ruleset 2024\n\
                      \x20    2 class\n\
                      Drift, keys not recognised: 1 record(s)\n\
                      \x20    1 class.tstDrift\n\
                      Legacy-compatible candidates, 2014 subclasses: 1\n\
                      \x20 Test Champion|Test Warrior|TSTL|TSTL\n\
                      Pack: /cache/packs/0123456789abcdef/2024\n\
                      \x20 2024:class/test-warrior|tst  Test Warrior|TST\n\
                      Stale encodings: 1\n\
                      \x20 2024:feat/test-durable|tst  Test Durable|TST\n\
                      Keys added or removed since lock fedcba9876543210: 1 added, 0 removed\n\
                      \x20 added    2024:item/test-longblade|tst  Test Longblade|TST\n";
        assert_eq!(
            import_counts(output),
            "Imported lock 0123456789abcdef: 3 record(s) for Ruleset 2024\n\
             \x20    2 class\n\
             Drift, keys not recognised: 1 record(s)\n\
             \x20    1 class.tstDrift\n\
             Legacy-compatible candidates, 2014 subclasses: 1\n\
             Stale encodings: 1\n\
             Keys added or removed since lock fedcba9876543210: 1 added, 0 removed\n"
        );
    }

    #[test]
    fn the_coverage_is_read_from_its_line_wherever_it_is() {
        let output = "error: 2 in-scope record(s) have no encoding (ADR-0002)\n\
                      Coverage, Ruleset 2024: 1 of 4 in-scope records encoded, 1 partial, 2 missing\n\
                      \x20 encoded  2024:class/test-warrior|tst\n";
        let covered = Covered {
            ruleset: "2024",
            encoded: 1,
            partial: 1,
            total: 4,
        };
        assert_eq!(coverage(output), Some(covered));
        assert_eq!(coverage("error: the pack does not load\n"), None);
    }

    /// `mm-cli <args>…` on the synthetic corpus, with its cache in `dir`: its stdout.
    fn mm_cli_in(dir: &Path, args: &[&str]) -> String {
        let output = mm_cli(&crate::repo_root())
            .args(args)
            .current_dir(dir)
            .env("MINMAX5E_CACHE", dir.join("cache"))
            .output()
            .expect("cargo runs mm-cli");
        assert!(
            output.status.success(),
            "mm-cli {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).into_owned()
    }

    #[test]
    fn the_parsing_reads_mm_clis_own_output() {
        // The wording `import_counts`, `pack_of` and `coverage` match is `mm-cli`'s, which
        // xtask cannot import: they run here on its output for the synthetic corpus.
        let corpus = crate::repo_root().join("crates/mm-testkit/fixtures/corpus");
        let v1 = corpus.join("v1");
        let v1 = v1.to_str().expect("a UTF-8 path");
        let dir = std::env::temp_dir().join(format!("xtask-corpus-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        // The same allowlist as `mm-cli`'s `tests/common/scratch.rs` `RULESETS`: xtask can't use
        // `mm-cli`'s test helpers, and a `.toml` under `fixtures/` fails `leak-scan`.
        std::fs::write(
            dir.join(RULESETS_FILE),
            "classes = [\"Test Warrior|TST\", \"Test Crusader|TST\"]\nspells = [\"Test Smite|TST\"]\n\n[sources]\nTST = \"2024\"\nTSTL = \"2014\"\n",
        )
        .expect("rulesets.toml");
        let commit = "0000000000000000000000000000000000000000";
        mm_cli_in(
            &dir,
            &[
                "lock", "--from", v1, "--tag", "v0", "--commit", commit, "--out", LOCK_FILE,
            ],
        );
        mm_cli_in(&dir, &["fetch", "--from", v1]);
        let imported = mm_cli_in(&dir, &["import"]);

        let pack = pack_of(&imported).expect("import names its pack");
        let counts = import_counts(&imported);
        assert!(counts.contains(CANDIDATES), "{counts}");
        assert!(!counts.contains('|'), "no key or Content ID: {counts}");
        assert!(
            imported.contains("|TSTL|TSTL\n"),
            "a candidate is listed: {imported}"
        );

        let validated = mm_cli_in(
            &dir,
            &[
                "validate-packs",
                "--pack-dir",
                pack.to_str().expect("a UTF-8 path"),
                "--pack-dir",
                corpus.join("v1-encodings").to_str().expect("a UTF-8 path"),
            ],
        );
        let _ = std::fs::remove_dir_all(&dir);
        let covered = Covered {
            ruleset: "2024",
            encoded: 31,
            partial: 0,
            total: 31,
        };
        assert_eq!(coverage(&validated), Some(covered), "{validated}");
    }

    #[test]
    fn the_files_are_committed() {
        for file in [LOCK_FILE, RULESETS_FILE] {
            assert!(crate::repo_root().join(file).is_file(), "{file}");
        }
    }
}
