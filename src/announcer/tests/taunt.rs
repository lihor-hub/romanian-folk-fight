//! Production plugins, fixed seed9, AFTER ordinary intro; no mock GREEN.
use super::*;
use crate::character::{Health, Stamina};
use crate::combat::effect_adapters::fixtures::FIGHT_BUFF;
use crate::combat::effects::{
    Duration as EffectDuration, GUARD, LifecycleEvent, RemovalReason, TAUNT_HIT_PENALTY_ID,
};
use crate::combat::systems::{
    CombatEffects, CombatPresentation, EffectLifecycleEvent, PlayerActionEvent,
};
fn pools<M: Component>(app: &mut App) -> (i32, i32, i32, i32) {
    let (hp, stamina) = app
        .world_mut()
        .query_filtered::<(&Health, &Stamina), With<M>>()
        .single(app.world())
        .unwrap();
    (hp.current, hp.max, stamina.current, stamina.max)
}
#[test]
fn taunt_production_plugins_after_normal_intro_add_exactly_one_sample_for_both_builds() {
    let mut outcomes = Vec::new();
    for charisma in [1, 20] {
        let mut app = test_app_at(
            crate::roster::LadderProgress::default(),
            Attributes {
                carisma: charisma,
                ..PLAYER_ATTRIBUTES
            },
        );
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
            Duration::ZERO,
        ));
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        {
            let mut owner = app.world_mut().resource_mut::<CombatEffects>();
            owner
                .0
                .apply(GUARD, CombatSide::Player, CombatSide::Player)
                .unwrap();
            owner
                .0
                .apply(GUARD, CombatSide::Enemy, CombatSide::Enemy)
                .unwrap();
            owner
                .0
                .apply(FIGHT_BUFF, CombatSide::Enemy, CombatSide::Enemy)
                .unwrap();
        }
        let before = app.world().resource::<CombatRng>().0.clone();
        assert!(
            before.get_word_pos() > 0,
            "ordinary intro consumed its existing random pool before snapshot"
        );
        let mut expected = before.clone();
        let roll: i32 = expected.random_range(0..100);
        let chance = crate::combat::engine::taunt_percent(&Attributes {
            carisma: charisma,
            ..PLAYER_ATTRIBUTES
        });
        let success = roll < chance;
        outcomes.push(success);
        let recipient = if success {
            CombatSide::Enemy
        } else {
            CombatSide::Player
        };
        let key = if success {
            LineKey::Taunted
        } else {
            LineKey::TauntBackfired
        };
        let positions = *app.world().resource::<crate::combat::DuelPositions>();
        let player_before = pools::<PlayerFighter>(&mut app);
        let enemy_before = pools::<EnemyFighter>(&mut app);
        let owner_before = app.world().resource::<CombatEffects>().0.checkpoint();
        let target_before: Vec<_> = app
            .world()
            .resource::<CombatEffects>()
            .0
            .on(CombatSide::Enemy)
            .cloned()
            .collect();
        let enemy_name = app
            .world_mut()
            .query_filtered::<&FighterName, With<EnemyFighter>>()
            .single(app.world())
            .unwrap()
            .0
            .clone();
        let expected_text = fill_placeholders(lines::pool(key)[0], "Făt-Frumos", &enemy_name, 20);
        let mut logs = app
            .world()
            .resource::<Messages<CombatLogEvent>>()
            .get_cursor_current();
        let mut effects = app
            .world()
            .resource::<Messages<EffectLifecycleEvent>>()
            .get_cursor_current();
        app.world_mut()
            .write_message(PlayerActionEvent(crate::combat::CombatAction::Batjocura));
        app.update();
        let emitted: Vec<_> = logs
            .read(app.world().resource::<Messages<CombatLogEvent>>())
            .copied()
            .collect();
        assert_eq!(emitted.len(), 1);
        assert_eq!(
            (emitted[0].actor, emitted[0].action),
            (CombatSide::Player, crate::combat::CombatAction::Batjocura)
        );
        let expected_event = if success {
            CombatEvent::Taunted {
                source: CombatSide::Player,
                target: recipient,
                hit_penalty: 20,
                chance_percent: chance,
                roll,
            }
        } else {
            CombatEvent::TauntBackfired {
                source: CombatSide::Player,
                target: recipient,
                hit_penalty: 20,
                chance_percent: chance,
                roll,
            }
        };
        assert_eq!(emitted[0].event, expected_event);
        let lifecycle: Vec<_> = effects
            .read(app.world().resource::<Messages<EffectLifecycleEvent>>())
            .map(|e| e.0.clone())
            .collect();
        assert_eq!(
            lifecycle.len(),
            2,
            "canonical application + NORMAL actor Guard expiry, NOT target cancellation"
        );
        assert!(lifecycle.iter().any(|e|matches!(e,LifecycleEvent::Applied(effect)if effect.target==recipient && effect.definition.id==TAUNT_HIT_PENALTY_ID)));
        assert!(lifecycle.iter().any(|e|matches!(e,LifecycleEvent::Removed{effect,reason:RemovalReason::Expired}if effect.target==CombatSide::Player && effect.definition==GUARD)));
        for old in &target_before {
            assert_eq!(
                app.world()
                    .resource::<CombatEffects>()
                    .0
                    .on(CombatSide::Enemy)
                    .find(|e| e.id == old.id),
                Some(old),
                "unrelated target effects/Guard untouched"
            );
        }
        let first_owner = app.world().resource::<CombatEffects>().0.checkpoint();
        let mut player_expected = player_before;
        player_expected.2 -= 5;
        for frame in 0..8 {
            app.update();
            assert_eq!(
                logs.read(app.world().resource::<Messages<CombatLogEvent>>())
                    .count(),
                0
            );
            assert_eq!(
                effects
                    .read(app.world().resource::<Messages<EffectLifecycleEvent>>())
                    .count(),
                0
            );
            assert_eq!(
                app.world().resource::<AnnouncerState>().last[key.index()],
                Some(0)
            );
            assert_eq!(banner_text(&mut app), expected_text);
            assert_eq!(
                app.world().resource::<CombatRng>().0,
                expected,
                "announcer/FX/audio must not add a random sample"
            );
            assert_eq!(pools::<PlayerFighter>(&mut app), player_expected);
            assert_eq!(pools::<EnemyFighter>(&mut app), enemy_before);
            assert_eq!(
                *app.world().resource::<crate::combat::DuelPositions>(),
                positions
            );
            assert_eq!(
                app.world().resource::<CombatEffects>().0.checkpoint(),
                first_owner
            );
            let owner = &app.world().resource::<CombatEffects>().0;
            let penalty = owner
                .on(recipient)
                .find(|e| e.definition.id == TAUNT_HIT_PENALTY_ID)
                .unwrap();
            assert_eq!(penalty.remaining, EffectDuration::Actions(1));
            assert_eq!(
                app.world().resource::<crate::combat::CombatTurn>().side,
                CombatSide::Enemy
            );
            let presentation = app.world().resource::<CombatPresentation>();
            assert!(presentation.is_busy());
            eprintln!(
                "TAUNT_FULL_HELD c={charisma} frame={frame} word={} recipient={recipient:?} player={player_expected:?} enemy={enemy_before:?} positions={positions:?} presentation={presentation:?}",
                expected.get_word_pos()
            );
        }
        let after = app.world().resource::<CombatRng>().0.clone();
        assert_eq!(after, expected);
        let next_expected: i32 = expected.clone().random_range(0..100);
        let next_actual: i32 = after.clone().random_range(0..100);
        assert_eq!(next_actual, next_expected);
        eprintln!(
            "TAUNT_FULL_AFTER_INTRO seed=9 c={charisma} before_word={} roll={roll} chance={chance} success={success} after_word={} next={next_actual} event={expected_event:?} owner_before={owner_before:?} owner_after={first_owner:?}",
            before.get_word_pos(),
            after.get_word_pos()
        );
    }
    assert!(
        outcomes.contains(&false) && outcomes.contains(&true),
        "published seed9 after normal intro must exercise both builds/outcomes; do not seed-search"
    );
}

#[test]
fn taunt_announcer_pools_cycle_without_rng_and_preserve_historical_indices() {
    assert_eq!(LineKey::Shoved.index(), 8); // actual pre170 discriminant; never moved
    assert_eq!(LineKey::Taunted.index(), 14);
    assert_eq!(LineKey::TauntBackfired.index(), 15);
    for key in [LineKey::Taunted, LineKey::TauntBackfired] {
        let mut state = AnnouncerState::default();
        let mut rng = ChaCha8Rng::seed_from_u64(9);
        let before = rng.clone();
        for i in 0..20 {
            let text = state.compose(key, "Ana", "Ion", 20, &mut rng);
            assert_eq!(state.last[key.index()], Some(i % lines::pool(key).len()));
            assert_eq!(
                text,
                fill_placeholders(
                    lines::pool(key)[i % lines::pool(key).len()],
                    "Ana",
                    "Ion",
                    20
                )
            );
            assert_eq!(rng, before);
        }
    }
}
