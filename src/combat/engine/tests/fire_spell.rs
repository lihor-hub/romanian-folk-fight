use super::*;
use crate::combat::effects::{EffectDefinition, EffectId, TAUNT_HIT_PENALTY_ID};
use crate::spells::{CastRejection, KnownSpells, SpellId};

fn caster() -> FighterState {
    let mut fighter = FighterState::new(Attributes {
        magie: 5,
        ..Attributes::default()
    });
    fighter.known_spells = KnownSpells::FIRE;
    fighter
}

#[test]
fn fire_spell_illegal_geometry_rejects_before_any_owner_boundary_or_write_on_both_sides() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for (player_x, enemy_x) in [
            (-30., 109.999),
            (-151., -11.),
            (190., 331.),
            (0., 0.),
            (200., -50.),
            (f32::NAN, 330.),
            (-150., f32::INFINITY),
        ] {
            let mut actor = caster();
            let mut target = FighterState::new(Attributes::default());
            let before_actor = actor;
            let before_target = target;
            let mut positions = DuelPositions { player_x, enemy_x };
            let bits = (player_x.to_bits(), enemy_x.to_bits());
            let mut effects = ActiveEffects::default();
            effects.apply(GUARD, side, side).unwrap();
            effects
                .apply(GUARD, side.opponent(), side.opponent())
                .unwrap();
            let before_effects = effects.clone();
            let mut rng = ChaCha8Rng::seed_from_u64(20);
            let before_rng = rng.clone();
            let result = resolve_action_positioned(
                &mut actor,
                &mut target,
                CombatAction::Cast(SpellId::DescantecDeFoc),
                DuelContext {
                    positions: &mut positions,
                    effects: &mut effects,
                },
                side,
                &mut rng,
            );
            assert!(matches!(
                result,
                Err(ActionError::CastUnavailable {
                    reason: CastRejection::NotLiveDuel,
                    ..
                })
            ));
            assert_eq!(actor, before_actor);
            assert_eq!(target, before_target);
            assert_eq!(effects, before_effects);
            assert_eq!(
                (positions.player_x.to_bits(), positions.enemy_x.to_bits()),
                bits,
                "including exact NaN bits, no repair"
            );
            assert_eq!(rng.get_word_pos(), before_rng.get_word_pos());
            assert_eq!(
                rng.random_range(0..100u32),
                before_rng.clone().random_range(0..100u32)
            );
        }
    }
}

#[test]
fn fire_spell_paid_cast_debits_and_damages_once_for_both_sides_at_all_gaps() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for gap in [140.0, 250.0, 360.0, 480.0] {
            for guarded in [false, true] {
                let mut actor = caster();
                let mut target = FighterState::new(Attributes::default());
                target.armor = 3;
                let before_actor = actor;
                let before_target = target;
                let mut effects = ActiveEffects::default();
                if guarded {
                    effects
                        .apply(GUARD, side.opponent(), side.opponent())
                        .unwrap();
                }
                effects
                    .apply(TAUNT_HIT_PENALTY, side.opponent(), side)
                    .unwrap();
                let mut positions = DuelPositions {
                    player_x: crate::combat::position::ARENA_BOUNDS.min_x,
                    enemy_x: crate::combat::position::ARENA_BOUNDS.min_x + gap,
                };
                let before_positions = positions;
                let mut rng = ChaCha8Rng::seed_from_u64(20);
                let before_rng = rng.clone();
                let resolution = resolve_action_positioned(
                    &mut actor,
                    &mut target,
                    CombatAction::Cast(SpellId::DescantecDeFoc),
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects,
                    },
                    side,
                    &mut rng,
                )
                .unwrap();
                let damage = if guarded { 5 } else { 13 };
                assert_eq!(
                    actor.mana,
                    before_actor.mana - 5,
                    "paid cast must debit exactly once"
                );
                assert_eq!(
                    target.hp,
                    before_target.hp - damage,
                    "paid cast must damage exactly once"
                );
                assert_eq!(actor.stamina, before_actor.stamina);
                assert_eq!(actor.hp, before_actor.hp);
                assert_eq!(target.mana, before_target.mana);
                assert_eq!(positions, before_positions);
                assert_eq!(rng.get_word_pos(), before_rng.get_word_pos());
                assert_eq!(rng.next_u64(), before_rng.clone().next_u64());
                assert_eq!(
                    resolution.combat,
                    vec![CombatEvent::Cast {
                        spell: SpellId::DescantecDeFoc,
                        source: side,
                        target: side.opponent(),
                        mana_paid: 5,
                        dmg: damage,
                        guarded,
                    }]
                );
                assert!(!effects.contains(side, TAUNT_HIT_PENALTY_ID));
                assert_eq!(effects.contains(side.opponent(), GUARD_ID), guarded);
                assert_eq!(
                    resolution.lifecycle.len(),
                    1,
                    "only actor's completed action expires its penalty"
                );
            }
        }
    }
}

#[test]
fn fire_spell_rejection_preserves_pools_geometry_owner_bindings_and_rng() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for case in 0..7 {
            let mut actor = caster();
            let mut target = FighterState::new(Attributes::default());
            let mut effects = ActiveEffects::default();
            effects.apply(GUARD, side, side).unwrap();
            let expected = match case {
                0 => {
                    actor.mana = 4;
                    CastRejection::InsufficientMana
                }
                1 => {
                    actor.known_spells = KnownSpells::default();
                    CastRejection::UnknownSpell
                }
                2 => {
                    actor.base_magie = 0;
                    CastRejection::InsufficientMagic
                }
                3 => {
                    actor.mana = -1;
                    CastRejection::InvalidCasterState
                }
                4 => {
                    actor.hp = 0;
                    CastRejection::NotLiveDuel
                }
                5 => {
                    target.hp = 0;
                    CastRejection::NotLiveDuel
                }
                _ => {
                    const RESTRICTION: EffectDefinition = EffectDefinition {
                        id: EffectId("fire-test-spell-restriction"),
                        restrictions: &[ActionRestriction::Spells],
                        ..GUARD
                    };
                    effects.apply(RESTRICTION, side.opponent(), side).unwrap();
                    CastRejection::Restricted
                }
            };
            let mut positions = DuelPositions::starting();
            let before = (actor, target, positions, effects.clone());
            let mut rng = ChaCha8Rng::seed_from_u64(20);
            let before_rng = rng.clone();
            assert_eq!(
                resolve_action_positioned(
                    &mut actor,
                    &mut target,
                    CombatAction::Cast(SpellId::DescantecDeFoc),
                    DuelContext {
                        positions: &mut positions,
                        effects: &mut effects
                    },
                    side,
                    &mut rng,
                ),
                Err(ActionError::CastUnavailable {
                    spell: SpellId::DescantecDeFoc,
                    reason: expected
                })
            );
            assert_eq!((actor, target, positions, effects), before);
            assert_eq!(rng.get_word_pos(), before_rng.get_word_pos());
            assert_eq!(rng.next_u64(), before_rng.clone().next_u64());
        }
    }
}

#[test]
fn fire_spell_lethal_cast_has_one_damage_event_and_one_defeat() {
    let mut actor = caster();
    let mut target = FighterState::new(Attributes::default());
    target.hp = 1;
    let resolution = resolve_action(
        &mut actor,
        &mut target,
        CombatAction::Cast(SpellId::DescantecDeFoc),
        &mut ActiveEffects::default(),
        &mut ChaCha8Rng::seed_from_u64(20),
    )
    .unwrap();
    assert_eq!(target.hp, 0);
    assert_eq!(actor.mana, 45);
    assert!(matches!(
        resolution.combat.as_slice(),
        [CombatEvent::Cast { dmg: 16, .. }, CombatEvent::Defeated]
    ));
}

#[test]
fn fire_spell_rest_recovers_both_pools_in_one_owner_action_without_changing_legacy_event() {
    let mut actor = caster();
    actor.stamina = 1;
    actor.mana = 43;
    let mut effects = ActiveEffects::default();
    effects
        .apply(GUARD, CombatSide::Player, CombatSide::Player)
        .unwrap();
    let resolution = resolve_action(
        &mut actor,
        &mut FighterState::new(Attributes::default()),
        CombatAction::Rest,
        &mut effects,
        &mut ChaCha8Rng::seed_from_u64(20),
    )
    .unwrap();
    assert_eq!((actor.stamina, actor.mana), (21, 50));
    assert_eq!(
        resolution.combat,
        vec![
            CombatEvent::Rested { amount: 20 },
            CombatEvent::ManaRecovered { amount: 7 }
        ]
    );
    assert_eq!(resolution.lifecycle.len(), 1);
}
