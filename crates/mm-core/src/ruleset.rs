//! What an edition supplies to the edition-agnostic engine (ADR-0008).

use std::fmt::Debug;

use crate::Sources;

/// One edition's rules: its Content ID prefix, its economy and its own encodings. The
/// engine and loader are generic over it, and an edition's crate implements it
/// (`mm-rules-2024`; `TestRules` in the testkit).
pub trait Ruleset: Debug + Send + Sync + 'static {
    /// The Content ID prefix every item of this Ruleset carries, e.g. `2024`.
    const PREFIX: &'static str;

    /// The spendable resources this edition declares (spell slots and the like).
    fn resources() -> Vec<ResourceDecl>;

    /// Which actions a turn offers besides the Action.
    fn actions() -> ActionEconomy;

    /// The edition's own Encodings, embedded at build time (ADR-0035). They encode Corpus
    /// records, so `mm-load` reads them only in a load that holds a record from a source
    /// they encode: never beside synthetic content alone (#166). The Rulings they read
    /// come with them, as `SourceRole::Ruling` sources (#172).
    fn encodings() -> Sources;
}

/// A kind of spendable resource and the rules for spending it (architecture §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourceDecl {
    /// The resource's name, unique within the Ruleset, e.g. `spell-slot`.
    pub name: &'static str,
    /// How many units may be spent in one turn (1 for 2024 spell slots: the one-slot rule).
    pub spend_cap_per_turn: u8,
    /// Whether units are ordered: a higher unit is never worse for any use, as upcasting
    /// makes a higher spell slot. The canonical Tape keeps the highest units of an ordered
    /// resource when it drops those the turns left cannot spend (ADR-0048), so a wrong
    /// `true` changes results; the canonical == plain differential catches it.
    pub ordered: bool,
    /// When spent units come back.
    pub refresh: Refresh,
}

impl ResourceDecl {
    /// The name of the spell-slot resource, which [`Cost::SpellSlot`](crate::effect::Cost)
    /// spends.
    pub const SPELL_SLOT: &'static str = "spell-slot";
}

/// The actions a creature has besides its Action, each usable once per round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionEconomy {
    /// A Bonus Action on its own turn.
    pub bonus_action: bool,
    /// A Reaction, on any creature's turn.
    pub reaction: bool,
}

/// The rest that restores a resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    ShortRest,
    LongRest,
}
