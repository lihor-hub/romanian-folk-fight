//! Actual ECS transactions/queued command adapter, never a palette simulation.
use super::*;
use crate::spells::{CastRejection, CasterState, KnownSpells, Mana, SpellId};
use bevy::ecs::system::RunSystemOnce;
const FIRE: CombatAction = CombatAction::Cast(SpellId::DescantecDeFoc);
fn caster_app(current: Option<i32>) -> App {
    // Authored legal caster preset, initiative tied with Solomonar so neither
    // fixture setup nor a hidden initial enemy action spends its starting mana.
    let attributes = crate::creation::HeroPreset::Haiducul.attributes();
    let mut caster = CasterState::new_hero(&attributes);
    if let Some(current) = current {
        caster.current_mana = current;
    }
    let index = crate::roster::LADDER
        .iter()
        .position(|npc| npc.name == "Solomonar")
        .unwrap();
    let mut app = test_app_with_build(attributes, caster, index);
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        Duration::ZERO,
    ));
    clear(&mut app);
    app
}
fn clear(app: &mut App) {
    app.world_mut()
        .resource_mut::<Messages<CombatLogEvent>>()
        .clear();
    app.world_mut()
        .resource_mut::<Messages<EffectLifecycleEvent>>()
        .clear();
    app.world_mut()
        .resource_mut::<Messages<PlayerActionEvent>>()
        .clear();
}
fn logs(app: &mut App) -> Vec<CombatLogEvent> {
    app.world_mut()
        .resource_mut::<Messages<CombatLogEvent>>()
        .drain()
        .collect()
}
fn guards(app: &mut App) {
    let mut effects = app.world_mut().resource_mut::<CombatEffects>();
    for side in [CombatSide::Player, CombatSide::Enemy] {
        effects.0.apply(GUARD, side, side).unwrap();
    }
}
fn direct_cast(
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
    mut run: ResMut<PlayerCharacter>,
) -> bool {
    let (mut positions, mut effects, mut rng) = stores;
    let (mut log, mut lifecycle) = events;
    let player = players.single_mut().unwrap();
    let enemy = enemies.single_mut().unwrap();
    let side = turn.side;
    let (actor, target) = if side == CombatSide::Player {
        (player, enemy)
    } else {
        (enemy, player)
    };
    apply_action(
        FIRE,
        side,
        actor,
        target,
        &mut turn,
        &mut positions,
        &mut effects.0,
        &mut rng,
        &mut log,
        &mut lifecycle,
        Some(&mut run),
    )
}

#[test]
fn fire_ecs_paid_transaction_matches_one_engine_boundary_and_same_call_run_writeback_on_both_sides()
{
    for side in [CombatSide::Player, CombatSide::Enemy] {
        let mut app = caster_app(None);
        guards(&mut app);
        app.world_mut().resource_mut::<CombatTurn>().side = side;
        let mut player = base_rule_snapshot::<PlayerFighter>(&mut app);
        let mut enemy = base_rule_snapshot::<EnemyFighter>(&mut app);
        let mut expected_positions = positions(&app);
        let mut expected_effects = app.world().resource::<CombatEffects>().0.clone();
        let mut expected_rng = app.world().resource::<CombatRng>().0.clone();
        let (actor, target) = if side == CombatSide::Player {
            (&mut player, &mut enemy)
        } else {
            (&mut enemy, &mut player)
        };
        let expected = engine::resolve_action_positioned(
            actor,
            target,
            FIRE,
            engine::DuelContext {
                positions: &mut expected_positions,
                effects: &mut expected_effects,
            },
            side,
            &mut expected_rng,
        )
        .unwrap();
        let before = rejected_duel_state(&mut app);
        assert!(app.world_mut().run_system_once(direct_cast).unwrap());
        assert_eq!(base_rule_snapshot::<PlayerFighter>(&mut app), player);
        assert_eq!(base_rule_snapshot::<EnemyFighter>(&mut app), enemy);
        assert_eq!(
            app.world().resource::<PlayerCharacter>().caster,
            CasterState {
                current_mana: player.mana,
                known: player.known_spells
            },
            "authoritative run updated INSIDE accepted call before consumers"
        );
        assert_eq!(
            app.world().resource::<CombatEffects>().0,
            expected_effects,
            "exactly one owner boundary; opposing Guard does not tick"
        );
        assert_eq!(positions(&app), expected_positions);
        assert_eq!(
            app.world().resource::<CombatRng>().0.get_word_pos(),
            before.rng_position
        );
        let events = logs(&mut app);
        assert_eq!(
            events.iter().map(|event| event.event).collect::<Vec<_>>(),
            expected.combat
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(event.event, CombatEvent::Cast { .. }))
                .count(),
            1
        );
        assert!(
            !events.iter().any(|event| matches!(
                event.event,
                CombatEvent::Hit { .. } | CombatEvent::Crit { .. } | CombatEvent::Blocked { .. }
            )),
            "no duplicate melee damage event"
        );
        assert_eq!(turn(&app).side, side.opponent());
    }
}

#[test]
fn fire_ecs_real_command_rejections_emit_exactly_one_typed_event_and_preserve_complete_duel() {
    for case in [
        "mana",
        "knowledge",
        "capacity",
        "base0",
        "effective0",
        "restricted",
        "wrongturn",
        "over",
        "busy",
        "geometry",
    ] {
        let mut app = caster_app(None);
        guards(&mut app);
        let player = app
            .world_mut()
            .query_filtered::<Entity, With<PlayerFighter>>()
            .single(app.world())
            .unwrap();
        let expected = match case {
            "mana" => {
                app.world_mut().get_mut::<Mana>(player).unwrap().current = 4;
                CastRejection::InsufficientMana
            }
            "knowledge" => {
                app.world_mut()
                    .entity_mut(player)
                    .insert(KnownSpells::EMPTY);
                CastRejection::UnknownSpell
            }
            "capacity" => {
                app.world_mut().get_mut::<Mana>(player).unwrap().max += 1;
                CastRejection::InvalidCasterState
            }
            "base0" => {
                app.world_mut().get_mut::<Attributes>(player).unwrap().magie = 0;
                CastRejection::InsufficientMagic
            }
            "effective0" | "restricted" => {
                use crate::combat::effects::{Stat, StatModifier};
                let definition = EffectDefinition {
                    id: EffectId("fixture-fire-preflight"),
                    modifiers: if case == "effective0" {
                        &[StatModifier {
                            stat: Stat::Attribute(crate::character::AttributeKind::Magie),
                            amount: -100,
                        }]
                    } else {
                        &[]
                    },
                    restrictions: if case == "restricted" {
                        &[ActionRestriction::Spells]
                    } else {
                        &[]
                    },
                    ..crate::combat::effect_adapters::fixtures::FIGHT_DEBUFF
                };
                app.world_mut()
                    .resource_mut::<CombatEffects>()
                    .0
                    .apply(definition, CombatSide::Enemy, CombatSide::Player)
                    .unwrap();
                if case == "effective0" {
                    CastRejection::InsufficientMagic
                } else {
                    CastRejection::Restricted
                }
            }
            "wrongturn" => {
                app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
                CastRejection::WrongTurn
            }
            "over" => {
                app.world_mut().resource_mut::<CombatTurn>().over = true;
                CastRejection::NotLiveDuel
            }
            "busy" => {
                app.world_mut().resource_mut::<CombatPresentation>().start();
                CastRejection::Busy
            }
            "geometry" => {
                app.insert_resource(DuelPositions {
                    player_x: 0.,
                    enemy_x: 0.,
                });
                CastRejection::NotLiveDuel
            }
            _ => unreachable!(),
        };
        let before = rejected_duel_state(&mut app);
        app.world_mut().write_message(PlayerActionEvent(FIRE));
        app.world_mut()
            .run_system_once(resolve_player_action)
            .unwrap();
        assert_eq!(
            rejected_duel_state(&mut app),
            before,
            "complete no-op {case}"
        );
        let events = logs(&mut app);
        assert_eq!(events.len(), 1, "{case}");
        assert_eq!(events[0].action, FIRE);
        assert_eq!(
            events[0].event,
            CombatEvent::OutOfMana {
                spell: SpellId::DescantecDeFoc,
                reason: expected
            },
            "{case}"
        );
        assert!(
            app.world()
                .resource::<Messages<EffectLifecycleEvent>>()
                .is_empty()
        );
    }
}

#[test]
fn fire_ecs_missing_required_caster_components_fail_closed_without_phantom_mana() {
    for side in [CombatSide::Player, CombatSide::Enemy] {
        for component in ["mana", "knowledge"] {
            let mut app = caster_app(None);
            guards(&mut app);
            let entity = match side {
                CombatSide::Player => app
                    .world_mut()
                    .query_filtered::<Entity, With<PlayerFighter>>()
                    .single(app.world())
                    .unwrap(),
                CombatSide::Enemy => app
                    .world_mut()
                    .query_filtered::<Entity, With<EnemyFighter>>()
                    .single(app.world())
                    .unwrap(),
            };
            if component == "mana" {
                app.world_mut().entity_mut(entity).remove::<Mana>();
            } else {
                app.world_mut().entity_mut(entity).remove::<KnownSpells>();
            }
            let before = (
                player_pools(&mut app),
                enemy_pools(&mut app),
                positions(&app),
                turn(&app),
                app.world().resource::<CombatEffects>().0.clone(),
                app.world().resource::<CombatRng>().0.get_word_pos(),
                app.world().resource::<PlayerCharacter>().caster,
                format!("{:?}", app.world().resource::<CombatPresentation>()),
            );
            app.world_mut().write_message(PlayerActionEvent(FIRE));
            app.world_mut()
                .run_system_once(resolve_player_action)
                .unwrap();
            let after = (
                player_pools(&mut app),
                enemy_pools(&mut app),
                positions(&app),
                turn(&app),
                app.world().resource::<CombatEffects>().0.clone(),
                app.world().resource::<CombatRng>().0.get_word_pos(),
                app.world().resource::<PlayerCharacter>().caster,
                format!("{:?}", app.world().resource::<CombatPresentation>()),
            );
            assert_eq!(after, before);
            let events = logs(&mut app);
            assert_eq!(events.len(), 1);
            assert_eq!(
                events[0].event,
                CombatEvent::OutOfMana {
                    spell: SpellId::DescantecDeFoc,
                    reason: CastRejection::InvalidCasterState
                }
            );
            if component == "mana" {
                assert!(app.world().get::<Mana>(entity).is_none());
            } else {
                assert!(app.world().get::<KnownSpells>(entity).is_none());
            }
            assert!(
                app.world()
                    .resource::<Messages<EffectLifecycleEvent>>()
                    .is_empty()
            );
        }
    }
}

#[test]
fn fire_ecs_queued_rejection_does_not_starve_later_rest_or_double_tick_and_rest_writes_run() {
    let mut app = caster_app(Some(3));
    guards(&mut app);
    let before = rejected_duel_state(&mut app);
    app.world_mut().write_message(PlayerActionEvent(FIRE));
    app.world_mut()
        .write_message(PlayerActionEvent(CombatAction::Rest));
    app.world_mut()
        .run_system_once(resolve_player_action)
        .unwrap();
    let events = logs(&mut app);
    assert_eq!(events.len(), 3);
    assert_eq!(
        events[0].event,
        CombatEvent::OutOfMana {
            spell: SpellId::DescantecDeFoc,
            reason: CastRejection::InsufficientMana
        }
    );
    assert!(matches!(events[1].event, CombatEvent::Rested { .. }));
    assert_eq!(events[2].event, CombatEvent::ManaRecovered { amount: 7 });
    assert_eq!(
        app.world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        10
    );
    assert_eq!(base_rule_snapshot::<PlayerFighter>(&mut app).mana, 10);
    assert_eq!(turn(&app).side, CombatSide::Enemy);
    assert!(app.world().resource::<CombatPresentation>().is_busy());
    assert_eq!(
        app.world().resource::<CombatRng>().0.get_word_pos(),
        before.rng_position
    );
    assert_eq!(
        app.world()
            .resource::<CombatEffects>()
            .0
            .on(CombatSide::Enemy)
            .collect::<Vec<_>>(),
        before.effects.on(CombatSide::Enemy).collect::<Vec<_>>()
    );
    assert!(
        app.world()
            .resource::<CombatEffects>()
            .0
            .on(CombatSide::Player)
            .next()
            .is_none()
    );
}

#[test]
fn fire_ecs_real_enemy_policy_casts_first_or_one_restricted_rest_without_chooser_rng() {
    for restricted in [false, true] {
        let mut app = caster_app(None);
        guards(&mut app);
        app.world_mut().resource_mut::<CombatTurn>().side = CombatSide::Enemy;
        if restricted {
            let definition = EffectDefinition {
                id: EffectId("fixture-solomonar-spells-locked"),
                restrictions: &[ActionRestriction::Spells],
                ..crate::combat::effect_adapters::fixtures::FIGHT_DEBUFF
            };
            app.world_mut()
                .resource_mut::<CombatEffects>()
                .0
                .apply(definition, CombatSide::Player, CombatSide::Enemy)
                .unwrap();
        }
        let before = rejected_duel_state(&mut app);
        let player = base_rule_snapshot::<PlayerFighter>(&mut app);
        app.world_mut().run_system_once(enemy_turn).unwrap();
        let events = logs(&mut app);
        assert_eq!(
            events.len(),
            1,
            "one choice/one action, no rejection/reroll"
        );
        let after_enemy = base_rule_snapshot::<EnemyFighter>(&mut app);
        if restricted {
            assert_eq!(events[0].action, CombatAction::Rest);
            assert!(matches!(events[0].event, CombatEvent::Rested { .. }));
            assert_eq!(after_enemy.mana, 80);
            assert_eq!(player_pools(&mut app).0, before.pools.0.0);
        } else {
            let damage = SpellId::DescantecDeFoc
                .definition()
                .damage(8, player.armor, true);
            assert_eq!(events[0].action, FIRE);
            assert!(
                matches!(events[0].event,CombatEvent::Cast{source:CombatSide::Enemy,target:CombatSide::Player,mana_paid:5,dmg,..} if dmg==damage)
            );
            assert_eq!(after_enemy.mana, 75);
            assert_eq!(player_pools(&mut app).0, before.pools.0.0 - damage);
        }
        assert_eq!(
            app.world().resource::<CombatRng>().0.get_word_pos(),
            before.rng_position
        );
        assert_eq!(
            app.world()
                .resource::<CombatRng>()
                .0
                .clone()
                .random_range(0..100u32),
            before.next_roll
        );
        assert_eq!(
            app.world().resource::<PlayerCharacter>().caster,
            before.run_caster.unwrap()
        );
        assert_eq!(
            app.world()
                .resource::<CombatEffects>()
                .0
                .on(CombatSide::Player)
                .collect::<Vec<_>>(),
            before.effects.on(CombatSide::Player).collect::<Vec<_>>()
        );
        assert!(
            !app.world()
                .resource::<CombatEffects>()
                .0
                .on(CombatSide::Enemy)
                .any(|effect| effect.definition.id == GUARD_ID)
        );
        assert_eq!(turn(&app).side, CombatSide::Player);
        assert!(app.world().resource::<CombatPresentation>().is_busy());
    }
}

#[test]
fn fire_ecs_real_accepted_command_depletes_authoritative_run_and_next_fight_does_not_refill() {
    let mut app = caster_app(Some(5));
    app.world_mut().write_message(PlayerActionEvent(FIRE));
    app.world_mut()
        .run_system_once(resolve_player_action)
        .unwrap();
    assert_eq!(
        app.world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        0
    );
    assert_eq!(base_rule_snapshot::<PlayerFighter>(&mut app).mana, 0);
    assert!(app.world().resource::<CombatPresentation>().is_busy());
    assert!(matches!(
        logs(&mut app).as_slice(),
        [CombatLogEvent {
            event: CombatEvent::Cast { mana_paid: 5, .. },
            ..
        }]
    ));
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Town);
    app.update();
    assert_eq!(
        app.world_mut()
            .query_filtered::<Entity, With<PlayerFighter>>()
            .iter(app.world())
            .count(),
        0
    );
    assert_eq!(
        app.world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        0
    );
    app.world_mut()
        .resource_mut::<NextState<GameState>>()
        .set(GameState::Fight);
    app.update();
    let restored = base_rule_snapshot::<PlayerFighter>(&mut app);
    assert_eq!(restored.mana, 0);
    assert_eq!(restored.max_mana, 10);
    assert_eq!(restored.known_spells, KnownSpells::FIRE);
    assert_eq!(
        app.world()
            .resource::<PlayerCharacter>()
            .caster
            .current_mana,
        0
    );
}

#[test]
fn fire_ecs_authored_roster_trains_only_solomonar_other_npcs_keep_reserved_capacity_but_empty_books()
 {
    let attributes = crate::creation::HeroPreset::Haiducul.attributes();
    for (index, opponent) in crate::roster::LADDER.iter().enumerate() {
        let mut app = test_app_with_build(attributes, CasterState::new_hero(&attributes), index);
        let state = base_rule_snapshot::<EnemyFighter>(&mut app);
        if opponent.name == "Solomonar" {
            assert_eq!(state.known_spells, KnownSpells::FIRE);
            assert_eq!(state.mana, 80);
            assert_eq!(state.max_mana, 80);
        } else {
            assert_eq!(state.known_spells, KnownSpells::EMPTY);
            // PRE-EDIT-DESIGN approved NORMAL base-derived NPC capacity,
            // reserved but not an active spell/HUD path; never zero it as
            // a workaround for this test's original false zero-pool premise.
            assert_eq!(
                state.max_mana,
                crate::character::stats::max_mana(&state.attributes)
            );
            assert_eq!(state.mana, state.max_mana);
        }
    }
}
