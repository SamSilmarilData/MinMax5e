//! `xhash-jobs`: runs one entry of the fixed solve job set `cargo xtask xhash` hashes
//! (ADR-0050, `xtask/xhash.toml`), and prints each Job's result as RON.
//!
//! - `xhash-jobs build <build.ron> [--assumptions <file>] [--ac <AC>] [--hp <HP>]
//!   [--rulings <file>]`: a Screen Job of that one Build, then the Exact Job of it, run for
//!   Nova and then Sustained DPR, under the Ruleset its Content IDs name. The target is the
//!   Encounter Baseline for its level unless the flags say otherwise; `--ac` and `--hp`
//!   override the file.
//! - `xhash-jobs query <query.ron> [--ruleset 2024|test] [--rulings <file>]`: every Job of
//!   that Query's plan and then the Exact Job of its finalists, under the 2024 Ruleset, or
//!   `TestRules` with the Query's Content IDs mirrored to its prefix.
//!
//! Every pack is the fixture pack under that Ruleset ([`fixtures::pack`]), `TestRules`'s own
//! content included, which `mm-cli` cannot load. The fixtures are found by this crate's
//! path at build time, so under wasmtime the repository is mounted at the same path.
//!
//! It lives in `mm-testkit`, the one crate with `TestRules` that builds for wasm32
//! (ADR-0042), and is not part of the product.

use std::num::NonZeroU32;
use std::process::ExitCode;

use mm_core::query::Mode;
use mm_core::{
    AdvantageState, AssumptionSet, BaseArrays, Build, Level, Query, Resistance, Ruleset, RulingSet,
};
use mm_dice::LANE_ACS;
use mm_rules_2024::Rules2024;
use mm_solver::lattice::Entry;
use mm_solver::{Bounded, Grid, Job, JobOut, Merge, Options, SolveCtx};
use mm_testkit::fixtures;
use mm_testkit::test_rules::TestRules;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The flags after the subcommand and its file, as `(name, value)` pairs.
fn flags(rest: &[String]) -> Result<Vec<(&str, &str)>, String> {
    rest.chunks(2)
        .map(|pair| match pair {
            [name, value] => Ok((name.as_str(), value.as_str())),
            _ => Err(format!("{pair:?} has no value")),
        })
        .collect()
}

fn run(args: &[String]) -> Result<(), String> {
    let [command, file, rest @ ..] = args else {
        return Err("usage: xhash-jobs build|query <file> [--flag value]…".to_owned());
    };
    let flags = flags(rest)?;
    let flag = |name: &str| flags.iter().find(|(n, _)| *n == name).map(|&(_, v)| v);
    if let Some((name, _)) = flags.iter().find(|(name, _)| {
        !["--assumptions", "--ac", "--hp", "--rulings", "--ruleset"].contains(name)
    }) {
        return Err(format!("unknown flag {name}"));
    }
    let rulings = match flag("--rulings") {
        Some(path) => parse(&read(path)?)?,
        None => RulingSet::default(),
    };
    let text = read(file)?;
    match command.as_str() {
        "build" => {
            let build: Build = parse(&text)?;
            let assumptions = assumptions(&build, flag)?;
            match build.ruleset().map_err(|e| e.to_string())? {
                Rules2024::PREFIX => screen::<Rules2024>(&build, &assumptions, &rulings),
                TestRules::PREFIX => screen::<TestRules>(&build, &assumptions, &rulings),
                other => Err(format!("no fixture pack for Ruleset {other}")),
            }
        }
        "query" => match flag("--ruleset").unwrap_or(Rules2024::PREFIX) {
            Rules2024::PREFIX => plan::<Rules2024>(&text, &rulings),
            TestRules::PREFIX => plan::<TestRules>(&text, &rulings),
            other => Err(format!("no fixture pack for Ruleset {other}")),
        },
        other => Err(format!("unknown subcommand {other}")),
    }
}

/// The `--assumptions` file with `--ac` and `--hp` on top, or else the target rule
/// ([`AssumptionSet::target`]) at `build`'s level and those flags.
fn assumptions<'a>(
    build: &Build,
    flag: impl Fn(&str) -> Option<&'a str>,
) -> Result<AssumptionSet, String> {
    let ac = flag("--ac")
        .map(str::parse::<i32>)
        .transpose()
        .map_err(|e| format!("--ac: {e}"))?;
    let hp = flag("--hp")
        .map(str::parse::<NonZeroU32>)
        .transpose()
        .map_err(|e| format!("--hp: {e}"))?;
    let mut assumptions = match flag("--assumptions") {
        Some(path) => parse(&read(path)?)?,
        None => AssumptionSet::target(build.level(), ac, hp).map_err(|e| e.to_string())?,
    };
    let profile = &mut assumptions.encounter_profile;
    profile.target_ac = ac.unwrap_or(profile.target_ac);
    profile.target_hp = hp.unwrap_or(profile.target_hp);
    Ok(assumptions)
}

/// Runs a Screen Job of `build` alone and then the Exact Job of it, for Nova and then
/// Sustained DPR.
fn screen<R: Ruleset>(
    build: &Build,
    assumptions: &AssumptionSet,
    rulings: &RulingSet,
) -> Result<(), String> {
    let pack = fixtures::pack::<R>();
    let options = Options {
        rulings: rulings.clone(),
        ..Options::default()
    };
    let kit = mm_engine::compile(&pack, build, rulings).map_err(|e| e.to_string())?;
    let ac = assumptions.encounter_profile.target_ac;
    for mode in [Mode::Nova, Mode::Sustained] {
        let level = Level::try_from(build.level()).map_err(|e| e.to_string())?;
        let query = Query {
            level,
            class: None,
            require: Vec::new(),
            forbid: Vec::new(),
            base_arrays: BaseArrays::Given(vec![build.abilities]),
            mode,
            assumptions: assumptions.clone(),
            advantage: AdvantageState::Normal,
            resistance: Resistance::Off,
        };
        if !LANE_ACS.contains(&ac) {
            return Err(format!("the target AC {ac} is outside the Lanes"));
        }
        let grid = Grid::of(&query);
        let job = Job::Screen {
            entries: vec![Bounded {
                bound: mm_solver::bound(&kit, &grid),
                entry: Entry::of(build),
            }],
        };
        let mut ctx = SolveCtx::new(&pack, &query, &options);
        let hint = grid.filled(f64::NEG_INFINITY);
        let exact = Job::Exact {
            finalists: vec![build.clone()],
        };
        for job in [job, exact] {
            print(&mm_solver::run_job(&mut ctx, &job, &hint).map_err(|e| e.to_string())?)?;
        }
    }
    Ok(())
}

/// Runs every Job of the plan of the Query `text`, mirrored under `R`, and then the Exact
/// Job of its finalists, on the `Inline` executor: each Job is given the incumbent of the
/// results merged before it.
fn plan<R: Ruleset>(text: &str, rulings: &RulingSet) -> Result<(), String> {
    let query: Query = parse(&fixtures::mirror::<R>(text))?;
    let pack = fixtures::pack::<R>();
    let options = Options {
        rulings: rulings.clone(),
        ..Options::default()
    };
    let plan = mm_solver::plan(&pack, &query, &options).map_err(|e| e.to_string())?;
    let mut ctx = SolveCtx::new(&pack, &query, &options);
    let mut acc = Merge::new(&query, &plan, &options);
    for (chunk_ix, job) in plan.jobs.iter().enumerate() {
        let out =
            mm_solver::run_job(&mut ctx, job, &acc.incumbents()).map_err(|e| e.to_string())?;
        print(&out)?;
        mm_solver::merge(&mut acc, out, chunk_ix);
    }
    let exact = mm_solver::finalists(&acc);
    print(&mm_solver::run_job(&mut ctx, &exact, &acc.incumbents()).map_err(|e| e.to_string())?)?;
    Ok(())
}

fn print(out: &JobOut) -> Result<(), String> {
    let ron = ron::ser::to_string_pretty(out, ron::ser::PrettyConfig::default())
        .map_err(|e| e.to_string())?;
    println!("{ron}");
    Ok(())
}

fn read(path: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("reading {path}: {e}"))
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    ron::Options::default()
        .from_str(text)
        .map_err(|e| e.to_string())
}
