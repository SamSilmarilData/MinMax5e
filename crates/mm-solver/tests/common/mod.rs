//! What the solver's tests share.

use mm_core::{ContentId, Level, Query};

pub fn id(text: &str) -> ContentId {
    ContentId::parse(text).expect("a Content ID")
}

pub fn level(n: u8) -> Level {
    Level::try_from(n).expect("a level from 1 to 20")
}

/// `query` without `TestRules`'s own classes, the archcaster and the striker, above level
/// 1: they compile at class level 1 only (the fixtures README says why), and a Solve
/// compiles every row of its lattice.
pub fn compilable(mut query: Query) -> Query {
    if query.level > level(1) {
        query.forbid.extend(
            [
                "test:class/test-archcaster|tst",
                "test:class/test-striker|tst",
            ]
            .map(id),
        );
    }
    query
}
