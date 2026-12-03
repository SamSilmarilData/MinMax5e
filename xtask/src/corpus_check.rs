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
//! With coverage complete (every in-scope record encoded or partial, and no Stale
//! encoding), it then runs the S2′ Queries ([`QUERIES`], spec #152's story 21) on that
//! pack through `mm-cli solve`, built with `--release` so that the wall time is an
//! optimised build's, and prints each one's work counters and wall time, which name no
//! Content ID ([`work_counters`]); the shown Builds are left out. Each Query runs under
//! [`ceiling::watch`] (#176): one whose memory passes the ceiling
//! ([`ceiling::DEFAULT_CEILING_GIB`] GiB unless `--ceiling-gib` says otherwise), or still
//! running after [`ceiling::DEFAULT_LIMIT`], is killed and said to be, which is a reading
//! too, and the next Query runs. Each Query's line ends with the largest footprint the
//! guard read ([`report`]).
//!
//! It fails (exit 1) while any in-scope record has no encoding or one is stale, and errors
//! (exit 2) if a step fails. Not a guard CI runs: CI never fetches the Corpus,
//! and this posts no commit status. xtask depends on no workspace crate, so each step is
//! `mm-cli` through `cargo run` ([`crate::bump::mm_cli`]), but the Queries, which run the
//! release build's binary, so that the guard watches `mm-cli` itself.

use std::ffi::OsString;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use anyhow::{Context as _, Result, anyhow, bail};

use crate::Outcome;
use crate::bump::{LOCK_FILE, mm_cli};
use crate::ceiling::{self, Limits};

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

/// The line of `mm-cli import`'s output that counts the Stale encodings.
const STALE: &str = "Stale encodings: ";

/// The S2′ Queries, each a level and a `--mode`: any class in scope, point buy, and the
/// Encounter Baseline's target at the level, as `mm-cli solve` defaults to.
pub const QUERIES: [(u8, Mode); 4] = [
    (5, Mode::Nova),
    (5, Mode::Sustained),
    (8, Mode::Nova),
    (8, Mode::Sustained),
];

/// A value of `mm-cli solve`'s `--mode`, as the S2′ Queries use it.
#[derive(Clone, Copy, Debug)]
pub enum Mode {
    /// Ranks by Nova DPR (GLOSSARY.md).
    Nova,
    /// Ranks by Sustained DPR (GLOSSARY.md).
    Sustained,
}

impl Mode {
    /// The value `mm-cli solve --mode` takes, which [`run`] also prints.
    const fn arg(self) -> &'static str {
        match self {
            Self::Nova => "nova",
            Self::Sustained => "sustained",
        }
    }
}

/// The heading of `mm-cli solve`'s work counters, the first line [`work_counters`] keeps.
const COUNTERS: &str = "S2′ counters";

/// The line after the counters that gives the wall time, the last [`work_counters`] keeps.
const WALL_CLOCK: &str = "Wall-clock: ";

/// `cargo xtask corpus-check`, each S2′ Query killed past `ceiling` bytes of memory.
pub fn run(root: &Path, ceiling: u64) -> Result<Outcome> {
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
    let counts = import_counts(&imported);
    print!("{counts}");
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
    if missing > 0 || !output.status.success() || stale(&counts) != Some(0) {
        println!("S2′ Queries: not run while a record is missing or stale");
        return Ok(Outcome::Violations);
    }
    let solver = release_mm_cli(root)?;
    let limits = Limits {
        memory: ceiling,
        time: ceiling::DEFAULT_LIMIT,
    };
    for (level, mode) in QUERIES {
        println!(
            "S2′ Query: level {level}, {}, any class in scope, point buy",
            mode.arg()
        );
        let mut solve = Command::new(&solver);
        solve
            .arg("solve")
            .args(query_args(level, mode))
            .arg("--pack-dir")
            .arg(&pack);
        print!("{}", report(&within(&mut solve, limits)?, limits)?);
    }
    Ok(Outcome::Clean)
}

/// What [`run`] prints for a Query that ran as `watched`: its work counters, or the
/// guard's stop and when, then the largest footprint read.
fn report(watched: &Watched, limits: Limits) -> Result<String> {
    let run = watched.run;
    let ended = match run.ended {
        ceiling::Ended::Exited(_) => work_counters(&watched.output)
            .with_context(|| format!("{NAME}: mm-cli solve printed no work counters"))?,
        ceiling::Ended::Stopped(stop) => format!(
            "    {} after {:.1} s\n",
            ceiling::said(stop, limits),
            run.wall.as_secs_f64()
        ),
    };
    Ok(format!(
        "{ended}    largest footprint read {:.2} GiB\n",
        ceiling::gib(run.peak)
    ))
}

/// The path of `mm-cli`'s binary, built with `--release`.
fn release_mm_cli(root: &Path) -> Result<PathBuf> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| OsString::from("cargo"));
    let status = Command::new(cargo)
        .args(["build", "--quiet", "--release", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .args(["--package", "mm-cli"])
        .status()
        .with_context(|| format!("{NAME}: building mm-cli"))?;
    if !status.success() {
        bail!("{NAME}: building mm-cli failed; cargo's error is above");
    }
    let binary = format!("mm-cli{}", std::env::consts::EXE_SUFFIX);
    Ok(crate::xhash::target_dir(root)?.join("release").join(binary))
}

/// A command [`within`] ran: the guard's reading of the run, which never ends in a
/// failed exit, and what it printed.
#[derive(Debug)]
struct Watched {
    run: ceiling::Run,
    output: String,
}

/// Runs `command` under `limits`, through [`ceiling::watch`]; an error, after its own on
/// stderr, if it fails.
fn within(command: &mut Command, limits: Limits) -> Result<Watched> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .with_context(|| format!("{NAME}: running {command:?}"))?;
    let mut stdout = child.stdout.take().context("a piped stdout")?;
    // Read as it is written, so a full pipe never stalls the child.
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        stdout.read_to_string(&mut text).map(|_| text)
    });
    let run = ceiling::watch(&mut child, limits)?;
    // The pipe closes when the child ends, however it ended.
    let text =
        (reader.join()).map_err(|_| anyhow!("{NAME}: reading {command:?}'s output panicked"))??;
    if let ceiling::Ended::Exited(status) = run.ended
        && !status.success()
    {
        bail!("{NAME}: {command:?} failed; its error is above");
    }
    Ok(Watched { run, output: text })
}

/// `mm-cli solve`'s arguments for the S2′ Query at `level` in `mode`.
fn query_args(level: u8, mode: Mode) -> Vec<String> {
    let level = level.to_string();
    [
        "--level",
        &level,
        "--mode",
        mode.arg(),
        "--base-arrays",
        "point-buy",
    ]
    .map(str::to_owned)
    .to_vec()
}

/// The Stale encodings `mm-cli import` counted, read from its output.
fn stale(output: &str) -> Option<usize> {
    (output.lines())
        .find_map(|line| line.strip_prefix(STALE))
        .and_then(|count| count.parse().ok())
}

/// `mm-cli solve`'s work counters: its lines from their heading to the wall time, both
/// included, each of them counts only.
pub fn work_counters(output: &str) -> Option<String> {
    let mut lines = output
        .lines()
        .skip_while(|line| !line.starts_with(COUNTERS));
    let mut counters = String::new();
    loop {
        let line = lines.next()?;
        counters.push_str(line);
        counters.push('\n');
        if line.starts_with(WALL_CLOCK) {
            return Some(counters);
        }
    }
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
    use std::process::ExitStatus;
    use std::time::Duration;

    use crate::ceiling::Stop;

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
        assert_eq!(stale(output), Some(1));
        assert_eq!(stale("Pack: /cache\n"), None);
    }

    #[test]
    fn the_work_counters_are_the_lines_from_their_heading_to_the_wall_clock() {
        let output = "#1  E 9.000  SD 1.000  p10 7.0  p50 9.0  p90 11.0  Floor 2.0\n\
                      \x20   class      2024:class/test-warrior|tst\n\
                      Optimality: proven\n\
                      S2′ counters for the Partition (Inline executor):\n\
                      \x20   lattice    4 distinct kits, 2 Kit Shapes, 0 origin-and-feats rows the skyline dropped\n\
                      \x20   exact      1 finalists\n\
                      Wall-clock: 1.0 ms (advisory: timings vary by machine and run)\n\
                      QueryFp 0123456789abcdef\n";
        assert_eq!(
            work_counters(output),
            Some(
                "S2′ counters for the Partition (Inline executor):\n\
                 \x20   lattice    4 distinct kits, 2 Kit Shapes, 0 origin-and-feats rows the skyline dropped\n\
                 \x20   exact      1 finalists\n\
                 Wall-clock: 1.0 ms (advisory: timings vary by machine and run)\n"
                    .to_owned()
            )
        );
        assert_eq!(work_counters("Optimality: proven\n"), None);
    }

    const LIMITS: Limits = Limits {
        memory: 8 * ceiling::GIB,
        time: Duration::from_secs(60),
    };

    #[test]
    fn a_command_over_the_ceiling_or_still_running_at_the_limit_is_stopped() {
        let mut echo = Command::new("echo");
        echo.arg("done");
        let done = within(&mut echo, LIMITS).expect("echo runs");
        assert!(
            matches!(done.run.ended, ceiling::Ended::Exited(status) if status.success()),
            "{done:?}"
        );
        assert_eq!(done.output, "done\n");

        let mut sleep = Command::new("sleep");
        sleep.arg("60");
        let limits = Limits {
            time: Duration::from_millis(100),
            ..LIMITS
        };
        let stopped = within(&mut sleep, limits).expect("sleep runs");
        assert_eq!(stopped.run.ended, ceiling::Ended::Stopped(Stop::OverTime));
        assert!(stopped.run.wall < Duration::from_secs(30), "{stopped:?}");

        let mut sleep = Command::new("sleep");
        sleep.arg("60");
        let limits = Limits {
            memory: 1,
            ..LIMITS
        };
        let stopped = within(&mut sleep, limits).expect("sleep runs");
        assert_eq!(
            stopped.run.ended,
            ceiling::Ended::Stopped(Stop::OverCeiling)
        );
        assert!(stopped.run.peak > 1, "its footprint was read: {stopped:?}");

        let mut fails = Command::new("false");
        assert!(within(&mut fails, LIMITS).is_err());
    }

    #[test]
    fn a_query_is_reported_by_its_counters_or_its_stop_then_its_footprint() {
        let counters = "S2′ counters for the Partition (Inline executor):\n\
                        Wall-clock: 1.0 ms (advisory: timings vary by machine and run)\n";
        let finished = Watched {
            run: ceiling::Run {
                ended: ceiling::Ended::Exited(ExitStatus::default()),
                wall: Duration::from_millis(5),
                peak: ceiling::GIB / 4,
            },
            output: format!("Optimality: proven\n{counters}QueryFp 01\n"),
        };
        assert_eq!(
            report(&finished, LIMITS).expect("it has counters"),
            format!("{counters}    largest footprint read 0.25 GiB\n")
        );
        let stopped = Watched {
            run: ceiling::Run {
                ended: ceiling::Ended::Stopped(Stop::OverCeiling),
                wall: Duration::from_millis(12_340),
                peak: 9 * ceiling::GIB,
            },
            output: String::new(),
        };
        assert_eq!(
            report(&stopped, LIMITS).expect("a stop needs no counters"),
            "    stopped: over the memory ceiling (8 GiB) after 12.3 s\n\
             \x20   largest footprint read 9.00 GiB\n"
        );
        let silent = Watched {
            output: "Optimality: proven\n".to_owned(),
            ..finished
        };
        assert!(report(&silent, LIMITS).is_err());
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
        assert_eq!(stale(&counts), Some(0), "{counts}");
        assert!(
            imported.contains("|TSTL|TSTL\n"),
            "a candidate is listed: {imported}"
        );

        let encodings = corpus.join("v1-encodings");
        let pack_dirs = [
            "--pack-dir",
            pack.to_str().expect("a UTF-8 path"),
            "--pack-dir",
            encodings.to_str().expect("a UTF-8 path"),
        ];
        let validated = mm_cli_in(&dir, &[&["validate-packs"][..], &pack_dirs].concat());
        let (level, mode) = QUERIES[0];
        let query = query_args(level, mode);
        let query = query.iter().map(String::as_str);
        let solve: Vec<&str> = ["solve"]
            .into_iter()
            .chain(query)
            .chain(pack_dirs)
            .collect();
        let solved = mm_cli_in(&dir, &solve);
        let _ = std::fs::remove_dir_all(&dir);
        let counters = work_counters(&solved).expect("solve prints its counters");
        assert!(counters.contains("distinct kits"), "{counters}");
        assert!(counters.contains("Wall-clock"), "{counters}");
        assert!(!counters.contains('|'), "no Content ID: {counters}");
        let covered = Covered {
            ruleset: "2024",
            encoded: 28,
            partial: 0,
            total: 28,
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
