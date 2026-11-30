//! #169: fixed-seed, both-side authoritative displacement contracts.
use super::*;
use crate::combat::effects::{Duration, EffectDefinition, EffectId, RemovalReason};

#[test]
fn shove_rejections_preserve_full_duel_and_prioritize_restriction_reach_cost() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for separation in [140.0, 140.001] {
            for stamina in [7, 8, 9] {
                for locked in [false, true] {
                    let mut actor = fighter();
                    actor.stamina = stamina;
                    let mut target = fighter();
                    let mut positions = DuelPositions {
                        player_x: -30.0,
                        enemy_x: -30.0 + separation,
                    };
                    let mut effects = ActiveEffects::default();
                    effects.apply(GUARD, side, side).unwrap();
                    effects
                        .apply(GUARD, side.opponent(), side.opponent())
                        .unwrap();
                    // Target lock is not forced-displacement immunity.
                    let lock = EffectDefinition {
                        id: EffectId("shove-lock"),
                        duration: Duration::Actions(2),
                        restrictions: &[ActionRestriction::Movement],
                        ..GUARD
                    };
                    effects.apply(lock, side, side.opponent()).unwrap();
                    if locked {
                        effects.apply(lock, side.opponent(), side).unwrap();
                    }
                    let expected = if locked {
                        Some(ActionError::Effect(EffectError::ActionRestricted(
                            ActionRestriction::Movement,
                        )))
                    } else if separation > SHOVE_REACH {
                        Some(ActionError::ShoveUnavailable(ShoveRejection::OutOfReach))
                    } else if stamina < SHOVE_COST {
                        Some(ActionError::ShoveUnavailable(ShoveRejection::OutOfStamina))
                    } else {
                        None
                    };
                    let before = (actor, target, positions, effects.clone());
                    let mut rng = ChaCha8Rng::seed_from_u64(169);
                    let untouched = rng.clone();
                    let result = resolve_action_positioned(
                        &mut actor,
                        &mut target,
                        CombatAction::Imbrancire,
                        DuelContext {
                            positions: &mut positions,
                            effects: &mut effects,
                        },
                        side,
                        &mut rng,
                    );
                    if let Some(error) = expected {
                        assert_eq!(
                            result,
                            Err(error),
                            "{side:?}/{separation}/{stamina}/{locked}"
                        );
                        assert_eq!((actor, target, positions, effects), before);
                    } else {
                        assert!(result.is_ok());
                        assert_eq!(actor.stamina, stamina - 8);
                        assert_eq!(actor.hp, before.0.hp);
                        assert_eq!(target, before.1);
                        assert_eq!(
                            effects
                                .on(side.opponent())
                                .find(|e| e.definition.id == lock.id)
                                .unwrap()
                                .remaining,
                            Duration::Actions(2)
                        );
                    }
                    assert_eq!(rng, untouched);
                }
            }
        }
    }
}

#[test]
fn shove_cancels_only_target_guard_and_advances_only_actor_even_at_zero() {
    for (positions, side) in [
        (DuelPositions::starting(), CombatSide::Player),
        (DuelPositions::starting(), CombatSide::Enemy),
        (
            DuelPositions {
                player_x: 190.0,
                enemy_x: 330.0,
            },
            CombatSide::Player,
        ),
        (
            DuelPositions {
                player_x: -150.0,
                enemy_x: -10.0,
            },
            CombatSide::Enemy,
        ),
    ] {
        let mut positions = positions;
        let from = positions;
        let mut effects = ActiveEffects::default();
        effects.apply(GUARD, side, side).unwrap();
        effects.apply(GUARD, side, side.opponent()).unwrap();
        let other = EffectDefinition {
            id: EffectId("shove-unrelated"),
            duration: Duration::Actions(2),
            ..GUARD
        };
        effects.apply(other, side, side).unwrap();
        effects.apply(other, side, side.opponent()).unwrap();
        let untouched_target = effects
            .on(side.opponent())
            .find(|e| e.definition.id == other.id)
            .unwrap()
            .clone();
        let mut actor = fighter();
        let mut target = fighter();
        let mut rng = ChaCha8Rng::seed_from_u64(169);
        let before_rng = rng.clone();
        let resolution = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::Imbrancire,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng,
        )
        .unwrap();
        assert_eq!(rng, before_rng);
        assert!(!effects.contains(side, GUARD_ID));
        assert!(!effects.contains(side.opponent(), GUARD_ID));
        assert_eq!(effects.on(side.opponent()).next(), Some(&untouched_target));
        assert_eq!(
            effects.on(side).next().unwrap().remaining,
            Duration::Actions(1)
        );
        assert!(matches!(resolution.lifecycle.as_slice(), [
            LifecycleEvent::Removed { effect: cancelled, reason: RemovalReason::Cancelled },
            LifecycleEvent::Removed { effect: expired, reason: RemovalReason::Expired },
            LifecycleEvent::Advanced(advanced)
        ] if cancelled.target == side.opponent() && cancelled.definition.id == GUARD_ID
            && cancelled.remaining == Duration::Actions(1) && expired.target == side
            && expired.definition.id == GUARD_ID && advanced.target == side && advanced.definition.id == other.id));
        println!(
            "SHOVE_GUARD seed=169 side={side:?} from={from:?} to={positions:?} combat={:?} lifecycle={:?} owner={:?} rng_word={} next_rng={}",
            resolution.combat,
            resolution.lifecycle,
            effects.checkpoint(),
            rng.get_word_pos(),
            roll(&mut rng.clone())
        );
    }
}

#[test]
fn shove_next_in_reach_strike_has_no_obsolete_guard_reduction() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        let mut actor = fighter();
        let mut target = fighter();
        let mut positions = DuelPositions::starting();
        let mut effects = ActiveEffects::default();
        effects
            .apply(GUARD, side.opponent(), side.opponent())
            .unwrap();
        let mut rng = rng_hit_no_crit(); // existing forced-branch fixture, not a new winning-seed search
        let before_rng = rng.clone();
        resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::Imbrancire,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng,
        )
        .unwrap();
        assert_eq!(rng, before_rng);
        assert_eq!(target.hp, 100);
        assert!(!positions.in_melee_reach());
        resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::StepForward,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng,
        )
        .unwrap();
        assert!(positions.in_melee_reach());
        let result = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng,
        )
        .unwrap();
        assert_eq!(result.combat, vec![CombatEvent::Hit { dmg: 6 }]);
        assert_eq!(target.hp, 94);
        effects
            .apply(GUARD, side.opponent(), side.opponent())
            .unwrap();
        let guarded = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::QuickStrike,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng_hit_no_crit(),
        )
        .unwrap();
        assert_eq!(guarded.combat, vec![CombatEvent::Blocked { dmg: 3 }]);
    }
}

#[test]
fn shove_center_partial_zero_and_own_corner_are_authoritative() {
    for (player_x, enemy_x, side, expected_player, expected_enemy) in [
        (-30.0, 110.0, CombatSide::Player, -30.0, 220.0),
        (-30.0, 110.0, CombatSide::Enemy, -140.0, 110.0),
        (160.0, 300.0, CombatSide::Player, 160.0, 330.0),
        (-120.0, 20.0, CombatSide::Enemy, -150.0, 20.0),
        (190.0, 330.0, CombatSide::Player, 190.0, 330.0),
        (-150.0, -10.0, CombatSide::Enemy, -150.0, -10.0),
        (-150.0, -10.0, CombatSide::Player, -150.0, 100.0),
        (190.0, 330.0, CombatSide::Enemy, 80.0, 330.0),
    ] {
        let mut positions = DuelPositions { player_x, enemy_x };
        let from = positions;
        let mut actor = fighter();
        actor.stamina = 8;
        let mut target = fighter();
        let original_actor = actor;
        let original_target = target;
        let mut effects = ActiveEffects::default();
        let mut rng = ChaCha8Rng::seed_from_u64(169);
        let before_rng = rng.clone();
        let resolution = resolve_action_positioned(
            &mut actor,
            &mut target,
            CombatAction::Imbrancire,
            DuelContext {
                positions: &mut positions,
                effects: &mut effects,
            },
            side,
            &mut rng,
        )
        .unwrap();
        let expected = DuelPositions {
            player_x: expected_player,
            enemy_x: expected_enemy,
        };
        assert_eq!(positions, expected);
        assert_eq!(
            actor,
            FighterState {
                stamina: 0,
                ..original_actor
            }
        );
        assert_eq!(target, original_target);
        assert_eq!(rng, before_rng);
        assert_eq!(
            resolution.combat,
            vec![CombatEvent::Shoved {
                source: side,
                target: side.opponent(),
                from,
                to: expected,
            }]
        );
        assert!(resolution.lifecycle.is_empty());
        assert!(positions.separation() >= MIN_SEPARATION);
        assert_eq!(positions.x_of(side), from.x_of(side));
        println!(
            "seed=169 source={side:?} target={:?} before={from:?} after={positions:?} actual={} actor={actor:?} target_state={target:?} events={:?} next_rng={} ",
            side.opponent(),
            positions.x_of(side.opponent()) - from.x_of(side.opponent()),
            resolution.combat,
            roll(&mut rng.clone())
        );
    }
}
