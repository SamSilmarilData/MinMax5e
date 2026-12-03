//! `cargo xtask capped`: runs a command under a memory ceiling and a time limit, and kills it
//! past either (#176). Real-content Solves once grew to about 100 GB on a 16 GB machine
//! before macOS killed them, taking the machine down with them (#174), so every run of
//! `mm-cli` on real content goes through [`watch`]: `corpus-check`'s S2′ Queries, which #174
//! runs, and any by hand through this subcommand.
//!
//! The memory read is the child's footprint, as macOS's `footprint` tool gives it
//! (`phys_footprint`: resident memory plus what the system compressed, which #174's runs
//! hid 100 GB in), and its resident set from `ps` elsewhere. It is read every
//! [`POLL`], so a child can pass the ceiling by what it allocates in one poll before it
//! is killed.
//!
//! It prints how the command ended, its wall time and the largest footprint seen, to
//! stderr; the command's own output passes through. It fails (exit 1) when the command was
//! stopped or failed.

use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};

use crate::Outcome;

pub const NAME: &str = "capped";

/// How often the child's memory and time are read.
pub const POLL: Duration = Duration::from_millis(100);

/// One gibibyte, the unit the ceiling is given in.
pub const GIB: u64 = 1 << 30;

/// The default ceiling: half the owner's 16 GB machine.
pub const DEFAULT_CEILING_GIB: u64 = 8;

/// The default time limit, which each of `corpus-check`'s S2′ Queries runs under too.
/// ADR-0020 puts a single-class Query at one level in the live class, under a second; ten
/// minutes is far past it.
pub const DEFAULT_LIMIT: Duration = Duration::from_mins(10);

/// How much a child may use: memory in bytes, and wall time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub memory: u64,
    pub time: Duration,
}

/// Why a child was stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    /// Its memory passed the ceiling.
    OverCeiling,
    /// It was still running at the time limit.
    OverTime,
}

/// How a watched child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    Exited(ExitStatus),
    Stopped(Stop),
}

/// A watched run: how it ended, its wall time and the largest memory read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub ended: Ended,
    pub wall: Duration,
    pub peak: u64,
}

/// Whether a child that has run for `elapsed` and uses `memory` bytes is stopped under
/// `limits`, and why. Memory is checked first: a child over both is over the ceiling.
pub fn verdict(elapsed: Duration, memory: u64, limits: Limits) -> Option<Stop> {
    if memory > limits.memory {
        Some(Stop::OverCeiling)
    } else if elapsed >= limits.time {
        Some(Stop::OverTime)
    } else {
        None
    }
}

/// Waits for `child`, killing it as soon as [`verdict`] stops it.
///
/// # Errors
/// If its status or memory cannot be read, or it cannot be killed.
pub fn watch(child: &mut Child, limits: Limits) -> Result<Run> {
    let started = Instant::now();
    let mut peak = 0;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Run {
                ended: Ended::Exited(status),
                wall: started.elapsed(),
                peak,
            });
        }
        // A child that exits between the two reads has no memory to read: 0, and its
        // status is read on the next turn.
        let memory = memory_of(child.id())?.unwrap_or(0);
        peak = peak.max(memory);
        if let Some(stop) = verdict(started.elapsed(), memory, limits) {
            child.kill()?;
            child.wait()?;
            return Ok(Run {
                ended: Ended::Stopped(stop),
                wall: started.elapsed(),
                peak,
            });
        }
        std::thread::sleep(POLL);
    }
}

/// The memory of process `pid` in bytes, `None` if it is gone.
fn memory_of(pid: u32) -> Result<Option<u64>> {
    let pid = pid.to_string();
    if cfg!(target_os = "macos") {
        let output = Command::new("footprint")
            .args(["-f", "bytes", "--noCategories", "-p", &pid])
            .output()
            .context("running footprint")?;
        Ok(footprint_bytes(&String::from_utf8_lossy(&output.stdout)))
    } else {
        let output = Command::new("ps")
            .args(["-o", "rss=", "-p", &pid])
            .output()
            .context("running ps")?;
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(text.trim().parse::<u64>().ok().map(|kib| kib * 1024))
    }
}

/// The `phys_footprint` line of `footprint -f bytes`'s output, in bytes.
fn footprint_bytes(output: &str) -> Option<u64> {
    output.lines().find_map(|line| {
        line.trim()
            .strip_prefix("phys_footprint: ")?
            .strip_suffix(" B")?
            .parse()
            .ok()
    })
}

/// `cargo xtask capped`: runs `program` with `args` under `limits`.
///
/// # Errors
/// If the command cannot be started or watched.
pub fn run(program: &str, args: &[String], limits: Limits) -> Result<Outcome> {
    let mut child = Command::new(program)
        .args(args)
        .spawn()
        .with_context(|| format!("{NAME}: running {program}"))?;
    let run = watch(&mut child, limits)?;
    let ended = match run.ended {
        Ended::Exited(status) => format!("exited, {status}"),
        Ended::Stopped(stop) => said(stop, limits),
    };
    eprintln!(
        "{NAME}: {ended}; wall {:.1} s; largest footprint read {:.2} GiB",
        run.wall.as_secs_f64(),
        gib(run.peak)
    );
    Ok(match run.ended {
        Ended::Exited(status) if status.success() => Outcome::Clean,
        _ => Outcome::Violations,
    })
}

/// `bytes` in GiB, to print to two places.
pub fn gib(bytes: u64) -> f64 {
    #[expect(
        clippy::cast_precision_loss,
        reason = "a footprint in GiB to two places"
    )]
    let gib = bytes as f64 / GIB as f64;
    gib
}

/// How a stopped run is reported.
pub fn said(stop: Stop, limits: Limits) -> String {
    match stop {
        Stop::OverCeiling => format!(
            "stopped: over the memory ceiling ({} GiB)",
            limits.memory / GIB
        ),
        Stop::OverTime => format!("stopped: not finished within {} s", limits.time.as_secs()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits = Limits {
        memory: 8 * GIB,
        time: DEFAULT_LIMIT,
    };

    #[test]
    fn a_child_is_stopped_past_the_ceiling_or_at_the_time_limit_and_the_ceiling_comes_first() {
        let second = Duration::from_secs(1);
        assert_eq!(verdict(second, GIB, LIMITS), None);
        assert_eq!(verdict(second, 8 * GIB, LIMITS), None, "at the ceiling");
        assert_eq!(
            verdict(second, 8 * GIB + 1, LIMITS),
            Some(Stop::OverCeiling)
        );
        assert_eq!(verdict(LIMITS.time, GIB, LIMITS), Some(Stop::OverTime));
        assert_eq!(
            verdict(LIMITS.time, 9 * GIB, LIMITS),
            Some(Stop::OverCeiling)
        );
    }

    #[test]
    fn the_footprint_is_read_from_its_line() {
        let output = "======\n\
                      mm-cli [702]: 64-bit    Footprint: 119014216 B (16384 bytes per page)\n\
                      ======\n\
                      \n\
                      Auxiliary data:\n\
                      \x20   phys_footprint: 119014216 B\n\
                      \x20   phys_footprint_peak: 195314528 B\n";
        assert_eq!(footprint_bytes(output), Some(119_014_216));
        assert_eq!(footprint_bytes("footprint: Unable to find pid\n"), None);
    }

    #[test]
    fn a_short_command_exits_and_a_long_one_is_stopped_at_the_limit() {
        let mut quick = Command::new("true").spawn().expect("true runs");
        let run = watch(&mut quick, LIMITS).expect("watched");
        assert!(matches!(run.ended, Ended::Exited(status) if status.success()));

        let mut slow = Command::new("sleep").arg("60").spawn().expect("sleep runs");
        let limits = Limits {
            time: Duration::from_millis(300),
            ..LIMITS
        };
        let run = watch(&mut slow, limits).expect("watched");
        assert_eq!(run.ended, Ended::Stopped(Stop::OverTime));
        assert!(run.wall < Duration::from_secs(30), "{run:?}");
        assert!(run.peak > 0, "its memory was read: {run:?}");
    }

    #[test]
    fn a_child_over_the_ceiling_is_killed() {
        let mut child = Command::new("sleep").arg("60").spawn().expect("sleep runs");
        let limits = Limits {
            memory: 1,
            ..LIMITS
        };
        let run = watch(&mut child, limits).expect("watched");
        assert_eq!(run.ended, Ended::Stopped(Stop::OverCeiling));
        assert_eq!(
            said(Stop::OverCeiling, LIMITS),
            "stopped: over the memory ceiling (8 GiB)"
        );
    }
}
