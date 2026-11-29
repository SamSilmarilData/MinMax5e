//! Compiling a Build into a Combat Kit, split into Kit Shape and Kit Params, with Kit Labels
//! beside them (ADR-0047).
//!
//! Compile reads the active Rulings through a recorder (ADR-0052). Each half of the kit
//! keeps the Rulings read while deciding it, with the option each had, and its fingerprint
//! covers those alone: a Ruling read to decide a rider that changes which attacks exist
//! or which steps are legal (one that offers an attack, grants advantage, or is applied as
//! a step of its own because it is optional, limited or costly) enters the `ShapeKey`;
//! one read to decide a rider whose numbers fold into a row's damage enters the
//! `ParamsFp`.

use mm_core::effect::{Cost, Fact, Grant, Limit, Op, Pred, Rider, Spellcasting, Stage};
use mm_core::kind::{self, Kind};
use mm_core::records::{DiceTerm, WeaponRecord};
use mm_core::{
    AbilityScores, Build, BuildError, ContentId, Fp, FpHasher, Refresh, ResourceDecl, Ruleset,
    RulingError, RulingId, RulingOptionId, RulingSet,
};
use mm_dice::Pmf;
use mm_load::{FeaturesKind, Pack};

use crate::turn::{MAX_RIDERS, MAX_SLOT_LEVEL};

/// A Build compiled for evaluation: its structure and its numbers, with names to show
/// them by.
#[derive(Debug, Clone, PartialEq)]
pub struct CombatKit {
    pub shape: KitShape,
    pub params: KitParams,
    pub labels: KitLabels,
}

/// What to call the rows and riders of a [`KitShape`] when showing a Turn Plan. Neither
/// fingerprint covers them: they change no result (ADR-0047 amendment).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KitLabels {
    /// One per row of the shape: how its attack is made.
    pub rows: Vec<String>,
    /// One per rider of the shape: the feature that grants it.
    pub riders: Vec<String>,
}

impl KitLabels {
    /// The name of row `row`, or its index if it has none.
    pub fn row(&self, row: u8) -> String {
        self.rows
            .get(usize::from(row))
            .cloned()
            .unwrap_or_else(|| format!("row {row}"))
    }

    /// The name of rider `rider`, or its index if it has none.
    pub fn rider(&self, rider: u8) -> String {
        self.riders
            .get(usize::from(rider))
            .cloned()
            .unwrap_or_else(|| format!("rider {rider}"))
    }
}

/// What decides which turn states exist and which steps are legal (architecture §2.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KitShape {
    /// Attacks one Attack action grants (at least 1).
    pub attacks_per_action: u8,
    /// The ways the character can attack, one row each.
    pub rows: Vec<RowShape>,
    /// The riders applied as steps of their own after a roll resolves, because applying
    /// them is a choice, is limited or has a cost. Rows name the ones their rolls trigger.
    pub riders: Vec<RiderShape>,
    pub slots: SlotShape,
    /// The Rulings read while deciding the shape, each with the option it had.
    pub rulings: RulingSet,
}

/// One attack row's structure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowShape {
    pub source: AttackSource,
    /// The row a crit with this row offers immediately after it, if any.
    pub crit_offers: Option<u8>,
    /// The riders of the [`KitShape`], by index, that this row's rolls can trigger.
    pub riders: Vec<u8>,
    /// Whether a hit with this row grants advantage on the next attack roll, this turn or
    /// the next (a Vex-like mastery property).
    pub hit_grants_advantage: bool,
}

/// A rider applied as a step of its own: when it is triggered, and what limits and costs
/// it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RiderShape {
    /// The outcome that triggers it: a hit (crits included), a crit or a miss.
    pub on: Stage,
    /// Whether applying it is the Policy's choice. One that is not must be applied to
    /// every roll it is triggered by, while its limit allows.
    pub optional: bool,
    pub limit: Option<Limit>,
    pub costs: Vec<Cost>,
}

/// The spell slots the kit can spend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotShape {
    /// Slots at each level when the fight starts: entry `level − 1`, up to level
    /// [`MAX_SLOT_LEVEL`].
    pub per_level: Vec<u8>,
    /// The most slots one turn may spend: the Ruleset's spend cap (1 under the 2024
    /// one-slot rule).
    pub spend_cap_per_turn: u8,
    /// The rest that restores spent slots: the Ruleset's refresh point (a long rest for
    /// 2024 spell slots). Sustained mode restores them at the Adventuring Day Model's
    /// short rests only if it is [`Refresh::ShortRest`].
    pub refresh: Refresh,
}

/// No slots. Their refresh point is then moot, so it is a long rest.
impl Default for SlotShape {
    fn default() -> SlotShape {
        SlotShape {
            per_level: Vec::new(),
            spend_cap_per_turn: 0,
            refresh: Refresh::LongRest,
        }
    }
}

/// What lets an attack be made (ADR-0012).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackSource {
    /// An attack made as part of the Attack action.
    AttackAction,
    /// A Bonus Action attack a crit offers, taken immediately after it or not at all.
    BonusActionAfterCrit,
}

/// The numbers evaluated over a Kit Shape: one entry per row of the shape.
#[derive(Debug, Clone, PartialEq)]
pub struct KitParams {
    pub rows: Vec<RowParams>,
    /// One entry per rider of the shape.
    pub riders: Vec<RiderParams>,
    /// The Rulings read while working out the numbers, each with the option it had.
    pub rulings: RulingSet,
}

/// One attack row's numbers (ADR-0047): the roll, and each outcome's Damage Distribution.
/// The backward pass reads their moments; the forward pass, the distributions themselves.
#[derive(Debug, Clone, PartialEq)]
pub struct RowParams {
    pub to_hit: i32,
    /// The lowest natural roll that crits.
    pub crit_on: i32,
    /// The damage of a miss, such as Graze damage.
    pub miss: Pmf,
    /// The damage of a hit that is not a crit.
    pub hit: Pmf,
    /// The damage of a crit.
    pub crit: Pmf,
}

/// The damage one rider of the shape adds.
#[derive(Debug, Clone, PartialEq)]
pub struct RiderParams {
    /// Entry 0 for a rider that spends no spell slot; otherwise entry `level − 1` for a
    /// slot of that level, one per level the kit's slots have.
    pub by_level: Vec<OutcomeDamage>,
}

/// Damage by the outcome of the roll it is applied to.
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeDamage {
    pub miss: Pmf,
    pub hit: Pmf,
    pub crit: Pmf,
}

/// Why a Build does not compile.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CompileError {
    #[error(transparent)]
    Build(#[from] BuildError),
    #[error("the Build is for Ruleset `{build}`, but the pack is `{pack}`")]
    WrongRuleset { build: String, pack: &'static str },
    #[error("{id} is not a {kind} in the pack")]
    NotInPack { kind: &'static str, id: ContentId },
    #[error("{0} has no encoding, so its mechanics are unknown (ADR-0002)")]
    Unencoded(ContentId),
    #[error("{feature} has a rider the engine cannot run yet: {reason}")]
    UnsupportedRider {
        feature: String,
        reason: &'static str,
    },
    #[error(transparent)]
    Ruling(#[from] RulingError),
    #[error("{class}'s spell slot table {reason}")]
    SlotTable { class: ContentId, reason: String },
    #[error(
        "the Build has spell slots from both {0} and {1}; multiclass slots are not encoded yet"
    )]
    MulticlassSlots(ContentId, ContentId),
    #[error("the Build has spell slots, but Ruleset `{0}` declares no `spell-slot` resource")]
    NoSlotResource(&'static str),
    #[error(
        "the Build has {0} riders that apply as steps of their own; the engine runs at most {MAX_RIDERS}"
    )]
    TooManyRiders(usize),
}

/// Compiles `build` against `pack`, under the options `rulings` chooses and the pack's
/// defaults for the rest.
///
/// # Errors
/// If the Build is not for `R`, names content the pack lacks or has not encoded, or gains
/// a rider the engine cannot run yet; or if `rulings` names a Ruling the pack lacks, or an
/// option its Ruling does not offer, whether or not the Build reads it.
pub fn compile<R: Ruleset>(
    pack: &Pack<R>,
    build: &Build,
    rulings: &RulingSet,
) -> Result<CombatKit, CompileError> {
    let mut recorder = Recorder {
        active: Active::new(pack, rulings)?,
        shape: RulingSet::default(),
        params: RulingSet::default(),
    };
    let ruleset = build.ruleset()?;
    if ruleset != R::PREFIX {
        return Err(CompileError::WrongRuleset {
            build: ruleset.to_owned(),
            pack: R::PREFIX,
        });
    }

    let mut gained = Gained::default();
    let slots = gain_class_levels(pack, build, &mut gained)?;
    gained.add_features_of::<R, kind::Species>(pack, &build.species)?;
    gained.add_features_of::<R, kind::Background>(pack, &build.background)?;
    gained.add_features_of::<R, kind::Feat>(pack, &build.origin_feat)?;
    for feat in &build.feats {
        gained.add_features_of::<R, kind::Feat>(pack, feat)?;
    }
    let weapon_id = &build.loadout.main_hand;
    let weapon = &pack[pack
        .weapon(weapon_id)
        .ok_or_else(|| not_in_pack::<kind::Item>(weapon_id))?];
    // With Weapon Mastery, the weapon's mastery property joins its attacks. The Loadout
    // holds one weapon, so what the property grants is the Build's.
    if let Some(property) = weapon
        .mastery_property
        .as_ref()
        .filter(|_| gained.weapon_mastery)
    {
        gained.add_features_of::<R, kind::MasteryProperty>(pack, property)?;
    }

    // `build.ruleset()` has checked there is at least one level.
    let proficiency = i32::try_from(2 + (build.level() - 1) / 4).unwrap_or(i32::MAX);
    let ability = AbilityScores::modifier(build.abilities.str);
    let attack = |source| Attack {
        weapon,
        source,
        proficiency,
        ability,
    };

    // Row 0 is the Attack action, and the only one: the relation catalogue's declarations
    // rest on that (`mm_testkit::relations`, premise 3). A crit-gated Bonus Action attack,
    // if any rider offers one, is row `BONUS_ROW`, with the same weapon.
    let offered_by = gained
        .riders
        .iter()
        .position(|rider| rider.effect == Op::BonusActionAttack)
        .map(|index| &gained.rider_features[index]);
    let mut attacks = vec![attack(AttackSource::AttackAction)];
    let mut row_labels = vec!["attack".to_owned()];
    if let Some(feature) = offered_by {
        attacks.push(attack(AttackSource::BonusActionAfterCrit));
        row_labels.push(format!("Bonus Action attack ({feature})"));
    }

    // The riders applied as steps of their own, in the order they were gained.
    let (stepped, rider_labels): (Vec<&Rider>, Vec<String>) = gained
        .riders
        .iter()
        .zip(&gained.rider_features)
        .filter(|(rider, _)| is_stepped(rider))
        .map(|(rider, feature)| (rider, feature.clone()))
        .unzip();
    if stepped.len() > MAX_RIDERS {
        return Err(CompileError::TooManyRiders(stepped.len()));
    }

    let (shape_rows, param_rows) = recorder.rows(&attacks, &gained.riders, &stepped);
    // A stepped rider's numbers are the same for every row: the rows share the weapon and
    // its ability.
    let rider_params = stepped
        .iter()
        .map(|rider| attacks[0].rider_params(rider, slots.per_level.len()))
        .collect();

    Ok(CombatKit {
        shape: KitShape {
            attacks_per_action: gained.attacks_per_action,
            rows: shape_rows,
            riders: stepped
                .iter()
                .map(|rider| RiderShape {
                    on: rider.on,
                    optional: rider.optional,
                    limit: rider.limit,
                    costs: rider.costs.clone(),
                })
                .collect(),
            slots,
            rulings: recorder.shape,
        },
        params: KitParams {
            rows: param_rows,
            riders: rider_params,
            rulings: recorder.params,
        },
        labels: KitLabels {
            rows: row_labels,
            riders: rider_labels,
        },
    })
}

/// Adds the features each class level of `build` grants to `gained`, and returns the
/// spell slots its spellcasting class gives.
fn gain_class_levels<R: Ruleset>(
    pack: &Pack<R>,
    build: &Build,
    gained: &mut Gained,
) -> Result<SlotShape, CompileError> {
    let mut casting: Option<(&ContentId, &Spellcasting)> = None;
    for (index, class_id) in build.levels.iter().enumerate() {
        let class = pack
            .class(class_id)
            .ok_or_else(|| not_in_pack::<kind::Class>(class_id))?;
        let encoding = pack[class]
            .encoding
            .as_ref()
            .ok_or_else(|| CompileError::Unencoded(class_id.clone()))?;
        let class_level = build.class_level(index);
        for feature in &encoding.features {
            if usize::from(feature.level) == class_level {
                gained.add(&feature.name, &feature.riders, &feature.grants)?;
            }
        }
        if let Some(spellcasting) = &encoding.spellcasting {
            match casting {
                Some((other, _)) if other != class_id => {
                    return Err(CompileError::MulticlassSlots(
                        other.clone(),
                        class_id.clone(),
                    ));
                }
                _ => casting = Some((class_id, spellcasting)),
            }
        }
    }
    Ok(match casting {
        Some((class, spellcasting)) => {
            let levels = build.levels.iter().filter(|id| *id == class).count();
            slot_shape::<R>(class, spellcasting, levels)?
        }
        None => SlotShape::default(),
    })
}

/// The slots `spellcasting` gives at class level `levels`, spent under `R`'s spend cap.
fn slot_shape<R: Ruleset>(
    class: &ContentId,
    spellcasting: &Spellcasting,
    levels: usize,
) -> Result<SlotShape, CompileError> {
    let table_error = |reason: String| CompileError::SlotTable {
        class: class.clone(),
        reason,
    };
    let per_level = spellcasting
        .slots
        .get(levels - 1)
        .ok_or_else(|| table_error(format!("has no row for class level {levels}")))?;
    if per_level.len() > MAX_SLOT_LEVEL {
        return Err(table_error(format!(
            "lists {} slot levels, past level {MAX_SLOT_LEVEL}",
            per_level.len()
        )));
    }
    let decl = R::resources()
        .into_iter()
        .find(|decl| decl.name == ResourceDecl::SPELL_SLOT)
        .ok_or(CompileError::NoSlotResource(R::PREFIX))?;
    Ok(SlotShape {
        per_level: per_level.clone(),
        spend_cap_per_turn: decl.spend_cap_per_turn,
        refresh: decl.refresh,
    })
}

/// Whether `rider` is applied as a step of its own after a roll, rather than folded into
/// the row's damage: a damage rider that is the player's choice, limited or costly.
fn is_stepped(rider: &Rider) -> bool {
    let damage = match rider.effect {
        Op::FlatDamage(_)
        | Op::ProficiencyBonusDamage
        | Op::AbilityModifierDamage
        | Op::SlotDice { .. } => true,
        Op::MinimumDieRoll(_) | Op::BonusActionAttack | Op::AdvantageOnNextAttack => false,
    };
    damage && (rider.optional || rider.limit.is_some() || !rider.costs.is_empty())
}

/// Whether a rider changes which attacks exist or which steps are legal, so the Rulings
/// its predicate reads decide the shape; otherwise they decide numbers. A rider is
/// structural when applying it changes the [`KitShape`] (a [`RowShape`]'s `crit_offers`,
/// `riders` or `hit_grants_advantage`) rather than a [`RowParams`]; one that changes both
/// must count as structural.
fn decides_shape(rider: &Rider) -> bool {
    if is_stepped(rider) {
        return true;
    }
    match rider.effect {
        Op::BonusActionAttack | Op::AdvantageOnNextAttack => true,
        Op::FlatDamage(_)
        | Op::ProficiencyBonusDamage
        | Op::AbilityModifierDamage
        | Op::MinimumDieRoll(_)
        | Op::SlotDice { .. } => false,
    }
}

/// The active option of every Ruling: the one the Ruling Set chooses, or the default.
struct Active<'a, R> {
    pack: &'a Pack<R>,
    chosen: &'a RulingSet,
}

impl<'a, R: Ruleset> Active<'a, R> {
    /// Checks that every Ruling `chosen` names is in the pack and offers that option.
    fn new(pack: &'a Pack<R>, chosen: &'a RulingSet) -> Result<Self, RulingError> {
        for (id, option) in &chosen.chosen {
            pack.check_ruling(id, option)?;
        }
        Ok(Active { pack, chosen })
    }

    /// The active option of Ruling `id`.
    ///
    /// # Panics
    /// If the pack does not declare `id`. Loading checks every Ruling an encoding reads.
    fn option(&self, id: &RulingId) -> &'a RulingOptionId {
        if let Some(option) = self.chosen.chosen.get(id) {
            return option;
        }
        let ruling = self.pack.ruling(id);
        &ruling
            .expect("the pack declares every Ruling its encodings read")
            .default
    }
}

/// The active Rulings, and those read so far by each half of the kit (ADR-0052).
struct Recorder<'a, R> {
    active: Active<'a, R>,
    shape: RulingSet,
    params: RulingSet,
}

impl<R: Ruleset> Recorder<'_, R> {
    /// The shape and params of each of `attacks`: which of `riders` apply to it, with the
    /// `stepped` ones named by index and the rest folded into its numbers.
    fn rows(
        &mut self,
        attacks: &[Attack<'_>],
        riders: &[Rider],
        stepped: &[&Rider],
    ) -> (Vec<RowShape>, Vec<RowParams>) {
        let mut shape_rows = Vec::new();
        let mut param_rows = Vec::new();
        for attack in attacks {
            let applying: Vec<&Rider> = riders
                .iter()
                .filter(|rider| self.applies(attack, rider))
                .collect();
            let crit_offers = applying
                .iter()
                .any(|rider| rider.effect == Op::BonusActionAttack)
                .then_some(BONUS_ROW);
            let riders = (0..)
                .zip(stepped)
                .filter(|(_, rider)| applying.iter().any(|a| std::ptr::eq(*a, **rider)))
                .map(|(index, _)| index)
                .collect();
            shape_rows.push(RowShape {
                source: attack.source,
                crit_offers,
                riders,
                hit_grants_advantage: applying
                    .iter()
                    .any(|rider| rider.effect == Op::AdvantageOnNextAttack),
            });
            let folded: Vec<&Rider> = applying
                .into_iter()
                .filter(|rider| !is_stepped(rider))
                .collect();
            param_rows.push(attack.params(&folded));
        }
        (shape_rows, param_rows)
    }

    /// Whether `rider` applies to `attack`. The Rulings its predicate reads are recorded
    /// against the half of the kit the rider decides.
    fn applies(&mut self, attack: &Attack<'_>, rider: &Rider) -> bool {
        let Some(pred) = &rider.when else {
            return true;
        };
        let read = if decides_shape(rider) {
            &mut self.shape
        } else {
            &mut self.params
        };
        attack.holds(
            pred,
            &mut Reader {
                active: &self.active,
                read,
            },
        )
    }
}

/// Reads Rulings for one half of the kit, recording each one read (ADR-0052).
struct Reader<'r, 'a, R> {
    active: &'r Active<'a, R>,
    read: &'r mut RulingSet,
}

impl<R: Ruleset> Reader<'_, '_, R> {
    /// Whether Ruling `id`'s active option is `option`; records the read.
    fn is(&mut self, id: &RulingId, option: &RulingOptionId) -> bool {
        let active = self.active.option(id);
        self.read.chosen.insert(id.clone(), active.clone());
        active == option
    }
}

/// The row of the crit-gated Bonus Action attack, when the kit has one: the second, after
/// the Attack action's.
const BONUS_ROW: u8 = 1;

fn not_in_pack<K: Kind>(id: &ContentId) -> CompileError {
    CompileError::NotInPack {
        kind: K::NAME,
        id: id.clone(),
    }
}

/// Everything the Build's features grant, gathered before the rows are built.
#[derive(Debug)]
struct Gained {
    riders: Vec<Rider>,
    /// The feature each of `riders` came from, by name.
    rider_features: Vec<String>,
    attacks_per_action: u8,
    weapon_mastery: bool,
}

impl Default for Gained {
    fn default() -> Self {
        Gained {
            riders: Vec::new(),
            rider_features: Vec::new(),
            attacks_per_action: 1,
            weapon_mastery: false,
        }
    }
}

impl Gained {
    /// Adds the features of the species, background, feat or mastery property `id`.
    fn add_features_of<R: Ruleset, K: FeaturesKind>(
        &mut self,
        pack: &Pack<R>,
        id: &ContentId,
    ) -> Result<(), CompileError> {
        let found = pack
            .features_def::<K>(id)
            .ok_or_else(|| not_in_pack::<K>(id))?;
        let encoding = pack[found]
            .encoding
            .as_ref()
            .ok_or_else(|| CompileError::Unencoded(id.clone()))?;
        for feature in &encoding.features {
            self.add(&feature.name, &feature.riders, &feature.grants)?;
        }
        Ok(())
    }

    /// Adds one feature, checking that the engine can run its riders.
    fn add(
        &mut self,
        feature: &str,
        riders: &[Rider],
        grants: &[Grant],
    ) -> Result<(), CompileError> {
        for rider in riders {
            supported(rider).map_err(|reason| CompileError::UnsupportedRider {
                feature: feature.to_owned(),
                reason,
            })?;
            self.riders.push(rider.clone());
            self.rider_features.push(feature.to_owned());
        }
        for grant in grants {
            match *grant {
                Grant::ExtraAttack(attacks) => {
                    self.attacks_per_action = self.attacks_per_action.max(attacks);
                }
                Grant::WeaponMastery => self.weapon_mastery = true,
            }
        }
        Ok(())
    }
}

/// Whether the engine can run `rider`, and if not, why.
fn supported(rider: &Rider) -> Result<(), &'static str> {
    let plain = !rider.optional && rider.limit.is_none() && rider.costs.is_empty();
    match rider.effect {
        Op::FlatDamage(_) | Op::ProficiencyBonusDamage | Op::AbilityModifierDamage => {
            if !rider.costs.is_empty() && !rider.optional {
                Err("a rider with a cost is the player's choice, so it is optional")
            } else {
                Ok(())
            }
        }
        Op::SlotDice { .. } => {
            if !rider.costs.contains(&Cost::SpellSlot) {
                Err("slot dice grow with the slot spent, so the rider costs a spell slot")
            } else if !rider.optional {
                Err("a rider with a cost is the player's choice, so it is optional")
            } else {
                Ok(())
            }
        }
        Op::MinimumDieRoll(_) => match (rider.on, plain) {
            (_, false) => Err(
                "a minimum die roll changes the weapon's own dice, so it cannot \
                 be optional, limited or costly",
            ),
            (Stage::AttackHit, true) => Ok(()),
            (Stage::AttackCrit | Stage::AttackMiss, true) => {
                Err("a minimum die roll runs on AttackHit only, which covers crits")
            }
        },
        Op::BonusActionAttack => match (rider.on, rider.optional) {
            _ if rider.limit.is_some() || !rider.costs.is_empty() => Err(
                "an offered attack takes no limit or cost of its own; its Bonus Action is implied",
            ),
            (Stage::AttackCrit, true) => Ok(()),
            (Stage::AttackCrit, false) => {
                Err("an offered attack is the player's choice, so it is optional")
            }
            (Stage::AttackHit | Stage::AttackMiss, _) => {
                Err("only a crit can offer a Bonus Action attack yet")
            }
        },
        Op::AdvantageOnNextAttack => match (rider.on, plain) {
            (Stage::AttackHit, true) => Ok(()),
            (_, false) => Err(
                "advantage on the next attack cannot be optional, limited or \
                 costly yet",
            ),
            (Stage::AttackCrit | Stage::AttackMiss, true) => {
                Err("advantage on the next attack is granted on AttackHit only, which covers crits")
            }
        },
    }
}

/// One attack row before its numbers are worked out.
#[derive(Debug, Clone, Copy)]
struct Attack<'a> {
    weapon: &'a WeaponRecord,
    source: AttackSource,
    proficiency: i32,
    ability: i32,
}

impl Attack<'_> {
    /// Whether `pred` holds for this attack. `All` and `Any` stop once the answer is known,
    /// so `rulings` records only the Rulings that decided it.
    fn holds<R: Ruleset>(&self, pred: &Pred, rulings: &mut Reader<'_, '_, R>) -> bool {
        match pred {
            Pred::Fact(Fact::WeaponProperty(property)) => self.weapon.properties.contains(property),
            Pred::Fact(Fact::AttackAction) => self.source == AttackSource::AttackAction,
            Pred::Ruling(id, option) => rulings.is(id, option),
            Pred::All(preds) => preds.iter().all(|p| self.holds(p, rulings)),
            Pred::Any(preds) => preds.iter().any(|p| self.holds(p, rulings)),
            Pred::Not(pred) => !self.holds(pred, rulings),
        }
    }

    /// The row's numbers, with `riders` (those whose predicates hold) applied.
    fn params(&self, riders: &[&Rider]) -> RowParams {
        // The weapon's dice plus the ability modifier on a hit; a crit doubles the dice,
        // not the flat damage.
        let mut flat = FlatDamage {
            miss: 0,
            hit: self.ability,
            crit: self.ability,
        };
        let mut minimum_roll = 1;
        for rider in riders {
            let amount = match rider.effect {
                Op::FlatDamage(amount) => amount,
                Op::ProficiencyBonusDamage => self.proficiency,
                Op::AbilityModifierDamage => self.ability,
                Op::MinimumDieRoll(roll) => {
                    minimum_roll = minimum_roll.max(roll);
                    continue;
                }
                Op::BonusActionAttack | Op::AdvantageOnNextAttack => continue,
                Op::SlotDice { .. } => unreachable!("slot dice cost a slot, so they are stepped"),
            };
            match rider.on {
                Stage::AttackMiss => flat.miss += amount,
                Stage::AttackHit => {
                    flat.hit += amount;
                    flat.crit += amount;
                }
                Stage::AttackCrit => flat.crit += amount,
            }
        }
        let die = Pmf::die(self.weapon.damage.sides)
            .at_least(i32::try_from(minimum_roll).unwrap_or(i32::MAX));
        let count = self.weapon.damage.count;
        RowParams {
            to_hit: self.ability + self.proficiency,
            crit_on: 20,
            miss: Pmf::point(flat.miss),
            hit: die.sum_of(count).shift(flat.hit),
            crit: die.sum_of(count * 2).shift(flat.crit),
        }
    }
    /// The damage a stepped rider adds, at each slot level of the kit's `slot_levels` if
    /// it costs a slot, or once if not.
    fn rider_params(&self, rider: &Rider, slot_levels: usize) -> RiderParams {
        let flat = |amount| OutcomeDamage {
            miss: Pmf::point(amount),
            hit: Pmf::point(amount),
            crit: Pmf::point(amount),
        };
        let at_level = |level: u32| match rider.effect {
            Op::FlatDamage(amount) => flat(amount),
            Op::ProficiencyBonusDamage => flat(self.proficiency),
            Op::AbilityModifierDamage => flat(self.ability),
            Op::SlotDice {
                dice,
                per_level_above_1,
            } => {
                let roll = |doubling: u32| {
                    let dice_of = |term: DiceTerm, count: u32| {
                        Pmf::die(term.sides).sum_of(term.count * count * doubling)
                    };
                    dice_of(dice, 1).convolve(&dice_of(per_level_above_1, level - 1))
                };
                OutcomeDamage {
                    miss: roll(1),
                    hit: roll(1),
                    crit: roll(2),
                }
            }
            Op::MinimumDieRoll(_) | Op::BonusActionAttack | Op::AdvantageOnNextAttack => {
                unreachable!("only damage riders are stepped")
            }
        };
        let levels = if rider.costs.contains(&Cost::SpellSlot) {
            1..=u32::try_from(slot_levels).unwrap_or(0)
        } else {
            1..=1
        };
        RiderParams {
            by_level: levels.map(at_level).collect(),
        }
    }
}

/// The flat damage each attack outcome adds to its dice.
#[derive(Debug, Clone, Copy)]
struct FlatDamage {
    miss: i32,
    hit: i32,
    crit: i32,
}

impl CombatKit {
    /// Every Ruling the kit read, shape and params together, each with its option.
    pub fn rulings_read(&self) -> RulingSet {
        let both = self
            .shape
            .rulings
            .chosen
            .iter()
            .chain(&self.params.rulings.chosen);
        RulingSet {
            chosen: both
                .map(|(id, option)| (id.clone(), option.clone()))
                .collect(),
        }
    }
}

impl KitShape {
    /// The `ShapeKey`: a fingerprint of everything in the shape, the Rulings it read
    /// included. Equal shapes give equal keys.
    pub fn key(&self) -> Fp {
        let mut h = FpHasher::new("mm-engine/ShapeKey/5");
        hash_rulings(&mut h, &self.rulings);
        h.u64(u64::from(self.attacks_per_action))
            .u64(self.rows.len() as u64);
        for row in &self.rows {
            h.str(match row.source {
                AttackSource::AttackAction => "attack-action",
                AttackSource::BonusActionAfterCrit => "bonus-action-after-crit",
            });
            // 0 for no offer, else the offered row plus one.
            h.u64(row.crit_offers.map_or(0, |offered| u64::from(offered) + 1));
            h.u64(row.riders.len() as u64);
            for &rider in &row.riders {
                h.u64(rider.into());
            }
            h.u64(row.hit_grants_advantage.into());
        }
        h.u64(self.riders.len() as u64);
        for rider in &self.riders {
            h.str(match rider.on {
                Stage::AttackHit => "hit",
                Stage::AttackCrit => "crit",
                Stage::AttackMiss => "miss",
            })
            .u64(rider.optional.into())
            .str(match rider.limit {
                None => "no-limit",
                Some(Limit::OncePerTurn) => "once-per-turn",
            })
            .u64(rider.costs.len() as u64);
            for cost in &rider.costs {
                h.str(match cost {
                    Cost::BonusAction => "bonus-action",
                    Cost::SpellSlot => "spell-slot",
                });
            }
        }
        h.u64(self.slots.per_level.len() as u64);
        for &slots in &self.slots.per_level {
            h.u64(slots.into());
        }
        h.u64(self.slots.spend_cap_per_turn.into());
        h.str(match self.slots.refresh {
            Refresh::ShortRest => "short-rest",
            Refresh::LongRest => "long-rest",
        });
        h.finish()
    }
}

impl KitParams {
    /// The `ParamsFp`: a fingerprint of every number in the params, floats by their bits,
    /// and of the Rulings they read. Equal params give equal fingerprints: each damage term
    /// enters as its support and the mass at every total in it.
    pub fn fp(&self) -> Fp {
        let mut h = FpHasher::new("mm-engine/ParamsFp/5");
        hash_rulings(&mut h, &self.rulings);
        h.u64(self.rows.len() as u64);
        for row in &self.rows {
            h.i64(row.to_hit.into()).i64(row.crit_on.into());
            for damage in [&row.miss, &row.hit, &row.crit] {
                hash_pmf(&mut h, damage);
            }
        }
        h.u64(self.riders.len() as u64);
        for rider in &self.riders {
            h.u64(rider.by_level.len() as u64);
            for damage in &rider.by_level {
                for pmf in [&damage.miss, &damage.hit, &damage.crit] {
                    hash_pmf(&mut h, pmf);
                }
            }
        }
        h.finish()
    }
}

/// Hashes a damage term: its support and the mass at every total in it.
fn hash_pmf(h: &mut FpHasher, damage: &Pmf) {
    let (lo, hi) = damage.support();
    h.i64(lo.into()).i64(hi.into());
    for total in lo..=hi {
        h.u64(damage.prob(total).to_bits());
    }
}

/// Hashes the Rulings read, in id order, each with its option.
fn hash_rulings(h: &mut FpHasher, rulings: &RulingSet) {
    h.u64(rulings.chosen.len() as u64);
    for (id, option) in &rulings.chosen {
        h.str(id.as_str()).str(option.as_str());
    }
}
