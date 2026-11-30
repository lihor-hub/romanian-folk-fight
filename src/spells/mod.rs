//! Static spell identity and validated caster operations shared by combat and saves.
//! Knowledge is explicit: positive magic alone never trains an NPC.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::character::{Attributes, stats};

pub struct SpellsPlugin;

impl Plugin for SpellsPlugin {
    fn build(&self, _app: &mut App) {}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(usize)]
pub enum SpellId {
    #[serde(rename = "descantec-de-foc")]
    DescantecDeFoc = 0,
}

impl SpellId {
    pub const ALL: [Self; 1] = [Self::DescantecDeFoc];

    pub fn definition(self) -> &'static SpellDefinition {
        &CATALOG[self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpellDefinition {
    pub id: SpellId,
    pub name: &'static str,
    pub action_id: &'static str,
    /// None uses the shared ASCII fallback; never load a nonexistent asset.
    pub pictogram_asset: Option<&'static str>,
    pub mana_cost: i32,
    pub min_magie: u32,
    /// Metadata only: no spell storefront is registered.
    pub price: u32,
    pub effect: SpellEffect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellEffect {
    DirectDamage { flat: i32, per_magic: i32 },
}

impl SpellDefinition {
    pub const ALL: &'static [Self] = &CATALOG;

    /// Guard halves before armor. No weapon bonus, hit roll or critical roll.
    pub fn damage(self, effective_magic: u32, armor: i32, guarding: bool) -> i32 {
        let SpellEffect::DirectDamage { flat, per_magic } = self.effect;
        let raw = i64::from(flat) + i64::from(per_magic) * i64::from(effective_magic);
        let guarded = if guarding { raw / 2 } else { raw };
        (guarded - i64::from(armor)).clamp(1, i64::from(i32::MAX)) as i32
    }
}

pub static CATALOG: [SpellDefinition; 1] = [SpellDefinition {
    id: SpellId::DescantecDeFoc,
    name: "Descântec de foc",
    action_id: "cast-descantec-de-foc",
    pictogram_asset: None,
    mana_cost: 5,
    min_magie: 1,
    price: 0,
    effect: SpellEffect::DirectDamage {
        flat: 6,
        per_magic: 2,
    },
}];

pub const MANA_REST_RESTORE: i32 = 10;

/// Stable rejection precedence: live duel, knowledge, base/effective magic,
/// pool validity, affordability, then semantic restriction. ECS phase gates
/// (ended, wrong turn, busy) run before this read-only engine preflight.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastRejection {
    /// No live transactional duel: ended/dead actors OR invalid canonical
    /// arena bounds/order/minimum separation. Never a spell reach-band limit.
    NotLiveDuel,
    WrongTurn,
    Busy,
    UnknownSpell,
    InsufficientMagic,
    InvalidCasterState,
    InsufficientMana,
    Restricted,
}

impl CastRejection {
    pub fn reason(self, spell: SpellId) -> String {
        match self {
            Self::NotLiveDuel => "Lupta s-a încheiat.".into(),
            Self::WrongTurn => "Nu e rândul tău.".into(),
            Self::Busy => "Se așteaptă finalizarea acțiunii precedente.".into(),
            Self::UnknownSpell => "Vrajă necunoscută.".into(),
            Self::InsufficientMagic => format!(
                "Magie insuficientă (nevoie {}).",
                spell.definition().min_magie
            ),
            Self::InvalidCasterState => "Stare de mana invalidă.".into(),
            Self::InsufficientMana => format!(
                "Mana insuficientă (nevoie {}).",
                spell.definition().mana_cost
            ),
            Self::Restricted => "Efect: vrăji blocate.".into(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CastContext {
    pub live: bool,
    pub base_magic: u32,
    pub effective_magic: u32,
    pub mana: Mana,
    pub known: KnownSpells,
    pub restricted: bool,
}

pub fn validate_cast(spell: SpellId, context: CastContext) -> Result<(), CastRejection> {
    if !context.live {
        return Err(CastRejection::NotLiveDuel);
    }
    if !context.known.contains(spell) {
        return Err(CastRejection::UnknownSpell);
    }
    let definition = spell.definition();
    if context.base_magic == 0 || context.effective_magic < definition.min_magie {
        return Err(CastRejection::InsufficientMagic);
    }
    let base = Attributes {
        magie: context.base_magic,
        ..default()
    };
    if context.mana.max != stats::max_mana(&base)
        || !(0..=context.mana.max).contains(&context.mana.current)
    {
        return Err(CastRejection::InvalidCasterState);
    }
    if context.mana.current < definition.mana_cost {
        return Err(CastRejection::InsufficientMana);
    }
    if context.restricted {
        return Err(CastRejection::Restricted);
    }
    Ok(())
}

#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct KnownSpells(u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KnowledgeError {
    Duplicate(SpellId),
}

impl KnownSpells {
    pub const EMPTY: Self = Self(0);
    pub const FIRE: Self = Self(1 << SpellId::DescantecDeFoc as usize);

    pub fn from_ids(ids: impl IntoIterator<Item = SpellId>) -> Result<Self, KnowledgeError> {
        let mut known = Self::default();
        for id in ids {
            if known.contains(id) {
                return Err(KnowledgeError::Duplicate(id));
            }
            known.0 |= 1 << id as usize;
        }
        Ok(known)
    }

    pub fn contains(self, id: SpellId) -> bool {
        self.0 & (1 << id as usize) != 0
    }

    pub fn ids(self) -> impl Iterator<Item = SpellId> {
        SpellId::ALL
            .into_iter()
            .filter(move |id| self.contains(*id))
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }
}

#[derive(Component, Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Mana {
    pub current: i32,
    pub max: i32,
}

impl Mana {
    pub fn full(attributes: &Attributes) -> Self {
        let max = stats::max_mana(attributes);
        Self { current: max, max }
    }

    /// Returns actual recovery, never spends or increases capacity.
    pub fn recover(&mut self, amount: i32) -> i32 {
        let recovered = amount
            .max(0)
            .min(self.max.saturating_sub(self.current).max(0));
        self.current += recovered;
        recovered
    }
}

/// Between-fight player state. Capacity is derived, not separately persisted.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CasterState {
    pub current_mana: i32,
    pub known: KnownSpells,
}

impl CasterState {
    pub fn new_hero(attributes: &Attributes) -> Self {
        if attributes.magie == 0 {
            Self::default()
        } else {
            Self {
                current_mana: stats::max_mana(attributes),
                known: KnownSpells::FIRE,
            }
        }
    }

    /// Legacy casters gain access, not free mana. Legacy noncasters stay empty.
    pub fn migrated(attributes: &Attributes) -> Self {
        Self {
            current_mana: 0,
            ..Self::new_hero(attributes)
        }
    }

    pub fn validate(self, attributes: &Attributes) -> bool {
        (0..=stats::max_mana(attributes)).contains(&self.current_mana)
            && (attributes.magie > 0 || self.known.is_empty())
    }

    /// Allocation never tops up mana. The first magic investment trains fire.
    pub fn attributes_changed(&mut self, old: &Attributes, new: &Attributes) {
        if new.magie == 0 {
            *self = Self::default();
        } else {
            if old.magie == 0 {
                self.known = KnownSpells::FIRE;
            }
            self.current_mana = self.current_mana.clamp(0, stats::max_mana(new));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_catalog_registers_every_stable_identity() {
        assert_eq!(
            CATALOG.len(),
            SpellId::ALL.len(),
            "fire spell is missing from canonical catalog"
        );
        for (index, definition) in CATALOG.iter().enumerate() {
            assert_eq!(definition.id as usize, index);
            assert_eq!(SpellId::ALL[index], definition.id);
            assert_eq!(definition.action_id, "cast-descantec-de-foc");
            assert_eq!(definition.mana_cost, 5);
            assert_eq!(definition.min_magie, 1);
        }
    }

    #[test]
    fn spells_starting_knowledge_respects_real_noncasters() {
        for magie in [0, 1, 5] {
            let attributes = Attributes { magie, ..default() };
            let caster = CasterState::new_hero(&attributes);
            assert_eq!(caster.current_mana, 10 * magie as i32);
            assert_eq!(caster.known.contains(SpellId::DescantecDeFoc), magie > 0);
            assert_eq!(caster.known.is_empty(), magie == 0);
        }
    }

    #[test]
    fn spells_cast_preflight_is_read_only_and_has_stable_precedence() {
        let spell = SpellId::DescantecDeFoc;
        let ready = CastContext {
            live: true,
            base_magic: 1,
            effective_magic: 1,
            mana: Mana {
                current: 5,
                max: 10,
            },
            known: KnownSpells::FIRE,
            restricted: false,
        };
        assert_eq!(validate_cast(spell, ready), Ok(()));
        for (context, expected) in [
            (
                CastContext {
                    live: false,
                    known: default(),
                    ..ready
                },
                CastRejection::NotLiveDuel,
            ),
            (
                CastContext {
                    known: default(),
                    effective_magic: 0,
                    ..ready
                },
                CastRejection::UnknownSpell,
            ),
            (
                CastContext {
                    base_magic: 0,
                    ..ready
                },
                CastRejection::InsufficientMagic,
            ),
            (
                CastContext {
                    effective_magic: 0,
                    restricted: true,
                    ..ready
                },
                CastRejection::InsufficientMagic,
            ),
            (
                CastContext {
                    mana: Mana {
                        current: -1,
                        max: 10,
                    },
                    ..ready
                },
                CastRejection::InvalidCasterState,
            ),
            (
                CastContext {
                    mana: Mana {
                        current: 11,
                        max: 10,
                    },
                    ..ready
                },
                CastRejection::InvalidCasterState,
            ),
            (
                CastContext {
                    mana: Mana {
                        current: 4,
                        max: 10,
                    },
                    restricted: true,
                    ..ready
                },
                CastRejection::InsufficientMana,
            ),
            (
                CastContext {
                    restricted: true,
                    ..ready
                },
                CastRejection::Restricted,
            ),
        ] {
            let before = (context.mana, context.known);
            assert_eq!(validate_cast(spell, context), Err(expected));
            assert_eq!((context.mana, context.known), before);
        }
    }

    #[test]
    fn spells_fire_damage_halves_before_armor_and_saturates() {
        let fire = *SpellId::DescantecDeFoc.definition();
        assert_eq!(fire.damage(5, 0, false), 16);
        assert_eq!(fire.damage(5, 3, true), 5);
        assert_eq!(fire.damage(1, i32::MAX, false), 1);
        assert_eq!(fire.damage(u32::MAX, i32::MIN, false), i32::MAX);
        assert_eq!(fire.damage(u32::MAX, i32::MAX, true), i32::MAX);
    }

    #[test]
    fn spells_mana_rest_and_attribute_changes_never_gift_current_mana() {
        let mut mana = Mana {
            current: 7,
            max: 10,
        };
        assert_eq!(mana.recover(MANA_REST_RESTORE), 3);
        assert_eq!(mana.recover(MANA_REST_RESTORE), 0);
        assert_eq!(Mana::default().recover(MANA_REST_RESTORE), 0);
        let zero = Attributes::default();
        let one = Attributes { magie: 1, ..zero };
        let five = Attributes { magie: 5, ..zero };
        let mut caster = CasterState::default();
        caster.attributes_changed(&zero, &one);
        assert_eq!(caster, CasterState::migrated(&one));
        caster.current_mana = 3;
        caster.attributes_changed(&one, &five);
        assert_eq!(caster.current_mana, 3);
        caster.attributes_changed(&five, &zero);
        assert_eq!(caster, CasterState::default());
        assert!(
            !CasterState {
                current_mana: 1,
                ..default()
            }
            .validate(&zero)
        );
        assert!(
            !CasterState {
                known: KnownSpells::FIRE,
                ..default()
            }
            .validate(&zero)
        );
    }

    #[test]
    fn spells_capacity_is_base_derived_and_safe_at_extreme_magic() {
        let attributes = Attributes {
            magie: u32::MAX,
            ..default()
        };
        assert_eq!(stats::max_mana(&attributes), i32::MAX);
        assert_eq!(Mana::full(&attributes).max, i32::MAX);
    }

    #[test]
    fn spells_knowledge_rejects_duplicates_and_keeps_catalog_order() {
        let id = SpellId::DescantecDeFoc;
        assert_eq!(
            KnownSpells::from_ids([id, id]),
            Err(KnowledgeError::Duplicate(id))
        );
        assert_eq!(
            KnownSpells::from_ids([id])
                .unwrap()
                .ids()
                .collect::<Vec<_>>(),
            vec![id]
        );
        assert!(serde_json::from_str::<SpellId>("\"forged-fire\"").is_err());
        assert_eq!(serde_json::to_string(&id).unwrap(), "\"descantec-de-foc\"");
    }
}
