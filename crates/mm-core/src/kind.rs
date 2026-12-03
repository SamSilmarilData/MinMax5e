//! The kinds of content a Content ID can name, as types for [`Id`](crate::Id).

/// A kind of content: the `<kind>` segment of a Content ID.
pub trait Kind: 'static {
    const NAME: &'static str;
}

/// A class (`class/…`).
#[derive(Debug, Clone, Copy)]
pub enum Class {}

/// A subclass (`subclass/<class>/<subclass>`, a composite path).
#[derive(Debug, Clone, Copy)]
pub enum Subclass {}

impl Kind for Subclass {
    const NAME: &'static str = "subclass";
}

/// An item, weapons included (`item/…`).
#[derive(Debug, Clone, Copy)]
pub enum Item {}

impl Kind for Class {
    const NAME: &'static str = "class";
}

impl Kind for Item {
    const NAME: &'static str = "item";
}

/// A species (`species/…`).
#[derive(Debug, Clone, Copy)]
pub enum Species {}

/// A background (`background/…`).
#[derive(Debug, Clone, Copy)]
pub enum Background {}

/// A feat, Origin feats and fighting styles included (`feat/…`).
#[derive(Debug, Clone, Copy)]
pub enum Feat {}

/// A weapon mastery property (`mastery-property/…`).
#[derive(Debug, Clone, Copy)]
pub enum MasteryProperty {}

impl Kind for Species {
    const NAME: &'static str = "species";
}

impl Kind for Background {
    const NAME: &'static str = "background";
}

impl Kind for Feat {
    const NAME: &'static str = "feat";
}

impl Kind for MasteryProperty {
    const NAME: &'static str = "mastery-property";
}

/// A spell (`spell/…`), imported only when `rulesets.toml` lists it.
#[derive(Debug, Clone, Copy)]
pub enum Spell {}

impl Kind for Spell {
    const NAME: &'static str = "spell";
}
