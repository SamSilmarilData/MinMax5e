//! The synthetic fixtures (`crates/mm-testkit/fixtures/`, described in its README), and the
//! fixture Builds compiled on the fixture pack.

use std::fs;
use std::path::{Path, PathBuf};

use mm_core::{Build, Ruleset as _, RulingSet, Source, SourceRole, Sources};
use mm_engine::CombatKit;
use mm_rules_2024::Rules2024;

/// The fixtures directory: `pack/` is a pack directory, `builds/` holds Build files, and
/// `malformed/` holds one broken pack directory per kind of mistake.
pub fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// The name of every fixture Build (its file name under `builds/` without `.ron`), sorted.
///
/// # Panics
/// If `builds/` cannot be read.
pub fn builds() -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir().join("builds"))
        .expect("the fixture builds directory reads")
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
    let path = dir().join("builds").join(format!("{name}.ron"));
    let text = fs::read_to_string(&path).expect("the fixture Build reads");
    let build: Build = ron::Options::default()
        .from_str(&text)
        .expect("the fixture Build parses");
    let sources = Rules2024::encodings().chain(pack_sources(&dir().join("pack")));
    let pack = mm_load::load::<Rules2024>(&sources).expect("the fixture pack loads");
    mm_engine::compile(&pack, &build, &RulingSet::default()).expect("the fixture Build compiles")
}

/// Every `.ron` file under the pack directory `pack`, in path order, each with the role
/// its subdirectory gives it.
fn pack_sources(pack: &Path) -> Sources {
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
                text: fs::read_to_string(&path).expect("a pack file reads"),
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
