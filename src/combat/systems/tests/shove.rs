//! Real ECS transaction, bypass rejection, restricted AI and held-window proofs.
use super::*;
use bevy::ecs::system::RunSystemOnce;

// Exercise the real ECS transaction directly for either side, not a UI-only gate.
fn direct_shove(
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
    let (actor, target) = match side {
        CombatSide::Player => (player, enemy),
        CombatSide::Enemy => (enemy, player),
    };
    apply_action(
        CombatAction::Imbrancire,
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

#[test]
fn shove_direct_ecs_rejections_are_full_noops_on_both_sides() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for gap in [140.0, 140.001] {
            for stamina in [7, 8] {
                for restricted in [false, true] {
                    if gap == 140.0 && stamina == 8 && !restricted {
                        continue;
                    }
                    let mut app = test_app();
                    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                        Duration::ZERO,
                    ));
                    app.insert_resource(DuelPositions {
                        player_x: -30.0,
                        enemy_x: -30.0 + gap,
                    });
                    app.world_mut().resource_mut::<CombatTurn>().side = side;
                    match side {
                        CombatSide::Player => {
                            app.world_mut()
                                .query_filtered::<&mut Stamina, With<PlayerFighter>>()
                                .single_mut(app.world_mut())
                                .unwrap()
                                .current = stamina
                        }
                        CombatSide::Enemy => {
                            app.world_mut()
                                .query_filtered::<&mut Stamina, With<EnemyFighter>>()
                                .single_mut(app.world_mut())
                                .unwrap()
                                .current = stamina
                        }
                    }
                    {
                        let mut owner = app.world_mut().resource_mut::<CombatEffects>();
                        owner.0.apply(GUARD, side, side).unwrap();
                        owner
                            .0
                            .apply(GUARD, side.opponent(), side.opponent())
                            .unwrap();
                        if restricted {
                            owner
                                .0
                                .apply(
                                    EffectDefinition {
                                        id: EffectId("shove-ecs-lock"),
                                        restrictions: &[ActionRestriction::Movement],
                                        ..GUARD
                                    },
                                    side.opponent(),
                                    side,
                                )
                                .unwrap();
                        }
                    }
                    app.world_mut()
                        .resource_mut::<Messages<CombatLogEvent>>()
                        .clear();
                    app.world_mut()
                        .resource_mut::<Messages<EffectLifecycleEvent>>()
                        .clear();
                    let before = rejected_duel_state(&mut app);
                    assert!(!app.world_mut().run_system_once(direct_shove).unwrap());
                    assert_eq!(
                        rejected_duel_state(&mut app),
                        before,
                        "{side:?}/{gap}/{stamina}/{restricted}"
                    );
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
    }
}

fn transform_x<M: Component>(app: &mut App) -> f32 {
    app.world_mut()
        .query_filtered::<&Transform, With<M>>()
        .single(app.world())
        .unwrap()
        .translation
        .x
}

fn player_shove_app(reduced_motion: bool, paused: bool) -> App {
    let mut app = test_app_with_motion(PLAYER_ATTRIBUTES, reduced_motion);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::ZERO,
    ));
    if paused {
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
    }
    app.world_mut().resource_mut::<CombatRng>().0 = ChaCha8Rng::seed_from_u64(169);
    app.world_mut()
        .resource_mut::<CombatEffects>()
        .0
        .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
        .unwrap();
    app.update();
    app
}

#[test]
fn shove_real_player_command_pays_eight_without_hp_damage_and_reduced_motion_holds_endpoint() {
    let mut app = player_shove_app(true, true);
    let before_player = player_pools(&mut app);
    let before_enemy = enemy_pools(&mut app);
    let before_rng = app.world().resource::<CombatRng>().0.clone();
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Imbrancire));
    for frame in 0..8 {
        app.update();
        assert_eq!(
            player_pools(&mut app),
            (before_player.0, before_player.1 - 8)
        );
        assert_eq!(enemy_pools(&mut app), before_enemy);
        assert_eq!(
            positions(&app),
            DuelPositions {
                player_x: -30.0,
                enemy_x: 220.0
            }
        );
        assert_eq!(app.world().resource::<CombatRng>().0, before_rng);
        assert_eq!(turn(&app).side, CombatSide::Enemy);
        assert!(presentation_busy(&app));
        assert_eq!(
            app.world()
                .resource::<CombatPresentation>()
                .timer
                .as_ref()
                .unwrap()
                .elapsed(),
            Duration::ZERO
        );
        assert_eq!(transform_x::<PlayerFighter>(&mut app), -30.0);
        assert_eq!(transform_x::<EnemyFighter>(&mut app), 220.0);
        let footwork =
            crate::arena::animation::shove_footwork_sample(app.world_mut(), CombatSide::Enemy)
                .unwrap();
        assert_eq!(
            footwork,
            (110.0, 220.0, Duration::ZERO, Duration::from_millis(450))
        );
        println!(
            "SHOVE_REDUCED_HELD frame={frame} pools={:?}/{:?} positions={:?} footwork={footwork:?} presentation={:?}",
            player_pools(&mut app),
            enemy_pools(&mut app),
            positions(&app),
            app.world().resource::<CombatPresentation>()
        );
    }
    assert!(
        !app.world()
            .resource::<CombatEffects>()
            .0
            .contains(CombatSide::Enemy, super::super::super::effects::GUARD_ID)
    );
}

#[test]
fn shove_normal_motion_finishes_at_460ms_before_500ms_enemy_reply() {
    let mut app = player_shove_app(false, false);
    let rng = app.world().resource::<CombatRng>().0.clone();
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Imbrancire));
    app.update();
    assert_eq!(transform_x::<EnemyFighter>(&mut app), 110.0);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(230),
    ));
    app.update();
    let middle = transform_x::<EnemyFighter>(&mut app);
    assert!(
        middle > 110.0 && middle < 220.0,
        "real normal-motion interpolation: {middle}"
    );
    app.update(); // total460ms, existing500ms gate still holds
    assert_eq!(transform_x::<EnemyFighter>(&mut app), 220.0);
    assert_eq!(transform_x::<PlayerFighter>(&mut app), -30.0);
    assert_eq!(turn(&app).side, CombatSide::Enemy);
    assert!(presentation_busy(&app));
    assert_eq!(app.world().resource::<CombatRng>().0, rng);
    assert_eq!(
        app.world()
            .resource::<CombatPresentation>()
            .timer
            .as_ref()
            .unwrap()
            .elapsed(),
        Duration::from_millis(460)
    );
    println!(
        "SHOVE_NORMAL_460 positions={:?} presentation={:?} generic={:?} virtual={:?}",
        positions(&app),
        app.world().resource::<CombatPresentation>(),
        app.world().resource::<Time>(),
        app.world().resource::<Time<Virtual>>()
    );
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::from_millis(50),
    ));
    app.update();
    assert_eq!(
        turn(&app).side,
        CombatSide::Player,
        "normal enemy reply after gate, not before"
    );
}

#[test]
fn shove_enemy_ai_real_ecs_pays8_and_moves_only_player_without_rng() {
    use crate::combat::effect_adapters::fixtures::{FIGHT_BUFF, FIGHT_DEBUFF};
    let mut app = player_shove_app(true, true);
    let positions = DuelPositions {
        player_x: 190.0,
        enemy_x: 330.0,
    };
    *app.world_mut().resource_mut::<DuelPositions>() = positions;
    app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
    for (mut transform, player) in app.world_mut().query_filtered::<(&mut Transform, Has<PlayerFighter>), Or<(With<PlayerFighter>, With<EnemyFighter>)>>().iter_mut(app.world_mut()) {
        transform.translation.x = if player { 190.0 } else { 330.0 };
    }
    app.world_mut()
        .query_filtered::<&mut Stamina, With<EnemyFighter>>()
        .single_mut(app.world_mut())
        .unwrap()
        .current = 8;
    {
        let mut effects = app.world_mut().resource_mut::<CombatEffects>();
        effects
            .0
            .apply(GUARD, CombatSide::Player, CombatSide::Player)
            .unwrap();
        effects
            .0
            .apply(FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        effects
            .0
            .apply(FIGHT_BUFF, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
    }
    let before_word = app.world().resource::<CombatRng>().0.get_word_pos();
    app.update();
    assert_eq!(player_pools(&mut app), (90, 50));
    assert_eq!(enemy_pools(&mut app), (70, 0));
    assert_eq!(
        *app.world().resource::<DuelPositions>(),
        DuelPositions {
            player_x: 80.0,
            enemy_x: 330.0
        }
    );
    assert_eq!(transform_x::<PlayerFighter>(&mut app), 80.0);
    assert_eq!(transform_x::<EnemyFighter>(&mut app), 330.0);
    assert_eq!(turn(&app).side, CombatSide::Player);
    assert!(presentation_busy(&app));
    assert_eq!(
        app.world().resource::<CombatRng>().0.get_word_pos(),
        before_word
    );
    let effects = &app.world().resource::<CombatEffects>().0;
    assert!(!effects.contains(CombatSide::Player, GUARD.id));
    assert!(!effects.contains(CombatSide::Enemy, GUARD.id));
    assert_eq!(
        effects
            .on(CombatSide::Player)
            .find(|e| e.definition.id == FIGHT_DEBUFF.id)
            .unwrap()
            .remaining,
        crate::combat::effects::Duration::Actions(3)
    );
    assert_eq!(
        effects
            .on(CombatSide::Enemy)
            .find(|e| e.definition.id == FIGHT_BUFF.id)
            .unwrap()
            .remaining,
        crate::combat::effects::Duration::Actions(2)
    );
}

#[test]
fn shove_real_settings_keyboard_round_trip_preserves_duel_and_enables_held_endpoint() {
    use crate::settings::{SettingsAction, SettingsPlugin, SettingsSave, SettingsStore};
    use crate::ui_widgets::focus::InputFocus;
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct Memory(Arc<Mutex<Option<String>>>);
    impl crate::save::SaveBackend for Memory {
        fn store(&self, value: &str) {
            *self.0.lock().unwrap() = Some(value.into());
        }
        fn load(&self) -> Option<String> {
            self.0.lock().unwrap().clone()
        }
        fn clear(&self) {
            *self.0.lock().unwrap() = None;
        }
    }
    fn enter(app: &mut App, entity: Entity) {
        app.world_mut()
            .resource_mut::<InputFocus>()
            .set(entity, bevy::input_focus::FocusCause::Navigated);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Enter);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::Enter);
        keys.clear();
    }
    fn pause_button(app: &mut App, action: crate::combat::pause::PauseAction) -> Entity {
        app.world_mut()
            .query::<(Entity, &crate::combat::pause::PauseAction)>()
            .iter(app.world())
            .find(|(_, candidate)| **candidate == action)
            .unwrap()
            .0
    }
    fn settings_button(app: &mut App, action: SettingsAction) -> Entity {
        app.world_mut()
            .query::<(Entity, &SettingsAction)>()
            .iter(app.world())
            .find(|(_, candidate)| **candidate == action)
            .unwrap()
            .0
    }
    let mut app = player_shove_app(false, true);
    app.insert_resource(crate::audio::AudioSettings::default());
    let memory = Memory::default();
    app.insert_resource(SettingsStore::with_backend(memory.clone()));
    app.add_plugins(SettingsPlugin);
    app.update();
    let before = rejected_duel_state(&mut app);
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::Escape);
    app.update();
    app.world_mut()
        .resource_mut::<ButtonInput<KeyCode>>()
        .reset_all();
    app.update();
    let settings = pause_button(&mut app, crate::combat::pause::PauseAction::Settings);
    enter(&mut app, settings);
    app.update();
    app.update();
    let toggle = settings_button(&mut app, SettingsAction::ToggleReducedMotion);
    enter(&mut app, toggle);
    app.update();
    assert!(
        app.world()
            .resource::<AccessibilityPreferences>()
            .reduced_motion
    );
    let saved = app.world().resource::<SettingsStore>().load().unwrap();
    assert!(SettingsSave::from_json(&saved).unwrap().reduced_motion);
    let back = settings_button(&mut app, SettingsAction::Back);
    enter(&mut app, back);
    app.update();
    let resume = pause_button(&mut app, crate::combat::pause::PauseAction::Resume);
    enter(&mut app, resume);
    app.update();
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    assert_eq!(
        rejected_duel_state(&mut app),
        before,
        "settings must not heal/spend/advance effects/RNG/turn/positions/presentation"
    );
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
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Imbrancire));
    app.update();
    assert_eq!(player_pools(&mut app), (90, 42));
    assert_eq!(enemy_pools(&mut app), (70, 40));
    assert_eq!(transform_x::<PlayerFighter>(&mut app), -30.0);
    assert_eq!(transform_x::<EnemyFighter>(&mut app), 220.0);
    assert_eq!(turn(&app).side, CombatSide::Enemy);
    assert!(presentation_busy(&app));
    assert_eq!(
        app.world().resource::<CombatRng>().0.get_word_pos(),
        before.rng_position
    );
}

#[cfg(feature = "review")]
#[test]
fn shove_existing_advance_time_command_paused_clock_diagnostic() {
    #[derive(Resource, Default)]
    struct PendingProbe(Option<&'static str>);
    fn replay(mut clock: ResMut<Time<Virtual>>, mut request: ResMut<PendingProbe>) {
        if let Some(json) = request.0.take() {
            crate::review::replay_advance_time_command_for_test(json, &mut clock);
        }
    }
    let mut app = player_shove_app(false, true);
    app.init_resource::<PendingProbe>();
    // Same declared Update ordering as poll_review_commands; native storage
    // has no browser localStorage, so replay the decoded command's SAME helper.
    app.add_systems(
        Update,
        replay
            .before(crate::flow::FlowIntentEmission)
            .before(crate::combat::action_palette::handle_category_buttons),
    );
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Imbrancire));
    app.update();
    let before = app.world().resource::<CombatRng>().0.clone();
    let start = app.world().resource::<Time<Virtual>>().elapsed();
    for (json, expected_ms) in [
        (r#"{"cmd":"advanceTime","seconds":0.46}"#, 460),
        (r#"{"cmd":"advanceTime","seconds":0.05}"#, 510),
    ] {
        app.world_mut().resource_mut::<PendingProbe>().0 = Some(json);
        app.update();
        let elapsed = app.world().resource::<Time<Virtual>>().elapsed() - start;
        assert!((elapsed.as_secs_f64() - f64::from(expected_ms) / 1000.0).abs() < 0.000001);
        assert_eq!(app.world().resource::<Time>().delta(), Duration::ZERO);
        assert_eq!(
            app.world()
                .resource::<CombatPresentation>()
                .timer
                .as_ref()
                .unwrap()
                .elapsed(),
            Duration::ZERO
        );
        let step =
            crate::arena::animation::shove_footwork_sample(app.world_mut(), CombatSide::Enemy)
                .unwrap();
        assert_eq!(
            step,
            (110.0, 220.0, Duration::ZERO, Duration::from_millis(450))
        );
        assert_eq!(transform_x::<EnemyFighter>(&mut app), 110.0);
        assert_eq!(turn(&app).side, CombatSide::Enemy);
        assert_eq!(app.world().resource::<CombatRng>().0, before);
        println!(
            "ADVANCE_TIME_DIAGNOSTIC command={json} generic={:?} virtual={:?} footwork={step:?} presentation={:?}",
            app.world().resource::<Time>(),
            app.world().resource::<Time<Virtual>>(),
            app.world().resource::<CombatPresentation>()
        );
        app.update(); // next TimePlugin copy carries elapsed, but zero paused delta
        assert_eq!(app.world().resource::<Time>().delta(), Duration::ZERO);
        assert_eq!(transform_x::<EnemyFighter>(&mut app), 110.0);
    }
}

#[test]
fn shove_restricted_enemy_chooses_one_rest_with_no_reroll() {
    let mut app = test_app();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::ZERO,
    ));
    app.insert_resource(DuelPositions {
        player_x: 190.0,
        enemy_x: 330.0,
    });
    app.world_mut()
        .query_filtered::<&mut Stamina, With<EnemyFighter>>()
        .single_mut(app.world_mut())
        .unwrap()
        .current = 8;
    app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
    app.world_mut().resource_mut::<CombatRng>().0 = ChaCha8Rng::seed_from_u64(169);
    app.world_mut()
        .resource_mut::<CombatEffects>()
        .0
        .apply(
            EffectDefinition {
                id: EffectId("shove-ai-lock"),
                restrictions: &[ActionRestriction::Movement],
                ..GUARD
            },
            CombatSide::Player,
            CombatSide::Enemy,
        )
        .unwrap();
    let before_player = player_pools(&mut app);
    let before_enemy = enemy_pools(&mut app);
    let before_rng = app.world().resource::<CombatRng>().0.clone();
    let before_positions = positions(&app);
    app.world_mut()
        .resource_mut::<Messages<CombatLogEvent>>()
        .clear();
    app.update();
    assert_eq!(turn(&app).side, CombatSide::Player);
    assert!(presentation_busy(&app));
    assert_eq!(player_pools(&mut app), before_player);
    assert_eq!(enemy_pools(&mut app), (before_enemy.0, 28));
    assert_eq!(positions(&app), before_positions);
    assert_eq!(app.world().resource::<CombatRng>().0, before_rng);
    let logs: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<CombatLogEvent>>()
        .drain()
        .collect();
    assert!(matches!(
        logs.as_slice(),
        [CombatLogEvent {
            actor: CombatSide::Enemy,
            action: CombatAction::Rest,
            event: CombatEvent::Rested { amount: 20 }
        }]
    ));
}
