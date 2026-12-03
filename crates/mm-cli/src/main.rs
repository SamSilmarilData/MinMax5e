//! `mm-cli`: evaluate a Build, solve for the best Builds, or check encodings, from the
//! command line (architecture §11.1).
//!
//! - `mm-cli solve [query.ron] [--level] [--class] [--mode nova|sustained] [--ac] [--hp]
//!   [--adv dis|none|adv] [--resist [on|off]] [--require <id>]… [--forbid <id>]… [--top K]
//!   [--budget <kits>] [--rulings <file.ron>] [--pack-dir <dir>]… [--format text|ron]`: its
//!   defaults are in the `solve` module's doc.
//! - `mm-cli evaluate <build.ron> [--assumptions <file.ron>] [--ac <AC>] [--hp <HP>]
//!   [--nova-rounds <N>] [--mode nova|sustained|both] [--rulings <file.ron>]
//!   [--pack-dir <dir>]… [--format text|ron]`
//! - `mm-cli validate-packs [--pack-dir <dir>]…`
//! - `mm-cli lock [--from <folder>] --tag <tag> --commit <sha> [--repository <owner/repo>]
//!   --out <file>`, `mm-cli fetch [--lock <file>] [--from <folder>]` and `mm-cli import
//!   [--lock <file>] [--rulesets <file>] [--pack-dir <dir>]…`: the Corpus into the cache
//!   and a Rules Pack's records, with the staleness report, as the `corpus` module's doc
//!   describes.
//!
//! `evaluate` starts from the default Assumption Set, whose target is the Encounter
//! Baseline for the Build's level (ADR-0024), or from the `--assumptions` file in its
//! place. `--ac`, `--hp` and `--nova-rounds` then override what either gives. `--mode`
//! picks Nova DPR, Sustained DPR over the Assumption Set's Adventuring Day Model, or
//! both, the default. Every
//! Ruling takes the pack's default unless the `--rulings` file chooses another option;
//! the output lists the Rulings the result read, with their options (ADR-0006), and any
//! Partial encodings it read, each with the unmodelled features the Build has. Each mode
//! prints its Round 1 Turn Plan under the optimal Policy at the target AC, as a tree of
//! roll outcomes, naming what each step passes up.
//!
//! `evaluate` infers the Ruleset from the Build's Content ID prefixes; `validate-packs`
//! checks against the 2024 Ruleset, the only one `mm-cli` knows. The pack is every `.ron`
//! file under each `--pack-dir`: files under a `records/` directory are records, those
//! under a `rulings/` directory declare Rulings, and the rest are encodings. Beside an
//! import of the real Corpus, the load also reads the Ruleset's embedded Encodings
//! (`mm-load`'s module doc); beside synthetic records only, it does not. Load problems are
//! printed as miette diagnostics naming the file and the offending text. The CLI calls
//! the `mm-engine` and `mm-solver` facades directly until the Session protocol arrives
//! (ADR-0051 amendment).

mod corpus;
mod http;
mod solve;

use std::fmt::{self, Write as _};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{fs, io};

use anyhow::{Context, Result, anyhow, bail};
use clap::{Parser, Subcommand, ValueEnum};
use miette::NarratableReportHandler;
use mm_core::effect::PartialRead;
use mm_core::{
    AssumptionSet, Build, EncounterProfile, Ruleset, RulingSet, Source, SourceRole, Sources,
};
use mm_engine::turn::{self, Outcome, Step, TurnState};
use mm_engine::{
    AttackSource, CombatKit, CompileError, Engine, Evaluation, KillOdds, Mode, ModeResult, TurnPlan,
};
use mm_load::Pack;
use mm_rules_2024::Rules2024;

#[derive(Debug, Parser)]
#[command(
    name = "mm-cli",
    about = "Evaluate 5th-edition character Builds exactly."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Evaluate a Build: Nova and Sustained DPR, each with its SD, the least a round deals
    /// and the Reliability Band at every AC from 10 to 25, Time-to-kill and Kill
    /// probability against the target's HP in each encounter, and the Round 1 Turn Plan
    /// under the optimal Policy at the target AC, with the Rulings and any Partial encodings
    /// the result read. The target is the Encounter Baseline for the Build's level unless
    /// `--assumptions`, `--ac` or `--hp` say otherwise.
    Evaluate(EvaluateArgs),
    /// Find the best single-class Builds for a Query: K at its grid point, one per Build
    /// Signature, re-ranked for diversity, each with E, SD, the Reliability Band, the
    /// Rulings and any Partial encodings it read, and its Sidegrades. The Query is the
    /// file, or the defaults, with the flags on top; every flag has a default.
    Solve(solve::SolveArgs),
    /// Load every pack and report problems, then list which in-scope records are
    /// encoded, which have a Partial encoding and which are missing. Fails on any problem
    /// or unencoded record; a Partial encoding passes (ADR-0002).
    ValidatePacks(ValidatePacksArgs),
    /// Write a lock of a release's Corpus files, read from a folder or over HTTP: the
    /// release, and each file's sha256.
    Lock(corpus::LockArgs),
    /// Download the locked Corpus files, or copy them from a folder, into the cache,
    /// checking each against the lock. Files already there and matching are kept.
    Fetch(corpus::FetchArgs),
    /// Import the cached Corpus into the 2024 Rules Pack's records in the cache, list them
    /// by Content ID and upstream key, then report the Stale encodings and the keys added
    /// and removed since the previous lock's import.
    Import(corpus::ImportArgs),
}

#[derive(Debug, clap::Args)]
struct EvaluateArgs {
    /// The Build file (RON).
    build: PathBuf,
    /// An Assumption Set file (RON) to use in place of the defaults; the flags below
    /// override it.
    #[arg(long)]
    assumptions: Option<PathBuf>,
    /// The target's Armor Class; its row is highlighted. Defaults to the Encounter
    /// Baseline's for the Build's level.
    #[arg(long)]
    ac: Option<i32>,
    /// The target's hit points, for Time-to-kill and Kill probability in each encounter,
    /// each against a fresh target. Defaults to the Encounter Baseline's for the Build's
    /// level.
    #[arg(long)]
    hp: Option<NonZeroU32>,
    /// The Nova horizon: rounds 1 to this. 1 gives a single round's DPR, SD and Band.
    /// Defaults to rounds 1–2, as GLOSSARY.md defines Nova DPR.
    #[arg(long)]
    nova_rounds: Option<NonZeroU32>,
    /// Which DPR to evaluate: Nova over the Nova horizon, Sustained over the Adventuring
    /// Day Model (by default 4 encounters of 3 rounds, a short rest after encounter 2, or
    /// the `--assumptions` file's), or both.
    #[arg(long, value_enum, default_value_t = ModeArg::Both)]
    mode: ModeArg,
    /// A Ruling Set file (RON): a map from Ruling id to the option chosen. Rulings it
    /// does not name take the pack's default.
    #[arg(long)]
    rulings: Option<PathBuf>,
    /// A directory of records and encodings to load into the pack. Repeatable.
    #[arg(long = "pack-dir")]
    pack_dirs: Vec<PathBuf>,
    /// The output format.
    #[arg(long, value_enum, default_value_t = Format::Text)]
    format: Format,
    /// Which evaluator computes the numbers: the Tape (the default), or the interpreter,
    /// its reference. For comparing the two.
    #[arg(long, value_enum, default_value_t = EngineArg::Tape, hide = true)]
    engine: EngineArg,
}

#[derive(Debug, clap::Args)]
struct ValidatePacksArgs {
    /// A directory of records and encodings to load into the pack. Repeatable.
    #[arg(long = "pack-dir")]
    pack_dirs: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ModeArg {
    Nova,
    Sustained,
    Both,
}

impl From<ModeArg> for Mode {
    fn from(mode: ModeArg) -> Mode {
        match mode {
            ModeArg::Nova => Mode::Nova,
            ModeArg::Sustained => Mode::Sustained,
            ModeArg::Both => Mode::Both,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum EngineArg {
    Interp,
    Tape,
}

impl From<EngineArg> for Engine {
    fn from(engine: EngineArg) -> Engine {
        match engine {
            EngineArg::Interp => Engine::Interp,
            EngineArg::Tape => Engine::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Ron,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Command::Evaluate(args) => evaluate(&args),
        Command::Solve(args) => solve::solve(&args),
        Command::ValidatePacks(args) => validate_packs::<Rules2024>(&args.pack_dirs),
        Command::Lock(args) => corpus::lock(&args),
        Command::Fetch(args) => corpus::fetch(&args),
        Command::Import(args) => corpus::import(&args),
    };
    match result {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn evaluate(args: &EvaluateArgs) -> Result<String> {
    let text = fs::read_to_string(&args.build)
        .with_context(|| format!("reading {}", args.build.display()))?;
    let build: Build = ron::Options::default()
        .from_str(&text)
        .with_context(|| format!("parsing the Build in {}", args.build.display()))?;
    let ruleset = build.ruleset()?;
    let target = Target::resolve(&build, args)?;
    let rulings = match &args.rulings {
        Some(path) => read_rulings(path)?,
        None => RulingSet::default(),
    };
    let (kit, evaluation) = match ruleset {
        Rules2024::PREFIX => evaluate_in::<Rules2024>(&build, &target.assumptions, &rulings, args)?,
        other => bail!("the Build's Content IDs use Ruleset `{other}`, which mm-cli does not know"),
    };
    match args.format {
        Format::Text => Ok(render_text(&kit, &evaluation, &target)),
        Format::Ron => {
            let mut ron =
                ron::ser::to_string_pretty(&evaluation, ron::ser::PrettyConfig::default())
                    .context("serialising the Evaluation")?;
            ron.push('\n');
            Ok(ron)
        }
    }
}

fn evaluate_in<R: Ruleset>(
    build: &Build,
    assumptions: &AssumptionSet,
    rulings: &RulingSet,
    args: &EvaluateArgs,
) -> Result<(CombatKit, Evaluation)> {
    let pack = load_pack::<R>(&args.pack_dirs)?;
    let kit = match (mm_engine::compile(&pack, build, rulings), &args.rulings) {
        (Err(error @ CompileError::Ruling(_)), Some(path)) => {
            return Err(error)
                .with_context(|| format!("checking the Rulings in {}", path.display()));
        }
        (kit, _) => kit?,
    };
    let evaluation = mm_engine::evaluate(&kit, assumptions, args.mode.into(), args.engine.into());
    Ok((kit, evaluation))
}

/// The Ruling Set in the RON file at `path`.
fn read_rulings(path: &Path) -> Result<RulingSet> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    ron::Options::default()
        .from_str(&text)
        .with_context(|| format!("parsing the Rulings in {}", path.display()))
}

/// The Assumption Set an evaluation runs under, and what each target figure rests on.
struct Target {
    assumptions: AssumptionSet,
    ac_basis: Basis,
    hp_basis: Basis,
}

/// What a target figure rests on, as the text output names it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Basis {
    /// The Encounter Baseline at this CR, the character level.
    Baseline {
        cr: usize,
    },
    File(PathBuf),
    Flag(&'static str),
}

impl Target {
    /// The defaults, or the `--assumptions` file in their place, with the flags on top.
    /// The Encounter Baseline is only consulted for a figure no file or flag gives.
    fn resolve(build: &Build, args: &EvaluateArgs) -> Result<Target> {
        let mut assumptions = match &args.assumptions {
            Some(path) => read_assumptions(path)?,
            None => AssumptionSet::target(build.level(), args.ac, args.hp)
                .context("the Build has no default target; give --ac and --hp")?,
        };
        let unflagged = match &args.assumptions {
            Some(path) => Basis::File(path.clone()),
            None => Basis::Baseline { cr: build.level() },
        };
        let profile = &mut assumptions.encounter_profile;
        let ac_basis = match args.ac {
            Some(ac) => {
                profile.target_ac = ac;
                Basis::Flag("--ac")
            }
            None => unflagged.clone(),
        };
        let hp_basis = match args.hp {
            Some(hp) => {
                profile.target_hp = hp;
                Basis::Flag("--hp")
            }
            None => unflagged,
        };
        if let Some(rounds) = args.nova_rounds {
            assumptions.nova_rounds = rounds;
        }
        Ok(Target {
            assumptions,
            ac_basis,
            hp_basis,
        })
    }

    /// The target line of the text output.
    fn describe(&self) -> String {
        let EncounterProfile {
            target_ac,
            target_hp,
        } = self.assumptions.encounter_profile;
        if self.ac_basis == self.hp_basis {
            format!("Target: AC {target_ac}, {target_hp} HP ({})", self.ac_basis)
        } else {
            format!(
                "Target: AC {target_ac} ({}), {target_hp} HP ({})",
                self.ac_basis, self.hp_basis
            )
        }
    }
}

impl fmt::Display for Basis {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Basis::Baseline { cr } => write!(f, "Encounter Baseline, CR {cr}"),
            Basis::File(path) => write!(f, "{}", path.display()),
            Basis::Flag(flag) => f.write_str(flag),
        }
    }
}

/// The Assumption Set in the RON file at `path`.
fn read_assumptions(path: &Path) -> Result<AssumptionSet> {
    let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    ron::Options::default()
        .from_str(&text)
        .with_context(|| format!("parsing the Assumption Set in {}", path.display()))
}

/// Loads every pack under Ruleset `R` and reports its coverage, Partial encodings apart
/// from complete ones; an error if any record in scope has no encoding.
fn validate_packs<R: Ruleset>(pack_dirs: &[PathBuf]) -> Result<String> {
    let coverage = load_pack::<R>(pack_dirs)?.coverage();
    let mut report = String::new();
    let _ = writeln!(
        report,
        "Coverage, Ruleset {}: {} of {} in-scope records encoded, {} partial, {} missing",
        R::PREFIX,
        coverage.encoded.len(),
        coverage.encoded.len() + coverage.partial.len() + coverage.missing.len(),
        coverage.partial.len(),
        coverage.missing.len()
    );
    for id in &coverage.encoded {
        let _ = writeln!(report, "  encoded  {id}");
    }
    for id in &coverage.partial {
        let _ = writeln!(report, "  partial  {id}");
    }
    for id in &coverage.missing {
        let _ = writeln!(report, "  missing  {id}");
    }
    if coverage.missing.is_empty() {
        Ok(report)
    } else {
        bail!(
            "{} in-scope record(s) have no encoding (ADR-0002)\n{report}",
            coverage.missing.len()
        )
    }
}

/// Every pack directory, loaded under `R`, with the Ruleset's embedded Encodings when they
/// hold a record from a source those encode.
fn load_pack<R: Ruleset>(pack_dirs: &[PathBuf]) -> Result<Pack<R>> {
    let mut sources = Sources { files: Vec::new() };
    for dir in pack_dirs {
        sources = sources.chain(read_pack_dir(dir)?);
    }
    mm_load::load::<R>(&sources).map_err(|error| {
        let mut rendered = String::new();
        NarratableReportHandler::new()
            .render_report(&mut rendered, &error)
            .map_or_else(|_| anyhow!("{error}"), |()| anyhow!("{rendered}"))
    })
}

/// Every `.ron` file under `dir`, in path order.
fn read_pack_dir(dir: &Path) -> Result<Sources> {
    let mut paths = Vec::new();
    collect_ron(dir, &mut paths)
        .with_context(|| format!("reading pack directory {}", dir.display()))?;
    paths.sort();
    let files = paths
        .into_iter()
        .map(|path| {
            let relative = path.strip_prefix(dir).unwrap_or(&path);
            let under = |name: &str| relative.components().any(|c| c.as_os_str() == name);
            let role = if under("records") {
                SourceRole::Records
            } else if under("rulings") {
                SourceRole::Ruling
            } else {
                SourceRole::Encoding
            };
            let text =
                fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
            Ok(Source {
                name: path.display().to_string(),
                role,
                text,
            })
        })
        .collect::<Result<_>>()?;
    Ok(Sources { files })
}

fn collect_ron(dir: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_ron(&path, paths)?;
        } else if path.extension().is_some_and(|e| e == "ron") {
            paths.push(path);
        }
    }
    Ok(())
}

fn render_text(kit: &CombatKit, evaluation: &Evaluation, target: &Target) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", target.describe());
    if let Some(nova) = &evaluation.nova {
        let rounds = match nova.rounds {
            1 => "round 1".to_owned(),
            rounds => format!("rounds 1–{rounds}"),
        };
        render_mode(
            &mut out,
            kit,
            evaluation,
            &format!("Nova DPR, {rounds}"),
            nova,
        );
    }
    if let Some(sustained) = &evaluation.sustained {
        let day = &target.assumptions.adventuring_day;
        let rests: Vec<String> = day
            .short_rests_after()
            .iter()
            .map(ToString::to_string)
            .collect();
        let rests = match rests.as_slice() {
            [] => "no short rest".to_owned(),
            [one] => format!("short rest after encounter {one}"),
            many => format!("short rests after encounters {}", many.join(", ")),
        };
        let title = format!(
            "Sustained DPR, {} encounters × {} rounds ({} rounds), {rests}",
            day.encounters(),
            day.rounds_per_encounter(),
            day.rounds()
        );
        render_mode(&mut out, kit, evaluation, &title, sustained);
    }
    let read: Vec<String> = evaluation
        .rulings
        .chosen
        .iter()
        .map(|(id, option)| format!("{id} = {option}"))
        .collect();
    let read = if read.is_empty() {
        "none".to_owned()
    } else {
        read.join(", ")
    };
    let _ = writeln!(out, "Rulings read: {read}");
    render_partial(&mut out, "", &evaluation.partial);
    let _ = writeln!(out, "ShapeKey {}", evaluation.shape_key);
    let _ = writeln!(out, "ParamsFp {}", evaluation.params_fp);
    out
}

/// The Partial encodings a result read, each with the unmodelled features the Build has,
/// on one line after `indent`; no line when there are none, so a result on complete
/// encodings reads as before.
fn render_partial(out: &mut String, indent: &str, partial: &[PartialRead]) {
    if partial.is_empty() {
        return;
    }
    let read: Vec<String> = (partial.iter())
        .map(|read| format!("{} ({})", read.id, read.unmodelled.join("; ")))
        .collect();
    let _ = writeln!(out, "{indent}Partial encodings read: {}", read.join(", "));
}

/// One mode's table under `title`, then its kill odds and Round 1 Turn Plan at the target
/// AC.
fn render_mode(
    out: &mut String,
    kit: &CombatKit,
    evaluation: &Evaluation,
    title: &str,
    mode: &ModeResult,
) {
    let _ = writeln!(
        out,
        "{title}, target AC {} (marked >)",
        evaluation.target_ac
    );
    let _ = writeln!(
        out,
        "     AC      DPR       SD    Min    p10    p50    p90  Floor"
    );
    for lane in &mode.lanes {
        let mark = if lane.ac == evaluation.target_ac {
            '>'
        } else {
            ' '
        };
        let band = &lane.band;
        let _ = writeln!(
            out,
            "{mark}    {:>2} {:>8.3} {:>8.3} {:>6.1} {:>6.1} {:>6.1} {:>6.1} {:>6.1}",
            lane.ac, lane.dpr, lane.sd, lane.minimum, band.p10, band.p50, band.p90, band.floor
        );
    }
    let ac = evaluation.target_ac;
    if let Some(lane) = mode.lanes.iter().find(|lane| lane.ac == ac) {
        render_kill_odds(out, evaluation, &lane.kill);
    }
    if let Some(plan) = &mode.turn_plan {
        let _ = writeln!(
            out,
            "Round 1 Turn Plan under the optimal Policy, at AC {ac}:"
        );
        render_plan(out, kit, TurnState::start(&kit.shape), plan, 1, None);
    } else {
        let lanes = mode
            .lanes
            .first()
            .zip(mode.lanes.last())
            .map_or_else(String::new, |(first, last)| {
                format!(" (AC {}–{})", first.ac, last.ac)
            });
        let _ = writeln!(
            out,
            "Round 1 Turn Plan: none, AC {ac} is outside the lanes{lanes}"
        );
    }
}

/// Time-to-kill and Kill probability at the target AC, by encounter.
fn render_kill_odds(out: &mut String, evaluation: &Evaluation, kill: &[KillOdds]) {
    let (hp, ac) = (evaluation.target_hp, evaluation.target_ac);
    match kill {
        [kill] => {
            let _ = writeln!(out, "Against {hp} HP at AC {ac}, by round:");
            render_kill(out, kill, "horizon");
        }
        encounters => {
            let _ = writeln!(
                out,
                "Against {hp} HP at AC {ac}, a fresh target each encounter, by round:"
            );
            for (i, kill) in encounters.iter().enumerate() {
                let _ = writeln!(out, "  Encounter {}", i + 1);
                render_kill(out, kill, "encounter");
            }
        }
    }
}

/// One encounter's Time-to-kill and Kill probability by round, then the chance the target
/// survives the `span` (the horizon, or the encounter).
fn render_kill(out: &mut String, kill: &KillOdds, span: &str) {
    let _ = writeln!(out, "  round  Time-to-kill  Kill probability");
    for (i, (first, by_now)) in kill
        .time_to_kill
        .iter()
        .zip(&kill.kill_probability)
        .enumerate()
    {
        let _ = writeln!(
            out,
            "  {:>5} {:>12.2}% {:>16.2}%",
            i + 1,
            first * 100.0,
            by_now * 100.0
        );
    }
    let survives = 1.0 - kill.kill_probability.last().copied().unwrap_or(0.0);
    let _ = writeln!(out, "  survives the {span}: {:.2}%", survives * 100.0);
}

/// `plan` from `state`, one line per roll's outcome, indented `depth` levels: its steps,
/// each with what it declines, after `outcome` if a roll led to it.
fn render_plan(
    out: &mut String,
    kit: &CombatKit,
    state: TurnState,
    plan: &TurnPlan,
    depth: usize,
    outcome: Option<Outcome>,
) {
    let mut state = state;
    let mut words = Vec::new();
    for &step in &plan.steps {
        words.extend(declined(kit, state, step));
        words.push(describe(kit, step));
        state = turn::apply(&kit.shape, state, step).expect("the Policy's plan is legal");
    }
    let lead = outcome.map_or_else(String::new, |outcome| {
        format!("{}: ", outcome_word(outcome))
    });
    let _ = writeln!(out, "{}{lead}{}", "  ".repeat(depth), words.join(", "));
    for branch in &plan.then {
        let after = turn::apply(&kit.shape, state, Step::Roll(branch.outcome))
            .expect("a pending roll accepts every outcome");
        render_plan(
            out,
            kit,
            after,
            &branch.plan,
            depth + 1,
            Some(branch.outcome),
        );
    }
}

/// What taking `step` in `state` passes up: each rider, and each attack a crit offers,
/// that is legal before `step` and not after it. Another slot level of the rider `step`
/// applies is not passed up.
fn declined(kit: &CombatKit, state: TurnState, step: Step) -> Vec<String> {
    let after = turn::apply(&kit.shape, state, step).expect("the Policy's plan is legal");
    let legal_after = turn::legal_steps(&kit.shape, after);
    let mut riders = Vec::new();
    let mut words = Vec::new();
    for other in turn::legal_steps(&kit.shape, state) {
        match other {
            Step::Rider { rider, .. } => {
                let taken = matches!(step, Step::Rider { rider: r, .. } if r == rider);
                let still = legal_after
                    .iter()
                    .any(|s| matches!(s, Step::Rider { rider: r, .. } if *r == rider));
                if !taken && !still && !riders.contains(&rider) {
                    riders.push(rider);
                    words.push(format!("no {}", kit.labels.rider(rider)));
                }
            }
            Step::Attack { row }
                if other != step
                    && kit.shape.rows[usize::from(row)].source
                        == AttackSource::BonusActionAfterCrit
                    && !legal_after.contains(&other) =>
            {
                words.push(format!("no {}", kit.labels.row(row)));
            }
            _ => {}
        }
    }
    words
}

/// `step` in words.
fn describe(kit: &CombatKit, step: Step) -> String {
    match step {
        Step::Attack { row } => kit.labels.row(row),
        Step::Roll(outcome) => format!("the roll is a {}", outcome_word(outcome)),
        Step::Rider { rider, slot: None } => kit.labels.rider(rider),
        Step::Rider {
            rider,
            slot: Some(level),
        } => format!("{} (level-{level} slot)", kit.labels.rider(rider)),
        Step::EndTurn => "end the turn".to_owned(),
    }
}

fn outcome_word(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Miss => "miss",
        Outcome::Hit => "hit",
        Outcome::Crit => "crit",
    }
}
