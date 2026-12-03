use super::*;

#[test]
fn spells_phone_reader_lifecycle_extra_unsupported_interval_is_not_a_fake_clamped_or_masked_pass() {
    let mut app = fresh_phone_probe_for_size(UVec2::new(320, 200), true, true, true, 1.);
    app.world_mut()
        .run_system_once(stage_probe_rendered_fighters)
        .unwrap();
    crate::announcer::stage_banner_for_layout_probe(
        app.world_mut(),
        crate::announcer::LineKey::FightStart,
        0,
        "Ucenicul Solomonar",
        "Solomonar",
        0,
    );
    for _ in 0..17 {
        app.update();
    }
    // Even BEFORE subtracting the real banner there is no legal upper
    // interval. This is explicitly UNSUPPORTED, NOT a rendered-layout PASS.
    let ceiling = app
        .world()
        .resource::<crate::core::LetterboxRect>()
        .position
        .y
        - 8.;
    assert!(ceiling < 8.);
    assert_eq!(
        app.world_mut()
            .query::<&crate::combat::hud::BoundedPhoneLog>()
            .iter(app.world())
            .count(),
        0
    );
    let root = app
        .world_mut()
        .query_filtered::<Entity, With<LogPanelRoot>>()
        .single(app.world())
        .unwrap();
    let (text, source) = log_text(&app, root);
    assert_eq!(app.world().get::<Node>(root).unwrap().height, Val::Auto);
    assert_eq!(app.world().get::<ChildOf>(text).unwrap().parent(), root);
    assert_eq!(app.world().get::<Node>(text).unwrap(), &Node::default());
    assert_eq!(
        app.world().get::<TextFont>(text).unwrap().font_size,
        bevy::text::FontSize::Px(15.)
    );
    assert!(app.world().get::<CalculatedClip>(text).is_none());
    assert_eq!(
        source,
        app.world()
            .resource::<crate::combat::hud::CombatLog>()
            .to_text_capped(3)
    );
    assert!(
        app.world()
            .get::<crate::ui_widgets::ScrollTarget>(root)
            .is_none()
    );
    eprintln!(
        "UNSUPPORTED_READER_INTERVAL window320x200 ceiling={ceiling}: no bounded reader/no fallback; NOT supported layout evidence"
    );
}

#[test]
fn spells_phone_reader_lifecycle_extra_keeps_arrows_digits_shift_tab_and_escape_unstolen() {
    let mut app = fixture(true);
    let (root, viewport, _) = log(&mut app);
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    key(&mut app, KeyCode::Digit1);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    let position_before = position(&app, viewport);
    key(&mut app, KeyCode::Digit1);
    assert_eq!(
        position(&app, viewport),
        position_before,
        "reader never scrolls on positional combat digit"
    );
    key(&mut app, KeyCode::ArrowDown);
    assert_ne!(app.world().resource::<InputFocus>().get(), Some(root));
    key(&mut app, KeyCode::ArrowUp);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    let window = window(&mut app);
    for state in [ButtonState::Pressed, ButtonState::Released] {
        input(
            &mut app,
            KeyboardInput {
                window,
                key_code: KeyCode::ShiftLeft,
                logical_key: Key::Shift,
                state,
                text: None,
                repeat: false,
            },
        );
        app.update();
        if state == ButtonState::Pressed {
            key(&mut app, KeyCode::Tab);
            assert_ne!(
                app.world().resource::<InputFocus>().get(),
                Some(root),
                "real ShiftTab exits reader"
            );
        }
    }
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    key(&mut app, KeyCode::Escape);
    assert_eq!(
        *app.world()
            .resource::<State<crate::combat::pause::PauseState>>()
            .get(),
        crate::combat::pause::PauseState::Paused,
        "real Escape still reaches existing pause driver"
    );
}

#[test]
fn spells_phone_reader_lifecycle_extra_caster_membership_removal_restores_same_original_phone_tree()
{
    let mut app = fixture(true);
    app.add_systems(
        Update,
        rebuild_action_bar_on_breakpoint_change
            .after(update_action_buttons)
            .before(sync_phone_open_category),
    );
    let (root, viewport, group) = log(&mut app);
    let parent = app.world().get::<ChildOf>(group).unwrap().parent();
    let original = app
        .world()
        .get::<crate::combat::hud::BoundedPhoneLog>(root)
        .unwrap();
    let style = original.original_text_node.clone();
    let accessibility = original.original_accessibility.clone().unwrap();
    let (text, _) = log_text(&app, root);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::PageUp);
    app.world_mut()
        .resource_mut::<crate::combat::hud::CombatLog>()
        .push("Rând nou păstrat la închiderea cititorului.");
    app.update();
    // Valid positive-base/empty-book UI fixture state (same supported book
    // membership transition as the existing pool-growth test, no mana refill).
    let fighters: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, Or<(With<PlayerFighter>, With<EnemyFighter>)>>()
        .iter(app.world())
        .collect();
    for entity in fighters {
        app.world_mut()
            .entity_mut(entity)
            .insert(crate::spells::KnownSpells::EMPTY);
    }
    app.world_mut()
        .resource_mut::<crate::creation::PlayerCharacter>()
        .caster
        .known = crate::spells::KnownSpells::EMPTY;
    for _ in 0..8 {
        app.update();
    }
    assert_eq!(app.world().get::<ChildOf>(root).unwrap().parent(), parent);
    assert_eq!(app.world().get::<ChildOf>(text).unwrap().parent(), root);
    assert_eq!(app.world().get::<Node>(text).unwrap(), &style);
    assert!(app.world().get_entity(group).is_err());
    assert!(app.world().get_entity(viewport).is_err());
    assert!(
        app.world()
            .get::<crate::combat::hud::BoundedPhoneLog>(root)
            .is_none()
    );
    assert!(
        app.world()
            .get::<crate::ui_widgets::ScrollTarget>(root)
            .is_none()
    );
    assert!(app.world().get::<Label>(text).is_none());
    assert!(app.world().get::<CalculatedClip>(text).is_none());
    assert!(
        app.world()
            .get::<bevy::a11y::AccessibilityNode>(text)
            .is_none()
    );
    let restored = app
        .world()
        .get::<bevy::a11y::AccessibilityNode>(root)
        .unwrap();
    assert_eq!(restored.role(), accessibility.role());
    assert_eq!(restored.label(), accessibility.label());
    assert_eq!(restored.is_read_only(), accessibility.is_read_only());
    assert_eq!(
        app.world().get::<Text>(text).unwrap().0,
        app.world()
            .resource::<crate::combat::hud::CombatLog>()
            .to_text_capped(3)
    );
    assert_eq!(
        app.world().get::<TextFont>(text).unwrap().font_size,
        bevy::text::FontSize::Px(15.)
    );
    let pause = app
        .world_mut()
        .query_filtered::<Entity, With<crate::combat::pause::PauseButton>>()
        .single(app.world())
        .unwrap();
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(pause));
    assert_eq!(
        app.world_mut()
            .query::<&CategoryButton>()
            .iter(app.world())
            .count(),
        5
    );
}

#[test]
fn spells_phone_reader_lifecycle_a11y_tracks_real_text_and_survives_actual_panel_tint() {
    let mut app = fixture(true);
    app.world()
        .resource::<bevy::a11y::AccessibilityRequested>()
        .set(true);
    app.add_systems(Update, crate::combat::hud::sync_hud_panel_alpha);
    let (root, viewport, _) = log(&mut app);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::PageUp);
    let (text, frozen) = log_text(&app, root);
    app.world_mut()
        .resource_mut::<crate::combat::hud::CombatLog>()
        .push("Știre nouă — e\u{301}.");
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(app.world().get::<Text>(text).unwrap().0, frozen);
    assert_eq!(
        app.world()
            .get::<bevy::a11y::AccessibilityNode>(text)
            .unwrap()
            .value(),
        Some(frozen.as_str())
    );
    key(&mut app, KeyCode::End);
    let live = log_text(&app, root).1;
    assert_ne!(live, frozen);
    assert_eq!(
        app.world()
            .get::<bevy::a11y::AccessibilityNode>(text)
            .unwrap()
            .value(),
        Some(live.as_str())
    );
    app.world_mut()
        .resource_mut::<crate::settings::AccessibilityPreferences>()
        .high_contrast = true;
    for _ in 0..4 {
        app.update();
    }
    let a11y = app
        .world()
        .get::<bevy::a11y::AccessibilityNode>(root)
        .unwrap();
    assert_eq!(
        a11y.role(),
        accesskit::Role::Log,
        "real image_changed must not override read-only Log semantics"
    );
    assert_eq!(a11y.label(), Some("Jurnalul luptei"));
    assert!(a11y.is_read_only());
    assert_eq!(a11y.value(), None);
    assert_eq!(
        app.world_mut()
            .query::<&bevy::a11y::AccessibilityNode>()
            .iter(app.world())
            .filter(|node| node.role() == accesskit::Role::Log)
            .count(),
        1
    );
    assert!(position(&app, viewport) >= 0.);
}

#[test]
fn spells_phone_reader_lifecycle_real_resize_unmount_restores_original_entities_style_parent_and_focus()
 {
    let mut app = fixture(true);
    register_resize(&mut app);
    let (root, viewport, group) = log(&mut app);
    // Desktop caster uses the EXISTING expanded-enemy-panel parent, not
    // phone's HUD root (#162 policy is unchanged).
    let legacy_parent = app
        .world_mut()
        .query::<(Entity, &crate::combat::hud::FighterPanelRoot)>()
        .iter(app.world())
        .find(|(_, panel)| panel.0 == CombatSide::Enemy)
        .unwrap()
        .0;
    let (text, source) = log_text(&app, root);
    let font = app.world().get::<TextFont>(text).unwrap().clone();
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::PageUp);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    let window = window(&mut app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(900, 844);
    input(
        &mut app,
        bevy::window::WindowResized {
            window,
            width: 900.,
            height: 844.,
        },
    );
    for _ in 0..8 {
        app.update();
    }
    assert!(app.world().get_entity(root).is_ok());
    assert!(app.world().get_entity(text).is_ok());
    assert!(app.world().get_entity(viewport).is_err());
    assert!(app.world().get_entity(group).is_err());
    assert_eq!(
        app.world().get::<ChildOf>(root).unwrap().parent(),
        legacy_parent
    );
    assert_eq!(app.world().get::<ChildOf>(text).unwrap().parent(), root);
    assert_eq!(app.world().get::<Node>(text).unwrap(), &Node::default());
    assert_eq!(app.world().get::<TextFont>(text).unwrap().font, font.font);
    assert_eq!(
        app.world().get::<TextFont>(text).unwrap().font_size,
        font.font_size
    );
    assert_eq!(app.world().get::<Text>(text).unwrap().0, source);
    assert!(app.world().get::<Label>(text).is_none());
    assert!(
        app.world()
            .get::<bevy::a11y::AccessibilityNode>(text)
            .is_none()
    );
    assert!(
        app.world()
            .get::<crate::combat::hud::BoundedPhoneLog>(root)
            .is_none()
    );
    assert!(
        app.world()
            .get::<crate::ui_widgets::ScrollTarget>(root)
            .is_none()
    );
    let pause = app
        .world_mut()
        .query_filtered::<Entity, With<crate::combat::pause::PauseButton>>()
        .single(app.world())
        .unwrap();
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(pause));
    assert_eq!(
        app.world()
            .get::<bevy::a11y::AccessibilityNode>(root)
            .expect("original Image accessibility restored, not deleted")
            .role(),
        accesskit::Role::Image
    );
}
