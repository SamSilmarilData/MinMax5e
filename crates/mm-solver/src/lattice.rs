//! The kit lattice: the Query's Build space enumerated as a projected join (ADR-0049),
//! each distinct kit once, with back-pointers to the factor classes that reach it.
//!
//! # Factors and projections
//!
//! A single-class Build of one level is a tuple of factors, each with a factor table
//! (the `factor` module): its values (those the Query does not forbid), grouped into
//! factor classes by a projection. A projection keeps what compile reads from the value
//! (`mm_engine::compile`), drops what it does not (names, citations, Content IDs), and
//! keeps the required Content IDs the value names, so that each class is all-or-nothing
//! under `require`:
//!
//! - **class plus subclass**: the riders and grants each class level gains, in compile's
//!   order, the slot table row at the level, and the feat slots up to it;
//! - **species**: its features' riders and grants;
//! - **Loadout**: the weapon's dice and properties, whether it is a Ranged weapon, and its
//!   mastery property's riders and grants, the one mastery pick a Loadout of one weapon
//!   has;
//! - **origin and feats** (the `origin` module): the background's and Origin feat's
//!   riders and grants, the Origin feat itself if a feat slot could take it again, the
//!   feats' riders and grants in the Build's feat order (compile's), and the Str modifier.
//!   Compile reads only Str from the scores, as every attack's ability.
//!
//! Members of a class are interchangeable: swapping one for another changes no kit and no
//! legality. A projection that keeps too much costs only work, since rows whose kits turn
//! out equal are merged when compiled; one that keeps too little shows a Build under
//! another's numbers, which `crates/mm-solver/tests/lattice.rs` catches by compiling every
//! Build each entry covers. The fix then is to widen the key.
//!
//! # The join
//!
//! The origin-and-feats factor is a join in itself: background, base ability array and
//! the background's increases give the scores before any feat (projected exactly, Str
//! parity included); then the class's feat slots are filled in order, where legality (a
//! slot's categories, a prerequisite at its slot's level and the scores so far, no retaking
//! a non-repeatable feat) first meets the scores. It is walked one slot at a time, with the
//! scores clamped to what the slots to come read and feats grouped by kind, and gives each
//! factor class's least member alone; the rest are listed on demand, for the entries a
//! result shows (the `origin` module doc, #176). Its result is then joined with the class,
//! species and Loadout classes, keeping the rows whose classes together name every
//! required Content ID; a row refers to its origin class rather than copying its members
//! ([`Origins`]). Each row's least Build is compiled, and rows with the same `ShapeKey` and
//! `ParamsFp` are one entry.
//!
//! # The skyline
//!
//! With pruning on, the Base arrays the Query's variant makes are first cut to their
//! K-skyband on the abilities the pack reads (the `base_arrays` module doc), and each
//! origin-and-feats step keeps only the rows fewer than K others dominate (the K-skyband,
//! so the top K survive), K being the Candidate pool's size ([`Options::pool_size`]), so
//! the top K survive at every grid point. Dominance is by Str
//! alone, between rows equal in every other column: then each Build of the lower row has a
//! counterpart in the higher one, with the same choices elsewhere and the same feats and
//! increases, which is legal (prerequisites are minimum scores) and has a higher Str
//! modifier, so a higher to-hit and hit damage on every attack and strictly the higher E,
//! at every grid point. With disadvantage the higher to-hit is never worse, and a natural
//! 20 still crits; with resistance a damage total one higher halves to one more whenever it
//! is odd, and every weapon's damage rolls a die, so its totals on a crit take both
//! parities and the halved mean is still strictly higher. Pinned on the fixture pack by
//! `pruning_drops_entries_but_not_the_top_k` in `crates/mm-solver/tests/lattice.rs`, whose
//! pruned and unpruned pools must agree at every grid point; unpinned on real content.
//! Distinct Str modifiers are
//! distinct kits, so K rows that each stay above the next give K distinct kits ranked above
//! every Build of the lower row at every grid point, and none of its Builds can enter the
//! top K anywhere or change a shown entry's canonical Build. Before the feats, Str is
//! compared as a score, across parities, and a link counts only if the modifiers stay apart
//! under every Str increase the slots could still give: a 16 is not dominated by a 17,
//! which a half-feat would take to the same modifier.
//!
//! Dominance on other columns (a weapon with a mastery property over the same weapon
//! without) is not pruned: two such dominators can share a kit, or tie the row they
//! dominate, so K of them do not keep a row out of the top K.

use std::collections::{BTreeMap, BTreeSet, btree_map};

use mm_core::{Ability, Build, ContentId, Fp, Loadout, Ruleset};
use mm_load::Pack;
use serde::{Deserialize, Serialize};

pub use crate::factor::ClassPick;
use crate::factor::{Projector, Required};
use crate::job::{Options, SolveError};
pub use crate::origin::{OriginAndFeats, Origins};

/// The kit lattice of a Query: each distinct kit once, in canonical Build order, and what
/// building it counted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lattice {
    pub entries: Vec<Entry>,
    /// The distinct Kit Shapes of its entries' kits, by `ShapeKey`.
    pub shapes: usize,
    /// The origin-and-feats rows the skyline dropped, at either of its steps ("The
    /// skyline", above): a start dropped before the feats counts once, however many rows its
    /// feats would have made. 0 with pruning off.
    pub dropped: usize,
    /// The Base arrays the Query's variant makes, each once.
    pub arrays_generated: usize,
    /// Those left after the Base array K-skyband: all of them with pruning off.
    pub arrays_left: usize,
}

impl Lattice {
    /// How big the lattice is.
    pub fn size(&self) -> LatticeSize {
        LatticeSize {
            kits: self.entries.len(),
            shapes: self.shapes,
            dropped: self.dropped,
            arrays_generated: self.arrays_generated,
            arrays_left: self.arrays_left,
        }
    }
}

/// How big a kit lattice is: its distinct kits and Kit Shapes, the origin-and-feats rows its
/// skyline dropped, and the Base arrays generated and left ([`Lattice`]'s fields). The
/// serialisable summary `JobPlan` carries (ADR-0050); nesting it in [`Lattice`] would hold
/// `kits` beside `entries.len()` (#143).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct LatticeSize {
    pub kits: usize,
    pub shapes: usize,
    pub dropped: usize,
    pub arrays_generated: usize,
    pub arrays_left: usize,
}

/// One distinct kit of the lattice: its canonical Build, and every joined row whose Builds
/// compile to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The least of its Builds: the lowest Content IDs.
    pub canonical: Build,
    /// Each row, a factor class of each factor, in order of its least Build; the first
    /// holds the canonical Build. Every Build of a row's classes is DPR-neutral to the
    /// canonical one.
    pub rows: Vec<FactorClasses>,
}

/// One joined row: a factor class of each factor, by its members.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FactorClasses {
    pub class_picks: Vec<ClassPick>,
    pub species: Vec<ContentId>,
    pub origins: Origins,
    pub weapons: Vec<ContentId>,
}

impl FactorClasses {
    /// Every Build of the row at character level `level`: each member of each class. The
    /// Builds are gathered before the first is returned, since a joined origin class is
    /// rebuilt in one pass ([`Origins`]).
    pub fn builds(&self, level: usize) -> impl Iterator<Item = Build> + '_ {
        let origins = self.origins.members();
        let mut builds = Vec::new();
        for species in &self.species {
            for origin in &origins {
                for class in &self.class_picks {
                    for weapon in &self.weapons {
                        builds.push(assemble(species, origin, class, weapon, level));
                    }
                }
            }
        }
        builds.into_iter()
    }

    /// The row's least Build. Each class's members are sorted, and an
    /// [`OriginAndFeats`] orders as its fields do in a Build, so the least of each makes it.
    fn least(&self, level: usize) -> Option<Build> {
        Some(assemble(
            self.species.first()?,
            self.origins.least(),
            self.class_picks.first()?,
            self.weapons.first()?,
            level,
        ))
    }
}

/// The DPR-neutral alternatives of an entry's canonical Build, per factor: each value of the
/// factor, other than the canonical Build's, that a row of the entry holds, once, in row
/// order. A value is an alternative only with the rest of its row: the rows are not a
/// product, so an origin and a species from two rows need not make a Build of the entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Alternatives {
    pub class_picks: Vec<ClassPick>,
    pub species: Vec<ContentId>,
    pub origins: Vec<OriginChange>,
    pub weapons: Vec<ContentId>,
    /// Whether origins were left out of `origins`: never from [`Entry::alternatives`], and
    /// from [`Entry::alternatives_within`] when the rows hold more than it lists.
    pub more_origins: bool,
}

/// An origin-and-feats value as its difference from the canonical Build's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginChange {
    /// The background, if it differs.
    pub background: Option<ContentId>,
    /// Each score that differs, in Str to Cha order.
    pub scores: Vec<(Ability, i32)>,
    /// The feats it takes that the canonical Build does not, and those it does not take that
    /// the canonical Build does: the difference of the two feat lists, each counted with
    /// its repeats, the Origin feat first and then in feat order. The two need not pair up:
    /// a row of another class pick may have other feat slots.
    pub taken: Vec<ContentId>,
    pub replaced: Vec<ContentId>,
}

impl OriginChange {
    /// `origin` as its difference from `canonical`.
    fn between(canonical: &OriginAndFeats, origin: &OriginAndFeats) -> OriginChange {
        let feats = |o: &OriginAndFeats| -> Vec<ContentId> {
            std::iter::once(&o.origin_feat)
                .chain(&o.feats)
                .cloned()
                .collect()
        };
        let (ours, theirs) = (feats(canonical), feats(origin));
        OriginChange {
            background: (origin.background != canonical.background)
                .then(|| origin.background.clone()),
            scores: (Ability::ALL.into_iter())
                .filter(|&a| origin.abilities.get(a) != canonical.abilities.get(a))
                .map(|a| (a, origin.abilities.get(a)))
                .collect(),
            taken: without(&theirs, &ours),
            replaced: without(&ours, &theirs),
        }
    }
}

/// `from` less `less`, each of `less` removing one equal member, in `from`'s order.
fn without(from: &[ContentId], less: &[ContentId]) -> Vec<ContentId> {
    let mut left: Vec<&ContentId> = less.iter().collect();
    from.iter()
        .filter(|id| match left.iter().position(|l| l == id) {
            Some(i) => {
                left.swap_remove(i);
                false
            }
            None => true,
        })
        .cloned()
        .collect()
}

/// Pushes `value` onto `list` unless it is there already.
fn push_new<T: PartialEq>(list: &mut Vec<T>, value: T) {
    if !list.contains(&value) {
        list.push(value);
    }
}

impl Entry {
    /// The DPR-neutral alternatives of its canonical Build ([`Alternatives`]).
    pub fn alternatives(&self) -> Alternatives {
        self.alternatives_within(usize::MAX)
    }

    /// The DPR-neutral alternatives of its canonical Build, as [`alternatives`] gives them,
    /// but with at most `most` origins: a row whose origin class has more than `most + 1`
    /// members lists none of them, and [`Alternatives::more_origins`] says whether any
    /// origin was left out. On real content one class can hold billions (#176).
    ///
    /// [`alternatives`]: Self::alternatives
    pub fn alternatives_within(&self, most: usize) -> Alternatives {
        let build = &self.canonical;
        let (class, origin) = (ClassPick::of(build), OriginAndFeats::of(build));
        let mut alternatives = Alternatives::default();
        // A class's least member is in no other class, so it names the class: a class
        // listed from another row adds nothing.
        let mut listed: BTreeSet<&OriginAndFeats> = BTreeSet::new();
        for row in &self.rows {
            for pick in row
                .class_picks
                .iter()
                .filter(|&c| Some(c) != class.as_ref())
            {
                push_new(&mut alternatives.class_picks, pick.clone());
            }
            for species in row.species.iter().filter(|&s| *s != build.species) {
                push_new(&mut alternatives.species, species.clone());
            }
            if listed.insert(row.origins.least()) {
                match row.origins.members_within(most.saturating_add(1)) {
                    None => alternatives.more_origins = true,
                    Some(members) => {
                        for other in members.iter().filter(|&o| *o != origin) {
                            let change = OriginChange::between(&origin, other);
                            if alternatives.origins.contains(&change) {
                                continue;
                            }
                            if alternatives.origins.len() < most {
                                alternatives.origins.push(change);
                            } else {
                                alternatives.more_origins = true;
                            }
                        }
                    }
                }
            }
            for weapon in (row.weapons.iter()).filter(|&w| *w != build.loadout.main_hand) {
                push_new(&mut alternatives.weapons, weapon.clone());
            }
        }
        alternatives
    }

    /// Every Build of the entry, each once.
    pub fn builds(&self) -> impl Iterator<Item = Build> + '_ {
        let level = self.canonical.level();
        self.rows.iter().flat_map(move |row| row.builds(level))
    }

    /// The entry of `build` alone, as a Screen Job of one fixture Build holds it.
    pub fn of(build: &Build) -> Entry {
        Entry {
            canonical: build.clone(),
            rows: vec![FactorClasses {
                class_picks: ClassPick::of(build).into_iter().collect(),
                species: vec![build.species.clone()],
                origins: Origins::listed(vec![OriginAndFeats::of(build)])
                    .unwrap_or_else(|| unreachable!("a list of one")),
                weapons: vec![build.loadout.main_hand.clone()],
            }],
        }
    }
}

impl ClassPick {
    /// `build`'s class and subclasses; `None` if it names no levels.
    pub fn of(build: &Build) -> Option<ClassPick> {
        build.levels.first().map(|class| ClassPick {
            class: class.clone(),
            subclasses: build.subclasses.clone(),
        })
    }
}

impl OriginAndFeats {
    /// `build`'s background, Origin feat, scores and feats.
    pub fn of(build: &Build) -> OriginAndFeats {
        OriginAndFeats {
            background: build.background.clone(),
            origin_feat: build.origin_feat.clone(),
            abilities: build.abilities,
            feats: build.feats.clone(),
        }
    }
}

fn assemble(
    species: &ContentId,
    origin: &OriginAndFeats,
    class: &ClassPick,
    weapon: &ContentId,
    level: usize,
) -> Build {
    Build {
        species: species.clone(),
        background: origin.background.clone(),
        origin_feat: origin.origin_feat.clone(),
        abilities: origin.abilities,
        levels: vec![class.class.clone(); level],
        subclasses: class.subclasses.clone(),
        feats: origin.feats.clone(),
        loadout: Loadout {
            main_hand: weapon.clone(),
        },
    }
}

/// The kit lattice of `query` on `pack`, compiled under `options.rulings`: the whole of it
/// with `options.prune` off, and otherwise without the rows the skyline drops.
///
/// # Errors
/// If a row's least Build does not compile.
pub fn lattice<R: Ruleset>(
    pack: &Pack<R>,
    query: &mm_core::Query,
    options: &Options,
) -> Result<Lattice, SolveError> {
    let k = options.prune.then_some(options.pool_size());
    let level = query.level.get();
    let mut projector = Projector::new(query);
    let species = projector.species(pack);
    let weapons = projector.weapons(pack);
    let classes = projector.classes(pack);
    let every: Required = (0..query.require.len()).collect();
    let mut arrays = query.base_arrays.expand();
    let arrays_generated = arrays.len();
    if let Some(k) = k {
        let slot_lists = classes.keys().map(|key| projector.slot_list(key.slots));
        arrays = crate::base_arrays::skyband(pack, arrays, slot_lists, k);
    }
    let mut origins_by_slots = BTreeMap::new();
    let mut kits = Kits::new();
    let mut dropped = 0;
    for (class_key, class_members) in &classes {
        let origins = match origins_by_slots.entry(class_key.slots) {
            btree_map::Entry::Occupied(found) => found.into_mut(),
            btree_map::Entry::Vacant(slot) => {
                let slots = projector.slot_list(class_key.slots).to_vec();
                let (table, join, skyline_dropped) =
                    crate::origin::origins(pack, &mut projector, &slots, &arrays, k);
                dropped += skyline_dropped;
                slot.insert((table, join))
            }
        };
        let (table, join) = &*origins;
        for (origin_key, least) in table {
            for (species_key, species_members) in &species {
                for (weapon_key, weapon_members) in &weapons {
                    let required = [
                        &class_key.required,
                        &origin_key.required,
                        &species_key.required,
                        &weapon_key.required,
                    ];
                    if !every.iter().all(|i| required.iter().any(|r| r.contains(i))) {
                        continue;
                    }
                    let row = FactorClasses {
                        class_picks: class_members.iter().cloned().collect(),
                        species: species_members.iter().cloned().collect(),
                        origins: Origins::joined(least.clone(), join.clone(), origin_key.clone()),
                        weapons: weapon_members.iter().cloned().collect(),
                    };
                    add(&mut kits, pack, options, row, level)?;
                }
            }
        }
    }
    // Kits are keyed by `ShapeKey` first, so the kits of one shape are adjacent.
    let mut shapes: Vec<&Fp> = kits.keys().map(|(shape, _)| shape).collect();
    shapes.dedup();
    let shapes = shapes.len();
    let mut entries: Vec<Entry> = kits
        .into_values()
        .map(|mut rows| {
            rows.sort_by(|a, b| a.0.cmp(&b.0));
            Entry {
                canonical: rows[0].0.clone(),
                rows: rows.into_iter().map(|(_, row)| row).collect(),
            }
        })
        .collect();
    entries.sort_by(|a, b| a.canonical.cmp(&b.canonical));
    Ok(Lattice {
        entries,
        shapes,
        dropped,
        arrays_generated,
        arrays_left: arrays.len(),
    })
}

/// The joined rows so far, each with its least Build, by their kit's `ShapeKey` and
/// `ParamsFp`.
type Kits = BTreeMap<(Fp, Fp), Vec<(Build, FactorClasses)>>;

/// Compiles `row`'s least Build and files the row under its kit.
fn add<R: Ruleset>(
    kits: &mut Kits,
    pack: &Pack<R>,
    options: &Options,
    row: FactorClasses,
    level: usize,
) -> Result<(), SolveError> {
    let Some(least) = row.least(level) else {
        return Ok(());
    };
    let kit = crate::job::compile(pack, &least, &options.rulings)?;
    kits.entry((kit.shape.key(), kit.params.fp()))
        .or_default()
        .push((least, row));
    Ok(())
}
