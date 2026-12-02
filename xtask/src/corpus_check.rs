//! `corpus-check`: the real Corpus through the pipeline, on the owner's machine (spec
//! #150, story 34). It runs `mm-cli fetch` (over the network) and `mm-cli import` on the
//! committed `upstream.lock.toml` and `rulesets.toml`, then `mm-cli validate-packs` on the
//! pack the import wrote, and prints counts only, so its output can be pasted in a pull
//! request (ADR-0028): the files fetched, the records per kind, what the import ignored,
//! dropped or left out of scope, the drift, the Stale encodings and keys added or removed,
//! the number of Legacy-compatible candidates, and the coverage as encoded and missing.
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
use crate::bump::mm_cli;

/// The subcommand's name.
pub const NAME: &str = "corpus-check";

/// The line of `mm-cli import`'s output that names the pack, after which it lists records.
const PACK: &str = "Pack: ";

/// The heading of `mm-cli import`'s Legacy-compatible candidates, which it lists by key.
const CANDIDATES: &str = "Legacy-compatible candidates";

pub fn run(root: &Path) -> Result<Outcome> {
    let lock = root.join("upstream.lock.toml");
    let rulesets = root.join("rulesets.toml");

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
    let pack = (imported.lines())
        .find_map(|line| line.strip_prefix(PACK))
        .map(PathBuf::from)
        .with_context(|| format!("{NAME}: mm-cli import named no pack"))?;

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
    let Some((ruleset, encoded, total)) = coverage(&text) else {
        bail!(
            "{NAME}: the pack does not load; `mm-cli validate-packs --pack-dir {}` says why",
            pack.display()
        );
    };
    let missing = total - encoded;
    println!("Coverage, Ruleset {ruleset}: {encoded} encoded, {missing} missing");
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

/// The Ruleset, records encoded and records in scope from `validate-packs`' coverage line,
/// `Coverage, Ruleset <r>: <e> of <t> in-scope records encoded`.
pub fn coverage(output: &str) -> Option<(&str, usize, usize)> {
    output.lines().find_map(|line| {
        let rest = line.strip_prefix("Coverage, Ruleset ")?;
        let (ruleset, rest) = rest.split_once(": ")?;
        let (encoded, rest) = rest.split_once(" of ")?;
        let (total, _) = rest.split_once(' ')?;
        Some((ruleset, encoded.parse().ok()?, total.parse().ok()?))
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
                      Coverage, Ruleset 2024: 1 of 3 in-scope records encoded\n\
                      \x20 encoded  2024:class/test-warrior|tst\n";
        assert_eq!(coverage(output), Some(("2024", 1, 3)));
        assert_eq!(coverage("error: the pack does not load\n"), None);
    }
}
