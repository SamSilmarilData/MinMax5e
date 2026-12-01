//! A character level (#144): 1 to 20, checked once where it is made, so a Query, the
//! Encounter Baseline and the solver never see level 0 or level 21.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// A character level: the number of class levels a Build has, 1 to 20. A Query file and
/// `mm-cli solve --level` give it as a number, checked as it reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Level(u8);

/// Why a number is not a [`Level`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LevelError {
    #[error("a character level is 1 to 20, not {0}")]
    OutOfRange(usize),
    #[error("a character level is a number from 1 to 20, not {0:?}")]
    NotANumber(String),
}

impl Level {
    /// The lowest character level.
    pub const MIN: Level = Level(1);
    /// The highest character level, before Epic Boons.
    pub const MAX: Level = Level(20);

    /// The level as a count of class levels.
    pub fn get(self) -> usize {
        self.0.into()
    }

    /// The level counted from 0, for tables with one entry per level, the first at level
    /// 1.
    pub fn index(self) -> usize {
        self.get() - 1
    }
}

impl TryFrom<usize> for Level {
    type Error = LevelError;

    fn try_from(level: usize) -> Result<Level, LevelError> {
        match u8::try_from(level) {
            Ok(n) if (Level::MIN.0..=Level::MAX.0).contains(&n) => Ok(Level(n)),
            _ => Err(LevelError::OutOfRange(level)),
        }
    }
}

impl TryFrom<u8> for Level {
    type Error = LevelError;

    fn try_from(level: u8) -> Result<Level, LevelError> {
        Level::try_from(usize::from(level))
    }
}

impl From<Level> for u8 {
    fn from(level: Level) -> u8 {
        level.0
    }
}

impl From<Level> for std::num::NonZeroU32 {
    fn from(level: Level) -> std::num::NonZeroU32 {
        std::num::NonZeroU32::new(level.0.into()).expect("a Level is at least 1")
    }
}

impl FromStr for Level {
    type Err = LevelError;

    fn from_str(text: &str) -> Result<Level, LevelError> {
        let n: usize = text
            .parse()
            .map_err(|_| LevelError::NotANumber(text.to_owned()))?;
        Level::try_from(n)
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
