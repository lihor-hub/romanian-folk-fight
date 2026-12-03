//! Deterministic, duel-local ownership of temporary combat state (#161).
//!
//! One `ActiveEffects` belongs to a duel, not to a screen or animation. Instances
//! are visited in original application order. Refresh keeps that order and the
//! instance ID, but renews a private application watermark. Only the resolver
//! captures/advances an affected-fighter action boundary: after a resolved action,
//! older instances on that fighter lose one action; applications/refreshes during
//! the action do not. An OutOfStamina rejection is not such a boundary, even
//! though ECS passes the turn. Opponent actions, pauses and presentation never tick.
//!
//! Definitions are immutable data, not callbacks or feature-specific timers.
//! Rejected operations return typed errors without mutation. Read-only queries
//! are the handoff to #162; this module implements neither UI nor persistence.

use super::position::CombatSide;
use crate::character::{AttributeKind, Attributes};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectId(pub &'static str);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstanceId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Duration {
    /// Positive number of affected-fighter resolved actions remaining.
    Actions(u32),
    UntilRemoved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackPolicy {
    Stack { max: u32 },
    Refresh,
    Replace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectScope {
    FightLocal,
    BetweenFights,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stat {
    Attribute(AttributeKind),
    DamageBonus,
    Armor,
    /// Additive percentage points after the legacy base hit-chance clamp.
    HitChance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatModifier {
    pub stat: Stat,
    pub amount: i32,
}

/// Semantic restrictions, independent of palette layout and button identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionRestriction {
    Movement,
    Strikes,
    Taunts,
    Spells,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PresentationIdentity {
    pub label: &'static str,
    pub pictogram: &'static str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectDefinition {
    pub id: EffectId,
    pub duration: Duration,
    pub stack: StackPolicy,
    pub modifiers: &'static [StatModifier],
    pub restrictions: &'static [ActionRestriction],
    pub curable: bool,
    /// Incoming definition IDs this effect prevents on its target.
    pub grants_immunity: &'static [EffectId],
    pub presentation: PresentationIdentity,
    pub scope: EffectScope,
}

pub const GUARD_ID: EffectId = EffectId("guard");

/// The existing Guard: no new balance values, modifiers or cure behavior.
pub const GUARD: EffectDefinition = EffectDefinition {
    id: GUARD_ID,
    duration: Duration::Actions(1),
    stack: StackPolicy::Refresh,
    modifiers: &[],
    restrictions: &[],
    curable: false,
    grants_immunity: &[],
    presentation: PresentationIdentity {
        label: "Apărare",
        pictogram: "block",
    },
    scope: EffectScope::FightLocal,
};

pub const TAUNT_HIT_PENALTY_ID: EffectId = EffectId("taunt-hit-penalty");
pub const TAUNT_HIT_PENALTY_PERCENT: i32 = 20;

/// One completed action of the affected fighter, refreshed rather than stacked.
pub const TAUNT_HIT_PENALTY: EffectDefinition = EffectDefinition {
    id: TAUNT_HIT_PENALTY_ID,
    duration: Duration::Actions(1),
    stack: StackPolicy::Refresh,
    modifiers: &[StatModifier {
        stat: Stat::HitChance,
        amount: -TAUNT_HIT_PENALTY_PERCENT,
    }],
    restrictions: &[],
    curable: true,
    grants_immunity: &[],
    presentation: PresentationIdentity {
        label: "Batjocorit",
        pictogram: "debuff",
    },
    scope: EffectScope::FightLocal,
};

fn validate_definition(definition: EffectDefinition) -> Result<(), EffectError> {
    if definition.id.0.is_empty()
        || definition.duration == Duration::Actions(0)
        || matches!(definition.stack, StackPolicy::Stack { max: 0 })
        || definition.presentation.label.is_empty()
        || definition.presentation.pictogram.is_empty()
    {
        return Err(EffectError::InvalidDefinition);
    }
    if (definition.id == GUARD_ID && definition != GUARD)
        || (definition.id == TAUNT_HIT_PENALTY_ID && definition != TAUNT_HIT_PENALTY)
    {
        return Err(EffectError::DefinitionConflict(definition.id));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveEffect {
    pub id: InstanceId,
    pub definition: EffectDefinition,
    pub source: CombatSide,
    pub target: CombatSide,
    pub remaining: Duration,
    /// Stable across refresh; replacement gets a new order and instance ID.
    pub application_order: u64,
    renewed_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemovalReason {
    Expired,
    Cured,
    Replaced,
    /// Canonical Guard was cancelled by an accepted shove, not cured/expired.
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifecycleEvent {
    Applied(ActiveEffect),
    Refreshed(ActiveEffect),
    Advanced(ActiveEffect),
    Removed {
        effect: ActiveEffect,
        reason: RemovalReason,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectError {
    /// A combat command is covered by an active semantic restriction.
    ActionRestricted(ActionRestriction),
    InvalidDefinition,
    InvalidRestoration,
    DefinitionConflict(EffectId),
    Immune {
        effect: EffectId,
        granted_by: InstanceId,
    },
    StackLimit(EffectId),
    NotCurable(EffectId),
    OrderExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveStats {
    pub attributes: Attributes,
    pub damage_bonus: i32,
    pub armor: i32,
}

/// State-only reconstruction record. Definitions come from trusted code, not
/// from this data. The owner validates the complete checkpoint before publish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectState {
    pub id: InstanceId,
    pub effect: EffectId,
    pub source: CombatSide,
    pub target: CombatSide,
    pub remaining: Duration,
    pub application_order: u64,
    pub renewed_at: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectCheckpoint {
    pub sequence: u64,
    pub instances: Vec<EffectState>,
}

/// Opaque, consumed-once resolver token. Not exposed to presentation adapters.
pub(super) struct ActionBoundary {
    target: CombatSide,
    watermark: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ActiveEffects {
    instances: Vec<ActiveEffect>,
    // Keep ID/definition agreement even after all matching instances expire.
    definitions: Vec<EffectDefinition>,
    sequence: u64,
}

impl ActiveEffects {
    /// Read-only state projection; never exports executable definitions.
    pub fn checkpoint(&self) -> EffectCheckpoint {
        EffectCheckpoint {
            sequence: self.sequence,
            instances: self
                .iter()
                .map(|effect| EffectState {
                    id: effect.id,
                    effect: effect.definition.id,
                    source: effect.source,
                    target: effect.target,
                    remaining: effect.remaining,
                    application_order: effect.application_order,
                    renewed_at: effect.renewed_at,
                })
                .collect(),
        }
    }

    /// Reconstruct outside any in-progress action. Definition lookup is supplied
    /// by trusted code; no serialized modifiers/policies can enter the owner.
    /// Validation is atomic and no duration advances during reconstruction.
    pub fn restore(
        checkpoint: &EffectCheckpoint,
        definitions: &[EffectDefinition],
    ) -> Result<Self, EffectError> {
        if checkpoint.sequence == u64::MAX {
            return Err(EffectError::OrderExhausted);
        }
        // The trusted catalog bounds reconstruction by its declared stack caps
        // on the two target sides. A serialized payload cannot raise this cap.
        let mut capacity = 0usize;
        for (index, definition) in definitions.iter().copied().enumerate() {
            validate_definition(definition)?;
            if definitions[..index]
                .iter()
                .any(|old| old.id == definition.id)
            {
                return Err(EffectError::DefinitionConflict(definition.id));
            }
            let max = match definition.stack {
                StackPolicy::Stack { max } => max as usize,
                StackPolicy::Refresh | StackPolicy::Replace => 1,
            };
            capacity = capacity
                .checked_add(max.checked_mul(2).ok_or(EffectError::InvalidRestoration)?)
                .ok_or(EffectError::InvalidRestoration)?;
        }
        if checkpoint.instances.len() > capacity {
            return Err(EffectError::InvalidRestoration);
        }
        let mut restored = Self {
            sequence: checkpoint.sequence,
            instances: Vec::with_capacity(checkpoint.instances.len()),
            definitions: definitions.to_vec(),
        };
        let mut last_order = 0;
        for (index, state) in checkpoint.instances.iter().enumerate() {
            let definition = definitions
                .iter()
                .copied()
                .find(|definition| definition.id == state.effect)
                .ok_or(EffectError::InvalidRestoration)?;
            if state.application_order <= last_order
                || state.id.0 != state.application_order
                || state.renewed_at < state.application_order
                || state.renewed_at > checkpoint.sequence
                || (definition.stack != StackPolicy::Refresh
                    && state.renewed_at != state.application_order)
            {
                return Err(EffectError::InvalidRestoration);
            }
            // One successful application/refresh owns one global operation.
            // Only a record's own birth and renewal may name the same operation;
            // gaps and renewals later than subsequent births remain legitimate.
            if checkpoint.instances[..index].iter().any(|other| {
                state.application_order == other.renewed_at
                    || state.renewed_at == other.application_order
                    || state.renewed_at == other.renewed_at
            }) {
                return Err(EffectError::InvalidRestoration);
            }
            match (state.remaining, definition.duration) {
                (Duration::Actions(remaining), Duration::Actions(initial))
                    if remaining > 0 && remaining <= initial => {}
                (Duration::UntilRemoved, Duration::UntilRemoved) => {}
                _ => return Err(EffectError::InvalidRestoration),
            }
            let max = match definition.stack {
                StackPolicy::Stack { max } => max as usize,
                StackPolicy::Refresh | StackPolicy::Replace => 1,
            };
            if restored
                .on(state.target)
                .filter(|effect| effect.definition.id == definition.id)
                .count()
                >= max
            {
                return Err(EffectError::StackLimit(definition.id));
            }
            restored.instances.push(ActiveEffect {
                id: state.id,
                definition,
                source: state.source,
                target: state.target,
                remaining: state.remaining,
                application_order: state.application_order,
                renewed_at: state.renewed_at,
            });
            last_order = state.application_order;
        }
        // Immunity does not retroactively remove an older effect. It does
        // prohibit applying/renewing that effect after this immunity began.
        for effect in restored.iter() {
            if let Some(immunity) = restored.on(effect.target).find(|other| {
                other.id != effect.id
                    && other
                        .definition
                        .grants_immunity
                        .contains(&effect.definition.id)
                    && effect.renewed_at >= other.application_order
            }) {
                return Err(EffectError::Immune {
                    effect: effect.definition.id,
                    granted_by: immunity.id,
                });
            }
        }
        Ok(restored)
    }

    pub fn iter(&self) -> impl Iterator<Item = &ActiveEffect> {
        self.instances.iter()
    }

    pub fn on(&self, target: CombatSide) -> impl Iterator<Item = &ActiveEffect> {
        self.iter().filter(move |effect| effect.target == target)
    }

    pub fn contains(&self, target: CombatSide, id: EffectId) -> bool {
        self.on(target).any(|effect| effect.definition.id == id)
    }

    pub fn is_restricted(&self, target: CombatSide, restriction: ActionRestriction) -> bool {
        self.on(target)
            .any(|effect| effect.definition.restrictions.contains(&restriction))
    }

    pub fn curable(&self, target: CombatSide) -> impl Iterator<Item = &ActiveEffect> {
        self.on(target).filter(|effect| effect.definition.curable)
    }

    /// Read-only application preflight. Does not bind a definition, allocate an
    /// ID, renew an instance or advance an owner. apply uses the same checks.
    pub fn validate_application(
        &self,
        definition: EffectDefinition,
        target: CombatSide,
    ) -> Result<(), EffectError> {
        validate_definition(definition)?;
        if self
            .definitions
            .iter()
            .any(|old| old.id == definition.id && *old != definition)
        {
            return Err(EffectError::DefinitionConflict(definition.id));
        }
        if let Some(immunity) = self
            .on(target)
            .find(|effect| effect.definition.grants_immunity.contains(&definition.id))
        {
            return Err(EffectError::Immune {
                effect: definition.id,
                granted_by: immunity.id,
            });
        }
        let matches = self
            .on(target)
            .filter(|effect| effect.definition.id == definition.id)
            .count();
        if let StackPolicy::Stack { max } = definition.stack
            && matches >= max as usize
        {
            return Err(EffectError::StackLimit(definition.id));
        }
        self.sequence
            .checked_add(1)
            .ok_or(EffectError::OrderExhausted)?;
        Ok(())
    }

    /// ID+target is the stacking group, independent of source. Refresh keeps
    /// instance/order and renews source/duration; replacement appends a new ID.
    pub fn apply(
        &mut self,
        definition: EffectDefinition,
        source: CombatSide,
        target: CombatSide,
    ) -> Result<Vec<LifecycleEvent>, EffectError> {
        self.validate_application(definition, target)?;
        let next = self
            .sequence
            .checked_add(1)
            .ok_or(EffectError::OrderExhausted)?;
        self.sequence = next;
        if !self.definitions.contains(&definition) {
            self.definitions.push(definition);
        }
        if definition.stack == StackPolicy::Refresh
            && let Some(effect) = self
                .instances
                .iter_mut()
                .find(|effect| effect.target == target && effect.definition.id == definition.id)
        {
            effect.source = source;
            effect.remaining = definition.duration;
            effect.renewed_at = next;
            return Ok(vec![LifecycleEvent::Refreshed(effect.clone())]);
        }
        let mut events = Vec::new();
        if definition.stack == StackPolicy::Replace {
            self.instances.retain(|effect| {
                if effect.target == target && effect.definition.id == definition.id {
                    events.push(LifecycleEvent::Removed {
                        effect: effect.clone(),
                        reason: RemovalReason::Replaced,
                    });
                    false
                } else {
                    true
                }
            });
        }
        let effect = ActiveEffect {
            id: InstanceId(next),
            definition,
            source,
            target,
            remaining: definition.duration,
            application_order: next,
            renewed_at: next,
        };
        events.push(LifecycleEvent::Applied(effect.clone()));
        self.instances.push(effect);
        Ok(events)
    }

    /// Cure the whole ID+target group atomically. An absent group is a no-op;
    /// an uncurable group rejects without removing anything.
    pub fn cure(
        &mut self,
        target: CombatSide,
        id: EffectId,
    ) -> Result<Vec<LifecycleEvent>, EffectError> {
        if self
            .on(target)
            .any(|effect| effect.definition.id == id && !effect.definition.curable)
        {
            return Err(EffectError::NotCurable(id));
        }
        let mut events = Vec::new();
        self.instances.retain(|effect| {
            if effect.target == target && effect.definition.id == id {
                events.push(LifecycleEvent::Removed {
                    effect: effect.clone(),
                    reason: RemovalReason::Cured,
                });
                false
            } else {
                true
            }
        });
        Ok(events)
    }

    /// Shove cancels only canonical Guard, even though Guard is uncurable.
    /// No duration advancement, arbitrary-ID removal or sequence reset.
    pub(super) fn cancel_guard(&mut self, target: CombatSide) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        self.instances.retain(|effect| {
            if effect.target == target && effect.definition.id == GUARD_ID {
                events.push(LifecycleEvent::Removed {
                    effect: effect.clone(),
                    reason: RemovalReason::Cancelled,
                });
                false
            } else {
                true
            }
        });
        events
    }

    pub(super) fn action_boundary(&self, target: CombatSide) -> ActionBoundary {
        ActionBoundary {
            target,
            watermark: self.sequence,
        }
    }

    /// The only duration-advancement entry point. The engine captures a token
    /// before resolution and consumes it after an accepted action. It must not
    /// call this for OutOfStamina, idle frames or presentation work.
    pub(super) fn advance(&mut self, boundary: ActionBoundary) -> Vec<LifecycleEvent> {
        let mut events = Vec::new();
        self.instances.retain_mut(|effect| {
            if effect.target != boundary.target || effect.renewed_at > boundary.watermark {
                return true;
            }
            let Duration::Actions(remaining) = &mut effect.remaining else {
                return true;
            };
            *remaining -= 1;
            if *remaining == 0 {
                events.push(LifecycleEvent::Removed {
                    effect: effect.clone(),
                    reason: RemovalReason::Expired,
                });
                false
            } else {
                events.push(LifecycleEvent::Advanced(effect.clone()));
                true
            }
        });
        events
    }

    /// Apply generic hit modifiers AFTER the legacy attribute/base clamp.
    /// The canonical taunt is -20pp; no modifier means exactly the old chance.
    pub fn modified_hit_percent(&self, target: CombatSide, base: i32) -> i32 {
        let delta = self
            .on(target)
            .flat_map(|effect| effect.definition.modifiers)
            .filter(|modifier| modifier.stat == Stat::HitChance)
            .fold(0i128, |sum, modifier| {
                sum.saturating_add(i128::from(modifier.amount))
            });
        i128::from(base).saturating_add(delta).clamp(0, 100) as i32
    }

    /// Add all flat modifiers before clamping once to each field's representable
    /// range. Never mutates base stats or pools; no cached second stat store.
    pub fn effective_stats(&self, target: CombatSide, base: EffectiveStats) -> EffectiveStats {
        let delta = |stat| {
            self.on(target)
                .flat_map(|effect| effect.definition.modifiers)
                .filter(|modifier| modifier.stat == stat)
                .fold(0i128, |sum, modifier| {
                    sum.saturating_add(i128::from(modifier.amount))
                })
        };
        let mut result = base;
        for kind in AttributeKind::ALL {
            *result.attributes.get_mut(kind) = i128::from(base.attributes.get(kind))
                .saturating_add(delta(Stat::Attribute(kind)))
                .clamp(0, i128::from(u32::MAX))
                as u32;
        }
        result.damage_bonus = i128::from(base.damage_bonus)
            .saturating_add(delta(Stat::DamageBonus))
            .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
        result.armor = i128::from(base.armor)
            .saturating_add(delta(Stat::Armor))
            .clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CombatSide::{Enemy, Player};

    fn fixture(id: &'static str, stack: StackPolicy) -> EffectDefinition {
        EffectDefinition {
            id: EffectId(id),
            duration: Duration::Actions(2),
            stack,
            curable: true,
            ..GUARD
        }
    }

    #[test]
    fn application_and_refresh_keep_full_duration_and_original_order() {
        let mut effects = ActiveEffects::default();
        let definition = fixture("fixture", StackPolicy::Refresh);
        let boundary = effects.action_boundary(Player);
        effects.apply(definition, Player, Player).unwrap();
        assert!(effects.advance(boundary).is_empty());
        let original = effects.on(Player).next().unwrap().clone();
        effects.advance(effects.action_boundary(Player));
        assert_eq!(
            effects.on(Player).next().unwrap().remaining,
            Duration::Actions(1)
        );
        let boundary = effects.action_boundary(Player);
        let refreshed = effects.apply(definition, Enemy, Player).unwrap();
        assert!(matches!(
            refreshed.as_slice(),
            [LifecycleEvent::Refreshed(_)]
        ));
        assert!(effects.advance(boundary).is_empty());
        let current = effects.on(Player).next().unwrap();
        assert_eq!(current.id, original.id);
        assert_eq!(current.application_order, original.application_order);
        assert_eq!(current.source, Enemy);
        assert_eq!(current.remaining, Duration::Actions(2));
        let before = effects.clone();
        assert!(effects.advance(effects.action_boundary(Enemy)).is_empty());
        assert_eq!(effects, before);
    }

    #[test]
    fn stacking_refresh_and_replacement_are_target_local_and_deterministic() {
        for policy in [
            StackPolicy::Stack { max: 2 },
            StackPolicy::Refresh,
            StackPolicy::Replace,
        ] {
            let mut effects = ActiveEffects::default();
            let definition = fixture("fixture", policy);
            effects.apply(definition, Player, Player).unwrap();
            let events = effects.apply(definition, Enemy, Player).unwrap();
            match policy {
                StackPolicy::Stack { .. } => {
                    assert_eq!(effects.on(Player).count(), 2);
                    let before = effects.clone();
                    assert_eq!(
                        effects.apply(definition, Enemy, Player),
                        Err(EffectError::StackLimit(definition.id))
                    );
                    assert_eq!(effects, before);
                }
                StackPolicy::Refresh => {
                    assert_eq!(effects.on(Player).count(), 1);
                    assert_eq!(effects.on(Player).next().unwrap().id, InstanceId(1));
                    assert!(matches!(events.as_slice(), [LifecycleEvent::Refreshed(_)]));
                }
                StackPolicy::Replace => {
                    assert!(matches!(
                        events.as_slice(),
                        [
                            LifecycleEvent::Removed {
                                reason: RemovalReason::Replaced,
                                ..
                            },
                            LifecycleEvent::Applied(_)
                        ]
                    ));
                    assert_eq!(effects.on(Player).next().unwrap().id, InstanceId(2));
                }
            }
            effects.apply(definition, Player, Enemy).unwrap();
            assert_eq!(effects.on(Enemy).count(), 1);
        }
    }

    #[test]
    fn immunity_and_cure_use_one_owner_without_partial_mutation() {
        let definition = fixture("debuff", StackPolicy::Stack { max: 3 });
        let immunity = EffectDefinition {
            grants_immunity: &[EffectId("debuff")],
            ..fixture("immunity", StackPolicy::Refresh)
        };
        let mut effects = ActiveEffects::default();
        effects.apply(immunity, Player, Player).unwrap();
        let before = effects.clone();
        assert_eq!(
            effects.apply(definition, Enemy, Player),
            Err(EffectError::Immune {
                effect: definition.id,
                granted_by: InstanceId(1)
            })
        );
        assert_eq!(effects, before);
        effects.apply(definition, Player, Enemy).unwrap();
        effects.apply(definition, Enemy, Enemy).unwrap();
        assert_eq!(effects.curable(Enemy).count(), 2);
        let events = effects.cure(Enemy, definition.id).unwrap();
        assert!(matches!(
            events.as_slice(),
            [
                LifecycleEvent::Removed {
                    reason: RemovalReason::Cured,
                    ..
                },
                LifecycleEvent::Removed {
                    reason: RemovalReason::Cured,
                    ..
                }
            ]
        ));
        assert_eq!(
            events
                .iter()
                .map(|event| match event {
                    LifecycleEvent::Removed { effect, .. } => effect.id,
                    _ => panic!("cure must emit removals"),
                })
                .collect::<Vec<_>>(),
            vec![InstanceId(2), InstanceId(3)]
        );
        assert!(!effects.contains(Enemy, definition.id));
        effects.apply(GUARD, Player, Player).unwrap();
        let before = effects.clone();
        assert_eq!(
            effects.cure(Player, GUARD_ID),
            Err(EffectError::NotCurable(GUARD_ID))
        );
        assert_eq!(effects, before);
        assert!(effects.cure(Player, EffectId("absent")).unwrap().is_empty());
    }

    #[test]
    fn simultaneous_expiry_and_cure_events_follow_original_application_order() {
        let mut effects = ActiveEffects::default();
        let buff = fixture("buff", StackPolicy::Refresh);
        let debuff = EffectDefinition {
            duration: Duration::Actions(1),
            ..fixture("debuff", StackPolicy::Refresh)
        };
        effects.apply(buff, Player, Player).unwrap();
        effects.apply(GUARD, Player, Player).unwrap();
        effects.apply(debuff, Enemy, Player).unwrap();
        effects.apply(debuff, Player, Enemy).unwrap();
        let boundary = effects.action_boundary(Player);
        effects.apply(GUARD, Player, Player).unwrap();
        let events = effects.advance(boundary);
        assert!(matches!(
            events.as_slice(),
            [
                LifecycleEvent::Advanced(_),
                LifecycleEvent::Removed {
                    reason: RemovalReason::Expired,
                    ..
                }
            ]
        ));
        assert_eq!(
            effects
                .on(Player)
                .map(|effect| effect.definition.id)
                .collect::<Vec<_>>(),
            vec![buff.id, GUARD_ID]
        );
        assert!(effects.contains(Enemy, debuff.id));
        let events = effects.advance(effects.action_boundary(Player));
        assert!(matches!(
            events.as_slice(),
            [
                LifecycleEvent::Removed {
                    effect: ActiveEffect {
                        application_order: 1,
                        ..
                    },
                    reason: RemovalReason::Expired
                },
                LifecycleEvent::Removed {
                    effect: ActiveEffect {
                        application_order: 2,
                        ..
                    },
                    reason: RemovalReason::Expired
                }
            ]
        ));
        assert_eq!(effects.on(Player).count(), 0);
        assert_eq!(effects.on(Enemy).count(), 1);
    }

    #[test]
    fn queries_are_read_only_and_projection_aggregates_before_clamping() {
        let buff = EffectDefinition {
            modifiers: &[
                StatModifier {
                    stat: Stat::Attribute(AttributeKind::Putere),
                    amount: -10,
                },
                StatModifier {
                    stat: Stat::DamageBonus,
                    amount: 7,
                },
            ],
            restrictions: &[ActionRestriction::Movement],
            ..fixture("fixture", StackPolicy::Stack { max: 2 })
        };
        let mut effects = ActiveEffects::default();
        effects.apply(buff, Enemy, Player).unwrap();
        effects.apply(buff, Player, Player).unwrap();
        let before = effects.clone();
        let base = EffectiveStats {
            attributes: Attributes::default(),
            damage_bonus: 3,
            armor: 2,
        };
        let projected = effects.effective_stats(Player, base);
        assert_eq!(projected.attributes.putere, 0);
        assert_eq!(projected.damage_bonus, 17);
        assert_eq!(projected.armor, 2);
        assert!(effects.is_restricted(Player, ActionRestriction::Movement));
        assert!(!effects.is_restricted(Enemy, ActionRestriction::Movement));
        assert!(!effects.is_restricted(Player, ActionRestriction::Strikes));
        assert_eq!(effects.effective_stats(Enemy, base), base);
        assert_eq!(effects, before);
    }

    #[test]
    fn indefinite_effects_require_removal_and_opposite_modifiers_sum_before_clamping() {
        let negative = EffectDefinition {
            duration: Duration::UntilRemoved,
            scope: EffectScope::BetweenFights,
            modifiers: &[StatModifier {
                stat: Stat::Attribute(AttributeKind::Putere),
                amount: -10,
            }],
            ..fixture("negative", StackPolicy::Refresh)
        };
        let positive = EffectDefinition {
            id: EffectId("positive"),
            modifiers: &[StatModifier {
                stat: Stat::Attribute(AttributeKind::Putere),
                amount: 10,
            }],
            ..negative
        };
        let mut effects = ActiveEffects::default();
        effects.apply(negative, Enemy, Player).unwrap();
        effects.apply(positive, Player, Player).unwrap();
        let base = EffectiveStats {
            attributes: Attributes::default(),
            damage_bonus: 0,
            armor: 0,
        };
        assert_eq!(
            effects.effective_stats(Player, base),
            base,
            "clamping each modifier separately would incorrectly raise strength to ten"
        );
        let before = effects.clone();
        for _ in 0..5 {
            assert!(effects.advance(effects.action_boundary(Player)).is_empty());
        }
        assert_eq!(effects, before);
        assert_eq!(
            effects.on(Player).next().unwrap().definition.scope,
            EffectScope::BetweenFights
        );
        effects.cure(Player, negative.id).unwrap();
        assert_eq!(effects.effective_stats(Player, base).attributes.putere, 11);
    }

    #[test]
    fn validated_restore_preserves_remaining_order_and_renewal_history() {
        let definition = fixture("restore-fixture", StackPolicy::Refresh);
        let stacked = EffectDefinition {
            duration: Duration::Actions(3),
            ..fixture("restore-stack", StackPolicy::Stack { max: 2 })
        };
        let checkpoint = EffectCheckpoint {
            sequence: 8,
            instances: vec![
                EffectState {
                    id: InstanceId(1),
                    effect: definition.id,
                    source: Enemy,
                    target: Player,
                    remaining: Duration::Actions(1),
                    application_order: 1,
                    renewed_at: 8,
                },
                EffectState {
                    id: InstanceId(3),
                    effect: stacked.id,
                    source: Player,
                    target: Player,
                    remaining: Duration::Actions(2),
                    application_order: 3,
                    renewed_at: 3,
                },
                EffectState {
                    id: InstanceId(4),
                    effect: GUARD_ID,
                    source: Enemy,
                    target: Enemy,
                    remaining: Duration::Actions(1),
                    application_order: 4,
                    renewed_at: 4,
                },
            ],
        };
        let mut restored =
            ActiveEffects::restore(&checkpoint, &[definition, stacked, GUARD]).unwrap();
        assert_eq!(
            restored.checkpoint(),
            checkpoint,
            "initialization cannot reorder or tick effects"
        );
        let boundary = restored.action_boundary(Player);
        restored.apply(GUARD, Player, Player).unwrap();
        assert_eq!(
            restored.on(Player).last().unwrap().id,
            InstanceId(9),
            "renewal sequence history must prevent reused IDs"
        );
        restored.advance(boundary);
        assert_eq!(
            restored
                .on(Player)
                .map(|effect| (effect.id, effect.remaining))
                .collect::<Vec<_>>(),
            vec![
                (InstanceId(3), Duration::Actions(1)),
                (InstanceId(9), Duration::Actions(1))
            ]
        );
        assert_eq!(
            restored.on(Enemy).next().unwrap().remaining,
            Duration::Actions(1)
        );
    }

    #[test]
    fn restore_rejects_global_operation_collisions() {
        let first = fixture("operation-first", StackPolicy::Refresh);
        let other = fixture("operation-other", StackPolicy::Refresh);
        for second in [first, other] {
            let mut current = ActiveEffects::default();
            current.apply(first, Player, Player).unwrap();
            current.apply(second, Enemy, Enemy).unwrap();
            let before = current.clone();
            let checkpoint = current.checkpoint();
            // Own renewal == birth is one operation, even for the same effect
            // on opposite targets. Removed history need not be reconstructed.
            assert_eq!(
                ActiveEffects::restore(&checkpoint, &[first, other])
                    .unwrap()
                    .checkpoint(),
                checkpoint
            );
            let mut with_gaps = checkpoint.clone();
            with_gaps.sequence = 8;
            with_gaps.instances[0].renewed_at = 6;
            assert_eq!(
                ActiveEffects::restore(&with_gaps, &[first, other])
                    .unwrap()
                    .checkpoint(),
                with_gaps
            );
            for (name, renewal) in [("two renewals", 3), ("renewal versus another birth", 2)] {
                let mut malformed = checkpoint.clone();
                malformed.sequence = 3;
                malformed.instances[0].renewed_at = renewal;
                if renewal == 3 {
                    malformed.instances[1].renewed_at = 3;
                }
                let replacement = ActiveEffects::restore(&malformed, &[first, other]);
                let rejected = replacement == Err(EffectError::InvalidRestoration);
                if let Ok(replacement) = replacement {
                    current = replacement;
                }
                assert!(
                    rejected,
                    "{name}: {second:?} must not produce a replacement"
                );
                assert_eq!(
                    current, before,
                    "{name}: failed restore cannot partially replace owner"
                );
            }
        }
    }

    #[test]
    fn restore_rejects_invalid_identity_order_lifetime_policy_and_sequence() {
        let definition = fixture("restore-check", StackPolicy::Refresh);
        let mut original = ActiveEffects::default();
        original.apply(definition, Player, Player).unwrap();
        original.apply(definition, Enemy, Enemy).unwrap();
        let checkpoint = original.checkpoint();
        type Mutation = fn(&mut EffectCheckpoint);
        let invalid: &[(&str, Mutation)] = &[
            ("zero id", |state| state.instances[0].id = InstanceId(0)),
            ("duplicate id", |state| {
                state.instances[1].id = state.instances[0].id
            }),
            ("zero order", |state| {
                state.instances[0].application_order = 0
            }),
            ("duplicate order", |state| {
                state.instances[1].application_order = 1
            }),
            ("reversed order", |state| state.instances.reverse()),
            ("id not birth order", |state| {
                state.instances[1].id = InstanceId(3)
            }),
            ("renewal before birth", |state| {
                state.instances[1].renewed_at = 1
            }),
            ("renewal beyond sequence", |state| {
                state.instances[1].renewed_at = 3
            }),
            ("stale sequence", |state| state.sequence = 1),
            ("exhausted sequence", |state| state.sequence = u64::MAX),
            ("expired instance", |state| {
                state.instances[0].remaining = Duration::Actions(0)
            }),
            ("extended duration", |state| {
                state.instances[0].remaining = Duration::Actions(3)
            }),
            ("duration kind", |state| {
                state.instances[0].remaining = Duration::UntilRemoved
            }),
            ("unknown definition", |state| {
                state.instances[0].effect = EffectId("unknown")
            }),
            ("refresh group duplicated", |state| {
                state.instances[1].target = Player
            }),
        ];
        for (name, mutate) in invalid {
            let mut malformed = checkpoint.clone();
            mutate(&mut malformed);
            assert!(
                ActiveEffects::restore(&malformed, &[definition]).is_err(),
                "{name}"
            );
            assert_eq!(
                original.checkpoint(),
                checkpoint,
                "failed initialization must not publish partial state"
            );
        }
        assert!(ActiveEffects::restore(&checkpoint, &[definition, definition]).is_err());
        assert!(
            ActiveEffects::restore(
                &EffectCheckpoint::default(),
                &[EffectDefinition {
                    duration: Duration::Actions(2),
                    ..GUARD
                }]
            )
            .is_err()
        );
        let stacked = EffectDefinition {
            stack: StackPolicy::Stack { max: 1 },
            ..definition
        };
        let mut forged = checkpoint.clone();
        forged.instances[1].target = Player;
        assert_eq!(
            ActiveEffects::restore(&forged, &[stacked]),
            Err(EffectError::StackLimit(definition.id))
        );
        forged.instances[1].target = Enemy;
        forged.instances[0].renewed_at = 2;
        assert_eq!(
            ActiveEffects::restore(&forged, &[stacked]),
            Err(EffectError::InvalidRestoration)
        );
    }

    #[test]
    fn restore_respects_existing_immunity_without_retroactive_removal() {
        let effect = fixture("restore-protected", StackPolicy::Refresh);
        let immunity = EffectDefinition {
            grants_immunity: &[EffectId("restore-protected")],
            ..fixture("restore-immunity", StackPolicy::Refresh)
        };
        let mut original = ActiveEffects::default();
        original.apply(effect, Player, Player).unwrap();
        original.apply(immunity, Enemy, Player).unwrap();
        let checkpoint = original.checkpoint();
        assert_eq!(
            ActiveEffects::restore(&checkpoint, &[effect, immunity])
                .unwrap()
                .checkpoint(),
            checkpoint
        );
        let mut forged = checkpoint;
        forged.sequence = 3;
        forged.instances[0].renewed_at = 3;
        assert_eq!(
            ActiveEffects::restore(&forged, &[effect, immunity]),
            Err(EffectError::Immune {
                effect: effect.id,
                granted_by: InstanceId(2)
            })
        );
    }

    #[test]
    fn invalid_definitions_conflicts_and_order_exhaustion_fail_atomically() {
        let mut effects = ActiveEffects::default();
        let definition = fixture("fixture", StackPolicy::Refresh);
        for invalid in [
            EffectDefinition {
                duration: Duration::Actions(0),
                ..definition
            },
            EffectDefinition {
                stack: StackPolicy::Stack { max: 0 },
                ..definition
            },
            EffectDefinition {
                id: EffectId(""),
                ..definition
            },
        ] {
            assert_eq!(
                effects.apply(invalid, Player, Player),
                Err(EffectError::InvalidDefinition)
            );
            assert_eq!(effects, ActiveEffects::default());
        }
        effects.apply(definition, Player, Player).unwrap();
        effects.cure(Player, definition.id).unwrap();
        let before = effects.clone();
        assert_eq!(
            effects.apply(
                EffectDefinition {
                    duration: Duration::Actions(3),
                    ..definition
                },
                Player,
                Player
            ),
            Err(EffectError::DefinitionConflict(definition.id))
        );
        assert_eq!(effects, before);
        assert_eq!(
            effects.apply(
                EffectDefinition {
                    curable: true,
                    ..GUARD
                },
                Player,
                Player
            ),
            Err(EffectError::DefinitionConflict(GUARD_ID))
        );
        effects.sequence = u64::MAX;
        let before = effects.clone();
        assert_eq!(
            effects.apply(definition, Player, Player),
            Err(EffectError::OrderExhausted)
        );
        assert_eq!(effects, before);
    }
}
