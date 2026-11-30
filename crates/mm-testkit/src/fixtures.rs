//! The synthetic fixtures (`crates/mm-testkit/fixtures/`, described in its README), and the
//! fixture Builds compiled on the fixture pack, under the 2024 Ruleset or mirrored under
//! another.
//!
//! The shared fixtures are written with the 2024 prefix. Under another Ruleset `R` they
//! are mirrored: every Content ID's `2024:` prefix becomes `R`'s, so only the economy
//! differs. Content only `R` has lives in `<prefix>-only/` (`pack/` and `builds/`), written
//! with `R`'s prefix.

use std::fs;
use std::path::{Path, PathBuf};

use mm_core::{AssumptionSet, Build, Query, Ruleset, RulingSet, Source, SourceRole, Sources};
use mm_engine::CombatKit;
use mm_load::Pack;
use mm_rules_2024::Rules2024;

/// The fixtures directory: `pack/` is a pack directory, `builds/` holds Build files, and
/// `malformed/` holds one broken pack directory per kind of mistake.
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// The directory of the content only Ruleset `R` has; it need not exist.
fn own_dir<R: Ruleset>() -> PathBuf {
    dir().join(format!("{}-only", R::PREFIX))
}

/// The name of every shared fixture Build (its file name under `builds/` without `.ron`),
/// sorted.
///
/// # Panics
/// If `builds/` cannot be read.
pub fn builds() -> Vec<String> {
    ron_names(&dir().join("builds"))
}

/// The name of every fixture Build under Ruleset `R`, sorted: the shared ones, and then
/// those only `R` has.
///
/// # Panics
/// If a builds directory exists but cannot be read.
pub fn builds_under<R: Ruleset>() -> Vec<String> {
    let mut names = builds();
    let own = own_dir::<R>().join("builds");
    if own.is_dir() {
        names.extend(ron_names(&own));
    }
    names
}

/// The name of every `.ron` file in `dir`, without `.ron`, sorted.
fn ron_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("the fixture directory reads")
        .map(|entry| entry.expect("a directory entry reads").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
        .map(|path| {
            path.file_stem()
                .expect("a .ron file has a stem")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

/// The fixture Build `name`, compiled on the fixture pack under the 2024 Ruleset with every
/// Ruling at its default: the kit `mm-cli evaluate` compiles for it with no `--rulings`.
///
/// # Panics
/// If the Build or the pack does not read, load or compile.
pub fn kit(name: &str) -> CombatKit {
    kit_under::<Rules2024>(name)
}

/// The fixture Build `name`, compiled on the fixture pack under the 2024 Ruleset with the
/// options `rulings` chooses: the kit `mm-cli evaluate --rulings` compiles for it.
///
/// # Panics
/// If the Build or the pack does not read, load or compile.
pub fn kit_with(name: &str, rulings: &RulingSet) -> CombatKit {
    kit_ruled::<Rules2024>(name, rulings)
}

/// The fixture Build `name`, compiled on the fixture pack under Ruleset `R` with every
/// Ruling at its default. A shared Build and the shared pack are mirrored under `R`'s
/// prefix; `name` may also be a Build only `R` has.
///
/// # Panics
/// If the Build or the pack does not read, load or compile.
pub fn kit_under<R: Ruleset>(name: &str) -> CombatKit {
    kit_ruled::<R>(name, &RulingSet::default())
}

/// The fixture Build `name`, compiled on the fixture pack under Ruleset `R` with the
/// options `rulings` chooses and the defaults for the rest.
///
/// # Panics
/// If the Build or the pack does not read, load or compile.
pub fn kit_ruled<R: Ruleset>(name: &str, rulings: &RulingSet) -> CombatKit {
    mm_engine::compile(&pack::<R>(), &build::<R>(name), rulings)
        .expect("the fixture Build compiles")
}

/// The fixture pack under Ruleset `R`: `R`'s own encodings, the shared pack mirrored under
/// its prefix, and the pack only `R` has, if any.
///
/// # Panics
/// If the pack does not read or load.
pub fn pack<R: Ruleset>() -> Pack<R> {
    load(pack_files::<R>())
}

/// The fixture pack under Ruleset `R`, as [`pack`] gives it, with `edit` applied to the
/// text of each of its files: a variant of one encoding, for content the pack lacks.
///
/// # Panics
/// If the pack does not read, if `edit` changes no file (its target text has moved, so the
/// variant would silently be the pack itself), or if the edited pack does not load.
pub fn pack_edited<R: Ruleset>(edit: impl Fn(&str) -> String) -> Pack<R> {
    let mut sources = pack_files::<R>();
    let mut changed = false;
    for source in &mut sources.files {
        let edited = edit(&source.text);
        changed |= edited != source.text;
        source.text = edited;
    }
    assert!(changed, "the edit changes no file of the fixture pack");
    load(sources)
}

/// The fixture pack's files under Ruleset `R`: the shared pack mirrored under its prefix,
/// then the pack only `R` has, if any.
fn pack_files<R: Ruleset>() -> Sources {
    let mut sources = pack_sources(&dir().join("pack"));
    for source in &mut sources.files {
        source.text = mirror::<R>(&source.text);
    }
    let own = own_dir::<R>().join("pack");
    if own.is_dir() {
        sources = sources.chain(pack_sources(&own));
    }
    sources
}

/// `R`'s own encodings and `sources`, loaded as one pack.
fn load<R: Ruleset>(sources: Sources) -> Pack<R> {
    mm_load::load::<R>(&R::encodings().chain(sources)).expect("the fixture pack loads")
}

/// The fixture Build `name` under Ruleset `R`: the shared Build mirrored under `R`'s prefix,
/// or else the Build only `R` has.
///
/// # Panics
/// If neither exists, or the Build does not parse.
pub fn build<R: Ruleset>(name: &str) -> Build {
    let file = format!("{name}.ron");
    let shared = dir().join("builds").join(&file);
    let text = if shared.is_file() {
        mirror::<R>(&read(&shared))
    } else {
        read(&own_dir::<R>().join("builds").join(&file))
    };
    ron::Options::default()
        .from_str(&text)
        .expect("the fixture Build parses")
}

/// The fixture Ruling Set `name` (under `ruling-sets/`).
///
/// # Panics
/// If it does not read or parse.
pub fn ruling_set(name: &str) -> RulingSet {
    let text = read(&dir().join("ruling-sets").join(format!("{name}.ron")));
    ron::Options::default()
        .from_str(&text)
        .expect("the fixture Ruling Set parses")
}

/// The fixture Query `name` (under `queries/`).
///
/// # Panics
/// If it does not read or parse.
pub fn query(name: &str) -> Query {
    let text = read(&dir().join("queries").join(format!("{name}.ron")));
    ron::Options::default()
        .from_str(&text)
        .expect("the fixture Query parses")
}

/// The fixture Query `name` under Ruleset `R`: its Content IDs mirrored to `R`'s prefix.
///
/// # Panics
/// If it does not read or parse.
pub fn query_under<R: Ruleset>(name: &str) -> Query {
    let text = mirror::<R>(&read(&dir().join("queries").join(format!("{name}.ron"))));
    ron::Options::default()
        .from_str(&text)
        .expect("the fixture Query parses")
}

/// The name of every fixture Query (its file name under `queries/` without `.ron`), sorted.
///
/// # Panics
/// If `queries/` cannot be read.
pub fn queries() -> Vec<String> {
    ron_names(&dir().join("queries"))
}

/// The fixture Assumption Set `name` (under `assumptions/`).
///
/// # Panics
/// If it does not read or parse.
pub fn assumptions(name: &str) -> AssumptionSet {
    let text = read(&dir().join("assumptions").join(format!("{name}.ron")));
    ron::Options::default()
        .from_str(&text)
        .expect("the fixture Assumption Set parses")
}

/// `text` with every Content ID's 2024 prefix replaced by `R`'s. A Content ID always opens
/// its string, so the prefix is matched with its opening quote.
pub fn mirror<R: Ruleset>(text: &str) -> String {
    text.replace(
        &format!("\"{}:", Rules2024::PREFIX),
        &format!("\"{}:", R::PREFIX),
    )
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("{} reads: {error}", path.display()))
}

/// Every `.ron` file under the pack directory `pack`, in path order, each with the role
/// its subdirectory gives it, as written (not mirrored).
///
/// # Panics
/// If the directory or a file in it does not read.
pub fn pack_sources(pack: &Path) -> Sources {
    let mut paths = Vec::new();
    collect_ron(pack, &mut paths);
    paths.sort();
    let files = paths
        .into_iter()
        .map(|path| {
            let relative = path.strip_prefix(pack).expect("the file is under the pack");
            let under = |name: &str| relative.components().any(|c| c.as_os_str() == name);
            let role = if under("records") {
                SourceRole::Records
            } else if under("rulings") {
                SourceRole::Ruling
            } else {
                SourceRole::Encoding
            };
            Source {
                name: path.display().to_string(),
                role,
                text: read(&path),
            }
        })
        .collect();
    Sources { files }
}

fn collect_ron(dir: &Path, paths: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a pack directory reads") {
        let path = entry.expect("a directory entry reads").path();
        if path.is_dir() {
            collect_ron(&path, paths);
        } else if path.extension().is_some_and(|ext| ext == "ron") {
            paths.push(path);
        }
    }
}
