//! Read-only summaries and pure, allow-listed persistence conversion.
//!
//! The owner advances effects; this module never owns a clock. Persistence
//! accepts state/IDs only, resolves definitions from trusted source code, and
//! returns a fully validated replacement owner atomically. This is NOT a save
//! schema/version or a loader for arbitrary effect definitions.

use serde::{Deserialize, Serialize};

use super::effects::{
    ActiveEffects, Duration, EffectCheckpoint, EffectDefinition, EffectError, EffectId, EffectScope,
};
use super::position::CombatSide;

/// Immutable display projection, not another remaining-duration authority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectSummary {
    pub instance: super::effects::InstanceId,
    pub effect: EffectId,
    pub source: CombatSide,
    pub target: CombatSide,
    pub label: &'static str,
    pub pictogram: &'static str,
    /// A font-safe, non-colour fallback shape even without loaded image assets.
    pub shape: &'static str,
    pub remaining: Duration,
}

impl EffectSummary {
    pub fn duration_text(&self) -> String {
        match self.remaining {
            Duration::Actions(1) => "1 acțiune".into(),
            Duration::Actions(actions) => format!("{actions} acțiuni"),
            Duration::UntilRemoved => "până la eliminare".into(),
        }
    }

    pub fn line(&self) -> String {
        format!("{} · {}", self.label, self.duration_text())
    }
}

/// Preserves application order. Repeated reads/rebuilds never expire anything.
pub fn effect_summaries(effects: &ActiveEffects, target: CombatSide) -> Vec<EffectSummary> {
    effects
        .on(target)
        .map(|effect| EffectSummary {
            instance: effect.id,
            effect: effect.definition.id,
            source: effect.source,
            target: effect.target,
            label: effect.definition.presentation.label,
            pictogram: effect.definition.presentation.pictogram,
            shape: match effect.definition.presentation.pictogram {
                "block" => "[]",
                "buff" => "+",
                "debuff" => "-",
                "movement-lock" => "!",
                _ => "*",
            },
            remaining: effect.remaining,
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersistenceError {
    UnknownEffect,
    NotAllowed(EffectId),
    FightLocal(EffectId),
    DefinitionMismatch(EffectId),
    InvalidRegistry,
    InvalidState(EffectError),
}

/// Trusted, immutable code catalog plus an independent persistence allow-list.
/// Static slices intentionally cannot come directly from a deserialized Vec.
/// IDs bind code-defined semantics, not authenticated provenance.
#[derive(Debug, Clone, Copy)]
pub struct EffectRegistry {
    definitions: &'static [EffectDefinition],
    allowed: &'static [EffectId],
}

impl Default for EffectRegistry {
    fn default() -> Self {
        // Production intentionally permits no persistent gameplay effect yet.
        Self {
            definitions: &[super::effects::GUARD, super::effects::TAUNT_HIT_PENALTY],
            allowed: &[],
        }
    }
}

impl EffectRegistry {
    pub fn new(
        definitions: &'static [EffectDefinition],
        allowed: &'static [EffectId],
    ) -> Result<Self, PersistenceError> {
        ActiveEffects::restore(&EffectCheckpoint::default(), definitions)
            .map_err(PersistenceError::InvalidState)?;
        let registry = Self {
            definitions,
            allowed,
        };
        for (index, id) in allowed.iter().enumerate() {
            if allowed[..index].contains(id) {
                return Err(PersistenceError::InvalidRegistry);
            }
            let definition = registry.definition(id.0)?;
            if definition.scope != EffectScope::BetweenFights {
                return Err(PersistenceError::FightLocal(*id));
            }
        }
        Ok(registry)
    }

    fn definition(self, id: &str) -> Result<EffectDefinition, PersistenceError> {
        self.definitions
            .iter()
            .copied()
            .find(|definition| definition.id.0 == id)
            .ok_or(PersistenceError::UnknownEffect)
    }

    fn max_instances(self) -> Result<usize, PersistenceError> {
        self.allowed.iter().try_fold(0usize, |capacity, id| {
            let max = match self.definition(id.0)?.stack {
                super::effects::StackPolicy::Stack { max } => max as usize,
                super::effects::StackPolicy::Refresh | super::effects::StackPolicy::Replace => 1,
            };
            capacity
                .checked_add(
                    max.checked_mul(2)
                        .ok_or(PersistenceError::InvalidRegistry)?,
                )
                .ok_or(PersistenceError::InvalidRegistry)
        })
    }

    fn permitted(self, definition: EffectDefinition) -> Result<(), PersistenceError> {
        if definition.scope != EffectScope::BetweenFights {
            return Err(PersistenceError::FightLocal(definition.id));
        }
        if !self.allowed.contains(&definition.id) {
            return Err(PersistenceError::NotAllowed(definition.id));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PersistentSide {
    Player,
    Enemy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PersistentDuration {
    Actions(u32),
    UntilRemoved,
}

impl From<CombatSide> for PersistentSide {
    fn from(side: CombatSide) -> Self {
        match side {
            CombatSide::Player => Self::Player,
            CombatSide::Enemy => Self::Enemy,
        }
    }
}
impl From<PersistentSide> for CombatSide {
    fn from(side: PersistentSide) -> Self {
        match side {
            PersistentSide::Player => Self::Player,
            PersistentSide::Enemy => Self::Enemy,
        }
    }
}
impl From<Duration> for PersistentDuration {
    fn from(duration: Duration) -> Self {
        match duration {
            Duration::Actions(actions) => Self::Actions(actions),
            Duration::UntilRemoved => Self::UntilRemoved,
        }
    }
}
impl From<PersistentDuration> for Duration {
    fn from(duration: PersistentDuration) -> Self {
        match duration {
            PersistentDuration::Actions(actions) => Self::Actions(actions),
            PersistentDuration::UntilRemoved => Self::UntilRemoved,
        }
    }
}

/// State-only record: no modifiers, definitions, policies or presentation input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistentEffectInstance {
    pub id: u64,
    pub effect_id: String,
    pub source: PersistentSide,
    pub target: PersistentSide,
    pub remaining: PersistentDuration,
    pub application_order: u64,
    pub renewed_at: u64,
}

/// A pure conversion value for a future save adapter; no RunSnapshot changes.
/// The sequence preserves gaps left by refresh/removal, preventing reused IDs.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersistentEffectSnapshot {
    pub sequence: u64,
    pub instances: Vec<PersistentEffectInstance>,
}

impl PersistentEffectSnapshot {
    /// Rejects forbidden effects rather than silently dropping them.
    pub fn capture(
        effects: &ActiveEffects,
        registry: EffectRegistry,
    ) -> Result<Self, PersistenceError> {
        for effect in effects.iter() {
            let definition = registry.definition(effect.definition.id.0)?;
            if definition != effect.definition {
                return Err(PersistenceError::DefinitionMismatch(definition.id));
            }
            registry.permitted(definition)?;
        }
        let checkpoint = effects.checkpoint();
        // Ensure every successful export is importable under the same catalog,
        // including sequence exhaustion and the owner's reconstruction rules.
        ActiveEffects::restore(&checkpoint, registry.definitions)
            .map_err(PersistenceError::InvalidState)?;
        Ok(Self {
            sequence: checkpoint.sequence,
            instances: checkpoint
                .instances
                .into_iter()
                .map(|state| PersistentEffectInstance {
                    id: state.id.0,
                    effect_id: state.effect.0.into(),
                    source: state.source.into(),
                    target: state.target.into(),
                    remaining: state.remaining.into(),
                    application_order: state.application_order,
                    renewed_at: state.renewed_at,
                })
                .collect(),
        })
    }

    /// Validates everything before returning a replacement; no partial owner is
    /// published and the caller's current owner is never mutated on failure.
    pub fn restore(&self, registry: EffectRegistry) -> Result<ActiveEffects, PersistenceError> {
        // Bound the additional reconstruction allocation by code-declared
        // policy before copying any untrusted instance records.
        if self.instances.len() > registry.max_instances()? {
            return Err(PersistenceError::InvalidState(
                EffectError::InvalidRestoration,
            ));
        }
        let instances = self
            .instances
            .iter()
            .map(|state| {
                let definition = registry.definition(&state.effect_id)?;
                registry.permitted(definition)?;
                Ok(super::effects::EffectState {
                    id: super::effects::InstanceId(state.id),
                    effect: definition.id,
                    source: state.source.into(),
                    target: state.target.into(),
                    remaining: state.remaining.into(),
                    application_order: state.application_order,
                    renewed_at: state.renewed_at,
                })
            })
            .collect::<Result<Vec<_>, PersistenceError>>()?;
        ActiveEffects::restore(
            &EffectCheckpoint {
                sequence: self.sequence,
                instances,
            },
            registry.definitions,
        )
        .map_err(PersistenceError::InvalidState)
    }
}

/// All dynamic fixtures are compiled out of production. No real persistent
/// ability/balance catalog is introduced by #162.
#[cfg(any(test, feature = "review"))]
pub(crate) mod fixtures {
    use super::*;
    use crate::character::AttributeKind;
    use crate::combat::effects::{
        ActionRestriction, GUARD, PresentationIdentity, StackPolicy, Stat, StatModifier,
    };

    pub const PERSISTENT_BUFF: EffectDefinition = EffectDefinition {
        id: EffectId("fixture-persistent-buff"),
        duration: Duration::Actions(3),
        stack: StackPolicy::Stack { max: 2 },
        modifiers: &[StatModifier {
            stat: Stat::Attribute(AttributeKind::Atac),
            amount: 2,
        }],
        presentation: PresentationIdentity {
            label: "Avânt",
            pictogram: "buff",
        },
        scope: EffectScope::BetweenFights,
        ..GUARD
    };
    pub const PERSISTENT_DEBUFF: EffectDefinition = EffectDefinition {
        id: EffectId("fixture-persistent-debuff"),
        duration: Duration::UntilRemoved,
        modifiers: &[StatModifier {
            stat: Stat::Attribute(AttributeKind::Aparare),
            amount: -1,
        }],
        restrictions: &[ActionRestriction::Movement],
        presentation: PresentationIdentity {
            label: "Imobilizat",
            pictogram: "debuff",
        },
        scope: EffectScope::BetweenFights,
        ..GUARD
    };
    pub const FIGHT_BUFF: EffectDefinition = EffectDefinition {
        id: EffectId("review-fight-buff"),
        scope: EffectScope::FightLocal,
        ..PERSISTENT_BUFF
    };
    pub const FIGHT_DEBUFF: EffectDefinition = EffectDefinition {
        id: EffectId("review-fight-debuff"),
        duration: Duration::Actions(3),
        scope: EffectScope::FightLocal,
        ..PERSISTENT_DEBUFF
    };
    #[cfg(test)]
    pub const DEFINITIONS: &[EffectDefinition] = &[GUARD, PERSISTENT_BUFF, PERSISTENT_DEBUFF];
    #[cfg(test)]
    pub const ALLOWED: &[EffectId] = &[PERSISTENT_BUFF.id, PERSISTENT_DEBUFF.id];

    #[cfg(test)]
    pub fn registry() -> EffectRegistry {
        EffectRegistry::new(DEFINITIONS, ALLOWED).unwrap()
    }
}

#[cfg(test)]
mod tests {
    use super::super::effects::{
        GUARD, GUARD_ID, InstanceId, TAUNT_HIT_PENALTY, TAUNT_HIT_PENALTY_ID,
    };
    use super::fixtures::*;
    use super::*;
    use CombatSide::{Enemy, Player};

    #[test]
    fn taunt_summary_catalog_scope_and_persistence_alias_rejection() {
        let mut owner = ActiveEffects::default();
        owner.apply(TAUNT_HIT_PENALTY, Enemy, Player).unwrap();
        let before = owner.checkpoint();
        for _ in 0..8 {
            let summaries = effect_summaries(&owner, Player);
            assert_eq!(summaries.len(), 1);
            assert_eq!(
                (summaries[0].line(), summaries[0].shape),
                ("Batjocorit · 1 acțiune".into(), "-")
            );
            assert_eq!(owner.checkpoint(), before);
        }
        let registry = EffectRegistry::default();
        assert!(registry.allowed.is_empty());
        assert_eq!(
            registry.definition(TAUNT_HIT_PENALTY_ID.0),
            Ok(TAUNT_HIT_PENALTY)
        );
        assert_eq!(
            PersistentEffectSnapshot::capture(&owner, registry),
            Err(PersistenceError::FightLocal(TAUNT_HIT_PENALTY_ID))
        );
        let injected = PersistentEffectSnapshot {
            sequence: 1,
            instances: vec![PersistentEffectInstance {
                id: 1,
                effect_id: TAUNT_HIT_PENALTY_ID.0.into(),
                source: PersistentSide::Enemy,
                target: PersistentSide::Player,
                remaining: PersistentDuration::Actions(1),
                application_order: 1,
                renewed_at: 1,
            }],
        };
        assert_eq!(
            injected.restore(registry),
            // Existing ingress capacity guard runs before per-entry scope:
            // the production allow-list is empty, so maximum instances is0.
            Err(PersistenceError::InvalidState(
                super::super::effects::EffectError::InvalidRestoration
            ))
        );
        assert!(matches!(
            EffectRegistry::new(&[TAUNT_HIT_PENALTY], &[TAUNT_HIT_PENALTY_ID]),
            Err(PersistenceError::FightLocal(TAUNT_HIT_PENALTY_ID))
        ));
        // Even a bypassed test registry cannot give this ID persistent scope.
        let forged_registry = EffectRegistry {
            definitions: &[TAUNT_HIT_PENALTY],
            allowed: &[TAUNT_HIT_PENALTY_ID],
        };
        assert_eq!(
            injected.restore(forged_registry),
            Err(PersistenceError::FightLocal(TAUNT_HIT_PENALTY_ID))
        );
        assert_eq!(owner.checkpoint(), before);
        for alias in [
            EffectDefinition {
                scope: EffectScope::BetweenFights,
                ..TAUNT_HIT_PENALTY
            },
            EffectDefinition {
                modifiers: &[],
                ..TAUNT_HIT_PENALTY
            },
        ] {
            assert_eq!(
                owner.validate_application(alias, Player),
                Err(super::super::effects::EffectError::DefinitionConflict(
                    TAUNT_HIT_PENALTY_ID
                ))
            );
            assert_eq!(
                owner.apply(alias, Player, Player),
                Err(super::super::effects::EffectError::DefinitionConflict(
                    TAUNT_HIT_PENALTY_ID
                ))
            );
            assert!(
                EffectRegistry::new(
                    if alias.scope == EffectScope::BetweenFights {
                        &[EffectDefinition {
                            scope: EffectScope::BetweenFights,
                            ..TAUNT_HIT_PENALTY
                        }]
                    } else {
                        &[EffectDefinition {
                            modifiers: &[],
                            ..TAUNT_HIT_PENALTY
                        }]
                    },
                    &[]
                )
                .is_err()
            );
            assert_eq!(owner.checkpoint(), before);
        }
    }

    #[test]
    fn summaries_keep_order_shape_romanian_label_and_duration_without_ticks() {
        let mut effects = ActiveEffects::default();
        effects.apply(GUARD, Player, Player).unwrap();
        effects.apply(FIGHT_BUFF, Enemy, Player).unwrap();
        effects.apply(FIGHT_DEBUFF, Enemy, Enemy).unwrap();
        let before = effects.clone();
        let summaries = effect_summaries(&effects, Player);
        assert_eq!(
            summaries
                .iter()
                .map(|summary| (
                    summary.instance,
                    summary.label,
                    summary.shape,
                    summary.duration_text()
                ))
                .collect::<Vec<_>>(),
            vec![
                (InstanceId(1), "Apărare", "[]", "1 acțiune".into()),
                (InstanceId(2), "Avânt", "+", "3 acțiuni".into())
            ]
        );
        assert_eq!(effect_summaries(&effects, Enemy)[0].shape, "-");
        assert_eq!(summaries[0].line(), "Apărare · 1 acțiune");
        for _ in 0..5 {
            assert_eq!(effect_summaries(&effects, Player), summaries);
        }
        assert_eq!(effects, before);
    }

    #[test]
    fn persistent_fixture_round_trip_preserves_order_durations_and_counter_history() {
        let mut effects = ActiveEffects::default();
        effects.apply(PERSISTENT_BUFF, Enemy, Player).unwrap();
        effects.apply(PERSISTENT_DEBUFF, Player, Enemy).unwrap();
        effects.apply(PERSISTENT_BUFF, Player, Player).unwrap();
        // A valid non-full duration and a sequence gap from removed history.
        let mut checkpoint = effects.checkpoint();
        checkpoint.sequence = 8;
        checkpoint.instances[0].remaining = Duration::Actions(1);
        checkpoint.instances[1].renewed_at = 6;
        effects = ActiveEffects::restore(&checkpoint, DEFINITIONS).unwrap();
        let before = effects.clone();
        let snapshot = PersistentEffectSnapshot::capture(&effects, registry()).unwrap();
        let json = serde_json::to_string(&snapshot).unwrap();
        assert!(
            !json.contains("modifiers")
                && !json.contains("presentation")
                && !json.contains("definitions")
        );
        let decoded: PersistentEffectSnapshot = serde_json::from_str(&json).unwrap();
        let mut restored = decoded.restore(registry()).unwrap();
        assert_eq!(restored.checkpoint(), checkpoint);
        assert_eq!(
            effect_summaries(&effects, Player),
            effect_summaries(&restored, Player)
        );
        assert_eq!(
            effect_summaries(&restored, Enemy)[0].duration_text(),
            "până la eliminare"
        );
        assert_eq!(
            PersistentEffectSnapshot::capture(&restored, registry()).unwrap(),
            snapshot
        );
        restored.apply(PERSISTENT_DEBUFF, Enemy, Enemy).unwrap();
        assert_eq!(
            restored.checkpoint().sequence,
            9,
            "refresh must continue after captured sequence gaps"
        );
        restored.apply(GUARD, Player, Player).unwrap();
        assert_eq!(restored.on(Player).last().unwrap().id, InstanceId(10));
        assert_eq!(effects, before);
    }

    #[test]
    fn persistence_rejects_guard_unknown_unallowed_and_definition_mismatch() {
        let mut effects = ActiveEffects::default();
        effects.apply(PERSISTENT_BUFF, Player, Player).unwrap();
        let snapshot = PersistentEffectSnapshot::capture(&effects, registry()).unwrap();
        let not_allowed = EffectRegistry::new(DEFINITIONS, &[PERSISTENT_DEBUFF.id]).unwrap();
        assert_eq!(
            PersistentEffectSnapshot::capture(&effects, not_allowed),
            Err(PersistenceError::NotAllowed(PERSISTENT_BUFF.id))
        );
        assert_eq!(
            snapshot.restore(not_allowed),
            Err(PersistenceError::NotAllowed(PERSISTENT_BUFF.id))
        );
        let mut unknown = snapshot.clone();
        unknown.instances[0].effect_id = "unregistered".into();
        assert_eq!(
            unknown.restore(registry()),
            Err(PersistenceError::UnknownEffect)
        );
        effects.apply(GUARD, Player, Player).unwrap();
        let before = effects.clone();
        assert_eq!(
            PersistentEffectSnapshot::capture(&effects, registry()),
            Err(PersistenceError::FightLocal(GUARD_ID)),
            "never silently drop Guard and keep the permitted buff"
        );
        let mut guard = snapshot;
        guard.instances[0].effect_id = GUARD_ID.0.into();
        guard.instances[0].remaining = PersistentDuration::Actions(1);
        assert_eq!(
            guard.restore(registry()),
            Err(PersistenceError::FightLocal(GUARD_ID))
        );
        assert!(
            guard.restore(EffectRegistry::default()).is_err(),
            "production allow-list stays empty"
        );
        assert_eq!(effects, before);
        let mut conflicting = ActiveEffects::default();
        conflicting
            .apply(
                EffectDefinition {
                    modifiers: &[],
                    ..PERSISTENT_BUFF
                },
                Player,
                Player,
            )
            .unwrap();
        assert_eq!(
            PersistentEffectSnapshot::capture(&conflicting, registry()),
            Err(PersistenceError::DefinitionMismatch(PERSISTENT_BUFF.id))
        );
    }

    #[test]
    fn snapshot_restore_rejects_global_operation_collisions() {
        const OTHER: EffectDefinition = EffectDefinition {
            id: EffectId("fixture-other-refresh"),
            ..PERSISTENT_DEBUFF
        };
        let registry = EffectRegistry::new(
            &[PERSISTENT_DEBUFF, OTHER],
            &[PERSISTENT_DEBUFF.id, OTHER.id],
        )
        .unwrap();
        for second in [PERSISTENT_DEBUFF, OTHER] {
            let mut current = ActiveEffects::default();
            current.apply(PERSISTENT_DEBUFF, Player, Player).unwrap();
            current.apply(second, Enemy, Enemy).unwrap();
            let before = current.clone();
            let valid = PersistentEffectSnapshot::capture(&current, registry).unwrap();
            assert_eq!(
                valid.restore(registry).unwrap().checkpoint(),
                current.checkpoint(),
                "own birth renewal and opposite targets are valid"
            );
            for (name, renewal) in [("two renewals", 3), ("renewal versus another birth", 2)] {
                let mut malformed = valid.clone();
                malformed.sequence = 3;
                malformed.instances[0].renewed_at = renewal;
                if renewal == 3 {
                    malformed.instances[1].renewed_at = 3;
                }
                let replacement = malformed.restore(registry);
                let rejected = replacement
                    == Err(PersistenceError::InvalidState(
                        EffectError::InvalidRestoration,
                    ));
                if let Ok(replacement) = replacement {
                    current = replacement;
                }
                assert!(
                    rejected,
                    "{name}: {second:?} must not produce a replacement"
                );
                assert_eq!(
                    current, before,
                    "{name}: failed import cannot partially replace owner"
                );
            }
        }
    }

    #[test]
    fn snapshot_restore_validates_full_state_before_any_replacement() {
        let mut current = ActiveEffects::default();
        current.apply(PERSISTENT_BUFF, Player, Player).unwrap();
        current.apply(PERSISTENT_BUFF, Player, Player).unwrap();
        let valid = PersistentEffectSnapshot::capture(&current, registry()).unwrap();
        let before = current.clone();
        type Mutation = fn(&mut PersistentEffectSnapshot);
        let invalid: &[(&str, Mutation)] = &[
            ("zero id", |state| state.instances[0].id = 0),
            ("duplicate id", |state| state.instances[1].id = 1),
            ("bad order", |state| state.instances.reverse()),
            ("duplicate order", |state| {
                state.instances[1].application_order = 1
            }),
            ("sequence overflow", |state| state.sequence = u64::MAX),
            ("stale sequence", |state| state.sequence = 1),
            ("zero remaining", |state| {
                state.instances[0].remaining = PersistentDuration::Actions(0)
            }),
            ("too much remaining", |state| {
                state.instances[0].remaining = PersistentDuration::Actions(4)
            }),
            ("wrong duration kind", |state| {
                state.instances[0].remaining = PersistentDuration::UntilRemoved
            }),
            ("invalid renewal", |state| state.instances[0].renewed_at = 2),
            ("stack overflow", |state| {
                let mut extra = state.instances[1].clone();
                extra.id = 3;
                extra.application_order = 3;
                extra.renewed_at = 3;
                state.sequence = 3;
                state.instances.push(extra);
            }),
            ("catalog capacity", |state| {
                let extra = state.instances[0].clone();
                state.instances.resize(100, extra);
            }),
        ];
        for (name, mutate) in invalid {
            let mut malformed = valid.clone();
            mutate(&mut malformed);
            let replacement = malformed.restore(registry());
            assert!(replacement.is_err(), "{name}");
            if let Ok(replacement) = replacement {
                current = replacement;
            }
            assert_eq!(
                current, before,
                "{name} cannot partially replace the current owner"
            );
        }
    }

    #[test]
    fn serialized_state_cannot_supply_definitions_modifiers_or_invalid_sides() {
        let mut effects = ActiveEffects::default();
        effects.apply(PERSISTENT_BUFF, Player, Player).unwrap();
        let snapshot = PersistentEffectSnapshot::capture(&effects, registry()).unwrap();
        let payload = serde_json::to_value(snapshot).unwrap();
        let mut definition = payload.clone();
        definition["definitions"] = serde_json::json!([]);
        assert!(serde_json::from_value::<PersistentEffectSnapshot>(definition).is_err());
        let mut modifiers = payload.clone();
        modifiers["instances"][0]["modifiers"] =
            serde_json::json!([{"stat": "armor", "amount": 999}]);
        assert!(serde_json::from_value::<PersistentEffectSnapshot>(modifiers).is_err());
        let mut invalid_side = payload.clone();
        invalid_side["instances"][0]["target"] = serde_json::json!("spectator");
        assert!(serde_json::from_value::<PersistentEffectSnapshot>(invalid_side).is_err());
        let mut invalid_duration = payload;
        invalid_duration["instances"][0]["remaining"] = serde_json::json!({"seconds": 12});
        assert!(serde_json::from_value::<PersistentEffectSnapshot>(invalid_duration).is_err());
    }

    #[test]
    fn registry_requires_unique_known_code_definitions_and_allowlist_ids() {
        assert!(EffectRegistry::new(&[PERSISTENT_BUFF, PERSISTENT_BUFF], ALLOWED).is_err());
        assert!(
            EffectRegistry::new(DEFINITIONS, &[PERSISTENT_BUFF.id, PERSISTENT_BUFF.id]).is_err()
        );
        assert!(EffectRegistry::new(DEFINITIONS, &[EffectId("unknown")]).is_err());
        assert!(
            EffectRegistry::new(
                &[EffectDefinition {
                    duration: Duration::Actions(2),
                    ..GUARD
                }],
                &[]
            )
            .is_err()
        );
        assert_eq!(
            PersistentEffectSnapshot::default()
                .restore(EffectRegistry::default())
                .unwrap()
                .checkpoint(),
            EffectCheckpoint::default()
        );
    }

    #[test]
    fn guard_cannot_become_persistent_even_if_explicitly_allowlisted() {
        assert_eq!(
            EffectRegistry::new(&[GUARD], &[GUARD_ID]).unwrap_err(),
            PersistenceError::FightLocal(GUARD_ID)
        );
    }
}
