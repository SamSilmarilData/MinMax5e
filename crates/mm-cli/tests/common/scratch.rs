//! Helpers `import.rs` and `staleness.rs` share for `mm-cli lock`, `fetch` and `import` on
//! the synthetic corpus. Each includes this file by `#[path]`, so the other process tests
//! do not compile it.
//!
//! Each test's cache is `MINMAX5E_CACHE` in its own directory under the system temp
//! directory, outside the repository, and its locks are generated there: a `.toml` under
//! `fixtures/` would fail `leak-scan`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// The `rulesets.toml` the tests import the corpus with: `TST` is the 2024 source, `TSTL` a
/// 2014 one, and `v1`'s `TSTU` is unlisted; the class scope leaves out `Test Warden`, and
/// the spell list `Test Spark`.
pub const RULESETS: &str = r#"classes = ["Test Warrior|TST", "Test Crusader|TST"]
spells = ["Test Smite|TST"]

[sources]
TST = "2024"
TSTL = "2014"
"#;

/// A scratch directory outside the repository holding a test's cache, locks and
/// `rulesets.toml`, removed when dropped.
pub struct Scratch {
    pub root: PathBuf,
}

impl Scratch {
    /// The scratch directory of test `test` in this test binary, empty but for
    /// [`RULESETS`].
    pub fn new(test: &str) -> Scratch {
        let root = std::env::temp_dir().join(format!(
            "mm-cli-{}-{}-{test}",
            env!("CARGO_CRATE_NAME"),
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("a scratch directory");
        fs::write(root.join(mm_import::RULESETS_FILE), RULESETS).expect("rulesets.toml");
        Scratch { root }
    }

    pub fn cache(&self) -> PathBuf {
        self.root.join("cache")
    }

    /// Runs `mm-cli <args>…` from the scratch directory with the cache in `cache`.
    pub fn run_with_cache(&self, cache: &Path, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_mm-cli"))
            .current_dir(&self.root)
            .env("MINMAX5E_CACHE", cache)
            .args(args)
            .output()
            .expect("mm-cli runs")
    }

    /// Runs `mm-cli <args>…` from the scratch directory with the scratch cache.
    pub fn run(&self, args: &[&str]) -> Output {
        self.run_with_cache(&self.cache(), args)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn path_str(path: &Path) -> &str {
    path.to_str().expect("a UTF-8 path")
}

/// The pack directory `import` reported writing.
pub fn pack_dir(import_stdout: &str) -> PathBuf {
    let line = (import_stdout.lines())
        .find_map(|line| line.strip_prefix("Pack: "))
        .expect("import names its pack");
    PathBuf::from(line)
}
