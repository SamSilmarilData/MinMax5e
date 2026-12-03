//! Loads records and RON encodings into a Rules Pack for one Ruleset (architecture §8).
//!
//! The public seam:
//! - [`load`]: [`Sources`] → [`Pack<R>`](Pack), or a [`LoadError`] holding one
//!   [`Diagnostic`] per problem, each naming its file and pointing at the offending text.
//! - [`Pack`]: the read-only pack, which only `load` can construct. Look items up by
//!   Content ID to get a typed [`Id`], then index the pack with it, or list every item of
//!   a kind ([`Pack::classes`], [`Pack::subclasses`], [`Pack::features_defs`],
//!   [`Pack::weapons`]). Spells are a [`FeaturesKind`]: a class or subclass feature
//!   grants one by Content ID, and granting one the pack lacks is a load diagnostic.
//! - [`Pack::coverage`]: which in-scope records have an encoding, which a Partial encoding
//!   and which none, so unencoded content is never silently ignored (ADR-0002). A Partial
//!   encoding must give each feature it declares unmodelled a reason, and declare it once.
//! - [`Pack::ruling`]: the Rulings the pack declares (ADR-0006). Each is checked when it
//!   loads (two or more distinct options, a default among them, a citation, declared
//!   once), and so is
//!   every Ruling an encoding's predicate reads, with its option.
//!
//! Every Content ID must carry the Ruleset's prefix, so an ID from another edition can
//! never load (ADR-0008).
//!
//! The Ruleset's own Encodings ([`Ruleset::encodings`]) encode Corpus records (`xphb`
//! ones, for 2024), so `load` reads them only when the sources hold a record from a
//! source one of them encodes. Only an import of the real Corpus writes such a record:
//! fixtures are `tst`, and the synthetic corpus's sources are `TST`-named. So a load of
//! synthetic content, an imported synthetic corpus included, never reads them, and a load
//! that does read them still refuses each whose record is absent (#166).
//!
//! A record from a Corpus source names its Upstream record and that record's hash; a
//! project-authored (`mm5e`) record names none; a synthetic `tst` one may do either, as it
//! stands in for both. An encoding's `reviewed` hash is present exactly when its record
//! names an Upstream record, and must equal that record's hash, or the encoding is a Stale
//! encoding (ADR-0031). Each of these is a load diagnostic, so `validate-packs` fails on it
//! and no pack with a Stale encoding reaches the engine.
//!
//! A spell's encoding may spend a spell slot only if the spell is level 1: the engine's
//! slot cost takes a slot of any level, and its slot dice count from a level-1 slot, so a
//! higher-level spell would be cast with slots too low for it.

use std::collections::{BTreeMap, BTreeSet};
use std::marker::PhantomData;
use std::ops::Index;

use miette::{NamedSource, SourceSpan};
use mm_core::effect::{
    ClassEncoding, Cost, Encoding, FeaturesEncoding, LevelFeature, Pred, Rider, SubclassEncoding,
};
use mm_core::kind::{self, Kind};
use mm_core::records::{
    BackgroundRecord, ClassRecord, FeatRecord, NamedRecord, Record, SpellRecord, SubclassRecord,
    WeaponRecord,
};
use mm_core::{
    ContentHash, ContentId, Id, Ruleset, Ruling, RulingError, RulingId, RulingOptionId, Source,
    SourceRole, Sources, UpstreamRecord,
};
use rustc_hash::FxHashMap;

/// A loaded Rules Pack for Ruleset `R`: every record, with its encoding where it has one.
#[derive(Debug)]
pub struct Pack<R> {
    classes: Vec<ClassDef>,
    subclasses: Vec<SubclassDef>,
    species: Vec<FeaturesDef<NamedRecord>>,
    backgrounds: Vec<FeaturesDef<BackgroundRecord>>,
    feats: Vec<FeaturesDef<FeatRecord>>,
    mastery_properties: Vec<FeaturesDef<NamedRecord>>,
    spells: Vec<FeaturesDef<SpellRecord>>,
    weapons: Vec<WeaponRecord>,
    by_id: FxHashMap<ContentId, Entry>,
    rulings: BTreeMap<RulingId, Ruling>,
    ruleset: PhantomData<fn() -> R>,
}

/// A class: its record and, once encoded, its mechanics.
#[derive(Debug, Clone)]
pub struct ClassDef {
    pub record: ClassRecord,
    pub encoding: Option<ClassEncoding>,
}

/// A subclass: its record and, once encoded, its mechanics.
#[derive(Debug, Clone)]
pub struct SubclassDef {
    pub record: SubclassRecord,
    pub encoding: Option<SubclassEncoding>,
}

/// A species, background, feat, mastery property or spell: its record (of type `T`, which
/// [`FeaturesKind::Record`] gives for each kind) and, once encoded, its mechanics.
#[derive(Debug, Clone)]
pub struct FeaturesDef<T> {
    pub record: T,
    pub encoding: Option<FeaturesEncoding>,
}

/// The kinds whose records are [`FeaturesDef`]s: species, backgrounds, feats, mastery
/// properties and spells, each with its record type.
pub trait FeaturesKind: Kind + private::Sealed {
    /// The record type of this kind.
    type Record: RecordIdentity;

    /// The pack's items of this kind, in load order.
    #[doc(hidden)]
    fn defs<R>(pack: &Pack<R>) -> &[FeaturesDef<Self::Record>];

    #[doc(hidden)]
    fn defs_mut<R>(pack: &mut Pack<R>) -> &mut [FeaturesDef<Self::Record>];
}

/// What identifies a record: its Content ID, and its Upstream record (key and hash) when it
/// was imported. Its four impls are written out, as a macro would hide more than it saves
/// (#143).
pub trait RecordIdentity {
    fn id(&self) -> &ContentId;

    fn upstream(&self) -> Option<&UpstreamRecord>;
}

impl RecordIdentity for NamedRecord {
    fn id(&self) -> &ContentId {
        &self.id
    }

    fn upstream(&self) -> Option<&UpstreamRecord> {
        self.upstream.as_ref()
    }
}

impl RecordIdentity for BackgroundRecord {
    fn id(&self) -> &ContentId {
        &self.id
    }

    fn upstream(&self) -> Option<&UpstreamRecord> {
        self.upstream.as_ref()
    }
}

impl RecordIdentity for FeatRecord {
    fn id(&self) -> &ContentId {
        &self.id
    }

    fn upstream(&self) -> Option<&UpstreamRecord> {
        self.upstream.as_ref()
    }
}

impl RecordIdentity for SpellRecord {
    fn id(&self) -> &ContentId {
        &self.id
    }

    fn upstream(&self) -> Option<&UpstreamRecord> {
        self.upstream.as_ref()
    }
}

mod private {
    pub trait Sealed {}
    impl Sealed for mm_core::kind::Species {}
    impl Sealed for mm_core::kind::Background {}
    impl Sealed for mm_core::kind::Feat {}
    impl Sealed for mm_core::kind::MasteryProperty {}
    impl Sealed for mm_core::kind::Spell {}
}

macro_rules! features_kind {
    ($kind:ty, $record:ty, $field:ident) => {
        impl FeaturesKind for $kind {
            type Record = $record;

            fn defs<R>(pack: &Pack<R>) -> &[FeaturesDef<$record>] {
                &pack.$field
            }

            fn defs_mut<R>(pack: &mut Pack<R>) -> &mut [FeaturesDef<$record>] {
                &mut pack.$field
            }
        }
    };
}

features_kind!(kind::Species, NamedRecord, species);
features_kind!(kind::Background, BackgroundRecord, backgrounds);
features_kind!(kind::Feat, FeatRecord, feats);
features_kind!(kind::MasteryProperty, NamedRecord, mastery_properties);
features_kind!(kind::Spell, SpellRecord, spells);

/// Where an item is, in the list of its kind; a species, background, feat, mastery
/// property or spell is found in its kind's list by its Content ID's kind.
#[derive(Debug, Clone, Copy)]
enum Entry {
    Class(u32),
    Subclass(u32),
    FeaturesDef(u32),
    Weapon(u32),
}

/// Which in-scope records a pack encodes (ADR-0002), each list in Content ID order.
///
/// A record is in scope when its mechanics live in an encoding: classes, subclasses,
/// species, backgrounds, feats, mastery properties and spells. A weapon's mechanics are its
/// record's imported fields (ADR-0002 amendment), so weapons need no encoding and are not
/// listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    /// Those whose encoding models every damage-relevant feature.
    pub encoded: Vec<ContentId>,
    /// Those whose encoding is a Partial encoding: it declares features it does not model.
    pub partial: Vec<ContentId>,
    pub missing: Vec<ContentId>,
}

/// How one in-scope record is covered: [`Coverage`]'s three lists.
enum Covered {
    Encoded,
    Partial,
    Missing,
}

impl Covered {
    /// How a record with `encoding` is covered, `unmodelled` giving what it declares
    /// unmodelled.
    fn by<E, U>(encoding: Option<&E>, unmodelled: impl Fn(&E) -> &[U]) -> Covered {
        match encoding.map(unmodelled) {
            None => Covered::Missing,
            Some([]) => Covered::Encoded,
            Some(_) => Covered::Partial,
        }
    }
}

/// Loading failed. Each diagnostic is one problem.
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
#[error("the pack has {} problem(s)", diagnostics.len())]
pub struct LoadError {
    #[related]
    pub diagnostics: Vec<Diagnostic>,
}

/// One problem in one source file, with the span it is about.
#[derive(Debug, thiserror::Error, miette::Diagnostic)]
#[error("{message}")]
pub struct Diagnostic {
    pub message: String,
    #[source_code]
    pub file: NamedSource<String>,
    #[label("here")]
    pub span: SourceSpan,
}

/// Loads `sources` into a pack for Ruleset `R`, with `R`'s own Encodings when `sources`
/// hold a record from a source they encode.
///
/// # Errors
/// If any source fails to parse, any Content ID lacks `R`'s prefix or names the wrong
/// kind, an ID is defined twice, an encoding names no loaded record, or a record names an
/// item the pack lacks (a weapon's mastery property, a subclass's class, a background's
/// Origin feat) or an encoding grants a spell the pack lacks, or a spell above level 1
/// spends a slot; if a record's Upstream record disagrees with its source, or an
/// encoding's `reviewed` hash disagrees with its record's (one side only, or stale); if a
/// Ruling is declared twice or is malformed, or an encoding reads a Ruling or option the
/// pack lacks; if an encoding declares a feature unmodelled with no name or no reason, or
/// twice. Every problem found is reported, not just the first.
pub fn load<R: Ruleset>(sources: &Sources) -> Result<Pack<R>, LoadError> {
    let own = R::encodings();
    let mut loader = Loader::<'_, R> {
        pack: Pack {
            classes: Vec::new(),
            subclasses: Vec::new(),
            species: Vec::new(),
            backgrounds: Vec::new(),
            feats: Vec::new(),
            mastery_properties: Vec::new(),
            spells: Vec::new(),
            weapons: Vec::new(),
            by_id: FxHashMap::default(),
            rulings: BTreeMap::new(),
            ruleset: PhantomData,
        },
        diagnostics: Vec::new(),
        refs: Vec::new(),
        record_sources: BTreeSet::new(),
    };
    // Records first, so the load knows which sources its records are from; then Rulings, so
    // encodings can find what they encode and read whatever the file order.
    let records = (sources.files.iter()).filter(|s| s.role == SourceRole::Records);
    for source in records {
        loader.source(source);
    }
    let own: &[Source] = if loader.reads_own(&own.files) {
        &own.files
    } else {
        &[]
    };
    for role in [SourceRole::Ruling, SourceRole::Encoding] {
        for source in (sources.files.iter().chain(own)).filter(|s| s.role == role) {
            loader.source(source);
        }
    }
    loader.check_refs();
    if loader.diagnostics.is_empty() {
        Ok(loader.pack)
    } else {
        Err(LoadError {
            diagnostics: loader.diagnostics,
        })
    }
}

impl<R: Ruleset> Pack<R> {
    /// Whether the pack has content with this Content ID, of any kind.
    pub fn contains(&self, id: &ContentId) -> bool {
        self.by_id.contains_key(id)
    }

    /// The class with this Content ID, if the pack has one.
    pub fn class(&self, id: &ContentId) -> Option<Id<R, kind::Class>> {
        match self.by_id.get(id) {
            Some(&Entry::Class(i)) => Some(Id::from_index(i)),
            _ => None,
        }
    }

    /// The subclass with this Content ID, if the pack has one.
    pub fn subclass(&self, id: &ContentId) -> Option<Id<R, kind::Subclass>> {
        match self.by_id.get(id) {
            Some(&Entry::Subclass(i)) => Some(Id::from_index(i)),
            _ => None,
        }
    }

    /// The species, background, feat, mastery property or spell with this Content ID, if the
    /// pack has one of kind `K`.
    pub fn features_def<K: FeaturesKind>(&self, id: &ContentId) -> Option<Id<R, K>> {
        match self.by_id.get(id) {
            Some(&Entry::FeaturesDef(i)) if id.kind() == K::NAME => Some(Id::from_index(i)),
            _ => None,
        }
    }

    /// The weapon with this Content ID, if the pack has one.
    pub fn weapon(&self, id: &ContentId) -> Option<Id<R, kind::Item>> {
        match self.by_id.get(id) {
            Some(&Entry::Weapon(i)) => Some(Id::from_index(i)),
            _ => None,
        }
    }

    /// The Ruling with this id, if the pack declares one.
    pub fn ruling(&self, id: &RulingId) -> Option<&Ruling> {
        self.rulings.get(id)
    }

    /// Whether the pack declares Ruling `id` with option `option`.
    ///
    /// # Errors
    /// If it declares no such Ruling, or the Ruling offers no such option.
    pub fn check_ruling(&self, id: &RulingId, option: &RulingOptionId) -> Result<(), RulingError> {
        self.ruling(id)
            .ok_or_else(|| RulingError::Unknown(id.clone()))?
            .check_option(option)
    }
}

impl<R> Pack<R> {
    /// Every class, in load order.
    pub fn classes(&self) -> &[ClassDef] {
        &self.classes
    }

    /// Every subclass, in load order.
    pub fn subclasses(&self) -> &[SubclassDef] {
        &self.subclasses
    }

    /// Every species, background, feat, mastery property or spell (by `K`), in load order.
    pub fn features_defs<K: FeaturesKind>(&self) -> &[FeaturesDef<K::Record>] {
        K::defs(self)
    }

    /// Every weapon, in load order.
    pub fn weapons(&self) -> &[WeaponRecord] {
        &self.weapons
    }

    /// Which in-scope records have a complete encoding, which a Partial encoding, and
    /// which none.
    pub fn coverage(&self) -> Coverage {
        fn of<T: RecordIdentity>(
            defs: &[FeaturesDef<T>],
        ) -> impl Iterator<Item = (&ContentId, Covered)> {
            (defs.iter()).map(|def| {
                (
                    def.record.id(),
                    Covered::by(def.encoding.as_ref(), |e| &e.unmodelled),
                )
            })
        }
        let classes = (self.classes.iter()).map(|def| {
            (
                &def.record.id,
                Covered::by(def.encoding.as_ref(), |e| &e.unmodelled),
            )
        });
        let subclasses = (self.subclasses.iter()).map(|def| {
            (
                &def.record.id,
                Covered::by(def.encoding.as_ref(), |e| &e.unmodelled),
            )
        });
        let feature_defs = of(&self.species)
            .chain(of(&self.backgrounds))
            .chain(of(&self.feats))
            .chain(of(&self.mastery_properties))
            .chain(of(&self.spells));
        let mut coverage = Coverage {
            encoded: Vec::new(),
            partial: Vec::new(),
            missing: Vec::new(),
        };
        for (id, covered) in classes.chain(subclasses).chain(feature_defs) {
            let list = match covered {
                Covered::Encoded => &mut coverage.encoded,
                Covered::Partial => &mut coverage.partial,
                Covered::Missing => &mut coverage.missing,
            };
            list.push(id.clone());
        }
        coverage.encoded.sort();
        coverage.partial.sort();
        coverage.missing.sort();
        coverage
    }
}

impl<R: Ruleset> Index<Id<R, kind::Class>> for Pack<R> {
    type Output = ClassDef;

    fn index(&self, id: Id<R, kind::Class>) -> &ClassDef {
        &self.classes[id.index() as usize]
    }
}

impl<R: Ruleset> Index<Id<R, kind::Subclass>> for Pack<R> {
    type Output = SubclassDef;

    fn index(&self, id: Id<R, kind::Subclass>) -> &SubclassDef {
        &self.subclasses[id.index() as usize]
    }
}

impl<R: Ruleset, K: FeaturesKind> Index<Id<R, K>> for Pack<R> {
    type Output = FeaturesDef<K::Record>;

    fn index(&self, id: Id<R, K>) -> &FeaturesDef<K::Record> {
        &K::defs(self)[id.index() as usize]
    }
}

impl<R: Ruleset> Index<Id<R, kind::Item>> for Pack<R> {
    type Output = WeaponRecord;

    fn index(&self, id: Id<R, kind::Item>) -> &WeaponRecord {
        &self.weapons[id.index() as usize]
    }
}

struct Loader<'s, R> {
    pack: Pack<R>,
    diagnostics: Vec<Diagnostic>,
    /// Each item a loaded record names, checked once every record is loaded.
    refs: Vec<Ref<'s>>,
    /// The source of each loaded record, as its Content ID names it.
    record_sources: BTreeSet<String>,
}

/// An item one record names, and the file that names it.
struct Ref<'s> {
    source: &'s Source,
    /// The record that names it.
    from: ContentId,
    /// The item it names, which must be in the pack as a `kind`.
    to: ContentId,
    kind: RefKind,
}

/// What a record names another item as.
#[derive(Debug, Clone, Copy)]
enum RefKind {
    /// A weapon's mastery property.
    MasteryProperty,
    /// A subclass's class.
    Class,
    /// A background's Origin feat.
    OriginFeat,
    /// A spell a class or subclass feature grants.
    GrantedSpell,
}

impl RefKind {
    /// What a record names the item as, and what the item must be in the pack.
    fn named_as(self) -> (&'static str, &'static str) {
        match self {
            RefKind::MasteryProperty => ("mastery property", "a mastery property"),
            RefKind::Class => ("class", "a class"),
            RefKind::OriginFeat => ("Origin feat", "a feat"),
            RefKind::GrantedSpell => ("granted spell", "a spell"),
        }
    }

    /// Whether `pack` holds `id` as what this kind names it as.
    fn known<R: Ruleset>(self, pack: &Pack<R>, id: &ContentId) -> bool {
        match self {
            RefKind::MasteryProperty => pack.features_def::<kind::MasteryProperty>(id).is_some(),
            RefKind::Class => pack.class(id).is_some(),
            RefKind::OriginFeat => pack.features_def::<kind::Feat>(id).is_some(),
            RefKind::GrantedSpell => pack.features_def::<kind::Spell>(id).is_some(),
        }
    }
}

impl<'s, R: Ruleset> Loader<'s, R> {
    fn source(&mut self, source: &'s Source) {
        match source.role {
            SourceRole::Records => {
                if let Some(records) = self.parse::<Vec<Record>>(source) {
                    for record in records {
                        self.record(source, record);
                    }
                }
            }
            SourceRole::Encoding => {
                if let Some(encoding) = self.parse::<Encoding>(source) {
                    self.check_ruling_reads(source, &encoding);
                    self.check_unmodelled(source, &encoding);
                    self.encoding(source, encoding);
                }
            }
            SourceRole::Ruling => {
                if let Some(ruling) = self.parse::<Ruling>(source) {
                    self.ruling(source, ruling);
                }
            }
        }
    }

    /// Whether to read `own`, the Ruleset's own Encodings: whether one of them encodes a
    /// record from a source a loaded record is from. A file that does not parse decides
    /// nothing here; it is reported if `own` is read.
    fn reads_own(&self, own: &[Source]) -> bool {
        own.iter().any(|source| {
            (ron::Options::default().from_str::<Encoding>(&source.text))
                .is_ok_and(|encoding| self.record_sources.contains(encoding.id().source()))
        })
    }

    /// Adds a Ruling's declaration, if it is well formed and not declared already.
    fn ruling(&mut self, source: &Source, ruling: Ruling) {
        let id = ruling.id.as_str();
        if self.pack.rulings.contains_key(&ruling.id) {
            self.report_quoted(source, id, format!("Ruling `{id}` is declared twice"));
            return;
        }
        let problem = if ruling.options.len() < 2 {
            Some((id, "a Ruling offers at least two options".to_owned()))
        } else if let Some(twice) = ruling.options.iter().enumerate().find_map(|(i, o)| {
            let earlier = &ruling.options[..i];
            earlier.iter().any(|before| before.id == o.id).then_some(o)
        }) {
            // Point at the repeat: the option id's second quoted occurrence, as `options`
            // comes before `default` in a Ruling file.
            let message = format!("option `{}` is offered twice", twice.id);
            self.report_quoted_nth(source, twice.id.as_str(), 1, message);
            return;
        } else if let Err(error) = ruling.check_option(&ruling.default) {
            Some((
                ruling.default.as_str(),
                format!("the default is not an option: {error}"),
            ))
        } else if ruling.citations.is_empty() {
            Some((
                id,
                "a Ruling cites at least one source (ADR-0006)".to_owned(),
            ))
        } else {
            None
        };
        if let Some((quoted, message)) = problem {
            self.report_quoted(source, quoted, message);
            return;
        }
        self.pack.rulings.insert(ruling.id.clone(), ruling);
    }

    /// Reports each Ruling an encoding's predicates read that the pack does not declare,
    /// or whose option it does not offer.
    fn check_ruling_reads(&mut self, source: &Source, encoding: &Encoding) {
        let riders: Vec<&Rider> = match encoding {
            Encoding::Class(class) => class.features.iter().flat_map(|f| &f.riders).collect(),
            Encoding::Subclass(subclass) => {
                subclass.features.iter().flat_map(|f| &f.riders).collect()
            }
            Encoding::Species(e)
            | Encoding::Background(e)
            | Encoding::Feat(e)
            | Encoding::MasteryProperty(e)
            | Encoding::Spell(e) => e.features.iter().flat_map(|f| &f.riders).collect(),
        };
        let mut reads = Vec::new();
        for pred in riders.iter().filter_map(|rider| rider.when.as_ref()) {
            ruling_reads(pred, &mut reads);
        }
        for (id, option) in reads {
            match self.pack.check_ruling(id, option) {
                Err(error @ RulingError::Unknown(_)) => {
                    self.report_quoted(source, id.as_str(), error.to_string());
                }
                Err(error @ RulingError::UnknownOption { .. }) => {
                    self.report_quoted(source, option.as_str(), error.to_string());
                }
                Ok(()) => {}
            }
        }
    }

    /// Reports each feature an encoding declares unmodelled with an empty reason, or
    /// declares a second time: a Partial encoding explains each gap, once.
    fn check_unmodelled(&mut self, source: &Source, encoding: &Encoding) {
        let unmodelled = encoding.unmodelled();
        for (i, &(feature, reason)) in unmodelled.iter().enumerate() {
            let id = encoding.id();
            if feature.trim().is_empty() {
                self.report_quoted(
                    source,
                    feature,
                    format!("{id} declares a feature unmodelled without naming it"),
                );
            }
            if reason.trim().is_empty() {
                self.report_quoted(
                    source,
                    reason,
                    format!("{id} declares `{feature}` unmodelled without a reason"),
                );
            }
            let earlier = unmodelled[..i]
                .iter()
                .filter(|(f, _)| *f == feature)
                .count();
            if earlier == 1 {
                // Point at the repeat: the feature's second quoted occurrence.
                self.report_quoted_nth(
                    source,
                    feature,
                    1,
                    format!("{id} declares `{feature}` unmodelled twice"),
                );
            }
        }
    }

    fn parse<T: serde::de::DeserializeOwned>(&mut self, source: &Source) -> Option<T> {
        match ron::Options::default().from_str(&source.text) {
            Ok(value) => Some(value),
            Err(error) => {
                let start = offset(&source.text, error.span.start);
                let end = offset(&source.text, error.span.end).max(start);
                self.report(source, (start, end - start), error.code.to_string());
                None
            }
        }
    }

    fn record(&mut self, source: &'s Source, record: Record) {
        let (entry, wanted) = match &record {
            Record::Class(_) => (Entry::Class(len(&self.pack.classes)), kind::Class::NAME),
            Record::Subclass(_) => (
                Entry::Subclass(len(&self.pack.subclasses)),
                kind::Subclass::NAME,
            ),
            Record::Species(_) => (
                Entry::FeaturesDef(len(&self.pack.species)),
                kind::Species::NAME,
            ),
            Record::Background(_) => (
                Entry::FeaturesDef(len(&self.pack.backgrounds)),
                kind::Background::NAME,
            ),
            Record::Feat(_) => (Entry::FeaturesDef(len(&self.pack.feats)), kind::Feat::NAME),
            Record::MasteryProperty(_) => (
                Entry::FeaturesDef(len(&self.pack.mastery_properties)),
                kind::MasteryProperty::NAME,
            ),
            Record::Weapon(_) => (Entry::Weapon(len(&self.pack.weapons)), kind::Item::NAME),
            Record::Spell(_) => (
                Entry::FeaturesDef(len(&self.pack.spells)),
                kind::Spell::NAME,
            ),
        };
        let id = record.id().clone();
        if !self.check_id(source, &id, wanted) {
            return;
        }
        if self.pack.by_id.contains_key(&id) {
            self.report_id(source, &id, format!("{id} is defined twice"));
            return;
        }
        self.check_upstream(source, &id, record.upstream().is_some());
        if !self.record_sources.contains(id.source()) {
            self.record_sources.insert(id.source().to_owned());
        }
        self.pack.by_id.insert(id, entry);
        match record {
            Record::Class(record) => self.pack.classes.push(ClassDef {
                record,
                encoding: None,
            }),
            Record::Subclass(record) => {
                self.refer(source, &record.id, &record.class, RefKind::Class);
                self.pack.subclasses.push(SubclassDef {
                    record,
                    encoding: None,
                });
            }
            Record::Species(record) => self.pack.species.push(unencoded(record)),
            Record::Background(record) => {
                if let Some(feat) = &record.feat {
                    self.refer(source, &record.id, feat, RefKind::OriginFeat);
                }
                self.pack.backgrounds.push(unencoded(record));
            }
            Record::Feat(record) => self.pack.feats.push(unencoded(record)),
            Record::MasteryProperty(record) => {
                self.pack.mastery_properties.push(unencoded(record));
            }
            Record::Weapon(record) => {
                if let Some(property) = &record.mastery_property {
                    self.refer(source, &record.id, property, RefKind::MasteryProperty);
                }
                self.pack.weapons.push(record);
            }
            Record::Spell(record) => self.pack.spells.push(unencoded(record)),
        }
    }

    fn encoding(&mut self, source: &'s Source, encoding: Encoding) {
        match encoding {
            Encoding::Class(encoding) => {
                let id = encoding.class.clone();
                self.refer_granted_spells(source, &id, &encoding.features);
                let reviewed = encoding.reviewed;
                if !self.check_id(source, &id, kind::Class::NAME) {
                    return;
                }
                let Some(class) = self.pack.class(&id) else {
                    self.report_id(source, &id, format!("{id} encodes no loaded class record"));
                    return;
                };
                let def = &mut self.pack.classes[class.index() as usize];
                if def.encoding.is_some() {
                    self.report_id(source, &id, format!("{id} is encoded twice"));
                    return;
                }
                let upstream = def.record.upstream.as_ref().map(|u| u.hash);
                def.encoding = Some(encoding);
                self.check_reviewed(source, &id, upstream, reviewed);
            }
            Encoding::Subclass(encoding) => {
                let id = encoding.subclass.clone();
                self.refer_granted_spells(source, &id, &encoding.features);
                let reviewed = encoding.reviewed;
                if !self.check_id(source, &id, kind::Subclass::NAME) {
                    return;
                }
                let Some(subclass) = self.pack.subclass(&id) else {
                    self.report_id(
                        source,
                        &id,
                        format!("{id} encodes no loaded subclass record"),
                    );
                    return;
                };
                let def = &mut self.pack.subclasses[subclass.index() as usize];
                if def.encoding.is_some() {
                    self.report_id(source, &id, format!("{id} is encoded twice"));
                    return;
                }
                let upstream = def.record.upstream.as_ref().map(|u| u.hash);
                def.encoding = Some(encoding);
                self.check_reviewed(source, &id, upstream, reviewed);
            }
            Encoding::Species(encoding) => self.attach_features::<kind::Species>(source, encoding),
            Encoding::Background(encoding) => {
                self.attach_features::<kind::Background>(source, encoding);
            }
            Encoding::Feat(encoding) => self.attach_features::<kind::Feat>(source, encoding),
            Encoding::MasteryProperty(encoding) => {
                self.attach_features::<kind::MasteryProperty>(source, encoding);
            }
            Encoding::Spell(encoding) => {
                self.check_slot_spell_level(source, &encoding);
                self.attach_features::<kind::Spell>(source, encoding);
            }
        }
    }

    /// Notes each spell `features` of encoding `id` grants, for [`Self::check_refs`].
    fn refer_granted_spells(
        &mut self,
        source: &'s Source,
        id: &ContentId,
        features: &[LevelFeature],
    ) {
        for spell in features.iter().flat_map(|feature| &feature.spells) {
            self.refer(source, id, spell, RefKind::GrantedSpell);
        }
    }

    /// Reports a spell's encoding that spends a spell slot when its spell is not level 1:
    /// the module doc says why. A spell the pack lacks is left to [`Self::attach_features`].
    fn check_slot_spell_level(&mut self, source: &Source, encoding: &FeaturesEncoding) {
        let id = &encoding.id;
        let Some(found) = self.pack.features_def::<kind::Spell>(id) else {
            return;
        };
        let level = self.pack[found].record.level;
        let spends_slot = (encoding.features.iter())
            .flat_map(|feature| &feature.riders)
            .any(|rider| rider.costs.contains(&Cost::SpellSlot));
        if spends_slot && level != 1 {
            self.report_id(
                source,
                id,
                format!(
                    "{id} is a level-{level} spell, but its encoding spends a spell slot: the \
                     engine's slot cost and slot dice count from a level-1 slot, so only a \
                     level-1 spell may spend one"
                ),
            );
        }
    }

    /// Attaches the encoding of a species, background, feat, mastery property or spell to its
    /// record.
    fn attach_features<K: FeaturesKind>(&mut self, source: &Source, encoding: FeaturesEncoding) {
        let id = encoding.id.clone();
        let reviewed = encoding.reviewed;
        if !self.check_id(source, &id, K::NAME) {
            return;
        }
        let Some(found) = self.pack.features_def::<K>(&id) else {
            self.report_id(
                source,
                &id,
                format!("{id} encodes no loaded {} record", K::NAME),
            );
            return;
        };
        let def = &mut K::defs_mut(&mut self.pack)[found.index() as usize];
        if def.encoding.is_some() {
            self.report_id(source, &id, format!("{id} is encoded twice"));
            return;
        }
        let upstream = def.record.upstream().map(|u| u.hash);
        def.encoding = Some(encoding);
        self.check_reviewed(source, &id, upstream, reviewed);
    }

    /// Reports record `id`, in `source`, if whether it names an Upstream record disagrees
    /// with its Content ID's source: a Corpus source needs one, project-authored content
    /// (`mm5e`, ADR-0008) has none, and synthetic `tst` content may stand in for either.
    fn check_upstream(&mut self, source: &Source, id: &ContentId, has_upstream: bool) {
        match (id.source(), has_upstream) {
            (PROJECT_SOURCE, true) => self.report_id(
                source,
                id,
                format!(
                    "{id} is project-authored (source `{PROJECT_SOURCE}`), so it has no \
                     Upstream record (ADR-0031)"
                ),
            ),
            (SYNTHETIC_SOURCE | PROJECT_SOURCE, _) | (_, true) => {}
            (corpus, false) => self.report_id(
                source,
                id,
                format!(
                    "{id} is from Corpus source `{corpus}`, so it names its Upstream record \
                     (`upstream`, ADR-0031)"
                ),
            ),
        }
    }

    /// Reports an encoding of `id`, in `source`, whose `reviewed` hash does not match
    /// `upstream`, its record's Upstream record's hash: a hash on one side only, or a Stale
    /// encoding (ADR-0031). Only Content IDs and hashes are named, never record text
    /// (ADR-0028).
    fn check_reviewed(
        &mut self,
        source: &Source,
        id: &ContentId,
        upstream: Option<ContentHash>,
        reviewed: Option<ContentHash>,
    ) {
        match (upstream, reviewed) {
            (None, None) => {}
            (Some(upstream), Some(reviewed)) if upstream == reviewed => {}
            (Some(upstream), Some(reviewed)) => self.report_quoted(
                source,
                &reviewed.to_string(),
                format!(
                    "Stale encoding: {id} was reviewed against {reviewed}, but its Upstream \
                     record's hash is now {upstream} (ADR-0031)"
                ),
            ),
            (Some(_), None) => self.report_id(
                source,
                id,
                format!(
                    "{id} has an upstream hash, but its encoding has no `reviewed` hash \
                     (ADR-0031)"
                ),
            ),
            (None, Some(reviewed)) => self.report_quoted(
                source,
                &reviewed.to_string(),
                format!(
                    "{id} has a `reviewed` hash, but its record has no upstream hash \
                     (ADR-0031)"
                ),
            ),
        }
    }

    /// Notes that record `from`, in `source`, names `to` as a `kind`, for [`Self::check_refs`].
    fn refer(&mut self, source: &'s Source, from: &ContentId, to: &ContentId, kind: RefKind) {
        self.refs.push(Ref {
            source,
            from: from.clone(),
            to: to.clone(),
            kind,
        });
    }

    /// Reports each item a record names that is not in the pack as the kind it is named as.
    /// Runs once every record is loaded, so file order does not matter.
    fn check_refs(&mut self) {
        for Ref {
            source,
            from,
            to,
            kind,
        } in std::mem::take(&mut self.refs)
        {
            if !(kind.known(&self.pack, &to) && to.ruleset() == R::PREFIX) {
                let (named_as, what) = kind.named_as();
                self.report_id(
                    source,
                    &to,
                    format!("{from} has {named_as} {to}, which is not {what} in the pack"),
                );
            }
        }
    }

    /// Whether `id` has the Ruleset's prefix and the `wanted` kind; reports it if not.
    fn check_id(&mut self, source: &Source, id: &ContentId, wanted: &str) -> bool {
        if id.ruleset() != R::PREFIX {
            self.report_id(
                source,
                id,
                format!(
                    "{id} belongs to Ruleset `{}`, but this pack is `{}` (ADR-0008)",
                    id.ruleset(),
                    R::PREFIX
                ),
            );
            false
        } else if id.kind() != wanted {
            self.report_id(
                source,
                id,
                format!("{id} is a `{}`, but a `{wanted}` belongs here", id.kind()),
            );
            false
        } else {
            true
        }
    }

    /// Reports a problem with `id`, pointing at its first quoted occurrence in the source.
    fn report_id(&mut self, source: &Source, id: &ContentId, message: String) {
        self.report_quoted(source, &id.to_string(), message);
    }

    /// Reports a problem with `text`, pointing at its first quoted occurrence in the source.
    fn report_quoted(&mut self, source: &Source, text: &str, message: String) {
        self.report_quoted_nth(source, text, 0, message);
    }

    /// Reports a problem with `text`, pointing at its quoted occurrence `nth` (from 0) in
    /// the source, or at its start if there are fewer.
    fn report_quoted_nth(&mut self, source: &Source, text: &str, nth: usize, message: String) {
        let quoted = format!("\"{text}\"");
        let span = source
            .text
            .match_indices(&quoted)
            .nth(nth)
            .map_or((0, 0), |(at, _)| (at, quoted.len()));
        self.report(source, span, message);
    }

    fn report(&mut self, source: &Source, span: (usize, usize), message: String) {
        self.diagnostics.push(Diagnostic {
            message,
            file: NamedSource::new(&source.name, source.text.clone()),
            span: span.into(),
        });
    }
}

/// The source of project-authored content (ADR-0008), which has no Upstream record.
const PROJECT_SOURCE: &str = "mm5e";

/// The source of synthetic fixtures (ADR-0028), which stand in for project-authored and
/// Corpus content alike, so may name an Upstream record or not.
const SYNTHETIC_SOURCE: &str = "tst";

/// Every `(Ruling, option)` that `pred` can read, in order.
fn ruling_reads<'p>(pred: &'p Pred, reads: &mut Vec<(&'p RulingId, &'p RulingOptionId)>) {
    match pred {
        Pred::Fact(_) => {}
        Pred::Ruling(id, option) => reads.push((id, option)),
        Pred::All(preds) | Pred::Any(preds) => {
            for pred in preds {
                ruling_reads(pred, reads);
            }
        }
        Pred::Not(pred) => ruling_reads(pred, reads),
    }
}

/// A record's definition before its encoding is attached.
fn unencoded<T>(record: T) -> FeaturesDef<T> {
    FeaturesDef {
        record,
        encoding: None,
    }
}

fn len<T>(items: &[T]) -> u32 {
    u32::try_from(items.len()).expect("a pack holds fewer than 2³² items of a kind")
}

/// The byte offset of a 1-based line and column (in characters) in `text`, clamped to its end.
fn offset(text: &str, at: ron::error::Position) -> usize {
    let line_start: usize = text
        .split_inclusive('\n')
        .take(at.line.saturating_sub(1))
        .map(str::len)
        .sum();
    let line = &text[line_start.min(text.len())..];
    line_start
        + line
            .char_indices()
            .nth(at.col.saturating_sub(1))
            .map_or(line.len(), |(i, _)| i)
}
