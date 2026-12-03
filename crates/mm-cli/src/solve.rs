//! `mm-cli solve`: find the best single-class Builds for a Query (spec #89, S1, #99).
//!
//! The Query is the `query.ron` file if one is given, or else the defaults below; each
//! flag then overrides what either gives. Every flag has a default:
//!
//! - `--level`: 1, and 1 to 20 if given;
//! - `--class`: any class in the pack;
//! - `--mode`: `sustained`;
//! - `--ac` and `--hp`: the Encounter Baseline's at CR = the level (ADR-0024);
//! - `--adv`: `none`; `--resist`: `off` (`--resist` alone means `on`);
//! - `--require` and `--forbid`: none; given, they replace the file's lists;
//! - `--base-arrays`: the file's, or else point buy;
//! - the Adventuring Day Model and the Nova horizon: the defaults `evaluate` uses;
//! - `--top`: 3; `--budget`: none, so the Solve is exhaustive; `--rulings`: every Ruling
//!   at the pack's default;
//! - `--lens`: `expected`; `--lens robust` needs `--ac-range A-B`, the ACs it takes the
//!   regret over, which no other Lens reads.
//!
//! The shown Builds are the Lens's ranking re-ranked for diversity (ADR-0018): the best of
//! each Build Signature, chosen by Maximal Marginal Relevance (`mm_solver`'s `diversity`
//! module). Each is its kit's canonical Build (lowest Content IDs), with its exact SD and
//! Reliability Band, its E row across AC 10–25 at the Query's horizon, advantage state and
//! resistance, its DPR-neutral alternatives (per factor, the other values that give the
//! same kit, each origin by what it changes), and its Sidegrades: the Builds of its
//! signature within a tenth of it. It names the Partial encodings it read, if any, each
//! with the unmodelled features it has, in the text and in `Exact`'s `partial`. A Build
//! shown below the Quality floor, only to fill the list, says so with its relevance. The
//! last lines say whether the top K by E are proven optimal, or, if `--budget` cut the
//! Solve short, the Optimality gap; then the S2′ counters ([`mm_solver::Counters`]), with
//! the Base arrays generated and left after the K-skyband and the bound slack at the
//! Query's grid point, and the wall-clock time, which is advisory: no test reads it, and
//! `--format ron` leaves it out (ADR-0050). `--format ron` prints the result, then the
//! counters as its last field, `counters`.
//!
//! Without a file, the target comes from the Encounter Baseline at the level, after
//! `--level` is applied; with one, from the file. `solve` loads the 2024 Ruleset, as
//! `evaluate` does, and runs [`mm_solver::solve`] on the `Inline` executor.
//!
//! The solver refuses a Query that names Content the pack lacks, requires an ID it forbids,
//! or has no legal Build ([`mm_solver::plan`]). The embedded 2024 pack has no class until
//! build-order step 6, so a Solve needs `--pack-dir` to add one, and the error says so.

use std::fmt::Write as _;
use std::num::{NonZeroU32, NonZeroUsize};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use clap::ValueEnum;
use mm_core::query::Mode;
use mm_core::{
    Ability, AbilityScores, AdvantageState, AssumptionSet, BaseArrays, ContentId, EncounterProfile,
    Level, Query, Resistance, RulingSet,
};
use mm_rules_2024::Rules2024;
use mm_solver::lattice::{Alternatives, OriginAndFeats, OriginChange};
use mm_solver::{
    Counters, Exact, Lens, NoBuildReason, Optimality, Options, QUALITY_FLOOR, Ranked, SolveError,
    SolveResult,
};
use serde::Serialize;

use crate::{Format, load_pack, read_rulings, render_partial};

#[derive(Debug, clap::Args)]
pub struct SolveArgs {
    /// A Query file (RON); the flags below override it.
    query: Option<PathBuf>,
    /// The character level of every Build, 1 to 20. Defaults to 1.
    #[arg(long)]
    level: Option<Level>,
    /// The one class every Build takes, by Content ID. Defaults to any class in the pack.
    #[arg(long, value_parser = ContentId::parse)]
    class: Option<ContentId>,
    /// The DPR to rank by: Nova over the Nova horizon, or Sustained over the Adventuring
    /// Day Model. Defaults to Sustained.
    #[arg(long, value_enum)]
    mode: Option<ModeArg>,
    /// The target's Armor Class. Defaults to the Encounter Baseline's for the level.
    #[arg(long)]
    ac: Option<i32>,
    /// The target's hit points. Defaults to the Encounter Baseline's for the level.
    #[arg(long)]
    hp: Option<NonZeroU32>,
    /// Whether attack rolls have disadvantage, advantage or neither. Defaults to none.
    #[arg(long, value_enum)]
    adv: Option<AdvArg>,
    /// Whether the target resists the damage dealt. Defaults to off.
    #[arg(long, value_enum, num_args = 0..=1, default_missing_value = "on")]
    resist: Option<ResistArg>,
    /// A Content ID every Build must name. Repeatable; replaces the file's list.
    #[arg(long, value_parser = ContentId::parse)]
    require: Vec<ContentId>,
    /// A Content ID no Build may name. Repeatable; replaces the file's list.
    #[arg(long, value_parser = ContentId::parse)]
    forbid: Vec<ContentId>,
    /// How the Base arrays are made: every array 27-point buy allows, or every placement
    /// of the standard array. Replaces the file's. Defaults to point buy; other arrays are
    /// given in a Query file.
    #[arg(long, value_enum)]
    base_arrays: Option<BaseArraysArg>,
    /// How many Builds to show.
    #[arg(long, default_value_t = Options::default().top)]
    top: NonZeroUsize,
    /// How to rank the Candidate pool: by E, or by the smallest worst shortfall from the
    /// best E over `--ac-range`.
    #[arg(long, value_enum, default_value_t = LensArg::Expected)]
    lens: LensArg,
    /// The ACs the Robust Lens ranks over, as A-B (for example 14-20).
    #[arg(long, value_parser = parse_ac_range)]
    ac_range: Option<RangeInclusive<i32>>,
    /// The most kits to screen, those with the highest bounds. Without it the Solve is
    /// exhaustive and proven optimal; with it, it reports its Optimality gap.
    #[arg(long)]
    budget: Option<NonZeroUsize>,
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
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ModeArg {
    Nova,
    Sustained,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum AdvArg {
    Dis,
    None,
    Adv,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum BaseArraysArg {
    PointBuy,
    StandardArray,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum LensArg {
    Expected,
    Robust,
}

/// `A-B` as the ACs from A to B.
fn parse_ac_range(text: &str) -> Result<RangeInclusive<i32>> {
    let (from, to) = text
        .split_once('-')
        .context("an AC range is written A-B, for example 14-20")?;
    let ac = |part: &str| {
        part.trim()
            .parse::<i32>()
            .with_context(|| format!("{part:?} is not an AC"))
    };
    Ok(ac(from)?..=ac(to)?)
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum ResistArg {
    Off,
    On,
}

/// The level a Query without a file or `--level` asks for.
const DEFAULT_LEVEL: Level = Level::MIN;

pub fn solve(args: &SolveArgs) -> Result<String> {
    let query = resolve(args)?;
    let lens = match (args.lens, &args.ac_range) {
        (LensArg::Expected, None) => Lens::Expected,
        (LensArg::Robust, Some(acs)) => Lens::Robust { acs: acs.clone() },
        (LensArg::Robust, None) => bail!("--lens robust needs --ac-range A-B"),
        (LensArg::Expected, Some(_)) => bail!("--ac-range is read only by --lens robust"),
    };
    let options = Options {
        top: args.top,
        lens,
        budget: args.budget,
        rulings: match &args.rulings {
            Some(path) => read_rulings(path)?,
            None => RulingSet::default(),
        },
        ..Options::default()
    };
    let pack = load_pack::<Rules2024>(&args.pack_dirs)?;
    let started = Instant::now();
    let (result, counters) = match mm_solver::solve_with_counters(&pack, &query, &options) {
        Err(
            error @ SolveError::NoBuild {
                reason: NoBuildReason::NoClass,
            },
        ) => bail!(
            "solving the Query: {error}; --pack-dir adds a directory of records and encodings \
             with one"
        ),
        solved => solved.context("solving the Query")?,
    };
    let elapsed = started.elapsed();
    match args.format {
        Format::Text => Ok(render_text(
            &query,
            &options.lens,
            &result,
            &counters,
            elapsed,
        )),
        Format::Ron => {
            // Exhaustive, so a field `SolveResult` gains fails to compile until it is
            // printed here or skipped as the pool is.
            let SolveResult {
                ranked,
                optimality,
                pool: _,
            } = &result;
            let printed = Printed {
                ranked,
                optimality: *optimality,
                counters: &counters,
            };
            let mut ron = ron::ser::to_string_pretty(&printed, ron::ser::PrettyConfig::default())
                .context("serialising the Solve's result")?;
            ron.push('\n');
            Ok(ron)
        }
    }
}

/// What `--format ron` prints: the [`SolveResult`]'s fields but for the pool, in its order,
/// and then the S2′ counters, last, so a test can snapshot each apart.
#[derive(Serialize)]
struct Printed<'a> {
    ranked: &'a [Ranked],
    optimality: Optimality,
    counters: &'a Counters,
}

/// The Query file, or the defaults, with the flags on top.
fn resolve(args: &SolveArgs) -> Result<Query> {
    let mut query = match &args.query {
        Some(path) => read_query(path)?,
        None => defaults(args.level.unwrap_or(DEFAULT_LEVEL), args.ac, args.hp),
    };
    if let Some(level) = args.level {
        query.level = level;
    }
    if let Some(class) = &args.class {
        query.class = Some(class.clone());
    }
    if let Some(mode) = args.mode {
        query.mode = match mode {
            ModeArg::Nova => Mode::Nova,
            ModeArg::Sustained => Mode::Sustained,
        };
    }
    let profile = &mut query.assumptions.encounter_profile;
    if let Some(ac) = args.ac {
        profile.target_ac = ac;
    }
    if let Some(hp) = args.hp {
        profile.target_hp = hp;
    }
    if let Some(adv) = args.adv {
        query.advantage = match adv {
            AdvArg::Dis => AdvantageState::Disadvantage,
            AdvArg::None => AdvantageState::Normal,
            AdvArg::Adv => AdvantageState::Advantage,
        };
    }
    if let Some(resist) = args.resist {
        query.resistance = match resist {
            ResistArg::Off => Resistance::Off,
            ResistArg::On => Resistance::On,
        };
    }
    if !args.require.is_empty() {
        query.require.clone_from(&args.require);
    }
    if !args.forbid.is_empty() {
        query.forbid.clone_from(&args.forbid);
    }
    if let Some(arrays) = args.base_arrays {
        query.base_arrays = match arrays {
            BaseArraysArg::PointBuy => BaseArrays::PointBuy,
            BaseArraysArg::StandardArray => BaseArrays::StandardArray,
        };
    }
    Ok(query)
}

/// The Query in the RON file at `path`.
fn read_query(path: &Path) -> Result<Query> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    ron::Options::default()
        .from_str(&text)
        .with_context(|| format!("parsing the Query in {}", path.display()))
}

/// The Query with no file: the defaults at `level`, against the Encounter Baseline unless
/// both `ac` and `hp` are given.
fn defaults(level: Level, ac: Option<i32>, hp: Option<NonZeroU32>) -> Query {
    let Ok(assumptions) = AssumptionSet::target(level, ac, hp);
    Query {
        level,
        class: None,
        require: Vec::new(),
        forbid: Vec::new(),
        base_arrays: BaseArrays::PointBuy,
        mode: Mode::Sustained,
        assumptions,
        advantage: AdvantageState::Normal,
        resistance: Resistance::Off,
    }
}

fn render_text(
    query: &Query,
    lens: &Lens,
    result: &SolveResult,
    counters: &Counters,
    elapsed: Duration,
) -> String {
    let mut out = String::new();
    let class = query
        .class
        .as_ref()
        .map_or_else(|| "any class".to_owned(), ToString::to_string);
    let mode = match query.mode {
        Mode::Nova => "Nova DPR",
        Mode::Sustained => "Sustained DPR",
    };
    let EncounterProfile {
        target_ac,
        target_hp,
    } = query.assumptions.encounter_profile;
    let _ = writeln!(
        out,
        "Solve: level {}, {class}, single-class Builds only, ranked by {mode}",
        query.level
    );
    let _ = writeln!(
        out,
        "Grid point: AC {target_ac}, {target_hp} HP, {}, {}",
        match query.advantage {
            AdvantageState::Disadvantage => "disadvantage",
            AdvantageState::Normal => "no advantage",
            AdvantageState::Advantage => "advantage",
        },
        match query.resistance {
            Resistance::Off => "no resistance",
            Resistance::On => "resistance",
        }
    );
    let pool = &result.pool;
    let _ = writeln!(
        out,
        "Branch-and-bound over the kit lattice (projected join, tape-free bounds) fills the \
         Candidate pool: {} Candidates, the top {} at each of {} grid points",
        pool.candidates().len(),
        pool.size(),
        pool.grid().len()
    );
    let lens = match lens {
        Lens::Expected => "the Expected Lens (E)".to_owned(),
        Lens::Robust { acs } => format!(
            "the Robust Lens (minimax regret over AC {}–{})",
            acs.start(),
            acs.end()
        ),
    };
    let _ = writeln!(
        out,
        "Top {} by {lens}, one per Build Signature, re-ranked for diversity:",
        result.ranked.len()
    );
    for (i, ranked) in result.ranked.iter().enumerate() {
        render_ranked(&mut out, i + 1, ranked);
    }
    let _ = match result.optimality {
        Optimality::Proven => writeln!(out, "Optimality: proven optimal"),
        // Rounded up to the tenth of a percent shown, so the gap is never understated.
        Optimality::BestFound { gap } if gap.is_finite() => writeln!(
            out,
            "Optimality: best found, gap ≤ {:.1}%",
            (gap * 1000.0).ceil() / 10.0
        ),
        Optimality::BestFound { .. } => writeln!(out, "Optimality: best found, gap unbounded"),
    };
    render_counters(&mut out, counters);
    let _ = writeln!(
        out,
        "Wall-clock: {:.1} ms (advisory: timings vary by machine and run)",
        elapsed.as_secs_f64() * 1000.0
    );
    let _ = writeln!(out, "QueryFp {}", query.fp());
    out
}

/// The S2′ counters, one line a kind.
fn render_counters(out: &mut String, counters: &Counters) {
    let Counters {
        lattice,
        work,
        pool,
        capacity,
    } = counters;
    let _ = writeln!(out, "S2′ counters for the Partition (Inline executor):");
    let _ = writeln!(
        out,
        "    lattice    {} distinct kits, {} Kit Shapes, {} origin-and-feats rows the skyline \
         dropped",
        lattice.kits, lattice.shapes, lattice.dropped
    );
    let _ = writeln!(
        out,
        "    arrays     {} Base arrays generated, {} left after the K-skyband",
        lattice.arrays_generated, lattice.arrays_left
    );
    let ratio = counters
        .prune_ratio()
        .map_or_else(|| "no kits".to_owned(), |r| format!("{:.1}%", r * 100.0));
    let _ = writeln!(
        out,
        "    screened   {} of {} kits (prune ratio {ratio}), pruned {}, unexplored {}",
        work.screened, lattice.kits, work.pruned, work.unexplored
    );
    let _ = if work.screened == 0 {
        writeln!(out, "    slack      none: no kit screened")
    } else {
        writeln!(
            out,
            "    slack      at the Query's grid point, least {:.3}, largest {:.3}",
            work.slack.least, work.slack.most
        )
    };
    let _ = writeln!(out, "    Tape       {} nodes × Lanes read", work.node_lanes);
    let _ = writeln!(
        out,
        "    pool       {pool} Candidates of at most {capacity}"
    );
    let _ = writeln!(out, "    exact      {} finalists", work.exact);
}

/// One shown Build: its figures, its choices, the Rulings it read and the Partial encodings
/// its exact tier names.
fn render_ranked(out: &mut String, rank: usize, ranked: &Ranked) {
    let _ = match &ranked.exact {
        Some(Exact { sd, band, .. }) => writeln!(
            out,
            "#{rank}  E {:.3}  SD {sd:.3}  p10 {:.1}  p50 {:.1}  p90 {:.1}  Floor {:.1}",
            ranked.dpr, band.p10, band.p50, band.p90, band.floor
        ),
        None => writeln!(out, "#{rank}  E {:.3}  (not evaluated exactly)", ranked.dpr),
    };
    if ranked.relevance < QUALITY_FLOOR {
        let _ = writeln!(
            out,
            "    relevance  {:.1}% of #1, below the {:.0}% Quality floor: shown to fill the list",
            ranked.relevance * 100.0,
            QUALITY_FLOOR * 100.0
        );
    }
    if let Some(regret) = ranked.regret {
        let _ = writeln!(out, "    regret     {regret:.3}");
    }
    let row: Vec<String> = ranked.by_ac.iter().map(|e| format!("{e:.2}")).collect();
    let _ = writeln!(out, "    E by AC    10–25: {}", row.join(" "));
    let build = &ranked.entry.canonical;
    let class = build
        .levels
        .first()
        .map_or_else(String::new, ToString::to_string);
    let mut class = format!("{class} {}", build.level());
    for subclass in &build.subclasses {
        let _ = write!(class, ", {subclass}");
    }
    let _ = writeln!(out, "    class      {class}");
    let _ = writeln!(out, "    species    {}", build.species);
    let _ = writeln!(
        out,
        "    background {} with {}",
        build.background, build.origin_feat
    );
    let _ = writeln!(out, "    abilities  {}", scores_text(&build.abilities));
    let feats: Vec<String> = build.feats.iter().map(ToString::to_string).collect();
    let feats = if feats.is_empty() {
        "none".to_owned()
    } else {
        feats.join(", ")
    };
    let _ = writeln!(out, "    feats      {feats}");
    let _ = writeln!(out, "    weapon     {}", build.loadout.main_hand);
    render_alternatives(out, ranked);
    render_sidegrades(out, ranked);
    let read: Vec<String> = (ranked.exact.iter())
        .flat_map(|exact| &exact.rulings.chosen)
        .map(|(id, option)| format!("{id} = {option}"))
        .collect();
    let read = if read.is_empty() {
        "none".to_owned()
    } else {
        read.join(", ")
    };
    let _ = writeln!(out, "    Rulings read: {read}");
    if let Some(exact) = &ranked.exact {
        render_partial(out, "    ", &exact.partial);
    }
}

/// The other values of each factor that give `ranked`'s kit, each origin as its difference
/// from the shown Build, as [`Entry::alternatives_within`] gives them, at most
/// [`ORIGINS_LISTED`] origins and a line saying when there are more; the RON format holds
/// the rows themselves.
///
/// [`Entry::alternatives_within`]: mm_solver::lattice::Entry::alternatives_within
fn render_alternatives(out: &mut String, ranked: &Ranked) {
    let Alternatives {
        class_picks,
        species,
        origins,
        weapons,
        more_origins,
    } = ranked.entry.alternatives_within(ORIGINS_LISTED);
    let class_picks = class_picks.into_iter().map(|pick| {
        let mut text = pick.class.to_string();
        for subclass in &pick.subclasses {
            let _ = write!(text, ", {subclass}");
        }
        ("class", text)
    });
    let lines: Vec<(&str, String)> = class_picks
        .chain(species.iter().map(|s| ("species", s.to_string())))
        .chain(origins.iter().map(|o| ("origin", origin_change_text(o))))
        .chain(weapons.iter().map(|w| ("weapon", w.to_string())))
        .collect();
    if lines.is_empty() && !more_origins {
        let _ = writeln!(out, "    DPR-neutral alternatives: none");
        return;
    }
    let _ = writeln!(out, "    DPR-neutral alternatives:");
    for (factor, value) in lines {
        let _ = writeln!(out, "      {factor:<8} {value}");
    }
    if more_origins {
        let _ = writeln!(out, "      origin   more than {ORIGINS_LISTED}, not listed");
    }
}

/// The most origins a shown Build lists as DPR-neutral alternatives: on real content one
/// factor class can hold billions (#176). The number is a choice, not a measure: about a
/// terminal screen of lines per Build, and more than any fixture Query's Build has, so the
/// goldens list every origin. #176's owner ruling keeps it until the GUI.
const ORIGINS_LISTED: usize = 32;

/// An origin's difference from the shown Build on one line: its background, its scores,
/// then each feat taken for one replaced, by their paths.
fn origin_change_text(change: &OriginChange) -> String {
    let mut parts = Vec::new();
    if let Some(background) = &change.background {
        parts.push(format!("background {}", background.path()));
    }
    if !change.scores.is_empty() {
        let scores: Vec<String> = (change.scores.iter())
            .map(|(ability, score)| format!("{} {score}", ability.abbreviation()))
            .collect();
        parts.push(scores.join(" "));
    }
    let (taken, replaced) = (&change.taken, &change.replaced);
    let mut feats: Vec<String> = (taken.iter().zip(replaced))
        .map(|(feat, old)| format!("{} for {}", feat.path(), old.path()))
        .collect();
    feats.extend((taken.iter().skip(replaced.len())).map(|feat| format!("{} added", feat.path())));
    feats.extend((replaced.iter().skip(taken.len())).map(|old| format!("no {}", old.path())));
    if !feats.is_empty() {
        parts.push(feats.join(", "));
    }
    parts.join("; ")
}

/// Ability scores on one line, Str to Cha: `Str 15 Dex 14 …`.
fn scores_text(scores: &AbilityScores) -> String {
    let scores: Vec<String> = (Ability::ALL.into_iter())
        .map(|ability| format!("{} {}", ability.abbreviation(), scores.get(ability)))
        .collect();
    scores.join(" ")
}

/// The Builds collapsed under `ranked` as its Sidegrades, each by its E and the choices
/// it makes differently.
fn render_sidegrades(out: &mut String, ranked: &Ranked) {
    if ranked.sidegrades.is_empty() {
        let _ = writeln!(out, "    Sidegrades: none");
        return;
    }
    let _ = writeln!(out, "    Sidegrades:");
    let shown = &ranked.entry.canonical;
    for sidegrade in &ranked.sidegrades {
        let build = &sidegrade.build;
        let mut differs = Vec::new();
        if build.species != shown.species {
            differs.push(format!("species {}", build.species));
        }
        let origin = OriginAndFeats::of(build);
        if origin != OriginAndFeats::of(shown) {
            differs.push(format!("origin {}", origin_text(&origin)));
        }
        if build.loadout != shown.loadout {
            differs.push(format!("weapon {}", build.loadout.main_hand));
        }
        let _ = writeln!(out, "      E {:.3}  {}", sidegrade.dpr, differs.join("; "));
    }
}

/// An origin-and-feats value on one line.
fn origin_text(origin: &OriginAndFeats) -> String {
    let feats: Vec<String> = origin.feats.iter().map(ToString::to_string).collect();
    let feats = if feats.is_empty() {
        "no feats".to_owned()
    } else {
        feats.join(", ")
    };
    format!(
        "{} with {}; {}; {feats}",
        origin.background,
        origin.origin_feat,
        scores_text(&origin.abilities)
    )
}
