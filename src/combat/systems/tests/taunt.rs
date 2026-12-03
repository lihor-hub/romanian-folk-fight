//! Real transaction rejections, public gates and deterministic AI fallback.
use super::*;
use crate::combat::effects::{TAUNT_HIT_PENALTY, TAUNT_HIT_PENALTY_ID};
use bevy::ecs::system::RunSystemOnce;
use bevy::log::{tracing, tracing_subscriber};
use std::sync::{Arc, Mutex};
use tracing_subscriber::{Layer, layer::SubscriberExt};

#[derive(Clone, Default)]
struct GameLogs(Arc<Mutex<Vec<String>>>);
impl<S: tracing::Subscriber> Layer<S> for GameLogs {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        if event.metadata().target().starts_with("romanian_folk_fight") {
            self.0.lock().unwrap().push(format!("{event:?}"));
        }
    }
}
fn direct_taunt(
    mut players: PlayerQuery,
    mut enemies: EnemyQuery,
    mut turn: ResMut<CombatTurn>,
    stores: (
        ResMut<DuelPositions>,
        ResMut<CombatEffects>,
        ResMut<CombatRng>,
    ),
    events: (
        MessageWriter<CombatLogEvent>,
        MessageWriter<EffectLifecycleEvent>,
    ),
) -> bool {
    let (mut positions, mut effects, mut rng) = stores;
    let (mut log, mut lifecycle) = events;
    let side = turn.side;
    let player = players.single_mut().unwrap();
    let enemy = enemies.single_mut().unwrap();
    let (actor, target) = if side == CombatSide::Player {
        (player, enemy)
    } else {
        (enemy, player)
    };
    apply_action(
        CombatAction::Batjocura,
        side,
        actor,
        target,
        &mut turn,
        &mut positions,
        &mut effects.0,
        &mut rng,
        &mut log,
        &mut lifecycle,
        None,
    )
}
fn clear_messages(app: &mut App) {
    app.world_mut()
        .resource_mut::<Messages<CombatLogEvent>>()
        .clear();
    app.world_mut()
        .resource_mut::<Messages<EffectLifecycleEvent>>()
        .clear();
}
fn log_lines(app: &App) -> Vec<String> {
    app.world()
        .resource::<crate::combat::hud::CombatLog>()
        .lines()
        .map(str::to_owned)
        .collect()
}
#[test]
fn taunt_real_ecs_rejections_preserve_owner_pools_rng_turn_logs_messages_presentation() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for case in 0..11 {
            let mut app = test_app();
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::ZERO,
            ));
            app.world_mut().resource_mut::<CombatTurn>().side = side;
            let actor_entity = if side == CombatSide::Player {
                app.world_mut()
                    .query_filtered::<Entity, With<PlayerFighter>>()
                    .single(app.world())
                    .unwrap()
            } else {
                app.world_mut()
                    .query_filtered::<Entity, With<EnemyFighter>>()
                    .single(app.world())
                    .unwrap()
            };
            let target_entity = if side == CombatSide::Enemy {
                app.world_mut()
                    .query_filtered::<Entity, With<PlayerFighter>>()
                    .single(app.world())
                    .unwrap()
            } else {
                app.world_mut()
                    .query_filtered::<Entity, With<EnemyFighter>>()
                    .single(app.world())
                    .unwrap()
            };
            {
                let mut effects = app.world_mut().resource_mut::<CombatEffects>();
                effects
                    .0
                    .apply(TAUNT_HIT_PENALTY, side.opponent(), side)
                    .unwrap();
                effects
                    .0
                    .apply(GUARD, side.opponent(), side.opponent())
                    .unwrap();
                if (7..=9).contains(&case) {
                    let (definition, target) = if case == 7 {
                        (
                            EffectDefinition {
                                id: EffectId("taunt-ecs-lock"),
                                restrictions: &[ActionRestriction::Taunts],
                                ..GUARD
                            },
                            side,
                        )
                    } else {
                        (
                            EffectDefinition {
                                id: EffectId("taunt-ecs-immune"),
                                grants_immunity: &[TAUNT_HIT_PENALTY_ID],
                                ..GUARD
                            },
                            if case == 8 { side.opponent() } else { side },
                        )
                    };
                    effects
                        .0
                        .apply(definition, side.opponent(), target)
                        .unwrap();
                }
            }
            match case {
                0..=4 => {
                    app.world_mut()
                        .entity_mut(actor_entity)
                        .get_mut::<Stamina>()
                        .unwrap()
                        .current = case
                }
                5 => {
                    app.world_mut()
                        .entity_mut(actor_entity)
                        .get_mut::<Health>()
                        .unwrap()
                        .current = 0
                }
                6 => {
                    app.world_mut()
                        .entity_mut(target_entity)
                        .get_mut::<Health>()
                        .unwrap()
                        .current = 0
                }
                10 => {
                    let mut effects = app.world_mut().resource_mut::<CombatEffects>();
                    effects.0 = ActiveEffects::restore(
                        &crate::combat::effects::EffectCheckpoint {
                            sequence: u64::MAX - 1,
                            instances: vec![],
                        },
                        &[],
                    )
                    .unwrap();
                    effects.0.apply(GUARD, side, side).unwrap();
                }
                _ => {}
            }
            clear_messages(&mut app);
            let before = rejected_duel_state(&mut app);
            let lines = log_lines(&app);
            let logs = GameLogs::default();
            let subscriber = tracing_subscriber::Registry::default().with(logs.clone());
            tracing::subscriber::with_default(subscriber, || {
                assert!(!app.world_mut().run_system_once(direct_taunt).unwrap())
            });
            assert!(
                logs.0.lock().unwrap().is_empty(),
                "rejected taunt must not produce diagnostic logs"
            );
            assert_eq!(
                rejected_duel_state(&mut app),
                before,
                "side={side:?} case={case}"
            );
            assert_eq!(log_lines(&app), lines);
            assert!(
                app.world()
                    .resource::<Messages<CombatLogEvent>>()
                    .is_empty()
            );
            assert!(
                app.world()
                    .resource::<Messages<EffectLifecycleEvent>>()
                    .is_empty()
            );
        }
    }
}

#[test]
fn taunt_public_player_gate_rejects_wrong_turn_ended_and_busy_without_expiry() {
    for gate in 0..3 {
        let mut app = test_app();
        app.world_mut()
            .resource_mut::<CombatEffects>()
            .0
            .apply(TAUNT_HIT_PENALTY, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        match gate {
            0 => app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy,
            1 => app.world_mut().resource_mut::<CombatTurn>().over = true,
            _ => app.world_mut().resource_mut::<CombatPresentation>().start(),
        }
        clear_messages(&mut app);
        let before = rejected_duel_state(&mut app);
        let lines = log_lines(&app);
        app.world_mut()
            .write_message(PlayerActionEvent(CombatAction::Batjocura));
        app.world_mut()
            .run_system_once(resolve_player_action)
            .unwrap();
        assert_eq!(rejected_duel_state(&mut app), before);
        assert_eq!(log_lines(&app), lines);
        assert!(
            app.world()
                .resource::<Messages<CombatLogEvent>>()
                .is_empty()
        );
        assert!(
            app.world()
                .resource::<Messages<EffectLifecycleEvent>>()
                .is_empty()
        );
    }
}

#[test]
fn taunt_paused_real_schedule_keeps_effect_and_attempt_inert() {
    use crate::combat::pause::PauseState;
    let mut app = test_app();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::ZERO,
    ));
    app.world_mut()
        .resource_mut::<NextState<PauseState>>()
        .set(PauseState::Paused);
    app.update();
    assert_eq!(
        *app.world().resource::<State<PauseState>>().get(),
        PauseState::Paused
    );
    app.world_mut()
        .resource_mut::<CombatEffects>()
        .0
        .apply(TAUNT_HIT_PENALTY, CombatSide::Enemy, CombatSide::Player)
        .unwrap();
    clear_messages(&mut app);
    let before = rejected_duel_state(&mut app);
    let lines = log_lines(&app);
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Batjocura));
    for _ in 0..8 {
        app.update();
        assert_eq!(rejected_duel_state(&mut app), before);
        assert_eq!(log_lines(&app), lines);
        assert!(
            app.world()
                .resource::<Messages<CombatLogEvent>>()
                .is_empty()
        );
        assert!(
            app.world()
                .resource::<Messages<EffectLifecycleEvent>>()
                .is_empty()
        );
    }
}

#[test]
fn taunt_real_enemy_ai_accepts_both_outcomes_at_cost_five_and_one_sample() {
    for seed in 0..32 {
        for stamina in [5, 6] {
            let mut app = test_app();
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::ZERO,
            ));
            app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
            {
                let mut query = app
                    .world_mut()
                    .query_filtered::<(&mut Attributes, &mut Stamina), With<EnemyFighter>>();
                let (mut attrs, mut pool) = query.single_mut(app.world_mut()).unwrap();
                attrs.carisma = 20;
                pool.current = stamina;
            }
            app.world_mut().resource_mut::<CombatRng>().0 = ChaCha8Rng::seed_from_u64(seed);
            let mut expected = app.world().resource::<CombatRng>().0.clone();
            let roll: i32 = expected.random_range(0..100);
            let success = roll < 60;
            let recipient = if success {
                CombatSide::Player
            } else {
                CombatSide::Enemy
            };
            let player_before = player_pools(&mut app);
            let enemy_before = enemy_pools(&mut app);
            let at = positions(&app);
            clear_messages(&mut app);
            app.update();
            let events: Vec<_> = app
                .world_mut()
                .resource_mut::<Messages<CombatLogEvent>>()
                .drain()
                .collect();
            assert_eq!(events.len(), 1);
            assert_eq!(
                (events[0].actor, events[0].action),
                (CombatSide::Enemy, CombatAction::Batjocura)
            );
            let wanted = if success {
                CombatEvent::Taunted {
                    source: CombatSide::Enemy,
                    target: recipient,
                    hit_penalty: 20,
                    chance_percent: 60,
                    roll,
                }
            } else {
                CombatEvent::TauntBackfired {
                    source: CombatSide::Enemy,
                    target: recipient,
                    hit_penalty: 20,
                    chance_percent: 60,
                    roll,
                }
            };
            assert_eq!(events[0].event, wanted);
            assert_eq!(app.world().resource::<CombatRng>().0, expected);
            assert_eq!(player_pools(&mut app), player_before);
            assert_eq!(enemy_pools(&mut app), (enemy_before.0, enemy_before.1 - 5));
            assert_eq!(positions(&app), at);
            assert_eq!(turn(&app).side, CombatSide::Player);
            assert!(presentation_busy(&app));
            let owner = &app.world().resource::<CombatEffects>().0;
            assert_eq!(
                owner
                    .on(recipient)
                    .find(|e| e.definition.id == TAUNT_HIT_PENALTY_ID)
                    .unwrap()
                    .remaining,
                crate::combat::effects::Duration::Actions(1)
            );
        }
    }
}

#[test]
fn taunt_ai_uses_one_rest_when_restricted_or_either_application_unavailable() {
    for stamina in [5, 6] {
        for case in 0..3 {
            let mut app = test_app();
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::ZERO,
            ));
            app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
            {
                let mut query = app
                    .world_mut()
                    .query_filtered::<(&mut Attributes, &mut Stamina), With<EnemyFighter>>();
                let (mut attrs, mut pool) = query.single_mut(app.world_mut()).unwrap();
                attrs.carisma = 20;
                pool.current = stamina;
            }
            let (definition, target) = if case == 0 {
                (
                    EffectDefinition {
                        id: EffectId("taunt-ai-lock"),
                        restrictions: &[ActionRestriction::Taunts],
                        ..GUARD
                    },
                    CombatSide::Enemy,
                )
            } else {
                (
                    EffectDefinition {
                        id: EffectId("taunt-ai-immunity"),
                        grants_immunity: &[TAUNT_HIT_PENALTY_ID],
                        ..GUARD
                    },
                    if case == 1 {
                        CombatSide::Player
                    } else {
                        CombatSide::Enemy
                    },
                )
            };
            app.world_mut()
                .resource_mut::<CombatEffects>()
                .0
                .apply(definition, CombatSide::Player, target)
                .unwrap();
            clear_messages(&mut app);
            let before = app.world().resource::<CombatRng>().0.clone();
            let player = player_pools(&mut app);
            let positions_before = positions(&app);
            app.update();
            let events: Vec<_> = app
                .world_mut()
                .resource_mut::<Messages<CombatLogEvent>>()
                .drain()
                .collect();
            assert_eq!(events.len(), 1);
            assert_eq!(
                (events[0].actor, events[0].action),
                (CombatSide::Enemy, CombatAction::Rest)
            );
            assert!(matches!(events[0].event, CombatEvent::Rested { .. }));
            assert_eq!(
                app.world().resource::<CombatRng>().0,
                before,
                "no chooser reroll or probability draw on fallback"
            );
            assert_eq!(player_pools(&mut app), player);
            assert_eq!(positions(&app), positions_before);
            assert_eq!(turn(&app).side, CombatSide::Player);
            assert!(presentation_busy(&app));
            assert!(
                app.world()
                    .resource::<CombatEffects>()
                    .0
                    .iter()
                    .all(|e| e.definition.id != TAUNT_HIT_PENALTY_ID)
            );
        }
    }
}
